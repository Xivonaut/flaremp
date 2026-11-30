use flare_core::{
    AccountId, CharacterId, ConnectionId, EntityId, EntityKind, Input, OwnedInput,
    OwnershipGeneration, Vec3, MAX_ENTITIES, MAX_PLAYERS,
};
use flare_protocol::{
    decode_snapshot, encode_client, encode_owned_input,
    negotiation::{
        decode_accept, encode_offer, NegotiationError, Offer, CAP_OWNED_INPUT, CORE_CAPABILITIES,
    },
    record::{encode_record, RecordDecoder, RecordError, RecordKind},
    CodecError,
};
use flare_server::{
    framed::{FramedAdmissionError, FramedLocalClient, StreamError, SubmitProgress, SubmitState},
    Command, FrameError, Host, INPUT_CAPACITY,
};
use flare_sync::ClientView;

fn admit(host: &mut Host, id: u64) -> FramedLocalClient {
    let offer = Offer::default();
    let (client, accepted) = host
        .admit_framed_fixture(
            &encode_offer(offer).unwrap(),
            AccountId(id),
            ConnectionId(id),
            CharacterId(id),
            0,
            Vec3::default(),
        )
        .unwrap();
    assert_eq!(
        decode_accept(offer, &accepted).unwrap().capabilities,
        CORE_CAPABILITIES
    );
    client
}

fn admit_owned(host: &mut Host, id: u64) -> FramedLocalClient {
    let offer = Offer {
        optional: CAP_OWNED_INPUT,
        ..Offer::default()
    };
    let (client, accepted) = host
        .admit_framed_fixture(
            &encode_offer(offer).unwrap(),
            AccountId(id),
            ConnectionId(id),
            CharacterId(id),
            0,
            Vec3::default(),
        )
        .unwrap();
    assert_eq!(
        decode_accept(offer, &accepted).unwrap().capabilities,
        CORE_CAPABILITIES | CAP_OWNED_INPUT
    );
    client
}

fn owned_record(
    entity: EntityId,
    generation: OwnershipGeneration,
    sequence: u64,
    x: f32,
) -> Vec<u8> {
    let input = OwnedInput {
        entity,
        generation,
        input: Input {
            sequence,
            x,
            y: 0.0,
        },
    };
    encode_record(
        RecordKind::ClientWithOwnership,
        &encode_owned_input(input).unwrap(),
    )
    .unwrap()
}

fn record(command: Command) -> Vec<u8> {
    encode_record(RecordKind::Client, &encode_client(command).unwrap()).unwrap()
}

fn input(sequence: u64) -> Command {
    Command::Input(Input {
        sequence,
        x: 1.0,
        y: 0.0,
    })
}

fn snapshot(client: &FramedLocalClient) -> flare_sync::Snapshot {
    let record = client.try_receive_record().unwrap();
    let mut decoder = RecordDecoder::new(RecordKind::Server);
    let progress = decoder.push(&record).unwrap();
    assert_eq!(progress.consumed, record.len());
    decode_snapshot(&progress.payload.unwrap()).unwrap()
}

#[test]
fn negotiated_owned_inputs_use_authoritative_generation_and_session_fences() {
    let mut host = Host::default();
    let mut a = admit_owned(&mut host, 1);
    let mut b = admit_owned(&mut host, 2);
    let entity = host
        .spawn_fixture_dynamic(EntityKind::Vehicle, 0, Vec3::default())
        .unwrap();
    let initial = host.world().ownership(entity).unwrap();
    let first = host
        .assign_fixture_owner(entity, initial.generation, a.session(), 5)
        .unwrap();
    let bytes = owned_record(entity, first.generation, 1, 1.0);
    assert_eq!(
        a.push_client_bytes(&bytes[..7]).unwrap().state,
        SubmitState::NeedMore
    );
    assert_eq!(
        a.push_client_bytes(&bytes[7..]).unwrap().state,
        SubmitState::Submitted
    );
    let report = host.tick_once().unwrap();
    assert_eq!((report.commands, report.rejected, report.sent), (1, 0, 2));
    assert_eq!(host.world().entities()[&entity].position.x, 0.2);
    for client in [&a, &b] {
        assert!(snapshot(client)
            .upserts
            .iter()
            .any(|e| e.id == entity && e.position.x == 0.2));
    }
    a.push_client_bytes(&owned_record(entity, first.generation, 2, 1.0))
        .unwrap();
    let second = host
        .assign_fixture_owner(entity, first.generation, b.session(), 5)
        .unwrap();
    a.push_client_bytes(&owned_record(entity, second.generation, 1, 1.0))
        .unwrap();
    b.push_client_bytes(&owned_record(entity, second.generation, 1, -1.0))
        .unwrap();
    b.push_client_bytes(&owned_record(entity, second.generation, 1, 1.0))
        .unwrap();
    let report = host.tick_once().unwrap();
    assert_eq!((report.commands, report.rejected, report.sent), (4, 3, 2));
    assert_eq!(
        host.world().ownership(entity).unwrap().last_applied_input,
        1
    );
    assert_eq!(host.world().entities()[&entity].position.x, 0.0);
    for client in [&a, &b] {
        assert!(snapshot(client)
            .upserts
            .iter()
            .any(|e| e.id == entity && e.position.x == 0.0));
    }
    let revoked = host
        .revoke_fixture_owner(entity, second.generation)
        .unwrap();
    b.push_client_bytes(&owned_record(entity, second.generation, 2, 1.0))
        .unwrap();
    let report = host.tick_once().unwrap();
    assert_eq!((report.commands, report.rejected), (1, 1));
    assert_eq!(host.world().ownership(entity).unwrap(), revoked);
    assert_eq!(host.world().entities()[&entity].position.x, 0.0);
}

