//! Local render-only reconciliation offset. Never changes the prediction base or wire input.
use crate::{
    Correction, PredictionError, Predictor, RemoteScene, ResumeError, ResumedPresentation,
};
use flare_core::{Entity, EntityId, Input, Vec3, WORLD_LIMIT};
use flare_sync::{ClientView, Snapshot};
use std::time::Duration;

pub const MAX_SMOOTH_DURATION: Duration = Duration::from_millis(500);
pub const MAX_SMOOTH_DISTANCE: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmoothingPolicyError {
    InvalidDuration,
    InvalidDistance,
}

/// Bounded local display policy in original synthetic position units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmoothingPolicy {
    duration: Duration,
    distance: f32,
}
impl SmoothingPolicy {
    pub fn new(duration: Duration, distance: f32) -> Result<Self, SmoothingPolicyError> {
        if duration < Duration::from_millis(1) || duration > MAX_SMOOTH_DURATION {
            return Err(SmoothingPolicyError::InvalidDuration);
        }
        if !distance.is_finite() || distance <= 0.0 || distance > MAX_SMOOTH_DISTANCE {
            return Err(SmoothingPolicyError::InvalidDistance);
        }
        Ok(Self { duration, distance })
    }
    pub fn duration(self) -> Duration {
        self.duration
    }
    pub fn max_distance(self) -> f32 {
        self.distance
    }
}
impl Default for SmoothingPolicy {
    fn default() -> Self {
        Self {
            duration: Duration::from_millis(120),
            distance: 2.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorrectionMode {
    Unchanged,
    Blended,
    SnapDimension,
    SnapDistance,
    SnapResidual,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmoothedCorrection {
    pub prediction: Correction,
    pub mode: CorrectionMode,
    /// Instantaneous display-space change caused by reconciliation, excluding input motion.
    pub visual_jump: f32,
}

pub struct SmoothedPredictor {
    predictor: Predictor,
    policy: SmoothingPolicy,
    initial_offset: Vec3,
    elapsed: Duration,
}

impl SmoothedPredictor {
    pub fn new(
        entity: Entity,
        tick: u64,
        acknowledged: u64,
        policy: SmoothingPolicy,
    ) -> Result<Self, PredictionError> {
        Ok(Self::from_predictor(
            Predictor::new(entity, tick, acknowledged)?,
            policy,
        ))
    }
    /// Starts with no display error (including after full-snapshot reconnect).
    pub fn from_predictor(predictor: Predictor, policy: SmoothingPolicy) -> Self {
        Self {
            predictor,
            policy,
            initial_offset: Vec3::default(),
            elapsed: policy.duration,
        }
    }
    pub fn predicted_position(&self) -> Vec3 {
        self.predictor.position()
    }
    pub fn pending_count(&self) -> usize {
        self.predictor.pending_count()
    }
    pub fn acknowledged_sequence(&self) -> u64 {
        self.predictor.acknowledged_sequence()
    }

    pub fn render_position(&self) -> Vec3 {
        let position = self.predicted_position();
        if self.elapsed >= self.policy.duration {
            return position;
        }
        let remaining =
            (1.0 - self.elapsed.as_secs_f64() / self.policy.duration.as_secs_f64()) as f32;
        Vec3::new(
            (position.x + self.initial_offset.x * remaining).clamp(-WORLD_LIMIT, WORLD_LIMIT),
            (position.y + self.initial_offset.y * remaining).clamp(-WORLD_LIMIT, WORLD_LIMIT),
            (position.z + self.initial_offset.z * remaining).clamp(-WORLD_LIMIT, WORLD_LIMIT),
        )
    }
    pub fn residual_distance(&self) -> f32 {
        self.render_position()
            .distance_squared(self.predicted_position())
            .sqrt()
    }

    /// Caller-provided render elapsed time; independent of tick frequency and wall clock.
    /// Compute from original offset and total elapsed rather than multiplying per frame.
    pub fn advance_frame(&mut self, delta: Duration) -> Vec3 {
        self.elapsed = self.elapsed.saturating_add(delta).min(self.policy.duration);
        if self.elapsed == self.policy.duration {
            self.initial_offset = Vec3::default();
        }
        self.render_position()
    }

    /// Advance the ordinary prediction immediately; existing display offset only follows it.
    pub fn predict(&mut self, input: Input) -> Result<Vec3, PredictionError> {
        self.predictor.predict(input)
    }

    fn clear(&mut self) {
        self.initial_offset = Vec3::default();
        self.elapsed = self.policy.duration;
    }

    pub fn reconcile(
        &mut self,
        entity: Entity,
        tick: u64,
        acknowledged: u64,
    ) -> Result<SmoothedCorrection, PredictionError> {
        let before = self.render_position();
        // All validation and replay stay in Predictor. A rejected snapshot leaves
        // both prediction and the current visual blend untouched.
        let prediction = self.predictor.reconcile(entity, tick, acknowledged)?;
        let after = self.predicted_position();
        let mode = if prediction.dimension_changed {
            self.clear();
            CorrectionMode::SnapDimension
        } else if prediction.distance > self.policy.distance {
            self.clear();
            CorrectionMode::SnapDistance
        } else if prediction.distance == 0.0 {
            // Unchanged ACKs must never reset an in-flight blend's deadline.
            CorrectionMode::Unchanged
        } else if before.distance_squared(after).sqrt() > self.policy.distance {
            self.clear();
            CorrectionMode::SnapResidual
        } else {
            self.initial_offset =
                Vec3::new(before.x - after.x, before.y - after.y, before.z - after.z);
            self.elapsed = Duration::ZERO;
            CorrectionMode::Blended
        };
        Ok(SmoothedCorrection {
            prediction,
            mode,
            visual_jump: before.distance_squared(self.render_position()).sqrt(),
        })
    }
}

/// Reinitialize both the reconciled prediction and visual offset at a trusted full view.
pub struct SmoothedPresentation {
    pub view: ClientView,
    pub predictor: SmoothedPredictor,
    pub scene: RemoteScene,
}
impl SmoothedPresentation {
    pub fn from_full_snapshot(
        own: EntityId,
        snapshot: &Snapshot,
        policy: SmoothingPolicy,
    ) -> Result<Self, ResumeError> {
        let resumed = ResumedPresentation::from_full_snapshot(own, snapshot)?;
        Ok(Self {
            view: resumed.view,
            predictor: SmoothedPredictor::from_predictor(resumed.predictor, policy),
            scene: resumed.scene,
        })
    }
}
