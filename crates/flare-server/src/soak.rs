//! Fixed-memory timing summaries for an owned local synthetic soak.
use crate::{TickPhases, TickTiming};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

pub const BUCKET_WIDTH_NS: u128 = 100_000;
pub const LAST_FINITE_BUCKET: usize = 1_000;
const OVERFLOW: usize = LAST_FINITE_BUCKET + 1;

/// Bounded local clock correlation, not a transcript or network timestamp.
pub const TICK_START_RING_SLOTS: usize = 256;

#[derive(Default)]
struct TickStartSlot {
    tick: AtomicU64,
    nanos: AtomicU64,
}

struct TickStartShared {
    origin: Instant,
    slots: [TickStartSlot; TICK_START_RING_SLOTS],
}

/// Single-writer, single-run token. Only the paced host can publish starts.
pub struct TickStartRecorder(Arc<TickStartShared>);

/// Read-only correlation handle; each lookup either matches the exact tick
/// or reports missing. It never waits or retries on a concurrent overwrite.
pub struct TickStartReader(Arc<TickStartShared>);

pub fn tick_start_clock() -> (TickStartRecorder, TickStartReader) {
    let shared = Arc::new(TickStartShared {
        origin: Instant::now(),
        slots: std::array::from_fn(|_| TickStartSlot::default()),
    });
    (
        TickStartRecorder(Arc::clone(&shared)),
        TickStartReader(shared),
    )
}

fn tick_slot(tick: u64) -> usize {
    (tick % TICK_START_RING_SLOTS as u64) as usize
}

impl TickStartRecorder {
    pub(crate) fn record(&mut self, tick: u64, started: Instant) {
        debug_assert!(tick != 0);
        let slot = &self.0.slots[tick_slot(tick)];
        // Invalidate before replacing the timestamp. Sequentially consistent
        // atomics make the two tag checks a coherent, non-retrying read. The
        // writer is not cloneable and a host consumes it for exactly one run,
        // so an old tick tag cannot be reused (no ABA).
        slot.tick.store(0, Ordering::SeqCst);
        let Some(nanos) = started
            .checked_duration_since(self.0.origin)
            .and_then(|elapsed| u64::try_from(elapsed.as_nanos()).ok())
        else {
            return;
        };
        slot.nanos.store(nanos, Ordering::SeqCst);
        slot.tick.store(tick, Ordering::SeqCst);
    }
}

impl TickStartReader {
    pub fn latency(&self, tick: u64, applied_at: Instant) -> Option<Duration> {
        if tick == 0 {
            return None;
        }
        let slot = &self.0.slots[tick_slot(tick)];
        if slot.tick.load(Ordering::SeqCst) != tick {
            return None;
        }
        let started = Duration::from_nanos(slot.nanos.load(Ordering::SeqCst));
        if slot.tick.load(Ordering::SeqCst) != tick {
            return None;
        }
        applied_at
            .checked_duration_since(self.0.origin)?
            .checked_sub(started)
    }
}

/// Fixed-memory local delay histogram with explicit coverage. A sample whose
/// exact start was overwritten or unavailable is never treated as zero delay.
#[derive(Debug, Default)]
pub struct ViewLatencySummary {
    pub latency: Histogram,
    pub unmatched: u64,
}

impl ViewLatencySummary {
    pub fn record(&mut self, reader: &TickStartReader, tick: u64, applied_at: Instant) {
        match reader.latency(tick, applied_at) {
            Some(delay) => self.latency.record(delay),
            None => self.unmatched = self.unmatched.saturating_add(1),
        }
    }
}

#[cfg(test)]
mod view_clock_tests {
    use super::*;

