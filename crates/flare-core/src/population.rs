//! Bounded original local world + character-position checkpoint (no sessions).
use super::*;
use std::collections::BTreeSet;

const MAGIC: &[u8; 8] = b"FLWPC001";
const HEADER: usize = 24;
const RECORD: usize = 32;
const CHECKSUM: usize = 4;
pub const MAX_POPULATION_BYTES: usize =
    HEADER + MAX_CHECKPOINT_BYTES + MAX_PLAYERS * RECORD + CHECKSUM;

pub const fn population_byte_limit(capacity: PlayerCapacity) -> usize {
    HEADER + MAX_CHECKPOINT_BYTES + capacity.get() * RECORD + CHECKSUM
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharacterRecord {
    pub account: AccountId,
    pub character: CharacterId,
    pub dimension: u32,
    pub position: Vec3,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PopulationError {
    Length,
    Version,
    Scope,
    Checksum,
    Capacity,
    InvalidCharacter,
    World(CheckpointError),
}

#[derive(Debug)]
pub struct PopulationCheckpoint {
    scope: u64,
    tick: u64,
    world_bytes: Vec<u8>,
    characters: Vec<CharacterRecord>,
}

/// Immutable bounded copy of one committed world/character boundary. No
/// encoding, CRC calculation, disk I/O or live world reference is retained.
#[derive(Debug)]
pub struct PopulationCapture {
    scope: u64,
    world: CheckpointCapture,
    characters: Vec<CharacterRecord>,
}

impl PopulationCapture {
    pub fn tick(&self) -> u64 {
        self.world.tick()
    }
    pub fn scope(&self) -> u64 {
        self.scope
    }
    pub fn characters(&self) -> &[CharacterRecord] {
        &self.characters
    }

    /// Encode and validate on the persistence worker or an explicit caller
    /// boundary, never in the paced authoritative tick hook.
    pub fn into_checkpoint(self) -> Result<PopulationCheckpoint, PopulationError> {
        let tick = self.world.tick();
        let world_bytes = self.world.encode();
        CheckpointCapture::decode(&world_bytes).map_err(PopulationError::World)?;
        Ok(PopulationCheckpoint {
            scope: self.scope,
            tick,
            world_bytes,
            characters: self.characters,
        })
    }
}

fn validate(
    records: &[CharacterRecord],
    non_players: usize,
    capacity: PlayerCapacity,
) -> Result<(), PopulationError> {
    if records.len() > capacity.get() || non_players + records.len() > MAX_ENTITIES {
        return Err(PopulationError::Capacity);
    }
    let mut previous = 0;
    let mut accounts = BTreeSet::new();
    for record in records {
        if record.character.0 <= previous
            || record.account.0 == 0
            || !accounts.insert(record.account)
            || !record.position.valid_position()
        {
            return Err(PopulationError::InvalidCharacter);
        }
        previous = record.character.0;
    }
    Ok(())
}

impl World {
    /// Capture at a committed single-writer boundary. Extra records are only
    /// trusted yet-unclaimed restored records, not remote client assertions.
    pub fn capture_population_checkpoint(
        &self,
        scope: u64,
        unclaimed: &[CharacterRecord],
    ) -> Result<PopulationCheckpoint, PopulationError> {
        self.population_capture(scope, unclaimed)?.into_checkpoint()
    }

    pub fn population_capture(
        &self,
        scope: u64,
        unclaimed: &[CharacterRecord],
    ) -> Result<PopulationCapture, PopulationError> {
        if scope == 0 {
            return Err(PopulationError::Scope);
        }
        if unclaimed.len() > self.capacity.get()
            || self.sessions.len() + unclaimed.len() > self.capacity.get()
        {
            return Err(PopulationError::Capacity);
        }
        let mut records = unclaimed.to_vec();
        for session in self.sessions.values() {
            let entity = self
                .entities
                .get(&session.entity)
                .expect("session owns player entity");
            records.push(CharacterRecord {
                account: session.account,
                character: session.character,
                dimension: entity.dimension,
                position: entity.position,
            });
        }
        records.sort_unstable_by_key(|record| record.character);
        let non_players = self.entities.len() - self.sessions.len();
        validate(&records, non_players, self.capacity)?;
        Ok(PopulationCapture {
            scope,
            world: self.checkpoint_capture(),
            characters: records,
        })
    }
}

impl PopulationCheckpoint {
    pub fn scope(&self) -> u64 {
        self.scope
    }
    pub fn tick(&self) -> u64 {
        self.tick
    }
    pub fn world_bytes(&self) -> &[u8] {
        &self.world_bytes
    }
    pub fn characters(&self) -> &[CharacterRecord] {
        &self.characters
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(
            HEADER + self.world_bytes.len() + self.characters.len() * RECORD + CHECKSUM,
        );
        bytes.extend(MAGIC);
        bytes.extend(self.scope.to_le_bytes());
        bytes.extend((self.world_bytes.len() as u32).to_le_bytes());
        bytes.extend((self.characters.len() as u32).to_le_bytes());
        bytes.extend(&self.world_bytes);
        for record in &self.characters {
            bytes.extend(record.account.0.to_le_bytes());
            bytes.extend(record.character.0.to_le_bytes());
            bytes.extend(record.dimension.to_le_bytes());
            for axis in [record.position.x, record.position.y, record.position.z] {
                bytes.extend(axis.to_le_bytes());
            }
        }
        bytes.extend(checkpoint::crc32(&bytes).to_le_bytes());
        bytes
    }

    /// The expected scope is an independently chosen trusted local label,
    /// not authentication. CRC protects accidental corruption only.
    pub fn decode(bytes: &[u8], expected_scope: u64) -> Result<Self, PopulationError> {
        Self::decode_with_capacity(bytes, expected_scope, PlayerCapacity::default())
    }

    /// Capacity is chosen independently by the trusted restoring caller, never by the envelope.
    pub fn decode_with_capacity(
        bytes: &[u8],
        expected_scope: u64,
        capacity: PlayerCapacity,
    ) -> Result<Self, PopulationError> {
        if !(HEADER + CHECKSUM..=population_byte_limit(capacity)).contains(&bytes.len()) {
            return Err(PopulationError::Length);
        }
        if &bytes[..8] != MAGIC {
            return Err(PopulationError::Version);
        }
        let scope = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
        if scope == 0 || scope != expected_scope {
            return Err(PopulationError::Scope);
        }
        let world_len = u32::from_le_bytes(bytes[16..20].try_into().unwrap()) as usize;
        let count = u32::from_le_bytes(bytes[20..24].try_into().unwrap()) as usize;
        if count > capacity.get() || world_len > MAX_CHECKPOINT_BYTES {
            return Err(PopulationError::Capacity);
        }
        if bytes.len() != HEADER + world_len + count * RECORD + CHECKSUM {
            return Err(PopulationError::Length);
        }
        let end = bytes.len() - CHECKSUM;
        if checkpoint::crc32(&bytes[..end]) != u32::from_le_bytes(bytes[end..].try_into().unwrap())
        {
            return Err(PopulationError::Checksum);
        }
        let world_end = HEADER + world_len;
        let world =
            CheckpointCapture::decode(&bytes[HEADER..world_end]).map_err(PopulationError::World)?;
        let mut records = Vec::with_capacity(count);
        for record in bytes[world_end..end].chunks_exact(RECORD) {
            let axis = |i| f32::from_le_bytes(record[i..i + 4].try_into().unwrap());
            records.push(CharacterRecord {
                account: AccountId(u64::from_le_bytes(record[..8].try_into().unwrap())),
                character: CharacterId(u64::from_le_bytes(record[8..16].try_into().unwrap())),
                dimension: u32::from_le_bytes(record[16..20].try_into().unwrap()),
                position: Vec3::new(axis(20), axis(24), axis(28)),
            });
        }
        validate(&records, world.entities().len(), capacity)?;
        Ok(Self {
            scope,
            tick: world.tick(),
            world_bytes: bytes[HEADER..world_end].to_vec(),
            characters: records,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combined_capture_is_canonical_and_only_committed_position_survives() {
        let mut world = World::default();
        world.spawn_object(2, Vec3::default()).unwrap();
        let first = world
            .join(
                AccountId(11),
                ConnectionId(50),
                CharacterId(9),
                2,
                Vec3::new(1.0, 2.0, 3.0),
            )
            .unwrap();
        let second = world
            .join(
                AccountId(12),
                ConnectionId(51),
                CharacterId(3),
                7,
                Vec3::default(),
            )
            .unwrap();
        world
            .move_input(
                first,
                Input {
                    sequence: 1,
                    x: 1.0,
                    y: 0.0,
                },
            )
            .unwrap();
        world.step();
        let committed = world.entities()[&world.session(first).unwrap().entity].position;
        world
            .move_input(
                first,
                Input {
                    sequence: 2,
                    x: -1.0,
                    y: 0.0,
                },
            )
            .unwrap();
        world.suspend_session(second).unwrap();
        let capture = world.capture_population_checkpoint(17, &[]).unwrap();
        assert_eq!(capture.tick(), 1);
        assert_eq!(capture.characters().len(), 2);
        assert_eq!(capture.characters()[0].character, CharacterId(3));
        assert_eq!(capture.characters()[1].position, committed);
        let bytes = capture.encode();
        let decoded = PopulationCheckpoint::decode(&bytes, 17).unwrap();
        assert_eq!(decoded.encode(), bytes);
        assert_eq!(decoded.characters(), capture.characters());
        let restored = World::restore_checkpoint(decoded.world_bytes()).unwrap();
        assert_eq!(restored.entities().len(), 1);
        assert!(restored.session(first).is_none() && restored.session(second).is_none());
        assert_eq!(restored.tick(), 1);
    }

    #[test]
    fn rejects_invalid_scope_records_lengths_and_accidental_corruption() {
        let mut world = World::default();
        let a = CharacterRecord {
            account: AccountId(1),
            character: CharacterId(2),
            dimension: 0,
            position: Vec3::default(),
        };
        let b = CharacterRecord {
            account: AccountId(3),
            character: CharacterId(4),
            ..a
        };
        let bytes = world
            .capture_population_checkpoint(7, &[b, a])
            .unwrap()
            .encode();
        assert_eq!(
            PopulationCheckpoint::decode(&bytes, 8).unwrap_err(),
            PopulationError::Scope
        );
        assert_eq!(
            PopulationCheckpoint::decode(&bytes[..bytes.len() - 1], 7).unwrap_err(),
            PopulationError::Length
        );
        let mut changed = bytes.clone();
        changed[HEADER] ^= 1;
        assert_eq!(
            PopulationCheckpoint::decode(&changed, 7).unwrap_err(),
            PopulationError::Checksum
        );
        // Independent structural checks still apply to a correctly checksummed file.
        let start = HEADER + 32; // empty embedded world
        for (offset, replacement) in [
            (start + RECORD, 1u64.to_le_bytes().to_vec()),
            (start + RECORD + 8, 2u64.to_le_bytes().to_vec()),
            (start + 20, f32::NAN.to_le_bytes().to_vec()),
        ] {
            let mut changed = bytes.clone();
            changed[offset..offset + replacement.len()].copy_from_slice(&replacement);
            let end = changed.len() - 4;
            let checksum = checkpoint::crc32(&changed[..end]).to_le_bytes();
            changed[end..].copy_from_slice(&checksum);
            assert_eq!(
                PopulationCheckpoint::decode(&changed, 7).unwrap_err(),
                PopulationError::InvalidCharacter
            );
        }
        assert_eq!(
            world.capture_population_checkpoint(0, &[]).unwrap_err(),
            PopulationError::Scope
        );
        assert_eq!(
            world.capture_population_checkpoint(7, &[a, a]).unwrap_err(),
            PopulationError::InvalidCharacter
        );
        assert_eq!(
            world
                .capture_population_checkpoint(7, &[a; MAX_PLAYERS + 1])
                .unwrap_err(),
            PopulationError::Capacity
        );
        for _ in 0..MAX_ENTITIES {
            world.spawn_object(0, Vec3::default()).unwrap();
        }
        assert_eq!(
            world.capture_population_checkpoint(7, &[a]).unwrap_err(),
            PopulationError::Capacity
        );
    }

    #[test]
    fn failed_join_does_not_consume_identity_half() {
        let mut world = World::default();
        let attempt = |world: &mut World, pos| {
            world.join(AccountId(1), ConnectionId(2), CharacterId(3), 0, pos)
        };
        assert_eq!(
            attempt(&mut world, Vec3::new(f32::NAN, 0.0, 0.0)),
            Err(WorldError::InvalidPosition)
        );
        assert_eq!(world.next_id, 0);
        world.next_id = u64::MAX - 1;
        assert_eq!(
            attempt(&mut world, Vec3::default()),
            Err(WorldError::IdExhausted)
        );
        assert_eq!(world.next_id, u64::MAX - 1);
        let mut world = World::default();
        for _ in 0..MAX_ENTITIES {
            world.spawn_object(0, Vec3::default()).unwrap();
        }
        assert_eq!(
            attempt(&mut world, Vec3::default()),
            Err(WorldError::Capacity)
        );
        assert_eq!(world.next_id, MAX_ENTITIES as u64);
        assert!(world.sessions.is_empty());
    }
}
