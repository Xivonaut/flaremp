use flare_core::{Entity, EntityId, SessionId, World};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const ENTER_RADIUS: f32 = 180.0;
const EXIT_RADIUS: f32 = 210.0;
const CELL_SIZE: f32 = 210.0;
const MAX_VISIBLE: usize = 512;
const HISTORY: usize = 8;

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
    visible: BTreeSet<EntityId>,
    sent: VecDeque<(u64, State)>,
    acknowledged: Option<(u64, State)>,
}

type Cell = (u32, i32, i32);

pub struct SpatialIndex {
    cells: BTreeMap<Cell, Vec<EntityId>>,
}

fn cell(entity: &Entity) -> Cell {
    (
        entity.dimension,
        (entity.position.x / CELL_SIZE).floor() as i32,
        (entity.position.y / CELL_SIZE).floor() as i32,
    )
}

impl SpatialIndex {
    pub fn build(world: &World) -> Self {
        let mut cells: BTreeMap<Cell, Vec<EntityId>> = BTreeMap::new();
        for entity in world.entities().values() {
            cells.entry(cell(entity)).or_default().push(entity.id);
        }
        Self { cells }
    }

    fn relevant(&self, world: &World, observer: &Entity, visible: &BTreeSet<EntityId>) -> State {
        let (dimension, x, y) = cell(observer);
        let mut candidates = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(ids) = self.cells.get(&(dimension, x + dx, y + dy)) {
                    for id in ids {
                        if let Some(entity) = world.entities().get(id) {
                            let radius = if visible.contains(id) { EXIT_RADIUS } else { ENTER_RADIUS };
                            let distance = observer.position.distance_squared(entity.position);
                            if distance <= radius * radius {
                                candidates.push((distance, *id, *entity));
                            }
                        }
                    }
                }
            }
        }
        candidates.sort_by(|a, b| {
            // The controlled player must always be included even on a crowded spawn point.
            (a.1 != observer.id)
                .cmp(&(b.1 != observer.id))
                .then_with(|| a.0.total_cmp(&b.0))
                .then_with(|| a.1.cmp(&b.1))
        });
        candidates.into_iter().take(MAX_VISIBLE).map(|(_, id, entity)| (id, entity)).collect()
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

    pub fn snapshot(&mut self, world: &World, index: &SpatialIndex, session: SessionId) -> Option<Snapshot> {
        let player = world.session(session)?;
        let observer = world.entities().get(&player.entity)?;
        let tick = world.tick();
        if self.sent.back().is_some_and(|(last, _)| *last >= tick)
            || self.acknowledged.as_ref().is_some_and(|(last, _)| *last >= tick) {
            return None;
        }
        let current = index.relevant(world, observer, &self.visible);
        self.visible = current.keys().copied().collect();
        let (baseline, upserts, removes) = if let Some((base_tick, base)) = &self.acknowledged {
            let upserts = current.values().filter(|e| base.get(&e.id) != Some(*e)).copied().collect();
            let removes = base.keys().filter(|id| !current.contains_key(*id)).copied().collect();
            (Some(*base_tick), upserts, removes)
        } else {
            (None, current.values().copied().collect(), Vec::new())
        };
        self.sent.push_back((tick, current));
        while self.sent.len() > HISTORY {
            self.sent.pop_front();
        }
        Some(Snapshot { tick, baseline, last_input: player.last_applied_input, upserts, removes })
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Default)]
pub struct ClientView {
    latest: Option<(u64, State)>,
    history: VecDeque<(u64, State)>,
}

impl ClientView {
    pub fn entities(&self) -> Option<&State> {
        self.latest.as_ref().map(|(_, state)| state)
    }

    pub fn apply(&mut self, snapshot: &Snapshot) -> bool {
        if self.latest.as_ref().is_some_and(|(tick, _)| snapshot.tick <= *tick) {
            return false;
        }
        let mut state = match snapshot.baseline {
            None => State::new(),
            Some(baseline) => {
                let Some((_, base)) = self.history.iter().find(|(tick, _)| *tick == baseline) else {
                    return false;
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
        self.history.push_back((snapshot.tick, state.clone()));
        while self.history.len() > HISTORY {
            self.history.pop_front();
        }
        self.latest = Some((snapshot.tick, state));
        true
    }
}
