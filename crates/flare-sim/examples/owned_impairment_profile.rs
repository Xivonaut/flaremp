use flare_sim::impairment::{
    profile_fixed_retained_owned_control, profile_fixed_retained_owned_recovery, profile_owned,
    profile_owned_budgeted_recovery, profile_owned_recovery, profile_paced_owned_budgeted_recovery,
    profile_retained_owned_recovery, profile_unpaced_retained_owned_recovery, OwnedRecoveryBudget,
    Scenario, MAX_FIXED_RETAINED_CYCLES,
};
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
    let mode = args.next();
    assert!(matches!(
        mode.as_deref(),
        None | Some("--recovery") | Some("--budgeted-recovery") | Some("--paced-budgeted-recovery")
    ));
    let recovery = mode.is_some();
    let paced = mode.as_deref() == Some("--paced-budgeted-recovery");
    let budgeted = paced || mode.as_deref() == Some("--budgeted-recovery");
    // Explicit proportional stage budget; legacy workload remains byte-for-byte unchanged.
    let scale = if players > flare_core::MAX_PLAYERS {
        2
    } else {
        1
    };
    let budget = OwnedRecoveryBudget {
        aggregate_bytes: scale * 150_000,
        keyframe_bytes: scale * 8 * flare_sync::MAX_FULL_FRAME_BYTES,
    };
    let mut layouts: &[bool] = &[false, true];
    let mut repeat = None;
    let mut retained = None;
    let mut memory = false;
    let mut fixed = false;
    let mut control = false;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--layout" if layouts.len() == 2 => {
                layouts = match args.next().as_deref() {
                    Some("distributed") => &[false],
                    Some("clustered") => &[true],
                    _ => panic!("layout must be distributed or clustered"),
                }
            }
            "--repeat" if repeat.is_none() => {
                let count: usize = args
                    .next()
                    .expect("repeat count")
                    .parse()
                    .expect("repeat count");
                assert!((1..=12).contains(&count), "repeat must be 1..=12");
                repeat = Some(count);
            }
            "--retained" if retained.is_none() => {
                let count: u64 = args
                    .next()
                    .expect("retained count")
                    .parse()
                    .expect("retained count");
                assert!(
                    (1..=MAX_FIXED_RETAINED_CYCLES).contains(&count),
                    "retained count exceeds fixed cap"
                );
                retained = Some(count);
            }
            "--memory" if !memory => memory = true,
            "--fixed-timing" if !fixed => fixed = true,
            "--unprofiled-host" if !control => control = true,
            _ => panic!("duplicate or unknown trailing profile argument"),
        }
    }
    assert!(
        repeat.is_none() && !memory || paced && layouts.len() == 1,
        "repeat/memory require paced mode and one explicit layout"
    );
    assert!(
        retained.is_none() || budgeted && layouts.len() == 1 && repeat.is_none(),
        "retained requires one explicit budgeted layout and excludes repeat"
    );
    assert!(
        !fixed || retained.is_some(),
        "fixed timing requires retained mode"
    );
    assert!(
        !control || fixed && paced,
        "unprofiled host requires paced fixed retained mode"
    );
    assert!(
        fixed || retained.is_none_or(|n| n <= 12),
        "exact timing supports at most 12 retained cycles"
    );
    let sampler = memory
        .then(flare_server::soak::ProcessMemorySampler::start)
        .flatten();
    println!("original local virtual time: periodic 5% record/triplet loss, 0..250ms delay, duplicates and reordering; no physical wire measurement");
    if budgeted {
        println!("logical host caps: aggregate={} keyframe={} bytes per tick (excludes three record prefixes)",budget.aggregate_bytes,budget.keyframe_bytes);
    }
    for &clustered in layouts {
        let mut reference = None;
        for cycle in 1..=repeat.unwrap_or(1) {
            let scenario = Scenario {
                players,
                entities,
                movement_ticks,
                settle_ticks: 60,
                clustered,
                policy,
            };
            let retained_cycles = retained.unwrap_or(1);
            let total_ticks = (movement_ticks + 77) * retained_cycles;
            let (report, timing) = if control {
                profile_fixed_retained_owned_control(scenario, budget, retained_cycles)
            } else if fixed {
                profile_fixed_retained_owned_recovery(scenario, budget, retained_cycles, paced)
            } else if retained.is_some() && paced {
                profile_retained_owned_recovery(scenario, budget, retained_cycles)
            } else if retained.is_some() {
                profile_unpaced_retained_owned_recovery(scenario, budget, retained_cycles)
            } else if paced {
                profile_paced_owned_budgeted_recovery(scenario, budget)
            } else if budgeted {
                profile_owned_budgeted_recovery(scenario, budget)
            } else if recovery {
                profile_owned_recovery(scenario)
            } else {
                profile_owned(scenario)
            };
            println!("layout={} cycle={cycle} players={players} entities={entities} ticks={total_ticks} report={report:?} host_tick={timing:?}", if clustered {"clustered"} else {"distributed"});
            if fixed {
                let f = timing.fixed.expect("fixed histograms");
                assert_eq!(f.host.samples, total_ticks);
                assert_eq!(f.completed_windows, retained_cycles);
                assert_eq!(f.last_window.unwrap().end_tick, total_ticks);
                if paced {
                    assert_eq!(f.fixture_loop.samples, total_ticks);
                    for phase in &f.phases {
                        assert_eq!(phase.samples, total_ticks);
                    }
                    for phase in f.host_phases.iter().chain(&f.replication_phases) {
                        assert_eq!(phase.samples, if control { 0 } else { total_ticks });
                    }
                    assert_eq!(timing.replica_work.is_none(), control);
                }
            }
            if let Some(expected) = &reference {
                assert_eq!(&report, expected, "deterministic cycle parity");
            } else {
                reference = Some(report.clone());
            }
            if paced {
                let p = timing.pacing.expect("paced timing");
                assert_eq!(p.samples as u64, total_ticks);
                assert!(p.elapsed_us >= (total_ticks - 1) * 1_000_000 / 30);
                assert_eq!(
                    p.dominant_overrun_counts.iter().sum::<u64>(),
                    p.deadline_overruns
                );
                assert_eq!(p.worst_deadline.is_some(), p.deadline_overruns > 0);
            }
            let client_cycles = players * retained_cycles as usize;
            if players > flare_core::MAX_PLAYERS {
                let visibility = report.visibility.as_ref().expect("larger world evidence");
                assert_eq!(visibility.active_sessions, players);
                assert_eq!(visibility.authoritative_entities, entities);
                assert_eq!(visibility.settled_views, client_cycles);
                assert!(visibility.max_view_entities <= flare_sync::MAX_VISIBLE);
                assert!(visibility.min_settled_visible_players.unwrap() >= 1);
                if clustered && players == 256 && entities == 10_000 && budgeted {
                    assert_eq!(visibility.settled_all_players_visible, client_cycles);
                    assert_eq!(visibility.max_view_entities, flare_sync::MAX_VISIBLE);
                }
            }
            assert_eq!(report.converged_clients, client_cycles);
            assert_eq!(report.expired_clients, client_cycles);
            if recovery {
                assert_eq!(report.baseline_resets, client_cycles);
                assert_eq!(report.baseline_recovered, client_cycles);
                assert_eq!(report.resumed_clients, client_cycles);
                assert_eq!(report.reconnect_ready, client_cycles);
                assert!(
                    report.missing_baseline > 0
                        && report.resync_requests > 0
                        && report.stale_epoch_records_fenced > 0
                );
            } else {
                assert_eq!(report.replaced, players as u64);
            }
            if budgeted {
                assert!(
                    report.peak_tick_payload_bytes <= budget.aggregate_bytes
                        && report.peak_tick_keyframe_bytes <= budget.keyframe_bytes
                );
                assert!(report.min_client_deliveries > 0 && report.max_consecutive_deferrals < 32);
                if retained_cycles > 1 {
                    assert_eq!(report.retained_cycles.len(), retained_cycles as usize);
                    for cycle in &report.retained_cycles {
                        assert!(
                            cycle.min_client_deliveries > 0 && cycle.max_consecutive_deferrals < 32
                        );
                    }
                }
                assert!(report.max_initial_view_ticks < 60);
                assert!(report.max_baseline_recovery_ticks < 60 && report.max_reconnect_ticks < 60);
                if clustered && players == 128 && entities == 10_000 {
                    assert!(report.aggregate_deferrals > 0 && report.keyframe_deferrals > 0);
                }
            }
            let active_ticks = total_ticks - if recovery { 3 * retained_cycles } else { 0 };
            assert_eq!(
                report.downstream.offered + report.aggregate_deferrals + report.keyframe_deferrals,
                players as u64 * active_ticks
            );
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
    if memory {
        match sampler {
            Some(sampler) => println!(
                "rss_repeated_process={:?}",
                sampler.finish().expect("memory sampler")
            ),
            None => println!("rss_repeated_process=unsupported"),
        }
    }
}
