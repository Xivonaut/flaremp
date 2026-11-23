use flare_core::{AccountId, CharacterId, ConnectionId, Input, Vec3, World};
use flare_sync::{ClientReplica, ClientView, SpatialIndex};

fn main() {
    let mut world = World::default();
    let a = world
        .join(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    let b = world
        .join(
            AccountId(2),
            ConnectionId(2),
            CharacterId(2),
            0,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .unwrap();
    let mut replicas = [ClientReplica::default(), ClientReplica::default()];
    let mut views = [ClientView::default(), ClientView::default()];
    for sequence in 1..=30 {
        world
            .move_input(
                a,
                Input {
                    sequence,
                    x: 1.0,
                    y: 0.0,
                },
            )
            .unwrap();
        world.step();
        let index = SpatialIndex::build(&world);
        for (i, session) in [a, b].into_iter().enumerate() {
            let snapshot = replicas[i].snapshot(&index, session).unwrap();
            assert!(views[i].apply(&snapshot));
            assert!(replicas[i].acknowledge(snapshot.tick));
        }
    }
    let a_entity = world.session(a).unwrap().entity;
    let position = views[1].entities().unwrap()[&a_entity].position;
    assert!((position.x - 6.0).abs() < 0.001);
    println!(
        "FLAREMP: two simulated clients synchronized at tick {}, player A = {:?}",
        world.tick(),
        position
    );
}
