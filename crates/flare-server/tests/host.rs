use flare_core::{
    AccountId, CharacterId, ConnectionId, EntityKind, Input, OwnedInput, Vec3, WorldError,
};
use flare_protocol::{decode_snapshot, encode_client, CodecError};
use flare_server::FrameError;
use flare_server::{
    Command, Host, HostError, LocalClient, COMMANDS_PER_SESSION_TICK, INPUT_CAPACITY,
    OUTPUT_CAPACITY,
};
use flare_sync::ClientView;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{TryRecvError, TrySendError};

fn admit(host: &mut Host, id: u64) -> LocalClient {
    host.admit_fixture(
        AccountId(id),
        ConnectionId(id),
        CharacterId(id),
        0,
        Vec3::default(),
    )
    .unwrap()
}

fn input(sequence: u64) -> Command {
    Command::Input(Input {
        sequence,
        x: 1.0,
        y: 0.0,
    })
}

#[test]
fn profiled_tick_preserves_unprofiled_reports_and_snapshots() {
    let mut normal = Host::default();
    let mut profiled = Host::default();
    let a = admit(&mut normal, 1);
    let b = admit(&mut profiled, 1);
    for seq in 1..=5 {
        a.try_submit(input(seq)).unwrap();
        b.try_submit(input(seq)).unwrap();
        let expected = normal.tick_once().unwrap();
        let (actual, _phases) = profiled.tick_once_profiled().unwrap();
        assert_eq!(actual, expected);
        let first = a.try_receive().unwrap();
        let second = b.try_receive().unwrap();
        assert_eq!(first, second);
        a.try_submit(Command::Acknowledge(first.tick)).unwrap();
        b.try_submit(Command::Acknowledge(second.tick)).unwrap();
    }
    profiled.shutdown();
    assert_eq!(profiled.tick_once_profiled(), Err(HostError::Stopped));
}

