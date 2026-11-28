//! Original local world checkpoint format. No live sessions or external game state.
use super::*;

const MAGIC: &[u8; 8] = b"FLWCP001";
const HEADER: usize = 28;
const RECORD: usize = 33;
const CHECKSUM: usize = 4;
pub const MAX_CHECKPOINT_BYTES: usize = HEADER + MAX_ENTITIES * RECORD + CHECKSUM;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CheckpointError {
    Length,
    Version,
    Checksum,
    Capacity,
    InvalidTick,
    InvalidEntity,
    InvalidGeneration,
}

// Standard CRC-32/ISO-HDLC, for accidental corruption only, not authentication.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

/// Owned, immutable, bounded copy of committed world state. It contains no session
/// or live world references and can be encoded by a background worker.
pub struct CheckpointCapture {
    tick: u64,
    next_id: u64,
    entities: Vec<(Entity, u64)>,
}

impl CheckpointCapture {
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Encode the existing v1 format, including the corruption checksum.
    pub fn encode(&self) -> Vec<u8> {
        let count = self.entities.len();
        let mut out = Vec::with_capacity(HEADER + count * RECORD + CHECKSUM);
        out.extend(MAGIC);
        out.extend(self.tick.to_le_bytes());
        out.extend(self.next_id.to_le_bytes());
        out.extend((count as u32).to_le_bytes());
        for (entity, generation) in &self.entities {
            out.extend(entity.id.0.to_le_bytes());
            let kind = match entity.kind {
                EntityKind::Vehicle => 2,
                EntityKind::Npc => 3,
                EntityKind::Object => 4,
                EntityKind::Player => unreachable!(),
            };
            out.push(kind);
            out.extend(entity.dimension.to_le_bytes());
            for axis in [entity.position.x, entity.position.y, entity.position.z] {
                out.extend(axis.to_le_bytes());
            }
            out.extend(generation.to_le_bytes());
        }
        out.extend(crc32(&out).to_le_bytes());
        out
    }
}

impl World {
    /// Copy only committed non-player state at a single-writer tick boundary.
    /// The ID high-water mark includes removed entities and former sessions.
    /// Encoding, CRC and file I/O can run outside the simulation writer.
    pub fn checkpoint_capture(&self) -> CheckpointCapture {
        let mut entities = Vec::with_capacity(self.entities.len() - self.sessions.len());
        for entity in self
            .entities
            .values()
            .filter(|e| e.kind != EntityKind::Player)
        {
            let generation = self
                .ownership(entity.id)
                .map_or(0, |lease| lease.generation.0);
            entities.push((*entity, generation));
        }
        CheckpointCapture {
            tick: self.tick,
            next_id: self.next_id,
            entities,
        }
    }

    /// Synchronous convenience API for offline checkpoint callers.
    pub fn capture_checkpoint(&self) -> Vec<u8> {
        self.checkpoint_capture().encode()
    }

