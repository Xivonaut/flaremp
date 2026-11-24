use std::collections::BTreeMap;

pub const TICK_HZ: u32 = 30;
pub const MAX_PLAYERS: usize = 128;
pub const MAX_ENTITIES: usize = 10_000;
pub const MAX_SPEED: f32 = 6.0;
pub const WORLD_LIMIT: f32 = 20_000.0;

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
    pending: Option<Input>,
}

#[derive(Default)]
pub struct World {
    tick: u64,
    next_id: u64,
    entities: BTreeMap<EntityId, Entity>,
    sessions: BTreeMap<SessionId, PlayerSession>,
}

impl World {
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
        if self.sessions.len() >= MAX_PLAYERS {
            return Err(WorldError::Capacity);
        }
        if self
            .sessions
            .values()
            .any(|p| p.account == account || p.connection == connection || p.character == character)
        {
            return Err(WorldError::DuplicateLogin);
        }
        let session = SessionId(self.allocate()?);
        let entity = self.spawn(EntityKind::Player, dimension, position)?;
        self.sessions.insert(
            session,
            PlayerSession {
                account,
                connection,
                character,
                entity,
                last_applied_input: 0,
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

    pub fn move_input(&mut self, session: SessionId, input: Input) -> Result<(), WorldError> {
        let player = self
            .sessions
            .get_mut(&session)
            .ok_or(WorldError::UnknownSession)?;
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
        self.tick = self.tick.checked_add(1).expect("simulation tick exhausted");
        for player in self.sessions.values_mut() {
            if let Some(input) = player.pending.take() {
                let entity = self
                    .entities
                    .get_mut(&player.entity)
                    .expect("active player entity");
                entity.position = advance_position(entity.position, input)
                    .expect("validated world position and input");
                player.last_applied_input = input.sequence;
            }
        }
    }

    pub fn leave(&mut self, session: SessionId) -> Result<(), WorldError> {
        let player = self
            .sessions
            .remove(&session)
            .ok_or(WorldError::UnknownSession)?;
        self.entities.remove(&player.entity);
        Ok(())
    }
}