    #[test]
    fn clock_reports_exact_timestamps_and_overwrite_as_missing() {
        let (mut writer, reader) = tick_start_clock();
        let origin = writer.0.origin;
        assert_eq!(reader.latency(0, origin), None);
        assert_eq!(reader.latency(1, origin), None);
        let start = origin + Duration::from_millis(1);
        writer.record(1, start);
        assert_eq!(reader.latency(1, start), Some(Duration::ZERO));
        assert_eq!(reader.latency(1, origin), None);
        let mut summary = ViewLatencySummary::default();
        summary.record(&reader, 1, start + Duration::from_micros(123));
        writer.record(
            1 + TICK_START_RING_SLOTS as u64,
            start + Duration::from_millis(2),
        );
        summary.record(&reader, 1, start + Duration::from_millis(3));
        summary.record(
            &reader,
            1 + TICK_START_RING_SLOTS as u64,
            start + Duration::from_millis(4),
        );
        assert_eq!(summary.unmatched, 1);
        assert_eq!(summary.latency.count(), 2);
        assert_eq!(summary.latency.max(), Some(Duration::from_millis(2)));
        assert_eq!(
            summary.latency.percentile(50),
            Some(Bound::AtMost(Duration::from_micros(200)))
        );
    }

    #[test]
    fn concurrent_wrap_never_mixes_tick_and_timestamp() {
        let (mut writer, reader) = tick_start_clock();
        let origin = writer.0.origin;
        // Establish an exact initial match before starting concurrent overwrites.
        writer.record(1, origin + Duration::from_nanos(1));
        assert_eq!(
            reader.latency(1, origin + Duration::from_nanos(2)),
            Some(Duration::from_nanos(1))
        );
        std::thread::scope(|scope| {
            scope.spawn(move || {
                for tick in 2..=50_000 {
                    writer.record(tick, origin + Duration::from_nanos(tick));
                }
            });
            for tick in 1..=50_000 {
                if let Some(delay) = reader.latency(tick, origin + Duration::from_nanos(50_001)) {
                    assert_eq!(delay, Duration::from_nanos(50_001 - tick));
                }
            }
        });
        assert_eq!(
            reader.latency(50_000, origin + Duration::from_nanos(50_001)),
            Some(Duration::from_nanos(1))
        );
        assert_eq!(
            reader.latency(1, origin + Duration::from_nanos(50_001)),
            None
        );
    }
}

/// Pure clock for an owned synthetic load producer. At most one fresh input
/// sequence per poll, with explicit skipped slots instead of catch-up bursts.
#[derive(Debug)]
pub struct FixtureInputClock {
    limit: u64,
    last: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DueInput {
    pub sequence: u64,
    pub coalesced: u64,
}

/// Original synthetic motion, independent of snapshot delivery. Reverse the
/// horizontal axis every 30 sequence slots in the optional soak workload.
/// Missed or superseded inputs may cause drift; this is not a position clamp.
pub fn fixture_movement(sequence: u64, oscillating: bool) -> flare_core::Input {
    let reverse = oscillating && (sequence.saturating_sub(1) / 30) % 2 == 1;
    flare_core::Input {
        sequence,
        x: if reverse { -1.0 } else { 1.0 },
        y: 0.0,
    }
}

impl FixtureInputClock {
    pub fn new(limit: u64) -> Option<Self> {
        (1..=crate::MAX_SOAK_TICKS)
            .contains(&limit)
            .then_some(Self { limit, last: 0 })
    }

    pub fn poll(&mut self, elapsed: Duration) -> Option<DueInput> {
        let sequence = (1 + elapsed.as_nanos() * u128::from(flare_core::TICK_HZ) / 1_000_000_000)
            .min(u128::from(self.limit)) as u64;
        if sequence <= self.last {
            return None;
        }
        let coalesced = sequence - self.last - 1;
        self.last = sequence;
        Some(DueInput {
            sequence,
            coalesced,
        })
    }

    pub fn remaining(&self) -> u64 {
        self.limit - self.last
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    AtMost(Duration),
    Above(Duration),
}

#[derive(Debug)]
pub struct Histogram {
    buckets: [u64; OVERFLOW + 1],
    count: u64,
    max: Duration,
}

impl Default for Histogram {
    fn default() -> Self {
        Self {
            buckets: [0; OVERFLOW + 1],
            count: 0,
            max: Duration::ZERO,
        }
    }
}

impl Histogram {
    /// Pool independent fixed histograms without averaging percentiles.
    pub fn merge(&mut self, other: &Self) {
        let count = self
            .count
            .checked_add(other.count)
            .expect("histogram count overflow");
        for (bucket, additional) in self.buckets.iter_mut().zip(&other.buckets) {
            *bucket += additional;
        }
        self.count = count;
        self.max = self.max.max(other.max);
    }

