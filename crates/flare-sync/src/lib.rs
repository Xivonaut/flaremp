use flare_core::{Entity, EntityId, EntityKind, SessionId, World};
#[cfg(test)]
use std::collections::BTreeSet;
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};
use std::{
    borrow::Cow,
    sync::{Arc, OnceLock},
};

const ENTER_RADIUS: f32 = 180.0;
const EXIT_RADIUS: f32 = 210.0;
// Power-of-two cell size keeps integer cell boundaries exact at world coordinates.
const CELL_SIZE: f32 = 16.0;
const QUERY_SPAN: i32 = 14; // ceil(EXIT_RADIUS / CELL_SIZE)
                            // A valid world coordinate is within ±20,000, so floor(coordinate / 16)
                            // lies inside signed 12-bit space. Preserve the full unsigned dimension.
const CELL_AXIS_BITS: u32 = 12;
const CELL_AXIS_BIAS: i32 = 1 << (CELL_AXIS_BITS - 1);
const CELL_AXIS_MASK: u64 = (1 << CELL_AXIS_BITS) - 1;
const _: () = assert!(
    CELL_SIZE == 16.0 && flare_core::WORLD_LIMIT <= (CELL_AXIS_BIAS - 1) as f32 * CELL_SIZE
);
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

/// Full-frame admission was deferred before any replica state changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyframeDeferred;

/// Opt-in wall-clock attribution, accumulated across sequential replica calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReplicaPhases {
    pub relevance: Duration,
    pub staging: Duration,
    pub selection: Duration,
    pub frame: Duration,
    pub work: ReplicaWork,
}

/// Fixed-size logical work counts, not allocation or CPU measurements.
/// Only accumulated on the explicit profiled snapshot path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReplicaWork {
    pub adaptive_no_baseline: u64,
    pub adaptive_confirmed: u64,
    pub adaptive_carried: u64,
    pub relevant_records: u64,
    pub carried_clone_records: u64,
    pub staged_records: u64,
    pub fallback_keyframes: u64,
    pub candidate_records: u64,
    pub admitted_candidates: u64,
    pub emitted_upserts: u64,
    pub emitted_removes: u64,
    /// Records in newly committed states (not wire upserts).
    pub history_committed_records: u64,
    /// Exact adjacent-state duplicates, including floating-point bit identity.
    pub history_duplicate_states: u64,
    pub history_duplicate_records: u64,
    /// Records in newly retained distinct states (excludes temporary allocations).
    pub history_new_records: u64,
    /// Carried or confirmed staging discarded on mandatory full-frame fallback.
    pub abandoned_staged_records: u64,
    /// Peak retained capacity of one replica, including its confirmed baseline.
    pub peak_history_capacity_records: u64,
    /// Stage buffers acquired at their exact requested capacity without allocation.
    pub reused_stage_buffers: u64,
    pub fresh_stage_buffers: u64,
    /// Complete small views identical to latest advertised state, no staging copy.
    pub noop_stage_frames: u64,
    pub noop_stage_records: u64,
}

impl ReplicaWork {
    pub fn merge(&mut self, other: Self) {
        macro_rules! sum { ($($f:ident),*) => { $(self.$f = self.$f.saturating_add(other.$f);)* } }
        sum!(
            adaptive_no_baseline,
            adaptive_confirmed,
            adaptive_carried,
            relevant_records,
            carried_clone_records,
            staged_records,
            fallback_keyframes,
            candidate_records,
            admitted_candidates,
            emitted_upserts,
            emitted_removes,
            history_committed_records,
            history_duplicate_states,
            history_duplicate_records,
            history_new_records,
            abandoned_staged_records,
            reused_stage_buffers,
            fresh_stage_buffers,
            noop_stage_frames,
            noop_stage_records
        );
        self.peak_history_capacity_records = self
            .peak_history_capacity_records
            .max(other.peak_history_capacity_records);
    }
}

fn phase_mark<const PROFILE: bool>(start: &mut Option<Instant>, total: &mut Duration) {
    if PROFILE {
        let now = Instant::now();
        if let Some(previous) = start.replace(now) {
            *total = total.saturating_add(now.duration_since(previous));
        }
    }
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

// Server snapshots have at most MAX_VISIBLE unique records. Keep them in one
// ID-sorted allocation for cheap baseline copies and sequential diff scans.
// ClientView retains its map interface independently.
#[derive(Clone, Debug, Default, PartialEq)]
struct State(Vec<Entity>);

impl State {
    fn bit_identical(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
            && self
                .0
                .iter()
                .zip(&other.0)
                .all(|(a, b)| entity_bits_equal(a, b))
    }

    // Selection has already established the exact relevant, unique set.
    // Canonicalize the smaller borrowed records before copying full entities.
    fn from_selected(candidates: &mut [(f32, &Entity)], spare: Option<&mut State>) -> Self {
        debug_assert!(candidates.len() <= MAX_VISIBLE);
        candidates.sort_unstable_by_key(|(_, entity)| entity.id);
        debug_assert!(candidates.windows(2).all(|w| w[0].1.id < w[1].1.id));
        // Only reuse an exact-capacity buffer: even mandatory full-frame
        // fallback must not inflate retained history for a sparse observer.
        if let Some(spare) = spare.filter(|s| s.0.capacity() == candidates.len()) {
            let mut state = std::mem::take(spare);
            debug_assert!(state.0.is_empty());
            state
                .0
                .extend(candidates.iter().map(|(_, entity)| **entity));
            return state;
        }
        Self(candidates.iter().map(|(_, entity)| **entity).collect())
    }

    fn keys(&self) -> impl Iterator<Item = &EntityId> {
        self.0.iter().map(|e| &e.id)
    }

    fn values(&self) -> std::slice::Iter<'_, Entity> {
        self.0.iter()
    }

    fn get(&self, id: &EntityId) -> Option<&Entity> {
        self.0
            .binary_search_by_key(id, |e| e.id)
            .ok()
            .map(|i| &self.0[i])
    }

    fn insert(&mut self, id: EntityId, entity: Entity) {
        debug_assert_eq!(id, entity.id);
        match self.0.binary_search_by_key(&id, |e| e.id) {
            Ok(i) => self.0[i] = entity,
            Err(i) => {
                debug_assert!(self.0.len() < MAX_VISIBLE);
                self.0.insert(i, entity);
            }
        }
    }

    fn retain(&mut self, mut keep: impl FnMut(&EntityId, &Entity) -> bool) {
        self.0.retain(|e| keep(&e.id, e));
    }
}

fn entity_bits_equal(a: &Entity, b: &Entity) -> bool {
    a.id == b.id
        && a.kind == b.kind
        && a.dimension == b.dimension
        && a.position.x.to_bits() == b.position.x.to_bits()
        && a.position.y.to_bits() == b.position.y.to_bits()
        && a.position.z.to_bits() == b.position.z.to_bits()
}

impl FromIterator<(EntityId, Entity)> for State {
    fn from_iter<T: IntoIterator<Item = (EntityId, Entity)>>(iter: T) -> Self {
        let mut entries: Vec<_> = iter
            .into_iter()
            .map(|(id, e)| {
                debug_assert_eq!(id, e.id);
                e
            })
            .collect();
        entries.sort_unstable_by_key(|e| e.id);
        debug_assert!(entries.len() <= MAX_VISIBLE);
        debug_assert!(entries.windows(2).all(|w| w[0].id < w[1].id));
        Self(entries)
    }
}

#[cfg(test)]
impl State {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn contains_key(&self, id: &EntityId) -> bool {
        self.get(id).is_some()
    }
    fn iter(&self) -> impl Iterator<Item = (&EntityId, &Entity)> {
        self.0.iter().map(|e| (&e.id, e))
    }
}

#[cfg(test)]
impl std::ops::Index<&EntityId> for State {
    type Output = Entity;
    fn index(&self, id: &EntityId) -> &Self::Output {
        self.get(id).unwrap()
    }
}

// Only advertised/selected, currently relevant IDs retain an age. Unlike a
// per-entity tree, the sorted contiguous representation can intersect with
// relevance and serve the ordered candidate scan without tree traversal.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct SelectionAges(Vec<(EntityId, u64)>);

impl SelectionAges {
    fn clear(&mut self) {
        self.0.clear();
    }

    fn replace_with(&mut self, relevant: &State, tick: u64) {
        self.0.clear();
        self.0.extend(relevant.keys().map(|id| (*id, tick)));
    }

    fn retain_relevant(&mut self, current: &State) {
        let mut relevant = current.keys().peekable();
        self.0.retain(|(id, _)| {
            while relevant.peek().is_some_and(|key| *key < id) {
                relevant.next();
            }
            relevant.peek().is_some_and(|key| *key == id)
        });
    }

    fn mark(&mut self, id: EntityId, tick: u64) {
        match self.0.binary_search_by_key(&id, |(key, _)| *key) {
            Ok(i) => self.0[i].1 = tick,
            Err(i) => {
                debug_assert!(self.0.len() < MAX_VISIBLE);
                self.0.insert(i, (id, tick));
            }
        }
    }
}

#[cfg(test)]
impl SelectionAges {
    fn from_map(map: &BTreeMap<EntityId, u64>) -> Self {
        Self(map.iter().map(|(id, tick)| (*id, *tick)).collect())
    }

    fn to_map(&self) -> BTreeMap<EntityId, u64> {
        self.0.iter().copied().collect()
    }
}

#[derive(Default)]
pub struct ClientReplica {
    session: Option<SessionId>,
    last_sent: Option<u64>,
    sent: VecDeque<(u64, Arc<State>)>,
    acknowledged: Option<(u64, Arc<State>)>,
    policy: Option<ReplicationPolicy>,
    selected_at: SelectionAges,
}

// Contiguous buffers instead of a tree and one Vec allocation per cell.
// Each entry carries its cell key only to build the sorted index; ranges are
// immutable and borrow the same authoritative world for the entire tick.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct CellKey(u64);

impl CellKey {
    fn pack((dimension, x, y): (u32, i32, i32)) -> Self {
        debug_assert!((-CELL_AXIS_BIAS..CELL_AXIS_BIAS).contains(&x));
        debug_assert!((-CELL_AXIS_BIAS..CELL_AXIS_BIAS).contains(&y));
        Self(
            (u64::from(dimension) << (2 * CELL_AXIS_BITS))
                | (((x + CELL_AXIS_BIAS) as u64) << CELL_AXIS_BITS)
                | (y + CELL_AXIS_BIAS) as u64,
        )
    }

    fn unpack(self) -> (u32, i32, i32) {
        (
            (self.0 >> (2 * CELL_AXIS_BITS)) as u32,
            ((self.0 >> CELL_AXIS_BITS) & CELL_AXIS_MASK) as i32 - CELL_AXIS_BIAS,
            (self.0 & CELL_AXIS_MASK) as i32 - CELL_AXIS_BIAS,
        )
    }

    fn row(self) -> u64 {
        self.0 >> CELL_AXIS_BITS
    }
}

struct SpatialEntry<'world> {
    key: CellKey,
    entity: &'world Entity,
}

struct SpatialCell {
    y: i32,
    entries: std::ops::Range<usize>,
    blocks: std::ops::Range<usize>,
}

struct SpatialBlock {
    key: (i32, i32, i32),
    entries: std::ops::Range<usize>,
    coincident: std::ops::Range<usize>,
}

struct SpatialRow {
    key: (u32, i32),
    cells: std::ops::Range<usize>,
}

pub struct SpatialIndex<'world> {
    world: &'world World,
    entries: Vec<SpatialEntry<'world>>,
    cells: Vec<SpatialCell>,
    rows: Vec<SpatialRow>,
    // Only oversized coarse cells are subdivided into occupied unit cubes.
    blocks: Vec<SpatialBlock>,
    // Only runs larger than the visibility cap are indexed here. Each run
    // has identical coordinate bits and ascending entity IDs.
    coincident: Vec<std::ops::Range<usize>>,
}

