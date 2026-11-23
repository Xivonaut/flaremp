//! Engine-independent, single-writer world simulation.
//!
//! The caller owns the clock and calls [`World::step`] once per simulation tick.
//! Authentication, network I/O, pacing and persistence live outside this crate.
//! Each session has one bounded input mailbox and one player entity. Snapshots
//! contain full states, not acknowledged deltas.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub const TICK_HZ: u32 = 30;
pub const DEFAULT_MAX_PLAYERS: usize = 128;
pub const MAX_SPEED: f32 = 8.0;
pub const WORLD_BOUND: f32 = 100_000.0;
const ENTER_RADIUS: f32 = 100.0;
const LEAVE_RADIUS: f32 = 120.0;

/// A nonzero identifier unique within one [`World`] lifetime.
///
/// Not a persistent identity or a credential. Cross-restart network identity
/// must additionally bind it to a server session or world epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId(u64);

impl EntityId {
    pub const fn get(self) -> u64 {
        self.0
    }

    /// Decode an identifier; this does not prove that the entity exists.
    pub const fn from_raw(value: u64) -> Option<Self> {
        if value == 0 {
            None
        } else {
            Some(Self(value))
        }
    }
}

/// Internal session handle. The transport binds its connection to this handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SessionId(u64);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    fn finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }

    fn length_squared(self) -> f64 {
        // Wide arithmetic prevents hostile finite f32 inputs from overflowing.
        f64::from(self.x).powi(2) + f64::from(self.y).powi(2) + f64::from(self.z).powi(2)
    }

    fn distance_squared(self, other: Self) -> f64 {
        Self {
            x: self.x - other.x,
            y: self.y - other.y,
            z: self.z - other.z,
        }
        .length_squared()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entity {
    pub id: EntityId,
    pub position: Vec3,
    pub dimension: u32,
}

/// Intent for one server tick. Sequence zero is reserved. Direction must have
/// magnitude at most one; the server owns speed and elapsed simulation time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    pub seq: u64,
    pub direction: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    UnknownSession,
    InvalidInput,
    StaleInput,
    InvalidSpawn,
    Exhausted,
    AlreadyConnected,
    CapacityReached,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::UnknownSession => "unknown or disconnected session",
            Self::InvalidInput => "movement direction must be finite with magnitude at most one",
            Self::StaleInput => "input sequence is stale, duplicated, or zero",
            Self::InvalidSpawn => "spawn position must be finite and inside world bounds",
            Self::Exhausted => "world counter exhausted",
            Self::AlreadyConnected => "account already has an active session",
            Self::CapacityReached => "world player capacity reached",
        })
    }
}

impl std::error::Error for Error {}

struct Session {
    account: u64,
    entity: EntityId,
    last_seq: u64,
    pending: Option<Input>,
    visible: BTreeSet<EntityId>,
}

/// Complete visible state for one observer, including self.
///
/// `entered` and `left` compare with this observer's previous `snapshot` call,
/// not an acknowledged remote baseline. Replace the whole visible set using
/// `entities`, even if an earlier full snapshot was dropped.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub tick: u64,
    pub self_entity: EntityId,
    pub last_processed_input: u64,
    pub entities: Vec<Entity>,
    pub entered: Vec<EntityId>,
    pub left: Vec<EntityId>,
}

/// A bounded world with exactly one mutable owner.
///
/// Account numbers are supplied by the embedding application, not verified
/// authentication claims. Ordered collections give reproducible traversal in
/// one executable; cross-platform floating-point determinism is not promised.
pub struct World {
    tick: u64,
    next_id: u64,
    max_players: usize,
    entities: BTreeMap<EntityId, Entity>,
    sessions: BTreeMap<SessionId, Session>,
}

impl Default for World {
    fn default() -> Self {
        Self::with_capacity(DEFAULT_MAX_PLAYERS)
    }
}

impl World {
    /// Set an operator-selected limit; zero creates a closed world.
    pub fn with_capacity(max_players: usize) -> Self {
        Self {
            tick: 0,
            next_id: 0,
            max_players,
            entities: BTreeMap::new(),
            sessions: BTreeMap::new(),
        }
    }

