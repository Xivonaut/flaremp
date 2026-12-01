//! Adaptive, monotonic render clock for accepted original local snapshots.
//! Never influences authoritative simulation or extrapolates remote data.
use crate::{InterpolationError, RemoteScene};
use flare_core::{EntityId, Vec3, TICK_HZ};
use flare_sync::ClientView;
use std::{collections::VecDeque, time::Duration};

const SCALE: u128 = 1_000_000_000;
pub const MAX_CLOCK_DELAY_TICKS: u8 = 8;
pub const MAX_CLOCK_JITTER_SAMPLES: usize = 16;
pub const MAX_CLOCK_BACKLOG_TICKS: u64 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockError {
    InvalidPolicy,
    NoSnapshot,
    StaleTick,
    StaleTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockPolicy {
    minimum_delay: u8,
    maximum_delay: u8,
}
impl ClockPolicy {
    pub fn new(minimum_delay: u8, maximum_delay: u8) -> Result<Self, ClockError> {
        if minimum_delay == 0
            || minimum_delay > maximum_delay
            || maximum_delay > MAX_CLOCK_DELAY_TICKS
        {
            return Err(ClockError::InvalidPolicy);
        }
        Ok(Self {
            minimum_delay,
            maximum_delay,
        })
    }
    pub fn minimum_delay(self) -> u8 {
        self.minimum_delay
    }
    pub fn maximum_delay(self) -> u8 {
        self.maximum_delay
    }
}
impl Default for ClockPolicy {
    fn default() -> Self {
        Self {
            minimum_delay: 2,
            maximum_delay: MAX_CLOCK_DELAY_TICKS,
        }
    }
}

/// Exact fixed-point timeline (one billion subticks per server tick).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PresentationTime {
    tick: u64,
    subtick: u32,
}
impl PresentationTime {
    fn from_units(units: u128) -> Self {
        Self {
            tick: (units / SCALE) as u64,
            subtick: (units % SCALE) as u32,
        }
    }
    pub fn tick(self) -> u64 {
        self.tick
    }
    pub fn subtick(self) -> u32 {
        self.subtick
    }
    pub fn fraction(self) -> f32 {
        // Conversion to f32 can round a nearly complete tick to 1.0.
        ((f64::from(self.subtick) / SCALE as f64) as f32).min(f32::from_bits(1.0f32.to_bits() - 1))
    }
}

#[derive(Clone, Copy)]
struct Anchor {
    tick: u64,
    arrival: Duration,
    updated: Duration,
    cursor: u128,
}

pub struct PresentationClock {
    policy: ClockPolicy,
    delay: u8,
    jitter: VecDeque<u8>,
    anchor: Option<Anchor>,
    reanchors: u64,
}
fn tick_units(tick: u64) -> u128 {
    u128::from(tick) * SCALE
}
fn elapsed_units(elapsed: Duration) -> u128 {
    elapsed.as_nanos() * u128::from(TICK_HZ)
}

impl PresentationClock {
    pub fn new(policy: ClockPolicy) -> Self {
        Self {
            policy,
            delay: policy.minimum_delay,
            jitter: VecDeque::with_capacity(MAX_CLOCK_JITTER_SAMPLES),
            anchor: None,
            reanchors: 0,
        }
    }
    pub fn delay_ticks(&self) -> u8 {
        self.delay
    }
    pub fn jitter_samples(&self) -> usize {
        self.jitter.len()
    }
    pub fn reanchors(&self) -> u64 {
        self.reanchors
    }
    pub fn latest_tick(&self) -> Option<u64> {
        self.anchor.map(|a| a.tick)
    }
    pub fn current(&self) -> Option<PresentationTime> {
        self.anchor.map(|a| PresentationTime::from_units(a.cursor))
    }

    fn validate_observation(&self, tick: u64, arrival: Duration) -> Result<(), ClockError> {
        if let Some(anchor) = self.anchor {
            if tick <= anchor.tick {
                return Err(ClockError::StaleTick);
            }
            if arrival < anchor.updated {
                return Err(ClockError::StaleTime);
            }
        }
        Ok(())
    }

    fn target(&self, anchor: Anchor, now: Duration) -> u128 {
        // Only estimate a display target behind the last accepted source tick.
        // The upper clamp means an outage holds instead of extrapolating.
        let latest = tick_units(anchor.tick);
        (latest + elapsed_units(now - anchor.arrival))
            .saturating_sub(u128::from(self.delay) * SCALE)
            .min(latest)
    }

