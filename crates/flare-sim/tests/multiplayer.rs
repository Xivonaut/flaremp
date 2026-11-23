use flare_core::{AccountId, CharacterId, ConnectionId, Input, SessionId, Vec3, World, WorldError};
use flare_sync::{ClientReplica, ClientView, SpatialIndex};

fn join(world: &mut World, id: u64, dimension: u32, x: f32) -> SessionId {
    world.join(AccountId(id), ConnectionId(id), CharacterId(id), dimension, Vec3::new(x, 0.0, 0.0)).unwrap()
}

#[test]
fn movement_validation_and_duplicate_login() {
    let mut world = World::default();
    let a = join(&mut world, 1, 0, 0.0);
    assert_eq!(world.join(AccountId(1), ConnectionId(2), CharacterId(2), 0, Vec3::default()), Err(WorldError::DuplicateLogin));
    assert_eq!(world.move_input(a, Input { sequence: 1, x: f32::NAN, y: 0.0 }), Err(WorldError::InvalidInput));
    world.move_input(a, Input { sequence: 1, x: 1.0, y: 1.0 }).unwrap();
    assert_eq!(world.move_input(a, Input { sequence: 1, x: 0.0, y: 0.0 }), Err(WorldError::StaleInput));
    world.step();
    let position = world.entities()[&world.session(a).unwrap().entity].position;
    assert!((position.distance_squared(Vec3::default()).sqrt() - 0.2).abs() < 0.0001);
    world.step();
    assert_eq!(world.entities()[&world.session(a).unwrap().entity].position, position);
}

#[test]
fn streaming_dimensions_hysteresis_and_despawn() {
    let mut world = World::default();
    let observer = join(&mut world, 1, 0, 0.0);
    let remote = join(&mut world, 2, 0, 179.0);
    let other = join(&mut world, 3, 1, 0.0);
    let remote_id = world.session(remote).unwrap().entity;
    let other_id = world.session(other).unwrap().entity;
    let mut replica = ClientReplica::default();
    let mut view = ClientView::default();
    let first = replica.snapshot(&world, &SpatialIndex::build(&world), observer).unwrap();
    assert!(view.apply(&first));
    assert!(replica.acknowledge(first.tick));
    assert!(view.entities().unwrap().contains_key(&remote_id));
    assert!(!view.entities().unwrap().contains_key(&other_id));
    for sequence in 1..=30 {
        world.move_input(remote, Input { sequence, x: 1.0, y: 0.0 }).unwrap();
        world.step();
    }
    let next = replica.snapshot(&world, &SpatialIndex::build(&world), observer).unwrap();
    assert!(view.apply(&next));
    assert!(replica.acknowledge(next.tick));
    assert!(view.entities().unwrap().contains_key(&remote_id));
    world.leave(remote).unwrap();
    world.step();
    let removed = replica.snapshot(&world, &SpatialIndex::build(&world), observer).unwrap();
    assert!(removed.removes.contains(&remote_id));
    assert!(view.apply(&removed));
    assert!(!view.entities().unwrap().contains_key(&remote_id));
}

#[test]
fn lost_delta_does_not_corrupt_confirmed_baseline() {
    let mut world = World::default();
    let a = join(&mut world, 1, 0, 0.0);
    let mut replica = ClientReplica::default();
    let mut view = ClientView::default();
    let first = replica.snapshot(&world, &SpatialIndex::build(&world), a).unwrap();
    assert!(view.apply(&first));
    assert!(replica.acknowledge(first.tick));
    world.move_input(a, Input { sequence: 1, x: 1.0, y: 0.0 }).unwrap();
    world.step();
    let lost = replica.snapshot(&world, &SpatialIndex::build(&world), a).unwrap();
    world.move_input(a, Input { sequence: 2, x: 1.0, y: 0.0 }).unwrap();
    world.step();
    let latest = replica.snapshot(&world, &SpatialIndex::build(&world), a).unwrap();
    assert_eq!(latest.baseline, Some(first.tick));
    assert!(view.apply(&latest));
    assert!(!view.apply(&lost));
    assert!(replica.acknowledge(latest.tick));
    let id = world.session(a).unwrap().entity;
    assert_eq!(view.entities().unwrap()[&id], world.entities()[&id]);
}
