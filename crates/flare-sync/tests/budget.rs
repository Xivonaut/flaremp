use flare_core::{AccountId, CharacterId, ConnectionId, EntityId, Input, SessionId, Vec3, World};
use flare_sync::{
    ClientReplica, ClientView, ReplicationPolicy, SpatialIndex, MAX_FULL_FRAME_BYTES,
    SNAPSHOT_FRAME_OVERHEAD, UPSERT_BYTES,
};

#[test]
fn keyframe_deferral_does_not_bind_or_consume_tick_and_deltas_need_no_keyframe_bytes() {
    use flare_sync::KeyframeDeferred;
    for policy in [None, Some(ReplicationPolicy::default())] {
        let mut world = World::default();
        let session = join(&mut world, 1, 0.0);
        let mut replica = policy.map_or_else(ClientReplica::default, ClientReplica::with_policy);
        let index = SpatialIndex::build(&world);
        assert_eq!(
            replica.snapshot_with_keyframe_budget(&index, session, 61),
            Err(KeyframeDeferred)
        );
        assert!(!replica.acknowledge(0));
        let first = replica
            .snapshot_with_keyframe_budget(&index, session, 62)
            .unwrap()
            .unwrap();
        assert_eq!(first.encoded_bytes(), 62);
        assert!(replica.acknowledge(first.tick));
        world.step();
        let delta = replica
            .snapshot_with_keyframe_budget(&SpatialIndex::build(&world), session, 0)
            .unwrap()
            .unwrap();
        assert_eq!(delta.baseline, Some(first.tick));
        assert!(replica.acknowledge(delta.tick));
    }
}

#[test]
fn mandatory_fallback_deferral_preserves_previous_ack_and_exact_retry() {
    use flare_sync::KeyframeDeferred;
    let mut world = World::default();
    let observer = join(&mut world, 1, 0.0);
    let objects: Vec<_> = (0..8)
        .map(|_| world.spawn_object(0, Vec3::default()).unwrap())
        .collect();
    let policy = ReplicationPolicy::new(62).unwrap();
    let mut reference = ClientReplica::with_policy(policy);
    let mut deferred = ClientReplica::with_policy(policy);
    let index = SpatialIndex::build(&world);
    let initial = reference.snapshot(&index, observer).unwrap();
    assert_eq!(deferred.snapshot(&index, observer).unwrap(), initial);
    assert!(reference.acknowledge(initial.tick));
    assert!(deferred.acknowledge(initial.tick));
    // Prior outstanding frame remains ACKable even after a failed full admission.
    world.step();
    let prior = reference
        .snapshot(&SpatialIndex::build(&world), observer)
        .unwrap();
    assert_eq!(
        deferred
            .snapshot(&SpatialIndex::build(&world), observer)
            .unwrap(),
        prior
    );
    for object in objects {
        world.despawn_non_player(object).unwrap();
    }
    world.step();
    let index = SpatialIndex::build(&world);
    assert_eq!(
        deferred.snapshot_with_keyframe_budget(&index, observer, 0),
        Err(KeyframeDeferred)
    );
    assert!(!deferred.acknowledge(world.tick()));
    assert!(reference.acknowledge(prior.tick));
    assert!(deferred.acknowledge(prior.tick));
    let expected = reference.snapshot(&index, observer).unwrap();
    assert_eq!(expected.baseline, None);
    assert_eq!(
        deferred
            .snapshot_with_keyframe_budget(&index, observer, 62)
            .unwrap()
            .unwrap(),
        expected
    );
    assert!(reference.acknowledge(expected.tick));
    assert!(deferred.acknowledge(expected.tick));
    world.step();
    assert_eq!(
        deferred.snapshot(&SpatialIndex::build(&world), observer),
        reference.snapshot(&SpatialIndex::build(&world), observer)
    );
}