    pub fn active_players(&self) -> usize {
        self.sessions.len()
    }
    pub fn max_players(&self) -> usize {
        self.max_players
    }

    /// Create an active player using server-selected spawn data. Authentication
    /// and loading complete before this call. Disconnected IDs are never reused.
    pub fn connect(
        &mut self,
        account: u64,
        position: Vec3,
        dimension: u32,
    ) -> Result<SessionId, Error> {
        if !position.finite()
            || [position.x, position.y, position.z]
                .iter()
                .any(|value| value.abs() > WORLD_BOUND)
        {
            return Err(Error::InvalidSpawn);
        }
        if self
            .sessions
            .values()
            .any(|session| session.account == account)
        {
            return Err(Error::AlreadyConnected);
        }
        if self.sessions.len() >= self.max_players {
            return Err(Error::CapacityReached);
        }
        let next_id = self.next_id.checked_add(1).ok_or(Error::Exhausted)?;
        let entity = EntityId(next_id);
        let session = SessionId(next_id);
        self.next_id = next_id;
        self.entities.insert(
            entity,
            Entity {
                id: entity,
                position,
                dimension,
            },
        );
        self.sessions.insert(
            session,
            Session {
                account,
                entity,
                last_seq: 0,
                pending: None,
                visible: BTreeSet::new(),
            },
        );
        Ok(session)
    }

    /// Remove the player and pending input. Observers see it leave on their next
    /// snapshot. A repeated disconnect returns `UnknownSession`.
    pub fn disconnect(&mut self, session: SessionId) -> Result<(), Error> {
        let removed = self
            .sessions
            .remove(&session)
            .ok_or(Error::UnknownSession)?;
        self.entities.remove(&removed.entity);
        Ok(())
    }

    /// Keep only the newest valid intent without advancing the world. Invalid
    /// input neither consumes a sequence nor replaces an existing pending input.
    pub fn submit(&mut self, session: SessionId, input: Input) -> Result<(), Error> {
        let session = self
            .sessions
            .get_mut(&session)
            .ok_or(Error::UnknownSession)?;
        if !input.direction.finite() || input.direction.length_squared() > 1.0 {
            return Err(Error::InvalidInput);
        }
        if input.seq <= session.last_seq
            || session
                .pending
                .is_some_and(|pending| input.seq <= pending.seq)
        {
            return Err(Error::StaleInput);
        }
        session.pending = Some(input);
        Ok(())
    }

    /// Advance exactly `1 / TICK_HZ` simulated seconds without external I/O.
    /// No input means no movement; previous inputs are not held indefinitely.
    /// Flooding `submit` cannot add simulation time or movements within a tick.
    pub fn step(&mut self) -> Result<(), Error> {
        self.tick = self.tick.checked_add(1).ok_or(Error::Exhausted)?;
        let distance = MAX_SPEED / TICK_HZ as f32;
        for session in self.sessions.values_mut() {
            if let Some(input) = session.pending.take() {
                let entity = self
                    .entities
                    .get_mut(&session.entity)
                    .expect("active session must own an entity");
                entity.position.x = (entity.position.x + input.direction.x * distance)
                    .clamp(-WORLD_BOUND, WORLD_BOUND);
                entity.position.y = (entity.position.y + input.direction.y * distance)
                    .clamp(-WORLD_BOUND, WORLD_BOUND);
                entity.position.z = (entity.position.z + input.direction.z * distance)
                    .clamp(-WORLD_BOUND, WORLD_BOUND);
                session.last_seq = input.seq;
            }
        }
        Ok(())
    }