#[derive(Default)]
struct QueryScratch<'index, 'world> {
    candidates: Vec<(f32, &'world Entity)>,
    nearby: Vec<(f32, &'index SpatialCell)>,
    near_blocks: Vec<(f32, &'index SpatialBlock)>,
    adaptive: Vec<Candidate>,
    // Temporary relevant-state storage, reused only between observers of
    // this immutable tick. It never contains an advertised baseline.
    relevant: State,
    // At most one empty, bounded buffer for the next observer's staging.
    // Never aliases a retained history entry.
    staged: State,
}

impl QueryScratch<'_, '_> {
    fn recycle_stage(&mut self, mut state: State) {
        let capacity = state.0.capacity();
        if capacity <= MAX_VISIBLE && capacity >= self.staged.0.capacity() {
            state.0.clear();
            self.staged = state;
        }
    }

    fn recycle_relevant(&mut self, mut state: State) {
        let capacity = state.0.capacity();
        if capacity <= MAX_VISIBLE && capacity >= self.relevant.0.capacity() {
            state.0.clear();
            self.relevant = state;
        }
    }
}

/// Reusable temporary buffers bound to one immutable tick index. The owned
/// replica states never borrow these buffers; a world step requires dropping
/// this index and its query first. No shared mutable cache or lock.
pub struct SpatialQuery<'index, 'world> {
    index: &'index SpatialIndex<'world>,
    scratch: QueryScratch<'index, 'world>,
}

impl SpatialQuery<'_, '_> {
    #[cfg(test)]
    fn relevant(&mut self, observer: &Entity, visible: impl Fn(&EntityId) -> bool) -> State {
        self.index
            .relevant_with_scratch(observer, visible, &mut self.scratch, false)
    }
}

fn position_key(entity: &Entity) -> (u32, u32, u32) {
    let p = entity.position;
    (p.x.to_bits(), p.y.to_bits(), p.z.to_bits())
}

fn block_key(entity: &Entity) -> (i32, i32, i32) {
    let p = entity.position;
    (p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32)
}

fn cell(entity: &Entity) -> (u32, i32, i32) {
    (
        entity.dimension,
        (f64::from(entity.position.x) / f64::from(CELL_SIZE)).floor() as i32,
        (f64::from(entity.position.y) / f64::from(CELL_SIZE)).floor() as i32,
    )
}

fn axis_gap(position: f32, index: i32) -> f32 {
    axis_gap_at(position, index, CELL_SIZE)
}

fn axis_gap_at(position: f32, index: i32, size: f32) -> f32 {
    let min = index as f32 * size;
    let max = min + size;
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
        let mut entries: Vec<_> = world
            .entities()
            .values()
            .map(|entity| SpatialEntry {
                key: CellKey::pack(cell(entity)),
                entity,
            })
            .collect();
        // Within a cell the traversal order is irrelevant: candidate selection
        // has a total identity tie-breaker and prunes only strict distance bounds.
        // Sorting one packed integer preserves tuple order (dimension, x, y)
        // and avoids comparing IDs or decoding coordinates for equal keys.
        entries.sort_unstable_by_key(|entry| entry.key);
        let mut cell_count = usize::from(!entries.is_empty());
        let mut row_count = cell_count;
        for pair in entries.windows(2) {
            let a = pair[0].key;
            let b = pair[1].key;
            cell_count += usize::from(a != b);
            row_count += usize::from(a.row() != b.row());
        }
        let mut cells: Vec<SpatialCell> = Vec::with_capacity(cell_count);
        let mut rows: Vec<SpatialRow> = Vec::with_capacity(row_count);
        let mut first = 0;
        while first < entries.len() {
            let packed = entries[first].key;
            let mut end = first + 1;
            while end < entries.len() && entries[end].key == packed {
                end += 1;
            }
            let (dimension, x, y) = packed.unpack();
            let key = (dimension, x);
            if rows.last().is_none_or(|row| row.key != key) {
                rows.push(SpatialRow {
                    key,
                    cells: cells.len()..cells.len(),
                });
            }
            cells.push(SpatialCell {
                y,
                entries: first..end,
                blocks: 0..0,
            });
            rows.last_mut().expect("row exists").cells.end = cells.len();
            first = end;
        }
        let mut coincident = Vec::new();
        let mut blocks: Vec<SpatialBlock> = Vec::new();
        for cell in &mut cells {
            let start = blocks.len();
            if cell.entries.len() > MAX_VISIBLE {
                // Only oversized cells can contain a run worth shortening.
                // Keep the ordinary sparse traversal unchanged.
                let chunk = &mut entries[cell.entries.clone()];
                chunk.sort_unstable_by_key(|e| {
                    (block_key(e.entity), position_key(e.entity), e.entity.id)
                });
                let mut first = 0;
                while first < chunk.len() {
                    let block = block_key(chunk[first].entity);
                    let absolute = cell.entries.start + first;
                    if blocks.len() == start || blocks.last().is_none_or(|b| b.key != block) {
                        blocks.push(SpatialBlock {
                            key: block,
                            entries: absolute..absolute,
                            coincident: coincident.len()..coincident.len(),
                        });
                    }
                    let key = position_key(chunk[first].entity);
                    let mut end = first + 1;
                    while end < chunk.len() && position_key(chunk[end].entity) == key {
                        end += 1;
                    }
                    if end - first > MAX_VISIBLE {
                        coincident.push(cell.entries.start + first..cell.entries.start + end);
                    }
                    let block = blocks.last_mut().unwrap();
                    block.entries.end = cell.entries.start + end;
                    block.coincident.end = coincident.len();
                    first = end;
                }
            }
            cell.blocks = start..blocks.len();
        }
        Self {
            world,
            entries,
            cells,
            rows,
            blocks,
            coincident,
        }
    }

    pub fn query(&self) -> SpatialQuery<'_, 'world> {
        SpatialQuery {
            index: self,
            scratch: QueryScratch::default(),
        }
    }

    #[cfg(test)]
    fn relevant(&self, observer: &Entity, visible: impl Fn(&EntityId) -> bool) -> State {
        self.query().relevant(observer, visible)
    }

    fn relevant_with_scratch<'index>(
        &'index self,
        observer: &Entity,
        visible: impl Fn(&EntityId) -> bool,
        scratch: &mut QueryScratch<'index, 'world>,
        reuse_relevant: bool,
    ) -> State {
        let QueryScratch {
            candidates,
            nearby,
            near_blocks,
            relevant,
            ..
        } = scratch;
        // Never carry candidates or visibility decisions across observers.
        // Only capacity survives. Each vector's logical length is bounded
        // by the immutable index's unique world records (MAX_ENTITIES).
        candidates.clear();
        candidates.reserve(MAX_VISIBLE);
        nearby.clear();
        near_blocks.clear();
        let (dimension, x, y) = cell(observer);
        let exit_squared = EXIT_RADIUS * EXIT_RADIUS;
        // Enumerate occupied rows/cells only. Their 2D lower bounds are conservative
        // for the original 3D distance, including negative coordinates and cell edges.
        let row_start = self
            .rows
            .partition_point(|row| row.key < (dimension, x - QUERY_SPAN));
        let row_end = self
            .rows
            .partition_point(|row| row.key <= (dimension, x + QUERY_SPAN));
        for row in &self.rows[row_start..row_end] {
            let dx = axis_gap(observer.position.x, row.key.1);
            let cells = &self.cells[row.cells.clone()];
            let cell_start = cells.partition_point(|cell| cell.y < y - QUERY_SPAN);
            let cell_end = cells.partition_point(|cell| cell.y <= y + QUERY_SPAN);
            for cell in &cells[cell_start..cell_end] {
                let dy = axis_gap(observer.position.y, cell.y);
                let lower = dx * dx + dy * dy;
                if lower <= exit_squared {
                    nearby.push((lower, cell));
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
        let mut cutoff_initialized = false;
        for &(lower, cell) in nearby.iter() {
            // Strict comparison: equal-distance candidates may win the stable ID tie.
            if lower > cutoff {
                break;
            }
            if cell.blocks.is_empty() {
                append_candidates(
                    &self.entries[cell.entries.clone()],
                    observer,
                    cutoff,
                    &visible,
                    candidates,
                );
                // Once a valid cutoff exists, it remains a conservative
                // upper bound until the next partition. Accumulate a bounded
                // batch rather than repartitioning after every small cell.
                if (!cutoff_initialized && candidates.len() >= MAX_VISIBLE)
                    || candidates.len() >= 2 * MAX_VISIBLE
                {
                    let (_, worst, _) =
                        candidates.select_nth_unstable_by(MAX_VISIBLE - 1, priority);
                    cutoff = worst.0;
                    candidates.truncate(MAX_VISIBLE);
                    cutoff_initialized = true;
                }
                continue;
            }
            near_blocks.clear();
            for block in &self.blocks[cell.blocks.clone()] {
                let (x, y, z) = block.key;
                let p = observer.position;
                let dx = axis_gap_at(p.x, x, 1.0);
                let dy = axis_gap_at(p.y, y, 1.0);
                let dz = axis_gap_at(p.z, z, 1.0);
                let lower = dx * dx + dy * dy + dz * dz;
                if lower <= cutoff {
                    near_blocks.push((lower, block));
                }
            }
            near_blocks.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            for &(lower, block) in near_blocks.iter() {
                if lower > cutoff {
                    break;
                }
                self.append_block(block, observer, cutoff, &visible, candidates);
                if (!cutoff_initialized && candidates.len() >= MAX_VISIBLE)
                    || candidates.len() >= 2 * MAX_VISIBLE
                {
                    let (_, worst, _) =
                        candidates.select_nth_unstable_by(MAX_VISIBLE - 1, priority);
                    cutoff = worst.0;
                    candidates.truncate(MAX_VISIBLE);
                    cutoff_initialized = true;
                }
            }
        }
        // A deferred batch must still run the exact final total-order cut.
        if candidates.len() > MAX_VISIBLE {
            candidates.select_nth_unstable_by(MAX_VISIBLE - 1, priority);
            candidates.truncate(MAX_VISIBLE);
        }
        State::from_selected(candidates, reuse_relevant.then_some(relevant))
    }

    fn append_block(
        &self,
        block: &SpatialBlock,
        observer: &Entity,
        cutoff: f32,
        visible: &impl Fn(&EntityId) -> bool,
        candidates: &mut Vec<(f32, &'world Entity)>,
    ) {
        let enter_squared = ENTER_RADIUS * ENTER_RADIUS;
        let exit_squared = EXIT_RADIUS * EXIT_RADIUS;
        let mut cursor = block.entries.start;
        for run in &self.coincident[block.coincident.clone()] {
            // Ordinary entries between runs keep their original exact test.
            append_candidates(
                &self.entries[cursor..run.start],
                observer,
                cutoff,
                visible,
                candidates,
            );
            let first = self.entries[run.start].entity;
            let distance = observer.position.distance_squared(first.position);
            if distance <= cutoff && distance <= enter_squared {
                // All records in this run have the same exact distance and
                // are eligible independently of hysteresis. No ID after
                // the first cap can outrank them, except the own entity.
                let prefix = &self.entries[run.start..run.start + MAX_VISIBLE];
                candidates.extend(prefix.iter().map(|e| (distance, e.entity)));
                if position_key(observer) == position_key(first)
                    && observer.id > prefix.last().unwrap().entity.id
                {
                    let suffix = &self.entries[run.start + MAX_VISIBLE..run.end];
                    if let Ok(i) = suffix.binary_search_by_key(&observer.id, |e| e.entity.id) {
                        candidates.push((distance, suffix[i].entity));
                    }
                }
            } else if distance <= cutoff && distance <= exit_squared {
                // Hysteresis is client-specific; never shorten this run.
                candidates.extend(
                    self.entries[run.clone()]
                        .iter()
                        .filter(|e| visible(&e.entity.id))
                        .map(|e| (distance, e.entity)),
                );
            }
            cursor = run.end;
        }
        append_candidates(
            &self.entries[cursor..block.entries.end],
            observer,
            cutoff,
            visible,
            candidates,
        );
    }
}

fn append_candidates<'world>(
    entries: &[SpatialEntry<'world>],
    observer: &Entity,
    cutoff: f32,
    visible: &impl Fn(&EntityId) -> bool,
    candidates: &mut Vec<(f32, &'world Entity)>,
) {
    for entry in entries {
        let entity = entry.entity;
        let distance = observer.position.distance_squared(entity.position);
        if distance <= cutoff
            && (distance <= ENTER_RADIUS * ENTER_RADIUS
                || (distance <= EXIT_RADIUS * EXIT_RADIUS && visible(&entity.id)))
        {
            candidates.push((distance, entity));
        }
    }
}

impl ClientReplica {
    /// Exact latest advertised membership; no additional history or allocation.
    pub fn advertised_entities(&self) -> Option<(u64, &[Entity])> {
        self.sent
            .back()
            .or(self.acknowledged.as_ref())
            .map(|(tick, state)| (*tick, state.0.as_slice()))
    }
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

    /// Conservative encoded size ceiling for the next snapshot at this tick.
    /// No usable baseline means a full frame only; a delta can remove at most
    /// the confirmed state's distinct IDs and insert at most MAX_VISIBLE.
    /// Adaptive mandatory-state fallback can still produce a full frame.
    pub fn max_encoded_bytes(&self, tick: u64) -> usize {
        let Some((_, base)) = self.usable_baseline(tick) else {
            return MAX_FULL_FRAME_BYTES;
        };
        let delta_ceiling = MAX_FULL_FRAME_BYTES + base.0.len() * REMOVE_BYTES;
        self.policy.map_or(delta_ceiling, |p| {
            MAX_FULL_FRAME_BYTES.max(delta_ceiling.min(p.delta_bytes()))
        })
    }

    fn usable_baseline(&self, tick: u64) -> Option<&(u64, Arc<State>)> {
        self.acknowledged
            .as_ref()
            .filter(|(base_tick, _)| tick.saturating_sub(*base_tick) < HISTORY as u64)
    }

    pub fn snapshot(&mut self, index: &SpatialIndex<'_>, session: SessionId) -> Option<Snapshot> {
        self.snapshot_with_keyframe_budget(index, session, MAX_FULL_FRAME_BYTES)
            .expect("one complete frame always fits")
    }

    /// Generate a snapshot only if a required full frame fits the separate
    /// keyframe allowance. A deferral retains ACK, history, membership and age.
    /// Ordinary deltas do not consume this allowance.
    pub fn snapshot_with_keyframe_budget(
        &mut self,
        index: &SpatialIndex<'_>,
        session: SessionId,
        keyframe_bytes: usize,
    ) -> Result<Option<Snapshot>, KeyframeDeferred> {
        self.snapshot_with_query_budget(&mut index.query(), session, keyframe_bytes)
    }

    /// Same transactional snapshot rules, using a tick-local query shared
    /// sequentially by the single writer across active replicas.
    pub fn snapshot_with_query_budget(
        &mut self,
        query: &mut SpatialQuery<'_, '_>,
        session: SessionId,
        keyframe_bytes: usize,
    ) -> Result<Option<Snapshot>, KeyframeDeferred> {
        self.snapshot_with_query_budget_inner::<false>(
            query,
            session,
            keyframe_bytes,
            &mut ReplicaPhases::default(),
        )
    }

    /// Same snapshot transaction, with opt-in elapsed-phase accumulation.
    pub fn snapshot_with_query_budget_profiled(
        &mut self,
        query: &mut SpatialQuery<'_, '_>,
        session: SessionId,
        keyframe_bytes: usize,
        phases: &mut ReplicaPhases,
    ) -> Result<Option<Snapshot>, KeyframeDeferred> {
        self.snapshot_with_query_budget_inner::<true>(query, session, keyframe_bytes, phases)
    }

    fn snapshot_with_query_budget_inner<const PROFILE: bool>(
        &mut self,
        query: &mut SpatialQuery<'_, '_>,
        session: SessionId,
        keyframe_bytes: usize,
        phases: &mut ReplicaPhases,
    ) -> Result<Option<Snapshot>, KeyframeDeferred> {
        let world = query.index.world;
        let Some(player) = world.session(session) else {
            return Ok(None);
        };
        if !player.connected {
            return Ok(None);
        }
        let Some(observer) = world.entities().get(&player.entity) else {
            return Ok(None);
        };
        let tick = world.tick();
        if self.session.is_some_and(|bound| bound != session) {
            return Ok(None);
        }
        if self.last_sent.is_some_and(|last| last >= tick) {
            return Ok(None);
        }
        // The own entity must be present in every complete view.
        if self.usable_baseline(tick).is_none()
            && keyframe_bytes < SNAPSHOT_FRAME_OVERHEAD + UPSERT_BYTES
        {
            return Err(KeyframeDeferred);
        }
        // The latest advertised view is always the newest outstanding state,
        // or the confirmed state when its ACK consumed the last outstanding entry.
        // Resync clears both. Do not use the older delta baseline for hysteresis.
        let latest = self.sent.back().or(self.acknowledged.as_ref());
        let mut start = PROFILE.then(Instant::now);
        let current = query.index.relevant_with_scratch(
            observer,
            |id| latest.is_some_and(|(_, state)| state.get(id).is_some()),
            &mut query.scratch,
            self.policy.is_some() && self.usable_baseline(tick).is_some(),
        );
        phase_mark::<PROFILE>(&mut start, &mut phases.relevance);
        if PROFILE {
            phases.work.relevant_records = phases
                .work
                .relevant_records
                .saturating_add(current.0.len() as u64);
        }
        let (current, force_full, identical_hint) = if let Some(policy) = self.policy {
            self.schedule_state::<PROFILE>(
                current,
                (observer, tick),
                policy,
                keyframe_bytes,
                &mut query.scratch,
                phases,
            )?
        } else {
            if self.usable_baseline(tick).is_none() && full_size(&current) > keyframe_bytes {
                return Err(KeyframeDeferred);
            }
            (current, false, None)
        };
        let mut start = PROFILE.then(Instant::now);
        let usable_baseline = self.usable_baseline(tick);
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
        // Share only the immediately preceding immutable state of this
        // replica. Each tick still has its own ACK/history entry. A staged
        // state is never mutated through an Arc; signed zero is significant.
        let duplicate = self
            .sent
            .back()
            .or(self.acknowledged.as_ref())
            .filter(|(_, prior)| {
                debug_assert!(
                    identical_hint.is_none_or(|hint| hint == prior.bit_identical(&current))
                );
                identical_hint.unwrap_or_else(|| prior.bit_identical(&current))
            })
            .map(|(_, prior)| Arc::clone(prior));
        if PROFILE {
            phases.work.history_committed_records = phases
                .work
                .history_committed_records
                .saturating_add(current.0.len() as u64);
            if duplicate.is_some() {
                phases.work.history_duplicate_states =
                    phases.work.history_duplicate_states.saturating_add(1);
                phases.work.history_duplicate_records = phases
                    .work
                    .history_duplicate_records
                    .saturating_add(current.0.len() as u64);
            } else {
                phases.work.history_new_records = phases
                    .work
                    .history_new_records
                    .saturating_add(current.0.len() as u64);
            }
        }
        let retained = match duplicate {
            Some(prior) => {
                if current.0.capacity() <= 64 {
                    query.scratch.recycle_relevant(current);
                } else {
                    query.scratch.recycle_stage(current);
                }
                prior
            }
            None => Arc::new(current),
        };
        self.sent.push_back((tick, retained));
        if PROFILE {
            phases.work.emitted_upserts = phases
                .work
                .emitted_upserts
                .saturating_add(upserts.len() as u64);
            phases.work.emitted_removes = phases
                .work
                .emitted_removes
                .saturating_add(removes.len() as u64);
        }
        self.session = Some(session);
        self.last_sent = Some(tick);
        while self.sent.len() > HISTORY {
            self.sent.pop_front();
        }
        if PROFILE {
            // Sharing is adjacent-only, so equal pointers form contiguous
            // runs in chronological order even after ACK and expiry.
            let mut last = None;
            let mut capacity = 0;
            for (_, state) in self.acknowledged.iter().chain(self.sent.iter()) {
                let ptr = Arc::as_ptr(state);
                if last != Some(ptr) {
                    capacity += state.0.capacity() as u64;
                    last = Some(ptr);
                }
            }
            phases.work.peak_history_capacity_records =
                phases.work.peak_history_capacity_records.max(capacity);
        }
        phase_mark::<PROFILE>(&mut start, &mut phases.frame);
        Ok(Some(Snapshot {
            tick,
            baseline,
            last_input: player.last_applied_input,
            upserts,
            removes,
        }))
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
        self.selected_at.clear();
    }

    fn schedule_state<const PROFILE: bool>(
        &mut self,
        current: State,
        observer_tick: (&Entity, u64),
        policy: ReplicationPolicy,
        keyframe_bytes: usize,
        query_scratch: &mut QueryScratch<'_, '_>,
        phases: &mut ReplicaPhases,
    ) -> Result<(State, bool, Option<bool>), KeyframeDeferred> {
        let (observer, tick) = observer_tick;
        let scratch = &mut query_scratch.adaptive;
        let mut start = PROFILE.then(Instant::now);
        let Some((base_tick, base)) = self
            .acknowledged
            .as_ref()
            .filter(|(base_tick, _)| tick.saturating_sub(*base_tick) < HISTORY as u64)
        else {
            if PROFILE {
                phases.work.adaptive_no_baseline =
                    phases.work.adaptive_no_baseline.saturating_add(1);
            }
            if full_size(&current) > keyframe_bytes {
                query_scratch.recycle_relevant(current);
                phase_mark::<PROFILE>(&mut start, &mut phases.staging);
                return Err(KeyframeDeferred);
            }
            self.selected_at.replace_with(&current, tick);
            phase_mark::<PROFILE>(&mut start, &mut phases.staging);
            return Ok((current, true, None));
        };
        // Keep changes already advertised in newer, unconfirmed snapshots. Omitting them
        // from a later delta against the older confirmed baseline would roll back the view.
        let unconfirmed = self.sent.back().filter(|(last, _)| last > base_tick);
        // Small stationary views frequently have no changes at all. The
        // authoritative relevant view already contains the exact state that
        // independent staging would produce. Still check the confirmed-base
        // delta budget: an unconfirmed state may carry mandatory changes.
        if current.0.len() <= 64
            && unconfirmed
                .map_or(base, |(_, state)| state)
                .bit_identical(&current)
            && (unconfirmed.is_none() || delta_size(base, &current) <= policy.delta_bytes)
        {
            scratch.clear();
            if PROFILE {
                if unconfirmed.is_some() {
                    phases.work.adaptive_carried = phases.work.adaptive_carried.saturating_add(1);
                } else {
                    phases.work.adaptive_confirmed =
                        phases.work.adaptive_confirmed.saturating_add(1);
                }
                phases.work.noop_stage_frames = phases.work.noop_stage_frames.saturating_add(1);
                phases.work.noop_stage_records = phases
                    .work
                    .noop_stage_records
                    .saturating_add(current.0.len() as u64);
            }
            phase_mark::<PROFILE>(&mut start, &mut phases.staging);
            self.selected_at.retain_relevant(&current);
            self.selected_at.mark(observer.id, tick);
            phase_mark::<PROFILE>(&mut start, &mut phases.selection);
            return Ok((current, false, Some(true)));
        }
        let requested = unconfirmed.map_or(current.0.len(), |(_, state)| state.0.len());
        let reused = requested > 64 && query_scratch.staged.0.capacity() == requested;
        let buffer = if reused {
            std::mem::take(&mut query_scratch.staged).0
        } else {
            Vec::with_capacity(requested)
        };
        debug_assert!(buffer.is_empty());
        if PROFILE {
            if reused {
                phases.work.reused_stage_buffers =
                    phases.work.reused_stage_buffers.saturating_add(1);
            } else {
                phases.work.fresh_stage_buffers = phases.work.fresh_stage_buffers.saturating_add(1);
            }
        }
        let (mut staged, bytes, unchanged_before_selection) = if let Some((_, state)) = unconfirmed
        {
            if PROFILE {
                phases.work.adaptive_carried = phases.work.adaptive_carried.saturating_add(1);
                phases.work.carried_clone_records = phases
                    .work
                    .carried_clone_records
                    .saturating_add(state.0.len() as u64);
            }
            let mut staged = State(buffer);
            staged.0.extend_from_slice(&state.0);
            let mut relevant = current.keys().peekable();
            staged.retain(|id, _| {
                while relevant.peek().is_some_and(|key| *key < id) {
                    relevant.next();
                }
                relevant.peek().is_some_and(|key| *key == id)
            });
            // Retention only removes records. Own replacement preserves
            // identity iff its exact bits already match the latest state.
            let retained_all = staged.0.len() == state.0.len();
            let unchanged = match staged.0.binary_search_by_key(&observer.id, |e| e.id) {
                Ok(i) => {
                    let same = retained_all && entity_bits_equal(&staged.0[i], observer);
                    staged.0[i] = *observer;
                    same
                }
                Err(i) => {
                    debug_assert!(staged.0.len() < MAX_VISIBLE);
                    staged.0.insert(i, *observer);
                    false
                }
            };
            let bytes = delta_size(base, &staged);
            (staged, bytes, unchanged)
        } else {
            if PROFILE {
                phases.work.adaptive_confirmed = phases.work.adaptive_confirmed.saturating_add(1);
            }
            let (staged, bytes) = stage_confirmed_candidates(
                base,
                &current,
                observer,
                tick,
                &self.selected_at,
                scratch,
                buffer,
            );
            // Confirmed staging preserves previous bits on value-equal own
            // positions, and charges every other membership/own change.
            (staged, bytes, bytes == SNAPSHOT_FRAME_OVERHEAD)
        };
        if PROFILE {
            phases.work.staged_records = phases
                .work
                .staged_records
                .saturating_add(staged.0.len() as u64);
        }
        if bytes > policy.delta_bytes {
            if PROFILE {
                phases.work.fallback_keyframes = phases.work.fallback_keyframes.saturating_add(1);
                phases.work.abandoned_staged_records = phases
                    .work
                    .abandoned_staged_records
                    .saturating_add(staged.0.len() as u64);
            }
            // Mandatory removals or carried state cannot fit. A full current keyframe clears
            // stale entries and remains within the independently bounded full-frame cap.
            scratch.clear();
            query_scratch.recycle_stage(staged);
            if full_size(&current) > keyframe_bytes {
                query_scratch.recycle_relevant(current);
                phase_mark::<PROFILE>(&mut start, &mut phases.staging);
                return Err(KeyframeDeferred);
            }
            self.selected_at.replace_with(&current, tick);
            phase_mark::<PROFILE>(&mut start, &mut phases.staging);
            return Ok((current, true, None));
        }
        phase_mark::<PROFILE>(&mut start, &mut phases.staging);
        // Required full-frame admission has been decided; only now mutate age
        // metadata. An earlier deferral cannot consume a candidate's age.
        self.selected_at.retain_relevant(&current);
        self.selected_at.mark(observer.id, tick);
        let request = SelectionRequest {
            observer,
            tick,
            budget: CandidateBudget {
                used: bytes,
                limit: policy.delta_bytes,
            },
        };
        let (candidates, admitted) = if unconfirmed.is_some() {
            schedule_candidates(
                &mut staged,
                &current,
                Some(base),
                &mut self.selected_at,
                request,
                scratch,
            )
        } else {
            let positive = scratch.len() * UPSERT_BYTES;
            let candidates = scratch.len();
            let admitted = admit_candidates(
                &mut staged,
                &current,
                &mut self.selected_at,
                request,
                scratch,
                positive,
            );
            (candidates, admitted)
        };
        if PROFILE {
            phases.work.candidate_records = phases
                .work
                .candidate_records
                .saturating_add(candidates as u64);
            phases.work.admitted_candidates = phases
                .work
                .admitted_candidates
                .saturating_add(admitted as u64);
        }
        query_scratch.recycle_relevant(current);
        phase_mark::<PROFILE>(&mut start, &mut phases.selection);
        // All admitted candidates are unique non-own changes against the
        // stage; no candidate can undo removal of an irrelevant record.
        // If any change occurred, the previous complete state is distinct.
        Ok((
            staged,
            false,
            Some(unchanged_before_selection && admitted == 0),
        ))
    }
}

// Independent previous two-pass reference for the confirmed-only path.
#[cfg(test)]
fn stage_confirmed(base: &State, current: &State, observer: &Entity) -> (State, usize) {
    let mut staged = base.clone();
    let mut relevant = current.keys().peekable();
    let mut bytes = SNAPSHOT_FRAME_OVERHEAD;
    staged.0.retain_mut(|entity| {
        while relevant.peek().is_some_and(|key| **key < entity.id) {
            relevant.next();
        }
        if relevant.peek().is_none_or(|key| **key != entity.id) {
            bytes += REMOVE_BYTES;
            return false;
        }
        if entity.id == observer.id && entity != observer {
            *entity = *observer;
            bytes += UPSERT_BYTES;
        }
        true
    });
    if staged.get(&observer.id).is_none() {
        staged.insert(observer.id, *observer);
        bytes += UPSERT_BYTES;
    }
    (staged, bytes)
}

// With no newer advertised state, every eligible non-own change costs one
// upsert. Construct the exact staged intersection and collect candidates
// from the same ordered pass over the confirmed and relevant states. Ages
// are read-only until the caller has decided mandatory keyframe admission.
fn stage_confirmed_candidates(
    base: &State,
    current: &State,
    observer: &Entity,
    tick: u64,
    selected_at: &SelectionAges,
    candidates: &mut Vec<Candidate>,
    mut staged: Vec<Entity>,
) -> (State, usize) {
    debug_assert!(staged.is_empty() && staged.capacity() >= current.0.len());
    let mut bytes = SNAPSHOT_FRAME_OVERHEAD;
    let mut old = base.0.as_slice();
    let mut ages = selected_at.0.as_slice();
    candidates.clear();
    debug_assert!(current.get(&observer.id).is_some());
    for (index, entity) in current.0.iter().enumerate() {
        while old.first().is_some_and(|before| before.id < entity.id) {
            bytes += REMOVE_BYTES;
            old = &old[1..];
        }
        let prior = if old.first().is_some_and(|before| before.id == entity.id) {
            let (before, tail) = old.split_first().unwrap();
            old = tail;
            Some(before)
        } else {
            None
        };
        if entity.id == observer.id {
            // Preserve the exact previous bits when value equality holds
            // (in particular signed zero), just as the previous staging path.
            if let Some(before) = prior.filter(|before| *before == observer) {
                staged.push(*before);
            } else {
                staged.push(*observer);
                bytes += UPSERT_BYTES;
            }
            continue;
        }
        if let Some(before) = prior {
            staged.push(*before);
            if before == entity {
                continue;
            }
        }
        while ages.first().is_some_and(|(id, _)| *id < entity.id) {
            ages = &ages[1..];
        }
        let age = ages
            .first()
            .filter(|(id, _)| *id == entity.id)
            .map_or(u64::MAX, |(_, last)| tick.saturating_sub(*last));
        let distance = observer.position.distance_squared(entity.position);
        if prior.is_some() && age < update_interval(entity.kind, distance) {
            continue;
        }
        candidates.push(Candidate {
            age,
            distance,
            index: u16::try_from(index).expect("bounded visibility offset"),
            cost: UPSERT_BYTES as i16,
        });
    }
    bytes += old.len() * REMOVE_BYTES;
    debug_assert!(staged.len() <= MAX_VISIBLE);
    (State(staged), bytes)
}

fn full_size(state: &State) -> usize {
    SNAPSHOT_FRAME_OVERHEAD + state.0.len() * UPSERT_BYTES
}

// A candidate names a unique ID-sorted record in this query's current state.
// Offsets, unlike references, let the bounded vector be reused between peers.
// MAX_VISIBLE fits u16; adjustments are between -UPSERT_BYTES and UPSERT_BYTES.
const _: () = assert!(
    MAX_VISIBLE <= u16::MAX as usize
        && UPSERT_BYTES <= i16::MAX as usize
        && REMOVE_BYTES <= UPSERT_BYTES
);
#[derive(Clone, Copy)]
struct Candidate {
    age: u64,
    distance: f32,
    index: u16,
    cost: i16,
}

impl Candidate {
    fn entity<'a>(&self, current: &'a State) -> &'a Entity {
        &current.0[usize::from(self.index)]
    }
}

fn priority(a: &Candidate, b: &Candidate) -> std::cmp::Ordering {
    // The current state has strictly increasing unique IDs, so an offset
    // tie-breaker is exactly the previous entity-ID tie-breaker.
    b.age
        .cmp(&a.age)
        .then_with(|| a.distance.total_cmp(&b.distance))
        .then_with(|| a.index.cmp(&b.index))
}

struct CandidateBudget {
    used: usize,
    limit: usize,
}

struct SelectionRequest<'a> {
    observer: &'a Entity,
    tick: u64,
    budget: CandidateBudget,
}

// Preserve the exact chosen IDs while updating a compact sorted buffer once.
// A large accepted batch otherwise performs one binary search and a possible
// suffix move for every insert. Count absent IDs, then merge backward into
// the same allocation; an unchanged prefix needs no copy.
fn merge_selected<T: Copy>(
    entries: &mut Vec<T>,
    selected: &[Candidate],
    current: &State,
    key: impl Fn(&T) -> EntityId,
    value: impl Fn(&Candidate) -> T,
) {
    if selected.is_empty() {
        return;
    }
    debug_assert!(selected.windows(2).all(|p| p[0].index < p[1].index));
    let old_len = entries.len();
    let mut cursor = 0;
    let mut missing = 0;
    for candidate in selected {
        let id = candidate.entity(current).id;
        while cursor < old_len && key(&entries[cursor]) < id {
            cursor += 1;
        }
        if cursor == old_len || key(&entries[cursor]) != id {
            missing += 1;
        }
    }
    let new_len = old_len + missing;
    debug_assert!(new_len <= MAX_VISIBLE);
    entries.resize(new_len, value(selected.last().unwrap()));
    let mut old = old_len;
    let mut pending = selected.len();
    let mut out = new_len;
    while pending > 0 {
        let candidate = &selected[pending - 1];
        out -= 1;
        let id = candidate.entity(current).id;
        if old > 0 && key(&entries[old - 1]) > id {
            old -= 1;
            entries[out] = entries[old];
        } else {
            if old > 0 && key(&entries[old - 1]) == id {
                old -= 1;
            }
            entries[out] = value(candidate);
            pending -= 1;
        }
    }
    debug_assert_eq!(old, out);
}

fn apply_selected(
    staged: &mut State,
    ages: &mut SelectionAges,
    selected: &mut [Candidate],
    current: &State,
    tick: u64,
) {
    // Sparse changes are cheaper with the existing keyed update.
    if selected.len() < 16 {
        for candidate in selected {
            let entity = candidate.entity(current);
            staged.insert(entity.id, *entity);
            ages.mark(entity.id, tick);
        }
        return;
    }
    if !selected.windows(2).all(|p| p[0].index < p[1].index) {
        selected.sort_unstable_by_key(|c| c.index);
    }
    merge_selected(
        &mut staged.0,
        selected,
        current,
        |e| e.id,
        |c| *c.entity(current),
    );
    merge_selected(
        &mut ages.0,
        selected,
        current,
        |pair| pair.0,
        |c| (c.entity(current).id, tick),
    );
}

fn schedule_candidates(
    staged: &mut State,
    current: &State,
    // None means staged was derived directly from the confirmed state by
    // removing irrelevant IDs and replacing own state. Every changed
    // non-own candidate then costs exactly one upsert, no baseline lookup.
    base: Option<&State>,
    selected_at: &mut SelectionAges,
    request: SelectionRequest<'_>,
    candidates: &mut Vec<Candidate>,
) -> (usize, usize) {
    let SelectionRequest {
        observer,
        tick,
        budget,
    } = request;
    candidates.clear();
    let mut positive = 0usize;
    // Both the diff and ages are ordered by ID. Advance the age cursor only
    // for changed, non-own records; missing age still means maximum priority.
    let mut ages = selected_at.0.iter().peekable();
    // Eligible changed records arrive in increasing ID order. Keep the
    // corresponding confirmed-state cursor monotonic instead of repeatedly
    // searching the same prefix; byte adjustments still use the same record.
    // Small views have little repeated lookup work; keep the original binary
    // lookup there. This is a fixed local work threshold, not a view policy.
    let mut baseline_cursor = base
        .filter(|state| state.0.len() > 64)
        .map(|state| state.0.as_slice());
    for_diff_indexed(
        staged,
        current,
        |before, after| before == after,
        |prior, next| {
            if let Some((index, entity)) = next.filter(|(_, e)| e.id != observer.id) {
                let distance = observer.position.distance_squared(entity.position);
                while ages.peek().is_some_and(|(id, _)| *id < entity.id) {
                    ages.next();
                }
                let age = ages
                    .peek()
                    .filter(|(id, _)| *id == entity.id)
                    .map_or(u64::MAX, |(_, last)| tick.saturating_sub(*last));
                if prior.is_some() && age < update_interval(entity.kind, distance) {
                    return;
                }
                let cost = if let Some(base) = base {
                    let old = if let Some(remaining) = &mut baseline_cursor {
                        while remaining.first().is_some_and(|old| old.id < entity.id) {
                            *remaining = &remaining[1..];
                        }
                        remaining.first().filter(|old| old.id == entity.id)
                    } else {
                        base.get(&entity.id)
                    };
                    let before = match (prior, old) {
                        (Some(a), Some(b)) if a == b => 0,
                        (Some(_), _) => UPSERT_BYTES,
                        (None, Some(_)) => REMOVE_BYTES,
                        (None, None) => 0,
                    };
                    let after = if old == Some(entity) { 0 } else { UPSERT_BYTES };
                    after as i16 - before as i16
                } else {
                    UPSERT_BYTES as i16
                };
                if cost > 0 {
                    positive += cost as usize;
                }
                candidates.push(Candidate {
                    age,
                    distance,
                    index: u16::try_from(index).expect("bounded visibility offset"),
                    cost,
                });
            }
        },
    );
    let considered = candidates.len();
    let admitted = admit_candidates(
        staged,
        current,
        selected_at,
        SelectionRequest {
            observer,
            tick,
            budget,
        },
        candidates,
        positive,
    );
    (considered, admitted)
}

fn admit_candidates(
    staged: &mut State,
    current: &State,
    selected_at: &mut SelectionAges,
    request: SelectionRequest<'_>,
    candidates: &mut Vec<Candidate>,
    positive: usize,
) -> usize {
    let SelectionRequest { tick, budget, .. } = request;
    let mut bytes = budget.used;
    let remaining = budget.limit - bytes;
    if positive > remaining {
        // Uniform positive adjustments admit exactly the best k candidates;
        // their application order cannot affect any other unique ID or byte cost.
        // Mixed costs must preserve the original full ordered pass: later refunds
        // may enable a subsequent candidate, but never retry an earlier rejection.
        if let Some(first) = candidates
            .first()
            .filter(|first| first.cost > 0 && candidates.iter().all(|c| c.cost == first.cost))
        {
            let keep = remaining / first.cost as usize;
            if keep > 0 {
                candidates.select_nth_unstable_by(keep, priority);
            }
            candidates.truncate(keep);
        } else {
            candidates.sort_unstable_by(priority);
        }
    }
    // Finalize the exact ordered byte decisions before changing either
    // buffer. Every cost is independently additive for one unique ID, so
    // reordering only the already-admitted updates cannot change admission.
    candidates.retain(|candidate| {
        let next = bytes
            .checked_add_signed(isize::from(candidate.cost))
            .expect("bounded delta adjustment");
        if next <= budget.limit {
            bytes = next;
            true
        } else {
            false
        }
    });
    apply_selected(staged, selected_at, candidates, current, tick);
    let admitted = candidates.len();
    // No offsets survive their corresponding current state.
    candidates.clear();
    admitted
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
    visit: impl FnMut(Option<&'a Entity>, Option<&'b Entity>),
) {
    for_diff_with(base, state, |before, after| before == after, visit);
}

fn for_diff_with<'a, 'b>(
    base: &'a State,
    state: &'b State,
    equal: impl Fn(&Entity, &Entity) -> bool,
    mut visit: impl FnMut(Option<&'a Entity>, Option<&'b Entity>),
) {
    for_diff_indexed(base, state, equal, |before, after| {
        visit(before, after.map(|(_, entity)| entity))
    });
}

fn for_diff_indexed<'a, 'b>(
    base: &'a State,
    state: &'b State,
    equal: impl Fn(&Entity, &Entity) -> bool,
    mut visit: impl FnMut(Option<&'a Entity>, Option<(usize, &'b Entity)>),
) {
    use std::cmp::Ordering;
    let mut old = base.0.as_slice();
    let mut new = state.0.as_slice();
    let mut index = 0usize;
    while let (Some((before, old_tail)), Some((after, new_tail))) =
        (old.split_first(), new.split_first())
    {
        match before.id.cmp(&after.id) {
            Ordering::Less => {
                visit(Some(before), None);
                old = old_tail;
            }
            Ordering::Greater => {
                visit(None, Some((index, after)));
                new = new_tail;
                index += 1;
            }
            Ordering::Equal => {
                if !equal(before, after) {
                    visit(Some(before), Some((index, after)));
                }
                old = old_tail;
                new = new_tail;
                index += 1;
            }
        }
    }
    for before in old {
        visit(Some(before), None);
    }
    for (offset, after) in new.iter().enumerate() {
        visit(None, Some((index + offset, after)));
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

#[cfg(test)]
mod adaptive_selection_tests {
    use super::*;
    use flare_core::Vec3;

    fn entity(id: u64, x: f32) -> Entity {
        Entity {
            id: EntityId(id),
            kind: EntityKind::Player,
            dimension: 0,
            position: Vec3::new(x, 0.0, 0.0),
        }
    }

    #[test]
    fn selected_reference_order_matches_copied_state_at_capacity() {
        for size in [0, 1, 2, 15, 16, 17, 127, 511, MAX_VISIBLE] {
            let entities: Vec<_> = (0..size)
                .map(|i| {
                    let mut e = entity((i as u64 + 1) * 17, (i % 37) as f32 - 18.0);
                    if i % 7 == 0 {
                        e.position.z = -0.0;
                    }
                    e
                })
                .collect();
            let expected: State = entities.iter().map(|e| (e.id, *e)).collect();
            let check = |actual: State| {
                assert_eq!(actual, expected);
                assert!(actual.0.windows(2).all(|w| w[0].id < w[1].id));
                for (a, b) in actual.values().zip(expected.values()) {
                    assert_eq!(position_key(a), position_key(b));
                }
            };
            let mut candidates: Vec<_> = entities
                .iter()
                .map(|e| (e.position.x * e.position.x, e))
                .collect();
            check(State::from_selected(&mut candidates, None));
            candidates.reverse();
            check(State::from_selected(&mut candidates, None));
            candidates.sort_unstable_by_key(|(_, e)| e.id.0.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            check(State::from_selected(&mut candidates, None));
        }
    }

    #[test]
    fn query_relevant_buffer_reuses_exact_capacity_without_retaining_records() {
        let originals: Vec<_> = (1..=MAX_VISIBLE as u64).map(|id| entity(id, 1.0)).collect();
        let mut refs: Vec<_> = originals.iter().map(|e| (1.0, e)).collect();
        let mut scratch = QueryScratch::default();
        let first = State::from_selected(&mut refs, Some(&mut scratch.relevant));
        let ptr = first.0.as_ptr();
        scratch.recycle_relevant(first);
        assert!(scratch.relevant.0.is_empty());
        assert_eq!(scratch.relevant.0.capacity(), MAX_VISIBLE);
        let changed: Vec<_> = originals.iter().map(|e| entity(e.id.0, -0.0)).collect();
        let mut refs: Vec<_> = changed.iter().rev().map(|e| (0.0, e)).collect();
        // A sparse intervening observer must not consume or inflate its history
        // from the dense scratch allocation.
        let sparse = State::from_selected(&mut refs[..3], Some(&mut scratch.relevant));
        assert_eq!(sparse.0.capacity(), 3);
        assert_eq!(scratch.relevant.0.as_ptr(), ptr);
        scratch.recycle_relevant(sparse);
        let second = State::from_selected(&mut refs, Some(&mut scratch.relevant));
        assert_eq!(second.0.as_ptr(), ptr);
        assert_eq!(scratch.relevant.0.capacity(), 0);
        assert_eq!(second.0, changed);
        assert!(second
            .0
            .iter()
            .all(|e| e.position.x.to_bits() == (-0.0f32).to_bits()));
    }

    #[test]
    fn shared_adaptive_query_recycles_only_the_temporary_relevant_state() {
        use flare_core::{AccountId, CharacterId, ConnectionId};
        let mut world = World::default();
        let sessions: Vec<_> = (1..=2)
            .map(|id| {
                world
                    .join(
                        AccountId(id),
                        ConnectionId(id),
                        CharacterId(id),
                        0,
                        Vec3::default(),
                    )
                    .unwrap()
            })
            .collect();
        for _ in 0..MAX_VISIBLE {
            world.spawn_object(0, Vec3::default()).unwrap();
        }
        let mut replicas = [
            ClientReplica::with_policy(ReplicationPolicy::default()),
            ClientReplica::with_policy(ReplicationPolicy::default()),
        ];
        for (replica, session) in replicas.iter_mut().zip(&sessions) {
            let first = replica
                .snapshot(&SpatialIndex::build(&world), *session)
                .unwrap();
            assert!(replica.acknowledge(first.tick));
        }
        world.step();
        let index = SpatialIndex::build(&world);
        let mut query = index.query();
        let first = replicas[0]
            .snapshot_with_query_budget(&mut query, sessions[0], MAX_FULL_FRAME_BYTES)
            .unwrap()
            .unwrap();
        assert!(first.baseline.is_some());
        assert_eq!(query.scratch.relevant.0.capacity(), MAX_VISIBLE);
        assert!(query.scratch.relevant.0.is_empty());
        let ptr = query.scratch.relevant.0.as_ptr();
        assert_ne!(replicas[0].sent.back().unwrap().1 .0.as_ptr(), ptr);
        assert_eq!(query.scratch.staged.0.capacity(), MAX_VISIBLE);
        assert!(query.scratch.staged.0.is_empty());
        let stage_ptr = query.scratch.staged.0.as_ptr();
        let mut phases = ReplicaPhases::default();
        let second = replicas[1]
            .snapshot_with_query_budget_profiled(
                &mut query,
                sessions[1],
                MAX_FULL_FRAME_BYTES,
                &mut phases,
            )
            .unwrap()
            .unwrap();
        assert!(second.baseline.is_some());
        assert_eq!(query.scratch.relevant.0.as_ptr(), ptr);
        assert!(query.scratch.relevant.0.is_empty());
        assert_ne!(replicas[1].sent.back().unwrap().1 .0.as_ptr(), ptr);
        assert_eq!(phases.work.reused_stage_buffers, 1);
        assert_eq!(phases.work.fresh_stage_buffers, 0);
        assert_eq!(query.scratch.staged.0.as_ptr(), stage_ptr);
        assert_ne!(replicas[1].sent.back().unwrap().1 .0.as_ptr(), stage_ptr);
        // Eager full publication does not consume the adaptive scratch.
        let mut eager = ClientReplica::default();
        let frame = eager
            .snapshot_with_query_budget(&mut query, sessions[1], MAX_FULL_FRAME_BYTES)
            .unwrap()
            .unwrap();
        assert!(frame.baseline.is_none());
        assert_eq!(query.scratch.relevant.0.as_ptr(), ptr);
        assert_ne!(eager.sent.back().unwrap().1 .0.as_ptr(), ptr);
    }

    #[test]
    fn selected_batch_merge_matches_keyed_updates_for_sparse_dense_and_edges() {
        let initial: State = (1..=256u64)
            .map(|id| (EntityId(id * 2), entity(id * 2, 0.0)))
            .collect();
        let initial_ages = SelectionAges(
            initial
                .keys()
                .filter(|id| id.0 % 4 == 0)
                .map(|id| (*id, 7))
                .collect(),
        );
        for count in [0, 1, 15, 16, 17, 64, 128, 256, 512] {
            let mut actual = initial.clone();
            let mut ages = initial_ages.clone();
            let entities: Vec<_> = (1..=count as u64).rev().map(|id| entity(id, 1.0)).collect();
            let current: State = entities.iter().map(|e| (e.id, *e)).collect();
            let mut selected: Vec<_> = (0..count)
                .rev()
                .map(|index| Candidate {
                    age: 1,
                    distance: 0.0,
                    index: index as u16,
                    cost: UPSERT_BYTES as i16,
                })
                .collect();
            let mut expected: BTreeMap<_, _> = initial.iter().map(|(id, e)| (*id, *e)).collect();
            let mut expected_ages = initial_ages.to_map();
            for e in &entities {
                expected.insert(e.id, *e);
                expected_ages.insert(e.id, 20);
            }
            apply_selected(&mut actual, &mut ages, &mut selected, &current, 20);
            assert_eq!(
                actual
                    .iter()
                    .map(|(id, e)| (*id, *e))
                    .collect::<BTreeMap<_, _>>(),
                expected
            );
            assert_eq!(ages.to_map(), expected_ages);
            assert!(actual.len() <= MAX_VISIBLE && ages.0.len() <= MAX_VISIBLE);
            assert!(actual.0.windows(2).all(|p| p[0].id < p[1].id));
            assert!(ages.0.windows(2).all(|p| p[0].0 < p[1].0));
        }
        // All updates into an empty buffer, including the final capacity.
        let entities: Vec<_> = (1..=512u64).map(|id| entity(id, 1.0)).collect();
        let current: State = entities.iter().map(|e| (e.id, *e)).collect();
        let mut selected: Vec<_> = (0..MAX_VISIBLE)
            .map(|index| Candidate {
                age: 1,
                distance: 0.0,
                index: index as u16,
                cost: 0,
            })
            .collect();
        let mut actual = State::default();
        let mut ages = SelectionAges::default();
        apply_selected(&mut actual, &mut ages, &mut selected, &current, 20);
        assert_eq!(actual.0, entities);
        assert_eq!(ages.0.len(), MAX_VISIBLE);
    }

    #[test]
    fn contiguous_ages_preserve_exact_relevance_and_updates_at_capacity() {
        let mut ages = SelectionAges::default();
        let mut expected = BTreeMap::new();
        for tick in 1..=64u64 {
            // Alternate overlapping, disjoint and sparse memberships, then
            // mark in reverse order to exercise insertion as well as updates.
            let start = if tick % 4 == 0 {
                2 * MAX_VISIBLE as u64
            } else {
                tick * 3
            };
            let relevant: State = (start..start + MAX_VISIBLE as u64)
                .filter(|id| tick % 3 != 0 || id % 3 == 0)
                .map(|id| (EntityId(id), entity(id, 0.0)))
                .collect();
            if tick % 7 == 0 {
                ages.replace_with(&relevant, tick);
                expected = relevant.keys().map(|id| (*id, tick)).collect();
            } else {
                ages.retain_relevant(&relevant);
                expected.retain(|id, _| relevant.contains_key(id));
                for id in relevant
                    .0
                    .iter()
                    .rev()
                    .filter(|e| (tick + e.id.0) % 2 == 0)
                    .map(|e| e.id)
                {
                    ages.mark(id, tick);
                    expected.insert(id, tick);
                }
            }
            assert_eq!(ages.to_map(), expected);
            assert!(ages.0.len() <= MAX_VISIBLE);
            assert!(ages.0.windows(2).all(|pair| pair[0].0 < pair[1].0));
        }
        ages.clear();
        assert!(ages.0.is_empty());
    }

    #[test]
    fn deferred_mandatory_keyframe_leaves_every_replica_field_unchanged() {
        use flare_core::{AccountId, CharacterId, ConnectionId};
        let mut world = World::default();
        let session = world
            .join(
                AccountId(1),
                ConnectionId(1),
                CharacterId(1),
                0,
                Vec3::default(),
            )
            .unwrap();
        let objects: Vec<_> = (0..8)
            .map(|_| world.spawn_object(0, Vec3::default()).unwrap())
            .collect();
        let mut replica = ClientReplica::with_policy(ReplicationPolicy::new(62).unwrap());
        let first = replica
            .snapshot(&SpatialIndex::build(&world), session)
            .unwrap();
        assert!(replica.acknowledge(first.tick));
        world.step();
        replica
            .snapshot(&SpatialIndex::build(&world), session)
            .unwrap();
        for id in objects {
            world.despawn_non_player(id).unwrap();
        }
        world.step();
        let before = (
            replica.session,
            replica.last_sent,
            replica.sent.clone(),
            replica.acknowledged.clone(),
            replica.policy,
            replica.selected_at.clone(),
        );
        assert_eq!(
            replica.snapshot_with_keyframe_budget(&SpatialIndex::build(&world), session, 0),
            Err(KeyframeDeferred)
        );
        assert_eq!(
            (
                replica.session,
                replica.last_sent,
                replica.sent.clone(),
                replica.acknowledged.clone(),
                replica.policy,
                replica.selected_at.clone()
            ),
            before
        );
    }

    #[test]
    fn contiguous_state_mutation_and_diff_match_independent_map_at_capacity() {
        let mut state: State = (1..=MAX_VISIBLE as u64)
            .rev()
            .map(|id| (EntityId(id), entity(id, 0.0)))
            .collect();
        let base = state.clone();
        let mut expected: BTreeMap<_, _> = base.iter().map(|(id, e)| (*id, *e)).collect();
        let original = expected.clone();
        state.retain(|id, _| id.0 % 2 == 0);
        expected.retain(|id, _| id.0 % 2 == 0);
        for id in (2..=MAX_VISIBLE as u64).step_by(4) {
            state.insert(EntityId(id), entity(id, 1.0));
            expected.insert(EntityId(id), entity(id, 1.0));
        }
        for id in (MAX_VISIBLE as u64 + 1..=MAX_VISIBLE as u64 * 3 / 2).rev() {
            state.insert(EntityId(id), entity(id, 2.0));
            expected.insert(EntityId(id), entity(id, 2.0));
        }
        assert_eq!(state.len(), MAX_VISIBLE);
        assert_eq!(
            state.keys().copied().collect::<Vec<_>>(),
            expected.keys().copied().collect::<Vec<_>>()
        );
        assert_eq!(
            state.values().copied().collect::<Vec<_>>(),
            expected.values().copied().collect::<Vec<_>>()
        );
        let mut upserts = Vec::new();
        let mut removes = Vec::new();
        for_diff(&base, &state, |before, after| match (before, after) {
            (_, Some(e)) => upserts.push(*e),
            (Some(e), None) => removes.push(e.id),
            _ => unreachable!(),
        });
        assert_eq!(
            upserts,
            expected
                .values()
                .filter(|e| original.get(&e.id) != Some(*e))
                .copied()
                .collect::<Vec<_>>()
        );
        assert_eq!(
            removes,
            original
                .keys()
                .filter(|id| !expected.contains_key(id))
                .copied()
                .collect::<Vec<_>>()
        );
        assert_eq!(
            delta_size(&base, &state),
            SNAPSHOT_FRAME_OVERHEAD + upserts.len() * UPSERT_BYTES + removes.len() * REMOVE_BYTES
        );
    }

    // Reference: original full sort and per-candidate budget lookups. Keep this
    // independent from the precomputed-cost/partition implementation for exact parity.
    fn reference(
        staged: &mut BTreeMap<EntityId, Entity>,
        current: &BTreeMap<EntityId, Entity>,
        base: &BTreeMap<EntityId, Entity>,
        selected_at: &mut BTreeMap<EntityId, u64>,
        observer: &Entity,
        tick: u64,
        budget: CandidateBudget,
    ) {
        let mut bytes = budget.used;
        let mut candidates = Vec::new();
        for e in current.values() {
            let prior = staged.get(&e.id);
            if e.id != observer.id && prior != Some(e) {
                let distance = observer.position.distance_squared(e.position);
                let age = selected_at
                    .get(&e.id)
                    .map_or(u64::MAX, |last| tick.saturating_sub(*last));
                if prior.is_none() || age >= update_interval(e.kind, distance) {
                    candidates.push((age, distance, e));
                }
            }
        }
        candidates.sort_unstable_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.total_cmp(&b.1))
                .then_with(|| a.2.id.cmp(&b.2.id))
        });
        for (_, _, e) in candidates {
            let before = match (staged.get(&e.id), base.get(&e.id)) {
                (Some(a), Some(b)) if a == b => 0,
                (Some(_), _) => UPSERT_BYTES,
                (None, Some(_)) => REMOVE_BYTES,
                (None, None) => 0,
            };
            let after = if base.get(&e.id) == Some(e) {
                0
            } else {
                UPSERT_BYTES
            };
            let next = bytes - before + after;
            if next <= budget.limit {
                staged.insert(e.id, *e);
                selected_at.insert(e.id, tick);
                bytes = next;
            }
        }
    }

    fn parity(
        staged: &State,
        current: &State,
        base: &State,
        ages: &BTreeMap<EntityId, u64>,
        observer: &Entity,
        tick: u64,
        limit: usize,
    ) -> (State, BTreeMap<EntityId, u64>) {
        let used = delta_size(base, staged);
        assert!(used <= limit);
        let mut actual = staged.clone();
        let mut actual_ages = SelectionAges::from_map(ages);
        let mut expected: BTreeMap<_, _> = staged.iter().map(|(id, e)| (*id, *e)).collect();
        let current_map = current.iter().map(|(id, e)| (*id, *e)).collect();
        let base_map = base.iter().map(|(id, e)| (*id, *e)).collect();
        let mut expected_ages = ages.clone();
        schedule_candidates(
            &mut actual,
            current,
            Some(base),
            &mut actual_ages,
            SelectionRequest {
                observer,
                tick,
                budget: CandidateBudget { used, limit },
            },
            &mut Vec::new(),
        );
        reference(
            &mut expected,
            &current_map,
            &base_map,
            &mut expected_ages,
            observer,
            tick,
            CandidateBudget { used, limit },
        );
        assert_eq!(
            actual
                .iter()
                .map(|(id, e)| (*id, *e))
                .collect::<BTreeMap<_, _>>(),
            expected
        );
        assert_eq!(actual_ages.to_map(), expected_ages);
        assert!(delta_size(base, &actual) <= limit);
        (actual, actual_ages.to_map())
    }

    #[test]
    fn uniform_positive_partition_matches_full_sort_for_every_slot_budget_and_id_tie() {
        let observer = entity(1, 0.0);
        let base: State = (1..=MAX_VISIBLE as u64)
            .map(|id| (EntityId(id), entity(id, 0.0)))
            .collect();
        let mut current = base.clone();
        for id in 2..=MAX_VISIBLE as u64 {
            current.insert(EntityId(id), entity(id, 1.0));
        }
        let ages: BTreeMap<_, _> = base.keys().map(|id| (*id, 1)).collect();
        for slots in [0, 1, 2, 16, 128, 510, 511] {
            let limit = SNAPSHOT_FRAME_OVERHEAD + slots * UPSERT_BYTES;
            let (actual, updated) = parity(&base, &current, &base, &ages, &observer, 10, limit);
            let (mut fast, used) = stage_confirmed(&base, &current, &observer);
            let mut fast_ages = SelectionAges::from_map(&ages);
            assert_eq!(used, SNAPSHOT_FRAME_OVERHEAD);
            schedule_candidates(
                &mut fast,
                &current,
                None,
                &mut fast_ages,
                SelectionRequest {
                    observer: &observer,
                    tick: 10,
                    budget: CandidateBudget { used, limit },
                },
                &mut Vec::new(),
            );
            assert_eq!(fast, actual);
            assert_eq!(fast_ages.to_map(), updated);
            let chosen: Vec<_> = actual
                .iter()
                .filter(|(id, e)| base.get(id) != Some(*e))
                .map(|(id, _)| id.0)
                .collect();
            assert_eq!(chosen, (2..2 + slots as u64).collect::<Vec<_>>());
            assert_eq!(updated.values().filter(|&&t| t == 10).count(), slots);
        }
    }

    #[test]
    fn compact_adaptive_scratch_reuses_capacity_for_different_current_states() {
        #[cfg(target_arch = "x86_64")]
        assert_eq!(std::mem::size_of::<Candidate>(), 16);
        let observer = entity(1, 0.0);
        let mut scratch = Vec::new();
        let mut warm = None;
        for (round, count) in [MAX_VISIBLE - 1, 0, 32, MAX_VISIBLE - 1]
            .into_iter()
            .enumerate()
        {
            let offset = (round as u64 + 1) * 10_000;
            let base: State = std::iter::once(observer)
                .chain((0..count).map(|i| entity(offset + i as u64 * 17, 0.0)))
                .map(|e| (e.id, e))
                .collect();
            let mut current = base.clone();
            for e in &mut current.0 {
                if e.id != observer.id {
                    e.position.x = 1.0;
                }
            }
            let ages: BTreeMap<_, _> = base.keys().map(|id| (*id, 1)).collect();
            let limit = SNAPSHOT_FRAME_OVERHEAD + 40 * UPSERT_BYTES;
            let (expected, expected_ages) =
                parity(&base, &current, &base, &ages, &observer, 10, limit);
            let mut actual = base.clone();
            let mut actual_ages = SelectionAges::from_map(&ages);
            schedule_candidates(
                &mut actual,
                &current,
                None,
                &mut actual_ages,
                SelectionRequest {
                    observer: &observer,
                    tick: 10,
                    budget: CandidateBudget {
                        used: SNAPSHOT_FRAME_OVERHEAD,
                        limit,
                    },
                },
                &mut scratch,
            );
            assert_eq!(actual, expected);
            assert_eq!(actual_ages.to_map(), expected_ages);
            assert!(scratch.is_empty());
            if let Some(capacity) = warm {
                assert_eq!(scratch.capacity(), capacity);
            } else {
                assert!(scratch.capacity() >= MAX_VISIBLE - 1);
                warm = Some(scratch.capacity());
            }
        }
    }

    #[test]
    fn indexed_diff_preserves_offsets_across_unchanged_records_and_both_tails() {
        let old: State = [
            entity(1, 0.0),
            entity(3, 0.0),
            entity(4, 0.0),
            entity(8, 0.0),
        ]
        .into_iter()
        .map(|e| (e.id, e))
        .collect();
        let new: State = [
            entity(2, 0.0),
            entity(3, 0.0),
            entity(4, 1.0),
            entity(6, 0.0),
            entity(9, 0.0),
            entity(10, 0.0),
        ]
        .into_iter()
        .map(|e| (e.id, e))
        .collect();
        let mut actual = Vec::new();
        for_diff_indexed(
            &old,
            &new,
            |a, b| a == b,
            |before, after| {
                let index = after.map(|(i, e)| {
                    assert_eq!(new.0[i], *e);
                    (i, e.id.0)
                });
                actual.push((before.map(|e| e.id.0), index));
            },
        );
        assert_eq!(
            actual,
            [
                (Some(1), None),
                (None, Some((0, 2))),
                (Some(4), Some((2, 4))),
                (None, Some((3, 6))),
                (Some(8), None),
                (None, Some((4, 9))),
                (None, Some((5, 10))),
            ]
        );
        let mut removed = Vec::new();
        for_diff_indexed(
            &new,
            &State::default(),
            |a, b| a == b,
            |before, after| {
                assert!(after.is_none());
                removed.push(before.unwrap().id.0);
            },
        );
        assert_eq!(removed, [2, 3, 4, 6, 9, 10]);
    }

    #[test]
    fn mixed_cost_pass_preserves_priority_rejection_before_later_refund() {
        let observer = entity(1, 0.0);
        let base: State = [observer, entity(2, 1.0), entity(3, 3.0), entity(4, 5.0)]
            .into_iter()
            .map(|e| (e.id, e))
            .collect();
        let mut staged = base.clone();
        staged.insert(EntityId(2), entity(2, 2.0));
        let mut current = base.clone();
        current.insert(EntityId(3), entity(3, 4.0));
        current.insert(EntityId(4), entity(4, 6.0));
        let ages = BTreeMap::from([(EntityId(2), 15), (EntityId(3), 10), (EntityId(4), 19)]);
        let used = delta_size(&base, &staged);
        let (actual, updated) = parity(&staged, &current, &base, &ages, &observer, 20, used);
        assert_eq!(actual[&EntityId(2)], base[&EntityId(2)]);
        assert_eq!(actual[&EntityId(3)], base[&EntityId(3)]);
        assert_eq!(actual[&EntityId(4)], current[&EntityId(4)]);
        assert_eq!(updated[&EntityId(3)], 10);
        assert_eq!(
            parity(
                &staged,
                &current,
                &base,
                &ages,
                &observer,
                20,
                used + 2 * UPSERT_BYTES
            )
            .0,
            current
        );
    }

    #[test]
    fn carried_candidate_cost_lookup_matches_map_at_cursor_boundary() {
        let observer = entity(1, 0.0);
        for count in [64, 65, MAX_VISIBLE - 2] {
            let base: State = std::iter::once(observer)
                .chain((1..count as u64).map(|id| entity(id * 17, 0.0)))
                .map(|e| (e.id, e))
                .collect();
            let mut staged = base.clone();
            let mut current = base.clone();
            // Sparse late changes, absent baseline IDs and a refund all
            // encounter the same exact records in the two lookup modes.
            let late = (count as u64 - 1) * 17;
            staged.insert(EntityId(late), entity(late, 2.0));
            current.insert(EntityId(late - 1), entity(late - 1, 3.0));
            current.insert(EntityId(late + 1), entity(late + 1, 4.0));
            let ages = base.keys().map(|id| (*id, 1)).collect();
            let used = delta_size(&base, &staged);
            for spare in [0, 1, 25, 50, 100] {
                parity(&staged, &current, &base, &ages, &observer, 10, used + spare);
            }
        }
    }

    #[test]
    fn precomputed_costs_and_order_match_reference_across_dense_deterministic_states() {
        let observer = entity(1, 0.0);
        let mut seed = 0x51a3u32;
        let mut random = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed
        };
        for tick in 10..=40 {
            let mut base: State = [(observer.id, observer)].into_iter().collect();
            let mut staged = base.clone();
            let mut current = base.clone();
            let mut ages = BTreeMap::new();
            for id in 2..=MAX_VISIBLE as u64 {
                let r = random();
                let mut old = entity(id, (r % 180) as f32);
                old.kind = match r % 4 {
                    0 => EntityKind::Object,
                    1 => EntityKind::Npc,
                    2 => EntityKind::Vehicle,
                    _ => EntityKind::Player,
                };
                let mut next = old;
                next.position.x += 1.0;
                if r & 1 != 0 {
                    base.insert(old.id, old);
                }
                if r & 2 != 0 {
                    current.insert(old.id, if r & 4 != 0 { next } else { old });
                    if r & 8 != 0 {
                        staged.insert(old.id, if r & 16 != 0 { next } else { old });
                    }
                    if r & 32 != 0 {
                        ages.insert(old.id, tick - (u64::from(r % 8)));
                    }
                }
            }
            let used = delta_size(&base, &staged);
            for spare in [0, 1, 17, 24, 25, 49, 100, 512, MAX_DELTA_FRAME_BYTES - used] {
                parity(
                    &staged,
                    &current,
                    &base,
                    &ages,
                    &observer,
                    tick,
                    used + spare,
                );
            }
        }
    }

    #[test]
    fn confirmed_only_fast_path_matches_general_path_with_membership_churn() {
        let observer = entity(257, 2.0);
        let mut seed = 0x821a_75b3u32;
        for tick in 10..=57 {
            let mut base = BTreeMap::new();
            let mut current = BTreeMap::from([(observer.id, observer)]);
            let mut ages = BTreeMap::new();
            for id in 1..=512 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let mut e = entity(id, ((seed >> 8) % 180) as f32);
                let r = seed >> 24;
                e.kind = match r % 4 {
                    0 => EntityKind::Object,
                    1 => EntityKind::Npc,
                    2 => EntityKind::Vehicle,
                    _ => EntityKind::Player,
                };
                if r & 1 != 0 {
                    base.insert(e.id, e);
                }
                if e.id == observer.id {
                    continue;
                }
                if r & 2 != 0 {
                    if r & 4 != 0 {
                        e.position.x += 1.0;
                    }
                    current.insert(e.id, e);
                    if r & 8 != 0 {
                        ages.insert(e.id, tick - u64::from(r % 8));
                    }
                }
            }
            // Exercise unchanged, moved and (defensively) absent own records.
            if tick % 3 == 0 {
                base.insert(observer.id, observer);
            } else if tick % 3 == 1 {
                base.insert(observer.id, entity(observer.id.0, 0.0));
            } else {
                base.remove(&observer.id);
            }
            let base_state: State = base.iter().map(|(id, e)| (*id, *e)).collect();
            let current_state: State = current.iter().map(|(id, e)| (*id, *e)).collect();
            let mut staged_map = base.clone();
            staged_map.retain(|id, _| current.contains_key(id));
            staged_map.insert(observer.id, observer);
            let expected: State = staged_map.into_iter().collect();
            let (staged, used) = stage_confirmed(&base_state, &current_state, &observer);
            assert_eq!(staged, expected);
            assert_eq!(used, delta_size(&base_state, &expected));
            let removed = base.keys().filter(|id| !current.contains_key(id)).count();
            let own_changed = usize::from(base.get(&observer.id) != Some(&observer));
            assert_eq!(
                used,
                SNAPSHOT_FRAME_OVERHEAD + removed * REMOVE_BYTES + own_changed * UPSERT_BYTES
            );
            for spare in [0, 1, 24, 25, 50, 1024, MAX_DELTA_FRAME_BYTES - used] {
                let limit = used + spare;
                let (expected, expected_ages) = parity(
                    &staged,
                    &current_state,
                    &base_state,
                    &ages,
                    &observer,
                    tick,
                    limit,
                );
                let mut actual = staged.clone();
                let mut actual_ages = SelectionAges::from_map(&ages);
                schedule_candidates(
                    &mut actual,
                    &current_state,
                    None,
                    &mut actual_ages,
                    SelectionRequest {
                        observer: &observer,
                        tick,
                        budget: CandidateBudget { used, limit },
                    },
                    &mut Vec::new(),
                );
                assert_eq!(actual, expected);
                assert_eq!(actual_ages.to_map(), expected_ages);
                let mut fused_ages = SelectionAges::from_map(&ages);
                let mut scratch = Vec::new();
                let (mut fused, fused_used) = stage_confirmed_candidates(
                    &base_state,
                    &current_state,
                    &observer,
                    tick,
                    &fused_ages,
                    &mut scratch,
                    Vec::with_capacity(current_state.0.len()),
                );
                assert_eq!(fused, staged);
                assert_eq!(fused_used, used);
                let positive = scratch.len() * UPSERT_BYTES;
                admit_candidates(
                    &mut fused,
                    &current_state,
                    &mut fused_ages,
                    SelectionRequest {
                        observer: &observer,
                        tick,
                        budget: CandidateBudget {
                            used: fused_used,
                            limit,
                        },
                    },
                    &mut scratch,
                    positive,
                );
                assert_eq!(fused, expected);
                assert_eq!(fused_ages.to_map(), expected_ages);
                assert!(scratch.is_empty());
            }
        }
    }