    pub fn record(&mut self, value: Duration) {
        if self.count == u64::MAX {
            return;
        }
        let bucket = value
            .as_nanos()
            .div_ceil(BUCKET_WIDTH_NS)
            .min(OVERFLOW as u128) as usize;
        self.buckets[bucket] += 1;
        self.count += 1;
        self.max = self.max.max(value);
    }
    pub fn count(&self) -> u64 {
        self.count
    }
    pub fn max(&self) -> Option<Duration> {
        (self.count != 0).then_some(self.max)
    }
    pub fn overflow(&self) -> u64 {
        self.buckets[OVERFLOW]
    }
    /// Nearest rank, rounded UP to the finite bucket bound; overflow is explicit.
    pub fn percentile(&self, percent: u8) -> Option<Bound> {
        if self.count == 0 || !(1..=100).contains(&percent) {
            return None;
        }
        let rank = (u128::from(self.count) * u128::from(percent)).div_ceil(100) as u64;
        let mut cumulative = 0;
        for (bucket, count) in self.buckets.iter().enumerate() {
            cumulative += count;
            if cumulative >= rank {
                let bound = Duration::from_nanos(
                    (bucket.min(LAST_FINITE_BUCKET) as u128 * BUCKET_WIDTH_NS) as u64,
                );
                return Some(if bucket == OVERFLOW {
                    Bound::Above(bound)
                } else {
                    Bound::AtMost(bound)
                });
            }
        }
        unreachable!("count is sum of buckets")
    }
}

#[derive(Debug, Default)]
pub struct TimingSummary {
    pub work: Histogram,
    pub start_lateness: Histogram,
    pub deadlines: DeadlineSummary,
}

impl TimingSummary {
    pub fn record(&mut self, timing: TickTiming) {
        self.work.record(timing.work);
        self.start_lateness.record(timing.start_lateness);
        self.deadlines.record(timing);
    }
}

pub const DEADLINE_SAMPLE_LIMIT: usize = 8;

/// Observable timing relationships only, not OS scheduling or CPU attribution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeadlineClass {
    WorkOverBudget,
    LateStartExhaustedBudget,
    Both,
    Combined,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeadlineMiss {
    pub tick: u64,
    pub work: Duration,
    pub start_lateness: Duration,
    pub budget: Duration,
    pub excess: Duration,
    pub class: DeadlineClass,
}

/// Fixed-memory deadline evidence for misses only. Retain the largest exact
/// completion excesses independently of the largest observed work samples.
#[derive(Debug, Default)]
pub struct DeadlineSummary {
    pub excess: Box<Histogram>,
    pub work_over_budget: u64,
    pub late_start_exhausted: u64,
    pub both: u64,
    pub combined: u64,
    worst: [Option<DeadlineMiss>; DEADLINE_SAMPLE_LIMIT],
}

impl DeadlineSummary {
    pub fn record(&mut self, timing: TickTiming) {
        debug_assert_eq!(timing.overrun, !timing.deadline_excess.is_zero());
        if timing.deadline_excess.is_zero() {
            return;
        }
        let (class, count) = match (
            timing.work > timing.deadline_budget,
            timing.start_lateness >= timing.deadline_budget,
        ) {
            (true, false) => (DeadlineClass::WorkOverBudget, &mut self.work_over_budget),
            (false, true) => (
                DeadlineClass::LateStartExhaustedBudget,
                &mut self.late_start_exhausted,
            ),
            (true, true) => (DeadlineClass::Both, &mut self.both),
            (false, false) => (DeadlineClass::Combined, &mut self.combined),
        };
        *count = count.saturating_add(1);
        self.excess.record(timing.deadline_excess);
        let sample = DeadlineMiss {
            tick: timing.tick,
            work: timing.work,
            start_lateness: timing.start_lateness,
            budget: timing.deadline_budget,
            excess: timing.deadline_excess,
            class,
        };
        if let Some(index) = self.worst.iter().position(|entry| {
            entry.is_none_or(|old| {
                sample.excess > old.excess
                    || (sample.excess == old.excess && sample.tick < old.tick)
            })
        }) {
            self.worst
                .copy_within(index..DEADLINE_SAMPLE_LIMIT - 1, index + 1);
            self.worst[index] = Some(sample);
        }
    }

