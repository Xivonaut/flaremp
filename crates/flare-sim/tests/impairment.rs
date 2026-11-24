use flare_sim::impairment::{run, Scenario};

#[test]
fn deterministic_virtual_loss_jitter_and_duplicates_converge() {
    let scenario = Scenario {
        players: 2,
        entities: 100,
        movement_ticks: 180,
        settle_ticks: 60,
        clustered: true,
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
