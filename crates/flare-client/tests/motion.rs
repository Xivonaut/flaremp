use flare_client::{
    InterpolationError, LeaseViewError, LeaseViewState, PredictionError, Predictor, RemoteScene,
    RemoteTrack, ResumeError, ResumedPresentation, MAX_PENDING_INPUTS, MAX_REMOTE_SAMPLES,
};
use flare_core::{
    AccountId, CharacterId, ConnectionId, Entity, EntityId, EntityKind, Input, OwnershipGeneration,
    Vec3, World, WORLD_LIMIT,
};
use flare_protocol::{LeaseView, LeaseViewEntry};
use flare_sync::{ClientView, Snapshot};

#[test]
fn owned_prediction_uses_committed_pose_and_fences_generation_and_omission() {
    use flare_client::{OwnedCorrection, OwnedPredictionError, OwnedPredictor};
    use flare_protocol::{LeasePoseEntry, LeasePoseView};
    let id = EntityId(2);
    let mut snapshot = Snapshot {
        tick: 1,
        baseline: None,
        last_input: 0,
        upserts: vec![
            entity(1, 0.0, 0),
            Entity {
                kind: EntityKind::Npc,
                ..entity(2, 0.0, 0)
            },
        ],
        removes: vec![],
    };
    let mut view = ClientView::default();
    assert!(view.apply(&snapshot));
    let mut leases = LeaseView {
        tick: 1,
        entries: vec![LeaseViewEntry {
            entity: id,
            generation: OwnershipGeneration(2),
            expires_at_tick: 10,
            last_applied_input: 0,
        }],
    };
    let mut poses = LeasePoseView {
        tick: 1,
        entries: vec![LeasePoseEntry {
            entity: id,
            dimension: 0,
            position: Vec3::default(),
        }],
    };
    let mut predictor = OwnedPredictor::new(id);
    assert_eq!(
        predictor.observe(&view, &leases, &poses),
        Ok(OwnedCorrection::Initialized)
    );
    let (command, position) = predictor.predict(&view, 1, input(1)).unwrap();
    assert_eq!(
        (command.entity, command.generation, position.x),
        (id, OwnershipGeneration(2), 0.2)
    );
    predictor.predict(&view, 2, input(2)).unwrap();
    snapshot.tick = 2;
    assert!(view.apply(&snapshot));
    assert_eq!(predictor.position(&view), None);
    assert_eq!(
        predictor.predict(&view, 2, input(3)),
        Err(OwnedPredictionError::Inactive)
    );
    leases.tick = 2;
    leases.entries[0].last_applied_input = 1;
    assert!(predictor.observe(&view, &leases, &poses).is_err());
    poses.tick = 2;
    poses.entries[0].position.x = 0.2;
    assert!(
        matches!(predictor.observe(&view,&leases,&poses),Ok(OwnedCorrection::Reconciled(c)) if c.replayed==1 && c.discarded==1)
    );
    assert_eq!(predictor.position(&view).unwrap().x, 0.4);
    assert_eq!(
        predictor.predict(&view, 10, input(3)),
        Err(OwnedPredictionError::Inactive)
    );
    snapshot.tick = 3;
    assert!(view.apply(&snapshot));
    leases.tick = 3;
    leases.entries[0].generation = OwnershipGeneration(3);
    leases.entries[0].last_applied_input = 0;
    poses.tick = 3;
    poses.entries[0].position.x = 1.0;
    assert_eq!(
        predictor.observe(&view, &leases, &poses),
        Ok(OwnedCorrection::Replaced { discarded: 1 })
    );
    assert_eq!(predictor.position(&view).unwrap().x, 1.0);
    assert_eq!(
        predictor.predict(&view, 3, input(1)).unwrap().0.generation,
        OwnershipGeneration(3)
    );
    snapshot.tick = 4;
    assert!(view.apply(&snapshot));
    leases.tick = 4;
    poses.tick = 4;
    let old_lease = leases.entries[0];
    let old_pose = poses.entries[0];
    leases.entries.clear();
    poses.entries.clear();
    assert_eq!(
        predictor.observe(&view, &leases, &poses),
        Ok(OwnedCorrection::Retired { discarded: 1 })
    );
    assert_eq!(predictor.position(&view), None);
    snapshot.tick = 5;
    assert!(view.apply(&snapshot));
    leases.tick = 5;
    poses.tick = 5;
    leases.entries.push(LeaseViewEntry {
        generation: OwnershipGeneration(2),
        ..old_lease
    });
    poses.entries.push(old_pose);
    assert_eq!(
        predictor.observe(&view, &leases, &poses),
        Err(OwnedPredictionError::RegressingLease)
    );
    leases.entries[0] = old_lease;
    assert_eq!(
        predictor.observe(&view, &leases, &poses),
        Ok(OwnedCorrection::Initialized)
    );
    assert_eq!(
        predictor.predict(&view, 5, input(1)),
        Err(OwnedPredictionError::Prediction(
            PredictionError::InvalidSequence
        ))
    );
    assert!(predictor.predict(&view, 5, input(2)).is_ok());
    assert_eq!(
        predictor.predict(&view, 5, input(3)),
        Err(OwnedPredictionError::InvalidSimulationTick)
    );
}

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
fn lease_view_state_replaces_complete_metadata_and_never_uses_unpaired_older_state() {
    let mut view = ClientView::default();
    let mut state = LeaseViewState::default();
    let mut snapshot = Snapshot {
        tick: 1,
        baseline: None,
        last_input: 0,
        upserts: vec![
            entity(1, 0.0, 0),
            Entity {
                kind: EntityKind::Vehicle,
                ..entity(2, 0.0, 0)
            },
        ],
        removes: vec![],
    };
    let lease = LeaseViewEntry {
        entity: EntityId(2),
        generation: OwnershipGeneration(2),
        expires_at_tick: 10,
        last_applied_input: 1,
    };
    assert!(view.apply(&snapshot));
    let first = LeaseView {
        tick: 1,
        entries: vec![lease],
    };
    assert_eq!(state.entries(&view), None);
    state.observe(&view, first.clone()).unwrap();
    assert_eq!(state.entries(&view), Some(&[lease][..]));
    assert_eq!(state.observe(&view, first), Err(LeaseViewError::Stale));
    snapshot.tick = 2;
    assert!(view.apply(&snapshot));
    assert_eq!(state.entries(&view), None);
    assert_eq!(
        state.observe(
            &view,
            LeaseView {
                tick: 3,
                entries: vec![lease]
            }
        ),
        Err(LeaseViewError::TickMismatch)
    );
    for bad in [
        LeaseViewEntry {
            generation: OwnershipGeneration(1),
            ..lease
        },
        LeaseViewEntry {
            last_applied_input: 0,
            ..lease
        },
        LeaseViewEntry {
            expires_at_tick: 11,
            ..lease
        },
    ] {
        assert_eq!(
            state.observe(
                &view,
                LeaseView {
                    tick: 2,
                    entries: vec![bad]
                }
            ),
            Err(LeaseViewError::RegressingLease)
        );
    }
    assert_eq!(
        state.observe(
            &view,
            LeaseView {
                tick: 2,
                entries: vec![LeaseViewEntry {
                    entity: EntityId(1),
                    ..lease
                }]
            }
        ),
        Err(LeaseViewError::InvalidEntity)
    );
    assert_eq!(
        state.observe(
            &view,
            LeaseView {
                tick: 2,
                entries: vec![LeaseViewEntry {
                    entity: EntityId(3),
                    ..lease
                }]
            }
        ),
        Err(LeaseViewError::InvalidEntity)
    );
    let renewed = LeaseViewEntry {
        generation: OwnershipGeneration(3),
        expires_at_tick: 15,
        last_applied_input: 0,
        ..lease
    };
    state
        .observe(
            &view,
            LeaseView {
                tick: 2,
                entries: vec![renewed],
            },
        )
        .unwrap();
    assert_eq!(state.entries(&view), Some(&[renewed][..]));
    snapshot.tick = 3;
    assert!(view.apply(&snapshot));
    state
        .observe(
            &view,
            LeaseView {
                tick: 3,
                entries: vec![],
            },
        )
        .unwrap();
    assert_eq!(state.entries(&view), Some(&[][..]));
    let reconnected = LeaseViewState::default();
    assert_eq!(reconnected.entries(&view), None);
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
