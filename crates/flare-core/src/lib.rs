use std::collections::BTreeMap;

mod checkpoint;
mod population;
pub use checkpoint::{
    CheckpointCapture, CheckpointChange, CheckpointDiff, CheckpointEntity, CheckpointError,
    CorrectionError, CorrectionPlan, CorrectionReceipt, SpatialCorrection, MAX_CHECKPOINT_BYTES,
    MAX_CORRECTION_ENTITIES,
};
pub use population::{
    population_byte_limit, CharacterRecord, PopulationCapture, PopulationCheckpoint,
    PopulationError, MAX_POPULATION_BYTES,
};

pub const TICK_HZ: u32 = 30;
pub const MAX_PLAYERS: usize = 128;
/// Explicit opt-in ceiling for the next original single-world fixture stage.
/// MAX_PLAYERS remains the default and legacy fixture contract.
pub const MAX_EXPERIMENTAL_PLAYERS: usize = 256;
pub const MAX_ENTITIES: usize = 10_000;
pub const MAX_SPEED: f32 = 6.0;
pub const WORLD_LIMIT: f32 = 20_000.0;
pub const MAX_OWNERSHIP_TICKS: u64 = 300;
pub const OWNERSHIP_RADIUS: f32 = 180.0;

/// Trusted, immutable per-world admission limit. Never selected by a client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerCapacity(usize);

impl PlayerCapacity {
    pub fn new(players: usize) -> Result<Self, WorldError> {
        if (1..=MAX_EXPERIMENTAL_PLAYERS).contains(&players) {
            Ok(Self(players))
        } else {
            Err(WorldError::Capacity)
        }
    }

    pub const fn get(self) -> usize {
        self.0
    }
}