    #[test]
    fn fused_confirmed_staging_preserves_equal_signed_zero_and_clears_candidate_offsets() {
        let observer = entity(1, 0.0);
        let old: State = [entity(1, -0.0), entity(2, -0.0), entity(3, 1.0)]
            .into_iter()
            .map(|e| (e.id, e))
            .collect();
        let current: State = [observer, entity(2, 0.0), entity(4, 1.0)]
            .into_iter()
            .map(|e| (e.id, e))
            .collect();
        let ages = SelectionAges(vec![(EntityId(1), 9), (EntityId(2), 9), (EntityId(3), 9)]);
        let mut scratch = Vec::new();
        let (staged, used) = stage_confirmed_candidates(
            &old,
            &current,
            &observer,
            10,
            &ages,
            &mut scratch,
            Vec::with_capacity(current.0.len()),
        );
        assert_eq!(used, SNAPSHOT_FRAME_OVERHEAD + REMOVE_BYTES);
        assert_eq!(staged.0.len(), 2);
        assert_eq!(staged.0[0].position.x.to_bits(), (-0.0f32).to_bits());
        assert_eq!(staged.0[1].position.x.to_bits(), (-0.0f32).to_bits());
        assert_eq!(scratch.len(), 1);
        assert_eq!(scratch[0].entity(&current).id, EntityId(4));
        // A second collection on another relevant state never retains the
        // preceding observer's state or candidate offsets.
        let (staged, used) = stage_confirmed_candidates(
            &old,
            &old,
            &old.0[0],
            11,
            &ages,
            &mut scratch,
            Vec::with_capacity(old.0.len()),
        );
        assert_eq!(staged, old);
        assert_eq!(used, SNAPSHOT_FRAME_OVERHEAD);
        assert!(scratch.is_empty());
    }

