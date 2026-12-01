//! Virtual-time frame delivery: no sockets, external addresses, or wall-clock waits.
use flare_client::{
    AdaptiveRemoteScene, ClockPolicy, CorrectionMode, OwnedCorrection, OwnedPredictionError,
    OwnedPredictor, PresentationTime, SmoothedPredictor, SmoothingPolicy,
};
use flare_core::{
    AccountId, CharacterId, ConnectionId, EntityId, EntityKind, Input, PlayerCapacity, Vec3,
    MAX_ENTITIES, MAX_EXPERIMENTAL_PLAYERS, MAX_PLAYERS, TICK_HZ,
};
use flare_protocol::{
    decode_lease_pose_view, decode_lease_view, decode_snapshot, encode_client, encode_owned_input,
    negotiation::{
        decode_accept, encode_offer, Offer, CAP_LEASE_POSE, CAP_LEASE_VIEW, CAP_OWNED_INPUT,
    },
    record::{encode_record, RecordDecoder, RecordKind},
    validate_lease_pose_pair, MAX_FRAME_BYTES,
};
use flare_server::{
    framed::{FramedLocalClient, SubmitState},
    Command, FrameError, Host, LocalClient, MAX_LEASE_POSE_DELIVERY_BYTES,
};
use flare_sync::{ApplyStatus, ClientReplica, ClientView, ReplicationPolicy, SpatialIndex};
use std::collections::BTreeMap;
use std::time::Duration;

const MAX_PENDING: usize = 64;
const MAX_DELAY_US: u64 = 250_000;
const DELAYS_US: [u64; 7] = [MAX_DELAY_US, 0, 125_000, 50_000, 200_000, 100_000, 0];