    /// Descending exact excess, then ascending tick.
    pub fn worst(&self) -> impl Iterator<Item = &DeadlineMiss> {
        self.worst.iter().flatten()
    }
}

pub const SLOW_TICK_LIMIT: usize = 8;
pub const TICK_WORK_TARGET: Duration = Duration::from_millis(25);
pub const WORK_WINDOW_TICKS: u64 = 300;

/// One non-overlapping sample window. The percentile bound is approximate;
/// the strict 25 ms nearest-rank decision is exact from the threshold count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkWindow {
    pub first_tick: u64,
    pub last_tick: u64,
    pub ticks: u64,
    pub p99: Bound,
    pub max: Duration,
    pub target_misses: u64,
    pub overruns: u64,
}

impl WorkWindow {
    pub fn p99_target_met(self) -> bool {
        self.ticks > 0 && self.target_misses <= self.ticks / 100
    }
}

/// Keep just the active histogram and first/last/worst complete windows.
/// An incomplete tail never counts as a complete window.
#[derive(Debug, Default)]
pub struct WorkWindows {
    active: Box<Histogram>,
    first_tick: u64,
    last_tick: u64,
    target_misses: u64,
    overruns: u64,
    pub completed: u64,
    pub failed: u64,
    pub first: Option<WorkWindow>,
    pub last: Option<WorkWindow>,
    pub worst: Option<WorkWindow>,
}

impl WorkWindows {
    fn record(&mut self, timing: TickTiming) {
        if self.active.count() == 0 {
            self.first_tick = timing.tick;
        }
        self.last_tick = timing.tick;
        self.active.record(timing.work);
        self.target_misses += u64::from(timing.work >= TICK_WORK_TARGET);
        self.overruns += u64::from(timing.overrun);
        if self.active.count() == WORK_WINDOW_TICKS {
            let window = self.partial().expect("complete window");
            self.completed += 1;
            self.failed += u64::from(!window.p99_target_met());
            self.first.get_or_insert(window);
            self.last = Some(window);
            // Overflow is strictly worse than any finite bound; ties retain
            // the earliest observed window, rather than implying exact ranks.
            let rank = |window: WorkWindow| match window.p99 {
                Bound::AtMost(d) => (false, d),
                Bound::Above(d) => (true, d),
            };
            if self.worst.is_none_or(|old| rank(window) > rank(old)) {
                self.worst = Some(window);
            }
            *self.active = Histogram::default();
            self.target_misses = 0;
            self.overruns = 0;
        }
    }

    pub fn partial(&self) -> Option<WorkWindow> {
        Some(WorkWindow {
            first_tick: self.first_tick,
            last_tick: self.last_tick,
            ticks: self.active.count(),
            p99: self.active.percentile(99)?,
            max: self.active.max()?,
            target_misses: self.target_misses,
            overruns: self.overruns,
        })
    }
}

/// The largest observed tick work samples, not a transcript or CPU attribution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlowTick {
    pub tick: u64,
    pub work: Duration,
    pub start_lateness: Duration,
    pub overrun: bool,
    pub phases: TickPhases,
    pub unattributed: Duration,
}

/// Fixed number of histograms and slowest samples, independent of run duration.
#[derive(Debug, Default)]
pub struct PhaseTimingSummary {
    pub timing: TimingSummary,
    pub commands: Histogram,
    pub simulation: Histogram,
    pub spatial_index: Histogram,
    pub replication: Histogram,
    pub replication_relevance: Histogram,
    pub replication_staging: Histogram,
    pub replication_selection: Histogram,
    pub replication_frame: Histogram,
    pub replication_enqueue: Histogram,
    pub replication_other: Histogram,
    pub unattributed: Histogram,
    pub target_misses: u64,
    pub overruns: u64,
    pub work_windows: WorkWindows,
    slowest: [Option<SlowTick>; SLOW_TICK_LIMIT],
}

