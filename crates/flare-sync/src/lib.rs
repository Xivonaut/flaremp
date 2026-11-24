use flare_core::{Entity, EntityId, EntityKind, SessionId, World};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const ENTER_RADIUS: f32 = 180.0;
const EXIT_RADIUS: f32 = 210.0;
// Power-of-two cell size keeps integer cell boundaries exact at world coordinates.
const CELL_SIZE: f32 = 16.0;
const QUERY_SPAN: i32 = 14; // ceil(EXIT_RADIUS / CELL_SIZE)
pub const MAX_VISIBLE: usize = 512;
// Shared with the original v1 fixture codec: 8-byte header and 29-byte prefix.
pub const SNAPSHOT_FRAME_OVERHEAD: usize = 37;
pub const UPSERT_BYTES: usize = 25;
pub const REMOVE_BYTES: usize = 8;
pub const MAX_FULL_FRAME_BYTES: usize = SNAPSHOT_FRAME_OVERHEAD + MAX_VISIBLE * UPSERT_BYTES;
pub const MAX_DELTA_FRAME_BYTES: usize = MAX_FULL_FRAME_BYTES + MAX_VISIBLE * REMOVE_BYTES;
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

impl Snapshot {
    pub fn encoded_bytes(&self) -> usize {
        SNAPSHOT_FRAME_OVERHEAD
            + self.upserts.len() * UPSERT_BYTES
            + self.removes.len() * REMOVE_BYTES
    }
}

/// Steady-state delta budget; complete recovery keyframes retain their separate bounded cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplicationPolicy {
    delta_bytes: usize,
}

impl ReplicationPolicy {
    pub fn new(delta_bytes: usize) -> Option<Self> {
        (SNAPSHOT_FRAME_OVERHEAD + UPSERT_BYTES..=MAX_DELTA_FRAME_BYTES)
            .contains(&delta_bytes)
            .then_some(Self { delta_bytes })
    }

    pub fn delta_bytes(self) -> usize {
        self.delta_bytes
    }
}

impl Default for ReplicationPolicy {
    fn default() -> Self {
        Self { delta_bytes: 1_024 }
    }
}

type State = BTreeMap<EntityId, Entity>;

#[derive(Default)]
pub struct ClientReplica {
    session: Option<SessionId>,
    last_sent: Option<u64>,
    visible: BTreeSet<EntityId>,
    sent: VecDeque<(u64, State)>,
    acknowledged: Option<(u64, State)>,
    policy: Option<ReplicationPolicy>,
    selected_at: BTreeMap<EntityId, u64>,
}

type Rows<'world> = BTreeMap<(u32, i32), BTreeMap<i32, Vec<&'world Entity>>>;

pub struct SpatialIndex<'world> {
    world: &'world World,
    rows: Rows<'world>,
}

fn cell(entity: &Entity) -> (u32, i32, i32) {
    (
        entity.dimension,
        (f64::from(entity.position.x) / f64::from(CELL_SIZE)).floor() as i32,
        (f64::from(entity.position.y) / f64::from(CELL_SIZE)).floor() as i32,
    )
}

fn axis_gap(position: f32, index: i32) -> f32 {
    let min = index as f32 * CELL_SIZE;
    let max = min + CELL_SIZE;
    if position < min {
        min - position
    } else if position > max {
        position - max
    } else {
        0.0
    }
}

impl<'world> SpatialIndex<'world> {
    pub fn build(world: &'world World) -> Self {
        let mut rows = Rows::new();
        for entity in world.entities().values() {
            let (dimension, x, y) = cell(entity);
            rows.entry((dimension, x))
                .or_default()
                .entry(y)
                .or_default()
                .push(entity);
        }
        Self { world, rows }
    }

