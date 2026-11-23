//! Strict, dependency-free binary messages for the FLAREMP loopback prototype.
//!
//! Encoders return a complete frame: a four-byte little-endian payload length
//! followed by the payload. Decoders accept the payload **without** that prefix.
//! [`MAX_FRAME_LEN`] limits payload bytes; a complete encoded frame may therefore
//! contain at most `4 + MAX_FRAME_LEN` bytes. A stream reader must validate the
//! announced length before allocating and must read exactly that many bytes.
//!
//! This codec supplies framing and validation, not encryption, authentication,
//! replay protection, or a production transport. See `WIRE.md` for the v1 layout.

use std::error::Error;
use std::fmt;

use flaremp_core::{Entity, EntityId, Input, Snapshot, Vec3};

pub const PROTOCOL_VERSION: u16 = 1;
/// Maximum payload bytes, excluding the four-byte length prefix.
pub const MAX_FRAME_LEN: usize = 16_384;
/// Maximum items in each of the three snapshot arrays.
pub const MAX_ENTITIES: usize = 128;

const HELLO: u8 = 0x01;
const INPUT: u8 = 0x02;
const DISCONNECT: u8 = 0x03;
const WELCOME: u8 = 0x81;
const SNAPSHOT: u8 = 0x82;
const REJECTED: u8 = 0x83;
const ENTITY_BYTES: usize = 8 + 12 + 4;