impl PhaseTimingSummary {
    pub fn record(&mut self, timing: TickTiming, phases: TickPhases) {
        let measured = phases
            .commands
            .saturating_add(phases.simulation)
            .saturating_add(phases.spatial_index)
            .saturating_add(phases.replication);
        let unattributed = timing.work.saturating_sub(measured);
        self.timing.record(timing);
        self.work_windows.record(timing);
        self.commands.record(phases.commands);
        self.simulation.record(phases.simulation);
        self.spatial_index.record(phases.spatial_index);
        self.replication.record(phases.replication);
        self.replication_relevance.record(phases.replica.relevance);
        self.replication_staging.record(phases.replica.staging);
        self.replication_selection.record(phases.replica.selection);
        self.replication_frame.record(phases.replica.frame);
        self.replication_enqueue.record(phases.enqueue);
        self.replication_other.record(phases.replication_other());
        self.unattributed.record(unattributed);
        if timing.work >= TICK_WORK_TARGET {
            self.target_misses = self.target_misses.saturating_add(1);
        }
        if timing.overrun {
            self.overruns = self.overruns.saturating_add(1);
        }
        let sample = SlowTick {
            tick: timing.tick,
            work: timing.work,
            start_lateness: timing.start_lateness,
            overrun: timing.overrun,
            phases,
            unattributed,
        };
        if let Some(index) = self.slowest.iter().position(|entry| {
            entry.is_none_or(|old| {
                sample.work > old.work || (sample.work == old.work && sample.tick < old.tick)
            })
        }) {
            self.slowest
                .copy_within(index..SLOW_TICK_LIMIT - 1, index + 1);
            self.slowest[index] = Some(sample);
        }
    }

    /// Sorted by descending work, then ascending tick; no allocation.
    pub fn slowest(&self) -> impl Iterator<Item = &SlowTick> {
        self.slowest.iter().flatten()
    }
}

/// Process-wide sampled resident memory, not allocator or per-resource memory.
/// Fixed-space observation only: the sampler retains no process transcript.
pub const RSS_SAMPLE_INTERVAL: Duration = Duration::from_secs(1);
pub const RSS_WINDOW: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RssSample {
    pub elapsed: Duration,
    pub kib: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RssWindow {
    pub index: u64,
    pub samples: u64,
    pub first: RssSample,
    pub last: RssSample,
    pub min_kib: u64,
    pub max_kib: u64,
}

impl RssWindow {
    fn new(index: u64, sample: RssSample) -> Self {
        Self {
            index,
            samples: 1,
            first: sample,
            last: sample,
            min_kib: sample.kib,
            max_kib: sample.kib,
        }
    }

    fn record(&mut self, sample: RssSample) {
        self.samples = self.samples.saturating_add(1);
        self.last = sample;
        self.min_kib = self.min_kib.min(sample.kib);
        self.max_kib = self.max_kib.max(sample.kib);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RssSummary {
    pub samples: u64,
    pub unavailable: u64,
    pub first: Option<RssSample>,
    pub last: Option<RssSample>,
    pub min_kib: Option<u64>,
    pub max_kib: Option<u64>,
    /// First and most recent *observed* 10-second windows, possibly partial.
    pub first_window: Option<RssWindow>,
    pub last_window: Option<RssWindow>,
    /// Most recent observed window whose time boundary has been crossed by
    /// a later sample attempt, including a failed read. Not a claim of full
    /// sample coverage within that window.
    pub last_closed_window: Option<RssWindow>,
}

impl RssSummary {
    fn record(&mut self, elapsed: Duration, kib: Option<u64>) {
        let index = elapsed.as_secs() / RSS_WINDOW.as_secs();
        if let Some(window) = self.last_window.filter(|window| window.index < index) {
            self.last_closed_window = Some(window);
        }
        let Some(kib) = kib else {
            self.unavailable = self.unavailable.saturating_add(1);
            return;
        };
        let sample = RssSample { elapsed, kib };
        self.samples = self.samples.saturating_add(1);
        self.first.get_or_insert(sample);
        self.last = Some(sample);
        self.min_kib = Some(self.min_kib.map_or(kib, |value| value.min(kib)));
        self.max_kib = Some(self.max_kib.map_or(kib, |value| value.max(kib)));
        let window = self
            .last_window
            .get_or_insert_with(|| RssWindow::new(index, sample));
        // The first sample has already been counted by `new`.
        if self.samples > 1 {
            if window.index == index {
                window.record(sample);
            } else {
                *window = RssWindow::new(index, sample);
            }
        }
        if self.first_window.is_none_or(|first| first.index == index) {
            self.first_window = Some(*window);
        }
    }
}

/// Layout selection for finite owned local summary fixtures only. A single
/// layout can run in its own process without allocator carryover from the other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SoakLayout {
    #[default]
    Both,
    Distributed,
    Clustered,
}

impl SoakLayout {
    pub fn clustered_flags(self) -> &'static [bool] {
        match self {
            Self::Both => &[false, true],
            Self::Distributed => &[false],
            Self::Clustered => &[true],
        }
    }
}

/// Trailing options following --summary or --phases. No arbitrary paths,
/// duplicate options or unknown values are admitted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SoakOptions {
    pub memory: bool,
    pub layout: SoakLayout,
}

