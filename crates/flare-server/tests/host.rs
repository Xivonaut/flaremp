use flare_core::{
    AccountId, CharacterId, ConnectionId, EntityKind, Input, OwnedInput, Vec3, WorldError,
};
use flare_protocol::{decode_snapshot, encode_client, CodecError};
use flare_server::FrameError;
use flare_server::{
    Command, Host, HostError, LocalClient, COMMANDS_PER_SESSION_TICK, INPUT_CAPACITY,
    MAX_OUTPUT_BUDGET, OUTPUT_CAPACITY,
};
use flare_sync::{ClientView, ReplicationPolicy, MAX_DELTA_FRAME_BYTES, MAX_VISIBLE};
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

#[test]
fn explicit_capacity_scales_independent_budget_ceiling_without_changing_default() {
    use flare_core::PlayerCapacity;
    use flare_server::MAX_KEYFRAME_BUDGET;
    let c = PlayerCapacity::new(256).unwrap();
    assert_eq!(Host::default().player_capacity().get(), 128);
    assert!(Host::with_player_capacity(c)
        .with_output_budget(2 * MAX_OUTPUT_BUDGET)
        .is_ok());
    assert!(Host::with_player_capacity(c)
        .with_output_budget(2 * MAX_OUTPUT_BUDGET + 1)
        .is_err());
    assert!(Host::with_player_capacity(c)
        .with_keyframe_budget(2 * MAX_KEYFRAME_BUDGET)
        .is_ok());
    assert!(Host::with_player_capacity(c)
        .with_keyframe_budget(2 * MAX_KEYFRAME_BUDGET + 1)
        .is_err());
}

#[test]
fn aggregate_budget_bounds_all_frames_and_rotates_first_service() {
    for policy in [None, Some(ReplicationPolicy::default())] {
        let mut host = policy
            .map_or_else(Host::default, Host::with_replication_policy)
            .with_output_budget(MAX_DELTA_FRAME_BYTES)
            .unwrap();
        let clients: Vec<_> = (1..=4).map(|id| admit(&mut host, id)).collect();
        for _ in 0..MAX_VISIBLE - clients.len() {
            host.spawn_fixture_object(0, Vec3::default()).unwrap();
        }
        let mut views: Vec<_> = (0..clients.len()).map(|_| ClientView::default()).collect();
        let mut first_ticks = vec![0; clients.len()];
        for tick in 1..=12 {
            for client in &clients {
                client.try_submit(input(tick)).unwrap();
            }
            // Peer 2 was deferred at tick 1, so an ACK for that tick is impossible.
            if tick == 2 {
                clients[1].try_submit(Command::Acknowledge(1)).unwrap();
            }
            let report = host.tick_once().unwrap();
            assert_eq!(report.rejected, usize::from(tick == 2));
            assert_eq!(report.sent + report.budget_deferred, clients.len());
            assert_eq!(report.backpressure, 0);
            if tick <= 4 {
                assert_eq!(report.sent, 1);
            }
            let mut bytes = 0;
            let mut full_bytes = 0;
            for (i, client) in clients.iter().enumerate() {
                match client.try_receive_frame() {
                    Ok(frame) => {
                        let snapshot = decode_snapshot(&frame).unwrap();
                        assert_eq!(snapshot.tick, tick);
                        bytes += frame.len();
                        if snapshot.baseline.is_none() {
                            full_bytes += frame.len();
                        }
                        if first_ticks[i] == 0 {
                            first_ticks[i] = tick;
                        }
                        assert!(views[i].apply(&snapshot));
                        let own = host.world().session(client.session()).unwrap().entity;
                        assert_eq!(
                            views[i].entities().unwrap()[&own],
                            host.world().entities()[&own]
                        );
                        client.try_submit(Command::Acknowledge(tick)).unwrap();
                    }
                    Err(FrameError::Empty) => {}
                    Err(e) => panic!("unexpected receive: {e:?}"),
                }
            }
            assert_eq!(report.snapshot_bytes, bytes);
            assert_eq!(report.keyframe_bytes, full_bytes);
            assert!(bytes <= MAX_DELTA_FRAME_BYTES);
        }
        assert_eq!(first_ticks, [1, 2, 3, 4]);
        assert!(views.iter().all(|v| v.latest_tick().unwrap() >= 9));
    }
}

