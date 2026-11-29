//! Fixed-memory timing summaries for an owned local synthetic soak.
use crate::{TickPhases, TickTiming};
use std::time::Duration;

pub const BUCKET_WIDTH_NS: u128 = 100_000;
pub const LAST_FINITE_BUCKET: usize = 1_000;
const OVERFLOW: usize = LAST_FINITE_BUCKET + 1;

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
        self.timing.work.record(timing.work);
        self.work_windows.record(timing);
        self.timing.start_lateness.record(timing.start_lateness);
        self.commands.record(phases.commands);
        self.simulation.record(phases.simulation);
        self.spatial_index.record(phases.spatial_index);
        self.replication.record(phases.replication);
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