    fn relevant(&self, observer: &Entity, visible: &BTreeSet<EntityId>) -> State {
        let (dimension, x, y) = cell(observer);
        let mut candidates = Vec::with_capacity(MAX_VISIBLE);
        let enter_squared = ENTER_RADIUS * ENTER_RADIUS;
        let exit_squared = EXIT_RADIUS * EXIT_RADIUS;
        // Enumerate occupied rows/cells only. Their 2D lower bounds are conservative
        // for the original 3D distance, including negative coordinates and cell edges.
        let mut nearby = Vec::new();
        for (&(_, cx), row) in self
            .rows
            .range((dimension, x - QUERY_SPAN)..=(dimension, x + QUERY_SPAN))
        {
            let dx = axis_gap(observer.position.x, cx);
            for (&cy, entities) in row.range(y - QUERY_SPAN..=y + QUERY_SPAN) {
                let dy = axis_gap(observer.position.y, cy);
                let lower = dx * dx + dy * dy;
                if lower <= exit_squared {
                    nearby.push((lower, entities));
                }
            }
        }
        nearby.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let priority = |a: &(f32, &Entity), b: &(f32, &Entity)| {
            // The controlled player must always be included even on a crowded spawn point.
            (a.1.id != observer.id)
                .cmp(&(b.1.id != observer.id))
                .then_with(|| a.0.total_cmp(&b.0))
                .then_with(|| a.1.id.cmp(&b.1.id))
        };
        let mut cutoff = exit_squared;
        for (lower, entities) in nearby {
            // Strict comparison: equal-distance candidates may win the stable ID tie.
            if lower > cutoff {
                break;
            }
            for &entity in entities {
                let distance = observer.position.distance_squared(entity.position);
                if distance <= cutoff
                    && (distance <= enter_squared
                        || (distance <= exit_squared && visible.contains(&entity.id)))
                {
                    candidates.push((distance, entity));
                }
            }
            if candidates.len() >= MAX_VISIBLE {
                let (_, worst, _) = candidates.select_nth_unstable_by(MAX_VISIBLE - 1, priority);
                cutoff = worst.0;
                candidates.truncate(MAX_VISIBLE);
            }
        }
        candidates
            .into_iter()
            .map(|(_, entity)| (entity.id, *entity))
            .collect()
    }
}

impl ClientReplica {
    pub fn with_policy(policy: ReplicationPolicy) -> Self {
        Self {
            policy: Some(policy),
            ..Self::default()
        }
    }

    pub fn acknowledge(&mut self, tick: u64) -> bool {
        if self.acknowledged.as_ref().is_some_and(|(t, _)| tick <= *t) {
            return false;
        }
        if let Some(index) = self.sent.iter().position(|(t, _)| *t == tick) {
            // Move the exact retained state into the confirmed baseline instead of
            // cloning it; older entries can no longer be acknowledged.
            self.sent.drain(..index);
            self.acknowledged = self.sent.pop_front();
            return true;
        }
        false
    }

