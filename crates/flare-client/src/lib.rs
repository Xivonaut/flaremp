//! Presentation-only client components for original synthetic fixtures.
pub mod asset_view_export;
pub mod diagnostic_readout;
pub mod diagnostics;
pub mod entity_inspector;
pub mod entity_stream;
pub mod pipe_fixture;
mod presentation_clock;
mod smoothing;
use flare_core::{
    advance_position, Entity, EntityId, EntityKind, Input, OwnedInput, Vec3, WorldError,
    WORLD_LIMIT,
};
use flare_protocol::{
    validate_lease_pose_pair, validate_lease_view, CodecError, LeasePoseView, LeaseView,
    LeaseViewEntry,
};
use flare_sync::{ClientView, Snapshot, MAX_VISIBLE};
pub use presentation_clock::{
    AdaptiveRemoteScene, ClockError, ClockPolicy, PresentationClock, PresentationTime,
    RemotePresentationError, MAX_CLOCK_BACKLOG_TICKS, MAX_CLOCK_DELAY_TICKS,
    MAX_CLOCK_JITTER_SAMPLES,
};
pub use smoothing::{
    CorrectionMode, SmoothedCorrection, SmoothedPredictor, SmoothedPresentation, SmoothingPolicy,
    SmoothingPolicyError, MAX_SMOOTH_DISTANCE, MAX_SMOOTH_DURATION,
};
use std::collections::{BTreeMap, VecDeque};

pub const MAX_PENDING_INPUTS: usize = 128;
pub const MAX_REMOTE_SAMPLES: usize = 32;
pub const MAX_INTERPOLATION_GAP_TICKS: u64 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaseViewError {
    Invalid(CodecError),
    TickMismatch,
    Stale,
    InvalidEntity,
    RegressingLease,
}

/// Presentation-only complete self-owned lease metadata for one endpoint.
/// It does not grant authority or reconcile entity position. Construct a new
/// instance on reconnect; never carry metadata across endpoint lifetimes.
#[derive(Default)]
pub struct LeaseViewState {
    current: Option<LeaseView>,
}

impl LeaseViewState {
    /// Apply only after the paired snapshot has been accepted by this view.
    /// Failure leaves prior storage unchanged, and an older entry set is
    /// inaccessible once the accepted snapshot has advanced.
    pub fn observe(&mut self, view: &ClientView, next: LeaseView) -> Result<(), LeaseViewError> {
        validate_lease_view(&next).map_err(LeaseViewError::Invalid)?;
        if self
            .current
            .as_ref()
            .is_some_and(|current| next.tick <= current.tick)
        {
            return Err(LeaseViewError::Stale);
        }
        if view.latest_tick() != Some(next.tick) {
            return Err(LeaseViewError::TickMismatch);
        }
        for entry in &next.entries {
            if !view
                .entity(entry.entity)
                .is_some_and(|entity| matches!(entity.kind, EntityKind::Vehicle | EntityKind::Npc))
            {
                return Err(LeaseViewError::InvalidEntity);
            }
            if let Some(previous) = self.current.as_ref().and_then(|current| {
                current
                    .entries
                    .binary_search_by_key(&entry.entity, |e| e.entity)
                    .ok()
                    .map(|index| &current.entries[index])
            }) {
                if entry.generation < previous.generation
                    || (entry.generation == previous.generation
                        && (entry.expires_at_tick != previous.expires_at_tick
                            || entry.last_applied_input < previous.last_applied_input))
                {
                    return Err(LeaseViewError::RegressingLease);
                }
            }
        }
        self.current = Some(next);
        Ok(())
    }