#[test]
fn encoded_ceiling_reflects_baseline_expiry_cardinality_and_policy() {
    use flare_sync::{MAX_DELTA_FRAME_BYTES, MAX_VISIBLE, REMOVE_BYTES};
    for policy in [
        None,
        Some(ReplicationPolicy::default()),
        ReplicationPolicy::new(MAX_DELTA_FRAME_BYTES),
    ] {
        let mut world = World::default();
        let observer = join(&mut world, 1, 0.0);
        let mut replica = policy.map_or_else(ClientReplica::default, ClientReplica::with_policy);
        assert_eq!(replica.max_encoded_bytes(0), MAX_FULL_FRAME_BYTES);
        let first = replica
            .snapshot(&SpatialIndex::build(&world), observer)
            .unwrap();
        assert!(first.encoded_bytes() <= replica.max_encoded_bytes(0));
        assert!(replica.acknowledge(first.tick));
        let expected = if policy.is_some_and(|p| p.delta_bytes() < MAX_FULL_FRAME_BYTES) {
            MAX_FULL_FRAME_BYTES
        } else {
            MAX_FULL_FRAME_BYTES + REMOVE_BYTES
        };
        assert_eq!(replica.max_encoded_bytes(1), expected);
        for _ in 0..MAX_VISIBLE - 1 {
            world.spawn_object(0, Vec3::default()).unwrap();
        }
        world.step();
        let ceiling = replica.max_encoded_bytes(world.tick());
        let next = replica
            .snapshot(&SpatialIndex::build(&world), observer)
            .unwrap();
        assert!(next.encoded_bytes() <= ceiling);
        assert!(replica.acknowledge(next.tick));
        for _ in 0..32 {
            world.step();
        }
        assert_eq!(
            replica.max_encoded_bytes(world.tick()),
            MAX_FULL_FRAME_BYTES
        );
        let full = replica
            .snapshot(&SpatialIndex::build(&world), observer)
            .unwrap();
        assert_eq!(full.baseline, None);
        assert_eq!(full.encoded_bytes(), MAX_FULL_FRAME_BYTES);
        assert!(replica.acknowledge(full.tick));
        replica.request_resync();
        assert_eq!(
            replica.max_encoded_bytes(world.tick() + 1),
            MAX_FULL_FRAME_BYTES
        );
    }
}
use std::collections::BTreeSet;

fn join(world: &mut World, id: u64, x: f32) -> SessionId {
    world
        .join(
            AccountId(id),
            ConnectionId(id),
            CharacterId(id),
            0,
            Vec3::new(x, 0.0, 0.0),
        )
        .unwrap()
}

fn move_all(world: &mut World, sessions: &[SessionId], sequence: u64) {
    for &session in sessions {
        world
            .move_input(
                session,
                Input {
                    sequence,
                    x: 1.0,
                    y: 0.0,
                },
            )
            .unwrap();
    }
    world.step();
}

#[test]
fn delayed_ack_does_not_revert_previously_advertised_changes() {
    let mut world = World::default();
    let sessions: Vec<_> = (1..=6).map(|id| join(&mut world, id, id as f32)).collect();
    let observer = sessions[0];
    let policy = ReplicationPolicy::new(SNAPSHOT_FRAME_OVERHEAD + 2 * UPSERT_BYTES).unwrap();
    let mut replica = ClientReplica::with_policy(policy);
    let mut view = ClientView::default();
    let initial = replica
        .snapshot(&SpatialIndex::build(&world), observer)
        .unwrap();
    assert!(view.apply(&initial));
    assert!(replica.acknowledge(initial.tick));
    move_all(&mut world, &sessions, 1);
    let first = replica
        .snapshot(&SpatialIndex::build(&world), observer)
        .unwrap();
    assert_eq!(first.upserts.len(), 2);
    assert!(view.apply(&first));
    let previous = view.entities().unwrap().clone();
    // The first delta is delivered but its acknowledgement has not arrived.
    move_all(&mut world, &sessions, 2);
    let second = replica
        .snapshot(&SpatialIndex::build(&world), observer)
        .unwrap();
    assert_eq!(second.baseline, Some(initial.tick));
    assert!(second.encoded_bytes() <= policy.delta_bytes());
    assert!(view.apply(&second));
    for (id, entity) in previous {
        assert!(view.entities().unwrap()[&id].position.x >= entity.position.x);
    }
}

