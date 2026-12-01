//! Trusted local fixture adapter for bounded ordered records.
//! It is deliberately not a listener or authentication boundary.
use crate::{
    FrameError, Host, HostError, LocalClient, MAX_LEASE_DELIVERY_BYTES,
    MAX_LEASE_POSE_DELIVERY_BYTES,
};
use flare_core::{AccountId, CharacterId, ConnectionId, SessionId, Vec3};
use flare_protocol::{
    decode_owned_input, encode_lease_pose_view, encode_lease_view, encode_snapshot,
    negotiation::{
        decode_offer, encode_accept, negotiate, Accepted, NegotiationError, Offer, ACCEPT_BYTES,
        CAP_LEASE_POSE, CAP_LEASE_VIEW, CAP_OWNED_INPUT,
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
    Capability,
}

/// All records belong to one queue slot and one committed snapshot tick.
pub struct FramedLeaseDelivery {
    pub snapshot: Vec<u8>,
    pub lease_view: Vec<u8>,
    pub lease_pose: Option<Vec<u8>>,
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
    lease_view: bool,
}

impl Host {
    fn negotiate_framed(&self, offer: Offer) -> Result<Accepted, FramedAdmissionError> {
        let mut accepted = negotiate(offer).map_err(FramedAdmissionError::Negotiation)?;
        if accepted.capabilities & CAP_LEASE_VIEW != 0
            && self
                .output_budget
                .is_some_and(|budget| budget < MAX_LEASE_DELIVERY_BYTES)
        {
            if offer.required & (CAP_LEASE_VIEW | CAP_LEASE_POSE) != 0 {
                return Err(FramedAdmissionError::Host(HostError::InvalidOutputBudget));
            }
            accepted.capabilities &= !(CAP_LEASE_VIEW | CAP_LEASE_POSE);
        }
        if accepted.capabilities & CAP_LEASE_POSE != 0
            && self
                .output_budget
                .is_some_and(|budget| budget < MAX_LEASE_POSE_DELIVERY_BYTES)
        {
            if offer.required & CAP_LEASE_POSE != 0 {
                return Err(FramedAdmissionError::Host(HostError::InvalidOutputBudget));
            }
            accepted.capabilities &= !CAP_LEASE_POSE;
        }
        Ok(accepted)
    }

    fn configure_lease_view(&mut self, endpoint: &LocalClient, accepted: Accepted) {
        let peer = self
            .peers
            .get_mut(&endpoint.session())
            .expect("attached peer");
        peer.lease_view = accepted.capabilities & CAP_LEASE_VIEW != 0;
        peer.lease_pose = accepted.capabilities & CAP_LEASE_POSE != 0;
    }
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
        let accepted = self.negotiate_framed(offer)?;
        let answer = encode_accept(accepted).map_err(FramedAdmissionError::Negotiation)?;
        let endpoint = self
            .resume_fixture(session, account, character, connection)
            .map_err(FramedAdmissionError::Host)?;
        self.configure_lease_view(&endpoint, accepted);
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
        let accepted = self.negotiate_framed(offer)?;
        let answer = encode_accept(accepted).map_err(FramedAdmissionError::Negotiation)?;
        let endpoint = self
            .admit_fixture(account, connection, character, dimension, position)
            .map_err(FramedAdmissionError::Host)?;
        self.configure_lease_view(&endpoint, accepted);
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
            lease_view: accepted.capabilities & CAP_LEASE_VIEW != 0,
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
        if self.lease_view {
            return Err(StreamError::Capability);
        }
        let endpoint = self.endpoint.as_ref().ok_or(StreamError::Closed)?;
        let payload = endpoint.try_receive_frame().map_err(StreamError::Frame)?;
        encode_record(RecordKind::Server, &payload).map_err(StreamError::Record)
    }

    /// Opt-in paired delivery. Never pop a legacy or half-paired record.
    pub fn try_receive_lease_delivery(&self) -> Result<FramedLeaseDelivery, StreamError> {
        if !self.lease_view {
            return Err(StreamError::Capability);
        }
        let endpoint = self.endpoint.as_ref().ok_or(StreamError::Closed)?;
        let delivery = endpoint.try_receive_delivery().map_err(|error| {
            StreamError::Frame(match error {
                std::sync::mpsc::TryRecvError::Empty => FrameError::Empty,
                std::sync::mpsc::TryRecvError::Disconnected => FrameError::Closed,
            })
        })?;
        let view = delivery.lease_view.expect("negotiated paired delivery");
        let snapshot = encode_snapshot(&delivery.snapshot)
            .map_err(|error| StreamError::Frame(FrameError::Codec(error)))?;
        let view = encode_lease_view(&view)
            .map_err(|error| StreamError::Frame(FrameError::Codec(error)))?;
        let lease_pose = delivery
            .lease_pose
            .map(|pose| {
                let bytes = encode_lease_pose_view(&pose)
                    .map_err(|error| StreamError::Frame(FrameError::Codec(error)))?;
                encode_record(RecordKind::LeasePoseView, &bytes).map_err(StreamError::Record)
            })
            .transpose()?;
        Ok(FramedLeaseDelivery {
            snapshot: encode_record(RecordKind::Server, &snapshot).map_err(StreamError::Record)?,
            lease_view: encode_record(RecordKind::LeaseView, &view).map_err(StreamError::Record)?,
            lease_pose,
        })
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
