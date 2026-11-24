use flare_client::diagnostics::{DiagnosticError, Diagnostics, WINDOW};
use flare_client::entity_stream::{FrameReport, StreamStats};
use flare_client::{AdaptiveRemoteScene, ClockPolicy, SmoothedPredictor, SmoothingPolicy};
use flare_core::{Entity, EntityId, EntityKind, Input, Vec3};
use flare_sync::ApplyStatus;
use std::time::Duration;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
fn entity(x: f32) -> Entity {
    Entity {
        id: EntityId(1),
        kind: EntityKind::Player,
        dimension: 0,
        position: Vec3::new(x, 0.0, 0.0),
    }
}
fn presentation() -> (SmoothedPredictor, AdaptiveRemoteScene, FrameReport) {
    (
        SmoothedPredictor::new(entity(0.0), 0, 0, SmoothingPolicy::default()).unwrap(),
        AdaptiveRemoteScene::new(EntityId(1), ClockPolicy::default()),
        FrameReport {
            actions: vec![],
            stats: StreamStats {
                desired: 3,
                visible: 1,
                inflight: 2,
                slots: 3,
                ..Default::default()
            },
            slot_backpressure: true,
        },
    )
}

#[test]
fn initial_report_distinguishes_absence_from_a_zero_sample() {
    let report = Diagnostics::default().report(ms(0)).unwrap();
    assert_eq!(report.frame_work, None);
    assert_eq!(report.frame_interval, None);
    assert_eq!(report.snapshot_age, None);
    assert_eq!(report.presentation, None);
    assert_eq!(report.snapshots.applied, 0);
}

#[test]
fn nearest_rank_rolling_window_evicts_oldest_and_ignores_first_interval() {
    let mut diagnostics = Diagnostics::default();
    let (predictor, scene, frame) = presentation();
    for n in 1..=200 {
        diagnostics
            .frame(ms(n * 16), ms(n), &predictor, &scene, &frame)
            .unwrap();
        if n == 1 {
            assert!(diagnostics.report(ms(16)).unwrap().frame_interval.is_none());
        }
    }
    let report = diagnostics.report(ms(3200)).unwrap();
    let work = report.frame_work.unwrap();
    assert_eq!(work.samples, WINDOW);
    assert_eq!(
        (work.p50, work.p95, work.p99, work.max),
        (ms(140), ms(194), ms(199), ms(200))
    );
    assert_eq!(report.frame_interval.unwrap().p99, ms(16));
    assert_eq!(report.slot_backpressure_frames, 200);
    assert_eq!(report.presentation.unwrap().stream, frame.stats);
}

#[test]
fn accepted_age_excludes_rejected_frames_and_byte_counts_saturate() {
    let mut d = Diagnostics::default();
    d.snapshot(ms(10), 5, u64::MAX - 3, ApplyStatus::Applied)
        .unwrap();
    for (tick, status) in [
        (3, ApplyStatus::Stale),
        (7, ApplyStatus::MissingBaseline),
        (9, ApplyStatus::InvalidSnapshot),
    ] {
        d.snapshot(ms(20), tick, 2, status).unwrap();
    }
    let r = d.report(ms(30)).unwrap();
    assert_eq!(
        (
            r.snapshots.applied,
            r.snapshots.stale,
            r.snapshots.missing_baseline,
            r.snapshots.invalid
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(r.snapshots.encoded_bytes, u64::MAX);
    assert_eq!(r.last_accepted_tick, Some(5));
    assert_eq!(r.snapshot_age, Some(ms(20)));
    let reset = Diagnostics::default().report(ms(0)).unwrap();
    assert_eq!(reset.last_accepted_tick, None);
}

#[test]
fn rejected_time_and_tick_do_not_mutate_observations() {
    let (p, s, f) = presentation();
    let mut d = Diagnostics::default();
    d.snapshot(ms(20), 2, 100, ApplyStatus::Applied).unwrap();
    d.frame(ms(20), ms(1), &p, &s, &f).unwrap();
    let before = d.report(ms(20)).unwrap();
    assert_eq!(
        d.snapshot(ms(19), 3, 100, ApplyStatus::Applied),
        Err(DiagnosticError::ClockReversed)
    );
    assert_eq!(
        d.snapshot(ms(21), 2, 100, ApplyStatus::Applied),
        Err(DiagnosticError::NonIncreasingAcceptedTick)
    );
    assert_eq!(
        d.frame(ms(20), ms(2), &p, &s, &f),
        Err(DiagnosticError::NonIncreasingFrame)
    );
    assert_eq!(d.report(ms(19)), Err(DiagnosticError::ClockReversed));
    assert_eq!(d.report(ms(20)).unwrap(), before);
}

#[test]
fn correction_and_gauges_follow_real_prediction_without_changing_state() {
    let (mut p, s, f) = presentation();
    let mut d = Diagnostics::default();
    p.predict(Input {
        sequence: 1,
        x: 1.0,
        y: 0.0,
    })
    .unwrap();
    let c = p.reconcile(entity(0.0), 1, 1).unwrap();
    d.correction(c).unwrap();
    d.frame(ms(10), ms(1), &p, &s, &f).unwrap();
    let report = d.report(ms(10)).unwrap();
    assert_eq!(report.corrections.blended, 1);
    assert_eq!(report.corrections.max_visual_jump, c.visual_jump);
    assert_eq!(
        report.presentation.unwrap().residual_distance,
        p.residual_distance()
    );
    let mut invalid = c;
    invalid.visual_jump = f32::NAN;
    assert_eq!(
        d.correction(invalid),
        Err(DiagnosticError::InvalidCorrection)
    );
    assert_eq!(d.report(ms(10)).unwrap(), report);
    d.correction(p.reconcile(entity(10.0), 2, 1).unwrap())
        .unwrap();
    d.correction(p.reconcile(entity(10.0), 3, 1).unwrap())
        .unwrap();
    let report = d.report(ms(10)).unwrap();
    assert_eq!(
        (report.corrections.snapped, report.corrections.unchanged),
        (1, 1)
    );
}