#[test]
fn core_only_endpoint_never_admits_optional_owned_record() {
    let mut host = Host::default();
    let mut legacy = admit(&mut host, 1);
    let session = legacy.session();
    let entity = host
        .spawn_fixture_dynamic(EntityKind::Npc, 0, Vec3::default())
        .unwrap();
    let lease = host
        .assign_fixture_owner(
            entity,
            host.world().ownership(entity).unwrap().generation,
            session,
            5,
        )
        .unwrap();
    let bytes = owned_record(entity, lease.generation, 1, 1.0);
    // The legacy record decoder rejects the length prefix before any body is admitted.
    assert_eq!(
        legacy.push_client_bytes(&bytes[..4]),
        Err(StreamError::Record(RecordError::Length))
    );
    assert_eq!(
        legacy.push_client_bytes(&bytes[4..]),
        Err(StreamError::Closed)
    );
    let report = host.tick_once().unwrap();
    assert_eq!((report.commands, report.disconnected), (0, 1));
    assert_eq!(host.world().entities()[&entity].position.x, 0.0);
    assert_eq!(host.world().ownership(entity).unwrap().owner, None);
}

#[test]
fn resumed_endpoint_renegotiates_optional_ownership_records() {
    let mut host = Host::default().with_reconnect_grace(6).unwrap();
    let mut old = admit_owned(&mut host, 1);
    let session = old.session();
    let entity = host
        .spawn_fixture_dynamic(EntityKind::Npc, 0, Vec3::default())
        .unwrap();
    let first = host
        .assign_fixture_owner(
            entity,
            host.world().ownership(entity).unwrap().generation,
            session,
            5,
        )
        .unwrap();
    host.disconnect_fixture(session).unwrap();
    assert_eq!(host.world().ownership(entity).unwrap().owner, None);
    let offer = Offer::default();
    let (mut resumed, answer) = host
        .resume_framed_fixture(
            &encode_offer(offer).unwrap(),
            session,
            AccountId(1),
            CharacterId(1),
            ConnectionId(2),
        )
        .unwrap();
    assert_eq!(
        decode_accept(offer, &answer).unwrap().capabilities,
        CORE_CAPABILITIES
    );
    let second = host
        .assign_fixture_owner(
            entity,
            host.world().ownership(entity).unwrap().generation,
            session,
            5,
        )
        .unwrap();
    assert_ne!(first.generation, second.generation);
    assert_eq!(
        old.push_client_bytes(&owned_record(entity, first.generation, 1, 1.0)),
        Err(StreamError::Frame(FrameError::Closed))
    );
    assert_eq!(
        resumed.push_client_bytes(&owned_record(entity, second.generation, 1, 1.0)),
        Err(StreamError::Record(RecordError::Length))
    );
    let report = host.tick_once().unwrap();
    assert_eq!((report.commands, report.disconnected), (0, 1));
    assert_eq!(host.world().entities()[&entity].position.x, 0.0);
}