fn time_us(tick: u64) -> u64 {
    tick * 1_000_000 / u64::from(TICK_HZ)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkStats {
    pub offered: u64,
    pub lost: u64,
    pub duplicated: u64,
    pub delivered: u64,
    pub overflow: u64,
    pub peak_pending: usize,
    pub offered_bytes: u64,
    pub lost_bytes: u64,
    pub duplicated_bytes: u64,
    pub delivered_bytes: u64,
    pub overflow_bytes: u64,
    pub peak_pending_bytes: usize,
    /// Outstanding records/bytes when the finite virtual poll loop ends.
    pub pending: usize,
    pub pending_bytes: usize,
    /// Old endpoint records deliberately discarded at trusted reconnect.
    pub fenced: u64,
    pub fenced_bytes: u64,
}

impl LinkStats {
    fn merge(&mut self, other: Self) {
        self.offered += other.offered;
        self.lost += other.lost;
        self.duplicated += other.duplicated;
        self.delivered += other.delivered;
        self.overflow += other.overflow;
        self.peak_pending = self.peak_pending.max(other.peak_pending);
        self.offered_bytes += other.offered_bytes;
        self.lost_bytes += other.lost_bytes;
        self.duplicated_bytes += other.duplicated_bytes;
        self.delivered_bytes += other.delivered_bytes;
        self.overflow_bytes += other.overflow_bytes;
        self.peak_pending_bytes = self.peak_pending_bytes.max(other.peak_pending_bytes);
        self.pending += other.pending;
        self.pending_bytes += other.pending_bytes;
        self.fenced += other.fenced;
        self.fenced_bytes += other.fenced_bytes;
    }
}

struct Link {
    phase: u64,
    ordinal: u64,
    pending: BTreeMap<(u64, u64), Vec<u8>>,
    stats: LinkStats,
    max_bytes: usize,
    pending_bytes: usize,
}

impl Link {
    fn new(phase: u64) -> Self {
        Self::with_max_bytes(phase, MAX_FRAME_BYTES)
    }

    fn with_max_bytes(phase: u64, max_bytes: usize) -> Self {
        Self {
            phase,
            ordinal: 0,
            pending: BTreeMap::new(),
            stats: LinkStats::default(),
            max_bytes,
            pending_bytes: 0,
        }
    }

    fn schedule(&mut self, due: u64, bytes: Vec<u8>) {
        if self.pending.len() >= MAX_PENDING {
            self.stats.overflow += 1;
            self.stats.overflow_bytes += bytes.len() as u64;
            return;
        }
        self.pending_bytes += bytes.len();
        self.ordinal += 1;
        self.pending.insert((due, self.ordinal), bytes);
        self.stats.peak_pending = self.stats.peak_pending.max(self.pending.len());
        self.stats.peak_pending_bytes = self.stats.peak_pending_bytes.max(self.pending_bytes);
        self.stats.pending = self.pending.len();
        self.stats.pending_bytes = self.pending_bytes;
    }

    fn offer(&mut self, now: u64, bytes: Vec<u8>) {
        assert!(bytes.len() <= self.max_bytes);
        self.stats.offered += 1;
        self.stats.offered_bytes += bytes.len() as u64;
        let n = self.stats.offered + self.phase;
        if n % 20 == 0 {
            self.stats.lost += 1;
            self.stats.lost_bytes += bytes.len() as u64;
            return;
        }
        let delay = DELAYS_US[n as usize % DELAYS_US.len()];
        if n % 37 == 0 {
            self.stats.duplicated += 1;
            self.stats.duplicated_bytes += bytes.len() as u64;
            self.schedule(now + (delay + 1_000).min(MAX_DELAY_US), bytes.clone());
        }
        self.schedule(now + delay, bytes);
    }

    fn take_due(&mut self, now: u64) -> Vec<Vec<u8>> {
        let mut due = Vec::new();
        while self
            .pending
            .first_key_value()
            .is_some_and(|((when, _), _)| *when <= now)
        {
            let (_, bytes) = self.pending.pop_first().expect("nonempty due queue");
            self.stats.delivered += 1;
            self.stats.delivered_bytes += bytes.len() as u64;
            self.pending_bytes -= bytes.len();
            self.stats.pending = self.pending.len();
            self.stats.pending_bytes = self.pending_bytes;
            due.push(bytes);
        }
        due
    }

    fn fence_pending(&mut self) {
        self.stats.fenced += self.pending.len() as u64;
        self.stats.fenced_bytes += self.pending_bytes as u64;
        self.pending.clear();
        self.pending_bytes = 0;
        self.stats.pending = 0;
        self.stats.pending_bytes = 0;
    }
}

struct Peer {
    endpoint: LocalClient,
    up: Link,
    down: Link,
    view: ClientView,
    last_resync: Option<u64>,
    latest_tick: Option<u64>,
    own: EntityId,
    prediction: Option<SmoothedPredictor>,
    remote_scene: Option<AdaptiveRemoteScene>,
    last_remote_time: Option<PresentationTime>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scenario {
    pub players: usize,
    pub entities: usize,
    pub movement_ticks: u64,
    pub settle_ticks: u64,
    pub clustered: bool,
    pub policy: Option<ReplicationPolicy>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImpairmentReport {
    pub upstream: LinkStats,
    pub downstream: LinkStats,
    pub applied: u64,
    pub stale: u64,
    pub missing_baseline: u64,
    pub resync_requests: u64,
    pub rejected_commands: u64,
    pub host_backpressure: u64,
    pub ingress_backpressure: u64,
    pub latency_p50_us: u64,
    pub latency_p95_us: u64,
    pub latency_p99_us: u64,
    pub latency_max_us: u64,
    pub freshness_p50_us: u64,
    pub freshness_p95_us: u64,
    pub freshness_p99_us: u64,
    pub freshness_max_us: u64,
    pub no_view_samples: u64,
    pub converged_clients: usize,
    pub predicted_converged_clients: usize,
    pub prediction_corrections: u64,
    pub max_correction_mm: u64,
    pub blended_corrections: u64,
    pub snapped_corrections: u64,
    pub max_visual_jump_mm: u64,
    pub peak_render_residual_mm: u64,
    pub displayed_converged_clients: usize,
    pub peak_pending_inputs: usize,
    pub peak_remote_tracks: usize,
    pub remote_clock_samples: u64,
    pub remote_hold_samples: u64,
    pub remote_latest_samples: u64,
    pub remote_sampled_positions: u64,
    pub remote_peak_delay_ticks: u8,
    pub remote_reanchors: u64,
    pub remote_lag_p50_milliticks: u64,
    pub remote_lag_p95_milliticks: u64,
    pub remote_lag_p99_milliticks: u64,
}

fn position(i: usize, clustered: bool) -> Vec3 {
    let spacing = if clustered { 1.0 } else { 100.0 };
    Vec3::new((i % 100) as f32 * spacing, (i / 100) as f32 * spacing, 0.0)
}

fn percentile(sorted: &[u64], p: usize) -> u64 {
    if sorted.is_empty() {
        0
    } else {
        sorted[(sorted.len() * p).div_ceil(100) - 1]
    }
}

// Every virtual record is polled on the next 30 Hz boundary, so at most
// ceil(250 ms * 30 Hz) = 8 ticks elapse. A gap of d ticks has exactly
// floor(d * 1e6 / 30) or that value + 1 microseconds, depending on phase.
// Keep exact nearest-rank percentiles, not approximate wall-clock bins.
const MAX_VIRTUAL_LATENCY_TICKS: usize =
    (MAX_DELAY_US * TICK_HZ as u64).div_ceil(1_000_000) as usize;

#[derive(Default)]
struct VirtualLatencyHistogram {
    buckets: [[u64; 2]; MAX_VIRTUAL_LATENCY_TICKS + 1],
    count: u64,
}

impl VirtualLatencyHistogram {
    fn record(&mut self, sent_tick: u64, received_tick: u64) {
        let gap = received_tick
            .checked_sub(sent_tick)
            .expect("monotonic virtual tick");
        assert!(gap <= MAX_VIRTUAL_LATENCY_TICKS as u64);
        let latency = time_us(received_tick) - time_us(sent_tick);
        let floor = time_us(gap);
        let offset = latency.checked_sub(floor).expect("rational tick rounding");
        assert!(offset <= 1);
        self.buckets[gap as usize][offset as usize] += 1;
        self.count += 1;
    }

    fn percentile(&self, percent: u8) -> u64 {
        assert!((1..=100).contains(&percent));
        if self.count == 0 {
            return 0;
        }
        let rank = (u128::from(self.count) * u128::from(percent)).div_ceil(100) as u64;
        let mut cumulative = 0;
        for (gap, counts) in self.buckets.iter().enumerate() {
            for (offset, count) in counts.iter().enumerate() {
                cumulative += count;
                if cumulative >= rank {
                    return time_us(gap as u64) + offset as u64;
                }
            }
        }
        unreachable!("rank cannot exceed recorded count")
    }
}

/// Deterministic complete-triplet impairment over trusted local framed endpoints.
/// Unit of loss is one upstream record or one complete downstream triplet,
/// not an independent network packet for each sidecar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnedImpairmentReport {
    pub upstream: LinkStats,
    pub downstream: LinkStats,
    pub applied: u64,
    pub stale: u64,
    pub missing_baseline: u64,
    pub resync_requests: u64,
    pub rejected_commands: u64,
    pub host_backpressure: u64,
    pub initialized: u64,
    pub replaced: u64,
    pub retired: u64,
    pub corrected: u64,
    pub replayed_inputs: u64,
    pub discarded_inputs: u64,
    pub peak_pending_inputs: usize,
    pub snapshot_bytes: u64,
    pub lease_bytes: u64,
    pub pose_bytes: u64,
    pub latency_p50_us: u64,
    pub latency_p95_us: u64,
    pub latency_p99_us: u64,
    pub latency_max_us: u64,
    pub converged_clients: usize,
    pub expired_clients: usize,
    pub baseline_resets: usize,
    pub baseline_recovered: usize,
    pub max_baseline_recovery_ticks: u64,
    pub resumed_clients: usize,
    pub reconnect_ready: usize,
    pub max_reconnect_ticks: u64,
    pub stale_epoch_records_fenced: u64,
    pub reconnect_discarded_inputs: u64,
    pub aggregate_deferrals: u64,
    pub keyframe_deferrals: u64,
    pub peak_tick_payload_bytes: usize,
    pub peak_tick_keyframe_bytes: usize,
    pub keyframe_bytes: u64,
    pub max_consecutive_deferrals: u64,
    pub min_client_deliveries: u64,
    pub max_client_deliveries: u64,
    pub max_initial_view_ticks: u64,
    /// Bounded per-cycle evidence for retained runs (empty for one cycle).
    pub retained_cycles: Vec<OwnedCycleReport>,
    /// Only populated by the explicit larger-world fixture.
    pub visibility: Option<OwnedVisibilityReport>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnedVisibilityReport {
    pub active_sessions: usize,
    pub authoritative_entities: usize,
    pub accepted_at_view_cap: u64,
    pub max_view_entities: usize,
    pub settled_views: usize,
    pub min_settled_visible_players: Option<usize>,
    pub max_settled_visible_players: usize,
    pub settled_all_players_visible: usize,
    pub max_settled_view_age_ticks: u64,
    pub max_accepted_gap_ticks: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnedCycleReport {
    pub end_tick: u64,
    pub deliveries: u64,
    pub aggregate_deferrals: u64,
    pub keyframe_deferrals: u64,
    pub min_client_deliveries: u64,
    pub max_client_deliveries: u64,
    pub max_consecutive_deferrals: u64,
    pub converged_clients: usize,
    pub expired_clients: usize,
    pub baseline_recovered: usize,
    pub reconnect_ready: usize,
}

/// Explicit logical host payload caps; the triplet framing prefixes are
/// separately accounted by the virtual link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnedRecoveryBudget {
    pub aggregate_bytes: usize,
    pub keyframe_bytes: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct OwnedTickTiming {
    pub p50_us: u64,
    pub p95_us: u64,
    pub p99_us: u64,
    pub max_us: u64,
    pub pacing: Option<OwnedPacingTiming>,
    /// Present only on the opt-in fixed-memory path. Numeric percentiles
    /// above are conservative upper bounds in that mode, not exact ranks.
    pub fixed: Option<OwnedFixedTiming>,
    /// Host replica counts are absent for the unprofiled control.
    pub replica_work: Option<flare_sync::ReplicaWork>,
}

pub const MAX_FIXED_RETAINED_CYCLES: u64 = 24;

#[derive(Clone, Copy, Debug, Default)]
pub struct OwnedHistogramSummary {
    pub samples: u64,
    pub overflow: u64,
    pub p50: Option<flare_server::soak::Bound>,
    pub p95: Option<flare_server::soak::Bound>,
    pub p99: Option<flare_server::soak::Bound>,
    pub max_us: u64,
}

fn histogram_summary(h: &flare_server::soak::Histogram) -> OwnedHistogramSummary {
    OwnedHistogramSummary {
        samples: h.count(),
        overflow: h.overflow(),
        p50: h.percentile(50),
        p95: h.percentile(95),
        p99: h.percentile(99),
        max_us: h.max().map_or(0, |d| d.as_micros() as u64),
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct OwnedCycleTiming {
    pub end_tick: u64,
    pub host: OwnedHistogramSummary,
    pub fixture_loop: OwnedHistogramSummary,
    pub deadline_overruns: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct OwnedFixedTiming {
    pub host: OwnedHistogramSummary,
    pub fixture_loop: OwnedHistogramSummary,
    pub phases: [OwnedHistogramSummary; 4],
    pub host_phases: [OwnedHistogramSummary; 4],
    pub replication_phases: [OwnedHistogramSummary; 6],
    pub completed_windows: u64,
    pub first_window: Option<OwnedCycleTiming>,
    pub worst_window: Option<OwnedCycleTiming>,
    pub last_window: Option<OwnedCycleTiming>,
}

enum ElapsedSamples {
    Exact(Vec<u64>),
    Fixed(Box<flare_server::soak::Histogram>),
}

enum TimingMode {
    Exact,
    Fixed,
    FixedControl,
    Gated(ScaleGate),
}

struct ScaleGate {
    world: usize,
    ready: std::sync::mpsc::SyncSender<usize>,
    start: std::sync::mpsc::Receiver<()>,
    observed: std::sync::mpsc::SyncSender<ScaleObservation>,
}

struct ScaleObservation {
    first: std::time::Instant,
    last: std::time::Instant,
    host: Box<flare_server::soak::Histogram>,
    fixture_loop: Box<flare_server::soak::Histogram>,
}

pub const MAX_SCALE_WORLDS: usize = 8;

#[derive(Debug)]
pub struct OwnedScaleWorld {
    pub world: usize,
    pub report: OwnedImpairmentReport,
    pub timing: OwnedTickTiming,
}

#[derive(Debug)]
pub struct OwnedScaleReport {
    pub worlds: Vec<OwnedScaleWorld>,
    pub clients: usize,
    pub entities: usize,
    pub common_active_us: u64,
    pub start_spread_us: u64,
    pub pooled_host: OwnedHistogramSummary,
    pub pooled_loop: OwnedHistogramSummary,
    pub deadline_overruns: u64,
    pub logical_downstream_bytes: u64,
}

impl ElapsedSamples {
    fn new(fixed: bool) -> Self {
        if fixed {
            Self::Fixed(Box::default())
        } else {
            Self::Exact(Vec::new())
        }
    }
    fn push(&mut self, us: u64) {
        match self {
            Self::Exact(v) => v.push(us),
            Self::Fixed(h) => h.record(Duration::from_micros(us)),
        }
    }
    fn finish(&mut self) {
        if let Self::Exact(v) = self {
            v.sort_unstable();
        }
    }
    fn count(&self) -> usize {
        match self {
            Self::Exact(v) => v.len(),
            Self::Fixed(h) => h.count() as usize,
        }
    }
    fn max(&self) -> u64 {
        match self {
            Self::Exact(v) => v.last().copied().unwrap_or(0),
            Self::Fixed(h) => h.max().map_or(0, |d| d.as_micros() as u64),
        }
    }
    fn percentile(&self, rank: u8) -> u64 {
        match self {
            Self::Exact(v) => percentile(v, rank as usize),
            Self::Fixed(h) => match h.percentile(rank) {
                Some(flare_server::soak::Bound::AtMost(bound)) => {
                    (bound.as_micros() as u64).min(self.max())
                }
                // Explicit overflow in the typed summary; the numeric field
                // remains a conservative upper bound (observed maximum).
                Some(flare_server::soak::Bound::Above(_)) => self.max(),
                None => 0,
            },
        }
    }
    fn summary(&self) -> OwnedHistogramSummary {
        match self {
            Self::Fixed(h) => histogram_summary(h),
            Self::Exact(_) => unreachable!("fixed summary only"),
        }
    }
}

/// Elapsed timing of the complete original local fixture loop. Separate
/// from host-only samples and deterministic virtual delivery timestamps.
#[derive(Clone, Copy, Debug, Default)]
pub struct OwnedPacingTiming {
    pub samples: usize,
    pub elapsed_us: u64,
    pub loop_p50_us: u64,
    pub loop_p95_us: u64,
    pub loop_p99_us: u64,
    pub loop_max_us: u64,
    pub deadline_overruns: u64,
    pub max_deadline_excess_us: u64,
    pub max_start_lag_us: u64,
    /// Ordered: start lag, pre-host, host, post-host. One attribution per miss.
    pub dominant_overrun_counts: [u64; 4],
    pub phase_p99_us: [u64; 4],
    /// Ordered: commands, simulation, spatial index, replication (inclusive).
    pub host_phase_p99_us: [u64; 4],
    /// Ordered: relevance, staging, selection, frame, enqueue, residual.
    /// These are subdivisions of the inclusive replication phase.
    pub replication_phase_p99_us: [u64; 6],
    pub worst_deadline: Option<OwnedDeadlineSample>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct OwnedDeadlineSample {
    pub tick: u64,
    pub excess_us: u64,
    pub phase_us: [u64; 4],
    pub host_phase_us: [u64; 4],
    pub replication_phase_us: [u64; 6],
    pub deliveries: usize,
    pub aggregate_deferrals: usize,
    pub keyframe_deferrals: usize,
    pub payload_bytes: usize,
    pub keyframe_bytes: usize,
    /// Absent in the unprofiled host control.
    pub replica_work: Option<flare_sync::ReplicaWork>,
}

fn dominant_phase(phases: [Duration; 4]) -> usize {
    // Stable tie-break: earliest phase wins. Attribution is not causation.
    (1..phases.len()).fold(0, |best, i| if phases[i] > phases[best] { i } else { best })
}

fn replication_phase_us(phases: flare_server::TickPhases) -> [u64; 6] {
    [
        phases.replica.relevance,
        phases.replica.staging,
        phases.replica.selection,
        phases.replica.frame,
        phases.enqueue,
        phases.replication_other(),
    ]
    .map(|d| d.as_micros() as u64)
}

struct OwnedPeer {
    endpoint: FramedLocalClient,
    entity: EntityId,
    view: ClientView,
    predictor: OwnedPredictor,
    up: Link,
    down: Link,
    last_resync: Option<u64>,
    latest_accepted: Option<u64>,
    baseline_reset_tick: Option<u64>,
    reconnect_tick: Option<u64>,
    suspended: bool,
    suspended_state: Option<(EntityId, Vec3, Vec3)>,
    reconnect_generation: Option<flare_core::OwnershipGeneration>,
    consecutive_deferrals: u64,
    sent_deliveries: u64,
    cycle_deliveries: u64,
}

fn framed_payload(input: &mut &[u8], kind: RecordKind) -> Vec<u8> {
    let progress = RecordDecoder::new(kind).push(input).unwrap();
    *input = &input[progress.consumed..];
    progress.payload.expect("complete original record")
}

fn owned_control(command: Command) -> Vec<u8> {
    encode_record(RecordKind::Client, &encode_client(command).unwrap()).unwrap()
}

pub fn run_owned(scenario: Scenario) -> OwnedImpairmentReport {
    run_owned_inner(scenario, false, false, None, false, 1, TimingMode::Exact).0
}

/// Measures tick_once only; transport simulation, framing and client work are
/// outside the sample. Timing is not part of the deterministic report.
pub fn profile_owned(scenario: Scenario) -> (OwnedImpairmentReport, OwnedTickTiming) {
    run_owned_inner(scenario, true, false, None, false, 1, TimingMode::Exact)
}

/// Same bounded original link model, with a client baseline-cache loss and a
/// trusted endpoint replacement during movement, no live connections.
pub fn run_owned_recovery(scenario: Scenario) -> OwnedImpairmentReport {
    run_owned_inner(scenario, false, true, None, false, 1, TimingMode::Exact).0
}

pub fn profile_owned_recovery(scenario: Scenario) -> (OwnedImpairmentReport, OwnedTickTiming) {
    run_owned_inner(scenario, true, true, None, false, 1, TimingMode::Exact)
}

pub fn run_owned_budgeted_recovery(
    scenario: Scenario,
    budget: OwnedRecoveryBudget,
) -> OwnedImpairmentReport {
    run_owned_inner(
        scenario,
        false,
        true,
        Some(budget),
        false,
        1,
        TimingMode::Exact,
    )
    .0
}

pub fn profile_owned_budgeted_recovery(
    scenario: Scenario,
    budget: OwnedRecoveryBudget,
) -> (OwnedImpairmentReport, OwnedTickTiming) {
    run_owned_inner(
        scenario,
        true,
        true,
        Some(budget),
        false,
        1,
        TimingMode::Exact,
    )
}

/// Pace the original finite recovery fixture using the same non-catch-up
/// 30 Hz scheduler as the host. Virtual link outcomes remain tick-based.
pub fn profile_paced_owned_budgeted_recovery(
    scenario: Scenario,
    budget: OwnedRecoveryBudget,
) -> (OwnedImpairmentReport, OwnedTickTiming) {
    run_owned_inner(
        scenario,
        true,
        true,
        Some(budget),
        true,
        1,
        TimingMode::Exact,
    )
}

/// A bounded sequence of recovery cycles retaining the same world, session,
/// pending link records and monotonically increasing tick clock across cycles.
/// Only the explicit in-cycle recovery events replace the endpoint/cache.
/// Recovery/convergence/expiry counts are cumulative client-cycle counts.
pub fn run_retained_owned_recovery(
    scenario: Scenario,
    budget: OwnedRecoveryBudget,
    cycles: u64,
) -> OwnedImpairmentReport {
    run_owned_inner(
        scenario,
        false,
        true,
        Some(budget),
        false,
        cycles,
        TimingMode::Exact,
    )
    .0
}

pub fn profile_retained_owned_recovery(
    scenario: Scenario,
    budget: OwnedRecoveryBudget,
    cycles: u64,
) -> (OwnedImpairmentReport, OwnedTickTiming) {
    run_owned_inner(
        scenario,
        true,
        true,
        Some(budget),
        true,
        cycles,
        TimingMode::Exact,
    )
}

pub fn profile_unpaced_retained_owned_recovery(
    scenario: Scenario,
    budget: OwnedRecoveryBudget,
    cycles: u64,
) -> (OwnedImpairmentReport, OwnedTickTiming) {
    run_owned_inner(
        scenario,
        true,
        true,
        Some(budget),
        false,
        cycles,
        TimingMode::Exact,
    )
}

/// Opt-in local elapsed histogram with bounded cycle windows and no raw
/// elapsed sample vectors. Unpaced mode is a deterministic reference.
pub fn profile_fixed_retained_owned_recovery(
    scenario: Scenario,
    budget: OwnedRecoveryBudget,
    cycles: u64,
    paced: bool,
) -> (OwnedImpairmentReport, OwnedTickTiming) {
    run_owned_inner(
        scenario,
        true,
        true,
        Some(budget),
        paced,
        cycles,
        TimingMode::Fixed,
    )
}

/// Same paced fixture and fixed top-level timing, without host subphase clocks
/// or work counters. No fake zero-valued subphase samples are recorded.
pub fn profile_fixed_retained_owned_control(
    scenario: Scenario,
    budget: OwnedRecoveryBudget,
    cycles: u64,
) -> (OwnedImpairmentReport, OwnedTickTiming) {
    run_owned_inner(
        scenario,
        true,
        true,
        Some(budget),
        true,
        cycles,
        TimingMode::FixedControl,
    )
}

/// Concurrent original local worlds, no shared world state or external I/O.
/// Setup completes before a bounded start gate; observations use monotonic
/// actual first/last tick boundaries to prove overlap, not just thread count.
pub fn profile_owned_scale(
    scenario: Scenario,
    budget: OwnedRecoveryBudget,
    cycles: u64,
    worlds: usize,
) -> OwnedScaleReport {
    use std::{sync::mpsc::sync_channel, time::Instant};
    assert!((1..=MAX_SCALE_WORLDS).contains(&worlds));
    assert!((1..=MAX_PLAYERS).contains(&scenario.players));
    assert!((1..=MAX_FIXED_RETAINED_CYCLES).contains(&cycles));
    let (ready_tx, ready_rx) = sync_channel(worlds);
    let (obs_tx, obs_rx) = sync_channel(worlds);
    let results = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worlds);
        let mut starts = Vec::with_capacity(worlds);
        for world in 0..worlds {
            let (start_tx, start) = sync_channel(1);
            starts.push(start_tx);
            let gate = ScaleGate {
                world,
                ready: ready_tx.clone(),
                start,
                observed: obs_tx.clone(),
            };
            handles.push(scope.spawn(move || {
                let (report, timing) = run_owned_inner(
                    scenario,
                    true,
                    true,
                    Some(budget),
                    true,
                    cycles,
                    TimingMode::Gated(gate),
                );
                OwnedScaleWorld {
                    world,
                    report,
                    timing,
                }
            }));
        }
        drop(ready_tx);
        drop(obs_tx);
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut ready = [false; MAX_SCALE_WORLDS];
        for _ in 0..worlds {
            let world = ready_rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("all worlds ready before deadline");
            assert!(world < worlds && !ready[world]);
            ready[world] = true;
        }
        for start in starts {
            start.try_send(()).expect("release ready world");
        }
        handles
            .into_iter()
            .map(|h| h.join().expect("scale worker"))
            .collect::<Vec<_>>()
    });
    let observations: Vec<_> = obs_rx.try_iter().collect();
    assert_eq!(observations.len(), worlds);
    let earliest = observations.iter().map(|o| o.first).min().unwrap();
    let latest = observations.iter().map(|o| o.first).max().unwrap();
    let first_finish = observations.iter().map(|o| o.last).min().unwrap();
    let mut pooled_host = flare_server::soak::Histogram::default();
    let mut pooled_loop = flare_server::soak::Histogram::default();
    for observation in &observations {
        pooled_host.merge(&observation.host);
        pooled_loop.merge(&observation.fixture_loop);
    }
    OwnedScaleReport {
        clients: scenario.players * worlds,
        entities: scenario.entities * worlds,
        common_active_us: first_finish.saturating_duration_since(latest).as_micros() as u64,
        start_spread_us: latest.duration_since(earliest).as_micros() as u64,
        pooled_host: histogram_summary(&pooled_host),
        pooled_loop: histogram_summary(&pooled_loop),
        deadline_overruns: results
            .iter()
            .map(|w| w.timing.pacing.unwrap().deadline_overruns)
            .sum(),
        logical_downstream_bytes: results
            .iter()
            .map(|w| w.report.downstream.offered_bytes)
            .sum(),
        worlds: results,
    }
}

fn run_owned_inner(
    scenario: Scenario,
    timed: bool,
    recovery: bool,
    budget: Option<OwnedRecoveryBudget>,
    paced: bool,
    cycles: u64,
    mode: TimingMode,
) -> (OwnedImpairmentReport, OwnedTickTiming) {
    let fixed = !matches!(&mode, TimingMode::Exact);
    let profile_host = paced && !matches!(&mode, TimingMode::FixedControl);
    let mut replica_work = flare_sync::ReplicaWork::default();
    assert!((1..=if fixed { MAX_FIXED_RETAINED_CYCLES } else { 12 }).contains(&cycles));
    assert!(cycles == 1 || recovery && budget.is_some());
    assert!((1..=MAX_EXPERIMENTAL_PLAYERS).contains(&scenario.players));
    assert!((2 * scenario.players..=MAX_ENTITIES).contains(&scenario.entities));
    assert!((20..=220).contains(&scenario.movement_ticks));
    assert!((60..=200).contains(&scenario.settle_ticks));
    if recovery {
        assert!(scenario.movement_ticks >= 60);
    }
    let settle_end = scenario.movement_ticks + scenario.settle_ticks;
    let expiry = settle_end + 1;
    assert!(expiry <= flare_core::MAX_OWNERSHIP_TICKS);
    let capacity = PlayerCapacity::new(scenario.players.max(MAX_PLAYERS)).unwrap();
    let mut host = scenario.policy.map_or_else(
        || Host::with_player_capacity(capacity),
        |policy| Host::with_replication_policy_and_capacity(policy, capacity),
    );
    if recovery {
        host = host.with_reconnect_grace(12).unwrap();
    }
    if let Some(budget) = budget {
        host = host
            .with_output_budget(budget.aggregate_bytes)
            .unwrap()
            .with_keyframe_budget(budget.keyframe_bytes)
            .unwrap();
    }
    let mut peers = Vec::with_capacity(scenario.players);
    for i in 0..scenario.players {
        let id = i as u64 + 1;
        // Densely coincident observers with all dynamic entities initially
        // nearer than static objects; distributed observers separated by cells.
        let at = if scenario.clustered {
            Vec3::default()
        } else {
            position(i * scenario.entities / scenario.players, false)
        };
        let offer = Offer {
            optional: CAP_OWNED_INPUT | CAP_LEASE_VIEW | CAP_LEASE_POSE,
            ..Offer::default()
        };
        let (endpoint, answer) = host
            .admit_framed_fixture(
                &encode_offer(offer).unwrap(),
                AccountId(id),
                ConnectionId(id),
                CharacterId(id),
                0,
                at,
            )
            .unwrap();
        assert_eq!(
            decode_accept(offer, &answer).unwrap().capabilities & offer.optional,
            offer.optional
        );
        let entity = host.spawn_fixture_dynamic(EntityKind::Npc, 0, at).unwrap();
        host.assign_fixture_owner(
            entity,
            host.world().ownership(entity).unwrap().generation,
            endpoint.session(),
            expiry,
        )
        .unwrap();
        peers.push(OwnedPeer {
            endpoint,
            entity,
            view: ClientView::default(),
            predictor: OwnedPredictor::new(entity),
            up: Link::with_max_bytes(id * 3, MAX_FRAME_BYTES + 4),
            down: Link::with_max_bytes(id * 7, MAX_LEASE_POSE_DELIVERY_BYTES + 12),
            last_resync: None,
            latest_accepted: None,
            baseline_reset_tick: None,
            reconnect_tick: None,
            suspended: false,
            suspended_state: None,
            reconnect_generation: None,
            consecutive_deferrals: 0,
            sent_deliveries: 0,
            cycle_deliveries: 0,
        });
    }
    for i in 2 * scenario.players..scenario.entities {
        let at = if scenario.clustered {
            Vec3::new(100.0, 0.0, 0.0)
        } else {
            position(i, false)
        };
        host.spawn_fixture_object(0, at).unwrap();
    }
    let mut report = OwnedImpairmentReport::default();
    assert_eq!(host.world().session_count(), scenario.players);
    assert_eq!(host.world().entities().len(), scenario.entities);
    if scenario.players > MAX_PLAYERS {
        report.visibility = Some(OwnedVisibilityReport {
            active_sessions: host.world().session_count(),
            authoritative_entities: host.world().entities().len(),
            ..OwnedVisibilityReport::default()
        });
    }
    let mut latency = VirtualLatencyHistogram::default();
    let mut timings = ElapsedSamples::new(fixed);
    let gate = match mode {
        TimingMode::Gated(gate) => Some(gate),
        _ => None,
    };
    if let Some(gate) = &gate {
        gate.ready
            .try_send(gate.world)
            .expect("bounded ready queue");
        gate.start
            .recv_timeout(Duration::from_secs(60))
            .expect("bounded scale start");
    }
    let origin = paced.then(std::time::Instant::now);
    let mut first_started = None;
    let mut last_completed = None;
    let mut schedule = flare_server::TickSchedule::default();
    let mut loop_samples = ElapsedSamples::new(fixed);
    let mut phase_samples: [_; 4] = std::array::from_fn(|_| ElapsedSamples::new(fixed));
    let mut host_phase_samples: [_; 4] = std::array::from_fn(|_| ElapsedSamples::new(fixed));
    let mut replication_phase_samples: [_; 6] = std::array::from_fn(|_| ElapsedSamples::new(fixed));
    let mut window_host = fixed.then(Box::<flare_server::soak::Histogram>::default);
    let mut window_loop = fixed.then(Box::<flare_server::soak::Histogram>::default);
    let mut window_overruns = 0;
    let mut fixed_timing = OwnedFixedTiming::default();
    let mut pacing = OwnedPacingTiming::default();
    let cycle_ticks = expiry + 16;
    let mut cycle_report = OwnedCycleReport::default();
    for tick in 1..=cycle_ticks * cycles {
        let cycle_index = (tick - 1) / cycle_ticks;
        let cycle_start = cycle_index * cycle_ticks;
        let cycle_tick = tick - cycle_start;
        let expiry = cycle_start + expiry;
        let loop_start = origin.map(|origin| {
            let wait = schedule.deadline().saturating_sub(origin.elapsed());
            if !wait.is_zero() {
                std::thread::sleep(wait);
            }
            let started = origin.elapsed();
            if gate.is_some() {
                first_started.get_or_insert(origin + started);
            }
            pacing.max_start_lag_us = pacing
                .max_start_lag_us
                .max(started.saturating_sub(schedule.deadline()).as_micros() as u64);
            started
        });
        let now = time_us(tick);
        if cycle_index > 0 && cycle_tick == 1 {
            assert_eq!(host.world().tick(), cycle_start);
            assert_eq!(host.world().entities().len(), scenario.entities);
            for peer in &peers {
                assert!(peer.predictor.position(&peer.view).is_none());
                assert_eq!(peer.predictor.pending_count(), 0);
                assert!(!peer.suspended);
                let old = host.world().ownership(peer.entity).unwrap();
                assert!(old.owner.is_none());
                report.expired_clients += 1;
                let fresh = host
                    .assign_fixture_owner(
                        peer.entity,
                        old.generation,
                        peer.endpoint.session(),
                        expiry - host.world().tick(),
                    )
                    .unwrap();
                assert!(fresh.generation > old.generation);
                assert_eq!(fresh.last_applied_input, 0);
            }
        }
        if recovery && cycle_tick == scenario.movement_ticks / 3 {
            for peer in &mut peers {
                assert!(peer.latest_accepted.is_some());
                peer.view = ClientView::default();
                assert!(peer.predictor.position(&peer.view).is_none());
                peer.baseline_reset_tick = Some(tick);
                report.baseline_resets += 1;
            }
        }
        if cycle_tick == scenario.movement_ticks / 2 {
            // Same-owner lease renewal establishes a new generation even while
            // old commands and old triplets are still queued in virtual time.
            let ttl = expiry - host.world().tick();
            for peer in &peers {
                let old = host.world().ownership(peer.entity).unwrap().generation;
                let fresh = host
                    .assign_fixture_owner(peer.entity, old, peer.endpoint.session(), ttl)
                    .unwrap();
                assert!(fresh.generation > old);
            }
        }
        let disconnect_tick = cycle_start + scenario.movement_ticks * 3 / 4;
        if recovery && tick == disconnect_tick {
            for peer in &mut peers {
                let player = host
                    .world()
                    .session(peer.endpoint.session())
                    .unwrap()
                    .entity;
                peer.suspended_state = Some((
                    player,
                    host.world().entities()[&player].position,
                    host.world().entities()[&peer.entity].position,
                ));
                host.disconnect_fixture(peer.endpoint.session()).unwrap();
                assert!(host.world().ownership(peer.entity).unwrap().owner.is_none());
                assert!(matches!(
                    peer.endpoint.try_receive_lease_delivery(),
                    Err(flare_server::framed::StreamError::Frame(FrameError::Closed))
                ));
                report.reconnect_discarded_inputs += peer.predictor.pending_count() as u64;
                peer.up.fence_pending();
                peer.down.fence_pending();
                peer.view = ClientView::default();
                peer.predictor = OwnedPredictor::new(peer.entity);
                peer.last_resync = None;
                peer.reconnect_tick = Some(tick);
                peer.suspended = true;
                peer.consecutive_deferrals = 0;
            }
        }
        if recovery && tick == disconnect_tick + 3 {
            for (i, peer) in peers.iter_mut().enumerate() {
                let id = i as u64 + 1;
                let session = peer.endpoint.session();
                let connection = ConnectionId(id + capacity.get() as u64 * (cycle_index + 1));
                let (player, player_pose, owned_pose) = peer.suspended_state.take().unwrap();
                let suspended = host.world().session(session).unwrap();
                assert!(!suspended.connected && suspended.entity == player);
                assert!(connection > suspended.connection);
                assert_eq!(host.world().entities()[&player].position, player_pose);
                assert_eq!(host.world().entities()[&peer.entity].position, owned_pose);
                let offer = Offer {
                    required: flare_protocol::negotiation::CORE_CAPABILITIES
                        | CAP_OWNED_INPUT
                        | CAP_LEASE_VIEW
                        | CAP_LEASE_POSE,
                    ..Offer::default()
                };
                let (endpoint, answer) = host
                    .resume_framed_fixture(
                        &encode_offer(offer).unwrap(),
                        session,
                        AccountId(id),
                        CharacterId(id),
                        connection,
                    )
                    .unwrap();
                assert_eq!(
                    decode_accept(offer, &answer).unwrap().capabilities & offer.required,
                    offer.required
                );
                let old = host.world().ownership(peer.entity).unwrap();
                let ttl = expiry - host.world().tick();
                let fresh = host
                    .assign_fixture_owner(peer.entity, old.generation, session, ttl)
                    .unwrap();
                assert!(fresh.generation > old.generation);
                assert_eq!(fresh.last_applied_input, 0);
                let resumed = host.world().session(session).unwrap();
                assert_eq!(endpoint.session(), session);
                assert!(
                    resumed.connected
                        && resumed.entity == player
                        && resumed.connection == connection
                );
                peer.reconnect_generation = Some(fresh.generation);
                peer.endpoint = endpoint;
                peer.suspended = false;
                report.resumed_clients += 1;
            }
        }
        for peer in &mut peers {
            if peer.suspended {
                continue;
            }
            if tick < expiry {
                let input = Input {
                    sequence: tick,
                    x: if cycle_tick <= scenario.movement_ticks {
                        if cycle_index % 2 == 0 {
                            1.0
                        } else {
                            -1.0
                        }
                    } else {
                        0.0
                    },
                    y: 0.0,
                };
                match peer.predictor.predict(&peer.view, tick, input) {
                    Ok((command, _)) => {
                        peer.up.offer(
                            now,
                            encode_record(
                                RecordKind::ClientWithOwnership,
                                &encode_owned_input(command).unwrap(),
                            )
                            .unwrap(),
                        );
                        report.peak_pending_inputs = report
                            .peak_pending_inputs
                            .max(peer.predictor.pending_count());
                    }
                    Err(OwnedPredictionError::Inactive) => {}
                    Err(error) => panic!("unexpected local prediction failure: {error:?}"),
                }
            }
            for frame in peer.up.take_due(now) {
                let progress = peer.endpoint.push_client_bytes(&frame).unwrap();
                match progress.state {
                    SubmitState::Submitted => assert_eq!(progress.consumed, frame.len()),
                    SubmitState::Backpressure => {
                        panic!("bounded original fixture unexpectedly backpressured")
                    }
                    SubmitState::NeedMore => panic!("incomplete original record"),
                }
            }
        }
        let host_started = origin.map(|origin| origin.elapsed());
        let start = timed.then(std::time::Instant::now);
        let (tr, host_phases) = if profile_host {
            let (tr, phases) = host.tick_once_profiled().unwrap();
            (tr, Some(phases))
        } else {
            (host.tick_once().unwrap(), None)
        };
        let host_completed = origin.map(|origin| origin.elapsed());
        if let Some(phases) = host_phases {
            replica_work.merge(phases.replica.work);
        }
        assert_eq!(tr.tick, tick);
        if let Some(start) = start {
            let us = start.elapsed().as_micros() as u64;
            timings.push(us);
            if let Some(h) = &mut window_host {
                h.record(Duration::from_micros(us));
            }
        }
        report.rejected_commands += tr.rejected as u64;
        report.host_backpressure += tr.backpressure as u64;
        report.snapshot_bytes += tr.snapshot_bytes as u64;
        report.lease_bytes += tr.lease_view_bytes as u64;
        report.pose_bytes += tr.lease_pose_bytes as u64;
        report.aggregate_deferrals += tr.budget_deferred as u64;
        report.keyframe_deferrals += tr.keyframe_deferred as u64;
        report.keyframe_bytes += tr.keyframe_bytes as u64;
        let payload_bytes = tr.snapshot_bytes + tr.lease_view_bytes + tr.lease_pose_bytes;
        report.peak_tick_payload_bytes = report.peak_tick_payload_bytes.max(payload_bytes);
        report.peak_tick_keyframe_bytes = report.peak_tick_keyframe_bytes.max(tr.keyframe_bytes);
        assert_eq!(
            tr.sent + tr.budget_deferred + tr.keyframe_deferred,
            peers.iter().filter(|p| !p.suspended).count()
        );
        assert_eq!(tr.backpressure, 0);
        if let Some(budget) = budget {
            assert!(
                payload_bytes <= budget.aggregate_bytes
                    && tr.keyframe_bytes <= budget.keyframe_bytes
            );
        } else {
            assert_eq!(tr.budget_deferred + tr.keyframe_deferred, 0);
        }
        let mut tick_bytes = 0;
        let mut tick_delivered = 0;
        let mut tick_deferred = 0;
        for peer in &mut peers {
            if peer.suspended {
                continue;
            }
            match peer.endpoint.try_receive_lease_delivery() {
                Ok(delivery) => {
                    let triplet = [
                        delivery.snapshot,
                        delivery.lease_view,
                        delivery.lease_pose.unwrap(),
                    ]
                    .concat();
                    tick_bytes += triplet.len();
                    tick_delivered += 1;
                    peer.sent_deliveries += 1;
                    peer.cycle_deliveries += 1;
                    peer.consecutive_deferrals = 0;
                    peer.down.offer(now, triplet);
                }
                Err(flare_server::framed::StreamError::Frame(FrameError::Empty))
                    if budget.is_some() =>
                {
                    tick_deferred += 1;
                    peer.consecutive_deferrals += 1;
                    cycle_report.max_consecutive_deferrals = cycle_report
                        .max_consecutive_deferrals
                        .max(peer.consecutive_deferrals);
                    report.max_consecutive_deferrals = report
                        .max_consecutive_deferrals
                        .max(peer.consecutive_deferrals);
                }
                Err(error) => panic!("unexpected fixture delivery {error:?}"),
            }
            for frame in peer.down.take_due(now) {
                let mut bytes = frame.as_slice();
                let snapshot =
                    decode_snapshot(&framed_payload(&mut bytes, RecordKind::Server)).unwrap();
                let leases =
                    decode_lease_view(&framed_payload(&mut bytes, RecordKind::LeaseView)).unwrap();
                let poses =
                    decode_lease_pose_view(&framed_payload(&mut bytes, RecordKind::LeasePoseView))
                        .unwrap();
                assert!(bytes.is_empty());
                assert_eq!(snapshot.tick, leases.tick);
                validate_lease_pose_pair(&leases, &poses).unwrap();
                assert!(
                    leases.entries.len() <= 1
                        && leases.entries.iter().all(|l| l.entity == peer.entity)
                );
                // Cache loss removes ClientView's own tick fence. Preserve the
                // endpoint's accepted high-water so delayed full records cannot
                // reinitialize the older presentation timeline.
                if peer
                    .latest_accepted
                    .is_some_and(|last| snapshot.tick <= last)
                {
                    report.stale += 1;
                    continue;
                }
                match peer.view.apply_status(&snapshot) {
                    ApplyStatus::Applied => {
                        if let Some(visibility) = &mut report.visibility {
                            let nodes = peer.view.entities_sorted().unwrap();
                            visibility.max_view_entities =
                                visibility.max_view_entities.max(nodes.len());
                            visibility.accepted_at_view_cap +=
                                u64::from(nodes.len() == flare_sync::MAX_VISIBLE);
                            if let Some(last) = peer.latest_accepted {
                                visibility.max_accepted_gap_ticks =
                                    visibility.max_accepted_gap_ticks.max(snapshot.tick - last);
                            }
                            let player = host
                                .world()
                                .session(peer.endpoint.session())
                                .unwrap()
                                .entity;
                            assert!(peer.view.entity(player).is_some());
                        }
                        if peer.latest_accepted.is_none() {
                            assert!(snapshot.baseline.is_none());
                            report.max_initial_view_ticks = report.max_initial_view_ticks.max(tick);
                        }
                        peer.latest_accepted = Some(snapshot.tick);
                        if let Some(reset) = peer.baseline_reset_tick.take() {
                            assert!(snapshot.baseline.is_none());
                            report.baseline_recovered += 1;
                            cycle_report.baseline_recovered += 1;
                            report.max_baseline_recovery_ticks =
                                report.max_baseline_recovery_ticks.max(tick - reset);
                        }
                        if let Some(reconnect) = peer.reconnect_tick.take() {
                            assert!(snapshot.baseline.is_none());
                            assert_eq!(leases.entries.len(), 1);
                            assert_eq!(
                                Some(leases.entries[0].generation),
                                peer.reconnect_generation.take()
                            );
                            report.reconnect_ready += 1;
                            cycle_report.reconnect_ready += 1;
                            report.max_reconnect_ticks =
                                report.max_reconnect_ticks.max(tick - reconnect);
                        }
                        report.applied += 1;
                        latency.record(snapshot.tick, tick);
                        match peer.predictor.observe(&peer.view, &leases, &poses).unwrap() {
                            OwnedCorrection::Initialized => report.initialized += 1,
                            OwnedCorrection::Replaced { discarded } => {
                                report.replaced += 1;
                                report.discarded_inputs += discarded as u64;
                            }
                            OwnedCorrection::Retired { discarded } => {
                                report.retired += 1;
                                report.discarded_inputs += discarded as u64;
                            }
                            OwnedCorrection::Reconciled(c) => {
                                report.corrected += u64::from(c.distance > 0.0);
                                report.replayed_inputs += c.replayed as u64;
                                report.discarded_inputs += c.discarded as u64;
                            }
                        }
                        peer.up
                            .offer(now, owned_control(Command::Acknowledge(snapshot.tick)));
                    }
                    ApplyStatus::Stale => report.stale += 1,
                    ApplyStatus::MissingBaseline => {
                        report.missing_baseline += 1;
                        if peer.last_resync.is_none_or(|last| tick - last >= 8) {
                            report.resync_requests += 1;
                            peer.last_resync = Some(tick);
                            peer.up.offer(now, owned_control(Command::Resync));
                        }
                    }
                    ApplyStatus::InvalidSnapshot => panic!("invalid original snapshot"),
                }
            }
        }
        assert_eq!(
            tick_bytes,
            tr.snapshot_bytes + tr.lease_view_bytes + tr.lease_pose_bytes + 12 * tr.sent
        );
        assert_eq!(tick_delivered, tr.sent);
        assert_eq!(tick_deferred, tr.budget_deferred + tr.keyframe_deferred);
        cycle_report.deliveries += tr.sent as u64;
        cycle_report.aggregate_deferrals += tr.budget_deferred as u64;
        cycle_report.keyframe_deferrals += tr.keyframe_deferred as u64;
        if cycle_tick == settle_end {
            if let Some(visibility) = &mut report.visibility {
                assert_eq!(host.world().session_count(), scenario.players);
                for peer in &peers {
                    let visible = peer
                        .view
                        .entities_sorted()
                        .unwrap()
                        .iter()
                        .filter(|e| e.kind == EntityKind::Player)
                        .count();
                    visibility.settled_views += 1;
                    visibility.min_settled_visible_players = Some(
                        visibility
                            .min_settled_visible_players
                            .map_or(visible, |old| old.min(visible)),
                    );
                    visibility.max_settled_visible_players =
                        visibility.max_settled_visible_players.max(visible);
                    visibility.settled_all_players_visible +=
                        usize::from(visible == scenario.players);
                    visibility.max_settled_view_age_ticks = visibility
                        .max_settled_view_age_ticks
                        .max(tick - peer.latest_accepted.unwrap());
                }
            }
            cycle_report.converged_clients = peers
                .iter()
                .filter(|p| {
                    p.predictor.position(&p.view)
                        == Some(host.world().entities()[&p.entity].position)
                })
                .count();
            report.converged_clients += cycle_report.converged_clients;
        }
        if cycles > 1 && cycle_tick == cycle_ticks {
            cycle_report.end_tick = tick;
            cycle_report.min_client_deliveries =
                peers.iter().map(|p| p.cycle_deliveries).min().unwrap();
            cycle_report.max_client_deliveries =
                peers.iter().map(|p| p.cycle_deliveries).max().unwrap();
            cycle_report.expired_clients = peers
                .iter()
                .filter(|p| {
                    p.predictor.position(&p.view).is_none()
                        && p.predictor.pending_count() == 0
                        && host.world().ownership(p.entity).unwrap().owner.is_none()
                })
                .count();
            assert_eq!(cycle_report.converged_clients, scenario.players);
            assert_eq!(cycle_report.expired_clients, scenario.players);
            assert_eq!(cycle_report.baseline_recovered, scenario.players);
            assert_eq!(cycle_report.reconnect_ready, scenario.players);
            assert!(cycle_report.min_client_deliveries > 0);
            assert_eq!(
                cycle_report.deliveries,
                peers.iter().map(|p| p.cycle_deliveries).sum::<u64>()
            );
            assert_eq!(
                cycle_report.deliveries
                    + cycle_report.aggregate_deferrals
                    + cycle_report.keyframe_deferrals,
                scenario.players as u64 * (cycle_ticks - 3)
            );
            report
                .retained_cycles
                .push(std::mem::take(&mut cycle_report));
            for peer in &mut peers {
                peer.cycle_deliveries = 0;
            }
        }
        if let (Some(origin), Some(started)) = (origin, loop_start) {
            let completed = origin.elapsed();
            if gate.is_some() {
                last_completed = Some(origin + completed);
            }
            let loop_us = completed.saturating_sub(started).as_micros() as u64;
            loop_samples.push(loop_us);
            if let Some(h) = &mut window_loop {
                h.record(Duration::from_micros(loop_us));
            }
            let host_started = host_started.unwrap();
            let host_completed = host_completed.unwrap();
            let phases = [
                started.saturating_sub(schedule.deadline()),
                host_started.saturating_sub(started),
                host_completed.saturating_sub(host_started),
                completed.saturating_sub(host_completed),
            ];
            let phase_us = phases.map(|d| d.as_micros() as u64);
            let host_phase_us = host_phases
                .map(|host_phases| {
                    [
                        host_phases.commands,
                        host_phases.simulation,
                        host_phases.spatial_index,
                        host_phases.replication,
                    ]
                    .map(|d| d.as_micros() as u64)
                })
                .unwrap_or_default();
            let replication_phase_us = host_phases.map(replication_phase_us).unwrap_or_default();
            for i in 0..4 {
                phase_samples[i].push(phase_us[i]);
                if profile_host {
                    host_phase_samples[i].push(host_phase_us[i]);
                }
            }
            for (samples, value) in replication_phase_samples
                .iter_mut()
                .zip(replication_phase_us)
            {
                if profile_host {
                    samples.push(value);
                }
            }
            let (_, excess) = schedule.complete(completed);
            pacing.deadline_overruns += u64::from(!excess.is_zero());
            window_overruns += u64::from(!excess.is_zero());
            if !excess.is_zero() {
                pacing.dominant_overrun_counts[dominant_phase(phases)] += 1;
                let excess_us = excess.as_micros() as u64;
                if pacing.worst_deadline.is_none() || excess_us > pacing.max_deadline_excess_us {
                    pacing.worst_deadline = Some(OwnedDeadlineSample {
                        tick,
                        excess_us,
                        phase_us,
                        host_phase_us,
                        replication_phase_us,
                        deliveries: tr.sent,
                        aggregate_deferrals: tr.budget_deferred,
                        keyframe_deferrals: tr.keyframe_deferred,
                        payload_bytes,
                        keyframe_bytes: tr.keyframe_bytes,
                        replica_work: host_phases.map(|p| p.replica.work),
                    });
                }
            }
            pacing.max_deadline_excess_us =
                pacing.max_deadline_excess_us.max(excess.as_micros() as u64);
            pacing.elapsed_us = completed.as_micros() as u64;
        }
        if fixed && cycle_tick == cycle_ticks {
            let host = window_host.as_mut().unwrap();
            let fixture_loop = window_loop.as_mut().unwrap();
            let window = OwnedCycleTiming {
                end_tick: tick,
                host: histogram_summary(host),
                fixture_loop: histogram_summary(fixture_loop),
                deadline_overruns: window_overruns,
            };
            fixed_timing.completed_windows += 1;
            fixed_timing.first_window.get_or_insert(window);
            if fixed_timing.worst_window.is_none_or(|old| {
                (window.fixture_loop.max_us, window.host.max_us)
                    > (old.fixture_loop.max_us, old.host.max_us)
            }) {
                fixed_timing.worst_window = Some(window);
            }
            fixed_timing.last_window = Some(window);
            **host = flare_server::soak::Histogram::default();
            **fixture_loop = flare_server::soak::Histogram::default();
            window_overruns = 0;
        }
    }
    for peer in &peers {
        report.upstream.merge(peer.up.stats);
        report.downstream.merge(peer.down.stats);
        if peer.predictor.position(&peer.view).is_none()
            && peer.predictor.pending_count() == 0
            && host.world().ownership(peer.entity).unwrap().owner.is_none()
        {
            report.expired_clients += 1;
        }
    }
    report.stale_epoch_records_fenced = report.upstream.fenced + report.downstream.fenced;
    report.min_client_deliveries = peers.iter().map(|p| p.sent_deliveries).min().unwrap();
    report.max_client_deliveries = peers.iter().map(|p| p.sent_deliveries).max().unwrap();
    report.latency_p50_us = latency.percentile(50);
    report.latency_p95_us = latency.percentile(95);
    report.latency_p99_us = latency.percentile(99);
    report.latency_max_us = latency.percentile(100);
    timings.finish();
    loop_samples.finish();
    pacing.samples = loop_samples.count();
    pacing.loop_p50_us = loop_samples.percentile(50);
    pacing.loop_p95_us = loop_samples.percentile(95);
    pacing.loop_p99_us = loop_samples.percentile(99);
    pacing.loop_max_us = loop_samples.max();
    for i in 0..4 {
        phase_samples[i].finish();
        host_phase_samples[i].finish();
        pacing.phase_p99_us[i] = phase_samples[i].percentile(99);
        pacing.host_phase_p99_us[i] = host_phase_samples[i].percentile(99);
    }
    for (p99, samples) in pacing
        .replication_phase_p99_us
        .iter_mut()
        .zip(&mut replication_phase_samples)
    {
        samples.finish();
        *p99 = samples.percentile(99);
    }
    if fixed {
        fixed_timing.host = timings.summary();
        fixed_timing.fixture_loop = loop_samples.summary();
        fixed_timing.phases = phase_samples.map(|s| s.summary());
        fixed_timing.host_phases = host_phase_samples.map(|s| s.summary());
        fixed_timing.replication_phases = replication_phase_samples.map(|s| s.summary());
    }
    let timing = OwnedTickTiming {
        p50_us: timings.percentile(50),
        p95_us: timings.percentile(95),
        p99_us: timings.percentile(99),
        max_us: timings.max(),
        pacing: paced.then_some(pacing),
        fixed: fixed.then_some(fixed_timing),
        replica_work: profile_host.then_some(replica_work),
    };
    if let Some(gate) = gate {
        let ElapsedSamples::Fixed(host) = timings else {
            unreachable!("gated fixed timing")
        };
        let ElapsedSamples::Fixed(fixture_loop) = loop_samples else {
            unreachable!("gated fixed timing")
        };
        assert!(
            gate.observed
                .try_send(ScaleObservation {
                    first: first_started.unwrap(),
                    last: last_completed.unwrap(),
                    host,
                    fixture_loop
                })
                .is_ok(),
            "bounded observation queue"
        );
    }
    (report, timing)
}

/// Runs a finite, deterministic original local scenario. A single virtual tick is the delivery polling boundary.
pub fn run(scenario: Scenario) -> ImpairmentReport {
    run_inner(scenario, false, ClockPolicy::default())
}

/// Like the impairment fixture, but also predict each input locally. During settle
/// continue sending neutral sequenced commands, so a lost final motion input is superseded.
pub fn run_prediction(scenario: Scenario) -> ImpairmentReport {
    run_prediction_with_clock(scenario, ClockPolicy::default())
}

pub fn run_prediction_with_clock(scenario: Scenario, policy: ClockPolicy) -> ImpairmentReport {
    run_inner(scenario, true, policy)
}

fn run_inner(scenario: Scenario, predict: bool, clock_policy: ClockPolicy) -> ImpairmentReport {
    assert!((1..=MAX_PLAYERS).contains(&scenario.players));
    assert!((scenario.players..=MAX_ENTITIES).contains(&scenario.entities));
    assert!(scenario.movement_ticks <= 3_600 && (60..=600).contains(&scenario.settle_ticks));
    let mut host = scenario
        .policy
        .map_or_else(Host::default, Host::with_replication_policy);
    let mut peers = Vec::with_capacity(scenario.players);
    for i in 0..scenario.players {
        let id = i as u64 + 1;
        let at = if scenario.clustered {
            i
        } else {
            i * scenario.entities / scenario.players
        };
        let endpoint = host
            .admit_fixture(
                AccountId(id),
                ConnectionId(id),
                CharacterId(id),
                0,
                position(at, scenario.clustered),
            )
            .unwrap();
        let own = host.world().session(endpoint.session()).unwrap().entity;
        let prediction = if predict {
            Some(
                SmoothedPredictor::new(
                    host.world().entities()[&own],
                    0,
                    0,
                    SmoothingPolicy::default(),
                )
                .unwrap(),
            )
        } else {
            None
        };
        peers.push(Peer {
            endpoint,
            up: Link::new(id * 3),
            down: Link::new(id * 7),
            view: ClientView::default(),
            last_resync: None,
            latest_tick: None,
            own,
            prediction,
            remote_scene: predict.then(|| AdaptiveRemoteScene::new(own, clock_policy)),
            last_remote_time: None,
        });
    }
    for i in scenario.players..scenario.entities {
        host.spawn_fixture_object(0, position(i, scenario.clustered))
            .unwrap();
    }
    let mut report = ImpairmentReport::default();
    let mut latency = Vec::new();
    let mut freshness = Vec::new();
    let mut remote_lag = Vec::new();
    let end_tick = scenario.movement_ticks + scenario.settle_ticks;
    for tick in 1..=end_tick {
        let now = time_us(tick);
        for peer in &mut peers {
            if let Some(predictor) = &mut peer.prediction {
                predictor.advance_frame(Duration::from_micros(now - time_us(tick - 1)));
            }
            if tick <= scenario.movement_ticks || predict {
                let input = Input {
                    sequence: tick,
                    x: if tick <= scenario.movement_ticks {
                        1.0
                    } else {
                        0.0
                    },
                    y: 0.0,
                };
                if let Some(predictor) = &mut peer.prediction {
                    predictor.predict(input).unwrap();
                    report.peak_pending_inputs =
                        report.peak_pending_inputs.max(predictor.pending_count());
                }
                peer.up
                    .offer(now, encode_client(Command::Input(input)).unwrap());
            }
            for frame in peer.up.take_due(now) {
                match peer.endpoint.try_submit_frame(&frame) {
                    Ok(()) => {}
                    Err(FrameError::Backpressure) => report.ingress_backpressure += 1,
                    Err(error) => panic!("fixture has invalid endpoint: {error:?}"),
                }
            }
        }
        let tick_report = host.tick_once().unwrap();
        report.rejected_commands += tick_report.rejected as u64;
        report.host_backpressure += tick_report.backpressure as u64;
        assert_eq!(tick_report.sent, peers.len());
        for peer in &mut peers {
            peer.down
                .offer(now, peer.endpoint.try_receive_frame().unwrap());
            for frame in peer.down.take_due(now) {
                let snapshot = decode_snapshot(&frame).unwrap();
                if let Some(policy) = scenario.policy {
                    if snapshot.baseline.is_some() {
                        assert!(frame.len() <= policy.delta_bytes());
                    } else {
                        assert!(frame.len() <= flare_sync::MAX_FULL_FRAME_BYTES);
                    }
                }
                match peer.view.apply_status(&snapshot) {
                    ApplyStatus::Applied => {
                        report.applied += 1;
                        latency.push(now - time_us(snapshot.tick));
                        peer.latest_tick = Some(snapshot.tick);
                        if let Some(predictor) = &mut peer.prediction {
                            let own = *peer.view.entity(peer.own).unwrap();
                            let correction = predictor
                                .reconcile(own, snapshot.tick, snapshot.last_input)
                                .unwrap();
                            let mm = (correction.prediction.distance * 1_000.0).round() as u64;
                            if mm > 0 {
                                report.prediction_corrections += 1;
                            }
                            report.max_correction_mm = report.max_correction_mm.max(mm);
                            match correction.mode {
                                CorrectionMode::Unchanged => {}
                                CorrectionMode::Blended => report.blended_corrections += 1,
                                _ => report.snapped_corrections += 1,
                            }
                            report.max_visual_jump_mm = report
                                .max_visual_jump_mm
                                .max((correction.visual_jump * 1_000.0).round() as u64);
                            report.peak_render_residual_mm = report
                                .peak_render_residual_mm
                                .max((predictor.residual_distance() * 1_000.0).round() as u64);
                        }
                        if let Some(scene) = &mut peer.remote_scene {
                            scene.sync(&peer.view, Duration::from_micros(now)).unwrap();
                            report.peak_remote_tracks =
                                report.peak_remote_tracks.max(scene.track_count());
                        }
                        peer.up.offer(
                            now,
                            encode_client(Command::Acknowledge(snapshot.tick)).unwrap(),
                        );
                    }
                    ApplyStatus::Stale => report.stale += 1,
                    ApplyStatus::MissingBaseline => {
                        report.missing_baseline += 1;
                        if peer.last_resync.is_none_or(|last| tick - last >= 8) {
                            report.resync_requests += 1;
                            peer.last_resync = Some(tick);
                            peer.up.offer(now, encode_client(Command::Resync).unwrap());
                        }
                    }
                    ApplyStatus::InvalidSnapshot => panic!("invalid fixture snapshot"),
                }
            }
            if let Some(latest) = peer.latest_tick {
                freshness.push(now - time_us(latest));
                if let Some(scene) = &mut peer.remote_scene {
                    let stamp = scene.advance(Duration::from_micros(now)).unwrap();
                    assert!(
                        stamp.tick() < latest || (stamp.tick() == latest && stamp.subtick() == 0)
                    );
                    if let Some(previous) = peer.last_remote_time {
                        assert!(stamp >= previous);
                        if stamp == previous {
                            report.remote_hold_samples += 1;
                        }
                    }
                    peer.last_remote_time = Some(stamp);
                    report.remote_clock_samples += 1;
                    if stamp.tick() == latest {
                        report.remote_latest_samples += 1;
                    }
                    report.remote_peak_delay_ticks = report
                        .remote_peak_delay_ticks
                        .max(scene.clock().delay_ticks());
                    remote_lag.push(
                        (latest - stamp.tick()) * 1000 - u64::from(stamp.subtick() / 1_000_000),
                    );
                    if let Some(id) = peer
                        .view
                        .entities_sorted()
                        .unwrap()
                        .iter()
                        .map(|entity| entity.id)
                        .find(|id| *id != peer.own)
                    {
                        let position = scene.sample(id).unwrap().expect("visible remote track");
                        assert!([position.x, position.y, position.z]
                            .iter()
                            .all(|v| v.is_finite()));
                        report.remote_sampled_positions += 1;
                    }
                }
            } else {
                report.no_view_samples += 1;
            }
        }
    }
    let index = SpatialIndex::build(host.world());
    for peer in &peers {
        report.upstream.merge(peer.up.stats);
        report.downstream.merge(peer.down.stats);
        let own = peer.own;
        if let Some(predictor) = &peer.prediction {
            if predictor.predicted_position() == host.world().entities()[&own].position {
                report.predicted_converged_clients += 1;
            }
            if predictor.render_position() == host.world().entities()[&own].position {
                report.displayed_converged_clients += 1;
            }
        }
        if let Some(scene) = &peer.remote_scene {
            report.remote_reanchors += scene.clock().reanchors();
        }
        let expected = ClientReplica::default()
            .snapshot(&index, peer.endpoint.session())
            .unwrap();
        // A settled view must include all currently relevant entry-radius entities;
        // previously visible entities may legitimately persist in the hysteresis band.
        if peer.view.entities_sorted().is_some_and(|state| {
            peer.view.entity(own).is_some()
                && expected
                    .upserts
                    .iter()
                    .all(|entity| peer.view.entity(entity.id) == Some(entity))
                && state
                    .iter()
                    .all(|entity| host.world().entities().get(&entity.id) == Some(entity))
        }) {
            report.converged_clients += 1;
        }
    }
    latency.sort_unstable();
    report.latency_p50_us = percentile(&latency, 50);
    report.latency_p95_us = percentile(&latency, 95);
    report.latency_p99_us = percentile(&latency, 99);
    report.latency_max_us = latency.last().copied().unwrap_or(0);
    freshness.sort_unstable();
    report.freshness_p50_us = percentile(&freshness, 50);
    report.freshness_p95_us = percentile(&freshness, 95);
    report.freshness_p99_us = percentile(&freshness, 99);
    report.freshness_max_us = freshness.last().copied().unwrap_or(0);
    remote_lag.sort_unstable();
    report.remote_lag_p50_milliticks = percentile(&remote_lag, 50);
    report.remote_lag_p95_milliticks = percentile(&remote_lag, 95);
    report.remote_lag_p99_milliticks = percentile(&remote_lag, 99);
    host.shutdown();
    report
}

#[cfg(test)]
mod pacing_tests {
    use super::*;

    #[test]
    fn pooled_histogram_matches_reference_with_overflow() {
        use flare_server::soak::Histogram;
        let mut a = Histogram::default();
        let mut b = Histogram::default();
        let mut reference = Histogram::default();
        for us in [0, 100, 101, 100_001] {
            let d = Duration::from_micros(us);
            a.record(d);
            reference.record(d);
        }
        for us in [200, 300, 150_000] {
            let d = Duration::from_micros(us);
            b.record(d);
            reference.record(d);
        }
        a.merge(&b);
        assert_eq!(a.count(), reference.count());
        assert_eq!(a.overflow(), reference.overflow());
        assert_eq!(a.max(), reference.max());
        for p in 1..=100 {
            assert_eq!(a.percentile(p), reference.percentile(p));
        }
    }

    #[test]
    fn fixed_elapsed_percentiles_report_overflow_and_upper_bounds() {
        use flare_server::soak::Bound;
        let mut h = ElapsedSamples::new(true);
        for us in [0, 1, 101, 100_000, 100_001, 150_000] {
            h.push(us);
        }
        h.finish();
        let s = h.summary();
        assert_eq!(s.samples, 6);
        assert_eq!(s.overflow, 2);
        assert_eq!(s.p50, Some(Bound::AtMost(Duration::from_micros(200))));
        assert_eq!(s.p95, Some(Bound::Above(Duration::from_millis(100))));
        assert_eq!(s.p99, Some(Bound::Above(Duration::from_millis(100))));
        assert_eq!(h.percentile(95), 150_000);
        assert_eq!(h.max(), 150_000);
    }

    #[test]
    fn virtual_latency_histogram_matches_exact_sorted_samples() {
        let mut h = VirtualLatencyHistogram::default();
        assert_eq!(h.percentile(50), 0);
        assert_eq!(h.percentile(100), 0);
        let mut reference = Vec::new();
        for sent in 1..=31 {
            for gap in 0..=MAX_VIRTUAL_LATENCY_TICKS as u64 {
                for _ in 0..=gap % 3 {
                    h.record(sent, sent + gap);
                    reference.push(time_us(sent + gap) - time_us(sent));
                }
            }
        }
        reference.sort_unstable();
        assert_eq!(h.count, reference.len() as u64);
        for p in 1..=100 {
            assert_eq!(h.percentile(p as u8), percentile(&reference, p));
        }
        assert_eq!(h.percentile(100), 266_667);
    }

    #[test]
    fn overrun_attribution_selects_largest_phase_with_stable_ties() {
        for expected in 0..4 {
            let mut phases = [Duration::from_micros(1); 4];
            phases[expected] = Duration::from_micros(10);
            assert_eq!(dominant_phase(phases), expected);
        }
        assert_eq!(dominant_phase([Duration::from_micros(1); 4]), 0);
    }

    #[test]
    fn replication_attribution_preserves_phase_order_and_residual() {
        let phases = flare_server::TickPhases {
            replication: Duration::from_micros(21),
            replica: flare_sync::ReplicaPhases {
                relevance: Duration::from_micros(1),
                staging: Duration::from_micros(2),
                selection: Duration::from_micros(3),
                frame: Duration::from_micros(4),
                ..Default::default()
            },
            enqueue: Duration::from_micros(5),
            ..Default::default()
        };
        assert_eq!(replication_phase_us(phases), [1, 2, 3, 4, 5, 6]);
    }
}