#[test]
fn hysteresis_uses_latest_advertised_membership_across_ack_expiry_and_resync() {
    for adaptive in [false, true] {
        let mut world = World::default();
        let observer = join(&mut world, 1, 0.0);
        let object = world.spawn_object(0, Vec3::new(180.1, 0.0, 0.0)).unwrap();
        let mut replica = if adaptive {
            ClientReplica::with_policy(ReplicationPolicy::default())
        } else {
            ClientReplica::default()
        };
        let mut view = ClientView::default();
        let initial = replica
            .snapshot(&SpatialIndex::build(&world), observer)
            .unwrap();
        assert!(view.apply(&initial));
        assert!(!view.entities().unwrap().contains_key(&object));
        assert!(replica.acknowledge(initial.tick));

        move_all(&mut world, &[observer], 1);
        let entered = replica
            .snapshot(&SpatialIndex::build(&world), observer)
            .unwrap();
        assert!(view.apply(&entered));
        assert!(view.entities().unwrap().contains_key(&object));

        // Move back into the exit-only band; the old confirmed baseline did not
        // contain this object, but the newest advertised view does.
        world
            .move_input(
                observer,
                Input {
                    sequence: 2,
                    x: -1.0,
                    y: 0.0,
                },
            )
            .unwrap();
        world.step();
        let retained = replica
            .snapshot(&SpatialIndex::build(&world), observer)
            .unwrap();
        assert!(view.apply(&retained));
        assert!(view.entities().unwrap().contains_key(&object));
        assert!(replica.acknowledge(entered.tick));
        assert!(replica.acknowledge(retained.tick));
        assert!(!replica.acknowledge(entered.tick));

        // The last outstanding entry has moved into the confirmed state. Even
        // after baseline expiry, full frames preserve latest visible membership.
        for _ in 0..34 {
            world.step();
            let snapshot = replica
                .snapshot(&SpatialIndex::build(&world), observer)
                .unwrap();
            assert!(view.apply(&snapshot));
            assert!(view.entities().unwrap().contains_key(&object));
        }
        replica.request_resync();
        world.step();
        let reset = replica
            .snapshot(&SpatialIndex::build(&world), observer)
            .unwrap();
        assert_eq!(reset.baseline, None);
        assert!(view.apply(&reset));
        assert!(!view.entities().unwrap().contains_key(&object));
    }
}

#[test]
fn old_confirmed_membership_cannot_readmit_entity_evicted_from_latest_view() {
    for adaptive in [false, true] {
        let mut world = World::default();
        let observer = join(&mut world, 1, 0.0);
        let object = world.spawn_object(0, Vec3::new(179.9, 0.0, 0.0)).unwrap();
        let mut replica = if adaptive {
            ClientReplica::with_policy(ReplicationPolicy::default())
        } else {
            ClientReplica::default()
        };
        let mut view = ClientView::default();
        let initial = replica
            .snapshot(&SpatialIndex::build(&world), observer)
            .unwrap();
        assert!(view.apply(&initial));
        assert!(view.entities().unwrap().contains_key(&object));
        assert!(replica.acknowledge(initial.tick));

        let crowd: Vec<_> = (0..flare_sync::MAX_VISIBLE - 1)
            .map(|_| world.spawn_object(0, Vec3::default()).unwrap())
            .collect();
        world
            .move_input(
                observer,
                Input {
                    sequence: 1,
                    x: -1.0,
                    y: 0.0,
                },
            )
            .unwrap();
        world.step();
        let evicted = replica
            .snapshot(&SpatialIndex::build(&world), observer)
            .unwrap();
        assert!(view.apply(&evicted));
        assert!(!view.entities().unwrap().contains_key(&object));
        // Deliberately leave the eviction unacknowledged and free the slots.
        // The object now lies in the exit-only band and must not reenter.
        for id in crowd {
            world.despawn_non_player(id).unwrap();
        }
        world.step();
        let after = replica
            .snapshot(&SpatialIndex::build(&world), observer)
            .unwrap();
        assert!(view.apply(&after));
        assert!(!view.entities().unwrap().contains_key(&object));
    }
}

