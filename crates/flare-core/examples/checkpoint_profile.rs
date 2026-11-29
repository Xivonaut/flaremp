use flare_core::{CheckpointCapture, EntityKind, Vec3, World, MAX_CHECKPOINT_BYTES, MAX_ENTITIES};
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
    let mut world = World::default();
    for i in 0..MAX_ENTITIES {
        let position = Vec3::new((i % 100) as f32, (i / 100) as f32, 0.0);
        let dimension = (i % 4) as u32;
        match i % 4 {
            0 => world.spawn_dynamic(EntityKind::Vehicle, dimension, position),
            1 => world.spawn_dynamic(EntityKind::Npc, dimension, position),
            _ => world.spawn_object(dimension, position),
        }
        .unwrap();
    }
    let mut captures = Vec::with_capacity(100);
    let mut copies = Vec::with_capacity(100);
    let mut encodes = Vec::with_capacity(100);
    let mut restores = Vec::with_capacity(100);
    for _ in 0..100 {
        let start = Instant::now();
        let capture = world.checkpoint_capture();
        let captured = Instant::now();
        copies.push(captured.duration_since(start).as_micros());
        let bytes = capture.encode();
        encodes.push(captured.elapsed().as_micros());
        captures.push(start.elapsed().as_micros());
        let start = Instant::now();
        let restored = World::restore_checkpoint(&bytes).unwrap();
        restores.push(start.elapsed().as_micros());
        assert_eq!(bytes.len(), MAX_CHECKPOINT_BYTES);
        assert_eq!(restored.entities(), world.entities());
    }
    println!("original offline checkpoint profile: entities={MAX_ENTITIES} bytes={MAX_CHECKPOINT_BYTES} samples=100");
    report("capture", captures);
    report("copy", copies);
    report("encode", encodes);
    report("restore", restores);

    // Full disjoint history comparison: maximal number of changed records.
    let before = world.checkpoint_capture();
    let before_bytes = before.encode();
    for record in before.entities() {
        world.despawn_non_player(record.entity.id).unwrap();
    }
    for i in 0..MAX_ENTITIES {
        world
            .spawn_object(0, Vec3::new(i as f32, 0.0, 0.0))
            .unwrap();
    }
    world.step();
    let after_bytes = world.capture_checkpoint();
    let mut decodes = Vec::with_capacity(100);
    let mut comparisons = Vec::with_capacity(100);
    for _ in 0..100 {
        let start = Instant::now();
        let before = CheckpointCapture::decode(&before_bytes).unwrap();
        let after = CheckpointCapture::decode(&after_bytes).unwrap();
        decodes.push(start.elapsed().as_micros());
        let start = Instant::now();
        let diff = before.compare(&after);
        comparisons.push(start.elapsed().as_micros());
        assert_eq!(
            (diff.added, diff.removed, diff.modified, diff.unchanged),
            (MAX_ENTITIES, MAX_ENTITIES, 0, 0)
        );
        assert_eq!(diff.changes.len(), 2 * MAX_ENTITIES);
        assert_eq!(diff.changes.first().unwrap().id().0, 1);
        assert_eq!(diff.changes.last().unwrap().id().0, 2 * MAX_ENTITIES as u64);
    }
    println!("offline revision comparison: before_entities={MAX_ENTITIES} after_entities={MAX_ENTITIES} changes={} samples=100",2*MAX_ENTITIES);
    report("decode_pair", decodes);
    report("compare", comparisons);
}
