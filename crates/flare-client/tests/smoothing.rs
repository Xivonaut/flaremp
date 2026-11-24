use flare_client::{
    CorrectionMode, PredictionError, Predictor, ResumeError, SmoothedPredictor,
    SmoothedPresentation, SmoothingPolicy, SmoothingPolicyError, MAX_SMOOTH_DISTANCE,
    MAX_SMOOTH_DURATION,
};
use flare_core::{Entity, EntityId, EntityKind, Input, Vec3, WORLD_LIMIT};
use flare_sync::Snapshot;
use std::time::Duration;

fn entity(x: f32, dimension: u32) -> Entity {
    Entity {
        id: EntityId(1),
        kind: EntityKind::Player,
        dimension,
        position: Vec3::new(x, 0.0, 0.0),
    }
}
fn input(sequence: u64) -> Input {
    Input {
        sequence,
        x: 1.0,
        y: 0.0,
    }
}
fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}
fn client() -> SmoothedPredictor {
    SmoothedPredictor::new(entity(0.0, 0), 0, 0, SmoothingPolicy::default()).unwrap()
}
fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.0001, "{a} != {b}");
}

#[test]
fn policy_has_finite_bounded_duration_and_distance() {
    assert_eq!(
        SmoothingPolicy::new(Duration::ZERO, 1.0),
        Err(SmoothingPolicyError::InvalidDuration)
    );
    assert_eq!(
        SmoothingPolicy::new(MAX_SMOOTH_DURATION + ms(1), 1.0),
        Err(SmoothingPolicyError::InvalidDuration)
    );
    for invalid in [
        0.0,
        -1.0,
        f32::NAN,
        f32::INFINITY,
        MAX_SMOOTH_DISTANCE + 1.0,
    ] {
        assert_eq!(
            SmoothingPolicy::new(ms(120), invalid),
            Err(SmoothingPolicyError::InvalidDistance)
        );
    }
    assert!(SmoothingPolicy::new(MAX_SMOOTH_DURATION, MAX_SMOOTH_DISTANCE).is_ok());
}

#[test]
fn small_correction_preserves_render_continuity_and_converges_exactly() {
    let mut client = client();
    for seq in 1..=3 {
        client.predict(input(seq)).unwrap();
    }
    let before = client.render_position();
    let correction = client.reconcile(entity(0.4, 0), 1, 3).unwrap();
    assert_eq!(correction.mode, CorrectionMode::Blended);
    close(correction.prediction.distance, 0.2);
    close(correction.visual_jump, 0.0);
    assert_eq!(client.predicted_position(), entity(0.4, 0).position);
    assert_eq!(client.render_position(), before);
    close(client.advance_frame(ms(60)).x, 0.5);
    assert_eq!(client.advance_frame(ms(60)), client.predicted_position());
    assert_eq!(client.residual_distance(), 0.0);
}

#[test]
fn frame_partition_and_unchanged_ack_do_not_restart_the_blend() {
    let mut a = client();
    let mut b = client();
    for client in [&mut a, &mut b] {
        client.reconcile(entity(1.0, 0), 1, 0).unwrap();
    }
    a.advance_frame(ms(20));
    a.advance_frame(ms(30));
    b.advance_frame(ms(50));
    assert_eq!(a.render_position(), b.render_position());
    assert_eq!(
        a.reconcile(entity(1.0, 0), 2, 0).unwrap().mode,
        CorrectionMode::Unchanged
    );
    assert_eq!(a.advance_frame(ms(70)), a.predicted_position());
    assert_eq!(b.advance_frame(Duration::MAX), b.predicted_position());
}

#[test]
fn local_input_remains_immediate_and_prediction_matches_unsmoothed_state() {
    let mut plain = Predictor::new(entity(0.0, 0), 0, 0).unwrap();
    let mut smooth = client();
    for seq in 1..=3 {
        assert_eq!(
            smooth.predict(input(seq)).unwrap(),
            plain.predict(input(seq)).unwrap()
        );
    }
    let snapshot = entity(0.2, 0);
    let corrected = smooth.reconcile(snapshot, 1, 2).unwrap();
    assert_eq!(
        corrected.prediction,
        plain.reconcile(snapshot, 1, 2).unwrap()
    );
    assert_eq!(smooth.pending_count(), plain.pending_count());
    let before = smooth.render_position();
    let prediction = smooth.predict(input(4)).unwrap();
    assert_eq!(prediction, plain.predict(input(4)).unwrap());
    close(smooth.render_position().x - before.x, 0.2);
    assert_eq!(
        smooth.acknowledged_sequence(),
        plain.acknowledged_sequence()
    );
    let corrected = smooth.reconcile(entity(0.4, 0), 2, 4).unwrap();
    assert_eq!(
        corrected.prediction,
        plain.reconcile(entity(0.4, 0), 2, 4).unwrap()
    );
    assert_eq!(smooth.advance_frame(ms(120)), plain.position());
}