#[test]
fn aggregate_budget_is_validated_and_separates_full_slots_from_deferrals() {
    for bytes in [
        0,
        MAX_DELTA_FRAME_BYTES - 1,
        MAX_OUTPUT_BUDGET + 1,
        usize::MAX,
    ] {
        assert!(matches!(
            Host::default().with_output_budget(bytes),
            Err(HostError::InvalidOutputBudget)
        ));
    }
    assert!(Host::default()
        .with_output_budget(MAX_OUTPUT_BUDGET)
        .is_ok());
    let mut active = Host::default();
    let _endpoint = admit(&mut active, 9);
    assert!(matches!(
        active.with_output_budget(MAX_DELTA_FRAME_BYTES),
        Err(HostError::InvalidOutputBudget)
    ));
    let mut host = Host::default()
        .with_output_budget(MAX_DELTA_FRAME_BYTES)
        .unwrap();
    let clients: Vec<_> = (1..=3).map(|id| admit(&mut host, id)).collect();
    for _ in 0..MAX_VISIBLE - clients.len() {
        host.spawn_fixture_object(0, Vec3::default()).unwrap();
    }
    // Fill the first peer's queue while the others drain. Round-robin rotation
    // must not spend bytes on a blocked peer or consume a reservation on defer.
    for _ in 0..12 {
        let report = host.tick_once().unwrap();
        assert_eq!(
            report.sent + report.backpressure + report.budget_deferred,
            clients.len()
        );
        assert!(report.snapshot_bytes <= MAX_DELTA_FRAME_BYTES);
        for client in &clients[1..] {
            if let Ok(s) = client.try_receive() {
                client.try_submit(Command::Acknowledge(s.tick)).unwrap();
            }
        }
    }
    assert!(host.tick_once().unwrap().backpressure > 0);
    for _ in 0..OUTPUT_CAPACITY {
        clients[0].try_receive().unwrap();
    }
    assert_eq!(clients[0].try_receive(), Err(TryRecvError::Empty));
    let run = host.run(&AtomicBool::new(false), 3).unwrap();
    assert!(run.snapshot_bytes <= 3 * MAX_DELTA_FRAME_BYTES as u64);
    assert!(run.keyframe_bytes <= run.snapshot_bytes);
    assert!(run.budget_deferred > 0);
}

#[test]
fn aggregate_budget_cursor_survives_peer_removal_and_wraps() {
    let mut host = Host::default()
        .with_output_budget(MAX_DELTA_FRAME_BYTES)
        .unwrap();
    let a = admit(&mut host, 1);
    let b = admit(&mut host, 2);
    let c = admit(&mut host, 3);
    for _ in 0..MAX_VISIBLE - 3 {
        host.spawn_fixture_object(0, Vec3::default()).unwrap();
    }
    assert_eq!(host.tick_once().unwrap().sent, 1);
    let first = a.try_receive().unwrap();
    a.try_submit(Command::Acknowledge(first.tick)).unwrap();
    host.disconnect_fixture(b.session()).unwrap();
    assert_eq!(host.tick_once().unwrap().sent, 1);
    let third = c.try_receive().unwrap();
    assert_eq!(third.tick, 2);
    c.try_submit(Command::Acknowledge(third.tick)).unwrap();
    assert_eq!(host.tick_once().unwrap().sent, 1);
    assert_eq!(a.try_receive().unwrap().baseline, Some(first.tick));
}