    pub fn snapshot(&mut self, index: &SpatialIndex<'_>, session: SessionId) -> Option<Snapshot> {
        let world = index.world;
        let player = world.session(session)?;
        if !player.connected {
            return None;
        }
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
        let (current, force_full) = if let Some(policy) = self.policy {
            self.schedule_state(current, observer, tick, policy)
        } else {
            (current, false)
        };
        self.visible = current.keys().copied().collect();
        let usable_baseline = self
            .acknowledged
            .as_ref()
            .filter(|(base_tick, _)| tick.saturating_sub(*base_tick) < HISTORY as u64);
        let (baseline, upserts, removes) =
            if let Some((base_tick, base)) = usable_baseline.filter(|_| !force_full) {
                let mut upserts = Vec::new();
                let mut removes = Vec::new();
                for_diff(base, &current, |before, after| match (before, after) {
                    (_, Some(entity)) => upserts.push(*entity),
                    (Some(entity), None) => removes.push(entity.id),
                    _ => unreachable!(),
                });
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
        let policy = self.policy;
        *self = Self {
            policy,
            ..Self::default()
        };
    }

    /// Discard delta history without unbinding the replica from its session.
    /// The next newer tick sends a full snapshot.
    pub fn request_resync(&mut self) {
        self.acknowledged = None;
        self.sent.clear();
        self.visible.clear();
        self.selected_at.clear();
    }

    fn schedule_state(
        &mut self,
        current: State,
        observer: &Entity,
        tick: u64,
        policy: ReplicationPolicy,
    ) -> (State, bool) {
        // Sorted iteration narrows the per-replica metadata without repeated tree lookups.
        let mut relevant = current.keys().peekable();
        self.selected_at.retain(|id, _| {
            while relevant.peek().is_some_and(|key| *key < id) {
                relevant.next();
            }
            relevant.peek().is_some_and(|key| *key == id)
        });
        let Some((base_tick, base)) = self
            .acknowledged
            .as_ref()
            .filter(|(base_tick, _)| tick.saturating_sub(*base_tick) < HISTORY as u64)
        else {
            self.selected_at = current.keys().map(|id| (*id, tick)).collect();
            return (current, true);
        };
        // Keep changes already advertised in newer, unconfirmed snapshots. Omitting them
        // from a later delta against the older confirmed baseline would roll back the view.
        let mut staged = self
            .sent
            .back()
            .filter(|(last, _)| last > base_tick)
            .map_or_else(|| base.clone(), |(_, state)| state.clone());
        let mut relevant = current.keys().peekable();
        staged.retain(|id, _| {
            while relevant.peek().is_some_and(|key| *key < id) {
                relevant.next();
            }
            relevant.peek().is_some_and(|key| *key == id)
        });
        staged.insert(observer.id, *observer);
        self.selected_at.insert(observer.id, tick);
        let mut bytes = delta_size(base, &staged);
        if bytes > policy.delta_bytes {
            // Mandatory removals or carried state cannot fit. A full current keyframe clears
            // stale entries and remains within the independently bounded full-frame cap.
            self.selected_at = current.keys().map(|id| (*id, tick)).collect();
            return (current, true);
        }
        let mut candidates = Vec::new();
        for_diff(&staged, &current, |prior, next| {
            if let Some(entity) = next.filter(|entity| entity.id != observer.id) {
                let distance = observer.position.distance_squared(entity.position);
                let age = self
                    .selected_at
                    .get(&entity.id)
                    .map_or(u64::MAX, |last| tick.saturating_sub(*last));
                if prior.is_none() || age >= update_interval(entity.kind, distance) {
                    candidates.push((age, distance, entity));
                }
            }
        });
        // Age dominates distance after the controlled entity. Unselected eligible changes
        // retain their age; a constantly changing near entity cannot monopolize every slot.
        candidates.sort_unstable_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.total_cmp(&b.1))
                .then_with(|| a.2.id.cmp(&b.2.id))
        });
        for (_, _, entity) in candidates {
            let prior = staged.get(&entity.id);
            let baseline = base.get(&entity.id);
            let before = match (prior, baseline) {
                (Some(a), Some(b)) if a == b => 0,
                (Some(_), _) => UPSERT_BYTES,
                (None, Some(_)) => REMOVE_BYTES,
                (None, None) => 0,
            };
            let after = if baseline == Some(entity) {
                0
            } else {
                UPSERT_BYTES
            };
            let next = bytes - before + after;
            if next <= policy.delta_bytes {
                staged.insert(entity.id, *entity);
                self.selected_at.insert(entity.id, tick);
                bytes = next;
            }
        }
        (staged, false)
    }
}

fn delta_size(base: &State, state: &State) -> usize {
    let mut size = SNAPSHOT_FRAME_OVERHEAD;
    for_diff(base, state, |_, after| {
        size += if after.is_some() {
            UPSERT_BYTES
        } else {
            REMOVE_BYTES
        }
    });
    size
}

