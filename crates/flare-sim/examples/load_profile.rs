//! Reproducible, local-only world and replication timing profile.
use flare_core::{
    AccountId, CharacterId, ConnectionId, Input, Vec3, World, MAX_ENTITIES, MAX_PLAYERS,
};
use flare_sync::{ClientReplica, SpatialIndex};
use std::time::Instant;

fn position(index: usize, clustered: bool) -> Vec3 {
    let spacing = if clustered { 1.0 } else { 100.0 };
    Vec3::new(
        (index % 100) as f32 * spacing,
        (index / 100) as f32 * spacing,
        0.0,
    )
}

fn percentile(samples: &[u128], percent: usize) -> u128 {
    let rank = (samples.len() * percent).div_ceil(100);
    samples[rank - 1]
}

fn profile(clustered: bool, ticks: usize) {
    let mut world = World::default();
    let mut clients = Vec::with_capacity(MAX_PLAYERS);
    for i in 0..MAX_PLAYERS {
        let id = i as u64 + 1;
        // Spread players throughout the distributed map rather than the first row.
        let at = if clustered {
            i
        } else {
            i * MAX_ENTITIES / MAX_PLAYERS
        };
        let session = world
            .join(
                AccountId(id),
                ConnectionId(id),
                CharacterId(id),
                0,
                position(at, clustered),
            )
            .unwrap();
        clients.push((session, ClientReplica::default()));
    }
    for i in MAX_PLAYERS..MAX_ENTITIES {
        world.spawn_object(0, position(i, clustered)).unwrap();
    }

    let mut samples = Vec::with_capacity(ticks);
    let mut upserts = 0usize;
    let mut removes = 0usize;
    let mut full_snapshots = 0usize;
    for tick in 1..=ticks {
        let start = Instant::now();
        for (session, _) in &clients {
            world
                .move_input(
                    *session,
                    Input {
                        sequence: tick as u64,
                        x: 1.0,
                        y: 0.0,
                    },
                )
                .unwrap();
        }
        world.step();
        let index = SpatialIndex::build(&world);
        for (session, replica) in &mut clients {
            let snapshot = replica.snapshot(&index, *session).unwrap();
            upserts += snapshot.upserts.len();
            removes += snapshot.removes.len();
            if snapshot.baseline.is_none() {
                full_snapshots += 1;
            }
            assert!(replica.acknowledge(snapshot.tick));
        }
        samples.push(start.elapsed().as_micros());
    }
    samples.sort_unstable();
    println!("scenario={} players={} entities={} ticks={} p50_us={} p95_us={} p99_us={} max_us={} upserts={} removes={} full_snapshots={}",
        if clustered { "clustered" } else { "distributed" }, clients.len(), world.entities().len(), ticks,
        percentile(&samples, 50), percentile(&samples, 95), percentile(&samples, 99), samples[ticks - 1],
        upserts, removes, full_snapshots);
}

fn main() {
    let ticks = std::env::args()
        .nth(1)
        .map(|value| {
            value
                .parse::<usize>()
                .expect("tick count must be an integer")
        })
        .unwrap_or(120);
    assert!((1..=3600).contains(&ticks), "tick count must be 1..=3600");
    println!("local synthetic profile; server simulation + spatial index + replication + immediate acknowledgement; no transport, client rendering or wall-clock pacing");
    profile(false, ticks);
    profile(true, ticks);
}