#[test]
fn paced_budget_report_matches_exact_tick_sums_and_peaks() {
    fn fixture() -> (Host, Vec<LocalClient>) {
        let mut host = Host::default()
            .with_output_budget(MAX_DELTA_FRAME_BYTES)
            .unwrap();
        let clients = (1..=3).map(|id| admit(&mut host, id)).collect();
        for _ in 0..MAX_VISIBLE - 3 {
            host.spawn_fixture_object(0, Vec3::default()).unwrap();
        }
        (host, clients)
    }
    let (mut unpaced, _endpoints) = fixture();
    let ticks: Vec<_> = (0..8).map(|_| unpaced.tick_once().unwrap()).collect();
    let (mut paced, _endpoints) = fixture();
    let report = paced.run(&AtomicBool::new(false), 8).unwrap();
    assert_eq!(report.sent, ticks.iter().map(|t| t.sent as u64).sum());
    assert_eq!(
        report.budget_deferred,
        ticks.iter().map(|t| t.budget_deferred as u64).sum()
    );
    assert_eq!(
        report.replication_skipped,
        ticks.iter().map(|t| t.replication_skipped as u64).sum()
    );
    assert_eq!(
        report.snapshot_bytes,
        ticks.iter().map(|t| t.snapshot_bytes as u64).sum()
    );
    assert_eq!(
        report.keyframe_bytes,
        ticks.iter().map(|t| t.keyframe_bytes as u64).sum()
    );
    assert_eq!(
        report.max_snapshot_bytes,
        ticks.iter().map(|t| t.snapshot_bytes).max().unwrap()
    );
    assert_eq!(
        report.max_keyframe_bytes,
        ticks.iter().map(|t| t.keyframe_bytes).max().unwrap()
    );
    assert!(report.max_snapshot_bytes > 0 && report.max_snapshot_bytes <= MAX_DELTA_FRAME_BYTES);
    assert!(report.budget_deferred > 0 && report.replication_skipped > 0);
}

#[test]
fn full_only_ceiling_admits_five_dense_bootstrap_frames_in_64_kib() {
    let mut host = Host::default().with_output_budget(65_536).unwrap();
    let clients: Vec<_> = (1..=6).map(|id| admit(&mut host, id)).collect();
    for _ in 0..MAX_VISIBLE - clients.len() {
        host.spawn_fixture_object(0, Vec3::default()).unwrap();
    }
    let first = host.tick_once().unwrap();
    assert_eq!(first.sent, 5);
    assert_eq!(first.budget_deferred, 1);
    assert_eq!(first.snapshot_bytes, 5 * flare_sync::MAX_FULL_FRAME_BYTES);
    assert_eq!(first.keyframe_bytes, first.snapshot_bytes);
    for client in &clients[..5] {
        let snapshot = client.try_receive().unwrap();
        assert_eq!(snapshot.baseline, None);
        client
            .try_submit(Command::Acknowledge(snapshot.tick))
            .unwrap();
    }
    assert_eq!(clients[5].try_receive(), Err(TryRecvError::Empty));
    let next = host.tick_once().unwrap();
    assert!(next.snapshot_bytes <= 65_536);
    assert_eq!(clients[5].try_receive().unwrap().baseline, None);
}

fn input(sequence: u64) -> Command {
    Command::Input(Input {
        sequence,
        x: 1.0,
        y: 0.0,
    })
}

#[test]
fn movement_telemetry_distinguishes_accepted_commands_from_applied_latest_input() {
    let mut host = Host::default();
    let client = admit(&mut host, 1);
    client.try_submit(input(1)).unwrap();
    client.try_submit(input(2)).unwrap();
    client.try_submit(input(2)).unwrap();
    let first = host.tick_once().unwrap();
    assert_eq!(
        (
            first.commands,
            first.rejected,
            first.movement_accepted,
            first.movement_applied
        ),
        (3, 1, 2, 1)
    );
    let snapshot = client.try_receive().unwrap();
    assert_eq!(snapshot.last_input, 2);
    client
        .try_submit(Command::Acknowledge(snapshot.tick))
        .unwrap();
    let second = host.tick_once().unwrap();
    assert_eq!(
        (
            second.commands,
            second.rejected,
            second.movement_accepted,
            second.movement_applied
        ),
        (1, 0, 0, 0)
    );
    client.try_receive().unwrap();
    client.try_submit(input(3)).unwrap();
    let report = host.run(&AtomicBool::new(false), 3).unwrap();
    assert_eq!((report.movement_accepted, report.movement_applied), (1, 1));
}

