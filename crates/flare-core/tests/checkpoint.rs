use flare_core::*;

#[test]
fn checkpoint_restores_committed_world_without_sessions_or_pending_inputs() {
    let mut world = World::default();
    let vehicle = world
        .spawn_dynamic(EntityKind::Vehicle, 3, Vec3::default())
        .unwrap();
    let npc = world
        .spawn_dynamic(EntityKind::Npc, 4, Vec3::new(2.0, 3.0, 4.0))
        .unwrap();
    let object = world.spawn_object(2, Vec3::new(1.0, 2.0, 3.0)).unwrap();
    let session = world
        .join(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            3,
            Vec3::default(),
        )
        .unwrap();
    let player = world.session(session).unwrap().entity;
    let deleted = world.spawn_object(0, Vec3::default()).unwrap();
    world.despawn_non_player(deleted).unwrap();
    let lease = world
        .assign_owner(
            vehicle,
            world.ownership(vehicle).unwrap().generation,
            session,
            30,
        )
        .unwrap();
    let owned = |sequence| OwnedInput {
        entity: vehicle,
        generation: lease.generation,
        input: Input {
            sequence,
            x: 1.0,
            y: 0.0,
        },
    };
    world.move_owned_input(session, owned(1)).unwrap();
    world.step();
    world.move_owned_input(session, owned(2)).unwrap();
    let checkpoint = world.capture_checkpoint();
    assert_eq!(checkpoint, world.capture_checkpoint());
    let mut restored = World::restore_checkpoint(&checkpoint).unwrap();
    assert_eq!(restored.tick(), 1);
    assert_eq!(restored.entities().len(), 3);
    for entity in [vehicle, npc, object] {
        assert_eq!(restored.entities()[&entity], world.entities()[&entity]);
    }
    assert!(!restored.entities().contains_key(&player));
    assert!(!restored.entities().contains_key(&deleted));
    assert!(restored.session(session).is_none());
    for entity in [vehicle, npc] {
        let old = world.ownership(entity).unwrap();
        let new = restored.ownership(entity).unwrap();
        assert!(new.generation > old.generation);
        assert_eq!(new.owner, None);
        assert_eq!(new.expires_at_tick, None);
        assert_eq!(new.last_applied_input, 0);
    }
    restored.step();
    assert_eq!(
        restored.entities()[&vehicle].position,
        world.entities()[&vehicle].position
    );
    let new_session = restored
        .join(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            3,
            Vec3::default(),
        )
        .unwrap();
    assert!(new_session.0 > deleted.0);
    assert_eq!(
        restored.move_owned_input(new_session, owned(2)),
        Err(WorldError::StaleOwnership)
    );
    assert!(restored.spawn_object(0, Vec3::default()).unwrap() > deleted);
}

#[test]
fn bounded_full_world_and_empty_checkpoint_roundtrip() {
    let mut world = World::default();
    assert!(World::restore_checkpoint(&world.capture_checkpoint())
        .unwrap()
        .entities()
        .is_empty());
    for i in 0..MAX_ENTITIES {
        world
            .spawn_object(i as u32 % 5, Vec3::new(i as f32, 0.0, 0.0))
            .unwrap();
    }
    let bytes = world.capture_checkpoint();
    assert_eq!(bytes.len(), MAX_CHECKPOINT_BYTES);
    let mut restored = World::restore_checkpoint(&bytes).unwrap();
    assert_eq!(world.entities(), restored.entities());
    assert_eq!(
        restored.spawn_object(0, Vec3::default()),
        Err(WorldError::Capacity)
    );
    assert_eq!(restored.capture_checkpoint(), bytes);
}

#[test]
fn corrupted_truncated_and_wrong_version_are_not_restored() {
    let mut world = World::default();
    world.spawn_object(0, Vec3::default()).unwrap();
    let bytes = world.capture_checkpoint();
    for end in 0..bytes.len() {
        assert!(World::restore_checkpoint(&bytes[..end]).is_err());
    }
    let mut wrong = bytes.clone();
    wrong[7] = b'2';
    assert_eq!(
        World::restore_checkpoint(&wrong).err(),
        Some(CheckpointError::Version)
    );
    let mut corrupt = bytes;
    corrupt[41] ^= 1;
    assert_eq!(
        World::restore_checkpoint(&corrupt).err(),
        Some(CheckpointError::Checksum)
    );
    assert_eq!(
        World::restore_checkpoint(&vec![0; MAX_CHECKPOINT_BYTES + 1]).err(),
        Some(CheckpointError::Length)
    );
}

#[test]
fn detached_capture_encodes_original_tick_after_world_changes() {
    let mut world = World::default();
    let initial = world.spawn_object(1, Vec3::new(1.0, 2.0, 3.0)).unwrap();
    world.step();
    let expected = world.capture_checkpoint();
    let capture = world.checkpoint_capture();
    world.despawn_non_player(initial).unwrap();
    world.spawn_object(2, Vec3::default()).unwrap();
    world.step();
    // The capture owns its bounded data and needs no borrow of the live world.
    let bytes = std::thread::spawn(move || {
        assert_eq!(capture.tick(), 1);
        capture.encode()
    })
    .join()
    .unwrap();
    assert_eq!(expected, bytes);
    let restored = World::restore_checkpoint(&bytes).unwrap();
    assert_eq!(restored.tick(), 1);
    assert!(restored.entities().contains_key(&initial));
    assert_ne!(restored.entities(), world.entities());
}
