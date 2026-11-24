use flare_client::{CorrectionMode, RemoteScene, SmoothedPredictor, SmoothingPolicy};
use flare_core::{AccountId, CharacterId, ConnectionId, Input, Vec3, World};
use flare_sync::{ClientReplica, ClientView, SpatialIndex};
use std::time::Duration;

fn main() {
    let mut world = World::default();
    let own_session = world
        .join(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    let remote_session = world
        .join(
            AccountId(2),
            ConnectionId(2),
            CharacterId(2),
            0,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .unwrap();
    let own = world.session(own_session).unwrap().entity;
    let remote = world.session(remote_session).unwrap().entity;
    let mut predictor =
        SmoothedPredictor::new(world.entities()[&own], 0, 0, SmoothingPolicy::default()).unwrap();
    let mut scene = RemoteScene::new(own);
    let mut replica = ClientReplica::default();
    let mut view = ClientView::default();
    for sequence in 1..=3 {
        let input = Input {
            sequence,
            x: 1.0,
            y: 0.0,
        };
        predictor.predict(input).unwrap();
        world.move_input(own_session, input).unwrap();
        world.move_input(remote_session, input).unwrap();
        world.step();
        let snapshot = replica
            .snapshot(&SpatialIndex::build(&world), own_session)
            .unwrap();
        assert!(view.apply(&snapshot));
        predictor
            .reconcile(
                view.entities().unwrap()[&own],
                snapshot.tick,
                snapshot.last_input,
            )
            .unwrap();
        scene.sync(&view).unwrap();
        assert!(replica.acknowledge(snapshot.tick));
    }
    let interpolated = scene.track(remote).unwrap().sample_at(2, 0.5).unwrap();
    // Two locally predicted inputs coalesce into one server step. Prediction
    // immediately reconciles, but the visible correction blends for 120 ms.
    for sequence in 4..=5 {
        let input = Input {
            sequence,
            x: 1.0,
            y: 0.0,
        };
        predictor.predict(input).unwrap();
        world.move_input(own_session, input).unwrap();
    }
    world.step();
    let snapshot = replica
        .snapshot(&SpatialIndex::build(&world), own_session)
        .unwrap();
    assert!(view.apply(&snapshot));
    let before = predictor.render_position();
    let correction = predictor
        .reconcile(
            view.entities().unwrap()[&own],
            snapshot.tick,
            snapshot.last_input,
        )
        .unwrap();
    assert_eq!(correction.mode, CorrectionMode::Blended);
    assert_eq!(
        predictor.predicted_position(),
        world.entities()[&own].position
    );
    assert_eq!(predictor.render_position(), before);
    let midpoint = predictor.advance_frame(Duration::from_millis(60));
    predictor.advance_frame(Duration::from_millis(60));
    assert_eq!(predictor.render_position(), predictor.predicted_position());
    println!("FLAREMP local client fixture (no game or network): predicted_x={} display_before={} display_halfway={} display_settled={} remote_interpolated_x={}", predictor.predicted_position().x, before.x, midpoint.x, predictor.render_position().x, interpolated.x);
}
