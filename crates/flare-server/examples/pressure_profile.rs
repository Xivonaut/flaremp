//! Deterministic local output pressure: 32 slow consumers, no network or pacing.
use flare_core::{AccountId, CharacterId, ConnectionId, Input, Vec3, MAX_ENTITIES, MAX_PLAYERS};
use flare_protocol::decode_snapshot;
use flare_server::{
    soak::{Bound, Histogram},
    Command, FrameError, Host, LocalClient, OUTPUT_CAPACITY,
};
use flare_sync::{ClientView, ReplicationPolicy};
use std::time::Instant;

const SLOW: usize = 32;
const DEFAULT_DRAIN_INTERVAL: usize = 6;
// The public replication contract: a baseline must be younger than 32 ticks.
const BASELINE_WINDOW: u64 = 32;

fn position(index: usize, clustered: bool) -> Vec3 {
    let spacing = if clustered { 1.0 } else { 100.0 };
    Vec3::new(
        (index % 100) as f32 * spacing,
        (index / 100) as f32 * spacing,
        0.0,
    )
}

fn run(clustered: bool, ticks: usize, policy: Option<ReplicationPolicy>, drain_interval: usize) {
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
    let mut expected_recoveries = 0;
    let mut recovered_full = 0;
    let mut expired_recoveries = 0;
    let mut max_recovery_age = 0;
    let mut enqueued_bytes = 0;
    let mut enqueued_keyframe_bytes = 0;
    let mut received_keyframe_bytes = 0;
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
        assert_eq!(report.rejected, 0);
        assert_eq!(report.movement_accepted, MAX_PLAYERS);
        assert_eq!(report.movement_applied, MAX_PLAYERS);
        enqueued_bytes += report.snapshot_bytes;
        enqueued_keyframe_bytes += report.keyframe_bytes;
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
                expected_recoveries += SLOW;
                recovery_pending = false;
            }
        }
        skipped += report.replication_skipped;
        sent += report.sent;
        let drain_slow = tick == 1 || tick % drain_interval == 0 || tick >= ticks;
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
                assert_eq!(snapshot.last_input, snapshot.tick);
                if snapshot.baseline.is_none() {
                    received_keyframe_bytes += frame.len();
                }
                let previous_tick = view.latest_tick();
                if let Some(policy) = policy.filter(|_| snapshot.baseline.is_some()) {
                    assert!(frame.len() <= policy.delta_bytes());
                }
                assert!(view.apply(&snapshot));
                if i >= SLOW {
                    assert_eq!(snapshot.tick, tick as u64);
                }
                if snapshot.tick == tick as u64 {
                    let own = host.world().session(client.session()).unwrap().entity;
                    assert_eq!(view.entity(own), Some(&host.world().entities()[&own]));
                }
                if i < SLOW && Some(snapshot.tick) == recovery_tick {
                    let age = snapshot.tick - previous_tick.unwrap();
                    max_recovery_age = max_recovery_age.max(age);
                    if age >= BASELINE_WINDOW {
                        assert_eq!(snapshot.baseline, None);
                        expired_recoveries += 1;
                    }
                    if let Some(base) = snapshot.baseline {
                        assert_eq!(Some(base), previous_tick);
                    } else {
                        // Expiry or ordinary adaptive mandatory-state fallback.
                        assert!(age >= BASELINE_WINDOW || policy.is_some());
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
            if i >= SLOW || drain_slow {
                assert_eq!(client.try_receive_frame(), Err(FrameError::Empty));
            }
        }
        if drain_slow {
            slow_queued = 0;
            recovery_tick = None;
        }
    }
    assert_eq!(sent, applied);
    assert_eq!(recovered, expected_recoveries);
    assert_eq!(bytes, enqueued_bytes);
    assert_eq!(received_keyframe_bytes, enqueued_keyframe_bytes);
    assert_eq!(sent + skipped, (ticks + 1) * MAX_PLAYERS);
    assert!(clients
        .iter()
        .all(|(_, view)| view.latest_tick() == Some((ticks + 1) as u64)));
    let layout = if clustered {
        "clustered"
    } else {
        "distributed"
    };
    println!("layout={layout} players={MAX_PLAYERS} entities={MAX_ENTITIES} measured_ticks={ticks} settle_ticks=1 slow_peers={SLOW} drain_interval={drain_interval} sent={sent} applied={applied} skipped={skipped} full={full} verified_recovery_frames={recovered} recovery_full={recovered_full} recovery_delta={} expired_recoveries={expired_recoveries} max_recovery_age_ticks={max_recovery_age} downstream_encoded_bytes={bytes} keyframe_encoded_bytes={received_keyframe_bytes}", recovered - recovered_full);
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
    let drain_interval = args
        .next()
        .map(|v| v.parse::<usize>().unwrap())
        .unwrap_or(DEFAULT_DRAIN_INTERVAL);
    assert!(
        (1..=3600).contains(&ticks)
            && (1..=3600).contains(&drain_interval)
            && args.next().is_none()
    );
    println!(
        "deterministic unpaced local pressure; no external transport; delta_budget={:?}",
        policy.map(ReplicationPolicy::delta_bytes)
    );
    run(false, ticks, policy, drain_interval);
    run(true, ticks, policy, drain_interval);
}
