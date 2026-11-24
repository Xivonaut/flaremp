//! Bounded, presentation-only diagnostic observations for an owned local fixture.
use crate::entity_stream::{FrameReport, StreamStats};
use crate::{AdaptiveRemoteScene, CorrectionMode, SmoothedCorrection, SmoothedPredictor};
use flare_sync::ApplyStatus;
use std::time::Duration;

pub const WINDOW: usize = 120;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Percentiles {
    pub samples: usize,
    pub p50: Duration,
    pub p95: Duration,
    pub p99: Duration,
    pub max: Duration,
}

struct Window {
    values: [Duration; WINDOW],
    next: usize,
    len: usize,
}
impl Default for Window {
    fn default() -> Self {
        Self {
            values: [Duration::ZERO; WINDOW],
            next: 0,
            len: 0,
        }
    }
}
impl Window {
    fn push(&mut self, value: Duration) {
        self.values[self.next] = value;
        self.next = (self.next + 1) % WINDOW;
        self.len = (self.len + 1).min(WINDOW);
    }
    fn summarize(&self) -> Option<Percentiles> {
        if self.len == 0 {
            return None;
        }
        let mut sorted = self.values;
        let samples = &mut sorted[..self.len];
        samples.sort_unstable();
        let rank = |p: usize| samples[(p * samples.len()).div_ceil(100) - 1];
        Some(Percentiles {
            samples: self.len,
            p50: rank(50),
            p95: rank(95),
            p99: rank(99),
            max: samples[self.len - 1],
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnapshotCounters {
    pub applied: u64,
    pub stale: u64,
    pub missing_baseline: u64,
    pub invalid: u64,
    /// Caller-observed encoded application bytes, not transport or wire bytes.
    pub encoded_bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CorrectionCounters {
    pub blended: u64,
    pub snapped: u64,
    pub unchanged: u64,
    pub max_distance: f32,
    pub max_visual_jump: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PresentationGauges {
    pub pending_inputs: usize,
    pub residual_distance: f32,
    pub remote_tracks: usize,
    pub remote_delay_ticks: u8,
    pub stream: StreamStats,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiagnosticReport {
    pub frame_interval: Option<Percentiles>,
    pub frame_work: Option<Percentiles>,
    pub snapshots: SnapshotCounters,
    pub corrections: CorrectionCounters,
    pub last_accepted_tick: Option<u64>,
    /// Time since local acceptance; not RTT or server-to-client latency.
    pub snapshot_age: Option<Duration>,
    pub presentation: Option<PresentationGauges>,
    pub slot_backpressure_frames: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticError {
    ClockReversed,
    NonIncreasingFrame,
    NonIncreasingAcceptedTick,
    InvalidCorrection,
}

/// One instance per connection epoch. Reset by replacing the value on reconnect.
/// No retained payloads, entity IDs, network access, logging or dynamic allocation.
#[derive(Default)]
pub struct Diagnostics {
    last_event: Duration,
    last_frame: Option<Duration>,
    last_accepted: Option<(u64, Duration)>,
    interval: Window,
    work: Window,
    snapshots: SnapshotCounters,
    corrections: CorrectionCounters,
    presentation: Option<PresentationGauges>,
    slot_backpressure_frames: u64,
}

impl Diagnostics {
    fn time(&self, now: Duration) -> Result<(), DiagnosticError> {
        if now < self.last_event {
            Err(DiagnosticError::ClockReversed)
        } else {
            Ok(())
        }
    }

    /// Record the actual result of applying a snapshot, once per received frame.
    pub fn snapshot(
        &mut self,
        now: Duration,
        tick: u64,
        encoded_bytes: u64,
        status: ApplyStatus,
    ) -> Result<(), DiagnosticError> {
        self.time(now)?;
        if status == ApplyStatus::Applied
            && self
                .last_accepted
                .is_some_and(|(previous, _)| tick <= previous)
        {
            return Err(DiagnosticError::NonIncreasingAcceptedTick);
        }
        let count = match status {
            ApplyStatus::Applied => {
                self.last_accepted = Some((tick, now));
                &mut self.snapshots.applied
            }
            ApplyStatus::Stale => &mut self.snapshots.stale,
            ApplyStatus::MissingBaseline => &mut self.snapshots.missing_baseline,
            ApplyStatus::InvalidSnapshot => &mut self.snapshots.invalid,
        };
        *count = count.saturating_add(1);
        self.snapshots.encoded_bytes = self.snapshots.encoded_bytes.saturating_add(encoded_bytes);
        self.last_event = now;
        Ok(())
    }

    pub fn correction(&mut self, value: SmoothedCorrection) -> Result<(), DiagnosticError> {
        if !value.prediction.distance.is_finite()
            || value.prediction.distance < 0.0
            || !value.visual_jump.is_finite()
            || value.visual_jump < 0.0
        {
            return Err(DiagnosticError::InvalidCorrection);
        }
        let count = match value.mode {
            CorrectionMode::Unchanged => &mut self.corrections.unchanged,
            CorrectionMode::Blended => &mut self.corrections.blended,
            _ => &mut self.corrections.snapped,
        };
        *count = count.saturating_add(1);
        self.corrections.max_distance =
            self.corrections.max_distance.max(value.prediction.distance);
        self.corrections.max_visual_jump = self.corrections.max_visual_jump.max(value.visual_jump);
        Ok(())
    }

    /// Capture cheap gauges from existing presentation results. `work` is measured
    /// by the local caller and need not include renderer work.
    pub fn frame(
        &mut self,
        now: Duration,
        work: Duration,
        predictor: &SmoothedPredictor,
        scene: &AdaptiveRemoteScene,
        stream: &FrameReport,
    ) -> Result<(), DiagnosticError> {
        self.time(now)?;
        if let Some(previous) = self.last_frame {
            if now <= previous {
                return Err(DiagnosticError::NonIncreasingFrame);
            }
            self.interval.push(now - previous);
        }
        self.work.push(work);
        self.presentation = Some(PresentationGauges {
            pending_inputs: predictor.pending_count(),
            residual_distance: predictor.residual_distance(),
            remote_tracks: scene.track_count(),
            remote_delay_ticks: scene.clock().delay_ticks(),
            stream: stream.stats,
        });
        if stream.slot_backpressure {
            self.slot_backpressure_frames = self.slot_backpressure_frames.saturating_add(1);
        }
        self.last_frame = Some(now);
        self.last_event = now;
        Ok(())
    }

    /// Compute nearest-rank percentiles on demand; do not call this every render frame.
    pub fn report(&self, now: Duration) -> Result<DiagnosticReport, DiagnosticError> {
        self.time(now)?;
        Ok(DiagnosticReport {
            frame_interval: self.interval.summarize(),
            frame_work: self.work.summarize(),
            snapshots: self.snapshots,
            corrections: self.corrections,
            last_accepted_tick: self.last_accepted.map(|(tick, _)| tick),
            snapshot_age: self.last_accepted.map(|(_, at)| now - at),
            presentation: self.presentation,
            slot_backpressure_frames: self.slot_backpressure_frames,
        })
    }
}
