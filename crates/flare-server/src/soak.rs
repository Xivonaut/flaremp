//! Fixed-memory timing summaries for an owned local synthetic soak.
use std::time::Duration;

pub const BUCKET_WIDTH_NS: u128 = 100_000;
pub const LAST_FINITE_BUCKET: usize = 1_000;
const OVERFLOW: usize = LAST_FINITE_BUCKET + 1;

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
