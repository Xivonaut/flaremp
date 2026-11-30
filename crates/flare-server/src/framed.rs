//! Trusted local fixture adapter for bounded ordered records.
//! It is deliberately not a listener or authentication boundary.
use crate::{FrameError, Host, HostError, LocalClient};
use flare_core::{AccountId, CharacterId, ConnectionId, SessionId, Vec3};
use flare_protocol::{
    decode_owned_input,
    negotiation::{
        decode_offer, encode_accept, negotiate, Accepted, NegotiationError, ACCEPT_BYTES,
        CAP_OWNED_INPUT,
    },
    record::{encode_record, RecordDecoder, RecordError, RecordKind},
    OWNED_INPUT_FRAME_BYTES,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FramedAdmissionError {
    Negotiation(NegotiationError),
    Host(HostError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamError {
    Record(RecordError),
    Frame(FrameError),
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubmitState {
    NeedMore,
    Submitted,
    Backpressure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubmitProgress {
    pub consumed: usize,
    pub state: SubmitState,
}

/// Session-bound local capability with at most one pending client record.
pub struct FramedLocalClient {
    session: SessionId,
    endpoint: Option<LocalClient>,
    decoder: RecordDecoder,
    pending: Option<Vec<u8>>,
    owned_input: bool,
}

impl Host {
    /// Trusted lifecycle counterpart of admission; compatibility is not identity proof.
    /// Negotiation must succeed before the suspended session is changed.
    pub fn resume_framed_fixture(
        &mut self,
        offer_bytes: &[u8],
        session: SessionId,
        account: AccountId,
        character: CharacterId,
        connection: ConnectionId,
    ) -> Result<(FramedLocalClient, [u8; ACCEPT_BYTES]), FramedAdmissionError> {
        let offer = decode_offer(offer_bytes).map_err(FramedAdmissionError::Negotiation)?;
        let accepted = negotiate(offer).map_err(FramedAdmissionError::Negotiation)?;
        let answer = encode_accept(accepted).map_err(FramedAdmissionError::Negotiation)?;
        let endpoint = self
            .resume_fixture(session, account, character, connection)
            .map_err(FramedAdmissionError::Host)?;
        Ok((FramedLocalClient::new(endpoint, accepted), answer))
    }

    /// Only trusted fixture code may call this. The offer contains no identity proof;
    /// a real transport must authenticate independently before admission.
    pub fn admit_framed_fixture(
        &mut self,
        offer_bytes: &[u8],
        account: AccountId,
        connection: ConnectionId,
        character: CharacterId,
        dimension: u32,
        position: Vec3,
    ) -> Result<(FramedLocalClient, [u8; ACCEPT_BYTES]), FramedAdmissionError> {
        let offer = decode_offer(offer_bytes).map_err(FramedAdmissionError::Negotiation)?;
        let accepted = negotiate(offer).map_err(FramedAdmissionError::Negotiation)?;
        let answer = encode_accept(accepted).map_err(FramedAdmissionError::Negotiation)?;
        let endpoint = self
            .admit_fixture(account, connection, character, dimension, position)
            .map_err(FramedAdmissionError::Host)?;
        Ok((FramedLocalClient::new(endpoint, accepted), answer))
    }
}

impl FramedLocalClient {
    fn new(endpoint: LocalClient, accepted: Accepted) -> Self {
        let owned_input = accepted.capabilities & CAP_OWNED_INPUT != 0;
        Self {
            session: endpoint.session(),
            endpoint: Some(endpoint),
            decoder: RecordDecoder::new(if owned_input {
                RecordKind::ClientWithOwnership
            } else {
                RecordKind::Client
            }),
            pending: None,
            owned_input,
        }
    }

    pub fn session(&self) -> SessionId {
        self.session
    }

    fn close(&mut self) {
        self.pending = None;
        self.endpoint.take();
    }

    fn submit_payload(
        &mut self,
        payload: Vec<u8>,
        consumed: usize,
    ) -> Result<SubmitProgress, StreamError> {
        let endpoint = self.endpoint.as_ref().ok_or(StreamError::Closed)?;
        let result = if self.owned_input && payload.len() == OWNED_INPUT_FRAME_BYTES {
            decode_owned_input(&payload)
                .map_err(FrameError::Codec)
                .and_then(|input| {
                    endpoint
                        .try_submit_owned(input)
                        .map_err(|error| match error {
                            std::sync::mpsc::TrySendError::Full(_) => FrameError::Backpressure,
                            std::sync::mpsc::TrySendError::Disconnected(_) => FrameError::Closed,
                        })
                })
        } else {
            endpoint.try_submit_frame(&payload)
        };
        match result {
            Ok(()) => Ok(SubmitProgress {
                consumed,
                state: SubmitState::Submitted,
            }),
            Err(FrameError::Backpressure) => {
                self.pending = Some(payload);
                Ok(SubmitProgress {
                    consumed,
                    state: SubmitState::Backpressure,
                })
            }
            Err(error) => {
                self.close();
                Err(StreamError::Frame(error))
            }
        }
    }

    /// Consume at most one record per call. With a pending record, attempt only
    /// that record (consumed=0), and do not read new bytes until the caller returns.
    pub fn push_client_bytes(&mut self, bytes: &[u8]) -> Result<SubmitProgress, StreamError> {
        if self.endpoint.is_none() {
            return Err(StreamError::Closed);
        }
        if let Some(payload) = self.pending.take() {
            return self.submit_payload(payload, 0);
        }
        let progress = match self.decoder.push(bytes) {
            Ok(progress) => progress,
            Err(error) => {
                self.close();
                return Err(StreamError::Record(error));
            }
        };
        match progress.payload {
            Some(payload) => self.submit_payload(payload, progress.consumed),
            None => Ok(SubmitProgress {
                consumed: progress.consumed,
                state: SubmitState::NeedMore,
            }),
        }
    }

    /// Encode a local authoritative snapshot for the independent consumer.
    pub fn try_receive_record(&self) -> Result<Vec<u8>, StreamError> {
        let endpoint = self.endpoint.as_ref().ok_or(StreamError::Closed)?;
        let payload = endpoint.try_receive_frame().map_err(StreamError::Frame)?;
        encode_record(RecordKind::Server, &payload).map_err(StreamError::Record)
    }

    /// EOF closes the local capability; report if a pending command was discarded.
    /// Partial records fail closed. No pending or partial message survives reconnect.
    pub fn finish_input(&mut self) -> Result<bool, StreamError> {
        if self.endpoint.is_none() {
            return Err(StreamError::Closed);
        }
        let discarded_pending = self.pending.is_some();
        let result = self.decoder.finish();
        self.close();
        result.map_err(StreamError::Record)?;
        Ok(discarded_pending)
    }
}