#[derive(Clone, Debug, PartialEq)]
pub enum ClientMessage {
    Hello { protocol_version: u16 },
    Input(Input),
    Disconnect,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ServerMessage {
    Welcome {
        protocol_version: u16,
        entity: EntityId,
        tick_hz: u32,
    },
    Snapshot(Snapshot),
    Rejected {
        code: RejectCode,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectCode {
    VersionMismatch,
    Malformed,
    Capacity,
    InvalidState,
    InvalidInput,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProtocolError {
    FrameTooLarge { length: usize },
    TooManyEntities { count: usize },
    UnexpectedEof,
    TrailingBytes { count: usize },
    UnknownMessageTag(u8),
    UnknownRejectCode(u8),
    InvalidEntityId,
    NonFiniteNumber,
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FrameTooLarge { length } => {
                write!(formatter, "payload length {length} exceeds {MAX_FRAME_LEN}")
            }
            Self::TooManyEntities { count } => {
                write!(
                    formatter,
                    "snapshot array count {count} exceeds {MAX_ENTITIES}"
                )
            }
            Self::UnexpectedEof => formatter.write_str("truncated protocol payload"),
            Self::TrailingBytes { count } => {
                write!(formatter, "protocol payload has {count} trailing bytes")
            }
            Self::UnknownMessageTag(tag) => write!(formatter, "unknown message tag {tag:#04x}"),
            Self::UnknownRejectCode(code) => write!(formatter, "unknown rejection code {code}"),
            Self::InvalidEntityId => formatter.write_str("entity ID must be nonzero"),
            Self::NonFiniteNumber => formatter.write_str("vector contains a non-finite number"),
        }
    }
}

impl Error for ProtocolError {}

/// Encode a complete client frame, including its four-byte length prefix.
pub fn encode_client(message: &ClientMessage) -> Result<Vec<u8>, ProtocolError> {
    let mut payload = Vec::new();
    match message {
        ClientMessage::Hello { protocol_version } => {
            payload.push(HELLO);
            payload.extend_from_slice(&protocol_version.to_le_bytes());
        }
        ClientMessage::Input(input) => {
            payload.push(INPUT);
            payload.extend_from_slice(&input.seq.to_le_bytes());
            write_vector(&mut payload, input.direction)?;
        }
        ClientMessage::Disconnect => payload.push(DISCONNECT),
    }
    frame(payload)
}

/// Encode a complete server frame, including its four-byte length prefix.
pub fn encode_server(message: &ServerMessage) -> Result<Vec<u8>, ProtocolError> {
    let mut payload = Vec::new();
    match message {
        ServerMessage::Welcome {
            protocol_version,
            entity,
            tick_hz,
        } => {
            payload.push(WELCOME);
            payload.extend_from_slice(&protocol_version.to_le_bytes());
            write_id(&mut payload, *entity);
            payload.extend_from_slice(&tick_hz.to_le_bytes());
        }
        ServerMessage::Snapshot(snapshot) => {
            validate_count(snapshot.entities.len())?;
            validate_count(snapshot.entered.len())?;
            validate_count(snapshot.left.len())?;
            payload.push(SNAPSHOT);
            payload.extend_from_slice(&snapshot.tick.to_le_bytes());
            write_id(&mut payload, snapshot.self_entity);
            payload.extend_from_slice(&snapshot.last_processed_input.to_le_bytes());
            write_count(&mut payload, snapshot.entities.len());
            for entity in &snapshot.entities {
                write_id(&mut payload, entity.id);
                write_vector(&mut payload, entity.position)?;
                payload.extend_from_slice(&entity.dimension.to_le_bytes());
            }
            write_ids(&mut payload, &snapshot.entered);
            write_ids(&mut payload, &snapshot.left);
        }
        ServerMessage::Rejected { code } => {
            payload.push(REJECTED);
            payload.push(match code {
                RejectCode::VersionMismatch => 1,
                RejectCode::Malformed => 2,
                RejectCode::Capacity => 3,
                RejectCode::InvalidState => 4,
                RejectCode::InvalidInput => 5,
            });
        }
    }
    frame(payload)
}

/// Decode one client payload. The four-byte frame prefix must already be removed.
pub fn decode_client(payload: &[u8]) -> Result<ClientMessage, ProtocolError> {
    let mut reader = Reader::new(payload)?;
    let message = match reader.u8()? {
        HELLO => ClientMessage::Hello {
            protocol_version: reader.u16()?,
        },
        INPUT => ClientMessage::Input(Input {
            seq: reader.u64()?,
            direction: reader.vector()?,
        }),
        DISCONNECT => ClientMessage::Disconnect,
        tag => return Err(ProtocolError::UnknownMessageTag(tag)),
    };
    reader.finish()?;
    Ok(message)
}

/// Decode one server payload. The four-byte frame prefix must already be removed.
pub fn decode_server(payload: &[u8]) -> Result<ServerMessage, ProtocolError> {
    let mut reader = Reader::new(payload)?;
    let message = match reader.u8()? {
        WELCOME => ServerMessage::Welcome {
            protocol_version: reader.u16()?,
            entity: reader.id()?,
            tick_hz: reader.u32()?,
        },
        SNAPSHOT => {
            let tick = reader.u64()?;
            let self_entity = reader.id()?;
            let last_processed_input = reader.u64()?;
            let count = reader.count(ENTITY_BYTES)?;
            let mut entities = Vec::with_capacity(count);
            for _ in 0..count {
                entities.push(Entity {
                    id: reader.id()?,
                    position: reader.vector()?,
                    dimension: reader.u32()?,
                });
            }
            ServerMessage::Snapshot(Snapshot {
                tick,
                self_entity,
                last_processed_input,
                entities,
                entered: reader.ids()?,
                left: reader.ids()?,
            })
        }
        REJECTED => ServerMessage::Rejected {
            code: match reader.u8()? {
                1 => RejectCode::VersionMismatch,
                2 => RejectCode::Malformed,
                3 => RejectCode::Capacity,
                4 => RejectCode::InvalidState,
                5 => RejectCode::InvalidInput,
                code => return Err(ProtocolError::UnknownRejectCode(code)),
            },
        },
        tag => return Err(ProtocolError::UnknownMessageTag(tag)),
    };
    reader.finish()?;
    Ok(message)
}

fn frame(payload: Vec<u8>) -> Result<Vec<u8>, ProtocolError> {
    if payload.len() > MAX_FRAME_LEN {
        return Err(ProtocolError::FrameTooLarge {
            length: payload.len(),
        });
    }
    let mut framed = Vec::with_capacity(4 + payload.len());
    framed.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    framed.extend_from_slice(&payload);
    Ok(framed)
}

fn validate_count(count: usize) -> Result<(), ProtocolError> {
    if count > MAX_ENTITIES {
        Err(ProtocolError::TooManyEntities { count })
    } else {
        Ok(())
    }
}

fn validate_vector(vector: Vec3) -> Result<(), ProtocolError> {
    if vector.x.is_finite() && vector.y.is_finite() && vector.z.is_finite() {
        Ok(())
    } else {
        Err(ProtocolError::NonFiniteNumber)
    }
}

fn write_vector(payload: &mut Vec<u8>, vector: Vec3) -> Result<(), ProtocolError> {
    validate_vector(vector)?;
    payload.extend_from_slice(&vector.x.to_le_bytes());
    payload.extend_from_slice(&vector.y.to_le_bytes());
    payload.extend_from_slice(&vector.z.to_le_bytes());
    Ok(())
}

fn write_id(payload: &mut Vec<u8>, id: EntityId) {
    payload.extend_from_slice(&id.get().to_le_bytes());
}

// Callers validate the collection's bound before writing its u16 count.
fn write_count(payload: &mut Vec<u8>, count: usize) {
    payload.extend_from_slice(&(count as u16).to_le_bytes());
}

fn write_ids(payload: &mut Vec<u8>, ids: &[EntityId]) {
    write_count(payload, ids.len());
    for id in ids {
        write_id(payload, *id);
    }
}

struct Reader<'a> {
    remaining: &'a [u8],
}

impl<'a> Reader<'a> {
    fn new(payload: &'a [u8]) -> Result<Self, ProtocolError> {
        if payload.len() > MAX_FRAME_LEN {
            return Err(ProtocolError::FrameTooLarge {
                length: payload.len(),
            });
        }
        Ok(Self { remaining: payload })
    }

    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], ProtocolError> {
        if self.remaining.len() < N {
            return Err(ProtocolError::UnexpectedEof);
        }
        let mut bytes = [0; N];
        bytes.copy_from_slice(&self.remaining[..N]);
        self.remaining = &self.remaining[N..];
        Ok(bytes)
    }

