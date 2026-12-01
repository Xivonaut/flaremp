use flare_sim::impairment::{profile_owned, profile_owned_recovery, Scenario};
use flare_sync::ReplicationPolicy;

fn main() {
    let mut args = std::env::args().skip(1);
    let players = args
        .next()
        .map(|v| v.parse().expect("players"))
        .unwrap_or(128);
    let entities = args
        .next()
        .map(|v| v.parse().expect("entities"))
        .unwrap_or(10_000);
    let movement_ticks = args
        .next()
        .map(|v| v.parse().expect("ticks"))
        .unwrap_or(120);
    let policy = args
        .next()
        .map(|v| ReplicationPolicy::new(v.parse().expect("bytes")).expect("supported budget"));
    let recovery = args.next().is_some_and(|arg| {
        assert_eq!(arg, "--recovery");
        true
    });
    assert!(
        args.next().is_none(),
        "usage: owned_impairment_profile [players] [entities] [movement_ticks] [delta_bytes] [--recovery]"
    );
    println!("original local virtual time: periodic 5% record/triplet loss, 0..250ms delay, duplicates and reordering; elapsed host tick only, no physical wire measurement");
    for clustered in [false, true] {
        let scenario = Scenario {
            players,
            entities,
            movement_ticks,
            settle_ticks: 60,
            clustered,
            policy,
        };
        let (report, timing) = if recovery {
            profile_owned_recovery(scenario)
        } else {
            profile_owned(scenario)
        };
        println!("layout={} players={players} entities={entities} ticks={} report={report:?} host_tick={timing:?}", if clustered {"clustered"} else {"distributed"},movement_ticks+77);
        assert_eq!(report.converged_clients, players);
        assert_eq!(report.expired_clients, players);
        if recovery {
            assert_eq!(report.baseline_resets, players);
            assert_eq!(report.baseline_recovered, players);
            assert_eq!(report.resumed_clients, players);
            assert_eq!(report.reconnect_ready, players);
            assert!(
                report.missing_baseline > 0
                    && report.resync_requests > 0
                    && report.stale_epoch_records_fenced > 0
            );
        } else {
            assert_eq!(report.replaced, players as u64);
        }
        assert_eq!(
            report.downstream.offered_bytes,
            report.snapshot_bytes
                + report.lease_bytes
                + report.pose_bytes
                + 12 * report.downstream.offered
        );
        for link in [report.upstream, report.downstream] {
            assert_eq!(
                link.offered + link.duplicated,
                link.lost + link.delivered + link.overflow + link.fenced + link.pending as u64
            );
            assert_eq!(
                link.offered_bytes + link.duplicated_bytes,
                link.lost_bytes
                    + link.delivered_bytes
                    + link.overflow_bytes
                    + link.fenced_bytes
                    + link.pending_bytes as u64
            );
        }
        assert_eq!(
            report.upstream.overflow + report.downstream.overflow + report.host_backpressure,
            0
        );
    }
}