    #[test]
    fn confirmed_only_keyframe_deferral_clears_scratch_without_replica_mutation() {
        use flare_core::{AccountId, CharacterId, ConnectionId};
        let mut world = World::default();
        let session = world
            .join(
                AccountId(1),
                ConnectionId(1),
                CharacterId(1),
                0,
                Vec3::default(),
            )
            .unwrap();
        let objects: Vec<_> = (0..8)
            .map(|_| world.spawn_object(0, Vec3::default()).unwrap())
            .collect();
        let mut replica = ClientReplica::with_policy(ReplicationPolicy::new(62).unwrap());
        let first = replica
            .snapshot(&SpatialIndex::build(&world), session)
            .unwrap();
        assert!(replica.acknowledge(first.tick));
        assert!(replica.sent.is_empty());
        for id in objects {
            world.despawn_non_player(id).unwrap();
        }
        world.spawn_object(0, Vec3::new(1.0, 0.0, 0.0)).unwrap();
        world.step();
        let before = (
            replica.session,
            replica.last_sent,
            replica.sent.clone(),
            replica.acknowledged.clone(),
            replica.selected_at.clone(),
        );
        let index = SpatialIndex::build(&world);
        let mut query = index.query();
        assert_eq!(
            replica.snapshot_with_query_budget(&mut query, session, 0),
            Err(KeyframeDeferred)
        );
        assert!(query.scratch.adaptive.is_empty());
        assert!(query.scratch.relevant.0.is_empty());
        assert!(query.scratch.relevant.0.capacity() <= MAX_VISIBLE);
        assert_eq!(
            (
                replica.session,
                replica.last_sent,
                replica.sent.clone(),
                replica.acknowledged.clone(),
                replica.selected_at.clone()
            ),
            before
        );
        let retry = replica
            .snapshot_with_query_budget(&mut query, session, MAX_FULL_FRAME_BYTES)
            .unwrap()
            .unwrap();
        assert_eq!(retry.baseline, None);
        assert!(query.scratch.adaptive.is_empty());
    }
}

