//! Local synthetic replay precursor. No live capture, file parser, socket or game adapter.
use flare_core::{
    AccountId, CharacterId, ConnectionId, Entity, Input, SessionId, Vec3, World, WorldError,
    MAX_ENTITIES, MAX_PLAYERS,
};
use flare_protocol::{decode_snapshot, encode_snapshot};
use flare_sync::{ApplyStatus, ClientReplica, ClientView, SpatialIndex};

pub const MAX_REPLAY_TICKS: usize = 120;
pub const MAX_INPUTS_PER_TICK: usize = MAX_PLAYERS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setup {
    pub players: usize,
    pub entities: usize,
    pub clustered: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Movement {
    pub player_slot: usize,
    pub input: Input,
}

/// Explicit local observer delivery decisions; no network operation is performed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Delivery {
    #[default]
    Immediate,
    DropSnapshot,
    DropAcknowledgement,
    Resync,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Receipt {
    pub status: Option<ApplyStatus>,
    pub acknowledged: bool,
    pub latest_tick: Option<u64>,
    pub visible: Vec<Entity>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Observation {
    pub tick: u64,
    pub outcomes: Vec<Result<(), WorldError>>,
    pub players: Vec<Entity>,
    /// Exact encoded application frame for observer slot 0, not wire traffic.
    pub observer_frame: Vec<u8>,
    pub receipt: Receipt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayError {
    InvalidSetup,
    InvalidSlot,
    TooManyInputs,
    Full,
    UnexpectedSimulationResult,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difference {
    Tick,
    InputOutcome,
    PlayerState,
    ObserverFrame,
    ObserverReceipt,
    Length,
    Setup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Divergence {
    pub tick: u64,
    pub difference: Difference,
}

struct Simulation {
    world: World,
    sessions: Vec<SessionId>,
    observer: ClientReplica,
    view: ClientView,
}

impl Simulation {
    fn new(setup: Setup) -> Result<Self, ReplayError> {
        if !(1..=MAX_PLAYERS).contains(&setup.players)
            || setup.entities < setup.players
            || setup.entities > MAX_ENTITIES
        {
            return Err(ReplayError::InvalidSetup);
        }
        let mut world = World::default();
        let spacing = if setup.clustered { 1.0 } else { 100.0 };
        let position =
            |i: usize| Vec3::new((i % 100) as f32 * spacing, (i / 100) as f32 * spacing, 0.0);
        let mut sessions = Vec::with_capacity(setup.players);
        for i in 0..setup.players {
            let id = i as u64 + 1;
            let at = if setup.clustered {
                i
            } else {
                i * setup.entities / setup.players
            };
            sessions.push(
                world
                    .join(
                        AccountId(id),
                        ConnectionId(id),
                        CharacterId(id),
                        0,
                        position(at),
                    )
                    .map_err(|_| ReplayError::UnexpectedSimulationResult)?,
            );
        }
        for i in setup.players..setup.entities {
            world
                .spawn_object(0, position(i))
                .map_err(|_| ReplayError::UnexpectedSimulationResult)?;
        }
        Ok(Self {
            world,
            sessions,
            observer: ClientReplica::default(),
            view: ClientView::default(),
        })
    }

    fn advance(
        &mut self,
        movements: &[Movement],
        delivery: Delivery,
    ) -> Result<Observation, ReplayError> {
        if movements.len() > MAX_INPUTS_PER_TICK {
            return Err(ReplayError::TooManyInputs);
        }
        if movements
            .iter()
            .any(|movement| movement.player_slot >= self.sessions.len())
        {
            return Err(ReplayError::InvalidSlot);
        }
        let outcomes = movements
            .iter()
            .map(|m| self.world.move_input(self.sessions[m.player_slot], m.input))
            .collect();
        self.world.step();
        let players = self
            .sessions
            .iter()
            .map(|id| {
                self.world.entities()[&self.world.session(*id).expect("fixture session").entity]
            })
            .collect();
        if delivery == Delivery::Resync {
            self.view = ClientView::default();
            self.observer.request_resync();
        }
        let snapshot = self
            .observer
            .snapshot(&SpatialIndex::build(&self.world), self.sessions[0])
            .ok_or(ReplayError::UnexpectedSimulationResult)?;
        let observer_frame =
            encode_snapshot(&snapshot).map_err(|_| ReplayError::UnexpectedSimulationResult)?;
        let mut status = None;
        let mut acknowledged = false;
        if delivery != Delivery::DropSnapshot {
            let decoded = decode_snapshot(&observer_frame)
                .map_err(|_| ReplayError::UnexpectedSimulationResult)?;
            let applied = self.view.apply_status(&decoded);
            status = Some(applied);
            if applied == ApplyStatus::Applied && delivery != Delivery::DropAcknowledgement {
                acknowledged = self.observer.acknowledge(decoded.tick);
                if !acknowledged {
                    return Err(ReplayError::UnexpectedSimulationResult);
                }
            }
        }
        let receipt = Receipt {
            status,
            acknowledged,
            latest_tick: self.view.latest_tick(),
            visible: self
                .view
                .entities()
                .map(|entities| entities.values().copied().collect())
                .unwrap_or_default(),
        };
        Ok(Observation {
            tick: self.world.tick(),
            outcomes,
            players,
            observer_frame,
            receipt,
        })
    }
}

struct RecordedTick {
    movements: Vec<Movement>,
    delivery: Delivery,
    observation: Observation,
}

/// A fresh owned simulation and bounded in-memory trace. The caller supplies only
/// synthetic movement inputs; invalid inputs retain the normal server validation outcome.
pub struct ReplayTape {
    setup: Setup,
    simulation: Simulation,
    records: Vec<RecordedTick>,
}

impl ReplayTape {
    pub fn new(setup: Setup) -> Result<Self, ReplayError> {
        Ok(Self {
            setup,
            simulation: Simulation::new(setup)?,
            records: Vec::new(),
        })
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
    pub fn observation(&self, index: usize) -> Option<&Observation> {
        self.records.get(index).map(|r| &r.observation)
    }

    pub fn record(&mut self, movements: &[Movement]) -> Result<&Observation, ReplayError> {
        self.record_delivery(movements, Delivery::Immediate)
    }

    pub fn record_delivery(
        &mut self,
        movements: &[Movement],
        delivery: Delivery,
    ) -> Result<&Observation, ReplayError> {
        if self.records.len() == MAX_REPLAY_TICKS {
            return Err(ReplayError::Full);
        }
        let observation = self.simulation.advance(movements, delivery)?;
        self.records.push(RecordedTick {
            movements: movements.to_vec(),
            delivery,
            observation,
        });
        Ok(&self.records.last().expect("just recorded").observation)
    }

    /// Re-run every recorded tick in a fresh world. No imported state or authentication.
    pub fn verify(&self) -> Result<Option<Divergence>, ReplayError> {
        let mut simulation = Simulation::new(self.setup)?;
        for record in &self.records {
            let actual = simulation.advance(&record.movements, record.delivery)?;
            if let Some(difference) = compare_observations(&record.observation, &actual) {
                return Ok(Some(difference));
            }
        }
        Ok(None)
    }

    pub fn compare(&self, other: &Self) -> Option<Divergence> {
        if self.setup != other.setup {
            return Some(Divergence {
                tick: 0,
                difference: Difference::Setup,
            });
        }
        for (a, b) in self.records.iter().zip(&other.records) {
            if let Some(difference) = compare_observations(&a.observation, &b.observation) {
                return Some(difference);
            }
        }
        (self.len() != other.len()).then_some(Divergence {
            tick: self.len().min(other.len()) as u64 + 1,
            difference: Difference::Length,
        })
    }
}

fn compare_observations(a: &Observation, b: &Observation) -> Option<Divergence> {
    let difference = if a.tick != b.tick {
        Difference::Tick
    } else if a.outcomes != b.outcomes {
        Difference::InputOutcome
    } else if a.players != b.players {
        Difference::PlayerState
    } else if a.observer_frame != b.observer_frame {
        Difference::ObserverFrame
    } else if a.receipt != b.receipt {
        Difference::ObserverReceipt
    } else {
        return None;
    };
    Some(Divergence {
        tick: a.tick,
        difference,
    })
}
