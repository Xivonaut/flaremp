//! Maximum-size offline original correction evidence profile. No live host or files.
use flare_core::{
    AccountId, CharacterId, CheckpointCapture, ConnectionId, EntityKind, Input, OwnedInput, Vec3,
    World, MAX_CORRECTION_ENTITIES, MAX_ENTITIES,
};
use flare_server::checkpoint::correction::{CorrectionBundle, MAX_CORRECTION_BUNDLE_BYTES};
use std::time::Instant;

fn report(label: &str, mut samples: Vec<u128>) {
    samples.sort_unstable();
    let pct = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1];
    println!(
        "{label}_p50_us={} {label}_p95_us={} {label}_p99_us={}",
        pct(50),
        pct(95),
        pct(99)
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let count: usize = args.next().map_or(100, |v| v.parse().expect("samples"));
    assert!((1..=100).contains(&count));
    assert!(args.next().is_none());
    let mut world = World::default();
    let selected: Vec<_> = (0..MAX_CORRECTION_ENTITIES)
        .map(|_| {
            world
                .spawn_dynamic(EntityKind::Npc, 0, Vec3::default())
                .unwrap()
        })
        .collect();
    let mut last = None;
    for _ in selected.len()..MAX_ENTITIES {
        last = Some(world.spawn_object(0, Vec3::default()).unwrap());
    }
    let historical = world.capture_checkpoint();
    world.despawn_non_player(last.unwrap()).unwrap();
    let session = world
        .join(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    for &entity in &selected {
        let lease = world
            .assign_owner(
                entity,
                world.ownership(entity).unwrap().generation,
                session,
                30,
            )
            .unwrap();
        world
            .move_owned_input(
                session,
                OwnedInput {
                    entity,
                    generation: lease.generation,
                    input: Input {
                        sequence: 1,
                        x: 1.0,
                        y: 0.0,
                    },
                },
            )
            .unwrap();
    }
    world.step();
    world.leave(session).unwrap();
    world.spawn_object(1, Vec3::default()).unwrap();
    let current = world.capture_checkpoint();
    let current_capture = CheckpointCapture::decode(&current).unwrap();
    let mut prepare = Vec::with_capacity(count);
    let mut encode = Vec::with_capacity(count);
    let mut verify = Vec::with_capacity(count);
    for _ in 0..count {
        let start = Instant::now();
        let bundle =
            CorrectionBundle::from_sources(current.clone(), historical.clone(), &selected).unwrap();
        prepare.push(start.elapsed().as_micros());
        let start = Instant::now();
        let bytes = bundle.encode();
        encode.push(start.elapsed().as_micros());
        assert_eq!(bytes.len(), MAX_CORRECTION_BUNDLE_BYTES);
        let start = Instant::now();
        let decoded = CorrectionBundle::decode(&bytes).unwrap();
        verify.push(start.elapsed().as_micros());
        assert_eq!(decoded.encode(), bytes);
        assert_eq!(decoded.current_bytes(), current);
        assert_eq!(decoded.historical_bytes(), historical);
        let diff = current_capture.compare(decoded.plan().candidate());
        assert_eq!(
            (diff.added, diff.removed, diff.modified, diff.unchanged),
            (
                0,
                0,
                MAX_CORRECTION_ENTITIES,
                MAX_ENTITIES - MAX_CORRECTION_ENTITIES
            )
        );
    }
    println!("offline_bundle saved_entities={MAX_ENTITIES} selected={MAX_CORRECTION_ENTITIES} bytes={MAX_CORRECTION_BUNDLE_BYTES} samples={count}");
    report("prepare", prepare);
    report("encode", encode);
    report("verify", verify);
}