    /// Build a full observer snapshot with dimension filtering and hysteresis.
    /// This bounded linear scan is separate from packet acknowledgement and
    /// prioritization; production replication requires a spatial index.
    pub fn snapshot(&mut self, session: SessionId) -> Result<Snapshot, Error> {
        let session = self
            .sessions
            .get_mut(&session)
            .ok_or(Error::UnknownSession)?;
        let origin = self
            .entities
            .get(&session.entity)
            .expect("active session must own an entity");
        let entities: Vec<_> = self
            .entities
            .values()
            .filter(|entity| {
                let radius = if session.visible.contains(&entity.id) {
                    LEAVE_RADIUS
                } else {
                    ENTER_RADIUS
                };
                entity.dimension == origin.dimension
                    && entity.position.distance_squared(origin.position)
                        <= f64::from(radius).powi(2)
            })
            .copied()
            .collect();
        let next: BTreeSet<_> = entities.iter().map(|entity| entity.id).collect();
        let entered = next.difference(&session.visible).copied().collect();
        let left = session.visible.difference(&next).copied().collect();
        session.visible = next;
        Ok(Snapshot {
            tick: self.tick,
            self_entity: session.entity,
            last_processed_input: session.last_seq,
            entities,
            entered,
            left,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn x(value: f32) -> Vec3 {
        Vec3 {
            x: value,
            y: 0.0,
            z: 0.0,
        }
    }
    fn input(seq: u64, sign: f32) -> Input {
        Input {
            seq,
            direction: x(sign),
        }
    }
    fn own_entity(snapshot: &Snapshot) -> Entity {
        *snapshot
            .entities
            .iter()
            .find(|entity| entity.id == snapshot.self_entity)
            .unwrap()
    }
    fn move_ticks(world: &mut World, session: SessionId, first_seq: u64, count: u64, sign: f32) {
        for seq in first_seq..first_seq + count {
            world.submit(session, input(seq, sign)).unwrap();
            world.step().unwrap();
        }
    }

    #[test]
    fn flood_cannot_accelerate_movement_and_latest_intent_wins() {
        let mut world = World::default();
        let session = world.connect(1, x(0.0), 0).unwrap();
        for seq in 1..100 {
            world.submit(session, input(seq, -1.0)).unwrap();
        }
        world.submit(session, input(100, 1.0)).unwrap();
        world.step().unwrap();
        let snapshot = world.snapshot(session).unwrap();
        assert!((own_entity(&snapshot).position.x - MAX_SPEED / TICK_HZ as f32).abs() < 0.0001);
        assert_eq!(snapshot.last_processed_input, 100);
    }

    #[test]
    fn duplicate_stale_and_zero_sequences_are_rejected() {
        let mut world = World::default();
        let session = world.connect(1, x(0.0), 0).unwrap();
        assert_eq!(world.submit(session, input(0, 1.0)), Err(Error::StaleInput));
        world.submit(session, input(5, 1.0)).unwrap();
        for seq in [5, 4] {
            assert_eq!(
                world.submit(session, input(seq, 1.0)),
                Err(Error::StaleInput)
            );
        }
        world.step().unwrap();
        for seq in [5, 3] {
            assert_eq!(
                world.submit(session, input(seq, 1.0)),
                Err(Error::StaleInput)
            );
        }
        world.submit(session, input(6, 1.0)).unwrap();
    }

    #[test]
    fn invalid_input_does_not_replace_pending_movement_or_consume_sequence() {
        let mut world = World::default();
        let session = world.connect(1, x(0.0), 0).unwrap();
        world.submit(session, input(1, 1.0)).unwrap();
        for direction in [
            x(f32::NAN),
            x(f32::INFINITY),
            x(f32::NEG_INFINITY),
            x(f32::MAX),
            x(1.01),
            Vec3 {
                x: 1.0,
                y: 1.0,
                z: 0.0,
            },
        ] {
            assert_eq!(
                world.submit(session, Input { seq: 2, direction }),
                Err(Error::InvalidInput)
            );
        }
        world.step().unwrap();
        let snapshot = world.snapshot(session).unwrap();
        assert_eq!(snapshot.last_processed_input, 1);
        assert!(own_entity(&snapshot).position.x > 0.0);
        world.submit(session, input(2, 0.0)).unwrap();
    }

    #[test]
    fn missing_input_does_not_repeat_previous_motion() {
        let mut world = World::default();
        let session = world.connect(1, x(0.0), 0).unwrap();
        move_ticks(&mut world, session, 1, 1, 1.0);
        let initial = world.snapshot(session).unwrap();
        for _ in 0..TICK_HZ {
            world.step().unwrap();
        }
        let later = world.snapshot(session).unwrap();
        assert_eq!(own_entity(&initial), own_entity(&later));
        assert_eq!(later.last_processed_input, 1);
        assert_eq!(later.tick, u64::from(TICK_HZ) + 1);
    }

    #[test]
    fn capacity_is_enforced_and_disconnect_releases_it_without_id_reuse() {
        let mut world = World::with_capacity(1);
        assert_eq!(world.max_players(), 1);
        let first = world.connect(1, x(0.0), 0).unwrap();
        let first_id = world.snapshot(first).unwrap().self_entity;
        assert_eq!(world.connect(1, x(0.0), 0), Err(Error::AlreadyConnected));
        assert_eq!(world.connect(2, x(0.0), 0), Err(Error::CapacityReached));
        assert_eq!(world.active_players(), 1);
        world.disconnect(first).unwrap();
        assert_eq!(world.active_players(), 0);
        let replacement = world.connect(1, x(0.0), 0).unwrap();
        assert_ne!(first, replacement);
        assert!(world.snapshot(replacement).unwrap().self_entity.get() > first_id.get());
        assert_eq!(world.disconnect(first), Err(Error::UnknownSession));
        assert_eq!(world.snapshot(first), Err(Error::UnknownSession));
        assert_eq!(
            world.submit(first, input(1, 1.0)),
            Err(Error::UnknownSession)
        );
    }

    #[test]
    fn zero_capacity_world_is_closed() {
        let mut world = World::with_capacity(0);
        assert_eq!(world.connect(1, x(0.0), 0), Err(Error::CapacityReached));
        assert_eq!(world.active_players(), 0);
    }

    #[test]
    fn dimensions_and_disconnect_are_isolated() {
        let mut world = World::default();
        let a = world.connect(1, x(0.0), 0).unwrap();
        let b = world.connect(2, x(1.0), 0).unwrap();
        let c = world.connect(3, x(1.0), 1).unwrap();
        assert_eq!(world.snapshot(a).unwrap().entities.len(), 2);
        assert_eq!(world.snapshot(c).unwrap().entities.len(), 1);
        let bid = world.snapshot(b).unwrap().self_entity;
        world.disconnect(b).unwrap();
        let snapshot = world.snapshot(a).unwrap();
        assert_eq!(snapshot.entities.len(), 1);
        assert_eq!(snapshot.left, vec![bid]);
        assert!(world.snapshot(a).unwrap().left.is_empty());
    }

    #[test]
    fn hysteresis_requires_crossing_leave_and_reenter_boundaries() {
        let mut world = World::default();
        let a = world.connect(1, x(0.0), 0).unwrap();
        let b = world.connect(2, x(99.0), 0).unwrap();
        assert_eq!(world.snapshot(a).unwrap().entities.len(), 2);
        move_ticks(&mut world, b, 1, 40, 1.0);
        let in_band = world.snapshot(a).unwrap();
        assert_eq!(in_band.entities.len(), 2);
        assert!(in_band.entered.is_empty());
        assert!(in_band.left.is_empty());
        move_ticks(&mut world, b, 41, 60, 1.0);
        assert_eq!(world.snapshot(a).unwrap().entities.len(), 1);
        move_ticks(&mut world, b, 101, 60, -1.0);
        assert_eq!(world.snapshot(a).unwrap().entities.len(), 1);
        move_ticks(&mut world, b, 161, 40, -1.0);
        assert_eq!(world.snapshot(a).unwrap().entities.len(), 2);
    }

    #[test]
    fn each_observer_has_independent_visibility_history() {
        let mut world = World::default();
        let a = world.connect(1, x(0.0), 0).unwrap();
        let b = world.connect(2, x(1.0), 0).unwrap();
        assert_eq!(world.snapshot(a).unwrap().entered.len(), 2);
        assert!(world.snapshot(a).unwrap().entered.is_empty());
        assert_eq!(world.snapshot(b).unwrap().entered.len(), 2);
        assert!(world.snapshot(b).unwrap().entered.is_empty());
    }

    #[test]
    fn invalid_spawns_do_not_allocate_players() {
        let mut world = World::default();
        for position in [
            x(f32::NAN),
            x(f32::INFINITY),
            x(WORLD_BOUND + 1.0),
            x(-WORLD_BOUND - 1.0),
            Vec3 {
                x: 0.0,
                y: f32::NAN,
                z: 0.0,
            },
        ] {
            assert_eq!(world.connect(1, position, 0), Err(Error::InvalidSpawn));
        }
        assert_eq!(world.active_players(), 0);
        let session = world.connect(1, x(0.0), 0).unwrap();
        assert_eq!(world.snapshot(session).unwrap().self_entity.get(), 1);
    }

    #[test]
    fn movement_stays_inside_world_boundary() {
        let mut world = World::default();
        let positive = world.connect(1, x(WORLD_BOUND), 0).unwrap();
        let negative = world.connect(2, x(-WORLD_BOUND), 0).unwrap();
        move_ticks(&mut world, positive, 1, 5, 1.0);
        move_ticks(&mut world, negative, 1, 5, -1.0);
        assert_eq!(
            own_entity(&world.snapshot(positive).unwrap()).position.x,
            WORLD_BOUND
        );
        assert_eq!(
            own_entity(&world.snapshot(negative).unwrap()).position.x,
            -WORLD_BOUND
        );
    }

    #[test]
    fn counter_exhaustion_fails_without_partial_state_changes() {
        let mut world = World {
            next_id: u64::MAX,
            ..World::default()
        };
        assert_eq!(world.connect(1, x(0.0), 0), Err(Error::Exhausted));
        assert_eq!(world.active_players(), 0);
        world.next_id = 0;
        let session = world.connect(1, x(0.0), 0).unwrap();
        world.submit(session, input(1, 1.0)).unwrap();
        world.tick = u64::MAX;
        let before = world.snapshot(session).unwrap();
        assert_eq!(world.step(), Err(Error::Exhausted));
        let after = world.snapshot(session).unwrap();
        assert_eq!(before.tick, after.tick);
        assert_eq!(before.entities, after.entities);
        assert_eq!(before.last_processed_input, after.last_processed_input);
    }

    #[test]
    fn replay_is_reproducible_for_same_inputs_in_same_executable() {
        fn replay() -> Snapshot {
            let mut world = World::default();
            let a = world.connect(1, x(0.0), 0).unwrap();
            let b = world.connect(2, x(10.0), 0).unwrap();
            for seq in 1..=u64::from(TICK_HZ) {
                world.submit(a, input(seq, 1.0)).unwrap();
                world.submit(b, input(seq, -1.0)).unwrap();
                world.step().unwrap();
            }
            world.snapshot(a).unwrap()
        }
        assert_eq!(replay(), replay());
    }

    #[test]
    fn supports_128_logical_players_without_performance_claims() {
        let mut world = World::default();
        let players: Vec<_> = (0..128)
            .map(|account| world.connect(account, x(0.0), 0).unwrap())
            .collect();
        assert_eq!(world.connect(129, x(0.0), 0), Err(Error::CapacityReached));
        for session in &players {
            world.submit(*session, input(1, 1.0)).unwrap();
        }
        world.step().unwrap();
        for session in players {
            let snapshot = world.snapshot(session).unwrap();
            assert_eq!(snapshot.entities.len(), 128);
            assert_eq!(snapshot.last_processed_input, 1);
        }
    }

    #[test]
    fn wire_entity_ids_must_be_nonzero() {
        assert_eq!(EntityId::from_raw(0), None);
        assert_eq!(EntityId::from_raw(1).unwrap().get(), 1);
        assert_eq!(EntityId::from_raw(u64::MAX).unwrap().get(), u64::MAX);
    }
}