fn for_diff<'a, 'b>(
    base: &'a State,
    state: &'b State,
    mut visit: impl FnMut(Option<&'a Entity>, Option<&'b Entity>),
) {
    use std::cmp::Ordering;
    let mut old = base.values().peekable();
    let mut new = state.values().peekable();
    loop {
        match (old.peek(), new.peek()) {
            (Some(before), Some(after)) => match before.id.cmp(&after.id) {
                Ordering::Less => visit(old.next(), None),
                Ordering::Greater => visit(None, new.next()),
                Ordering::Equal => {
                    let before = old.next();
                    let after = new.next();
                    if before != after {
                        visit(before, after);
                    }
                }
            },
            (Some(_), None) => visit(old.next(), None),
            (None, Some(_)) => visit(None, new.next()),
            (None, None) => break,
        }
    }
}

fn update_interval(kind: EntityKind, distance_squared: f32) -> u64 {
    let distance_interval = if distance_squared <= 50.0 * 50.0 {
        1
    } else if distance_squared <= 120.0 * 120.0 {
        2
    } else {
        4
    };
    match kind {
        EntityKind::Object => distance_interval.max(4),
        EntityKind::Npc => distance_interval.max(2),
        EntityKind::Player | EntityKind::Vehicle => distance_interval,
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
    pub fn latest_tick(&self) -> Option<u64> {
        self.latest.as_ref().map(|(tick, _)| *tick)
    }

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

#[cfg(test)]
mod spatial_tests {
    use super::*;
    use flare_core::{AccountId, CharacterId, ConnectionId, Input, Vec3, MAX_ENTITIES};

    // Independent brute-force oracle: no index, lower bounds, early exit or partial sort.
    fn reference(world: &World, observer: Entity, visible: &BTreeSet<EntityId>) -> State {
        let mut candidates: Vec<_> = world
            .entities()
            .values()
            .filter_map(|entity| {
                let distance = observer.position.distance_squared(entity.position);
                (entity.dimension == observer.dimension
                    && (distance <= ENTER_RADIUS * ENTER_RADIUS
                        || (distance <= EXIT_RADIUS * EXIT_RADIUS && visible.contains(&entity.id))))
                .then_some((distance, *entity))
            })
            .collect();
        candidates.sort_by(|a, b| {
            (a.1.id != observer.id)
                .cmp(&(b.1.id != observer.id))
                .then_with(|| a.0.total_cmp(&b.0))
                .then_with(|| a.1.id.cmp(&b.1.id))
        });
        candidates.truncate(MAX_VISIBLE);
        candidates.into_iter().map(|(_, e)| (e.id, e)).collect()
    }

    fn join(world: &mut World, id: u64, dimension: u32, position: Vec3) -> SessionId {
        world
            .join(
                AccountId(id),
                ConnectionId(id),
                CharacterId(id),
                dimension,
                position,
            )
            .unwrap()
    }

    #[test]
    fn pruned_grid_matches_full_scan_at_capacity_over_motion_and_hysteresis() {
        let mut world = World::default();
        let mut sessions = Vec::new();
        for (i, (dim, position)) in [
            (0, Vec3::new(-16.0, 0.0, 0.0)),
            (0, Vec3::new(0.0, 0.0, 0.0)),
            (0, Vec3::new(15.999_999, -16.0, 18.0)),
            (0, Vec3::new(-19_999.5, -19_999.5, 0.0)),
            (1, Vec3::new(0.0, 0.0, 0.0)),
            (2, Vec3::new(19_999.5, 19_999.5, 0.0)),
        ]
        .into_iter()
        .enumerate()
        {
            sessions.push((
                join(&mut world, i as u64 + 1, dim, position),
                BTreeSet::new(),
            ));
        }
        // Deterministic dense, spaced, elevated, negative and edge-coordinate fixtures.
        let mut seed = 0x1234_5678u32;
        let mut coordinate = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed % 40_001) as f32 / 100.0 - 200.0
        };
        for i in sessions.len()..MAX_ENTITIES {
            let (dim, position) = match i % 5 {
                0 => (
                    0,
                    Vec3::new(coordinate() / 5.0, coordinate() / 5.0, coordinate() / 20.0),
                ),
                1 => (
                    0,
                    Vec3::new(coordinate(), coordinate(), coordinate() / 10.0),
                ),
                2 => (
                    1,
                    Vec3::new(coordinate(), coordinate(), coordinate() / 10.0),
                ),
                3 => (
                    0,
                    Vec3::new(
                        -20_000.0 + coordinate().abs(),
                        -20_000.0 + coordinate().abs(),
                        0.0,
                    ),
                ),
                _ => (
                    2,
                    Vec3::new(
                        20_000.0 - coordinate().abs(),
                        20_000.0 - coordinate().abs(),
                        0.0,
                    ),
                ),
            };
            world.spawn_object(dim, position).unwrap();
        }
        for step in 1..=12 {
            for (session, _) in &sessions {
                world
                    .move_input(
                        *session,
                        Input {
                            sequence: step,
                            x: 1.0,
                            y: -0.5,
                        },
                    )
                    .unwrap();
            }
            world.step();
            let index = SpatialIndex::build(&world);
            for (session, visible) in &mut sessions {
                let observer = world.entities()[&world.session(*session).unwrap().entity];
                let expected = reference(&world, observer, visible);
                let actual = index.relevant(&observer, visible);
                assert_eq!(actual, expected, "session {session:?}, tick {step}");
                *visible = expected.keys().copied().collect();
            }
        }
    }

    #[test]
    fn ties_across_cells_keep_own_entity_and_stable_id_order() {
        let mut world = World::default();
        // All candidate distances equal the squared distance to each of four grid points.
        for i in 0..1200 {
            let point = match i % 4 {
                0 => Vec3::new(16.0, 0.0, 0.0),
                1 => Vec3::new(-16.0, 0.0, 0.0),
                2 => Vec3::new(0.0, 16.0, 0.0),
                _ => Vec3::new(0.0, -16.0, 0.0),
            };
            world.spawn_object(0, point).unwrap();
        }
        // Own identity has a higher ID than every other entity.
        let session = join(&mut world, 1, 0, Vec3::default());
        let observer = world.entities()[&world.session(session).unwrap().entity];
        let index = SpatialIndex::build(&world);
        let visible = BTreeSet::new();
        let actual = index.relevant(&observer, &visible);
        assert_eq!(actual, reference(&world, observer, &visible));
        assert_eq!(actual.len(), MAX_VISIBLE);
        assert!(actual.contains_key(&observer.id));
        assert!(actual.contains_key(&EntityId(511)));
        assert!(!actual.contains_key(&EntityId(512)));
    }

    #[test]
    fn exact_entry_exit_and_z_boundaries_match_oracle() {
        let mut world = World::default();
        let session = join(&mut world, 1, 0, Vec3::new(-16.0, 0.0, 0.0));
        let observer = world.entities()[&world.session(session).unwrap().entity];
        let at_entry = world.spawn_object(0, Vec3::new(-196.0, 0.0, 0.0)).unwrap();
        let at_exit = world.spawn_object(0, Vec3::new(194.0, 0.0, 0.0)).unwrap();
        let beyond_exit = world.spawn_object(0, Vec3::new(194.001, 0.0, 0.0)).unwrap();
        let elevated = world.spawn_object(0, Vec3::new(-16.0, 0.0, 211.0)).unwrap();
        let other = world.spawn_object(1, observer.position).unwrap();
        let tiny = world
            .spawn_object(0, Vec3::new(-f32::from_bits(1), 0.0, 0.0))
            .unwrap();
        let index = SpatialIndex::build(&world);
        let visible = BTreeSet::from([at_exit, beyond_exit, elevated, other]);
        let actual = index.relevant(&observer, &visible);
        assert_eq!(actual, reference(&world, observer, &visible));
        for id in [observer.id, at_entry, at_exit, tiny] {
            assert!(actual.contains_key(&id));
        }
        for id in [beyond_exit, elevated, other] {
            assert!(!actual.contains_key(&id));
        }
        let empty = BTreeSet::new();
        assert!(!index.relevant(&observer, &empty).contains_key(&at_exit));
    }
}
