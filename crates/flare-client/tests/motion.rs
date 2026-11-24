use flare_client::{
    InterpolationError, PredictionError, Predictor, RemoteScene, RemoteTrack, ResumeError,
    ResumedPresentation, MAX_PENDING_INPUTS, MAX_REMOTE_SAMPLES,
};
use flare_core::{
    AccountId, CharacterId, ConnectionId, Entity, EntityId, EntityKind, Input, Vec3, World,
    WORLD_LIMIT,
};
use flare_sync::{ClientView, Snapshot};

fn entity(id: u64, x: f32, dimension: u32) -> Entity {
    Entity {
        id: EntityId(id),
        kind: EntityKind::Player,
        dimension,
        position: Vec3::new(x, 0.0, 0.0),
    }
}

fn input(sequence: u64) -> Input {
    Input {
        sequence,
        x: 1.0,
        y: 0.0,
    }
}

#[test]
fn reconnect_presentation_rejects_invalid_full_state() {
    let mut snapshot = Snapshot {
        tick: 10,
        baseline: None,
        last_input: 5,
        upserts: vec![entity(2, 0.0, 0)],
        removes: vec![],
    };
    assert!(matches!(
        ResumedPresentation::from_full_snapshot(EntityId(1), &snapshot),
        Err(ResumeError::MissingOwnEntity)
    ));
    snapshot.upserts.push(entity(1, 0.0, 1));
    assert!(matches!(
        ResumedPresentation::from_full_snapshot(EntityId(1), &snapshot),
        Err(ResumeError::InvalidView)
    ));
    snapshot.upserts[0].dimension = 1;
    snapshot.upserts.push(entity(1, 0.0, 1));
    assert!(matches!(
        ResumedPresentation::from_full_snapshot(EntityId(1), &snapshot),
        Err(ResumeError::InvalidView)
    ));
    snapshot.upserts.pop();
    snapshot.upserts[0].position.x = f32::NAN;
    assert!(matches!(
        ResumedPresentation::from_full_snapshot(EntityId(1), &snapshot),
        Err(ResumeError::Interpolation(
            InterpolationError::InvalidEntity
        ))
    ));
}

#[test]
fn delayed_ack_replays_only_pending_inputs_using_authoritative_motion() {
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
    let own = world.session(session).unwrap().entity;
    let mut predictor = Predictor::new(world.entities()[&own], 0, 0).unwrap();
    for sequence in 1..=3 {
        predictor.predict(input(sequence)).unwrap();
    }
    let predicted = predictor.position();
    world.move_input(session, input(1)).unwrap();
    world.step();
    let correction = predictor.reconcile(world.entities()[&own], 1, 1).unwrap();
    assert_eq!(correction.discarded, 1);
    assert_eq!(correction.replayed, 2);
    assert_eq!(predictor.position(), predicted);
    // The host coalesces two accepted inputs into one fixed simulation step.
    world.move_input(session, input(2)).unwrap();
    world.move_input(session, input(3)).unwrap();
    world.step();
    let correction = predictor.reconcile(world.entities()[&own], 2, 3).unwrap();
    assert_eq!(correction.discarded, 2);
    assert_eq!(correction.replayed, 0);
    assert!((correction.distance - 0.2).abs() < 0.0001);
    assert_eq!(predictor.position(), world.entities()[&own].position);
}

#[test]
fn prediction_rejects_stale_or_invalid_state_without_mutation() {
    let mut predictor = Predictor::new(entity(1, 0.0, 0), 10, 1).unwrap();
    predictor.predict(input(2)).unwrap();
    let position = predictor.position();
    assert_eq!(
        predictor.predict(input(2)),
        Err(PredictionError::InvalidSequence)
    );
    assert_eq!(
        predictor.reconcile(entity(1, 0.0, 0), 10, 1),
        Err(PredictionError::StaleSnapshot)
    );
    assert_eq!(
        predictor.reconcile(entity(1, 0.0, 0), 11, 3),
        Err(PredictionError::InvalidAcknowledgement)
    );
    assert_eq!(
        predictor.reconcile(entity(2, 0.0, 0), 11, 2),
        Err(PredictionError::InvalidEntity)
    );
    assert_eq!(predictor.position(), position);
    assert_eq!(predictor.pending_count(), 1);
}