#[derive(Default)]
pub struct ClientView {
    // Each immutable accepted baseline is a unique ID-sorted contiguous state.
    history: VecDeque<(u64, State)>,
    // Preserve the existing read-only map API for external callers. Only the
    // latest state can materialize a map, on explicit access; thereafter reuse
    // that allocation and update it from the accepted latest-state diff.
    presentation_map: OnceLock<BTreeMap<EntityId, Entity>>,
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
        self.history.back().map(|(tick, _)| *tick)
    }

    pub fn entities(&self) -> Option<&BTreeMap<EntityId, Entity>> {
        let state = self.entities_sorted()?;
        Some(
            self.presentation_map
                .get_or_init(|| state.iter().map(|e| (e.id, *e)).collect()),
        )
    }

    /// Exact accepted records in ascending ID order, without map materialization.
    pub fn entities_sorted(&self) -> Option<&[Entity]> {
        self.history.back().map(|(_, state)| state.0.as_slice())
    }

    /// Exact visible entity lookup in the newest accepted baseline.
    pub fn entity(&self, id: EntityId) -> Option<&Entity> {
        self.history.back()?.1.get(&id)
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
        if self.latest_tick().is_some_and(|tick| snapshot.tick <= tick) {
            return ApplyStatus::Stale;
        }
        let base = match snapshot.baseline {
            None => &[][..],
            Some(baseline) => {
                let Some((_, base)) = self.history.iter().find(|(tick, _)| *tick == baseline)
                else {
                    return ApplyStatus::MissingBaseline;
                };
                base.0.as_slice()
            }
        };
        let Some(state) = reconstruct_client_state(base, snapshot) else {
            return ApplyStatus::InvalidSnapshot;
        };
        if let Some(map) = self.presentation_map.get_mut() {
            let previous = &self.history.back().expect("materialized latest view").1;
            // Raw Snapshot callers retain exact coordinate bits (notably
            // signed zero). The server's numerical equality is unchanged.
            for_diff_with(
                previous,
                &state,
                |a, b| {
                    a.kind == b.kind
                        && a.dimension == b.dimension
                        && position_key(a) == position_key(b)
                },
                |before, after| match (before, after) {
                    (_, Some(entity)) => {
                        map.insert(entity.id, *entity);
                    }
                    (Some(entity), None) => {
                        map.remove(&entity.id);
                    }
                    _ => unreachable!(),
                },
            );
        }
        self.history.push_back((snapshot.tick, state));
        while self.history.len() > HISTORY {
            self.history.pop_front();
        }
        ApplyStatus::Applied
    }
}

