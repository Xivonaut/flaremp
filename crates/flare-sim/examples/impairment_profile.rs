use flare_sim::impairment::{run, Scenario};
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
    let moving = args
        .next()
        .map(|v| v.parse().expect("ticks integer"))
        .unwrap_or(120);
    let policy = args.next().map(|v| {
        ReplicationPolicy::new(v.parse().expect("budget integer")).expect("supported budget")
    });
    assert!(
        args.next().is_none(),
        "usage: impairment_profile [players] [entities] [movement_ticks] [delta_bytes]"
    );
    println!("synthetic virtual time: periodic 5% loss, jitter 0..250ms, duplicates/reordering; no network or wall-clock latency measurement");
    for clustered in [false, true] {
        let report = run(Scenario {
            players,
            entities,
            movement_ticks: moving,
            settle_ticks: 60,
            clustered,
            policy,
        });
        println!(
            "layout={} players={players} entities={entities} ticks={} report={report:?}",
            if clustered {
                "clustered"
            } else {
                "distributed"
            },
            moving + 60
        );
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