#[test]
fn bounded_prediction_history_and_dimension_discontinuity() {
    let mut predictor = Predictor::new(entity(1, WORLD_LIMIT, 0), 0, 0).unwrap();
    for sequence in 1..=MAX_PENDING_INPUTS as u64 {
        predictor.predict(input(sequence)).unwrap();
    }
    assert_eq!(predictor.position().x, WORLD_LIMIT);
    assert_eq!(
        predictor.predict(input(MAX_PENDING_INPUTS as u64 + 1)),
        Err(PredictionError::HistoryFull)
    );
    let correction = predictor.reconcile(entity(1, 5.0, 2), 1, 4).unwrap();
    assert!(correction.dimension_changed);
    assert_eq!(correction.discarded, MAX_PENDING_INPUTS);
    assert_eq!(predictor.pending_count(), 0);
    assert_eq!(predictor.position().x, 5.0);
    predictor
        .predict(input(MAX_PENDING_INPUTS as u64 + 1))
        .unwrap();
}

#[test]
fn interpolation_is_bounded_and_holds_without_extrapolation() {
    let mut track = RemoteTrack::new(entity(1, 0.0, 0), 10).unwrap();
    track.push(entity(1, 2.0, 0), 12).unwrap();
    assert_eq!(track.sample_at(10, 0.5).unwrap().x, 0.5);
    assert_eq!(track.sample_at(11, 0.5).unwrap().x, 1.5);
    assert_eq!(track.sample_at(1, 0.0).unwrap().x, 0.0);
    assert_eq!(track.sample_at(99, 0.0).unwrap().x, 2.0);
    assert_eq!(
        track.push(entity(1, 9.0, 0), 11),
        Err(InterpolationError::StaleSample)
    );
    assert_eq!(
        track.sample_at(12, f32::NAN),
        Err(InterpolationError::InvalidFraction)
    );
    for tick in 13..=100 {
        track.push(entity(1, tick as f32, 0), tick).unwrap();
    }
    assert_eq!(track.sample_count(), MAX_REMOTE_SAMPLES);
    track.push(entity(1, 500.0, 1), 101).unwrap();
    assert_eq!(track.sample_count(), 1);
    assert_eq!(track.sample_at(100, 0.5).unwrap().x, 500.0);
}

#[test]
fn remote_scene_tracks_only_visible_changes_and_removes_departed_entities() {
    let own = entity(1, 0.0, 0);
    let remote = entity(2, 1.0, 0);
    let mut view = ClientView::default();
    let mut scene = RemoteScene::new(own.id);
    assert!(view.apply(&Snapshot {
        tick: 1,
        baseline: None,
        last_input: 0,
        upserts: vec![own, remote],
        removes: vec![]
    }));
    scene.sync(&view).unwrap();
    assert_eq!(scene.track_count(), 1);
    assert!(scene.track(own.id).is_none());
    assert!(view.apply(&Snapshot {
        tick: 2,
        baseline: Some(1),
        last_input: 0,
        upserts: vec![],
        removes: vec![]
    }));
    scene.sync(&view).unwrap();
    assert_eq!(scene.track(remote.id).unwrap().sample_count(), 1);
    assert!(view.apply(&Snapshot {
        tick: 3,
        baseline: Some(2),
        last_input: 0,
        upserts: vec![entity(2, 3.0, 0)],
        removes: vec![]
    }));
    scene.sync(&view).unwrap();
    assert_eq!(
        scene.track(remote.id).unwrap().sample_at(2, 0.0).unwrap().x,
        2.0
    );
    assert!(view.apply(&Snapshot {
        tick: 4,
        baseline: Some(3),
        last_input: 0,
        upserts: vec![],
        removes: vec![remote.id]
    }));
    scene.sync(&view).unwrap();
    assert_eq!(scene.track_count(), 0);
}

#[test]
fn interpolation_holds_across_long_sample_gaps() {
    let mut track = RemoteTrack::new(entity(1, 1.0, 0), 1).unwrap();
    track.push(entity(1, 9.0, 0), 20).unwrap();
    assert_eq!(track.sample_at(19, 0.9).unwrap().x, 1.0);
    assert_eq!(track.sample_at(20, 0.0).unwrap().x, 9.0);
}