/// Merge the exact named baseline and frame. Native server output is already
/// ordered/unique; the public raw Snapshot API historically accepted arbitrary
/// order and last-upsert-wins repetitions, so preserve that behavior as well.
fn reconstruct_client_state(base: &[Entity], snapshot: &Snapshot) -> Option<State> {
    let upserts = if snapshot.upserts.windows(2).all(|p| p[0].id < p[1].id) {
        Cow::Borrowed(snapshot.upserts.as_slice())
    } else {
        let mut ordered = snapshot.upserts.clone();
        ordered.sort_by_key(|e| e.id); // stable: last occurrence wins
        ordered.dedup_by(|later, earlier| {
            if later.id == earlier.id {
                *earlier = *later;
                true
            } else {
                false
            }
        });
        Cow::Owned(ordered)
    };
    let removes = if snapshot.removes.windows(2).all(|p| p[0] < p[1]) {
        Cow::Borrowed(snapshot.removes.as_slice())
    } else {
        let mut ordered = snapshot.removes.clone();
        ordered.sort_unstable();
        ordered.dedup();
        Cow::Owned(ordered)
    };
    let mut result = Vec::with_capacity((base.len() + upserts.len()).min(MAX_VISIBLE));
    let mut old = base;
    let mut new = upserts.as_ref();
    let mut removed = removes.as_ref();
    while !old.is_empty() || !new.is_empty() {
        let next = match (old.split_first(), new.split_first()) {
            (Some((before, tail)), Some((after, _))) if before.id < after.id => {
                old = tail;
                while removed.first().is_some_and(|id| *id < before.id) {
                    removed = &removed[1..];
                }
                (removed.first() != Some(&before.id)).then_some(before)
            }
            (Some((before, old_tail)), Some((after, new_tail))) => {
                if before.id == after.id {
                    old = old_tail;
                }
                new = new_tail;
                Some(after) // removal first, then upsert, as in the original map path
            }
            (Some((before, tail)), None) => {
                old = tail;
                while removed.first().is_some_and(|id| *id < before.id) {
                    removed = &removed[1..];
                }
                (removed.first() != Some(&before.id)).then_some(before)
            }
            (None, Some((after, tail))) => {
                new = tail;
                Some(after)
            }
            (None, None) => unreachable!(),
        };
        if let Some(entity) = next {
            if result.len() == MAX_VISIBLE {
                return None;
            }
            result.push(*entity);
        }
    }
    Some(State(result))
}

#[cfg(test)]
mod client_history_tests {
    use super::*;
    use flare_core::Vec3;

