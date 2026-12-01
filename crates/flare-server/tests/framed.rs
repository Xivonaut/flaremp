use flare_core::{
    AccountId, CharacterId, ConnectionId, EntityId, EntityKind, Input, OwnedInput,
    OwnershipGeneration, Vec3, MAX_ENTITIES, MAX_PLAYERS,
};
use flare_protocol::{
    decode_lease_view, decode_snapshot, encode_client, encode_owned_input,
    negotiation::{
        decode_accept, encode_offer, NegotiationError, Offer, CAP_LEASE_VIEW, CAP_OWNED_INPUT,
        CORE_CAPABILITIES,
    },
    record::{encode_record, RecordDecoder, RecordError, RecordKind},
    CodecError, LeaseView,
};
use flare_server::{
    framed::{FramedAdmissionError, FramedLocalClient, StreamError, SubmitProgress, SubmitState},
    Command, FrameError, Host, HostError, INPUT_CAPACITY, MAX_LEASE_DELIVERY_BYTES,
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

fn admit_lease_view(host: &mut Host, id: u64) -> FramedLocalClient {
    let offer = Offer {
        optional: CAP_OWNED_INPUT | CAP_LEASE_VIEW,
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
        CORE_CAPABILITIES | CAP_OWNED_INPUT | CAP_LEASE_VIEW
    );
    client
}

fn lease_delivery(client: &FramedLocalClient) -> (flare_sync::Snapshot, LeaseView, usize) {
    let records = client.try_receive_lease_delivery().unwrap();
    assert!(records.lease_pose.is_none());
    let snapshot = RecordDecoder::new(RecordKind::Server)
        .push(&records.snapshot)
        .unwrap()
        .payload
        .unwrap();
    let view = RecordDecoder::new(RecordKind::LeaseView)
        .push(&records.lease_view)
        .unwrap()
        .payload
        .unwrap();
    let total = snapshot.len() + view.len();
    let snapshot = decode_snapshot(&snapshot).unwrap();
    let view = decode_lease_view(&view).unwrap();
    assert_eq!(snapshot.tick, view.tick);
    (snapshot, view, total)
}

fn admit_lease_pose(host: &mut Host, id: u64) -> FramedLocalClient {
    let offer = Offer {
        optional: CAP_OWNED_INPUT | CAP_LEASE_VIEW | flare_protocol::negotiation::CAP_LEASE_POSE,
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
        CORE_CAPABILITIES | offer.optional
    );
    client
}

fn pose_delivery(
    client: &FramedLocalClient,
) -> (
    flare_sync::Snapshot,
    LeaseView,
    flare_protocol::LeasePoseView,
    usize,
) {
    decode_pose_delivery(client.try_receive_lease_delivery().unwrap())
}

fn decode_pose_delivery(
    records: flare_server::framed::FramedLeaseDelivery,
) -> (
    flare_sync::Snapshot,
    LeaseView,
    flare_protocol::LeasePoseView,
    usize,
) {
    let decode = |kind, bytes: &[u8]| {
        RecordDecoder::new(kind)
            .push(bytes)
            .unwrap()
            .payload
            .unwrap()
    };
    let snapshot = decode(RecordKind::Server, &records.snapshot);
    let lease = decode(RecordKind::LeaseView, &records.lease_view);
    let pose = decode(RecordKind::LeasePoseView, &records.lease_pose.unwrap());
    let bytes = snapshot.len() + lease.len() + pose.len();
    let snapshot = decode_snapshot(&snapshot).unwrap();
    let lease = decode_lease_view(&lease).unwrap();
    let pose = flare_protocol::decode_lease_pose_view(&pose).unwrap();
    assert_eq!(snapshot.tick, lease.tick);
    flare_protocol::validate_lease_pose_pair(&lease, &pose).unwrap();
    (snapshot, lease, pose, bytes)
}

#[test]
fn simultaneous_owned_resync_rotates_under_independent_output_and_keyframe_caps() {
    use flare_server::MAX_LEASE_POSE_DELIVERY_BYTES;
    use flare_sync::MAX_FULL_FRAME_BYTES;
    for aggregate in [
        MAX_LEASE_POSE_DELIVERY_BYTES,
        2 * MAX_LEASE_POSE_DELIVERY_BYTES,
    ] {
        let mut host =
            Host::with_replication_policy(flare_sync::ReplicationPolicy::new(1024).unwrap())
                .with_output_budget(aggregate)
                .unwrap()
                .with_keyframe_budget(MAX_FULL_FRAME_BYTES)
                .unwrap();
        let mut clients: Vec<_> = (1..=8).map(|id| admit_lease_pose(&mut host, id)).collect();
        let mut entities = Vec::new();
        for client in &clients {
            let entity = host
                .spawn_fixture_dynamic(EntityKind::Npc, 0, Vec3::default())
                .unwrap();
            host.assign_fixture_owner(
                entity,
                host.world().ownership(entity).unwrap().generation,
                client.session(),
                100,
            )
            .unwrap();
            entities.push(entity);
        }
        for _ in 0..600 {
            host.spawn_fixture_object(0, Vec3::new(100.0, 0.0, 0.0))
                .unwrap();
        }
        let mut views: Vec<_> = (0..clients.len()).map(|_| ClientView::default()).collect();
        let mut aggregate_deferrals = 0;
        let mut keyframe_deferrals = 0;
        for cycle in 0..2 {
            if cycle == 1 {
                for (client, view) in clients.iter_mut().zip(&mut views) {
                    *view = ClientView::default();
                    assert_eq!(
                        client
                            .push_client_bytes(&record(Command::Resync))
                            .unwrap()
                            .state,
                        SubmitState::Submitted
                    );
                }
            }
            let mut ready = vec![false; clients.len()];
            for _ in 0..16 {
                let report = host.tick_once().unwrap();
                aggregate_deferrals += report.budget_deferred;
                keyframe_deferrals += report.keyframe_deferred;
                assert_eq!(report.backpressure, 0);
                assert_eq!(
                    report.sent + report.budget_deferred + report.keyframe_deferred,
                    clients.len()
                );
                assert!(report.keyframe_bytes <= MAX_FULL_FRAME_BYTES);
                assert!(
                    report.snapshot_bytes + report.lease_view_bytes + report.lease_pose_bytes
                        <= aggregate
                );
                let mut delivered = 0;
                let mut bytes = 0;
                for (i, client) in clients.iter_mut().enumerate() {
                    let records = match client.try_receive_lease_delivery() {
                        Ok(records) => records,
                        Err(StreamError::Frame(FrameError::Empty)) => continue,
                        Err(error) => panic!("unexpected fixture delivery {error:?}"),
                    };
                    let (snapshot, lease, pose, encoded) = decode_pose_delivery(records);
                    assert_eq!(snapshot.tick, report.tick);
                    if !ready[i] {
                        assert!(snapshot.baseline.is_none());
                    }
                    assert!(views[i].apply(&snapshot));
                    ready[i] = true;
                    assert_eq!(lease.entries.len(), 1);
                    assert_eq!(lease.entries[0].entity, entities[i]);
                    assert_eq!(
                        pose.entries[0].position,
                        host.world().entities()[&entities[i]].position
                    );
                    assert_eq!(
                        client
                            .push_client_bytes(&record(Command::Acknowledge(snapshot.tick)))
                            .unwrap()
                            .state,
                        SubmitState::Submitted
                    );
                    delivered += 1;
                    bytes += encoded;
                }
                assert_eq!(delivered, report.sent);
                assert_eq!(
                    bytes,
                    report.snapshot_bytes + report.lease_view_bytes + report.lease_pose_bytes
                );
                if ready.iter().all(|r| *r) {
                    break;
                }
            }
            assert!(
                ready.iter().all(|r| *r),
                "rotating cursor must serve every recovery client"
            );
        }
        if aggregate == MAX_LEASE_POSE_DELIVERY_BYTES {
            assert!(aggregate_deferrals > 0);
        } else {
            assert!(keyframe_deferrals > 0);
        }
    }
}

#[test]
fn committed_pose_matches_applied_sequence_even_when_adaptive_snapshot_lags() {
    let mut host = Host::with_replication_policy(flare_sync::ReplicationPolicy::new(62).unwrap());
    let mut client = admit_lease_pose(&mut host, 1);
    let entity = host
        .spawn_fixture_dynamic(EntityKind::Npc, 0, Vec3::default())
        .unwrap();
    let lease = host
        .assign_fixture_owner(
            entity,
            host.world().ownership(entity).unwrap().generation,
            client.session(),
            10,
        )
        .unwrap();
    host.tick_once().unwrap();
    let (first, _, _, _) = pose_delivery(&client);
    let mut view = ClientView::default();
    assert!(view.apply(&first));
    client
        .push_client_bytes(&record(Command::Acknowledge(first.tick)))
        .unwrap();
    client.push_client_bytes(&record(input(1))).unwrap();
    client
        .push_client_bytes(&owned_record(entity, lease.generation, 1, 1.0))
        .unwrap();
    let report = host.tick_once().unwrap();
    let (delta, metadata, pose, bytes) = pose_delivery(&client);
    assert!(view.apply(&delta));
    assert_eq!(view.entity(entity).unwrap().position.x, 0.0);
    assert_eq!(metadata.entries[0].last_applied_input, 1);
    assert_eq!(pose.entries[0].position.x, 0.2);
    assert_eq!(
        pose.entries[0].position,
        host.world().entities()[&entity].position
    );
    assert_eq!(
        bytes,
        report.snapshot_bytes + report.lease_view_bytes + report.lease_pose_bytes
    );
    assert_eq!(report.lease_pose_bytes, 42);
}

#[test]
fn pose_negotiation_and_atomic_delivery_respect_combined_budget_and_queue() {
    use flare_protocol::negotiation::CAP_LEASE_POSE;
    use flare_server::MAX_LEASE_POSE_DELIVERY_BYTES;
    let mut host = Host::default()
        .with_output_budget(MAX_LEASE_DELIVERY_BYTES)
        .unwrap();
    let required = Offer {
        required: CORE_CAPABILITIES | CAP_LEASE_POSE,
        optional: CAP_LEASE_VIEW,
        ..Offer::default()
    };
    assert!(matches!(
        host.admit_framed_fixture(
            &encode_offer(required).unwrap(),
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default()
        ),
        Err(FramedAdmissionError::Host(HostError::InvalidOutputBudget))
    ));
    assert!(host.world().entities().is_empty());
    let optional = Offer {
        optional: CAP_LEASE_VIEW | CAP_LEASE_POSE,
        ..Offer::default()
    };
    let (client, answer) = host
        .admit_framed_fixture(
            &encode_offer(optional).unwrap(),
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    assert_eq!(
        decode_accept(optional, &answer).unwrap().capabilities,
        CORE_CAPABILITIES | CAP_LEASE_VIEW
    );
    host.tick_once().unwrap();
    lease_delivery(&client);
    let mut host = Host::default()
        .with_output_budget(MAX_LEASE_POSE_DELIVERY_BYTES)
        .unwrap();
    let client = admit_lease_pose(&mut host, 1);
    let first = host.tick_once().unwrap();
    let second = host.tick_once().unwrap();
    let skipped = host.tick_once().unwrap();
    assert_eq!(skipped.replication_skipped, 1);
    assert_eq!(skipped.lease_pose_bytes, 0);
    for report in [first, second] {
        let (snapshot, _, pose, bytes) = pose_delivery(&client);
        assert_eq!(snapshot.tick, report.tick);
        assert!(pose.entries.is_empty());
        assert_eq!(
            bytes,
            report.snapshot_bytes + report.lease_view_bytes + report.lease_pose_bytes
        );
    }
    assert!(matches!(
        client.try_receive_lease_delivery(),
        Err(StreamError::Frame(FrameError::Empty))
    ));
}

#[test]
fn full_capacity_pose_triplets_remain_recipient_scoped_and_accounted() {
    let mut host = Host::default();
    let mut clients: Vec<_> = (1..=MAX_PLAYERS as u64)
        .map(|id| admit_lease_pose(&mut host, id))
        .collect();
    let mut leases = Vec::new();
    for client in &clients {
        let entity = host
            .spawn_fixture_dynamic(EntityKind::Npc, 0, Vec3::default())
            .unwrap();
        let lease = host
            .assign_fixture_owner(
                entity,
                host.world().ownership(entity).unwrap().generation,
                client.session(),
                10,
            )
            .unwrap();
        leases.push((entity, lease.generation));
    }
    while host.world().entities().len() < MAX_ENTITIES {
        host.spawn_fixture_object(0, Vec3::new(100.0, 0.0, 0.0))
            .unwrap();
    }
    for tick in 1..=3 {
        for (client, (entity, generation)) in clients.iter_mut().zip(&leases) {
            client
                .push_client_bytes(&owned_record(*entity, *generation, tick, 1.0))
                .unwrap();
        }
        let report = host.tick_once().unwrap();
        assert_eq!(
            (report.sent, report.rejected, report.backpressure),
            (MAX_PLAYERS, 0, 0)
        );
        let mut bytes = 0;
        for (client, (entity, generation)) in clients.iter_mut().zip(&leases) {
            let (snapshot, lease, pose, encoded) = pose_delivery(client);
            assert_eq!(lease.entries.len(), 1);
            assert_eq!(
                (
                    lease.entries[0].entity,
                    lease.entries[0].generation,
                    lease.entries[0].last_applied_input
                ),
                (*entity, *generation, tick)
            );
            assert_eq!(
                pose.entries[0].position,
                host.world().entities()[entity].position
            );
            bytes += encoded;
            client
                .push_client_bytes(&record(Command::Acknowledge(snapshot.tick)))
                .unwrap();
        }
        assert_eq!(
            bytes,
            report.snapshot_bytes + report.lease_view_bytes + report.lease_pose_bytes
        );
        assert_eq!(report.lease_pose_bytes, MAX_PLAYERS * 42);
    }
}

#[test]
fn paired_lease_views_are_self_scoped_complete_and_follow_authoritative_changes() {
    let mut host = Host::default();
    let mut a = admit_lease_view(&mut host, 1);
    let mut b = admit_lease_view(&mut host, 2);
    let legacy = admit(&mut host, 3);
    let entity = host
        .spawn_fixture_dynamic(EntityKind::Vehicle, 0, Vec3::default())
        .unwrap();
    let first = host
        .assign_fixture_owner(
            entity,
            host.world().ownership(entity).unwrap().generation,
            a.session(),
            5,
        )
        .unwrap();
    a.push_client_bytes(&owned_record(entity, first.generation, 1, 1.0))
        .unwrap();
    let report = host.tick_once().unwrap();
    assert_eq!(report.sent, 3);
    assert_eq!(a.try_receive_record(), Err(StreamError::Capability));
    assert!(matches!(
        legacy.try_receive_lease_delivery(),
        Err(StreamError::Capability)
    ));
    let (s1, v1, bytes1) = lease_delivery(&a);
    let (s2, v2, bytes2) = lease_delivery(&b);
    let core = snapshot(&legacy);
    assert_eq!(
        bytes1 + bytes2 + core.encoded_bytes(),
        report.snapshot_bytes + report.lease_view_bytes
    );
    assert_eq!(
        report.lease_view_bytes,
        v1.encoded_bytes() + v2.encoded_bytes()
    );
    assert_eq!(v1.entries.len(), 1);
    assert_eq!(v1.entries[0].entity, entity);
    assert_eq!(v1.entries[0].generation, first.generation);
    assert_eq!(v1.entries[0].last_applied_input, 1);
    assert_eq!(
        v1.entries[0].expires_at_tick,
        first.expires_at_tick.unwrap()
    );
    assert!(v2.entries.is_empty());
    a.push_client_bytes(&record(Command::Acknowledge(s1.tick)))
        .unwrap();
    b.push_client_bytes(&record(Command::Acknowledge(s2.tick)))
        .unwrap();
    host.tick_once().unwrap();
    let (delta, unchanged, _) = lease_delivery(&a);
    lease_delivery(&b);
    snapshot(&legacy);
    assert!(delta.baseline.is_some());
    assert!(delta.upserts.iter().all(|e| e.id != entity));
    assert_eq!(unchanged.entries, v1.entries);
    let second = host
        .assign_fixture_owner(entity, first.generation, b.session(), 2)
        .unwrap();
    host.tick_once().unwrap();
    assert!(lease_delivery(&a).1.entries.is_empty());
    let moved = lease_delivery(&b).1;
    assert_eq!(moved.entries[0].generation, second.generation);
    assert_eq!(moved.entries[0].last_applied_input, 0);
    snapshot(&legacy);
    host.tick_once().unwrap();
    assert!(lease_delivery(&a).1.entries.is_empty());
    assert!(lease_delivery(&b).1.entries.is_empty());
    assert_eq!(host.world().ownership(entity).unwrap().owner, None);
}

#[test]
fn lease_delivery_excludes_entities_outside_exact_advertised_membership() {
    let mut host = Host::default();
    let client = admit_lease_view(&mut host, 1);
    for _ in 0..flare_sync::MAX_VISIBLE {
        host.spawn_fixture_object(0, Vec3::default()).unwrap();
    }
    let entity = host
        .spawn_fixture_dynamic(EntityKind::Npc, 0, Vec3::new(100.0, 0.0, 0.0))
        .unwrap();
    host.assign_fixture_owner(
        entity,
        host.world().ownership(entity).unwrap().generation,
        client.session(),
        10,
    )
    .unwrap();
    host.tick_once().unwrap();
    let (snapshot, leases, _) = lease_delivery(&client);
    assert_eq!(snapshot.upserts.len(), flare_sync::MAX_VISIBLE);
    assert!(snapshot.upserts.iter().all(|e| e.id != entity));
    assert!(leases.entries.is_empty());
    assert_eq!(
        host.world().ownership(entity).unwrap().owner,
        Some(client.session())
    );
}

#[test]
fn lease_pair_shares_one_output_slot_and_preserves_its_committed_tick() {
    let mut host = Host::default();
    let client = admit_lease_view(&mut host, 1);
    let entity = host
        .spawn_fixture_dynamic(EntityKind::Npc, 0, Vec3::default())
        .unwrap();
    let first = host
        .assign_fixture_owner(
            entity,
            host.world().ownership(entity).unwrap().generation,
            client.session(),
            10,
        )
        .unwrap();
    assert_eq!(host.tick_once().unwrap().sent, 1);
    host.revoke_fixture_owner(entity, first.generation).unwrap();
    assert_eq!(host.tick_once().unwrap().sent, 1);
    let skipped = host.tick_once().unwrap();
    assert_eq!(
        (
            skipped.sent,
            skipped.replication_skipped,
            skipped.lease_view_bytes
        ),
        (0, 1, 0)
    );
    let (first_snapshot, first_view, _) = lease_delivery(&client);
    let (second_snapshot, second_view, _) = lease_delivery(&client);
    assert_eq!((first_snapshot.tick, second_snapshot.tick), (1, 2));
    assert_eq!(first_view.entries[0].generation, first.generation);
    assert!(second_view.entries.is_empty());
    assert!(matches!(
        client.try_receive_lease_delivery(),
        Err(StreamError::Frame(FrameError::Empty))
    ));
}

#[test]
fn paired_delivery_reserves_combined_budget_and_rotates_deferred_peers() {
    let offer = Offer {
        required: CORE_CAPABILITIES | CAP_LEASE_VIEW,
        ..Offer::default()
    };
    let mut too_small = Host::default()
        .with_output_budget(flare_sync::MAX_DELTA_FRAME_BYTES)
        .unwrap();
    assert!(matches!(
        too_small.admit_framed_fixture(
            &encode_offer(offer).unwrap(),
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default()
        ),
        Err(FramedAdmissionError::Host(HostError::InvalidOutputBudget))
    ));
    assert!(too_small.world().entities().is_empty());
    let optional = Offer {
        optional: CAP_LEASE_VIEW,
        ..Offer::default()
    };
    let (core, answer) = too_small
        .admit_framed_fixture(
            &encode_offer(optional).unwrap(),
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    assert_eq!(
        decode_accept(optional, &answer).unwrap().capabilities,
        CORE_CAPABILITIES
    );
    let report = too_small.tick_once().unwrap();
    assert_eq!(report.lease_view_bytes, 0);
    snapshot(&core);
    let mut host = Host::default()
        .with_output_budget(MAX_LEASE_DELIVERY_BYTES)
        .unwrap();
    let a = admit_lease_view(&mut host, 1);
    let b = admit_lease_view(&mut host, 2);
    for _ in 0..flare_sync::MAX_VISIBLE {
        host.spawn_fixture_object(0, Vec3::default()).unwrap();
    }
    let first = host.tick_once().unwrap();
    assert_eq!((first.sent, first.budget_deferred), (1, 1));
    assert_eq!(
        lease_delivery(&a).2,
        first.snapshot_bytes + first.lease_view_bytes
    );
    assert!(matches!(
        b.try_receive_lease_delivery(),
        Err(StreamError::Frame(FrameError::Empty))
    ));
    let second = host.tick_once().unwrap();
    assert_eq!((second.sent, second.budget_deferred), (1, 1));
    assert_eq!(
        lease_delivery(&b).2,
        second.snapshot_bytes + second.lease_view_bytes
    );
    assert!(second.snapshot_bytes + second.lease_view_bytes <= MAX_LEASE_DELIVERY_BYTES);
}

#[test]
fn lease_metadata_does_not_claim_position_ack_for_budget_deferred_entity_update() {
    let mut host = Host::with_replication_policy(flare_sync::ReplicationPolicy::new(62).unwrap());
    let mut client = admit_lease_view(&mut host, 1);
    let entity = host
        .spawn_fixture_dynamic(EntityKind::Npc, 0, Vec3::default())
        .unwrap();
    let lease = host
        .assign_fixture_owner(
            entity,
            host.world().ownership(entity).unwrap().generation,
            client.session(),
            10,
        )
        .unwrap();
    host.tick_once().unwrap();
    let (first, _, _) = lease_delivery(&client);
    let mut view = ClientView::default();
    assert!(view.apply(&first));
    client
        .push_client_bytes(&record(Command::Acknowledge(first.tick)))
        .unwrap();
    client.push_client_bytes(&record(input(1))).unwrap();
    client
        .push_client_bytes(&owned_record(entity, lease.generation, 1, 1.0))
        .unwrap();
    host.tick_once().unwrap();
    let (delta, metadata, _) = lease_delivery(&client);
    assert!(view.apply(&delta));
    assert_eq!(view.entities().unwrap()[&entity].position.x, 0.0);
    assert_eq!(host.world().entities()[&entity].position.x, 0.2);
    assert_eq!(metadata.entries[0].last_applied_input, 1);
    // The metadata is an authoritative lease/sequence observation, not an
    // acknowledgment of the adaptively delayed advertised entity position.
}

#[test]
fn resumed_lease_view_starts_empty_and_old_pair_cannot_be_consumed() {
    let mut host = Host::default().with_reconnect_grace(6).unwrap();
    let old = admit_lease_view(&mut host, 1);
    let session = old.session();
    let entity = host
        .spawn_fixture_dynamic(EntityKind::Npc, 0, Vec3::default())
        .unwrap();
    host.assign_fixture_owner(
        entity,
        host.world().ownership(entity).unwrap().generation,
        session,
        10,
    )
    .unwrap();
    host.tick_once().unwrap();
    host.disconnect_fixture(session).unwrap();
    let offer = Offer {
        optional: CAP_LEASE_VIEW,
        ..Offer::default()
    };
    let (new, answer) = host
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
        CORE_CAPABILITIES | CAP_LEASE_VIEW
    );
    assert!(matches!(
        old.try_receive_lease_delivery(),
        Err(StreamError::Frame(FrameError::Closed))
    ));
    host.tick_once().unwrap();
    let (snapshot, view, _) = lease_delivery(&new);
    assert!(snapshot.baseline.is_none());
    assert!(view.entries.is_empty());
}

#[test]
fn full_capacity_paired_lease_views_keep_exact_recipient_and_byte_bounds() {
    let mut host = Host::default();
    let mut clients: Vec<_> = (1..=MAX_PLAYERS as u64)
        .map(|id| admit_lease_view(&mut host, id))
        .collect();
    let mut leases = Vec::new();
    for client in &clients {
        let entity = host
            .spawn_fixture_dynamic(EntityKind::Npc, 0, Vec3::default())
            .unwrap();
        let lease = host
            .assign_fixture_owner(
                entity,
                host.world().ownership(entity).unwrap().generation,
                client.session(),
                10,
            )
            .unwrap();
        leases.push((entity, lease.generation));
    }
    while host.world().entities().len() < MAX_ENTITIES {
        host.spawn_fixture_object(0, Vec3::new(100.0, 0.0, 0.0))
            .unwrap();
    }
    let mut views: Vec<ClientView> = (0..MAX_PLAYERS).map(|_| ClientView::default()).collect();
    for tick in 1..=3 {
        for (client, (entity, generation)) in clients.iter_mut().zip(&leases) {
            client
                .push_client_bytes(&owned_record(*entity, *generation, tick, 1.0))
                .unwrap();
        }
        let report = host.tick_once().unwrap();
        assert_eq!(
            (report.sent, report.rejected, report.backpressure),
            (MAX_PLAYERS, 0, 0)
        );
        let mut bytes = 0;
        for ((client, view), (entity, generation)) in
            clients.iter_mut().zip(&mut views).zip(&leases)
        {
            let (snapshot, metadata, encoded) = lease_delivery(client);
            bytes += encoded;
            assert!(view.apply(&snapshot));
            assert_eq!(
                view.entities_sorted().unwrap().len(),
                flare_sync::MAX_VISIBLE
            );
            assert_eq!(metadata.entries.len(), 1);
            assert_eq!(
                (
                    metadata.entries[0].entity,
                    metadata.entries[0].generation,
                    metadata.entries[0].last_applied_input
                ),
                (*entity, *generation, tick)
            );
            assert_eq!(
                view.entity(*entity).unwrap(),
                &host.world().entities()[entity]
            );
            client
                .push_client_bytes(&record(Command::Acknowledge(snapshot.tick)))
                .unwrap();
        }
        assert_eq!(bytes, report.snapshot_bytes + report.lease_view_bytes);
        assert_eq!(
            report.lease_view_bytes,
            MAX_PLAYERS
                * (flare_protocol::LEASE_VIEW_PREFIX_BYTES
                    + flare_protocol::LEASE_VIEW_ENTRY_BYTES)
        );
    }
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
