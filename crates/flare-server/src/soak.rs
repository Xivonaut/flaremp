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