    #[test]
    fn presentation_is_exact_history_tail_across_eviction_and_rejection() {
        let mut view = ClientView::default();
        assert!(view.entities().is_none() && view.latest_tick().is_none());
        let make = |tick: u64, baseline: Option<u64>, x: f32| Snapshot {
            tick,
            baseline,
            last_input: tick,
            upserts: vec![Entity {
                id: EntityId(1),
                kind: EntityKind::Object,
                dimension: 0,
                position: Vec3::new(x, 0.0, 0.0),
            }],
            removes: vec![],
        };
        for tick in 1..=HISTORY as u64 + 1 {
            assert_eq!(
                view.apply_status(&make(tick, (tick > 1).then_some(tick - 1), tick as f32)),
                ApplyStatus::Applied
            );
            assert_eq!(view.latest_tick(), Some(tick));
            assert!(std::ptr::eq(
                view.entities_sorted().unwrap(),
                view.history.back().unwrap().1 .0.as_slice()
            ));
            assert_eq!(view.presentation_map.get().is_none(), tick == 1);
            assert!(std::ptr::eq(
                view.entities().unwrap(),
                view.entities().unwrap()
            ));
            assert_eq!(
                view.entity(EntityId(1)),
                view.entities().unwrap().get(&EntityId(1))
            );
            assert!(view.history.len() <= HISTORY);
        }
        let end = HISTORY as u64 + 1;
        assert_eq!(view.history.front().unwrap().0, 2);
        assert_eq!(
            view.apply_status(&make(end + 1, Some(1), 100.0)),
            ApplyStatus::MissingBaseline
        );
        assert_eq!(
            view.apply_status(&make(end, Some(2), 100.0)),
            ApplyStatus::Stale
        );
        assert_eq!(
            view.apply_status(&make(end + 1, Some(end + 1), 100.0)),
            ApplyStatus::InvalidSnapshot
        );
        let mut overflow = make(end + 1, Some(end), 0.0);
        overflow.upserts = (2..=MAX_VISIBLE as u64 + 1)
            .map(|id| Entity {
                id: EntityId(id),
                kind: EntityKind::Object,
                dimension: 0,
                position: Vec3::default(),
            })
            .collect();
        assert_eq!(view.apply_status(&overflow), ApplyStatus::InvalidSnapshot);
        assert_eq!(view.latest_tick(), Some(end));
        assert_eq!(
            view.entities().unwrap()[&EntityId(1)].position.x,
            end as f32
        );
        // A delta based on the oldest still-retained view is reconstructed
        // from that exact older state, not the latest presentation.
        let mut delta = make(end + 1, Some(2), 0.0);
        delta.upserts.clear();
        assert_eq!(view.apply_status(&delta), ApplyStatus::Applied);
        assert_eq!(view.entities().unwrap()[&EntityId(1)].position.x, 2.0);
        assert_eq!(view.history.front().unwrap().0, 3);
    }