#[test]
fn separate_keyframe_cap_rotates_bootstrap_but_does_not_block_established_deltas() {
    use flare_sync::MAX_FULL_FRAME_BYTES;
    for policy in [None, Some(ReplicationPolicy::default())] {
        let mut host = policy
            .map_or_else(Host::default, Host::with_replication_policy)
            .with_output_budget(65_536)
            .unwrap()
            .with_keyframe_budget(MAX_FULL_FRAME_BYTES)
            .unwrap();
        let clients: Vec<_> = (1..=3).map(|id| admit(&mut host, id)).collect();
        for _ in 0..MAX_VISIBLE - 3 {
            host.spawn_fixture_object(0, Vec3::default()).unwrap();
        }
        let mut views: Vec<_> = (0..3).map(|_| ClientView::default()).collect();
        for tick in 1..=3 {
            if tick == 2 {
                clients[1].try_submit(Command::Acknowledge(1)).unwrap();
            }
            let report = host.tick_once().unwrap();
            assert_eq!(report.sent, tick as usize);
            assert_eq!(report.keyframe_deferred, 3 - tick as usize);
            assert_eq!(report.budget_deferred, 0);
            assert_eq!(report.keyframe_bytes, MAX_FULL_FRAME_BYTES);
            assert_eq!(report.rejected, usize::from(tick == 2));
            for (i, client) in clients.iter().enumerate() {
                if i < tick as usize {
                    let snapshot = client.try_receive().unwrap();
                    assert_eq!(snapshot.baseline.is_none(), i + 1 == tick as usize);
                    assert!(views[i].apply(&snapshot));
                    client
                        .try_submit(Command::Acknowledge(snapshot.tick))
                        .unwrap();
                } else {
                    assert_eq!(client.try_receive(), Err(TryRecvError::Empty));
                }
            }
        }
        let report = host.tick_once().unwrap();
        assert_eq!(
            (report.sent, report.keyframe_bytes, report.keyframe_deferred),
            (3, 0, 0)
        );
    }
}