    fn u8(&mut self) -> Result<u8, ProtocolError> {
        Ok(self.bytes::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16, ProtocolError> {
        Ok(u16::from_le_bytes(self.bytes()?))
    }

    fn u32(&mut self) -> Result<u32, ProtocolError> {
        Ok(u32::from_le_bytes(self.bytes()?))
    }

    fn u64(&mut self) -> Result<u64, ProtocolError> {
        Ok(u64::from_le_bytes(self.bytes()?))
    }

    fn id(&mut self) -> Result<EntityId, ProtocolError> {
        EntityId::from_raw(self.u64()?).ok_or(ProtocolError::InvalidEntityId)
    }

    fn vector(&mut self) -> Result<Vec3, ProtocolError> {
        let vector = Vec3 {
            x: f32::from_le_bytes(self.bytes()?),
            y: f32::from_le_bytes(self.bytes()?),
            z: f32::from_le_bytes(self.bytes()?),
        };
        validate_vector(vector)?;
        Ok(vector)
    }

    fn count(&mut self, item_bytes: usize) -> Result<usize, ProtocolError> {
        let count = usize::from(self.u16()?);
        validate_count(count)?;
        // count <= 128 and the only item sizes are 8 and 24, so multiplication
        // cannot overflow. Check bytes before allocating the corresponding Vec.
        if self.remaining.len() < count * item_bytes {
            return Err(ProtocolError::UnexpectedEof);
        }
        Ok(count)
    }

    fn ids(&mut self) -> Result<Vec<EntityId>, ProtocolError> {
        let count = self.count(8)?;
        let mut ids = Vec::with_capacity(count);
        for _ in 0..count {
            ids.push(self.id()?);
        }
        Ok(ids)
    }

    fn finish(self) -> Result<(), ProtocolError> {
        if self.remaining.is_empty() {
            Ok(())
        } else {
            Err(ProtocolError::TrailingBytes {
                count: self.remaining.len(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(value: u64) -> EntityId {
        EntityId::from_raw(value).unwrap()
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            tick: 42,
            self_entity: id(10),
            last_processed_input: 40,
            entities: vec![Entity {
                id: id(10),
                position: Vec3 {
                    x: 1.25,
                    y: -2.5,
                    z: 0.0,
                },
                dimension: 7,
            }],
            entered: vec![id(10)],
            left: vec![id(9)],
        }
    }

    fn payload(frame: &[u8]) -> &[u8] {
        let announced = u32::from_le_bytes(frame[..4].try_into().unwrap()) as usize;
        assert_eq!(announced, frame.len() - 4);
        assert!(announced <= MAX_FRAME_LEN);
        &frame[4..]
    }

    #[test]
    fn client_round_trips_and_known_hello_bytes() {
        let messages = [
            ClientMessage::Hello {
                protocol_version: PROTOCOL_VERSION,
            },
            ClientMessage::Input(Input {
                seq: 100,
                direction: Vec3 {
                    x: 1.0,
                    y: 0.0,
                    z: -0.0,
                },
            }),
            ClientMessage::Disconnect,
        ];
        for message in messages {
            let encoded = encode_client(&message).unwrap();
            assert_eq!(decode_client(payload(&encoded)).unwrap(), message);
        }
        assert_eq!(
            encode_client(&ClientMessage::Hello {
                protocol_version: 1,
            })
            .unwrap(),
            [3, 0, 0, 0, HELLO, 1, 0]
        );
    }

    #[test]
    fn server_round_trips_all_message_types() {
        let mut messages = vec![
            ServerMessage::Welcome {
                protocol_version: PROTOCOL_VERSION,
                entity: id(10),
                tick_hz: 30,
            },
            ServerMessage::Snapshot(snapshot()),
        ];
        for code in [
            RejectCode::VersionMismatch,
            RejectCode::Malformed,
            RejectCode::Capacity,
            RejectCode::InvalidState,
            RejectCode::InvalidInput,
        ] {
            messages.push(ServerMessage::Rejected { code });
        }
        for message in messages {
            let encoded = encode_server(&message).unwrap();
            assert_eq!(decode_server(payload(&encoded)).unwrap(), message);
        }
    }

    #[test]
    fn truncation_and_trailing_bytes_are_rejected() {
        let frame = encode_server(&ServerMessage::Snapshot(snapshot())).unwrap();
        let bytes = payload(&frame);
        for length in 0..bytes.len() {
            assert!(decode_server(&bytes[..length]).is_err());
        }
        let frame = encode_client(&ClientMessage::Input(Input {
            seq: 1,
            direction: Vec3::default(),
        }))
        .unwrap();
        let bytes = payload(&frame);
        for length in 0..bytes.len() {
            assert!(decode_client(&bytes[..length]).is_err());
        }
        let mut trailing = bytes.to_vec();
        trailing.push(0);
        assert_eq!(
            decode_client(&trailing),
            Err(ProtocolError::TrailingBytes { count: 1 })
        );
        assert_eq!(
            decode_server(&[REJECTED, 1, 0]),
            Err(ProtocolError::TrailingBytes { count: 1 })
        );
    }

    #[test]
    fn rejects_unknown_tags_and_excessive_payloads() {
        assert_eq!(
            decode_client(&[0xff]),
            Err(ProtocolError::UnknownMessageTag(0xff))
        );
        assert_eq!(
            decode_server(&[HELLO]),
            Err(ProtocolError::UnknownMessageTag(HELLO))
        );
        assert_eq!(
            decode_server(&[REJECTED, 0]),
            Err(ProtocolError::UnknownRejectCode(0))
        );
        let oversized = vec![0; MAX_FRAME_LEN + 1];
        let error = ProtocolError::FrameTooLarge {
            length: oversized.len(),
        };
        assert_eq!(decode_client(&oversized), Err(error.clone()));
        assert_eq!(decode_server(&oversized), Err(error));
    }

    #[test]
    fn array_bounds_are_checked_before_decoding_entries() {
        let mut oversized = snapshot();
        oversized.entities = vec![oversized.entities[0]; MAX_ENTITIES + 1];
        assert_eq!(
            encode_server(&ServerMessage::Snapshot(oversized)),
            Err(ProtocolError::TooManyEntities {
                count: MAX_ENTITIES + 1,
            })
        );
        for array in 0..3 {
            let mut s = snapshot();
            s.entities.clear();
            s.entered.clear();
            s.left.clear();
            let frame = encode_server(&ServerMessage::Snapshot(s)).unwrap();
            let mut bytes = payload(&frame).to_vec();
            // 1-byte tag + 3 u64 fields, followed by three empty array counts.
            let count_offset = 25 + array * 2;
            bytes[count_offset..count_offset + 2]
                .copy_from_slice(&((MAX_ENTITIES + 1) as u16).to_le_bytes());
            assert_eq!(
                decode_server(&bytes),
                Err(ProtocolError::TooManyEntities {
                    count: MAX_ENTITIES + 1,
                })
            );
        }
    }

    #[test]
    fn accepts_maximum_snapshot_arrays() {
        let mut s = snapshot();
        s.entities = (1..=MAX_ENTITIES)
            .map(|value| Entity {
                id: id(value as u64),
                position: Vec3::default(),
                dimension: 0,
            })
            .collect();
        s.entered = s.entities.iter().map(|entity| entity.id).collect();
        s.left = s.entered.clone();
        let message = ServerMessage::Snapshot(s);
        let encoded = encode_server(&message).unwrap();
        assert_eq!(decode_server(payload(&encoded)).unwrap(), message);
    }

    #[test]
    fn rejects_nonfinite_input_and_snapshot_coordinates_in_both_directions() {
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let input = ClientMessage::Input(Input {
                seq: 1,
                direction: Vec3 {
                    x: invalid,
                    y: 0.0,
                    z: 0.0,
                },
            });
            assert_eq!(encode_client(&input), Err(ProtocolError::NonFiniteNumber));
            let mut bytes = vec![INPUT];
            bytes.extend_from_slice(&1_u64.to_le_bytes());
            bytes.extend_from_slice(&invalid.to_le_bytes());
            bytes.extend_from_slice(&[0; 8]);
            assert_eq!(decode_client(&bytes), Err(ProtocolError::NonFiniteNumber));

            let mut s = snapshot();
            let encoded = encode_server(&ServerMessage::Snapshot(s.clone())).unwrap();
            let mut bytes = payload(&encoded).to_vec();
            // tag + tick/self/ack + count + first entity ID = first position x.
            bytes[35..39].copy_from_slice(&invalid.to_le_bytes());
            assert_eq!(decode_server(&bytes), Err(ProtocolError::NonFiniteNumber));
            s.entities[0].position.z = invalid;
            assert_eq!(
                encode_server(&ServerMessage::Snapshot(s)),
                Err(ProtocolError::NonFiniteNumber)
            );
        }
    }

    #[test]
    fn rejects_zero_entity_ids_in_all_id_fields() {
        let frame = encode_server(&ServerMessage::Snapshot(snapshot())).unwrap();
        // self entity, entity record, entered ID, left ID.
        for offset in [9, 27, 53, 63] {
            let mut bytes = payload(&frame).to_vec();
            bytes[offset..offset + 8].fill(0);
            assert_eq!(decode_server(&bytes), Err(ProtocolError::InvalidEntityId));
        }
        let frame = encode_server(&ServerMessage::Welcome {
            protocol_version: 1,
            entity: id(1),
            tick_hz: 30,
        })
        .unwrap();
        let mut bytes = payload(&frame).to_vec();
        bytes[3..11].fill(0);
        assert_eq!(decode_server(&bytes), Err(ProtocolError::InvalidEntityId));
    }
}
