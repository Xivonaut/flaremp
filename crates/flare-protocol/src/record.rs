//! Bounded length-prefixed records over an already established ordered byte stream.
//! No socket, cryptography, authentication or transport implementation.
use crate::{
    negotiation::{ACCEPT_BYTES, OFFER_BYTES},
    LEASE_POSE_ENTRY_BYTES, LEASE_VIEW_ENTRY_BYTES, LEASE_VIEW_PREFIX_BYTES, MAX_FRAME_BYTES,
    MAX_LEASE_POSE_FRAME_BYTES, MAX_LEASE_VIEW_FRAME_BYTES, OWNED_INPUT_FRAME_BYTES,
};
use flare_sync::SNAPSHOT_FRAME_OVERHEAD;
use std::io::{self, Read};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordKind {
    Negotiation,
    Client,
    /// Only after successful optional owned-input capability negotiation.
    ClientWithOwnership,
    Server,
    LeaseView,
    LeasePoseView,
}

impl RecordKind {
    fn permits(self, size: usize) -> bool {
        match self {
            Self::Negotiation => size == OFFER_BYTES || size == ACCEPT_BYTES,
            Self::Client => matches!(size, 8 | 16 | 24),
            Self::ClientWithOwnership => {
                Self::Client.permits(size) || size == OWNED_INPUT_FRAME_BYTES
            }
            Self::Server => (SNAPSHOT_FRAME_OVERHEAD..=MAX_FRAME_BYTES).contains(&size),
            Self::LeaseView => {
                (LEASE_VIEW_PREFIX_BYTES..=MAX_LEASE_VIEW_FRAME_BYTES).contains(&size)
                    && (size - LEASE_VIEW_PREFIX_BYTES) % LEASE_VIEW_ENTRY_BYTES == 0
            }
            Self::LeasePoseView => {
                (LEASE_VIEW_PREFIX_BYTES..=MAX_LEASE_POSE_FRAME_BYTES).contains(&size)
                    && (size - LEASE_VIEW_PREFIX_BYTES) % LEASE_POSE_ENTRY_BYTES == 0
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordError {
    Length,
    Truncated,
    Closed,
}

pub fn encode_record(kind: RecordKind, payload: &[u8]) -> Result<Vec<u8>, RecordError> {
    if !kind.permits(payload.len()) {
        return Err(RecordError::Length);
    }
    let mut bytes = Vec::with_capacity(4 + payload.len());
    bytes.extend((payload.len() as u32).to_le_bytes());
    bytes.extend(payload);
    Ok(bytes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixtureReadError {
    Record(RecordError),
    Io(io::ErrorKind),
}

/// Blocking read of exactly one complete bounded record from an owned fixture
/// pipe. No read-ahead, no socket and no timeout guarantee; only call outside
/// simulation work under a finite external process supervisor.
pub fn read_fixture_record(
    reader: &mut impl Read,
    kind: RecordKind,
) -> Result<Vec<u8>, FixtureReadError> {
    let map_io = |error: io::Error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            FixtureReadError::Record(RecordError::Truncated)
        } else {
            FixtureReadError::Io(error.kind())
        }
    };
    let mut prefix = [0; 4];
    reader.read_exact(&mut prefix).map_err(map_io)?;
    let length = u32::from_le_bytes(prefix) as usize;
    if !kind.permits(length) {
        return Err(FixtureReadError::Record(RecordError::Length));
    }
    let mut record = vec![0; 4 + length];
    record[..4].copy_from_slice(&prefix);
    reader.read_exact(&mut record[4..]).map_err(map_io)?;
    Ok(record)
}

#[derive(Debug, PartialEq, Eq)]
pub struct RecordProgress {
    pub consumed: usize,
    pub payload: Option<Vec<u8>>,
}

/// Owns at most one incomplete bounded record, never a queue of received data.
/// One push emits at most one record and returns the consumed input count.
pub struct RecordDecoder {
    kind: RecordKind,
    prefix: [u8; 4],
    prefix_used: usize,
    expected: Option<usize>,
    payload: Vec<u8>,
    closed: bool,
}

impl RecordDecoder {
    pub fn new(kind: RecordKind) -> Self {
        Self {
            kind,
            prefix: [0; 4],
            prefix_used: 0,
            expected: None,
            payload: Vec::new(),
            closed: false,
        }
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<RecordProgress, RecordError> {
        if self.closed {
            return Err(RecordError::Closed);
        }
        let mut consumed = 0;
        if self.expected.is_none() {
            let take = (4 - self.prefix_used).min(bytes.len());
            self.prefix[self.prefix_used..self.prefix_used + take].copy_from_slice(&bytes[..take]);
            self.prefix_used += take;
            consumed += take;
            if self.prefix_used < 4 {
                return Ok(RecordProgress {
                    consumed,
                    payload: None,
                });
            }
            let length = u32::from_le_bytes(self.prefix) as usize;
            if !self.kind.permits(length) {
                self.closed = true;
                return Err(RecordError::Length);
            }
            self.expected = Some(length);
            // Validate before allocation regardless of the declared frame size.
            self.payload = Vec::with_capacity(length);
        }
        let expected = self.expected.expect("validated record length");
        let take = (expected - self.payload.len()).min(bytes.len() - consumed);
        self.payload
            .extend_from_slice(&bytes[consumed..consumed + take]);
        consumed += take;
        let payload = if self.payload.len() == expected {
            self.expected = None;
            self.prefix_used = 0;
            Some(std::mem::take(&mut self.payload))
        } else {
            None
        };
        Ok(RecordProgress { consumed, payload })
    }

    /// EOF is terminal even if clean; a partial prefix or payload is rejected.
    pub fn finish(&mut self) -> Result<(), RecordError> {
        if self.closed {
            return Err(RecordError::Closed);
        }
        self.closed = true;
        if self.prefix_used != 0 || self.expected.is_some() {
            self.payload.clear();
            return Err(RecordError::Truncated);
        }
        Ok(())
    }
}
