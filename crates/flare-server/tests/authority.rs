use flare_core::{
    AccountId, CharacterId, ConnectionId, EntityKind, Input, OwnedInput, Vec3, MAX_ENTITIES,
    MAX_PLAYERS,
};
use flare_server::{
    authority::{
        AuthorityError, AuthorityIdentity, AuthorityStatus, AuthorityTicket, LocalAuthority,
    },
    Command, LocalClient,
};
use flare_sync::ClientView;
use std::sync::mpsc::{TryRecvError, TrySendError};

fn admit(
    owner: &mut LocalAuthority,
    ticket: &AuthorityTicket,
    id: u64,
    connection: u64,
) -> LocalClient {
    owner
        .admit(
            ticket,
            AccountId(id),
            ConnectionId(connection),
            CharacterId(id),
            0,
            Vec3::default(),
        )
        .unwrap()
}

fn movement(sequence: u64) -> Command {
    Command::Input(Input {
        sequence,
        x: 1.0,
        y: 0.0,
    })
}

#[test]
fn source_quiescence_closes_every_endpoint_and_target_rejoins_with_fresh_full_view() {
    let (mut owner, source) = LocalAuthority::new(1, 10).unwrap();
    let dynamic = owner
        .spawn_dynamic(&source, EntityKind::Vehicle, 0, Vec3::default())
        .unwrap();
    let object = owner
        .spawn_object(
            &source,
            7,
            Vec3 {
                x: 8.0,
                y: 9.0,
                z: 0.0,
            },
        )
        .unwrap();
    let old = admit(&mut owner, &source, 1, 1);
    let observer = admit(&mut owner, &source, 2, 2);
    let session = old.session();
    let generation = owner
        .world(&source)
        .unwrap()
        .ownership(dynamic)
        .unwrap()
        .generation;
    let lease = owner
        .assign_owner(&source, dynamic, generation, session, 30)
        .unwrap();
    old.try_submit(movement(1)).unwrap();
    owner.tick(&source).unwrap();
    let committed = owner.world(&source).unwrap().entities()[&dynamic];
    let saved_object = owner.world(&source).unwrap().entities()[&object];
    // Leave old output and queued input unconsumed at the handover boundary.
    old.try_submit_owned(OwnedInput {
        entity: dynamic,
        generation: lease.generation,
        input: Input {
            sequence: 1,
            x: 1.0,
            y: 0.0,
        },
    })
    .unwrap();
    old.try_submit(movement(2)).unwrap();

    let handover = owner.prepare(&source, 20).unwrap();
    assert_eq!(handover.identity().captured_tick, 1);
    assert_eq!(
        owner.status(),
        AuthorityStatus::Quiesced(handover.identity())
    );
    assert_eq!(owner.tick(&source), Err(AuthorityError::NotActive));
    assert!(matches!(
        owner.admit(
            &source,
            AccountId(3),
            ConnectionId(3),
            CharacterId(3),
            0,
            Vec3::default()
        ),
        Err(AuthorityError::NotActive)
    ));
    for endpoint in [&old, &observer] {
        assert!(matches!(
            endpoint.try_submit(movement(3)),
            Err(TrySendError::Disconnected(_))
        ));
        assert_eq!(endpoint.try_receive(), Err(TryRecvError::Disconnected));
    }

    let target = owner.commit(&handover).unwrap();
    assert_eq!(
        target.identity(),
        AuthorityIdentity {
            world: 1,
            instance: 20,
            epoch: 2
        }
    );
    assert_eq!(owner.status(), AuthorityStatus::Active(target.identity()));
    assert_eq!(owner.tick(&source), Err(AuthorityError::StaleTicket));
    assert!(matches!(
        owner.commit(&handover),
        Err(AuthorityError::NotQuiesced)
    ));
    assert!(matches!(
        owner.abort(&handover),
        Err(AuthorityError::NotQuiesced)
    ));
    let world = owner.world(&target).unwrap();
    assert_eq!(world.tick(), 1);
    assert_eq!(world.entities().len(), 2);
    assert_eq!(world.entities()[&dynamic], committed);
    assert_eq!(world.entities()[&object], saved_object);
    assert!(world.session(session).is_none());
    let restored = world.ownership(dynamic).unwrap();
    assert!(restored.generation > lease.generation);
    assert_eq!(restored.owner, None);
    let rejoined = admit(&mut owner, &target, 1, 4);
    assert_ne!(rejoined.session(), session);
    let report = owner.tick(&target).unwrap();
    assert_eq!(report.tick, 2);
    assert_eq!(report.commands, 0);
    assert_eq!(
        owner.world(&target).unwrap().entities()[&dynamic],
        committed
    );
    let snapshot = rejoined.try_receive().unwrap();
    assert_eq!(snapshot.baseline, None);
    assert_eq!(snapshot.last_input, 0);
    assert!(ClientView::default().apply(&snapshot));
}