    pub fn observe(
        &mut self,
        tick: u64,
        arrival: Duration,
    ) -> Result<PresentationTime, ClockError> {
        self.validate_observation(tick, arrival)?;
        if let Some(previous) = self.anchor {
            self.advance(arrival)?;
            let source_gap = tick_units(tick - previous.tick);
            let arrival_gap = elapsed_units(arrival - previous.arrival);
            // Round to nearest tick so normal sub-tick timestamp quantization
            // does not inflate the delay even on perfectly paced input.
            let deviation = (source_gap.abs_diff(arrival_gap) + SCALE / 2) / SCALE;
            let excess = deviation.min(u128::from(
                self.policy.maximum_delay - self.policy.minimum_delay,
            )) as u8;
            if self.jitter.len() == MAX_CLOCK_JITTER_SAMPLES {
                self.jitter.pop_front();
            }
            self.jitter.push_back(excess);
            self.delay = self.policy.minimum_delay + self.jitter.iter().copied().max().unwrap_or(0);
            let cursor = self.anchor.expect("advance retained anchor").cursor;
            let mut next = Anchor {
                tick,
                arrival,
                updated: arrival,
                cursor,
            };
            let target = self.target(next, arrival);
            // A long discontinuity may have expired the old sample history.
            // Explicit forward-only reanchor; never rewind during delay increases.
            if target.saturating_sub(cursor) > tick_units(MAX_CLOCK_BACKLOG_TICKS) {
                next.cursor = target;
                self.reanchors = self.reanchors.saturating_add(1);
            }
            self.anchor = Some(next);
        } else {
            self.anchor = Some(Anchor {
                tick,
                arrival,
                updated: arrival,
                cursor: tick_units(tick).saturating_sub(u128::from(self.delay) * SCALE),
            });
        }
        Ok(self.current().expect("observed sample"))
    }

    /// Advance on an absolute caller-provided monotonic clock. Slow down/hold when
    /// delay grows, catch up at at most 125% nominal rate when it shrinks.
    pub fn advance(&mut self, now: Duration) -> Result<PresentationTime, ClockError> {
        let mut anchor = self.anchor.ok_or(ClockError::NoSnapshot)?;
        if now < anchor.updated {
            return Err(ClockError::StaleTime);
        }
        let max_step = elapsed_units(now - anchor.updated) * 5 / 4;
        anchor.cursor = anchor
            .cursor
            .max(self.target(anchor, now).min(anchor.cursor + max_step));
        anchor.updated = now;
        self.anchor = Some(anchor);
        Ok(PresentationTime::from_units(anchor.cursor))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemotePresentationError {
    Clock(ClockError),
    Scene(InterpolationError),
}
impl From<ClockError> for RemotePresentationError {
    fn from(error: ClockError) -> Self {
        Self::Clock(error)
    }
}
impl From<InterpolationError> for RemotePresentationError {
    fn from(error: InterpolationError) -> Self {
        Self::Scene(error)
    }
}

/// Synchronize only already reconstructed accepted views. Own position is excluded by RemoteScene.
pub struct AdaptiveRemoteScene {
    clock: PresentationClock,
    scene: RemoteScene,
}
impl AdaptiveRemoteScene {
    pub fn new(own: EntityId, policy: ClockPolicy) -> Self {
        Self {
            clock: PresentationClock::new(policy),
            scene: RemoteScene::new(own),
        }
    }
    pub fn clock(&self) -> &PresentationClock {
        &self.clock
    }
    pub fn track_count(&self) -> usize {
        self.scene.track_count()
    }
    pub fn sync(
        &mut self,
        view: &ClientView,
        arrival: Duration,
    ) -> Result<PresentationTime, RemotePresentationError> {
        let tick = view.latest_tick().ok_or(InterpolationError::NoView)?;
        self.clock.validate_observation(tick, arrival)?;
        self.scene.sync(view)?;
        Ok(self.clock.observe(tick, arrival)?)
    }
    pub fn advance(&mut self, now: Duration) -> Result<PresentationTime, ClockError> {
        self.clock.advance(now)
    }
    pub fn sample(&self, id: EntityId) -> Result<Option<Vec3>, RemotePresentationError> {
        let stamp = self.clock.current().ok_or(ClockError::NoSnapshot)?;
        self.scene
            .track(id)
            .map(|track| track.sample_at(stamp.tick(), stamp.fraction()))
            .transpose()
            .map_err(Into::into)
    }
}
