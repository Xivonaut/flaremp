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
#[derive(Debug)]
pub struct CheckpointCapture {
    tick: u64,
    next_id: u64,
    entities: Vec<(Entity, u64)>,
}

/// Exact saved entity record, before restoration advances dynamic lease generations.
#[derive(Clone, Copy, Debug)]
pub struct CheckpointEntity {
    pub entity: Entity,
    pub generation: u64,
}

impl PartialEq for CheckpointEntity {
    fn eq(&self, other: &Self) -> bool {
        saved_equal(*self, *other)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CheckpointChange {
    Added(CheckpointEntity),
    Removed(CheckpointEntity),
    Modified {
        before: CheckpointEntity,
        after: CheckpointEntity,
    },
}

impl CheckpointChange {
    pub fn id(self) -> EntityId {
        match self {
            Self::Added(record) | Self::Removed(record) => record.entity.id,
            Self::Modified { before, .. } => before.entity.id,
        }
    }
}

/// Directional comparison, not a proof that the revisions share one history.
#[derive(Debug)]
pub struct CheckpointDiff {
    pub before_tick: u64,
    pub after_tick: u64,
    pub before_high_water: u64,
    pub after_high_water: u64,
    pub unchanged: usize,
    pub added: usize,
    pub removed: usize,
    pub modified: usize,
    /// Ascending distinct IDs; at most twice MAX_ENTITIES.
    pub changes: Vec<CheckpointChange>,
}

fn saved_equal(a: CheckpointEntity, b: CheckpointEntity) -> bool {
    let position_bits = |p: Vec3| [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()];
    a.entity.id == b.entity.id
        && a.entity.kind == b.entity.kind
        && a.entity.dimension == b.entity.dimension
        && position_bits(a.entity.position) == position_bits(b.entity.position)
        && a.generation == b.generation
}

impl CheckpointCapture {
    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn high_water(&self) -> u64 {
        self.next_id
    }

    pub fn entities(&self) -> impl ExactSizeIterator<Item = CheckpointEntity> + '_ {
        self.entities
            .iter()
            .map(|&(entity, generation)| CheckpointEntity { entity, generation })
    }

    /// Compare two validated saved states without creating/restoring live worlds.
    /// Position bits and raw ownership generation are compared exactly.
    pub fn compare(&self, after: &Self) -> CheckpointDiff {
        let mut result = CheckpointDiff {
            before_tick: self.tick,
            after_tick: after.tick,
            before_high_water: self.next_id,
            after_high_water: after.next_id,
            unchanged: 0,
            added: 0,
            removed: 0,
            modified: 0,
            changes: Vec::new(),
        };
        let mut old = self.entities().peekable();
        let mut new = after.entities().peekable();
        loop {
            let change = match (old.peek(), new.peek()) {
                (Some(a), Some(b)) if a.entity.id == b.entity.id => {
                    let before = old.next().unwrap();
                    let after = new.next().unwrap();
                    if before == after {
                        result.unchanged += 1;
                        continue;
                    }
                    result.modified += 1;
                    CheckpointChange::Modified { before, after }
                }
                (Some(a), Some(b)) if a.entity.id < b.entity.id => {
                    result.removed += 1;
                    CheckpointChange::Removed(old.next().unwrap())
                }
                (Some(_), None) => {
                    result.removed += 1;
                    CheckpointChange::Removed(old.next().unwrap())
                }
                (_, Some(_)) => {
                    result.added += 1;
                    CheckpointChange::Added(new.next().unwrap())
                }
                (None, None) => break,
            };
            result.changes.push(change);
        }
        result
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
}

impl CheckpointCapture {
    /// Decode exact saved records with the same validation as restoration,
    /// but do not instantiate a world or advance ownership generations.
    pub fn decode(bytes: &[u8]) -> Result<Self, CheckpointError> {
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
        let mut entities = Vec::with_capacity(count);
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
            match kind {
                EntityKind::Vehicle | EntityKind::Npc if generation != 0 => {}
                EntityKind::Object if generation == 0 => {}
                _ => return Err(CheckpointError::InvalidGeneration),
            }
            entities.push((
                Entity {
                    id: EntityId(id),
                    kind,
                    dimension,
                    position,
                },
                generation,
            ));
        }
        Ok(Self {
            tick,
            next_id,
            entities,
        })
    }
}

impl World {
    /// Restore a fresh, offline world. Never replace a running world or resurrect a
    /// session, input queue, lease owner, token or replication baseline.
    pub fn restore_checkpoint(bytes: &[u8]) -> Result<Self, CheckpointError> {
        let capture = CheckpointCapture::decode(bytes)?;
        let mut restored = World {
            tick: capture.tick,
            next_id: capture.next_id,
            ..World::default()
        };
        for (entity, generation) in capture.entities {
            if entity.kind != EntityKind::Object {
                let mut state = LeaseState::server_owned();
                state.lease.generation = OwnershipGeneration(generation);
                // Fence all previously issued movement, including an active lease.
                state.revoke();
                restored.leases.insert(entity.id, state);
            }
            restored.entities.insert(entity.id, entity);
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
            assert_eq!(CheckpointCapture::decode(&malformed).err(), Some(expected));
        }
    }