#[test]
fn large_and_cross_dimension_corrections_snap_instead_of_blending() {
    let mut client = client();
    client.reconcile(entity(1.0, 0), 1, 0).unwrap();
    assert_eq!(
        client.reconcile(entity(5.0, 0), 2, 0).unwrap().mode,
        CorrectionMode::SnapDistance
    );
    assert_eq!(client.render_position(), entity(5.0, 0).position);
    client.predict(input(1)).unwrap();
    assert_eq!(
        client.reconcile(entity(5.0, 2), 3, 0).unwrap().mode,
        CorrectionMode::SnapDimension
    );
    assert_eq!(client.pending_count(), 0);
    assert_eq!(client.render_position(), entity(5.0, 2).position);
}

#[test]
fn repeated_small_corrections_rebase_and_snap_excessive_accumulated_residual() {
    let mut client = client();
    assert_eq!(
        client.reconcile(entity(0.9, 0), 1, 0).unwrap().mode,
        CorrectionMode::Blended
    );
    let visual = client.advance_frame(ms(30));
    assert_eq!(
        client.reconcile(entity(1.8, 0), 2, 0).unwrap().mode,
        CorrectionMode::Blended
    );
    close(client.render_position().x, visual.x);
    assert_eq!(
        client.reconcile(entity(2.7, 0), 3, 0).unwrap().mode,
        CorrectionMode::SnapResidual
    );
    assert_eq!(client.render_position(), client.predicted_position());
    assert_eq!(client.residual_distance(), 0.0);
}

#[test]
fn stale_and_invalid_updates_leave_prediction_and_blend_unchanged() {
    let mut a = client();
    let mut b = client();
    for client in [&mut a, &mut b] {
        client.reconcile(entity(1.0, 0), 1, 0).unwrap();
        client.advance_frame(ms(30));
    }
    assert_eq!(
        a.reconcile(entity(0.0, 0), 1, 0),
        Err(PredictionError::StaleSnapshot)
    );
    assert_eq!(
        a.reconcile(entity(f32::NAN, 0), 2, 0),
        Err(PredictionError::InvalidEntity)
    );
    assert_eq!(
        a.reconcile(entity(0.0, 0), 2, 1),
        Err(PredictionError::InvalidAcknowledgement)
    );
    assert!(a.predict(input(0)).is_err());
    assert_eq!(a.predicted_position(), b.predicted_position());
    assert_eq!(a.advance_frame(ms(20)), b.advance_frame(ms(20)));
}

#[test]
fn displayed_position_never_exceeds_world_bounds_and_reconnect_clears_state() {
    let mut client =
        SmoothedPredictor::new(entity(WORLD_LIMIT, 0), 0, 0, SmoothingPolicy::default()).unwrap();
    client
        .reconcile(entity(WORLD_LIMIT - 1.0, 0), 1, 0)
        .unwrap();
    for seq in 1..=10 {
        client.predict(input(seq)).unwrap();
        assert!(client.render_position().x <= WORLD_LIMIT);
    }
    let mut snapshot = Snapshot {
        tick: 25,
        baseline: Some(24),
        last_input: 8,
        upserts: vec![entity(5.0, 2)],
        removes: vec![],
    };
    assert!(matches!(
        SmoothedPresentation::from_full_snapshot(
            EntityId(1),
            &snapshot,
            SmoothingPolicy::default()
        ),
        Err(ResumeError::FullSnapshotRequired)
    ));
    snapshot.baseline = None;
    let fresh = SmoothedPresentation::from_full_snapshot(
        EntityId(1),
        &snapshot,
        SmoothingPolicy::default(),
    )
    .unwrap();
    assert_eq!(fresh.predictor.pending_count(), 0);
    assert_eq!(fresh.predictor.acknowledged_sequence(), 8);
    assert_eq!(fresh.predictor.render_position(), entity(5.0, 2).position);
    assert_eq!(fresh.predictor.residual_distance(), 0.0);
}