impl SoakOptions {
    pub fn parse(args: impl IntoIterator<Item = std::ffi::OsString>) -> Result<Self, &'static str> {
        let mut options = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--memory") if !options.memory => options.memory = true,
                Some("--layout") if options.layout == SoakLayout::Both => {
                    options.layout = match args.next().as_deref().and_then(|value| value.to_str()) {
                        Some("distributed") => SoakLayout::Distributed,
                        Some("clustered") => SoakLayout::Clustered,
                        _ => return Err("layout must be distributed or clustered"),
                    };
                }
                _ => return Err("duplicate or unknown summary option"),
            }
        }
        Ok(options)
    }
}

/// Explicit opt-in local sampling worker. Reads only this process's Linux
/// procfs status, never a caller-selected PID/path. No work on tick thread.
pub struct ProcessMemorySampler {
    stop: std::sync::mpsc::SyncSender<()>,
    worker: std::thread::JoinHandle<RssSummary>,
}

impl ProcessMemorySampler {
    /// Unsupported platforms report `None`, rather than a synthetic zero.
    pub fn start() -> Option<Self> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let (stop, receiver) = std::sync::mpsc::sync_channel(0);
        let origin = Instant::now();
        let worker = std::thread::spawn(move || {
            let mut summary = RssSummary::default();
            // Observe initial setup and then one sample per interval; no catch-up
            // or backlog if the worker is delayed by scheduling.
            loop {
                let elapsed = origin.elapsed();
                summary.record(elapsed, read_process_rss());
                match receiver.recv_timeout(RSS_SAMPLE_INTERVAL) {
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                    _ => return summary,
                }
            }
        });
        Some(Self { stop, worker })
    }

    /// Finish outside the measured tick loop; no fabricated final sample.
    pub fn finish(self) -> std::thread::Result<RssSummary> {
        drop(self.stop);
        self.worker.join()
    }
}

#[cfg(target_os = "linux")]
fn read_process_rss() -> Option<u64> {
    use std::io::Read;
    let mut status = String::new();
    std::fs::File::open("/proc/self/status")
        .ok()?
        .take(16 * 1024)
        .read_to_string(&mut status)
        .ok()?;
    parse_proc_rss(&status)
}

#[cfg(not(target_os = "linux"))]
fn read_process_rss() -> Option<u64> {
    None
}

#[cfg(any(test, target_os = "linux"))]
fn parse_proc_rss(status: &str) -> Option<u64> {
    let mut lines = status
        .lines()
        .filter_map(|line| line.strip_prefix("VmRSS:"));
    let mut fields = lines.next()?.split_ascii_whitespace();
    let kib = fields.next()?.parse::<u64>().ok()?;
    if fields.next()? != "kB" || fields.next().is_some() || lines.next().is_some() {
        return None;
    }
    Some(kib)
}

#[cfg(test)]
mod memory_tests {
    use super::*;

    #[test]
    fn proc_status_parser_requires_one_valid_resident_kib_field() {
        assert_eq!(
            parse_proc_rss("Name:\tfixture\nVmHWM:\t9000 kB\nVmRSS:\t1234 kB\n"),
            Some(1234)
        );
        for invalid in [
            "VmHWM: 42 kB",
            "VmRSS: 4 MB",
            "VmRSS: -1 kB",
            "VmRSS: 1 kB extra",
            "VmRSS: 1 kB\nVmRSS: 2 kB",
            "VmRSS: 18446744073709551616 kB",
        ] {
            assert_eq!(parse_proc_rss(invalid), None);
        }
    }