    #[test]
    fn contiguous_reconstruction_matches_ordered_map_oracle_with_raw_frame_order() {
        let make = |id: u64, x: f32| Entity {
            id: EntityId(id),
            kind: EntityKind::Object,
            dimension: 0,
            position: Vec3::new(x, 0.0, 0.0),
        };
        let mut view = ClientView::default();
        let mut expected: VecDeque<(u64, BTreeMap<EntityId, Entity>)> = VecDeque::new();
        let mut seed = 987_654_321u32;
        let mut random = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed
        };
        for tick in 1..=100u64 {
            let baseline = if tick == 1 || tick % 15 == 0 {
                None
            } else {
                Some(if tick > 8 && tick % 3 == 0 {
                    tick - 7
                } else {
                    tick - 1
                })
            };
            let mut base = baseline.map_or_else(BTreeMap::new, |id| {
                expected.iter().find(|(t, _)| *t == id).unwrap().1.clone()
            });
            let mut upserts: Vec<_> = (0..(if baseline.is_none() { 512 } else { 64 }))
                .map(|i| make(u64::from(random() % 650) + 1, i as f32))
                .collect();
            let mut removes: Vec<_> = if baseline.is_none() {
                vec![]
            } else {
                (0..64)
                    .map(|_| EntityId(u64::from(random() % 650) + 1))
                    .collect()
            };
            // Include repeated updates and overlaps; on alternating ticks,
            // exercise the native sorted fast path as well as raw fallback.
            if tick % 2 == 0 {
                upserts.sort_by_key(|e| e.id);
                upserts.dedup_by_key(|e| e.id);
                removes.sort_unstable();
                removes.dedup();
            }
            for id in &removes {
                base.remove(id);
            }
            for entity in &upserts {
                base.insert(entity.id, *entity);
            }
            let snapshot = Snapshot {
                tick,
                baseline,
                last_input: 0,
                removes,
                upserts,
            };
            let actual = view.apply_status(&snapshot);
            if base.len() > MAX_VISIBLE {
                assert_eq!(actual, ApplyStatus::InvalidSnapshot);
                // Later fixtures name the previous tick. Apply an independent
                // empty full view at this same rejected tick to continue.
                let empty = Snapshot {
                    tick,
                    baseline: None,
                    last_input: 0,
                    removes: vec![],
                    upserts: vec![],
                };
                assert!(view.apply(&empty));
                base.clear();
            } else {
                assert_eq!(actual, ApplyStatus::Applied);
            }
            assert!(view.entities_sorted().unwrap().iter().eq(base.values()));
            assert_eq!(view.entities().unwrap(), &base);
            expected.push_back((tick, base));
            if expected.len() > HISTORY {
                expected.pop_front();
            }
        }
    }

    #[test]
    fn materialized_compatibility_map_retains_exact_coordinate_bits() {
        let mut view = ClientView::default();
        for (tick, x) in [
            (1, 0.0f32),
            (2, -0.0),
            (3, f32::from_bits(0x7fc00001)),
            (4, f32::from_bits(0x7fc00002)),
            (5, 0.0),
        ] {
            let snapshot = Snapshot {
                tick,
                baseline: (tick > 1).then_some(tick - 1),
                last_input: 0,
                upserts: vec![Entity {
                    id: EntityId(1),
                    kind: EntityKind::Object,
                    dimension: 0,
                    position: Vec3::new(x, 0.0, 0.0),
                }],
                removes: vec![],
            };
            assert!(view.apply(&snapshot));
            assert_eq!(
                view.entity(EntityId(1)).unwrap().position.x.to_bits(),
                x.to_bits()
            );
            assert_eq!(
                view.entities().unwrap()[&EntityId(1)].position.x.to_bits(),
                x.to_bits()
            );
        }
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
    fn packed_cell_key_preserves_full_dimension_and_signed_axis_order() {
        let mut tuples = Vec::new();
        let mut keys = Vec::new();
        for dim in [u32::MAX, 0, 1, 0x8000_0000, 0x00ff_ffff] {
            for x in (-CELL_AXIS_BIAS..CELL_AXIS_BIAS).rev() {
                for y in [CELL_AXIS_BIAS - 1, -CELL_AXIS_BIAS, -1, 0, 1] {
                    let tuple = (dim, x, y);
                    let key = CellKey::pack(tuple);
                    assert_eq!(key.unpack(), tuple);
                    assert_eq!(key.row(), CellKey::pack((dim, x, 0)).row());
                    tuples.push(tuple);
                    keys.push(key);
                }
            }
        }
        tuples.sort_unstable();
        keys.sort_unstable();
        assert_eq!(keys.len(), tuples.len());
        assert!(keys.windows(2).all(|w| w[0] < w[1]));
        assert!(keys.into_iter().map(CellKey::unpack).eq(tuples));
        #[cfg(target_pointer_width = "64")]
        assert_eq!(std::mem::size_of::<SpatialEntry<'_>>(), 16);
    }

    #[test]
    fn packed_index_preserves_floor_at_every_world_cell_boundary() {
        let limit = (flare_core::WORLD_LIMIT / CELL_SIZE) as i32;
        let mut world = World::default();
        for coordinate in -limit..=limit {
            let exact = coordinate as f32 * CELL_SIZE;
            let bits = exact.to_bits();
            // Adjacent representable floats, including the negative
            // subnormal next to zero, which f32 division could round away.
            let positions = if exact == 0.0 {
                [f32::from_bits(0x8000_0001), exact, f32::from_bits(1)]
            } else if exact < 0.0 {
                [f32::from_bits(bits + 1), exact, f32::from_bits(bits - 1)]
            } else {
                [f32::from_bits(bits - 1), exact, f32::from_bits(bits + 1)]
            };
            for value in positions {
                if value.abs() > flare_core::WORLD_LIMIT {
                    continue;
                }
                let id = world
                    .spawn_object(u32::MAX, Vec3::new(value, -value, 0.0))
                    .unwrap();
                let entity = &world.entities()[&id];
                assert_eq!(
                    CellKey::pack(cell(entity)).unpack(),
                    (
                        u32::MAX,
                        (f64::from(value) / 16.0).floor() as i32,
                        (f64::from(-value) / 16.0).floor() as i32,
                    )
                );
            }
        }
        world.spawn_object(0, Vec3::new(-0.0, 0.0, 0.0)).unwrap();
        let index = SpatialIndex::build(&world);
        assert_eq!(index.entries.len(), world.entities().len());
        assert!(index.entries.windows(2).all(|w| w[0].key <= w[1].key));
        assert!(index
            .entries
            .iter()
            .all(|e| e.key.unpack() == cell(e.entity)));
    }

    #[test]
    fn shared_query_reuses_capacity_without_leaking_observer_membership() {
        let mut world = World::default();
        let sessions = [
            join(&mut world, 1, 0, Vec3::default()),
            join(&mut world, 2, 1, Vec3::default()),
            join(&mut world, 3, 0, Vec3::new(185.0, 0.0, 0.0)),
        ];
        for i in 0..700 {
            world
                .spawn_object(0, Vec3::new((i % 8) as f32, (i % 9) as f32, 0.0))
                .unwrap();
        }
        let band = world.spawn_object(0, Vec3::new(380.0, 0.0, 0.0)).unwrap();
        let index = SpatialIndex::build(&world);
        let mut query = index.query();
        let visible = BTreeSet::from([band]);
        let empty = BTreeSet::new();
        let cases = [
            (sessions[0], &empty),
            (sessions[1], &empty),
            (sessions[2], &visible),
            (sessions[2], &empty),
            (sessions[0], &empty),
        ];
        let capacities = |q: &SpatialQuery<'_, '_>| {
            [
                q.scratch.candidates.capacity(),
                q.scratch.nearby.capacity(),
                q.scratch.near_blocks.capacity(),
            ]
        };
        let mut warm = None;
        for _ in 0..3 {
            for (session, membership) in cases {
                let observer = world.entities()[&world.session(session).unwrap().entity];
                let actual = query.relevant(&observer, |id| membership.contains(id));
                assert_eq!(actual, reference(&world, observer, membership));
                assert!(actual.values().all(|e| e.dimension == observer.dimension));
                assert!(query.scratch.candidates.len() <= MAX_VISIBLE);
                assert!(query.scratch.nearby.len() <= MAX_ENTITIES);
                assert!(query.scratch.near_blocks.len() <= MAX_ENTITIES);
                if session == sessions[1] {
                    assert_eq!(actual.len(), 1);
                }
                if session == sessions[2] {
                    assert_eq!(actual.contains_key(&band), membership.contains(&band));
                }
            }
            let current = capacities(&query);
            assert!(current.iter().all(|&n| n > 0));
            if let Some(expected) = warm {
                assert_eq!(current, expected);
            }
            warm = Some(current);
        }
    }

    #[test]
    fn adjacent_state_sharing_preserves_tick_identity_expiry_and_resync() {
        let mut world = World::default();
        let session = join(&mut world, 1, 0, Vec3::default());
        world.spawn_object(0, Vec3::new(1.0, 0.0, 0.0)).unwrap();
        let mut replica = ClientReplica::with_policy(ReplicationPolicy::default());
        world.step();
        let first = replica
            .snapshot(&SpatialIndex::build(&world), session)
            .unwrap();
        let original = Arc::clone(&replica.sent.back().unwrap().1);
        assert!(replica.acknowledge(first.tick));
        for offset in 1..=HISTORY as u64 + 2 {
            world.step();
            let frame = replica
                .snapshot(&SpatialIndex::build(&world), session)
                .unwrap();
            assert_eq!(frame.tick, first.tick + offset);
            assert_eq!(
                frame.baseline,
                (offset < HISTORY as u64).then_some(first.tick)
            );
            assert!(Arc::ptr_eq(&original, &replica.sent.back().unwrap().1));
            assert!(replica.sent.len() <= HISTORY);
        }
        assert!(!replica.acknowledge(first.tick + 1));
        let newest = replica.sent.back().unwrap().0;
        assert!(replica.acknowledge(newest));
        assert!(Arc::ptr_eq(
            &original,
            &replica.acknowledged.as_ref().unwrap().1
        ));
        assert!(replica.sent.is_empty());
        replica.request_resync();
        assert_eq!(Arc::strong_count(&original), 1);
        world.step();
        let frame = replica
            .snapshot(&SpatialIndex::build(&world), session)
            .unwrap();
        assert_eq!(frame.baseline, None);
        assert!(!Arc::ptr_eq(&original, &replica.sent.back().unwrap().1));
    }

    #[test]
    fn history_sharing_requires_every_coordinate_bit_and_membership() {
        let mut world = World::default();
        let session = join(&mut world, 1, 0, Vec3::default());
        let object = world.spawn_object(0, Vec3::new(1.0, 0.0, 0.0)).unwrap();
        let mut replica = ClientReplica::default();
        world.step();
        replica
            .snapshot(&SpatialIndex::build(&world), session)
            .unwrap();
        let initial = Arc::clone(&replica.sent.back().unwrap().1);
        let mut changed = (*initial).clone();
        let mut e = *changed.get(&object).unwrap();
        e.position.y = -0.0;
        changed.insert(object, e);
        assert_eq!(*initial, changed);
        assert!(!initial.bit_identical(&changed));
        e.position.y = 0.0;
        changed.insert(object, e);
        assert!(initial.bit_identical(&changed));
        changed.retain(|id, _| *id != object);
        assert!(!initial.bit_identical(&changed));
    }

    #[test]
    fn small_noop_retains_mandatory_unconfirmed_upserts_against_old_ack() {
        let mut world = World::default();
        let session = join(&mut world, 1, 0, Vec3::default());
        let mut replica = ClientReplica::with_policy(ReplicationPolicy::new(62).unwrap());
        let first = replica
            .snapshot(&SpatialIndex::build(&world), session)
            .unwrap();
        assert!(replica.acknowledge(first.tick));
        let object = world.spawn_object(0, Vec3::new(1.0, 0.0, 0.0)).unwrap();
        world.step();
        let changed = replica
            .snapshot(&SpatialIndex::build(&world), session)
            .unwrap();
        assert_eq!(changed.upserts.len(), 1);
        assert_eq!(changed.upserts[0].id, object);
        world.step();
        let index = SpatialIndex::build(&world);
        let mut phases = ReplicaPhases::default();
        let carried = replica
            .snapshot_with_query_budget_profiled(&mut index.query(), session, 0, &mut phases)
            .unwrap()
            .unwrap();
        assert_eq!(carried.baseline, Some(first.tick));
        assert_eq!(carried.upserts, changed.upserts);
        assert_eq!(carried.encoded_bytes(), 62);
        assert_eq!(phases.work.noop_stage_frames, 1);
        assert_eq!(phases.work.carried_clone_records, 0);
        assert!(replica.acknowledge(carried.tick));
        world.step();
        let confirmed = replica
            .snapshot(&SpatialIndex::build(&world), session)
            .unwrap();
        assert_eq!(confirmed.baseline, Some(carried.tick));
        assert!(confirmed.upserts.is_empty());
    }

    #[test]
    fn profiled_work_counts_confirmed_carried_and_full_without_changing_frames() {
        let mut world = World::default();
        let session = join(&mut world, 1, 0, Vec3::default());
        world.spawn_object(0, Vec3::new(1.0, 0.0, 0.0)).unwrap();
        let mut profiled = ClientReplica::with_policy(ReplicationPolicy::default());
        let mut plain = ClientReplica::with_policy(ReplicationPolicy::default());
        let mut total = ReplicaWork::default();
        for tick in 1..=3 {
            world.step();
            let index = SpatialIndex::build(&world);
            let mut phases = ReplicaPhases::default();
            let snapshot = profiled
                .snapshot_with_query_budget_profiled(
                    &mut index.query(),
                    session,
                    MAX_FULL_FRAME_BYTES,
                    &mut phases,
                )
                .unwrap()
                .unwrap();
            assert_eq!(snapshot, plain.snapshot(&index, session).unwrap());
            let w = phases.work;
            assert_eq!(w.relevant_records, 2);
            assert_eq!(
                (
                    w.adaptive_no_baseline,
                    w.adaptive_confirmed,
                    w.adaptive_carried
                ),
                match tick {
                    1 => (1, 0, 0),
                    2 => (0, 1, 0),
                    _ => (0, 0, 1),
                }
            );
            assert_eq!(w.carried_clone_records, 0);
            assert_eq!(w.noop_stage_frames, if tick == 1 { 0 } else { 1 });
            assert_eq!(w.emitted_upserts, snapshot.upserts.len() as u64);
            assert_eq!(w.emitted_removes, snapshot.removes.len() as u64);
            assert!(w.admitted_candidates <= w.candidate_records);
            total.merge(w);
            if tick == 1 {
                assert!(profiled.acknowledge(tick));
                assert!(plain.acknowledge(tick));
            }
        }
        assert_eq!(
            (
                total.adaptive_no_baseline,
                total.adaptive_confirmed,
                total.adaptive_carried,
                total.relevant_records,
                total.carried_clone_records,
                total.staged_records
            ),
            (1, 1, 1, 6, 0, 0)
        );
        assert_eq!(total.noop_stage_records, 4);
        assert_eq!(total.fresh_stage_buffers, 0);
        assert_eq!(total.history_committed_records, 6);
        assert_eq!(total.history_duplicate_states, 2);
        assert_eq!(total.history_duplicate_records, 4);
        assert_eq!(total.history_new_records, 2);
        assert_eq!(total.peak_history_capacity_records, 2);
    }

    #[test]
    fn shared_query_preserves_snapshot_and_admission_parity_across_ticks() {
        let mut world = World::default();
        let sessions = [
            join(&mut world, 1, 0, Vec3::default()),
            join(&mut world, 2, 1, Vec3::default()),
            join(&mut world, 3, 0, Vec3::new(12.0, 0.0, 0.0)),
        ];
        for i in 0..700 {
            world
                .spawn_object(0, Vec3::new((i % 13) as f32, (i % 11) as f32, 0.0))
                .unwrap();
        }
        let replicas = || {
            [
                ClientReplica::default(),
                ClientReplica::with_policy(ReplicationPolicy::default()),
                ClientReplica::with_policy(ReplicationPolicy::default()),
            ]
        };
        let mut shared = replicas();
        let mut independent = replicas();
        for tick in 1..=40 {
            for session in sessions {
                world
                    .move_input(
                        session,
                        Input {
                            sequence: tick,
                            x: 1.0,
                            y: 0.0,
                        },
                    )
                    .unwrap();
            }
            world.step();
            let index = SpatialIndex::build(&world);
            let mut query = index.query();
            for i in [0, 1, 2] {
                if tick == 9 && i == 2 {
                    shared[i].request_resync();
                    independent[i].request_resync();
                }
                // A partially admitted full allowance reaches the relevance
                // query but may defer the dense view. A later peer must not
                // inherit its scratch candidates, and an exact retry is legal.
                let allowance = if tick == 1 || tick == 9 || tick == 33 {
                    62
                } else {
                    MAX_FULL_FRAME_BYTES
                };
                let mut phases = ReplicaPhases::default();
                let actual = shared[i].snapshot_with_query_budget_profiled(
                    &mut query,
                    sessions[i],
                    allowance,
                    &mut phases,
                );
                let expected =
                    independent[i].snapshot_with_keyframe_budget(&index, sessions[i], allowance);
                assert_eq!(actual, expected);
                if (i == 0 && (tick == 1 || tick == 33)) || (i == 2 && (tick == 1 || tick == 9)) {
                    assert_eq!(actual, Err(KeyframeDeferred));
                }
                let actual = if actual == Err(KeyframeDeferred) {
                    // Admission stops before selection/frame commit. Unlike
                    // elapsed duration, zero for an unentered phase is exact.
                    assert_eq!(phases.selection, Duration::ZERO);
                    assert_eq!(phases.frame, Duration::ZERO);
                    assert!(!shared[i].acknowledge(tick));
                    assert!(!independent[i].acknowledge(tick));
                    let retry = shared[i].snapshot_with_query_budget_profiled(
                        &mut query,
                        sessions[i],
                        MAX_FULL_FRAME_BYTES,
                        &mut phases,
                    );
                    assert_eq!(
                        retry,
                        independent[i].snapshot_with_keyframe_budget(
                            &index,
                            sessions[i],
                            MAX_FULL_FRAME_BYTES
                        )
                    );
                    retry
                } else {
                    actual
                };
                let snapshot = actual.unwrap().unwrap();
                if tick == 1 || i == 1 || (i == 2 && tick % 3 == 0) {
                    assert!(shared[i].acknowledge(snapshot.tick));
                    assert!(independent[i].acknowledge(snapshot.tick));
                }
                assert_eq!(shared[i].acknowledged, independent[i].acknowledged);
                assert_eq!(shared[i].sent, independent[i].sent);
                assert_eq!(shared[i].selected_at, independent[i].selected_at);
                assert!(query.scratch.relevant.0.is_empty());
                assert!(query.scratch.relevant.0.capacity() <= MAX_VISIBLE);
            }
        }
    }

    #[test]
    fn deferred_candidate_tail_still_applies_exact_final_cut_and_own_priority() {
        let mut world = World::default();
        // The observer's first coarse cell reaches the visibility cap. A
        // later cell contributes 100 closer records, below the batch trim
        // threshold, so the final cut must still replace the farthest IDs.
        let mut far = Vec::new();
        for _ in 0..MAX_VISIBLE - 1 {
            far.push(world.spawn_object(0, Vec3::new(15.0, 15.0, 0.0)).unwrap());
        }
        let mut near = Vec::new();
        for _ in 0..100 {
            near.push(world.spawn_object(0, Vec3::new(16.0, 1.0, 0.0)).unwrap());
        }
        let session = join(&mut world, 1, 0, Vec3::new(1.0, 1.0, 0.0));
        let observer = world.entities()[&world.session(session).unwrap().entity];
        let index = SpatialIndex::build(&world);
        let actual = index.relevant(&observer, |_| false);
        assert_eq!(actual, reference(&world, observer, &BTreeSet::new()));
        assert!(actual.contains_key(&observer.id));
        assert!(near.iter().all(|id| actual.contains_key(id)));
        assert!(far[..MAX_VISIBLE - 101]
            .iter()
            .all(|id| actual.contains_key(id)));
        assert!(far[MAX_VISIBLE - 101..]
            .iter()
            .all(|id| !actual.contains_key(id)));
    }

    #[test]
    fn flat_index_ranges_are_exact_disjoint_and_bounded_for_sparse_capacity() {
        let empty = World::default();
        let index = SpatialIndex::build(&empty);
        assert!(
            index.entries.is_empty()
                && index.cells.is_empty()
                && index.rows.is_empty()
                && index.blocks.is_empty()
                && index.coincident.is_empty()
        );
        let mut world = World::default();
        let observer = join(&mut world, 1, 0, Vec3::default());
        for i in 1..MAX_ENTITIES {
            let x = (i % 100) as f32 * 32.0;
            let y = (i / 100) as f32 * 32.0;
            world
                .spawn_object((i % 3) as u32, Vec3::new(x, y, 0.0))
                .unwrap();
        }
        let index = SpatialIndex::build(&world);
        assert_eq!(index.entries.len(), MAX_ENTITIES);
        assert_eq!(index.cells.len(), MAX_ENTITIES);
        assert!(index.blocks.is_empty() && index.coincident.is_empty());
        assert!(index.rows.len() <= index.cells.len());
        assert!(index.rows.windows(2).all(|r| r[0].key < r[1].key));
        let mut next_cell = 0;
        let mut next_entry = 0;
        for row in &index.rows {
            assert_eq!(row.cells.start, next_cell);
            assert!(!row.cells.is_empty());
            let cells = &index.cells[row.cells.clone()];
            assert!(cells.windows(2).all(|c| c[0].y < c[1].y));
            for cell in cells {
                assert_eq!(cell.entries.start, next_entry);
                assert!(!cell.entries.is_empty());
                let entries = &index.entries[cell.entries.clone()];
                for e in entries {
                    assert_eq!(e.key.unpack(), (row.key.0, row.key.1, cell.y));
                    assert!(std::ptr::eq(e.entity, &world.entities()[&e.entity.id]));
                }
                next_entry = cell.entries.end;
            }
            next_cell = row.cells.end;
        }
        assert_eq!(next_entry, index.entries.len());
        assert_eq!(next_cell, index.cells.len());
        let observer = world.entities()[&world.session(observer).unwrap().entity];
        assert_eq!(
            index.relevant(&observer, |_| false),
            reference(&world, observer, &BTreeSet::new())
        );
    }

    #[test]
    fn flat_index_groups_dense_cells_and_separates_identical_coordinates_across_dimensions() {
        let mut world = World::default();
        let mut sessions = Vec::new();
        for dim in [0, 1, 9, u32::MAX] {
            let observer = join(
                &mut world,
                u64::from(dim) + 1,
                dim,
                Vec3::new(-16.0, -16.0, 0.0),
            );
            sessions.push(observer);
            for _ in 0..600 {
                world
                    .spawn_object(dim, Vec3::new(-16.0, -16.0, 0.0))
                    .unwrap();
            }
        }
        let index = SpatialIndex::build(&world);
        assert_eq!(index.rows.len(), 4);
        assert_eq!(index.cells.len(), 4);
        assert!(index.cells.iter().all(|cell| cell.entries.len() == 601));
        assert_eq!(index.coincident.len(), 4);
        for s in sessions {
            let observer = world.entities()[&world.session(s).unwrap().entity];
            let actual = index.relevant(&observer, |_| false);
            assert_eq!(actual, reference(&world, observer, &BTreeSet::new()));
            assert_eq!(actual.len(), MAX_VISIBLE);
            assert!(actual.values().all(|e| e.dimension == observer.dimension));
        }
    }

    #[test]
    fn coincident_prefix_is_exact_for_late_own_id_mixed_runs_and_signed_zero() {
        let mut world = World::default();
        // Two distinct coordinate-bit runs in one cell, including signed zero.
        for position in [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(-0.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        ] {
            for _ in 0..700 {
                world.spawn_object(0, position).unwrap();
            }
        }
        for i in 0..700 {
            world
                .spawn_object(0, Vec3::new(1.0 + i as f32 / 1000.0, 1.0, 0.0))
                .unwrap();
        }
        let session = join(&mut world, 1, 0, Vec3::default());
        let observer = world.entities()[&world.session(session).unwrap().entity];
        let index = SpatialIndex::build(&world);
        assert_eq!(index.coincident.len(), 3);
        assert!(index.coincident.iter().all(|range| range.len() >= 700));
        let actual = index.relevant(&observer, |_| false);
        assert_eq!(actual, reference(&world, observer, &BTreeSet::new()));
        assert!(actual.contains_key(&observer.id));
    }

    #[test]
    fn coincident_hysteresis_band_checks_late_members_individually() {
        let mut world = World::default();
        let session = join(&mut world, 1, 0, Vec3::default());
        let mut visible = BTreeSet::new();
        for i in 0..1400 {
            let id = world
                .spawn_object(0, Vec3::new(0.0, 0.0, EXIT_RADIUS))
                .unwrap();
            if i >= 800 && i % 2 == 0 {
                visible.insert(id);
            }
        }
        for _ in 0..700 {
            world
                .spawn_object(1, Vec3::new(0.0, 0.0, EXIT_RADIUS))
                .unwrap();
        }
        let observer = world.entities()[&world.session(session).unwrap().entity];
        let index = SpatialIndex::build(&world);
        let actual = index.relevant(&observer, |id| visible.contains(id));
        assert_eq!(actual, reference(&world, observer, &visible));
        assert_eq!(actual.len(), visible.len() + 1);
        assert_eq!(index.relevant(&observer, |_| false).len(), 1);
    }

    #[test]
    fn oversized_cells_subdivide_without_changing_3d_oracle_under_motion() {
        let mut world = World::default();
        let mut sessions = Vec::new();
        for (i, (dimension, p)) in [
            (0, Vec3::new(-1.0, -0.000_001, -1.0)),
            (0, Vec3::new(0.0, 0.0, 1.0)),
            (0, Vec3::new(-15.999_999, -16.0, 0.0)),
            (1, Vec3::new(0.0, 0.0, 1.0)),
        ]
        .into_iter()
        .enumerate()
        {
            sessions.push((
                join(&mut world, i as u64 + 1, dimension, p),
                BTreeSet::new(),
            ));
        }
        for i in sessions.len()..MAX_ENTITIES {
            let dimension = (i % 3 == 0) as u32;
            let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
            let p = Vec3::new(
                sign * ((i % 100) as f32 / 10.0),
                sign * (((i / 100) % 100) as f32 / 10.0),
                (i % 31) as f32 / 10.0 - 1.5,
            );
            world.spawn_object(dimension, p).unwrap();
        }
        for tick in 1..=5 {
            for (session, _) in &sessions {
                world
                    .move_input(
                        *session,
                        Input {
                            sequence: tick,
                            x: 1.0,
                            y: -0.5,
                        },
                    )
                    .unwrap();
            }
            world.step();
            let index = SpatialIndex::build(&world);
            assert!(index.blocks.len() > 100 && index.blocks.len() <= MAX_ENTITIES);
            let mut next = 0;
            for cell in &index.cells {
                assert_eq!(cell.blocks.start, next);
                if !cell.blocks.is_empty() {
                    let mut entry = cell.entries.start;
                    for block in &index.blocks[cell.blocks.clone()] {
                        assert_eq!(block.entries.start, entry);
                        assert!(index.entries[block.entries.clone()]
                            .iter()
                            .all(|e| block_key(e.entity) == block.key));
                        entry = block.entries.end;
                    }
                    assert_eq!(entry, cell.entries.end);
                }
                next = cell.blocks.end;
            }
            assert_eq!(next, index.blocks.len());
            for (session, visible) in &mut sessions {
                let observer = world.entities()[&world.session(*session).unwrap().entity];
                let actual = index.relevant(&observer, |id| visible.contains(id));
                assert_eq!(actual, reference(&world, observer, visible));
                *visible = actual.keys().copied().collect();
            }
        }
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
                let actual = index.relevant(&observer, |id| visible.contains(id));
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
        let actual = index.relevant(&observer, |id| visible.contains(id));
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
        let actual = index.relevant(&observer, |id| visible.contains(id));
        assert_eq!(actual, reference(&world, observer, &visible));
        for id in [observer.id, at_entry, at_exit, tiny] {
            assert!(actual.contains_key(&id));
        }
        for id in [beyond_exit, elevated, other] {
            assert!(!actual.contains_key(&id));
        }
        assert!(!index.relevant(&observer, |_| false).contains_key(&at_exit));
    }
}