#[test]
fn abort_after_quiescence_recreates_source_at_new_epoch_and_old_tickets_never_return() {
    let (mut owner, original) = LocalAuthority::new(7, 10).unwrap();
    let first = admit(&mut owner, &original, 1, 1);
    owner.tick(&original).unwrap();
    let transfer = owner.prepare(&original, 20).unwrap();
    let restarted = owner.abort(&transfer).unwrap();
    assert_eq!(
        restarted.identity(),
        AuthorityIdentity {
            world: 7,
            instance: 10,
            epoch: 2
        }
    );
    assert_eq!(owner.tick(&original), Err(AuthorityError::StaleTicket));
    assert_eq!(first.try_receive(), Err(TryRecvError::Disconnected));
    let second = admit(&mut owner, &restarted, 1, 2);
    assert_ne!(second.session(), first.session());
    let next = owner.prepare(&restarted, 20).unwrap();
    assert!(matches!(
        owner.commit(&transfer),
        Err(AuthorityError::StaleTicket)
    ));
    assert!(matches!(
        owner.abort(&transfer),
        Err(AuthorityError::StaleTicket)
    ));
    assert_eq!(owner.status(), AuthorityStatus::Quiesced(next.identity()));
    let third = owner.commit(&next).unwrap();
    assert_eq!(third.identity().epoch, 3);
    assert_eq!(second.try_receive(), Err(TryRecvError::Disconnected));
    owner.close(&third).unwrap();
    assert_eq!(
        owner.status(),
        AuthorityStatus::Closed {
            world: 7,
            last_epoch: 3
        }
    );
    assert_eq!(owner.tick(&third), Err(AuthorityError::NotActive));
    assert!(matches!(
        owner.prepare(&third, 30),
        Err(AuthorityError::NotActive)
    ));
}

#[test]
fn foreign_coordinator_and_invalid_destinations_cannot_change_active_or_quiesced_state() {
    assert!(matches!(
        LocalAuthority::new(0, 10),
        Err(AuthorityError::InvalidIdentity)
    ));
    assert!(matches!(
        LocalAuthority::new(1, 0),
        Err(AuthorityError::InvalidIdentity)
    ));
    let (mut a, a_ticket) = LocalAuthority::new(1, 10).unwrap();
    let (mut b, b_ticket) = LocalAuthority::new(1, 10).unwrap();
    assert_eq!(a_ticket.identity(), b_ticket.identity());
    assert_eq!(a.tick(&b_ticket), Err(AuthorityError::ForeignTicket));
    assert!(matches!(
        a.prepare(&b_ticket, 20),
        Err(AuthorityError::ForeignTicket)
    ));
    for destination in [0, 10] {
        assert!(matches!(
            a.prepare(&a_ticket, destination),
            Err(AuthorityError::InvalidIdentity)
        ));
        assert_eq!(a.status(), AuthorityStatus::Active(a_ticket.identity()));
    }
    let a_pending = a.prepare(&a_ticket, 20).unwrap();
    let b_pending = b.prepare(&b_ticket, 20).unwrap();
    assert_eq!(a_pending.identity(), b_pending.identity());
    assert!(matches!(
        a.commit(&b_pending),
        Err(AuthorityError::ForeignTicket)
    ));
    assert!(matches!(
        a.abort(&b_pending),
        Err(AuthorityError::ForeignTicket)
    ));
    assert_eq!(a.status(), AuthorityStatus::Quiesced(a_pending.identity()));
    let a_new = a.commit(&a_pending).unwrap();
    assert_eq!(b.tick(&a_new), Err(AuthorityError::ForeignTicket));
    assert_eq!(a_new.identity().instance, 20);
    assert_eq!(b.abort(&b_pending).unwrap().identity().instance, 10);
}

#[test]
fn full_capacity_distributed_and_clustered_handover_retains_all_non_player_records() {
    for clustered in [false, true] {
        let (mut owner, source) = LocalAuthority::new(1, 100).unwrap();
        for i in 0..MAX_ENTITIES - MAX_PLAYERS {
            let position = if clustered {
                Vec3::default()
            } else {
                Vec3 {
                    x: (i % 100) as f32 * 30.0,
                    y: (i / 100) as f32 * 30.0,
                    z: 0.0,
                }
            };
            owner
                .spawn_object(&source, (i % 4) as u32, position)
                .unwrap();
        }
        let before = owner.world(&source).unwrap().entities().clone();
        let admit_layout =
            |owner: &mut LocalAuthority, ticket: &AuthorityTicket, id: u64, connection: u64| {
                let position = if clustered {
                    Vec3::default()
                } else {
                    Vec3 {
                        x: ((id - 1) % 16) as f32 * 180.0,
                        y: ((id - 1) / 16) as f32 * 360.0,
                        z: 0.0,
                    }
                };
                owner
                    .admit(
                        ticket,
                        AccountId(id),
                        ConnectionId(connection),
                        CharacterId(id),
                        (id % 4) as u32,
                        position,
                    )
                    .unwrap()
            };
        let old: Vec<_> = (1..=MAX_PLAYERS as u64)
            .map(|id| admit_layout(&mut owner, &source, id, id))
            .collect();
        assert_eq!(owner.world(&source).unwrap().entities().len(), MAX_ENTITIES);
        owner.tick(&source).unwrap();
        let handover = owner.prepare(&source, 200).unwrap();
        assert!(old
            .iter()
            .all(|client| client.try_receive() == Err(TryRecvError::Disconnected)));
        let target = owner.commit(&handover).unwrap();
        assert_eq!(owner.world(&target).unwrap().entities(), &before);
        let fresh: Vec<_> = (1..=MAX_PLAYERS as u64)
            .map(|id| admit_layout(&mut owner, &target, id, id + 1000))
            .collect();
        assert_eq!(owner.world(&target).unwrap().entities().len(), MAX_ENTITIES);
        assert!(fresh
            .iter()
            .zip(&old)
            .all(|(new, old)| new.session() != old.session()));
        let report = owner.tick(&target).unwrap();
        assert_eq!(report.tick, 2);
        assert_eq!(report.sent, MAX_PLAYERS);
        for client in &fresh {
            let snapshot = client.try_receive().unwrap();
            assert_eq!(snapshot.baseline, None);
            assert!(ClientView::default().apply(&snapshot));
        }
    }
}