    #[test]
    fn comparison_preserves_original_generation_and_position_bits_without_restore() {
        let mut world = World::default();
        let npc = world
            .spawn_dynamic(EntityKind::Npc, 0, Vec3::default())
            .unwrap();
        let object = world.spawn_object(0, Vec3::default()).unwrap();
        let before = world.capture_checkpoint();
        let mut a = before.clone();
        let mut b = before.clone();
        replace(&mut a, HEADER + 25, &(u64::MAX - 1).to_le_bytes());
        replace(&mut b, HEADER + 25, &u64::MAX.to_le_bytes());
        replace(&mut b, HEADER + 8, &[2]);
        replace(&mut b, HEADER + RECORD + 13, &(-0.0f32).to_le_bytes());
        let a_capture = CheckpointCapture::decode(&a).unwrap();
        let b_capture = CheckpointCapture::decode(&b).unwrap();
        assert_eq!(a_capture.encode(), a);
        assert_eq!(b_capture.encode(), b);
        // Restoration intentionally saturates both prior generations to MAX.
        assert_eq!(
            World::restore_checkpoint(&a)
                .unwrap()
                .ownership(npc)
                .unwrap()
                .generation,
            World::restore_checkpoint(&b)
                .unwrap()
                .ownership(npc)
                .unwrap()
                .generation
        );
        let diff = a_capture.compare(&b_capture);
        assert_eq!(
            (diff.added, diff.removed, diff.modified, diff.unchanged),
            (0, 0, 2, 0)
        );
        assert!(
            matches!(diff.changes[0],CheckpointChange::Modified{before,after} if before.entity.id==npc && before.entity.kind==EntityKind::Npc && after.entity.kind==EntityKind::Vehicle && before.generation==u64::MAX-1 && after.generation==u64::MAX)
        );
        assert!(
            matches!(diff.changes[1],CheckpointChange::Modified{before,after} if before.entity.id==object && before.entity.position.x.to_bits()==0 && after.entity.position.x.to_bits()==(-0.0f32).to_bits())
        );
    }

    #[test]
    fn comparison_reports_exact_sorted_changes_and_metadata_for_mixed_revisions() {
        let mut world = World::default();
        let a = world.spawn_object(0, Vec3::default()).unwrap();
        let b = world
            .spawn_dynamic(EntityKind::Npc, 1, Vec3::default())
            .unwrap();
        let c = world.spawn_object(2, Vec3::default()).unwrap();
        let before = world.checkpoint_capture();
        world.despawn_non_player(a).unwrap();
        world.entities.get_mut(&b).unwrap().dimension = 4;
        world.entities.get_mut(&b).unwrap().position.x = 3.0;
        let d = world.spawn_object(0, Vec3::default()).unwrap();
        world.step();
        let after = world.checkpoint_capture();
        let diff = before.compare(&after);
        assert_eq!(
            (
                diff.before_tick,
                diff.after_tick,
                diff.before_high_water,
                diff.after_high_water
            ),
            (0, 1, c.0, d.0)
        );
        assert_eq!(
            (diff.added, diff.removed, diff.modified, diff.unchanged),
            (1, 1, 1, 1)
        );
        assert_eq!(
            diff.changes.iter().map(|v| v.id()).collect::<Vec<_>>(),
            [a, b, d]
        );
        assert!(matches!(diff.changes[0],CheckpointChange::Removed(r) if r.entity.id==a));
        assert!(
            matches!(diff.changes[1],CheckpointChange::Modified{before,after} if before.entity.dimension==1 && after.entity.dimension==4 && after.entity.position.x==3.0)
        );
        assert!(matches!(diff.changes[2],CheckpointChange::Added(r) if r.entity.id==d));
        let inverse = after.compare(&before);
        assert!(matches!(inverse.changes[0],CheckpointChange::Added(r) if r.entity.id==a));
        assert_eq!(inverse.before_high_water, d.0);
        assert_eq!(inverse.after_high_water, c.0);
        assert_eq!(before.compare(&before).unchanged, 3);
    }

    #[test]
    fn disjoint_full_capacity_comparison_has_bounded_twice_capacity_changes() {
        let mut world = World::default();
        for _ in 0..MAX_ENTITIES {
            world.spawn_object(0, Vec3::default()).unwrap();
        }
        let before = world.checkpoint_capture();
        for record in before.entities() {
            world.despawn_non_player(record.entity.id).unwrap();
        }
        for _ in 0..MAX_ENTITIES {
            world.spawn_object(0, Vec3::default()).unwrap();
        }
        let after = CheckpointCapture::decode(&world.capture_checkpoint()).unwrap();
        let diff = before.compare(&after);
        assert_eq!(
            (diff.added, diff.removed, diff.modified, diff.unchanged),
            (MAX_ENTITIES, MAX_ENTITIES, 0, 0)
        );
        assert_eq!(diff.changes.len(), 2 * MAX_ENTITIES);
        assert!(diff
            .changes
            .iter()
            .enumerate()
            .all(|(i, change)| change.id().0 == i as u64 + 1));
        assert!(matches!(
            diff.changes[MAX_ENTITIES - 1],
            CheckpointChange::Removed(_)
        ));
        assert!(matches!(
            diff.changes[MAX_ENTITIES],
            CheckpointChange::Added(_)
        ));
    }
}