    #[test]
    fn fixed_memory_summary_preserves_observed_windows_and_missing_coverage() {
        let mut summary = RssSummary::default();
        summary.record(Duration::ZERO, None);
        assert_eq!(summary.samples, 0);
        assert_eq!(summary.min_kib, None);
        assert_eq!(summary.last_closed_window, None);
        for (second, kib) in [
            (1, 100),
            (5, 120),
            (9, 90),
            (11, 130),
            (12, 125),
            (35, 115),
            (37, 140),
        ] {
            summary.record(Duration::from_secs(second), Some(kib));
        }
        summary.record(Duration::from_secs(40), None);
        assert_eq!((summary.samples, summary.unavailable), (7, 2));
        assert_eq!((summary.min_kib, summary.max_kib), (Some(90), Some(140)));
        assert_eq!(summary.first.unwrap().kib, 100);
        assert_eq!(summary.last.unwrap().elapsed, Duration::from_secs(37));
        let first = summary.first_window.unwrap();
        let last = summary.last_window.unwrap();
        assert_eq!(
            (first.index, first.samples, first.min_kib, first.max_kib),
            (0, 3, 90, 120)
        );
        assert_eq!(
            (last.index, last.samples, last.min_kib, last.max_kib),
            (3, 2, 115, 140)
        );
        assert_eq!(summary.last_closed_window, Some(last));
        assert!(std::mem::size_of::<RssSummary>() < 512);
    }

    #[test]
    fn terminal_partial_window_does_not_replace_closed_rss_evidence() {
        let mut summary = RssSummary::default();
        for second in 0..20 {
            summary.record(Duration::from_secs(second), Some(100 + second));
        }
        // The latest window is only one sample, but the prior observed
        // closed window remains available, with no fabricated coverage.
        summary.record(Duration::from_secs(20), Some(120));
        let closed = summary.last_closed_window.unwrap();
        assert_eq!(
            (closed.index, closed.samples, closed.min_kib, closed.max_kib),
            (1, 10, 110, 119)
        );
        assert_eq!(summary.last_window.unwrap().samples, 1);
        summary.record(Duration::from_secs(40), None);
        assert_eq!(summary.last_closed_window.unwrap().index, 2);
        assert_eq!(summary.last_closed_window.unwrap().samples, 1);
        assert_eq!(summary.unavailable, 1);
        assert_eq!(summary.last_window.unwrap().index, 2);
    }

    #[test]
    fn summary_options_select_exact_layouts_and_reject_ambiguous_values() {
        let parse =
            |values: &[&str]| SoakOptions::parse(values.iter().map(std::ffi::OsString::from));
        assert_eq!(parse(&[]).unwrap().layout.clustered_flags(), &[false, true]);
        assert_eq!(
            parse(&["--memory"]).unwrap(),
            SoakOptions {
                memory: true,
                layout: SoakLayout::Both
            }
        );
        assert_eq!(
            parse(&["--layout", "distributed"]).unwrap(),
            SoakOptions {
                memory: false,
                layout: SoakLayout::Distributed,
            }
        );
        for (args, layout, flags) in [
            (
                ["--memory", "--layout", "distributed"],
                SoakLayout::Distributed,
                &[false][..],
            ),
            (
                ["--layout", "clustered", "--memory"],
                SoakLayout::Clustered,
                &[true][..],
            ),
        ] {
            let options = parse(&args).unwrap();
            assert_eq!(
                options,
                SoakOptions {
                    memory: true,
                    layout
                }
            );
            assert_eq!(options.layout.clustered_flags(), flags);
        }
        for invalid in [
            &["--layout"][..],
            &["--layout", "both"],
            &["--layout", "external"],
            &["--memory", "--memory"],
            &["--layout", "distributed", "--layout", "clustered"],
            &["--unknown"],
        ] {
            assert!(parse(invalid).is_err());
        }
    }

    #[test]
    fn process_sampler_joins_on_disconnect_or_reports_unsupported() {
        #[cfg(target_os = "linux")]
        {
            let sampler = ProcessMemorySampler::start().expect("Linux sampler starts");
            let summary = sampler.finish().unwrap();
            assert!(summary.samples + summary.unavailable >= 1);
        }
        #[cfg(not(target_os = "linux"))]
        assert!(ProcessMemorySampler::start().is_none());
    }
}