    /// Restore a fresh, offline world. Never replace a running world or resurrect a
    /// session, input queue, lease owner, token or replication baseline.
    pub fn restore_checkpoint(bytes: &[u8]) -> Result<Self, CheckpointError> {
        if !(HEADER + CHECKSUM..=MAX_CHECKPOINT_BYTES).contains(&bytes.len()) {
            return Err(CheckpointError::Length);
        }
        if &bytes[..8] != MAGIC {
            return Err(CheckpointError::Version);
        }
        let tick = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
        let next_id = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
        let count = u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize;
        if count > MAX_ENTITIES {
            return Err(CheckpointError::Capacity);
        }
        if bytes.len() != HEADER + count * RECORD + CHECKSUM {
            return Err(CheckpointError::Length);
        }
        let payload_end = bytes.len() - CHECKSUM;
        let checksum = u32::from_le_bytes(bytes[payload_end..].try_into().unwrap());
        if crc32(&bytes[..payload_end]) != checksum {
            return Err(CheckpointError::Checksum);
        }
        // Leave ample headroom for future ticks even for a malformed local file.
        if tick > u64::MAX / 2 {
            return Err(CheckpointError::InvalidTick);
        }
        let mut restored = World {
            tick,
            next_id,
            ..World::default()
        };
        let mut previous = 0;
        // The exact length check above guarantees no partial record.
        for record in bytes[HEADER..payload_end].chunks_exact(RECORD) {
            let id = u64::from_le_bytes(record[..8].try_into().unwrap());
            // Canonical ascending IDs, no duplicates, and no ID above the high-water mark.
            if id <= previous || id > next_id {
                return Err(CheckpointError::InvalidEntity);
            }
            previous = id;
            let kind = match record[8] {
                2 => EntityKind::Vehicle,
                3 => EntityKind::Npc,
                4 => EntityKind::Object,
                _ => return Err(CheckpointError::InvalidEntity),
            };
            let dimension = u32::from_le_bytes(record[9..13].try_into().unwrap());
            let axis =
                |start: usize| f32::from_le_bytes(record[start..start + 4].try_into().unwrap());
            let position = Vec3::new(axis(13), axis(17), axis(21));
            if !position.valid_position() {
                return Err(CheckpointError::InvalidEntity);
            }
            let generation = u64::from_le_bytes(record[25..33].try_into().unwrap());
            let id = EntityId(id);
            match kind {
                EntityKind::Vehicle | EntityKind::Npc if generation != 0 => {
                    let mut state = LeaseState::server_owned();
                    state.lease.generation = OwnershipGeneration(generation);
                    // Fence all previously issued movement, including an active lease.
                    state.revoke();
                    restored.leases.insert(id, state);
                }
                EntityKind::Object if generation == 0 => {}
                _ => return Err(CheckpointError::InvalidGeneration),
            }
            restored.entities.insert(
                id,
                Entity {
                    id,
                    kind,
                    dimension,
                    position,
                },
            );
        }
        Ok(restored)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replace(bytes: &mut [u8], start: usize, data: &[u8]) {
        bytes[start..start + data.len()].copy_from_slice(data);
        let end = bytes.len() - CHECKSUM;
        let checksum = crc32(&bytes[..end]);
        bytes[end..].copy_from_slice(&checksum.to_le_bytes());
    }

    #[test]
    fn standard_checksum_vector() {
        assert_eq!(crc32(b"123456789"), 0xcbf43926);
    }

    #[test]
    fn structurally_invalid_checkpoints_rejected_even_with_valid_checksum() {
        let mut world = World::default();
        world
            .spawn_dynamic(EntityKind::Npc, 0, Vec3::default())
            .unwrap();
        world.spawn_object(0, Vec3::default()).unwrap();
        let original = world.capture_checkpoint();
        for (offset, data, expected) in [
            (
                8,
                u64::MAX.to_le_bytes().to_vec(),
                CheckpointError::InvalidTick,
            ),
            (
                16,
                0u64.to_le_bytes().to_vec(),
                CheckpointError::InvalidEntity,
            ),
            (
                24,
                (MAX_ENTITIES as u32 + 1).to_le_bytes().to_vec(),
                CheckpointError::Capacity,
            ),
            (
                HEADER + RECORD,
                1u64.to_le_bytes().to_vec(),
                CheckpointError::InvalidEntity,
            ),
            (HEADER + 8, vec![1], CheckpointError::InvalidEntity),
            (
                HEADER + 13,
                f32::NAN.to_le_bytes().to_vec(),
                CheckpointError::InvalidEntity,
            ),
            (
                HEADER + 25,
                0u64.to_le_bytes().to_vec(),
                CheckpointError::InvalidGeneration,
            ),
            (
                HEADER + RECORD + 25,
                1u64.to_le_bytes().to_vec(),
                CheckpointError::InvalidGeneration,
            ),
        ] {
            let mut malformed = original.clone();
            replace(&mut malformed, offset, &data);
            assert_eq!(World::restore_checkpoint(&malformed).err(), Some(expected));
        }
    }
}