    pub fn entries(&self, view: &ClientView) -> Option<&[LeaseViewEntry]> {
        self.current
            .as_ref()
            .filter(|current| view.latest_tick() == Some(current.tick))
            .map(|current| current.entries.as_slice())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResumeError {
    FullSnapshotRequired,
    InvalidView,
    MissingOwnEntity,
    Prediction(PredictionError),
    Interpolation(InterpolationError),
}

/// Discard all presentation state from the previous local endpoint and initialize
/// from the first validated full snapshot of the newly admitted endpoint.
pub struct ResumedPresentation {
    pub view: ClientView,
    pub predictor: Predictor,
    pub scene: RemoteScene,
}

impl ResumedPresentation {
    pub fn from_full_snapshot(own: EntityId, snapshot: &Snapshot) -> Result<Self, ResumeError> {
        if snapshot.baseline.is_some() {
            return Err(ResumeError::FullSnapshotRequired);
        }
        let mut view = ClientView::default();
        if !view.apply(snapshot) {
            return Err(ResumeError::InvalidView);
        }
        let entities = view.entities_sorted().expect("applied view");
        if entities.len() != snapshot.upserts.len() {
            return Err(ResumeError::InvalidView);
        }
        let entity = *view.entity(own).ok_or(ResumeError::MissingOwnEntity)?;
        if entities
            .iter()
            .any(|other| other.dimension != entity.dimension)
        {
            return Err(ResumeError::InvalidView);
        }
        let predictor = Predictor::new(entity, snapshot.tick, snapshot.last_input)
            .map_err(ResumeError::Prediction)?;
        let mut scene = RemoteScene::new(own);
        scene.sync(&view).map_err(ResumeError::Interpolation)?;
        Ok(Self {
            view,
            predictor,
            scene,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PredictionError {
    InvalidEntity,
    InvalidSequence,
    StaleSnapshot,
    InvalidAcknowledgement,
    HistoryFull,
    Motion(WorldError),
}

fn valid_position(position: Vec3) -> bool {
    [position.x, position.y, position.z]
        .iter()
        .all(|v| v.is_finite() && v.abs() <= WORLD_LIMIT)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Correction {
    pub discarded: usize,
    pub replayed: usize,
    pub distance: f32,
    pub dimension_changed: bool,
}

/// The local view predicts one submitted sequenced input per client tick.
/// The server remains the only authority; no predicted position is ever sent as a command.
pub struct Predictor {
    entity: EntityId,
    kind: EntityKind,
    dimension: u32,
    position: Vec3,
    server_tick: u64,
    acknowledged: u64,
    submitted: u64,
    pending: VecDeque<Input>,
}

impl Predictor {
    pub fn new(
        entity: Entity,
        server_tick: u64,
        acknowledged: u64,
    ) -> Result<Self, PredictionError> {
        if entity.kind != EntityKind::Player {
            return Err(PredictionError::InvalidEntity);
        }
        Self::new_for_kind(entity, server_tick, acknowledged)
    }

    fn new_for_kind(
        entity: Entity,
        server_tick: u64,
        acknowledged: u64,
    ) -> Result<Self, PredictionError> {
        if entity.id.0 == 0 || !valid_position(entity.position) {
            return Err(PredictionError::InvalidEntity);
        }
        Ok(Self {
            entity: entity.id,
            kind: entity.kind,
            dimension: entity.dimension,
            position: entity.position,
            server_tick,
            acknowledged,
            submitted: acknowledged,
            pending: VecDeque::new(),
        })
    }

    pub fn position(&self) -> Vec3 {
        self.position
    }
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
    pub fn acknowledged_sequence(&self) -> u64 {
        self.acknowledged
    }

    pub fn predict(&mut self, input: Input) -> Result<Vec3, PredictionError> {
        if input.sequence <= self.submitted {
            return Err(PredictionError::InvalidSequence);
        }
        if self.pending.len() == MAX_PENDING_INPUTS {
            return Err(PredictionError::HistoryFull);
        }
        let position = advance_position(self.position, input).map_err(PredictionError::Motion)?;
        self.pending.push_back(input);
        self.submitted = input.sequence;
        self.position = position;
        Ok(position)
    }

    /// Apply a newer authoritative snapshot, discard acknowledged inputs and replay only
    /// later pending inputs. A dimension change is a discontinuity, never a blend or replay.
    pub fn reconcile(
        &mut self,
        entity: Entity,
        tick: u64,
        acknowledged: u64,
    ) -> Result<Correction, PredictionError> {
        if entity.id != self.entity || entity.kind != self.kind || !valid_position(entity.position)
        {
            return Err(PredictionError::InvalidEntity);
        }
        if tick <= self.server_tick {
            return Err(PredictionError::StaleSnapshot);
        }
        if acknowledged < self.acknowledged || acknowledged > self.submitted {
            return Err(PredictionError::InvalidAcknowledgement);
        }
        let before = self.position;
        let dimension_changed = entity.dimension != self.dimension;
        let old_count = self.pending.len();
        if dimension_changed {
            self.pending.clear();
        } else {
            self.pending.retain(|input| input.sequence > acknowledged);
        }
        let mut position = entity.position;
        for &input in &self.pending {
            position =
                advance_position(position, input).expect("previously validated input and position");
        }
        self.position = position;
        self.server_tick = tick;
        self.acknowledged = acknowledged;
        self.dimension = entity.dimension;
        Ok(Correction {
            discarded: old_count - self.pending.len(),
            replayed: self.pending.len(),
            distance: before.distance_squared(position).sqrt(),
            dimension_changed,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnedPredictionError {
    InvalidPair(CodecError),
    TickMismatch,
    Stale,
    InvalidEntity,
    RegressingLease,
    Inactive,
    InvalidSimulationTick,
    Prediction(PredictionError),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OwnedCorrection {
    Initialized,
    Reconciled(Correction),
    Replaced { discarded: usize },
    Retired { discarded: usize },
}

/// One endpoint-local synthetic dynamic entity track. Only a complete aligned
/// pair can authorize presentation prediction. Recreate on reconnect.
pub struct OwnedPredictor {
    entity: EntityId,
    tick: Option<u64>,
    previous: Option<LeaseViewEntry>,
    active: Option<Predictor>,
    submitted_floor: u64,
    last_prediction_tick: Option<u64>,
}

impl OwnedPredictor {
    pub fn new(entity: EntityId) -> Self {
        Self {
            entity,
            tick: None,
            previous: None,
            active: None,
            submitted_floor: 0,
            last_prediction_tick: None,
        }
    }

    pub fn observe(
        &mut self,
        view: &ClientView,
        leases: &LeaseView,
        poses: &LeasePoseView,
    ) -> Result<OwnedCorrection, OwnedPredictionError> {
        validate_lease_pose_pair(leases, poses).map_err(OwnedPredictionError::InvalidPair)?;
        if view.latest_tick() != Some(leases.tick) {
            return Err(OwnedPredictionError::TickMismatch);
        }
        if self.tick.is_some_and(|tick| leases.tick <= tick) {
            return Err(OwnedPredictionError::Stale);
        }
        let mut selected = None;
        for (lease, pose) in leases.entries.iter().zip(&poses.entries) {
            let entity = view
                .entity(lease.entity)
                .ok_or(OwnedPredictionError::InvalidEntity)?;
            if !matches!(entity.kind, EntityKind::Npc | EntityKind::Vehicle)
                || entity.dimension != pose.dimension
            {
                return Err(OwnedPredictionError::InvalidEntity);
            }
            if lease.entity == self.entity {
                selected = Some((
                    *lease,
                    Entity {
                        position: pose.position,
                        ..*entity
                    },
                ));
            }
        }
        let result = if let Some((lease, entity)) = selected {
            if self.previous.is_some_and(|old| {
                lease.generation < old.generation
                    || (lease.generation == old.generation
                        && (lease.expires_at_tick != old.expires_at_tick
                            || lease.last_applied_input < old.last_applied_input))
            }) {
                return Err(OwnedPredictionError::RegressingLease);
            }
            let same_generation = self
                .previous
                .is_some_and(|old| old.generation == lease.generation);
            let result = if let Some(active) = self.active.as_mut().filter(|_| same_generation) {
                OwnedCorrection::Reconciled(
                    active
                        .reconcile(entity, leases.tick, lease.last_applied_input)
                        .map_err(OwnedPredictionError::Prediction)?,
                )
            } else {
                let mut next =
                    Predictor::new_for_kind(entity, leases.tick, lease.last_applied_input)
                        .map_err(OwnedPredictionError::Prediction)?;
                if same_generation {
                    next.submitted = next.submitted.max(self.submitted_floor);
                }
                self.submitted_floor = next.submitted;
                let result = self
                    .active
                    .as_ref()
                    .map_or(OwnedCorrection::Initialized, |old| {
                        OwnedCorrection::Replaced {
                            discarded: old.pending_count(),
                        }
                    });
                self.active = Some(next);
                result
            };
            self.previous = Some(lease);
            result
        } else {
            OwnedCorrection::Retired {
                discarded: self.active.take().map_or(0, |old| old.pending_count()),
            }
        };
        self.tick = Some(leases.tick);
        Ok(result)
    }

    pub fn position(&self, view: &ClientView) -> Option<Vec3> {
        if view.latest_tick() != self.tick {
            return None;
        }
        self.active.as_ref().map(Predictor::position)
    }

    pub fn pending_count(&self) -> usize {
        self.active.as_ref().map_or(0, Predictor::pending_count)
    }

    /// The caller supplies its estimated simulation tick. Expiry is exclusive;
    /// this is a presentation guard, not a server authorization check.
    pub fn predict(
        &mut self,
        view: &ClientView,
        simulation_tick: u64,
        input: Input,
    ) -> Result<(OwnedInput, Vec3), OwnedPredictionError> {
        let lease = self.previous.ok_or(OwnedPredictionError::Inactive)?;
        if view.latest_tick() != self.tick
            || self.tick.is_none_or(|tick| simulation_tick < tick)
            || simulation_tick >= lease.expires_at_tick
        {
            return Err(OwnedPredictionError::Inactive);
        }
        let active = self.active.as_mut().ok_or(OwnedPredictionError::Inactive)?;
        if self
            .last_prediction_tick
            .is_some_and(|tick| simulation_tick <= tick)
        {
            return Err(OwnedPredictionError::InvalidSimulationTick);
        }
        let position = active
            .predict(input)
            .map_err(OwnedPredictionError::Prediction)?;
        self.submitted_floor = input.sequence;
        self.last_prediction_tick = Some(simulation_tick);
        Ok((
            OwnedInput {
                entity: self.entity,
                generation: lease.generation,
                input,
            },
            position,
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterpolationError {
    InvalidEntity,
    StaleSample,
    InvalidFraction,
    NoView,
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    tick: u64,
    position: Vec3,
}

/// Bounded per-entity interpolation. Hold at the newest/oldest sample rather than extrapolating.
pub struct RemoteTrack {
    entity: EntityId,
    dimension: u32,
    samples: VecDeque<Sample>,
}

impl RemoteTrack {
    pub fn new(entity: Entity, tick: u64) -> Result<Self, InterpolationError> {
        if entity.id.0 == 0 || !valid_position(entity.position) {
            return Err(InterpolationError::InvalidEntity);
        }
        Ok(Self {
            entity: entity.id,
            dimension: entity.dimension,
            samples: VecDeque::from([Sample {
                tick,
                position: entity.position,
            }]),
        })
    }

    pub fn push(&mut self, entity: Entity, tick: u64) -> Result<(), InterpolationError> {
        if entity.id != self.entity || !valid_position(entity.position) {
            return Err(InterpolationError::InvalidEntity);
        }
        if self
            .samples
            .back()
            .is_some_and(|sample| sample.tick >= tick)
        {
            return Err(InterpolationError::StaleSample);
        }
        if entity.dimension != self.dimension {
            self.samples.clear();
            self.dimension = entity.dimension;
        }
        if self.samples.len() == MAX_REMOTE_SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back(Sample {
            tick,
            position: entity.position,
        });
        Ok(())
    }

    pub fn sample_count(&self) -> usize {
        self.samples.len()
    }

    /// Render at a fractional server tick. The caller chooses the presentation delay.
    pub fn sample_at(&self, tick: u64, fraction: f32) -> Result<Vec3, InterpolationError> {
        if !fraction.is_finite() || !(0.0..1.0).contains(&fraction) {
            return Err(InterpolationError::InvalidFraction);
        }
        let first = self.samples.front().expect("track has a sample");
        if tick < first.tick {
            return Ok(first.position);
        }
        let mut previous = first;
        for next in self.samples.iter().skip(1) {
            if tick < next.tick {
                if next.tick - previous.tick > MAX_INTERPOLATION_GAP_TICKS {
                    return Ok(previous.position);
                }
                let alpha = (((tick - previous.tick) as f64 + f64::from(fraction))
                    / (next.tick - previous.tick) as f64) as f32;
                return Ok(Vec3::new(
                    previous.position.x + (next.position.x - previous.position.x) * alpha,
                    previous.position.y + (next.position.y - previous.position.y) * alpha,
                    previous.position.z + (next.position.z - previous.position.z) * alpha,
                ));
            }
            previous = next;
        }
        Ok(previous.position)
    }
}

/// A presentation scene derived from the validated, reconstructed client view.
/// Track membership follows the view; unchanged positions do not create fake fresh samples.
pub struct RemoteScene {
    own: EntityId,
    latest_tick: Option<u64>,
    tracks: BTreeMap<EntityId, RemoteTrack>,
}

impl RemoteScene {
    pub fn new(own: EntityId) -> Self {
        Self {
            own,
            latest_tick: None,
            tracks: BTreeMap::new(),
        }
    }

    pub fn sync(&mut self, view: &ClientView) -> Result<(), InterpolationError> {
        let tick = view.latest_tick().ok_or(InterpolationError::NoView)?;
        let state = view.entities_sorted().ok_or(InterpolationError::NoView)?;
        if self.latest_tick.is_some_and(|last| last >= tick) {
            return Err(InterpolationError::StaleSample);
        }
        if state.len() > MAX_VISIBLE
            || state
                .iter()
                .any(|entity| entity.id.0 == 0 || !valid_position(entity.position))
        {
            return Err(InterpolationError::InvalidEntity);
        }
        self.tracks.retain(|id, _| view.entity(*id).is_some());
        for entity in state.iter().filter(|entity| entity.id != self.own) {
            if let Some(track) = self.tracks.get_mut(&entity.id) {
                let last = track.samples.back().expect("track has a sample");
                if entity.dimension != track.dimension || last.position != entity.position {
                    track.push(*entity, tick)?;
                }
            } else {
                self.tracks
                    .insert(entity.id, RemoteTrack::new(*entity, tick)?);
            }
        }
        self.latest_tick = Some(tick);
        Ok(())
    }

    pub fn track(&self, entity: EntityId) -> Option<&RemoteTrack> {
        self.tracks.get(&entity)
    }
    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }
}
