//! Local single-writer host profile: no socket, authentication or real game data.
use flare_core::{AccountId, CharacterId, ConnectionId, Input, Vec3, MAX_ENTITIES, MAX_PLAYERS};
use flare_server::{Command, Host};
use std::time::Instant;

fn percentile(sorted: &[u128], percent: usize) -> u128 {
    sorted[(sorted.len() * percent).div_ceil(100) - 1]
}

fn position(index: usize, clustered: bool) -> Vec3 {
    let spacing = if clustered { 1.0 } else { 100.0 };
    Vec3::new(
        (index % 100) as f32 * spacing,
        (index / 100) as f32 * spacing,
        0.0,
    )
}

fn profile(clustered: bool, ticks: usize) {
    let mut host = Host::default();
    let mut clients = Vec::with_capacity(MAX_PLAYERS);
    for i in 0..MAX_PLAYERS {
        let id = i as u64 + 1;
        let at = if clustered {
            i
        } else {
            i * MAX_ENTITIES / MAX_PLAYERS
        };
        clients.push(
            host.admit_fixture(
                AccountId(id),
                ConnectionId(id),
                CharacterId(id),
                0,
                position(at, clustered),
            )
            .unwrap(),
        );
    }
    for i in MAX_PLAYERS..MAX_ENTITIES {
        host.spawn_fixture_object(0, position(i, clustered))
            .unwrap();
    }
    let mut samples = Vec::with_capacity(ticks);
    let mut upserts = 0usize;
    let mut removals = 0usize;
    let mut full_snapshots = 0usize;
    let mut backpressure = 0usize;
    for tick in 1..=ticks {
        for client in &clients {
            client
                .try_submit(Command::Input(Input {
                    sequence: tick as u64,
                    x: 1.0,
                    y: 0.0,
                }))
                .unwrap();
        }
        let start = Instant::now();
        let report = host.tick_once().unwrap();
        samples.push(start.elapsed().as_micros());
        assert_eq!(report.sent, clients.len());
        assert_eq!(report.rejected, 0);
        backpressure += report.backpressure;
        for client in &clients {
            let snapshot = client.try_receive().unwrap();
            upserts += snapshot.upserts.len();
            removals += snapshot.removes.len();
            if snapshot.baseline.is_none() {
                full_snapshots += 1;
            }
            client
                .try_submit(Command::Acknowledge(snapshot.tick))
                .unwrap();
        }
    }
    samples.sort_unstable();
    println!("layout={} players={} entities={} ticks={} p50_us={} p95_us={} p99_us={} max_us={} upserts={} removes={} full_snapshots={} backpressure={}", if clustered {"clustered"} else {"distributed"}, clients.len(), host.world().entities().len(), ticks, percentile(&samples, 50), percentile(&samples, 95), percentile(&samples, 99), samples[ticks - 1], upserts, removals, full_snapshots, backpressure);
    host.shutdown();
}

fn main() {
    let ticks = std::env::args()
        .nth(1)
        .map(|v| v.parse::<usize>().expect("tick count must be an integer"))
        .unwrap_or(120);
    assert!((1..=3600).contains(&ticks), "tick count must be 1..=3600");
    println!(
        "in-process host tick profile; admission and consumer work excluded; no wire or pacing"
    );
    profile(false, ticks);
    profile(true, ticks);
}
