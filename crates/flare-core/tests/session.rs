use flare_core::*;

#[test]
fn immutable_capacity_counts_suspended_sessions_and_rejects_without_allocating() {
    for mut world in [
        World::default(),
        World::with_player_capacity(PlayerCapacity::new(256).unwrap()),
    ] {
        let capacity = world.player_capacity().get();
        let join = |w: &mut World, id| {
            w.join(
                AccountId(id),
                ConnectionId(id),
                CharacterId(id),
                0,
                Vec3::default(),
            )
        };
        let sessions: Vec<_> = (1..=capacity as u64)
            .map(|id| join(&mut world, id).unwrap())
            .collect();
        world.suspend_session(sessions[0]).unwrap();
        assert_eq!(world.session_count(), capacity);
        assert_eq!(
            join(&mut world, capacity as u64 + 1),
            Err(WorldError::Capacity)
        );
        world.leave(sessions[0]).unwrap();
        assert_eq!(
            join(&mut world, capacity as u64 + 1).unwrap(),
            SessionId(2 * capacity as u64 + 1)
        );
        assert_eq!(world.session_count(), capacity);
    }
}

#[test]
fn suspension_revokes_pending_movement_and_disallows_dynamic_authority() {
    let mut world = World::default();
    let session = world
        .join(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    let player = world.session(session).unwrap().entity;
    let vehicle = world
        .spawn_dynamic(EntityKind::Vehicle, 0, Vec3::default())
        .unwrap();
    let lease = world
        .assign_owner(
            vehicle,
            world.ownership(vehicle).unwrap().generation,
            session,
            20,
        )
        .unwrap();
    let input = Input {
        sequence: 1,
        x: 1.0,
        y: 0.0,
    };
    world.move_input(session, input).unwrap();
    world
        .move_owned_input(
            session,
            OwnedInput {
                entity: vehicle,
                generation: lease.generation,
                input,
            },
        )
        .unwrap();
    world.suspend_session(session).unwrap();
    assert_eq!(
        world.move_input(session, input),
        Err(WorldError::SessionSuspended)
    );
    assert_eq!(
        world.move_owned_input(
            session,
            OwnedInput {
                entity: vehicle,
                generation: lease.generation,
                input
            }
        ),
        Err(WorldError::SessionSuspended)
    );
    assert_eq!(
        world.assign_owner(
            vehicle,
            world.ownership(vehicle).unwrap().generation,
            session,
            20
        ),
        Err(WorldError::IneligibleOwner)
    );
    world.step();
    for entity in [player, vehicle] {
        assert_eq!(world.entities()[&entity].position, Vec3::default());
    }
    world
        .resume_session(session, AccountId(1), CharacterId(1), ConnectionId(2))
        .unwrap();
    assert_eq!(world.session(session).unwrap().entity, player);
    assert!(world.session(session).unwrap().connected);
    assert_eq!(
        world.resume_session(session, AccountId(1), CharacterId(1), ConnectionId(3)),
        Err(WorldError::SessionAlreadyActive)
    );
    assert_eq!(world.ownership(vehicle).unwrap().owner, None);
}