#[test]
fn keyframe_cap_is_validated_and_full_recovery_after_resync_remains_fair() {
    use flare_server::MAX_KEYFRAME_BUDGET;
    use flare_sync::MAX_FULL_FRAME_BYTES;
    for bytes in [
        0,
        MAX_FULL_FRAME_BYTES - 1,
        MAX_KEYFRAME_BUDGET + 1,
        usize::MAX,
    ] {
        assert!(matches!(
            Host::default().with_keyframe_budget(bytes),
            Err(HostError::InvalidKeyframeBudget)
        ));
    }
    assert!(Host::default()
        .with_keyframe_budget(MAX_KEYFRAME_BUDGET)
        .is_ok());
    let mut active = Host::default();
    let _endpoint = admit(&mut active, 9);
    assert!(matches!(
        active.with_keyframe_budget(MAX_FULL_FRAME_BYTES),
        Err(HostError::InvalidKeyframeBudget)
    ));
    let mut host = Host::default()
        .with_keyframe_budget(MAX_FULL_FRAME_BYTES)
        .unwrap();
    let clients: Vec<_> = (1..=2).map(|id| admit(&mut host, id)).collect();
    for _ in 0..MAX_VISIBLE - 2 {
        host.spawn_fixture_object(0, Vec3::default()).unwrap();
    }
    for _ in 0..2 {
        host.tick_once().unwrap();
        for client in &clients {
            if let Ok(s) = client.try_receive() {
                client.try_submit(Command::Acknowledge(s.tick)).unwrap();
            }
        }
    }
    for client in &clients {
        client.try_submit(Command::Resync).unwrap();
    }
    let first = host.tick_once().unwrap();
    assert_eq!((first.sent, first.keyframe_deferred), (1, 1));
    let fresh = clients[0].try_receive().unwrap();
    assert!(fresh.baseline.is_none());
    clients[0]
        .try_submit(Command::Acknowledge(fresh.tick))
        .unwrap();
    let next = host.tick_once().unwrap();
    assert_eq!((next.sent, next.keyframe_deferred), (2, 0));
    assert!(clients[1].try_receive().unwrap().baseline.is_none());
    assert!(clients[0].try_receive().unwrap().baseline.is_some());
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
        let (actual, phases) = profiled.tick_once_profiled().unwrap();
        assert_eq!(
            phases.replication,
            phases.replica.relevance
                + phases.replica.staging
                + phases.replica.selection
                + phases.replica.frame
                + phases.enqueue
                + phases.replication_other()
        );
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
    assert!(profile.samples.iter().all(|sample| {
        (33_333_333..=33_333_334).contains(&sample.deadline_budget.as_nanos())
            && sample.overrun != sample.deadline_excess.is_zero()
    }));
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
fn slow_consumer_can_resume_from_confirmed_baseline_after_skipped_generation() {
    let mut host = Host::default();
    let client = admit(&mut host, 1);
    host.tick_once().unwrap();
    let initial = client.try_receive().unwrap();
    let mut view = ClientView::default();
    assert!(view.apply(&initial));
    client
        .try_submit(Command::Acknowledge(initial.tick))
        .unwrap();
    for _ in 0..OUTPUT_CAPACITY {
        assert_eq!(host.tick_once().unwrap().sent, 1);
    }
    let blocked = host.tick_once().unwrap();
    assert_eq!(blocked.backpressure, 1);
    assert_eq!(blocked.replication_skipped, 1);
    for _ in 0..OUTPUT_CAPACITY {
        let queued = client.try_receive().unwrap();
        assert_eq!(queued.baseline, Some(initial.tick));
        assert!(view.apply(&queued));
    }
    assert_eq!(client.try_receive(), Err(TryRecvError::Empty));
    client.try_submit(Command::Acknowledge(4)).unwrap();
    let report = host.tick_once().unwrap();
    assert_eq!(report.rejected, 1);
    let recovered = client.try_receive().unwrap();
    assert_eq!(recovered.tick, 5);
    assert_eq!(recovered.baseline, Some(initial.tick));
    assert!(view.apply(&recovered));
}

#[test]
fn saturated_peer_skips_generation_without_blocking_fast_peer_or_confirming_unsent_ticks() {
    for policy in [None, Some(ReplicationPolicy::new(1024).unwrap())] {
        let mut host = policy.map_or_else(Host::default, Host::with_replication_policy);
        let slow = admit(&mut host, 1);
        let fast = admit(&mut host, 2);
        host.tick_once().unwrap();
        let initial = slow.try_receive().unwrap();
        let mut slow_view = ClientView::default();
        assert!(slow_view.apply(&initial));
        let mut fast_view = ClientView::default();
        let first = fast.try_receive().unwrap();
        assert!(fast_view.apply(&first));
        slow.try_submit(Command::Acknowledge(initial.tick)).unwrap();
        fast.try_submit(Command::Acknowledge(first.tick)).unwrap();
        for tick in 2..=10 {
            slow.try_submit(input(tick - 1)).unwrap();
            let report = host.tick_once().unwrap();
            assert_eq!(report.sent, if tick <= 3 { 2 } else { 1 });
            assert_eq!(report.replication_skipped, usize::from(tick > 3));
            assert_eq!(report.backpressure, report.replication_skipped);
            let snapshot = fast.try_receive().unwrap();
            assert_eq!(snapshot.tick, tick);
            assert!(fast_view.apply(&snapshot));
            fast.try_submit(Command::Acknowledge(snapshot.tick))
                .unwrap();
        }
        for tick in 2..=3 {
            let queued = slow.try_receive().unwrap();
            assert_eq!(queued.tick, tick);
            assert!(slow_view.apply(&queued));
        }
        assert_eq!(slow.try_receive(), Err(TryRecvError::Empty));
        // A delivered queued frame can be acknowledged, but a skipped tick cannot.
        slow.try_submit(Command::Acknowledge(3)).unwrap();
        slow.try_submit(Command::Acknowledge(10)).unwrap();
        let report = host.tick_once().unwrap();
        assert_eq!(report.rejected, 1);
        assert_eq!(report.sent, 2);
        assert_eq!(report.replication_skipped, 0);
        let newest = slow.try_receive().unwrap();
        assert_eq!(newest.tick, 11);
        assert_eq!(newest.baseline, Some(3));
        let own = host.world().session(slow.session()).unwrap().entity;
        assert!(newest.upserts.contains(&host.world().entities()[&own]));
        assert!(slow_view.apply(&newest));
        assert_eq!(
            slow_view.entities().unwrap()[&own],
            host.world().entities()[&own]
        );
        slow.try_submit(Command::Acknowledge(newest.tick)).unwrap();
        host.tick_once().unwrap();
        let delta = slow.try_receive().unwrap();
        assert_eq!(delta.baseline, Some(newest.tick));
        assert!(slow_view.apply(&delta));
    }
}

#[test]
fn long_pressure_and_explicit_resync_still_require_complete_recovery() {
    for policy in [None, Some(ReplicationPolicy::default())] {
        for explicit in [false, true] {
            let mut host = policy.map_or_else(Host::default, Host::with_replication_policy);
            let client = admit(&mut host, 1);
            host.tick_once().unwrap();
            let initial = client.try_receive().unwrap();
            client
                .try_submit(Command::Acknowledge(initial.tick))
                .unwrap();
            for _ in 0..OUTPUT_CAPACITY {
                assert_eq!(host.tick_once().unwrap().sent, 1);
            }
            let skip_ticks = if explicit { 1 } else { 40 };
            for _ in 0..skip_ticks {
                assert_eq!(host.tick_once().unwrap().replication_skipped, 1);
            }
            let mut latest_queued = initial.tick;
            for _ in 0..OUTPUT_CAPACITY {
                latest_queued = client.try_receive().unwrap().tick;
            }
            if explicit {
                client.try_submit(Command::Resync).unwrap();
            }
            // Even a genuinely delivered old frame cannot enable an expired
            // baseline; explicit resync invalidates all previously sent ACKs.
            client
                .try_submit(Command::Acknowledge(latest_queued))
                .unwrap();
            let report = host.tick_once().unwrap();
            assert_eq!(report.rejected, usize::from(explicit));
            let recovery = client.try_receive().unwrap();
            assert_eq!(recovery.baseline, None);
            assert!(ClientView::default().apply(&recovery));
            client
                .try_submit(Command::Acknowledge(recovery.tick))
                .unwrap();
            host.tick_once().unwrap();
            assert_eq!(client.try_receive().unwrap().baseline, Some(recovery.tick));
        }
    }
}

#[test]
fn pressure_recovery_respects_exact_baseline_age_boundary() {
    for policy in [None, Some(ReplicationPolicy::new(1024).unwrap())] {
        for age in [31, 32] {
            let mut host = policy.map_or_else(Host::default, Host::with_replication_policy);
            let client = admit(&mut host, 1);
            let mut view = ClientView::default();
            for tick in 1..=3 + age {
                client.try_submit(input(tick)).unwrap();
                let report = host.tick_once().unwrap();
                assert_eq!(report.movement_applied, 1);
                if tick == 1 {
                    let first = client.try_receive().unwrap();
                    assert!(view.apply(&first));
                    client.try_submit(Command::Acknowledge(1)).unwrap();
                } else if tick == 2 || tick == 3 {
                    assert_eq!(report.sent, 1);
                } else if tick < 3 + age {
                    assert_eq!(report.replication_skipped, 1);
                    if tick == 2 + age {
                        for queued_tick in 2..=3 {
                            let queued = client.try_receive().unwrap();
                            assert_eq!(queued.tick, queued_tick);
                            assert!(view.apply(&queued));
                        }
                        assert_eq!(client.try_receive(), Err(TryRecvError::Empty));
                        client.try_submit(Command::Acknowledge(3)).unwrap();
                    }
                } else {
                    assert_eq!(report.sent, 1);
                    assert_eq!(report.rejected, 0);
                    let recovered = client.try_receive().unwrap();
                    assert_eq!(recovered.tick, 3 + age);
                    assert_eq!(recovered.last_input, recovered.tick);
                    assert_eq!(recovered.baseline, (age < 32).then_some(3));
                    assert!(view.apply(&recovered));
                    let own = host.world().session(client.session()).unwrap().entity;
                    assert_eq!(view.entity(own), Some(&host.world().entities()[&own]));
                    client
                        .try_submit(Command::Acknowledge(recovered.tick))
                        .unwrap();
                }
            }
            host.tick_once().unwrap();
            let delta = client.try_receive().unwrap();
            assert_eq!(delta.baseline, Some(3 + age));
            assert!(view.apply(&delta));
        }
    }
}

#[test]
fn pressure_recovery_still_uses_full_frame_when_mandatory_removals_exceed_budget() {
    let mut host = Host::with_replication_policy(ReplicationPolicy::new(62).unwrap());
    let client = admit(&mut host, 1);
    let objects: Vec<_> = (0..8)
        .map(|_| host.spawn_fixture_object(0, Vec3::default()).unwrap())
        .collect();
    let mut view = ClientView::default();
    host.tick_once().unwrap();
    let initial = client.try_receive().unwrap();
    assert!(view.apply(&initial));
    client
        .try_submit(Command::Acknowledge(initial.tick))
        .unwrap();
    for _ in 0..OUTPUT_CAPACITY {
        assert_eq!(host.tick_once().unwrap().sent, 1);
    }
    assert_eq!(host.tick_once().unwrap().replication_skipped, 1);
    for _ in 0..OUTPUT_CAPACITY {
        let queued = client.try_receive().unwrap();
        assert!(view.apply(&queued));
        client
            .try_submit(Command::Acknowledge(queued.tick))
            .unwrap();
    }
    for object in objects {
        host.despawn_fixture_non_player(object).unwrap();
    }
    let report = host.tick_once().unwrap();
    assert_eq!(report.rejected, 0);
    let recovery = client.try_receive().unwrap();
    assert_eq!(recovery.baseline, None);
    assert!(view.apply(&recovery));
    assert_eq!(view.entities().unwrap().len(), 1);
}

#[test]
fn full_old_endpoint_does_not_consume_resumed_endpoint_slots_and_run_counts_skips() {
    let mut host = Host::default().with_reconnect_grace(20).unwrap();
    let old = admit(&mut host, 1);
    let session = old.session();
    for _ in 0..OUTPUT_CAPACITY {
        assert_eq!(host.tick_once().unwrap().sent, 1);
    }
    assert_eq!(host.tick_once().unwrap().replication_skipped, 1);
    host.disconnect_fixture(session).unwrap();
    assert_eq!(old.try_receive(), Err(TryRecvError::Disconnected));
    let new = host
        .resume_fixture(session, AccountId(1), CharacterId(1), ConnectionId(2))
        .unwrap();
    let tick = host.tick_once().unwrap();
    assert_eq!(tick.sent, 1);
    assert_eq!(tick.replication_skipped, 0);
    assert_eq!(new.try_receive().unwrap().baseline, None);
    let run = host.run(&AtomicBool::new(false), 5).unwrap();
    assert_eq!(run.replication_skipped, 3);
    assert_eq!(run.backpressure, 3);
}

#[test]
fn concurrent_snapshot_dequeues_and_reservations_preserve_delivery_accounting() {
    use std::sync::mpsc::sync_channel;
    use std::time::Duration;
    let mut host = Host::default();
    let client = admit(&mut host, 1);
    let (start_tx, start_rx) = sync_channel::<()>(1);
    let (done_tx, done_rx) = sync_channel(1);
    let mut sent = 0;
    let mut skipped = 0;
    let received = std::thread::scope(|scope| {
        let consumer = scope.spawn(move || {
            let mut ticks = Vec::new();
            for _ in 0..256 {
                start_rx.recv_timeout(Duration::from_secs(2)).unwrap();
                match client.try_receive() {
                    Ok(s) => ticks.push(s.tick),
                    Err(TryRecvError::Empty) => {}
                    Err(e) => panic!("unexpected receive: {e:?}"),
                }
                done_tx.send(()).unwrap();
            }
            // Main thread may still be completing the last tick. Wait for its explicit signal.
            start_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            for _ in 0..OUTPUT_CAPACITY {
                if let Ok(s) = client.try_receive() {
                    ticks.push(s.tick)
                }
            }
            assert_eq!(client.try_receive(), Err(TryRecvError::Empty));
            ticks
        });
        for _ in 0..256 {
            start_tx.send(()).unwrap();
            let tick = host.tick_once().unwrap();
            sent += tick.sent;
            skipped += tick.replication_skipped;
            done_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        }
        start_tx.send(()).unwrap();
        consumer.join().unwrap()
    });
    assert_eq!(sent + skipped, 256);
    assert_eq!(sent, received.len());
    assert!(sent > 0);
    assert!(received.windows(2).all(|pair| pair[0] < pair[1]));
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
