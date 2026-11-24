//! Local single-writer host profile: no socket, authentication or real game data.
use flare_core::{AccountId, CharacterId, ConnectionId, Input, Vec3, MAX_ENTITIES, MAX_PLAYERS};
use flare_protocol::{decode_snapshot, encode_client};
use flare_server::{Command, Host};
use flare_sync::{ReplicationPolicy, MAX_FULL_FRAME_BYTES};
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

fn profile(clustered: bool, ticks: usize, policy: Option<ReplicationPolicy>) {
    let mut host = policy.map_or_else(Host::default, Host::with_replication_policy);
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
    let mut phase_samples: [Vec<u128>; 4] = std::array::from_fn(|_| Vec::with_capacity(ticks));
    let mut upserts = 0usize;
    let mut removals = 0usize;
    let mut full_snapshots = 0usize;
    let mut backpressure = 0usize;
    let mut upstream = vec![0usize; clients.len()];
    let mut downstream = vec![0usize; clients.len()];
    let mut max_delta = 0usize;
    let mut max_full = 0usize;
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
        let (report, phases) = host.tick_once_profiled().unwrap();
        samples.push(start.elapsed().as_micros());
        for (samples, duration) in phase_samples.iter_mut().zip([
            phases.commands,
            phases.simulation,
            phases.spatial_index,
            phases.replication,
        ]) {
            samples.push(duration.as_micros());
        }
        assert_eq!(report.sent, clients.len());
        assert_eq!(report.rejected, 0);
        backpressure += report.backpressure;
        for (i, client) in clients.iter().enumerate() {
            let bytes = client.try_receive_frame().unwrap();
            downstream[i] += bytes.len();
            let snapshot = decode_snapshot(&bytes).unwrap();
            assert_eq!(snapshot.encoded_bytes(), bytes.len());
            upserts += snapshot.upserts.len();
            removals += snapshot.removes.len();
            if snapshot.baseline.is_none() {
                full_snapshots += 1;
                max_full = max_full.max(bytes.len());
                assert!(bytes.len() <= MAX_FULL_FRAME_BYTES);
            } else {
                max_delta = max_delta.max(bytes.len());
                if let Some(policy) = policy {
                    assert!(bytes.len() <= policy.delta_bytes());
                }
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
    println!("frame_limits max_delta={max_delta} max_full={max_full}");
    for (name, mut samples) in ["commands", "simulation", "spatial_index", "replication"]
        .into_iter()
        .zip(phase_samples)
    {
        samples.sort_unstable();
        println!(
            "phase={name} p50_us={} p95_us={} p99_us={}",
            percentile(&samples, 50),
            percentile(&samples, 95),
            percentile(&samples, 99)
        );
    }
    host.shutdown();
}

fn main() {
    let ticks = std::env::args()
        .nth(1)
        .map(|v| v.parse::<usize>().expect("tick count must be an integer"))
        .unwrap_or(120);
    assert!((1..=3600).contains(&ticks), "tick count must be 1..=3600");
    let policy = std::env::args().nth(2).map(|v| {
        ReplicationPolicy::new(v.parse().expect("budget bytes integer"))
            .expect("supported delta budget")
    });
    assert!(std::env::args().nth(3).is_none());
    println!(
        "in-process host tick profile; frame encode/decode and consumer work outside tick measurement; encoded bytes exclude any transport; no wire or pacing"
    );
    println!(
        "delta_budget={:?}",
        policy.map(ReplicationPolicy::delta_bytes)
    );
    profile(false, ticks, policy);
    profile(true, ticks, policy);
}