#[test]
fn age_promotes_deferred_updates_and_static_entities_are_dormant() {
    let mut world = World::default();
    let sessions: Vec<_> = (1..=7).map(|id| join(&mut world, id, id as f32)).collect();
    let object = world.spawn_object(0, Vec3::new(2.0, 2.0, 0.0)).unwrap();
    let observer = sessions[0];
    let own = world.session(observer).unwrap().entity;
    let all: BTreeSet<EntityId> = sessions
        .iter()
        .map(|&session| world.session(session).unwrap().entity)
        .collect();
    let policy = ReplicationPolicy::new(SNAPSHOT_FRAME_OVERHEAD + 2 * UPSERT_BYTES).unwrap();
    let mut replica = ClientReplica::with_policy(policy);
    let mut view = ClientView::default();
    let initial = replica
        .snapshot(&SpatialIndex::build(&world), observer)
        .unwrap();
    assert!(view.apply(&initial));
    assert!(replica.acknowledge(initial.tick));
    let mut emitted = BTreeSet::new();
    for step in 1..=18 {
        move_all(&mut world, &sessions, step);
        let snapshot = replica
            .snapshot(&SpatialIndex::build(&world), observer)
            .unwrap();
        assert!(snapshot.baseline.is_some());
        assert!(snapshot.encoded_bytes() <= policy.delta_bytes());
        assert!(snapshot.upserts.iter().any(|entity| entity.id == own));
        assert!(!snapshot.upserts.iter().any(|entity| entity.id == object));
        emitted.extend(snapshot.upserts.iter().map(|entity| entity.id));
        assert!(view.apply(&snapshot));
        assert_eq!(view.entities().unwrap()[&own], world.entities()[&own]);
        assert!(replica.acknowledge(snapshot.tick));
    }
    assert_eq!(emitted, all);
}

#[test]
fn mandatory_removals_fall_back_to_bounded_complete_keyframe() {
    let mut world = World::default();
    let sessions: Vec<_> = (1..=6).map(|id| join(&mut world, id, id as f32)).collect();
    let observer = sessions[0];
    let mut replica = ClientReplica::with_policy(ReplicationPolicy::new(62).unwrap());
    let mut view = ClientView::default();
    let initial = replica
        .snapshot(&SpatialIndex::build(&world), observer)
        .unwrap();
    assert!(view.apply(&initial));
    assert!(replica.acknowledge(initial.tick));
    for &session in &sessions[1..] {
        world.leave(session).unwrap();
    }
    world.step();
    let recovery = replica
        .snapshot(&SpatialIndex::build(&world), observer)
        .unwrap();
    assert!(recovery.baseline.is_none());
    assert!(recovery.encoded_bytes() <= MAX_FULL_FRAME_BYTES);
    assert!(view.apply(&recovery));
    assert_eq!(view.entities().unwrap().len(), 1);
}

#[test]
fn distant_motion_uses_lower_cadence_without_losing_final_state() {
    let mut world = World::default();
    let observer = join(&mut world, 1, 0.0);
    let near = join(&mut world, 2, 10.0);
    let far = join(&mut world, 3, 150.0);
    let near_id = world.session(near).unwrap().entity;
    let far_id = world.session(far).unwrap().entity;
    let mut replica = ClientReplica::with_policy(ReplicationPolicy::default());
    let initial = replica
        .snapshot(&SpatialIndex::build(&world), observer)
        .unwrap();
    assert!(replica.acknowledge(initial.tick));
    for step in 1..=4 {
        move_all(&mut world, &[near, far], step);
        let snapshot = replica
            .snapshot(&SpatialIndex::build(&world), observer)
            .unwrap();
        assert!(snapshot.upserts.iter().any(|entity| entity.id == near_id));
        assert_eq!(
            snapshot.upserts.iter().any(|entity| entity.id == far_id),
            step == 4
        );
        assert!(replica.acknowledge(snapshot.tick));
    }
}
