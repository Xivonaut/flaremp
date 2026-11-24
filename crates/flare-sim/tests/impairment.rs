use flare_client::ClockPolicy;
use flare_sim::impairment::{run, run_prediction, run_prediction_with_clock, Scenario};
use flare_sync::ReplicationPolicy;

#[test]
fn deterministic_virtual_loss_jitter_and_duplicates_converge() {
    let scenario = Scenario {
        players: 2,
        entities: 100,
        movement_ticks: 180,
        settle_ticks: 60,
        clustered: true,
        policy: None,
    };
    let first = run(scenario);
    assert_eq!(first, run(scenario));
    assert_eq!(first.converged_clients, 2);
    assert_eq!(first.downstream.offered, 480);
    assert_eq!(first.downstream.lost, 24);
    assert!(first.upstream.lost > 0);
    assert!(first.downstream.duplicated > 0);
    assert!(first.stale > 0);
    assert!(first.applied > 0);
    assert!(first.latency_p99_us <= 266_667); // 250ms delay plus tick polling
    assert!(first.freshness_p99_us >= first.latency_p99_us);
    assert_eq!(first.upstream.overflow + first.downstream.overflow, 0);
    assert_eq!(first.host_backpressure + first.ingress_backpressure, 0);
    assert!(first.upstream.peak_pending <= 64 && first.downstream.peak_pending <= 64);
}

#[test]
fn budgeted_replication_converges_under_virtual_loss() {
    let report = run(Scenario {
        players: 8,
        entities: 100,
        movement_ticks: 120,
        settle_ticks: 60,
        clustered: true,
        policy: Some(ReplicationPolicy::new(128).unwrap()),
    });
    assert_eq!(report.converged_clients, 8);
    assert_eq!(
        report.upstream.overflow
            + report.downstream.overflow
            + report.host_backpressure
            + report.ingress_backpressure,
        0
    );
}

#[test]
fn presentation_prediction_reconciles_after_lost_and_coalesced_inputs() {
    let scenario = Scenario {
        players: 8,
        entities: 100,
        movement_ticks: 120,
        settle_ticks: 60,
        clustered: true,
        policy: Some(ReplicationPolicy::new(128).unwrap()),
    };
    let report = run_prediction(scenario);
    assert_eq!(report, run_prediction(scenario));
    assert_eq!(report.predicted_converged_clients, 8);
    assert_eq!(report.displayed_converged_clients, 8);
    assert_eq!(report.converged_clients, 8);
    assert!(report.prediction_corrections > 0);
    assert!(report.max_correction_mm > 0);
    assert!(report.blended_corrections > 0);
    assert!(report.peak_render_residual_mm <= 2_001);
    assert!(report.peak_pending_inputs <= flare_client::MAX_PENDING_INPUTS);
    assert!(report.peak_remote_tracks > 0 && report.peak_remote_tracks < flare_sync::MAX_VISIBLE);
    assert_eq!(
        report.upstream.overflow
            + report.downstream.overflow
            + report.host_backpressure
            + report.ingress_backpressure,
        0
    );
}

#[test]
fn adaptive_remote_clock_reduces_latest_boundary_samples_without_changing_authority() {
    let scenario = Scenario {
        players: 8,
        entities: 100,
        movement_ticks: 120,
        settle_ticks: 60,
        clustered: true,
        policy: Some(ReplicationPolicy::new(128).unwrap()),
    };
    let fixed = run_prediction_with_clock(scenario, ClockPolicy::new(2, 2).unwrap());
    let adaptive = run_prediction(scenario);
    assert_eq!(fixed.upstream, adaptive.upstream);
    assert_eq!(fixed.downstream, adaptive.downstream);
    assert_eq!(
        fixed.prediction_corrections,
        adaptive.prediction_corrections
    );
    assert_eq!(fixed.converged_clients, adaptive.converged_clients);
    assert_eq!(adaptive.displayed_converged_clients, 8);
    assert_eq!(fixed.remote_clock_samples, adaptive.remote_clock_samples);
    assert!(adaptive.remote_latest_samples < fixed.remote_latest_samples);
    assert!(adaptive.remote_lag_p95_milliticks >= fixed.remote_lag_p95_milliticks);
    assert!(adaptive.remote_peak_delay_ticks <= flare_client::MAX_CLOCK_DELAY_TICKS);
    assert!(adaptive.remote_sampled_positions > 0);
    assert_eq!(adaptive.remote_reanchors, 0);
}