#[test]
fn owned_record_uses_same_bounded_pending_mailbox_and_ordered_retry() {
    let mut host = Host::default();
    let mut client = admit_owned(&mut host, 1);
    let entity = host
        .spawn_fixture_dynamic(EntityKind::Npc, 0, Vec3::default())
        .unwrap();
    let lease = host
        .assign_fixture_owner(
            entity,
            host.world().ownership(entity).unwrap().generation,
            client.session(),
            30,
        )
        .unwrap();
    for sequence in 1..=INPUT_CAPACITY as u64 {
        assert_eq!(
            client
                .push_client_bytes(&owned_record(entity, lease.generation, sequence, 0.0))
                .unwrap()
                .state,
            SubmitState::Submitted
        );
    }
    let pending = owned_record(entity, lease.generation, INPUT_CAPACITY as u64 + 1, 0.0);
    let progress = client.push_client_bytes(&pending).unwrap();
    assert_eq!(
        progress,
        SubmitProgress {
            consumed: pending.len(),
            state: SubmitState::Backpressure
        }
    );
    let next = record(input(1));
    assert_eq!(
        client.push_client_bytes(&next).unwrap(),
        SubmitProgress {
            consumed: 0,
            state: SubmitState::Backpressure
        }
    );
    let report = host.tick_once().unwrap();
    assert_eq!(
        (report.commands, report.rejected),
        (flare_server::COMMANDS_PER_SESSION_TICK, 0)
    );
    snapshot(&client);
    assert_eq!(
        client.push_client_bytes(&next).unwrap(),
        SubmitProgress {
            consumed: 0,
            state: SubmitState::Submitted
        }
    );
    assert_eq!(
        client.push_client_bytes(&next).unwrap(),
        SubmitProgress {
            consumed: next.len(),
            state: SubmitState::Submitted
        }
    );
    for _ in 0..4 {
        let report = host.tick_once().unwrap();
        assert_eq!(report.rejected, 0);
        snapshot(&client);
    }
    assert_eq!(
        host.world().ownership(entity).unwrap().last_applied_input,
        INPUT_CAPACITY as u64 + 1
    );
    assert_eq!(
        host.world()
            .session(client.session())
            .unwrap()
            .last_applied_input,
        1
    );
    assert_eq!(client.finish_input(), Ok(false));
}

#[test]
fn pending_owned_record_is_revalidated_after_generation_change() {
    let mut host = Host::default();
    let mut client = admit_owned(&mut host, 1);
    let entity = host
        .spawn_fixture_dynamic(EntityKind::Npc, 0, Vec3::default())
        .unwrap();
    let initial = host.world().ownership(entity).unwrap();
    let first = host
        .assign_fixture_owner(entity, initial.generation, client.session(), 30)
        .unwrap();
    for sequence in 1..=INPUT_CAPACITY as u64 {
        client
            .push_client_bytes(&owned_record(entity, first.generation, sequence, 1.0))
            .unwrap();
    }
    let pending = owned_record(entity, first.generation, INPUT_CAPACITY as u64 + 1, 1.0);
    assert_eq!(
        client.push_client_bytes(&pending).unwrap().state,
        SubmitState::Backpressure
    );
    let second = host
        .assign_fixture_owner(entity, first.generation, client.session(), 30)
        .unwrap();
    let mut rejected = host.tick_once().unwrap().rejected;
    snapshot(&client);
    assert_eq!(host.world().entities()[&entity].position.x, 0.0);
    let current = owned_record(entity, second.generation, 1, -1.0);
    assert_eq!(
        client.push_client_bytes(&current).unwrap(),
        SubmitProgress {
            consumed: 0,
            state: SubmitState::Submitted
        }
    );
    assert_eq!(
        client.push_client_bytes(&current).unwrap(),
        SubmitProgress {
            consumed: current.len(),
            state: SubmitState::Submitted
        }
    );
    for _ in 0..4 {
        rejected += host.tick_once().unwrap().rejected;
        snapshot(&client);
    }
    assert_eq!(rejected, INPUT_CAPACITY + 1);
    assert_eq!(
        host.world().ownership(entity).unwrap().last_applied_input,
        1
    );
    assert_eq!(host.world().entities()[&entity].position.x, -0.2);
}

