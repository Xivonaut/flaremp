use flare_core::{EntityKind, Vec3, World, MAX_CHECKPOINT_BYTES, MAX_ENTITIES};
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
}
