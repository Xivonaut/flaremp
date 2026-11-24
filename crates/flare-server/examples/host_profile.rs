//! Local single-writer host profile: no socket, authentication or real game data.
use flare_core::{AccountId, CharacterId, ConnectionId, Input, Vec3, MAX_ENTITIES, MAX_PLAYERS};
use flare_protocol::{decode_snapshot, encode_client};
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
    let mut upstream = vec![0usize; clients.len()];
    let mut downstream = vec![0usize; clients.len()];
    for tick in 1..=ticks {
        for (i, client) in clients.iter().enumerate() {
            let bytes = encode_client(Command::Input(Input {
                sequence: tick as u64,
                x: 1.0,
                y: 0.0,
            }))
            .unwrap();
            upstream[i] += bytes.len();
            client.try_submit_frame(&bytes).unwrap();
        }
        let start = Instant::now();
        let report = host.tick_once().unwrap();
        samples.push(start.elapsed().as_micros());
        assert_eq!(report.sent, clients.len());
        assert_eq!(report.rejected, 0);
        backpressure += report.backpressure;
        for (i, client) in clients.iter().enumerate() {
            let bytes = client.try_receive_frame().unwrap();
            downstream[i] += bytes.len();
            let snapshot = decode_snapshot(&bytes).unwrap();
            upserts += snapshot.upserts.len();
            removals += snapshot.removes.len();
            if snapshot.baseline.is_none() {
                full_snapshots += 1;
            }
            let ack = encode_client(Command::Acknowledge(snapshot.tick)).unwrap();
            upstream[i] += ack.len();
            client.try_submit_frame(&ack).unwrap();
        }
    }
    samples.sort_unstable();
    println!("layout={} players={} entities={} ticks={} p50_us={} p95_us={} p99_us={} max_us={} upserts={} removes={} full_snapshots={} backpressure={}", if clustered {"clustered"} else {"distributed"}, clients.len(), host.world().entities().len(), ticks, percentile(&samples, 50), percentile(&samples, 95), percentile(&samples, 99), samples[ticks - 1], upserts, removals, full_snapshots, backpressure);
    let upstream_total: usize = upstream.iter().sum();
    let downstream_total: usize = downstream.iter().sum();
    println!("encoded_frame_bytes upstream_total={} downstream_total={} upstream_per_client_min={} upstream_per_client_max={} downstream_per_client_min={} downstream_per_client_max={}", upstream_total, downstream_total, upstream.iter().min().unwrap(), upstream.iter().max().unwrap(), downstream.iter().min().unwrap(), downstream.iter().max().unwrap());
    host.shutdown();
}

fn main() {
    let ticks = std::env::args()
        .nth(1)
        .map(|v| v.parse::<usize>().expect("tick count must be an integer"))
        .unwrap_or(120);
    assert!((1..=3600).contains(&ticks), "tick count must be 1..=3600");
    println!(
        "in-process host tick profile; frame encode/decode and consumer work outside tick measurement; encoded bytes exclude any transport; no wire or pacing"
    );
    profile(false, ticks);
    profile(true, ticks);
}
