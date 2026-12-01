use flare_sim::impairment::{
    profile_fixed_retained_owned_recovery, profile_owned_scale, OwnedRecoveryBudget, Scenario,
};
use flare_sync::ReplicationPolicy;

fn main() {
    let mut args = std::env::args().skip(1);
    let worlds = args
        .next()
        .expect("worlds")
        .parse()
        .expect("integer worlds");
    let players = args
        .next()
        .expect("players per world")
        .parse()
        .expect("integer players");
    let entities = args
        .next()
        .expect("entities per world")
        .parse()
        .expect("integer entities");
    let cycles = args
        .next()
        .expect("cycles")
        .parse()
        .expect("integer cycles");
    let clustered = match args.next().as_deref() {
        Some("distributed") => false,
        Some("clustered") => true,
        _ => panic!("layout must be distributed or clustered"),
    };
    assert!(args.next().is_none());
    let scenario = Scenario {
        players,
        entities,
        movement_ticks: 180,
        settle_ticks: 60,
        clustered,
        policy: Some(ReplicationPolicy::new(1024).unwrap()),
    };
    let budget = OwnedRecoveryBudget {
        aggregate_bytes: 150_000,
        keyframe_bytes: 8 * flare_sync::MAX_FULL_FRAME_BYTES,
    };
    let sampler = flare_server::soak::ProcessMemorySampler::start();
    let scale = profile_owned_scale(scenario, budget, cycles, worlds);
    let memory = sampler.map(|s| s.finish().unwrap());
    let (reference, _) = profile_fixed_retained_owned_recovery(scenario, budget, cycles, false);
    let ticks = 257 * cycles;
    assert!(scale.common_active_us > 0);
    assert_eq!(scale.clients, worlds * players);
    assert_eq!(scale.entities, worlds * entities);
    assert_eq!(scale.pooled_host.samples, ticks * worlds as u64);
    assert_eq!(scale.pooled_loop.samples, ticks * worlds as u64);
    for w in &scale.worlds {
        assert_eq!(
            w.report, reference,
            "independent unpaced parity for world {}",
            w.world
        );
        assert_eq!(w.report.converged_clients, players * cycles as usize);
        assert_eq!(w.report.expired_clients, players * cycles as usize);
        assert_eq!(w.report.baseline_recovered, players * cycles as usize);
        assert_eq!(w.report.reconnect_ready, players * cycles as usize);
        assert_eq!(
            w.report.host_backpressure + w.report.upstream.overflow + w.report.downstream.overflow,
            0
        );
        assert!(w.report.min_client_deliveries > 0 && w.report.max_consecutive_deferrals < 32);
        assert!(
            w.report.peak_tick_payload_bytes <= budget.aggregate_bytes
                && w.report.peak_tick_keyframe_bytes <= budget.keyframe_bytes
        );
        assert_eq!(w.timing.fixed.unwrap().host.samples, ticks);
        for link in [w.report.upstream, w.report.downstream] {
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
        println!(
            "world={} parity=true report={:?} timing={:?}",
            w.world, w.report, w.timing
        );
    }
    println!("layout={} worlds={} clients={} entities={} common_active_us={} start_spread_us={} pooled_host={:?} pooled_loop={:?} deadline_overruns={} logical_downstream_bytes={} rss={memory:?}", if clustered {"clustered"} else {"distributed"}, worlds, scale.clients, scale.entities, scale.common_active_us, scale.start_spread_us, scale.pooled_host,scale.pooled_loop,scale.deadline_overruns,scale.logical_downstream_bytes);
}
