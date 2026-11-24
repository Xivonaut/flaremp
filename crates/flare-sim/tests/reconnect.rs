use flare_client::{
    CorrectionMode, PredictionError, ResumeError, ResumedPresentation, SmoothedPresentation,
    SmoothingPolicy,
};
use flare_core::*;
use flare_server::{Command, Host};
use flare_sync::ReplicationPolicy;

#[test]
fn reconnect_discards_active_render_offset_from_the_previous_endpoint() {
    let mut host = Host::default().with_reconnect_grace(30).unwrap();
    let client = host
        .admit_fixture(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    let session = client.session();
    let own = host.world().session(session).unwrap().entity;
    host.tick_once().unwrap();
    let first = client.try_receive().unwrap();
    let mut old =
        SmoothedPresentation::from_full_snapshot(own, &first, SmoothingPolicy::default()).unwrap();
    for sequence in 1..=2 {
        let input = Input {
            sequence,
            x: 1.0,
            y: 0.0,
        };
        old.predictor.predict(input).unwrap();
        client.try_submit(Command::Input(input)).unwrap();
    }
    client.try_submit(Command::Acknowledge(first.tick)).unwrap();
    host.tick_once().unwrap();
    let delta = client.try_receive().unwrap();
    assert!(old.view.apply(&delta));
    let result = old
        .predictor
        .reconcile(
            old.view.entities().unwrap()[&own],
            delta.tick,
            delta.last_input,
        )
        .unwrap();
    assert_eq!(result.mode, CorrectionMode::Blended);
    assert!(old.predictor.residual_distance() > 0.0);
    drop(client);
    host.tick_once().unwrap();
    let resumed = host
        .resume_fixture(session, AccountId(1), CharacterId(1), ConnectionId(2))
        .unwrap();
    host.tick_once().unwrap();
    let full = resumed.try_receive().unwrap();
    let fresh =
        SmoothedPresentation::from_full_snapshot(own, &full, SmoothingPolicy::default()).unwrap();
    assert_eq!(
        fresh.predictor.predicted_position(),
        host.world().entities()[&own].position
    );
    assert_eq!(
        fresh.predictor.render_position(),
        fresh.predictor.predicted_position()
    );
    assert_eq!(fresh.predictor.residual_distance(), 0.0);
    assert_eq!(fresh.predictor.acknowledged_sequence(), 2);
    assert_eq!(fresh.predictor.pending_count(), 0);
}

#[test]
fn reconnect_rebuilds_presentation_from_full_authoritative_snapshot() {
    let mut host = Host::with_replication_policy(ReplicationPolicy::default())
        .with_reconnect_grace(30)
        .unwrap();
    let client = host
        .admit_fixture(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    let session = client.session();
    let own = host.world().session(session).unwrap().entity;
    let remote = host
        .spawn_fixture_object(0, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    host.tick_once().unwrap();
    let first = client.try_receive().unwrap();
    let mut old = ResumedPresentation::from_full_snapshot(own, &first).unwrap();
    let move_input = |sequence| Input {
        sequence,
        x: 1.0,
        y: 0.0,
    };
    old.predictor.predict(move_input(1)).unwrap();
    client.try_submit(Command::Input(move_input(1))).unwrap();
    client.try_submit(Command::Acknowledge(first.tick)).unwrap();
    host.tick_once().unwrap();
    let delta = client.try_receive().unwrap();
    assert!(delta.baseline.is_some());
    assert!(matches!(
        ResumedPresentation::from_full_snapshot(own, &delta),
        Err(ResumeError::FullSnapshotRequired)
    ));
    assert!(old.view.apply(&delta));
    let entity = old.view.entities().unwrap()[&own];
    old.predictor
        .reconcile(entity, delta.tick, delta.last_input)
        .unwrap();
    old.predictor.predict(move_input(2)).unwrap();
    client.try_submit(Command::Input(move_input(2))).unwrap();
    assert_eq!(old.predictor.pending_count(), 1);
    drop(client);
    host.tick_once().unwrap();
    let new_client = host
        .resume_fixture(session, AccountId(1), CharacterId(1), ConnectionId(2))
        .unwrap();
    host.tick_once().unwrap();
    let full = new_client.try_receive().unwrap();
    assert_eq!(full.baseline, None);
    assert_eq!(full.last_input, 1);
    let mut presentation = ResumedPresentation::from_full_snapshot(own, &full).unwrap();
    assert_eq!(presentation.predictor.pending_count(), 0);
    assert_eq!(
        presentation.predictor.position(),
        host.world().entities()[&own].position
    );
    assert_eq!(presentation.predictor.position().x, 0.2);
    assert_eq!(presentation.scene.track(remote).unwrap().sample_count(), 1);
    assert_eq!(
        presentation.predictor.predict(move_input(1)),
        Err(PredictionError::InvalidSequence)
    );
    presentation.predictor.predict(move_input(2)).unwrap();
    new_client
        .try_submit(Command::Input(move_input(2)))
        .unwrap();
    new_client
        .try_submit(Command::Acknowledge(full.tick))
        .unwrap();
    host.tick_once().unwrap();
    let delta = new_client.try_receive().unwrap();
    assert_eq!(delta.baseline, Some(full.tick));
    assert!(presentation.view.apply(&delta));
    let entity = presentation.view.entities().unwrap()[&own];
    presentation
        .predictor
        .reconcile(entity, delta.tick, delta.last_input)
        .unwrap();
    assert_eq!(presentation.predictor.position().x, 0.4);
    assert_eq!(presentation.predictor.pending_count(), 0);
}

#[test]
fn simultaneous_reconnect_at_full_synthetic_capacity() {
    let mut host = Host::with_replication_policy(ReplicationPolicy::default())
        .with_reconnect_grace(10)
        .unwrap();
    let clients: Vec<_> = (1..=MAX_PLAYERS as u64)
        .map(|id| {
            host.admit_fixture(
                AccountId(id),
                ConnectionId(id),
                CharacterId(id),
                0,
                Vec3::new((id % 10) as f32, 0.0, 0.0),
            )
            .unwrap()
        })
        .collect();
    for i in MAX_PLAYERS..MAX_ENTITIES {
        host.spawn_fixture_object(0, Vec3::new((i % 100) as f32, (i / 100) as f32, 0.0))
            .unwrap();
    }
    let identities: Vec<_> = clients
        .iter()
        .map(|c| {
            let own = host.world().session(c.session()).unwrap().entity;
            (c.session(), own, host.world().entities()[&own].position)
        })
        .collect();
    assert_eq!(host.tick_once().unwrap().sent, MAX_PLAYERS);
    for client in &clients {
        client.try_receive().unwrap();
    }
    drop(clients);
    let report = host.tick_once().unwrap();
    assert_eq!(report.disconnected, MAX_PLAYERS);
    assert_eq!(report.expired, 0);
    assert_eq!(host.world().entities().len(), MAX_ENTITIES);
    let resumed: Vec<_> = identities
        .iter()
        .enumerate()
        .map(|(i, (session, own, position))| {
            let id = i as u64 + 1;
            let client = host
                .resume_fixture(
                    *session,
                    AccountId(id),
                    CharacterId(id),
                    ConnectionId(id + MAX_PLAYERS as u64),
                )
                .unwrap();
            assert_eq!(host.world().session(*session).unwrap().entity, *own);
            assert_eq!(host.world().entities()[own].position, *position);
            client
        })
        .collect();
    let report = host.tick_once().unwrap();
    assert_eq!(report.sent, MAX_PLAYERS);
    assert_eq!(report.backpressure, 0);
    assert_eq!(host.world().entities().len(), MAX_ENTITIES);
    for (client, (_, own, position)) in resumed.iter().zip(identities) {
        let snapshot = client.try_receive().unwrap();
        let presentation = ResumedPresentation::from_full_snapshot(own, &snapshot).unwrap();
        assert_eq!(
            presentation.predictor.position(),
            host.world().entities()[&own].position
        );
        assert_eq!(presentation.predictor.position(), position);
        assert_eq!(snapshot.baseline, None);
        assert_eq!(
            presentation.view.entities().unwrap().len(),
            flare_sync::MAX_VISIBLE
        );
    }
}