impl Default for PlayerCapacity {
    fn default() -> Self {
        Self(MAX_PLAYERS)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn distance_squared(self, other: Self) -> f32 {
        (self.x - other.x).powi(2) + (self.y - other.y).powi(2) + (self.z - other.z).powi(2)
    }

    fn valid_position(self) -> bool {
        [self.x, self.y, self.z]
            .iter()
            .all(|v| v.is_finite() && v.abs() <= WORLD_LIMIT)
    }
}

macro_rules! id {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
        pub struct $name(pub u64);
    };
}
id!(AccountId);
id!(ConnectionId);
id!(SessionId);
id!(CharacterId);
id!(EntityId);
id!(OwnershipGeneration);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntityKind {
    Player,
    Vehicle,
    Npc,
    Object,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entity {
    pub id: EntityId,
    pub kind: EntityKind,
    pub dimension: u32,
    pub position: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    pub sequence: u64,
    pub x: f32,
    pub y: f32,
}

impl Input {
    fn valid_axes(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.x.abs() <= 1.0 && self.y.abs() <= 1.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorldError {
    Capacity,
    DuplicateLogin,
    UnknownSession,
    InvalidPosition,
    InvalidInput,
    StaleInput,
    IdExhausted,
    UnknownEntity,
    NotDelegatable,
    StaleOwnership,
    WrongOwner,
    InvalidLease,
    IneligibleOwner,
    GenerationExhausted,
    SessionSuspended,
    SessionAlreadyActive,
    IdentityMismatch,
}

/// Pure movement step shared by the authoritative simulation and the original client fixture.
/// This does not grant a client authority over position or input acceptance.
pub fn advance_position(position: Vec3, input: Input) -> Result<Vec3, WorldError> {
    if !position.valid_position() {
        return Err(WorldError::InvalidPosition);
    }
    if !input.valid_axes() {
        return Err(WorldError::InvalidInput);
    }
    let length = (input.x * input.x + input.y * input.y).sqrt().max(1.0);
    let distance = MAX_SPEED / TICK_HZ as f32;
    Ok(Vec3::new(
        (position.x + input.x / length * distance).clamp(-WORLD_LIMIT, WORLD_LIMIT),
        (position.y + input.y / length * distance).clamp(-WORLD_LIMIT, WORLD_LIMIT),
        position.z,
    ))
}

#[derive(Clone, Copy, Debug)]
pub struct PlayerSession {
    pub account: AccountId,
    pub connection: ConnectionId,
    pub character: CharacterId,
    pub entity: EntityId,
    pub last_applied_input: u64,
    pub connected: bool,
    pending: Option<Input>,
}

/// A server-issued local movement lease for a synthetic vehicle or NPC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnershipLease {
    pub generation: OwnershipGeneration,
    pub owner: Option<SessionId>,
    pub expires_at_tick: Option<u64>,
    pub last_applied_input: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OwnedInput {
    pub entity: EntityId,
    pub generation: OwnershipGeneration,
    pub input: Input,
}

struct LeaseState {
    lease: OwnershipLease,
    pending: Option<Input>,
}

impl LeaseState {
    fn server_owned() -> Self {
        Self {
            lease: OwnershipLease {
                generation: OwnershipGeneration(1),
                owner: None,
                expires_at_tick: None,
                last_applied_input: 0,
            },
            pending: None,
        }
    }

    fn revoke(&mut self) {
        // Exhausted generations are permanently server-owned; no new lease can be assigned.
        self.lease.generation.0 = self.lease.generation.0.saturating_add(1);
        self.lease.owner = None;
        self.lease.expires_at_tick = None;
        self.lease.last_applied_input = 0;
        self.pending = None;
    }
}

#[derive(Default)]
pub struct World {
    capacity: PlayerCapacity,
    tick: u64,
    next_id: u64,
    entities: BTreeMap<EntityId, Entity>,
    sessions: BTreeMap<SessionId, PlayerSession>,
    leases: BTreeMap<EntityId, LeaseState>,
}

impl World {
    pub fn with_player_capacity(capacity: PlayerCapacity) -> Self {
        Self {
            capacity,
            ..Self::default()
        }
    }

    pub fn player_capacity(&self) -> PlayerCapacity {
        self.capacity
    }

    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    fn allocate(&mut self) -> Result<u64, WorldError> {
        self.next_id = self.next_id.checked_add(1).ok_or(WorldError::IdExhausted)?;
        Ok(self.next_id)
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn entities(&self) -> &BTreeMap<EntityId, Entity> {
        &self.entities
    }

    pub fn session(&self, id: SessionId) -> Option<&PlayerSession> {
        self.sessions.get(&id)
    }

    pub fn join(
        &mut self,
        account: AccountId,
        connection: ConnectionId,
        character: CharacterId,
        dimension: u32,
        position: Vec3,
    ) -> Result<SessionId, WorldError> {
        if self.sessions.len() >= self.capacity.get() {
            return Err(WorldError::Capacity);
        }
        if self
            .sessions
            .values()
            .any(|p| p.account == account || p.connection == connection || p.character == character)
        {
            return Err(WorldError::DuplicateLogin);
        }
        // Admission is one transaction: failed validation/capacity must not
        // consume half of the two required identities.
        if !position.valid_position() {
            return Err(WorldError::InvalidPosition);
        }
        if self.entities.len() >= MAX_ENTITIES {
            return Err(WorldError::Capacity);
        }
        let end = self.next_id.checked_add(2).ok_or(WorldError::IdExhausted)?;
        let session = SessionId(end - 1);
        let entity = EntityId(end);
        self.next_id = end;
        self.entities.insert(
            entity,
            Entity {
                id: entity,
                kind: EntityKind::Player,
                dimension,
                position,
            },
        );
        self.sessions.insert(
            session,
            PlayerSession {
                account,
                connection,
                character,
                entity,
                last_applied_input: 0,
                connected: true,
                pending: None,
            },
        );
        Ok(session)
    }

    fn spawn(
        &mut self,
        kind: EntityKind,
        dimension: u32,
        position: Vec3,
    ) -> Result<EntityId, WorldError> {
        if !position.valid_position() {
            return Err(WorldError::InvalidPosition);
        }
        if self.entities.len() >= MAX_ENTITIES {
            return Err(WorldError::Capacity);
        }
        let id = EntityId(self.allocate()?);
        self.entities.insert(
            id,
            Entity {
                id,
                kind,
                dimension,
                position,
            },
        );
        Ok(id)
    }

    pub fn spawn_object(&mut self, dimension: u32, position: Vec3) -> Result<EntityId, WorldError> {
        self.spawn(EntityKind::Object, dimension, position)
    }

    /// Trusted server-side creation, restricted to original dynamic fixture kinds.
    pub fn spawn_dynamic(
        &mut self,
        kind: EntityKind,
        dimension: u32,
        position: Vec3,
    ) -> Result<EntityId, WorldError> {
        if !matches!(kind, EntityKind::Vehicle | EntityKind::Npc) {
            return Err(WorldError::NotDelegatable);
        }
        let id = self.spawn(kind, dimension, position)?;
        self.leases.insert(id, LeaseState::server_owned());
        Ok(id)
    }

    pub fn ownership(&self, entity: EntityId) -> Option<OwnershipLease> {
        self.leases.get(&entity).map(|state| state.lease)
    }

    fn eligible_owner(&self, entity: EntityId, session: SessionId) -> bool {
        let Some(target) = self.entities.get(&entity) else {
            return false;
        };
        let Some(player) = self
            .sessions
            .get(&session)
            .filter(|session| session.connected)
            .and_then(|session| self.entities.get(&session.entity))
        else {
            return false;
        };
        target.dimension == player.dimension
            && target.position.distance_squared(player.position)
                <= OWNERSHIP_RADIUS * OWNERSHIP_RADIUS
    }

    /// Trusted single-writer handover. Expected generation acts as a compare-and-set fence.
    /// Every assignment (including a same-owner renewal) establishes a new input sequence space.
    pub fn assign_owner(
        &mut self,
        entity: EntityId,
        expected: OwnershipGeneration,
        owner: SessionId,
        ttl_ticks: u64,
    ) -> Result<OwnershipLease, WorldError> {
        if !self.entities.contains_key(&entity) {
            return Err(WorldError::UnknownEntity);
        }
        let current = self.ownership(entity).ok_or(WorldError::NotDelegatable)?;
        if current.generation != expected {
            return Err(WorldError::StaleOwnership);
        }
        if !(1..=MAX_OWNERSHIP_TICKS).contains(&ttl_ticks) {
            return Err(WorldError::InvalidLease);
        }
        if !self.eligible_owner(entity, owner) {
            return Err(WorldError::IneligibleOwner);
        }
        let generation = OwnershipGeneration(
            expected
                .0
                .checked_add(1)
                .ok_or(WorldError::GenerationExhausted)?,
        );
        let expires_at_tick = self
            .tick
            .checked_add(ttl_ticks)
            .ok_or(WorldError::InvalidLease)?;
        let state = self
            .leases
            .get_mut(&entity)
            .expect("validated dynamic entity");
        state.lease = OwnershipLease {
            generation,
            owner: Some(owner),
            expires_at_tick: Some(expires_at_tick),
            last_applied_input: 0,
        };
        state.pending = None;
        Ok(state.lease)
    }

    pub fn revoke_owner(
        &mut self,
        entity: EntityId,
        expected: OwnershipGeneration,
    ) -> Result<OwnershipLease, WorldError> {
        if !self.entities.contains_key(&entity) {
            return Err(WorldError::UnknownEntity);
        }
        let state = self
            .leases
            .get_mut(&entity)
            .ok_or(WorldError::NotDelegatable)?;
        if state.lease.generation != expected {
            return Err(WorldError::StaleOwnership);
        }
        if state.lease.owner.is_some() {
            state.revoke();
        }
        Ok(state.lease)
    }

    /// Only a session-bound endpoint may nominate a movement input. No position is accepted.
    pub fn move_owned_input(
        &mut self,
        session: SessionId,
        command: OwnedInput,
    ) -> Result<(), WorldError> {
        let player = self
            .sessions
            .get(&session)
            .ok_or(WorldError::UnknownSession)?;
        if !player.connected {
            return Err(WorldError::SessionSuspended);
        }
        if !self.entities.contains_key(&command.entity) {
            return Err(WorldError::UnknownEntity);
        }
        let current = self
            .ownership(command.entity)
            .ok_or(WorldError::NotDelegatable)?;
        if current.generation != command.generation {
            return Err(WorldError::StaleOwnership);
        }
        if current.owner != Some(session) {
            return Err(WorldError::WrongOwner);
        }
        if current
            .expires_at_tick
            .is_none_or(|expiry| self.tick >= expiry)
            || !self.eligible_owner(command.entity, session)
        {
            return Err(WorldError::IneligibleOwner);
        }
        if !command.input.valid_axes() {
            return Err(WorldError::InvalidInput);
        }
        let state = self
            .leases
            .get_mut(&command.entity)
            .expect("validated lease");
        let latest = state
            .pending
            .map_or(state.lease.last_applied_input, |pending| pending.sequence);
        if command.input.sequence <= latest {
            return Err(WorldError::StaleInput);
        }
        state.pending = Some(command.input);
        Ok(())
    }

    /// Trusted server-side despawn. Player entities remain session-owned.
    pub fn despawn_non_player(&mut self, entity: EntityId) -> Result<(), WorldError> {
        let target = self
            .entities
            .get(&entity)
            .ok_or(WorldError::UnknownEntity)?;
        if target.kind == EntityKind::Player {
            return Err(WorldError::NotDelegatable);
        }
        self.leases.remove(&entity);
        self.entities.remove(&entity);
        Ok(())
    }

    pub fn move_input(&mut self, session: SessionId, input: Input) -> Result<(), WorldError> {
        let player = self
            .sessions
            .get_mut(&session)
            .ok_or(WorldError::UnknownSession)?;
        if !player.connected {
            return Err(WorldError::SessionSuspended);
        }
        if !input.valid_axes() {
            return Err(WorldError::InvalidInput);
        }
        let latest = player
            .pending
            .map_or(player.last_applied_input, |p| p.sequence);
        if input.sequence <= latest {
            return Err(WorldError::StaleInput);
        }
        player.pending = Some(input);
        Ok(())
    }

    pub fn step(&mut self) {
        self.step_with_input_count();
    }

    /// Advance the same authoritative step and return the number of actual
    /// player movement inputs applied (not queued or superseded sequences).
    /// Dynamic ownership inputs are intentionally excluded from this counter.
    pub fn step_with_input_count(&mut self) -> usize {
        self.tick = self.tick.checked_add(1).expect("simulation tick exhausted");
        let mut applied = 0;
        for player in self.sessions.values_mut() {
            if let Some(input) = player.pending.take() {
                let entity = self
                    .entities
                    .get_mut(&player.entity)
                    .expect("active player entity");
                entity.position = advance_position(entity.position, input)
                    .expect("validated world position and input");
                player.last_applied_input = input.sequence;
                applied += 1;
            }
        }
        for (&id, state) in &mut self.leases {
            let Some(owner) = state.lease.owner else {
                continue;
            };
            let entity = self.entities.get(&id).expect("lease entity exists");
            let eligible = self
                .sessions
                .get(&owner)
                .filter(|session| session.connected)
                .and_then(|session| self.entities.get(&session.entity))
                .is_some_and(|player| {
                    player.dimension == entity.dimension
                        && player.position.distance_squared(entity.position)
                            <= OWNERSHIP_RADIUS * OWNERSHIP_RADIUS
                });
            if !eligible
                || state
                    .lease
                    .expires_at_tick
                    .is_none_or(|expiry| self.tick > expiry)
            {
                state.revoke();
                continue;
            }
            if let Some(input) = state.pending.take() {
                let entity = self.entities.get_mut(&id).expect("lease entity exists");
                entity.position =
                    advance_position(entity.position, input).expect("validated owned input");
                state.lease.last_applied_input = input.sequence;
            }
            // A lease granted at t with TTL 1 permits exactly simulation step t+1.
            if state
                .lease
                .expires_at_tick
                .is_some_and(|expiry| self.tick >= expiry)
            {
                state.revoke();
            }
        }
        applied
    }

    /// Disconnect a trusted local session without despawning its player entity.
    /// Discard unapplied movement and revoke every dynamic lease immediately.
    pub fn suspend_session(&mut self, session: SessionId) -> Result<(), WorldError> {
        let player = self
            .sessions
            .get_mut(&session)
            .ok_or(WorldError::UnknownSession)?;
        if !player.connected {
            return Err(WorldError::SessionSuspended);
        }
        player.connected = false;
        player.pending = None;
        self.revoke_session_leases(session);
        Ok(())
    }

    /// Only trusted host code may rebind an already-authorized fixture identity.
    /// Preserve the entity and the last applied input sequence, never pending inputs.
    pub fn resume_session(
        &mut self,
        session: SessionId,
        account: AccountId,
        character: CharacterId,
        connection: ConnectionId,
    ) -> Result<(), WorldError> {
        let player = self
            .sessions
            .get(&session)
            .ok_or(WorldError::UnknownSession)?;
        if player.account != account || player.character != character {
            return Err(WorldError::IdentityMismatch);
        }
        if player.connected {
            return Err(WorldError::SessionAlreadyActive);
        }
        if self.sessions.values().any(|p| p.connection == connection) {
            return Err(WorldError::DuplicateLogin);
        }
        let player = self.sessions.get_mut(&session).expect("validated session");
        player.connection = connection;
        player.connected = true;
        Ok(())
    }

    fn revoke_session_leases(&mut self, session: SessionId) {
        for state in self.leases.values_mut() {
            if state.lease.owner == Some(session) {
                state.revoke();
            }
        }
    }

    pub fn leave(&mut self, session: SessionId) -> Result<(), WorldError> {
        let player = self
            .sessions
            .remove(&session)
            .ok_or(WorldError::UnknownSession)?;
        self.entities.remove(&player.entity);
        self.revoke_session_leases(session);
        Ok(())
    }
}