#[test]
fn framed_resume_revalidates_compatibility_before_changing_suspended_session() {
    let mut host = Host::default().with_reconnect_grace(6).unwrap();
    let mut old = admit(&mut host, 1);
    let session = old.session();
    old.push_client_bytes(&record(input(1))).unwrap();
    host.tick_once().unwrap();
    let initial = snapshot(&old);
    host.disconnect_fixture(session).unwrap();
    let deadline = host.reconnect_deadline(session).unwrap();
    let invalid = encode_offer(Offer {
        minimum_version: 2,
        maximum_version: 2,
        ..Offer::default()
    })
    .unwrap();
    assert!(matches!(
        host.resume_framed_fixture(
            &invalid,
            session,
            AccountId(1),
            CharacterId(1),
            ConnectionId(2)
        ),
        Err(FramedAdmissionError::Negotiation(
            NegotiationError::NoCommonVersion
        ))
    ));
    assert_eq!(host.reconnect_deadline(session), Some(deadline));
    assert!(!host.world().session(session).unwrap().connected);
    let valid = encode_offer(Offer::default()).unwrap();
    let (mut new, accepted) = host
        .resume_framed_fixture(
            &valid,
            session,
            AccountId(1),
            CharacterId(1),
            ConnectionId(2),
        )
        .unwrap();
    decode_accept(Offer::default(), &accepted).unwrap();
    assert_eq!(new.session(), session);
    assert_eq!(host.reconnect_deadline(session), None);
    assert!(old.push_client_bytes(&record(input(2))).is_err());
    new.push_client_bytes(&record(input(2))).unwrap();
    host.tick_once().unwrap();
    let fresh = snapshot(&new);
    assert_eq!(fresh.baseline, None);
    assert_eq!(fresh.last_input, initial.last_input + 1);
}

#[test]
fn independently_negotiated_local_clients_exchange_fragmented_and_coalesced_frames() {
    let mut host = Host::default();
    let mut a = admit(&mut host, 1);
    let mut b = admit(&mut host, 2);
    let player = host.world().session(a.session()).unwrap().entity;
    let mut view_a = ClientView::default();
    let mut view_b = ClientView::default();
    for tick in 1..=30 {
        let bytes = record(input(tick));
        for byte in &bytes[..bytes.len() - 1] {
            assert_eq!(
                a.push_client_bytes(&[*byte]).unwrap(),
                SubmitProgress {
                    consumed: 1,
                    state: SubmitState::NeedMore
                }
            );
        }
        assert_eq!(
            a.push_client_bytes(&bytes[bytes.len() - 1..])
                .unwrap()
                .state,
            SubmitState::Submitted
        );
        let report = host.tick_once().unwrap();
        assert_eq!(report.rejected, 0);
        let first = snapshot(&a);
        let second = snapshot(&b);
        if tick > 1 {
            assert_eq!(first.baseline, None);
            assert_eq!(second.baseline, Some(tick - 1));
        }
        assert!(view_a.apply(&first));
        assert!(view_b.apply(&second));
        assert_eq!(view_a.entities(), view_b.entities());
        let ack = record(Command::Acknowledge(first.tick));
        let mut combined = ack.clone();
        combined.extend(record(Command::Resync));
        let progress = a.push_client_bytes(&combined).unwrap();
        assert_eq!(progress.consumed, ack.len());
        assert_eq!(progress.state, SubmitState::Submitted);
        assert_eq!(
            a.push_client_bytes(&combined[progress.consumed..])
                .unwrap()
                .state,
            SubmitState::Submitted
        );
        assert_eq!(
            b.push_client_bytes(&record(Command::Acknowledge(second.tick)))
                .unwrap()
                .state,
            SubmitState::Submitted
        );
    }
    assert!((view_b.entities().unwrap()[&player].position.x - 6.0).abs() < 0.0001);
    assert_eq!(a.finish_input(), Ok(false));
    assert_eq!(a.push_client_bytes(&[]), Err(StreamError::Closed));
}

#[test]
fn backpressure_retains_exactly_one_complete_record_and_never_consumes_more_input() {
    let mut host = Host::default();
    let mut client = admit(&mut host, 1);
    for sequence in 1..=INPUT_CAPACITY as u64 {
        assert_eq!(
            client
                .push_client_bytes(&record(input(sequence)))
                .unwrap()
                .state,
            SubmitState::Submitted
        );
    }
    let pending = record(input(INPUT_CAPACITY as u64 + 1));
    assert_eq!(
        client.push_client_bytes(&pending).unwrap(),
        SubmitProgress {
            consumed: pending.len(),
            state: SubmitState::Backpressure
        }
    );
    let after = record(input(INPUT_CAPACITY as u64 + 2));
    assert_eq!(
        client.push_client_bytes(&after).unwrap(),
        SubmitProgress {
            consumed: 0,
            state: SubmitState::Backpressure
        }
    );
    host.tick_once().unwrap();
    snapshot(&client);
    assert_eq!(
        client.push_client_bytes(&after).unwrap(),
        SubmitProgress {
            consumed: 0,
            state: SubmitState::Submitted
        }
    );
    assert_eq!(
        client.push_client_bytes(&after).unwrap(),
        SubmitProgress {
            consumed: after.len(),
            state: SubmitState::Submitted
        }
    );
    for _ in 0..5 {
        host.tick_once().unwrap();
        snapshot(&client);
    }
    assert_eq!(
        host.world()
            .session(client.session())
            .unwrap()
            .last_applied_input,
        INPUT_CAPACITY as u64 + 2
    );
}

