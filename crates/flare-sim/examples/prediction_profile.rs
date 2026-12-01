use flare_client::ClockPolicy;
use flare_sim::impairment::{run_prediction_with_clock, Scenario};
use flare_sync::ReplicationPolicy;

fn main() {
    let mut args = std::env::args().skip(1);
    let players = args
        .next()
        .map(|v| v.parse().expect("players integer"))
        .unwrap_or(128);
    let entities = args
        .next()
        .map(|v| v.parse().expect("entities integer"))
        .unwrap_or(10_000);
    let policy = args.next().map(|v| {
        ReplicationPolicy::new(v.parse().expect("delta budget integer")).expect("supported budget")
    });
    let clock = match args.next().as_deref() {
        None | Some("adaptive") => ClockPolicy::default(),
        Some("fixed") => ClockPolicy::new(2, 2).unwrap(),
        _ => panic!("clock must be adaptive or fixed"),
    };
    assert!(args.next().is_none());
    for clustered in [false, true] {
        let report = run_prediction_with_clock(
            Scenario {
                players,
                entities,
                movement_ticks: 120,
                settle_ticks: 60,
                clustered,
                policy,
            },
            clock,
        );
        println!("synthetic prediction layout={} players={players} entities={entities} clock={clock:?} report={report:?}", if clustered { "clustered" } else { "distributed" });
        assert_eq!(report.predicted_converged_clients, players);
        assert_eq!(report.displayed_converged_clients, players);
        assert_eq!(report.converged_clients, players);
        assert_eq!(
            report.upstream.overflow
                + report.downstream.overflow
                + report.host_backpressure
                + report.ingress_backpressure,
            0
        );
    }
}
