use flare_core::*;

fn player(world: &mut World, id: u64, dimension: u32, position: Vec3) -> SessionId {
    world
        .join(
            AccountId(id),
            ConnectionId(id),
            CharacterId(id),
            dimension,
            position,
        )
        .unwrap()
}

fn input(entity: EntityId, generation: OwnershipGeneration, sequence: u64, x: f32) -> OwnedInput {
    OwnedInput {
        entity,
        generation,
        input: Input {
            sequence,
            x,
            y: 0.0,
        },
    }
}

#[test]
fn handover_fences_old_generation_and_clears_pending_input() {
    let mut world = World::default();
    let a = player(&mut world, 1, 0, Vec3::default());
    let b = player(&mut world, 2, 0, Vec3::default());
    let entity = world
        .spawn_dynamic(EntityKind::Vehicle, 0, Vec3::default())
        .unwrap();
    let initial = world.ownership(entity).unwrap();
    assert_eq!(initial.owner, None);
    let first = world
        .assign_owner(entity, initial.generation, a, 5)
        .unwrap();
    world
        .move_owned_input(a, input(entity, first.generation, 99, -1.0))
        .unwrap();
    let second = world.assign_owner(entity, first.generation, b, 5).unwrap();
    assert_eq!(
        world.assign_owner(entity, first.generation, a, 5),
        Err(WorldError::StaleOwnership)
    );
    assert_eq!(
        world.move_owned_input(a, input(entity, first.generation, 100, -1.0)),
        Err(WorldError::StaleOwnership)
    );
    assert_eq!(
        world.move_owned_input(a, input(entity, second.generation, 1, -1.0)),
        Err(WorldError::WrongOwner)
    );
    world.step();
    assert_eq!(world.entities()[&entity].position, Vec3::default());
    world
        .move_owned_input(b, input(entity, second.generation, 1, 1.0))
        .unwrap();
    assert_eq!(
        world.move_owned_input(b, input(entity, second.generation, 1, -1.0)),
        Err(WorldError::StaleInput)
    );
    world
        .move_owned_input(b, input(entity, second.generation, 2, 1.0))
        .unwrap();
    world.step();
    assert_eq!(
        world.entities()[&entity].position.x,
        MAX_SPEED / TICK_HZ as f32
    );
    assert_eq!(world.ownership(entity).unwrap().last_applied_input, 2);
}

#[test]
fn expiry_disconnect_and_revocation_return_authority_to_server() {
    let mut world = World::default();
    let a = player(&mut world, 1, 0, Vec3::default());
    let b = player(&mut world, 2, 0, Vec3::default());
    let entity = world
        .spawn_dynamic(EntityKind::Npc, 0, Vec3::default())
        .unwrap();
    let first = world
        .assign_owner(entity, world.ownership(entity).unwrap().generation, a, 1)
        .unwrap();
    world
        .move_owned_input(a, input(entity, first.generation, 1, 1.0))
        .unwrap();
    world.step();
    let position = world.entities()[&entity].position;
    assert_eq!(position.x, MAX_SPEED / TICK_HZ as f32);
    let expired = world.ownership(entity).unwrap();
    assert_eq!(expired.owner, None);
    assert!(expired.generation > first.generation);
    let second = world
        .assign_owner(entity, expired.generation, b, 5)
        .unwrap();
    world
        .move_owned_input(b, input(entity, second.generation, 1, 1.0))
        .unwrap();
    world.leave(b).unwrap();
    let disconnected = world.ownership(entity).unwrap();
    assert_eq!(disconnected.owner, None);
    assert!(disconnected.generation > second.generation);
    let third = world
        .assign_owner(entity, disconnected.generation, a, 5)
        .unwrap();
    world
        .move_owned_input(a, input(entity, third.generation, 1, 1.0))
        .unwrap();
    let revoked = world.revoke_owner(entity, third.generation).unwrap();
    assert_eq!(world.revoke_owner(entity, revoked.generation), Ok(revoked));
    world.step();
    assert_eq!(world.entities()[&entity].position, position);
}

#[test]
fn invalid_grants_inputs_and_removed_entities_are_rejected() {
    let mut world = World::default();
    let a = player(&mut world, 1, 0, Vec3::default());
    let other_dimension = player(&mut world, 2, 1, Vec3::default());
    let far = player(&mut world, 3, 0, Vec3::new(181.0, 0.0, 0.0));
    let entity = world
        .spawn_dynamic(EntityKind::Npc, 0, Vec3::default())
        .unwrap();
    let initial = world.ownership(entity).unwrap();
    for owner in [other_dimension, far, SessionId(u64::MAX)] {
        assert_eq!(
            world.assign_owner(entity, initial.generation, owner, 10),
            Err(WorldError::IneligibleOwner)
        );
    }
    for ttl in [0, MAX_OWNERSHIP_TICKS + 1] {
        assert_eq!(
            world.assign_owner(entity, initial.generation, a, ttl),
            Err(WorldError::InvalidLease)
        );
    }
    let static_id = world.spawn_object(0, Vec3::default()).unwrap();
    let player_id = world.session(a).unwrap().entity;
    for id in [static_id, player_id] {
        assert_eq!(
            world.assign_owner(id, initial.generation, a, 10),
            Err(WorldError::NotDelegatable)
        );
    }
    assert_eq!(
        world.despawn_non_player(player_id),
        Err(WorldError::NotDelegatable)
    );
    assert_eq!(
        world.spawn_dynamic(EntityKind::Player, 0, Vec3::default()),
        Err(WorldError::NotDelegatable)
    );
    let lease = world
        .assign_owner(entity, initial.generation, a, 10)
        .unwrap();
    assert_eq!(
        world.move_owned_input(a, input(entity, lease.generation, 1, f32::NAN)),
        Err(WorldError::InvalidInput)
    );
    world.despawn_non_player(entity).unwrap();
    assert!(world.ownership(entity).is_none());
    assert_eq!(
        world.move_owned_input(a, input(entity, lease.generation, 1, 1.0)),
        Err(WorldError::UnknownEntity)
    );
    assert!(
        world
            .spawn_dynamic(EntityKind::Npc, 0, Vec3::default())
            .unwrap()
            > entity
    );
}

#[test]
fn owner_leaving_range_on_same_tick_discards_pending_movement() {
    let mut world = World::default();
    let a = player(&mut world, 1, 0, Vec3::new(OWNERSHIP_RADIUS, 0.0, 0.0));
    let entity = world
        .spawn_dynamic(EntityKind::Vehicle, 0, Vec3::default())
        .unwrap();
    let lease = world
        .assign_owner(entity, world.ownership(entity).unwrap().generation, a, 5)
        .unwrap();
    world
        .move_owned_input(a, input(entity, lease.generation, 1, 1.0))
        .unwrap();
    world
        .move_input(
            a,
            Input {
                sequence: 1,
                x: 1.0,
                y: 0.0,
            },
        )
        .unwrap();
    world.step();
    assert_eq!(world.entities()[&entity].position, Vec3::default());
    assert_eq!(world.ownership(entity).unwrap().owner, None);
}