#[test]
fn failed_negotiation_never_admits_and_bad_record_closes_only_its_local_endpoint() {
    let mut host = Host::default();
    let invalid = Offer {
        minimum_version: 2,
        maximum_version: 2,
        ..Offer::default()
    };
    assert!(matches!(
        host.admit_framed_fixture(
            &encode_offer(invalid).unwrap(),
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default()
        ),
        Err(FramedAdmissionError::Negotiation(
            NegotiationError::NoCommonVersion
        ))
    ));
    assert!(host.world().entities().is_empty());
    let mut bad = admit(&mut host, 1);
    let good = admit(&mut host, 2);
    let bad_session = bad.session();
    let frame = encode_record(RecordKind::Client, &[0; 8]).unwrap();
    assert_eq!(
        bad.push_client_bytes(&frame),
        Err(StreamError::Frame(FrameError::Codec(CodecError::Magic)))
    );
    assert_eq!(
        bad.push_client_bytes(&record(input(1))),
        Err(StreamError::Closed)
    );
    let report = host.tick_once().unwrap();
    assert_eq!(report.disconnected, 1);
    assert!(host.world().session(bad_session).is_none());
    assert!(host.world().session(good.session()).is_some());
    assert!(snapshot(&good).baseline.is_none());
    let mut partial = admit(&mut host, 3);
    partial.push_client_bytes(&[8, 0]).unwrap();
    assert_eq!(
        partial.finish_input(),
        Err(StreamError::Record(RecordError::Truncated))
    );
    assert_eq!(partial.push_client_bytes(&[]), Err(StreamError::Closed));
}

#[test]
fn eof_discards_pending_record_and_closes_queued_unapplied_input() {
    let mut host = Host::default();
    let mut client = admit(&mut host, 1);
    let session = client.session();
    for sequence in 1..=INPUT_CAPACITY as u64 {
        client.push_client_bytes(&record(input(sequence))).unwrap();
    }
    assert_eq!(
        client
            .push_client_bytes(&record(input(INPUT_CAPACITY as u64 + 1)))
            .unwrap()
            .state,
        SubmitState::Backpressure
    );
    assert_eq!(client.finish_input(), Ok(true));
    assert_eq!(client.push_client_bytes(&[]), Err(StreamError::Closed));
    let report = host.tick_once().unwrap();
    assert_eq!(report.commands, 0);
    assert_eq!(report.disconnected, 1);
    assert!(host.world().session(session).is_none());
}

#[test]
fn framed_local_adapter_reconstructs_full_capacity_views() {
    let mut host = Host::default();
    let mut clients: Vec<_> = (1..=MAX_PLAYERS as u64)
        .map(|id| admit(&mut host, id))
        .collect();
    let entities: Vec<_> = clients
        .iter()
        .map(|c| host.world().session(c.session()).unwrap().entity)
        .collect();
    for i in MAX_PLAYERS..MAX_ENTITIES {
        host.spawn_fixture_object(0, Vec3::new((i % 100) as f32, (i / 100) as f32, 0.0))
            .unwrap();
    }
    let mut views: Vec<ClientView> = (0..MAX_PLAYERS).map(|_| ClientView::default()).collect();
    for tick in 1..=3 {
        for client in &mut clients {
            let bytes = record(input(tick));
            assert_eq!(
                client.push_client_bytes(&bytes[..5]).unwrap().state,
                SubmitState::NeedMore
            );
            assert_eq!(
                client.push_client_bytes(&bytes[5..]).unwrap().state,
                SubmitState::Submitted
            );
        }
        let report = host.tick_once().unwrap();
        assert_eq!(report.sent, MAX_PLAYERS);
        assert_eq!(report.rejected + report.backpressure, 0);
        assert_eq!(host.world().entities().len(), MAX_ENTITIES);
        for ((client, view), entity) in clients.iter_mut().zip(&mut views).zip(&entities) {
            let snapshot = snapshot(client);
            assert_eq!(
                snapshot.baseline,
                if tick == 1 { None } else { Some(tick - 1) }
            );
            assert!(view.apply(&snapshot));
            assert_eq!(view.entities().unwrap().len(), flare_sync::MAX_VISIBLE);
            assert_eq!(
                view.entities().unwrap()[entity],
                host.world().entities()[entity]
            );
            client
                .push_client_bytes(&record(Command::Acknowledge(snapshot.tick)))
                .unwrap();
        }
    }
}
