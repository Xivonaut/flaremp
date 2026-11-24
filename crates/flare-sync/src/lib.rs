use flare_core::{Entity, EntityId, SessionId, World};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const ENTER_RADIUS: f32 = 180.0;
const EXIT_RADIUS: f32 = 210.0;
const CELL_SIZE: f32 = 210.0;
pub const MAX_VISIBLE: usize = 512;
// At 30 Hz, retain roughly one second of replication history. A delta may
// only reference a baseline younger than this window, even if ACKs stop.
const HISTORY: usize = 32;

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub tick: u64,
    pub baseline: Option<u64>,
    pub last_input: u64,
    pub upserts: Vec<Entity>,
    pub removes: Vec<EntityId>,
}

type State = BTreeMap<EntityId, Entity>;

#[derive(Default)]
pub struct ClientReplica {
    session: Option<SessionId>,
    last_sent: Option<u64>,
    visible: BTreeSet<EntityId>,
    sent: VecDeque<(u64, State)>,
    acknowledged: Option<(u64, State)>,
}

type Cell = (u32, i32, i32);

pub struct SpatialIndex<'world> {
    world: &'world World,
    cells: BTreeMap<Cell, Vec<&'world Entity>>,
}

fn cell(entity: &Entity) -> Cell {
    (
        entity.dimension,
        (entity.position.x / CELL_SIZE).floor() as i32,
        (entity.position.y / CELL_SIZE).floor() as i32,
    )
}

impl<'world> SpatialIndex<'world> {
    pub fn build(world: &'world World) -> Self {
        let mut cells: BTreeMap<Cell, Vec<&Entity>> = BTreeMap::new();
        for entity in world.entities().values() {
            cells.entry(cell(entity)).or_default().push(entity);
        }
        Self { world, cells }
    }

    fn relevant(&self, observer: &Entity, visible: &BTreeSet<EntityId>) -> State {
        let (dimension, x, y) = cell(observer);
        let mut candidates = Vec::new();
        let enter_squared = ENTER_RADIUS * ENTER_RADIUS;
        let exit_squared = EXIT_RADIUS * EXIT_RADIUS;
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(entities) = self.cells.get(&(dimension, x + dx, y + dy)) {
                    for &entity in entities {
                        let distance = observer.position.distance_squared(entity.position);
                        // Only candidates in the hysteresis band need a set lookup.
                        if distance <= enter_squared
                            || (distance <= exit_squared && visible.contains(&entity.id))
                        {
                            candidates.push((distance, entity));
                        }
                    }
                }
            }
        }
        let priority = |a: &(f32, &Entity), b: &(f32, &Entity)| {
            // The controlled player must always be included even on a crowded spawn point.
            (a.1.id != observer.id)
                .cmp(&(b.1.id != observer.id))
                .then_with(|| a.0.total_cmp(&b.0))
                .then_with(|| a.1.id.cmp(&b.1.id))
        };
        if candidates.len() > MAX_VISIBLE {
            candidates.select_nth_unstable_by(MAX_VISIBLE, priority);
            candidates.truncate(MAX_VISIBLE);
        }
        candidates
            .into_iter()
            .map(|(_, entity)| (entity.id, *entity))
            .collect()
    }
}

impl ClientReplica {
    pub fn acknowledge(&mut self, tick: u64) -> bool {
        if self.acknowledged.as_ref().is_some_and(|(t, _)| tick <= *t) {
            return false;
        }
        if let Some((_, state)) = self.sent.iter().find(|(t, _)| *t == tick) {
            self.acknowledged = Some((tick, state.clone()));
            self.sent.retain(|(t, _)| *t > tick);
            return true;
        }
        false
    }

    pub fn snapshot(&mut self, index: &SpatialIndex<'_>, session: SessionId) -> Option<Snapshot> {
        let world = index.world;
        let player = world.session(session)?;
        let observer = world.entities().get(&player.entity)?;
        let tick = world.tick();
        if self.session.is_some_and(|bound| bound != session) {
            return None;
        }
        self.session = Some(session);
        if self.last_sent.is_some_and(|last| last >= tick) {
            return None;
        }
        let current = index.relevant(observer, &self.visible);
        self.visible = current.keys().copied().collect();
        let usable_baseline = self
            .acknowledged
            .as_ref()
            .filter(|(base_tick, _)| tick.saturating_sub(*base_tick) < HISTORY as u64);
        let (baseline, upserts, removes) = if let Some((base_tick, base)) = usable_baseline {
            let upserts = current
                .values()
                .filter(|e| base.get(&e.id) != Some(*e))
                .copied()
                .collect();
            let removes = base
                .keys()
                .filter(|id| !current.contains_key(*id))
                .copied()
                .collect();
            (Some(*base_tick), upserts, removes)
        } else {
            (None, current.values().copied().collect(), Vec::new())
        };
        self.sent.push_back((tick, current));
        self.last_sent = Some(tick);
        while self.sent.len() > HISTORY {
            self.sent.pop_front();
        }
        Some(Snapshot {
            tick,
            baseline,
            last_input: player.last_applied_input,
            upserts,
            removes,
        })
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Discard delta history without unbinding the replica from its session.
    /// The next newer tick sends a full snapshot.
    pub fn request_resync(&mut self) {
        self.acknowledged = None;
        self.sent.clear();
        self.visible.clear();
    }
}

#[derive(Default)]
pub struct ClientView {
    latest: Option<(u64, State)>,
    history: VecDeque<(u64, State)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyStatus {
    Applied,
    Stale,
    MissingBaseline,
    InvalidSnapshot,
}

impl ClientView {
    pub fn entities(&self) -> Option<&State> {
        self.latest.as_ref().map(|(_, state)| state)
    }

    pub fn apply(&mut self, snapshot: &Snapshot) -> bool {
        self.apply_status(snapshot) == ApplyStatus::Applied
    }

    pub fn apply_status(&mut self, snapshot: &Snapshot) -> ApplyStatus {
        if snapshot.upserts.len() > MAX_VISIBLE
            || snapshot.removes.len() > MAX_VISIBLE
            || snapshot.baseline.is_some_and(|base| base >= snapshot.tick)
            || (snapshot.baseline.is_none() && !snapshot.removes.is_empty())
        {
            return ApplyStatus::InvalidSnapshot;
        }
        if self
            .latest
            .as_ref()
            .is_some_and(|(tick, _)| snapshot.tick <= *tick)
        {
            return ApplyStatus::Stale;
        }
        let mut state = match snapshot.baseline {
            None => State::new(),
            Some(baseline) => {
                let Some((_, base)) = self.history.iter().find(|(tick, _)| *tick == baseline)
                else {
                    return ApplyStatus::MissingBaseline;
                };
                base.clone()
            }
        };
        for id in &snapshot.removes {
            state.remove(id);
        }
        for entity in &snapshot.upserts {
            state.insert(entity.id, *entity);
        }
        if state.len() > MAX_VISIBLE {
            return ApplyStatus::InvalidSnapshot;
        }
        self.history.push_back((snapshot.tick, state.clone()));
        while self.history.len() > HISTORY {
            self.history.pop_front();
        }
        self.latest = Some((snapshot.tick, state));
        ApplyStatus::Applied
    }
}
