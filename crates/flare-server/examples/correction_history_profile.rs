//! Maximum-size original offline correction history. No network or filesystem I/O.
use flare_core::{
    AccountId, CharacterId, CheckpointCapture, ConnectionId, EntityId, EntityKind, Input,
    OwnedInput, Vec3, World, MAX_CORRECTION_ENTITIES, MAX_ENTITIES,
};
use flare_server::checkpoint::{
    correction::CorrectionBundle,
    history::{CorrectionHistory, MAX_HISTORY_BYTES, MAX_HISTORY_REVISIONS},
};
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

fn move_all(world: &mut World, selected: &[EntityId], filler: EntityId, step: u64) -> EntityId {
    world.despawn_non_player(filler).unwrap();
    let session = world
        .join(
            AccountId(step),
            ConnectionId(step),
            CharacterId(step),
            0,
            Vec3::default(),
        )
        .unwrap();
    for &entity in selected {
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
    world.spawn_object(1, Vec3::default()).unwrap()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let count: usize = args.next().map_or(10, |v| v.parse().expect("samples"));
    assert!((1..=20).contains(&count));
    assert!(args.next().is_none());
    let mut world = World::default();
    let selected: Vec<_> = (0..MAX_CORRECTION_ENTITIES)
        .map(|_| {
            world
                .spawn_dynamic(EntityKind::Npc, 0, Vec3::default())
                .unwrap()
        })
        .collect();
    let mut filler = None;
    for _ in selected.len()..MAX_ENTITIES {
        filler = Some(world.spawn_object(0, Vec3::default()).unwrap());
    }
    let old = world.capture_checkpoint();
    let filler = move_all(&mut world, &selected, filler.unwrap(), 1);
    let middle = world.capture_checkpoint();
    move_all(&mut world, &selected, filler, 2);
    let root = world.capture_checkpoint();
    let start = Instant::now();
    let first = CorrectionBundle::from_sources(root.clone(), old.clone(), &selected).unwrap();
    let mut history = CorrectionHistory::start(&first);
    for ordinal in 2..=MAX_HISTORY_REVISIONS {
        let historical = if ordinal % 2 == 0 { &middle } else { &old };
        let next = CorrectionBundle::from_sources(
            history.checkpoint_at(ordinal - 1).unwrap(),
            historical.clone(),
            &selected,
        )
        .unwrap();
        history.append(&next).unwrap();
    }
    let build_time = start.elapsed();
    let expected_tip = history.checkpoint_at(MAX_HISTORY_REVISIONS).unwrap();
    let root_capture = CheckpointCapture::decode(&root).unwrap();
    let mut encodes = Vec::with_capacity(count);
    let mut replays = Vec::with_capacity(count);
    for _ in 0..count {
        let start = Instant::now();
        let bytes = history.encode();
        encodes.push(start.elapsed().as_micros());
        assert_eq!(bytes.len(), MAX_HISTORY_BYTES);
        let start = Instant::now();
        let replay = CorrectionHistory::decode(&bytes).unwrap();
        replays.push(start.elapsed().as_micros());
        assert_eq!(replay.encode(), bytes);
        assert_eq!(replay.checkpoint_at(0).unwrap(), root);
        assert_eq!(
            replay.checkpoint_at(MAX_HISTORY_REVISIONS).unwrap(),
            expected_tip
        );
        assert_eq!(replay.summaries().len(), MAX_HISTORY_REVISIONS);
        assert!(replay
            .summaries()
            .iter()
            .all(|r| r.corrected == MAX_CORRECTION_ENTITIES && r.current_tick == 2));
        let tip = CheckpointCapture::decode(&expected_tip).unwrap();
        let diff = root_capture.compare(&tip);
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
    println!("offline_history saved_entities={MAX_ENTITIES} revisions={MAX_HISTORY_REVISIONS} selected_per_revision={MAX_CORRECTION_ENTITIES} bytes={MAX_HISTORY_BYTES} samples={count} build_us={}",build_time.as_micros());
    report("encode", encodes);
    report("replay", replays);
}
