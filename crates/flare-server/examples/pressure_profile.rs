//! Deterministic local output pressure: 32 slow consumers, no network or pacing.
use flare_core::{AccountId, CharacterId, ConnectionId, Input, Vec3, MAX_ENTITIES, MAX_PLAYERS};
use flare_protocol::decode_snapshot;
use flare_server::{
    soak::{Bound, Histogram},
    Command, Host, LocalClient, OUTPUT_CAPACITY,
};
use flare_sync::{ClientView, ReplicationPolicy};
use std::time::Instant;

const SLOW: usize = 32;
const DRAIN_INTERVAL: usize = 6;

fn position(index: usize, clustered: bool) -> Vec3 {
    let spacing = if clustered { 1.0 } else { 100.0 };
    Vec3::new(
        (index % 100) as f32 * spacing,
        (index / 100) as f32 * spacing,
        0.0,
    )
}

fn run(clustered: bool, ticks: usize, policy: Option<ReplicationPolicy>) {
    let mut host = policy.map_or_else(Host::default, Host::with_replication_policy);
    let mut clients: Vec<(LocalClient, ClientView)> = (0..MAX_PLAYERS)
        .map(|i| {
            let id = i as u64 + 1;
            let at = if clustered {
                i
            } else {
                i * MAX_ENTITIES / MAX_PLAYERS
            };
            (
                host.admit_fixture(
                    AccountId(id),
                    ConnectionId(id),
                    CharacterId(id),
                    0,
                    position(at, clustered),
                )
                .unwrap(),
                ClientView::default(),
            )
        })
        .collect();
    for i in MAX_PLAYERS..MAX_ENTITIES {
        host.spawn_fixture_object(0, position(i, clustered))
            .unwrap();
    }
    let mut work = Histogram::default();
    let mut replication = Histogram::default();
    let mut skipped = 0;
    let mut sent = 0;
    let mut applied = 0;
    let mut full = 0;
    let mut bytes = 0;
    let mut recovered = 0;
    let mut recovered_full = 0;
    let mut slow_queued = 0;
    let mut recovery_pending = false;
    let mut recovery_tick = None;
    // Last iteration drains the final current view after all prior queued frames were consumed.
    for tick in 1..=ticks + 1 {
        for (client, _) in &clients {
            client
                .try_submit(Command::Input(Input {
                    sequence: tick as u64,
                    x: 1.0,
                    y: 0.0,
                }))
                .unwrap();
        }
        let start = Instant::now();
        let (report, phases) = host.tick_once_profiled().unwrap();
        if tick <= ticks {
            work.record(start.elapsed());
            replication.record(phases.replication);
        }
        let expected = if slow_queued == OUTPUT_CAPACITY {
            SLOW
        } else {
            0
        };
        assert_eq!(report.replication_skipped, expected);
        assert_eq!(report.backpressure, expected);
        assert_eq!(report.sent + report.replication_skipped, MAX_PLAYERS);
        if expected > 0 {
            recovery_pending = true;
        } else {
            slow_queued += 1;
            if recovery_pending {
                recovery_tick = Some(tick as u64);
                recovery_pending = false;
            }
        }
        skipped += report.replication_skipped;
        sent += report.sent;
        let drain_slow = tick == 1 || tick % DRAIN_INTERVAL == 0 || tick >= ticks;
        for (i, (client, view)) in clients.iter_mut().enumerate() {
            let count = if i >= SLOW {
                1
            } else if drain_slow {
                slow_queued
            } else {
                0
            };
            for _ in 0..count {
                let frame = client.try_receive_frame().unwrap();
                bytes += frame.len();
                let snapshot = decode_snapshot(&frame).unwrap();
                let previous_tick = view.latest_tick();
                if let Some(policy) = policy.filter(|_| snapshot.baseline.is_some()) {
                    assert!(frame.len() <= policy.delta_bytes());
                }
                assert!(view.apply(&snapshot));
                if i >= SLOW {
                    assert_eq!(snapshot.tick, tick as u64);
                }
                if i < SLOW && Some(snapshot.tick) == recovery_tick {
                    if let Some(base) = snapshot.baseline {
                        assert_eq!(Some(base), previous_tick);
                    } else {
                        // The ordinary adaptive mandatory-state fallback may
                        // still require a complete frame; eager cannot here.
                        assert!(policy.is_some());
                        recovered_full += 1;
                    }
                    recovered += 1;
                }
                full += usize::from(snapshot.baseline.is_none());
                applied += 1;
                client
                    .try_submit(Command::Acknowledge(snapshot.tick))
                    .unwrap();
            }
        }
        if drain_slow {
            slow_queued = 0;
            recovery_tick = None;
        }
    }
    assert_eq!(sent, applied);
    assert_eq!(sent + skipped, (ticks + 1) * MAX_PLAYERS);
    assert!(clients
        .iter()
        .all(|(_, view)| view.latest_tick() == Some((ticks + 1) as u64)));
    let layout = if clustered {
        "clustered"
    } else {
        "distributed"
    };
    println!("layout={layout} players={MAX_PLAYERS} entities={MAX_ENTITIES} measured_ticks={ticks} settle_ticks=1 slow_peers={SLOW} drain_interval={DRAIN_INTERVAL} sent={sent} applied={applied} skipped={skipped} full={full} verified_recovery_frames={recovered} recovery_full={recovered_full} recovery_delta={} downstream_encoded_bytes={bytes}", recovered - recovered_full);
    for (name, histogram) in [("work", work), ("replication", replication)] {
        let bound = |percent| match histogram.percentile(percent) {
            Some(Bound::AtMost(d)) => format!("<={}", d.as_micros()),
            Some(Bound::Above(d)) => format!(">{}", d.as_micros()),
            None => "unobserved".into(),
        };
        println!(
            "metric={name} p50_us={} p95_us={} p99_us={} max_us={}",
            bound(50),
            bound(95),
            bound(99),
            histogram.max().unwrap().as_micros()
        );
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let ticks = args
        .next()
        .map(|v| v.parse::<usize>().unwrap())
        .unwrap_or(120);
    let policy = match args.next().as_deref() {
        None | Some("eager") => None,
        Some(v) => Some(ReplicationPolicy::new(v.parse().unwrap()).unwrap()),
    };
    assert!((1..=3600).contains(&ticks) && args.next().is_none());
    println!(
        "deterministic unpaced local pressure; no external transport; delta_budget={:?}",
        policy.map(ReplicationPolicy::delta_bytes)
    );
    run(false, ticks, policy);
    run(true, ticks, policy);
}