#[test]
fn paced_profile_has_one_bounded_sample_per_completed_tick() {
    let mut host = Host::default();
    let profile = host.run_profiled(&AtomicBool::new(false), 3, None).unwrap();
    assert_eq!(profile.run.ticks, 3);
    assert_eq!(profile.samples.len(), 3);
    assert_eq!(
        profile
            .samples
            .iter()
            .map(|sample| sample.tick)
            .collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert!(profile
        .samples
        .windows(2)
        .all(|pair| pair[0].started_at <= pair[1].started_at));
    assert_eq!(
        profile.samples.iter().map(|sample| sample.work).max(),
        Some(profile.run.max_tick_time)
    );
    assert_eq!(
        profile
            .samples
            .iter()
            .filter(|sample| sample.overrun)
            .count() as u64,
        profile.run.overruns
    );
    assert!(profile.run.elapsed >= profile.run.max_tick_time);
    assert_eq!(profile.checkpoints, None);
    assert_eq!(host.tick_once(), Err(HostError::Stopped));
}

#[test]
fn paced_profile_rejects_unbounded_limits_and_honors_preexisting_stop() {
    use flare_server::{checkpoint::CheckpointRunError, MAX_PROFILE_TICKS};
    let mut host = Host::default();
    assert!(matches!(
        host.run_profiled(&AtomicBool::new(false), 0, None),
        Err(CheckpointRunError::Host(HostError::InvalidProfileLimit))
    ));
    assert!(matches!(
        host.run_profiled(&AtomicBool::new(false), MAX_PROFILE_TICKS + 1, None),
        Err(CheckpointRunError::Host(HostError::InvalidProfileLimit))
    ));
    let profile = host.run_profiled(&AtomicBool::new(true), 3, None).unwrap();
    assert_eq!(profile.run.ticks, 0);
    assert!(profile.samples.is_empty());
    assert_eq!(host.tick_once(), Err(HostError::Stopped));
}

#[test]
fn local_endpoint_handover_fences_queued_commands_and_replicates_authoritative_motion() {
    let mut host = Host::default();
    let a = admit(&mut host, 1);
    let b = admit(&mut host, 2);
    let entity = host
        .spawn_fixture_dynamic(EntityKind::Vehicle, 0, Vec3::default())
        .unwrap();
    let initial = host.world().ownership(entity).unwrap();
    let first = host
        .assign_fixture_owner(entity, initial.generation, a.session(), 5)
        .unwrap();
    a.try_submit_owned(OwnedInput {
        entity,
        generation: first.generation,
        input: Input {
            sequence: 1,
            x: -1.0,
            y: 0.0,
        },
    })
    .unwrap();
    let second = host
        .assign_fixture_owner(entity, first.generation, b.session(), 5)
        .unwrap();
    b.try_submit_owned(OwnedInput {
        entity,
        generation: second.generation,
        input: Input {
            sequence: 1,
            x: 1.0,
            y: 0.0,
        },
    })
    .unwrap();
    let report = host.tick_once().unwrap();
    assert_eq!((report.commands, report.rejected, report.sent), (2, 1, 2));
    for client in [&a, &b] {
        let mut view = ClientView::default();
        assert!(view.apply(&client.try_receive().unwrap()));
        assert_eq!(view.entities().unwrap()[&entity].position.x, 0.2);
    }
    drop(b);
    host.tick_once().unwrap();
    assert_eq!(host.world().ownership(entity).unwrap().owner, None);
    host.shutdown();
    assert_eq!(
        host.despawn_fixture_non_player(entity),
        Err(HostError::Stopped)
    );
}

#[test]
fn independent_clients_receive_authoritative_snapshots() {
    let mut host = Host::default();
    let a = admit(&mut host, 1);
    let b = admit(&mut host, 2);
    let a_entity = host.world().session(a.session()).unwrap().entity;
    let mut view_a = ClientView::default();
    let mut view_b = ClientView::default();
    for sequence in 1..=30 {
        a.try_submit(input(sequence)).unwrap();
        let report = host.tick_once().unwrap();
        assert_eq!(report.sent, 2);
        for (client, view) in [(&a, &mut view_a), (&b, &mut view_b)] {
            let snapshot = client.try_receive().unwrap();
            assert!(view.apply(&snapshot));
            client
                .try_submit(Command::Acknowledge(snapshot.tick))
                .unwrap();
        }
    }
    assert!((view_b.entities().unwrap()[&a_entity].position.x - 6.0).abs() < 0.0001);
    assert_eq!(view_a.entities(), view_b.entities());
}

#[test]
fn local_frame_endpoints_round_trip_authoritative_updates() {
    let mut host = Host::default();
    let a = admit(&mut host, 1);
    let b = admit(&mut host, 2);
    let entity = host.world().session(a.session()).unwrap().entity;
    let mut observer = ClientView::default();
    assert_eq!(
        a.try_submit_frame(&[]),
        Err(FrameError::Codec(CodecError::Length))
    );
    for sequence in 1..=30 {
        let bytes = encode_client(input(sequence)).unwrap();
        a.try_submit_frame(&bytes).unwrap();
        let report = host.tick_once().unwrap();
        assert_eq!(report.rejected, 0);
        for client in [&a, &b] {
            let snapshot = decode_snapshot(&client.try_receive_frame().unwrap()).unwrap();
            if client.session() == b.session() {
                assert!(observer.apply(&snapshot));
            }
            client
                .try_submit_frame(&encode_client(Command::Acknowledge(snapshot.tick)).unwrap())
                .unwrap();
        }
    }
    assert!((observer.entities().unwrap()[&entity].position.x - 6.0).abs() < 0.0001);
    host.shutdown();
    assert_eq!(b.try_receive_frame(), Err(FrameError::Closed));
}

#[test]
fn bounded_command_processing_is_fair_and_rejects_invalid_inputs() {
    let mut host = Host::default();
    let a = admit(&mut host, 1);
    let b = admit(&mut host, 2);
    for sequence in 1..=INPUT_CAPACITY as u64 {
        a.try_submit(input(sequence)).unwrap();
    }
    assert!(matches!(
        a.try_submit(input(INPUT_CAPACITY as u64 + 1)),
        Err(TrySendError::Full(_))
    ));
    b.try_submit(Command::Input(Input {
        sequence: 1,
        x: f32::NAN,
        y: 0.0,
    }))
    .unwrap();
    b.try_submit(input(2)).unwrap();
    let report = host.tick_once().unwrap();
    assert_eq!(report.commands, COMMANDS_PER_SESSION_TICK + 2);
    assert_eq!(report.rejected, 1);
    assert_eq!(
        host.world()
            .session(a.session())
            .unwrap()
            .last_applied_input,
        COMMANDS_PER_SESSION_TICK as u64
    );
    assert_eq!(
        host.world()
            .session(b.session())
            .unwrap()
            .last_applied_input,
        2
    );
    for client in [&a, &b] {
        let entity = host.world().session(client.session()).unwrap().entity;
        assert!((host.world().entities()[&entity].position.x - 0.2).abs() < 0.0001);
    }
}

#[test]
fn slow_consumer_gets_full_snapshot_after_backpressure() {
    let mut host = Host::default();
    let client = admit(&mut host, 1);
    host.tick_once().unwrap();
    let initial = client.try_receive().unwrap();
    client
        .try_submit(Command::Acknowledge(initial.tick))
        .unwrap();
    for _ in 0..OUTPUT_CAPACITY {
        assert_eq!(host.tick_once().unwrap().sent, 1);
    }
    assert_eq!(host.tick_once().unwrap().backpressure, 1);
    for _ in 0..OUTPUT_CAPACITY {
        assert_eq!(client.try_receive().unwrap().baseline, Some(initial.tick));
    }
    assert_eq!(client.try_receive(), Err(TryRecvError::Empty));
    client.try_submit(Command::Acknowledge(4)).unwrap();
    let report = host.tick_once().unwrap();
    assert_eq!(report.rejected, 1);
    let recovered = client.try_receive().unwrap();
    assert_eq!(recovered.tick, 5);
    assert_eq!(recovered.baseline, None);
    assert!(ClientView::default().apply(&recovered));
}

#[test]
fn duplicate_admission_disconnect_and_shutdown() {
    let mut host = Host::default();
    let a = admit(&mut host, 1);
    assert!(matches!(
        host.admit_fixture(
            AccountId(1),
            ConnectionId(2),
            CharacterId(2),
            0,
            Vec3::default()
        ),
        Err(HostError::World(WorldError::DuplicateLogin))
    ));
    let session = a.session();
    drop(a);
    assert_eq!(host.tick_once().unwrap().disconnected, 1);
    assert!(host.world().session(session).is_none());
    let b = admit(&mut host, 2);
    host.shutdown();
    host.shutdown();
    assert!(host.world().entities().is_empty());
    assert_eq!(host.tick_once(), Err(HostError::Stopped));
    assert!(matches!(
        b.try_submit(input(1)),
        Err(TrySendError::Disconnected(_))
    ));
    assert_eq!(b.try_receive(), Err(TryRecvError::Disconnected));
    assert!(matches!(
        host.admit_fixture(
            AccountId(3),
            ConnectionId(3),
            CharacterId(3),
            0,
            Vec3::default()
        ),
        Err(HostError::Stopped)
    ));
}

#[test]
fn paced_run_respects_limit_and_preexisting_stop() {
    let mut host = Host::default();
    let report = host.run(&AtomicBool::new(false), 3).unwrap();
    assert_eq!(report.ticks, 3);
    assert_eq!(host.world().tick(), 3);
    assert_eq!(host.tick_once(), Err(HostError::Stopped));
    let mut stopped = Host::default();
    assert_eq!(stopped.run(&AtomicBool::new(true), 3).unwrap().ticks, 0);
    assert_eq!(stopped.tick_once(), Err(HostError::Stopped));
}
