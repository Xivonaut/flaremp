use flare_core::{AccountId, CharacterId, ConnectionId, EntityId, Input, SessionId, Vec3, World};
use flare_sync::{
    ClientReplica, ClientView, ReplicationPolicy, SpatialIndex, MAX_FULL_FRAME_BYTES,
    SNAPSHOT_FRAME_OVERHEAD, UPSERT_BYTES,
};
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
