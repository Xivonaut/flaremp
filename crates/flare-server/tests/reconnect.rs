use flare_core::*;
use flare_server::{
    Command, Host, HostError, LocalClient, INPUT_CAPACITY, MAX_RECONNECT_GRACE_TICKS,
};
use flare_sync::ClientView;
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

fn movement(sequence: u64) -> Command {
    Command::Input(Input {
        sequence,
        x: 1.0,
        y: 0.0,
    })
}

#[test]
fn trusted_detach_preserves_player_and_fences_old_endpoint_and_lease() {
    let mut host = Host::default().with_reconnect_grace(30).unwrap();
    let old = admit(&mut host, 1);
    let observer = admit(&mut host, 2);
    let session = old.session();
    let player = host.world().session(session).unwrap().entity;
    let dynamic = host
        .spawn_fixture_dynamic(EntityKind::Vehicle, 0, Vec3::default())
        .unwrap();
    let lease = host
        .assign_fixture_owner(
            dynamic,
            host.world().ownership(dynamic).unwrap().generation,
            session,
            60,
        )
        .unwrap();
    old.try_submit(movement(1)).unwrap();
    host.tick_once().unwrap();
    let initial = old.try_receive().unwrap();
    let mut view = ClientView::default();
    assert!(view.apply(&observer.try_receive().unwrap()));
    let committed = host.world().entities()[&player].position;
    old.try_submit(movement(2)).unwrap();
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

    host.disconnect_fixture(session).unwrap();
    assert_eq!(host.reconnect_deadline(session), Some(31));
    assert!(!host.world().session(session).unwrap().connected);
    assert_eq!(host.world().ownership(dynamic).unwrap().owner, None);
    assert!(host.world().ownership(dynamic).unwrap().generation > lease.generation);
    assert!(matches!(
        old.try_submit(movement(3)),
        Err(TrySendError::Disconnected(_))
    ));
    assert_eq!(old.try_receive(), Err(TryRecvError::Disconnected));
    host.tick_once().unwrap();
    assert_eq!(host.world().entities()[&player].position, committed);
    assert_eq!(host.world().entities()[&dynamic].position, Vec3::default());
    assert!(view.apply(&observer.try_receive().unwrap()));
    assert!(view.entities().unwrap().contains_key(&player));
    assert!(matches!(
        host.admit_fixture(
            AccountId(1),
            ConnectionId(3),
            CharacterId(1),
            0,
            Vec3::default()
        ),
        Err(HostError::World(WorldError::DuplicateLogin))
    ));

    for (account, character, conn, error) in [
        (
            AccountId(9),
            CharacterId(1),
            ConnectionId(3),
            WorldError::IdentityMismatch,
        ),
        (
            AccountId(1),
            CharacterId(9),
            ConnectionId(3),
            WorldError::IdentityMismatch,
        ),
        (
            AccountId(1),
            CharacterId(1),
            ConnectionId(2),
            WorldError::DuplicateLogin,
        ),
        (
            AccountId(1),
            CharacterId(1),
            ConnectionId(1),
            WorldError::DuplicateLogin,
        ),
    ] {
        assert!(
            matches!(host.resume_fixture(session, account, character, conn), Err(HostError::World(e)) if e == error)
        );
    }
    let resumed = host
        .resume_fixture(session, AccountId(1), CharacterId(1), ConnectionId(3))
        .unwrap();
    assert_eq!(resumed.session(), session);
    assert_eq!(host.world().session(session).unwrap().entity, player);
    assert_eq!(
        host.world().session(session).unwrap().connection,
        ConnectionId(3)
    );
    assert_eq!(host.reconnect_deadline(session), None);
    assert!(matches!(
        host.resume_fixture(session, AccountId(1), CharacterId(1), ConnectionId(4)),
        Err(HostError::NotSuspended)
    ));
    resumed
        .try_submit(Command::Acknowledge(initial.tick))
        .unwrap();
    resumed.try_submit(movement(1)).unwrap();
    let report = host.tick_once().unwrap();
    assert_eq!(report.rejected, 2);
    let fresh = resumed.try_receive().unwrap();
    assert_eq!(fresh.baseline, None);
    assert_eq!(fresh.last_input, 1);
    assert_eq!(host.world().entities()[&player].position, committed);
    // Dropping the old capability cannot disconnect the new endpoint.
    drop(old);
    resumed.try_submit(movement(2)).unwrap();
    let report = host.tick_once().unwrap();
    assert_eq!(report.disconnected, 0);
    assert_eq!(resumed.try_receive().unwrap().last_input, 2);
    assert_eq!(host.world().entities()[&player].position.x, 0.4);
}

#[test]
fn dropped_endpoint_with_full_queue_is_closed_before_processing() {
    let mut host = Host::default().with_reconnect_grace(4).unwrap();
    let old = admit(&mut host, 1);
    let session = old.session();
    let player = host.world().session(session).unwrap().entity;
    for sequence in 1..=INPUT_CAPACITY as u64 {
        old.try_submit(movement(sequence)).unwrap();
    }
    drop(old);
    let report = host.tick_once().unwrap();
    assert_eq!(
        (report.disconnected, report.commands, report.expired),
        (1, 0, 0)
    );
    assert_eq!(host.world().entities()[&player].position, Vec3::default());
    assert_eq!(host.reconnect_deadline(session), Some(4));
    assert_eq!(host.world().session(session).unwrap().last_applied_input, 0);
    for _ in 0..2 {
        assert_eq!(host.tick_once().unwrap().expired, 0);
    }
    assert_eq!(host.tick_once().unwrap().expired, 1);
    assert!(host.world().session(session).is_none());
    assert!(!host.world().entities().contains_key(&player));
    assert!(matches!(
        host.resume_fixture(session, AccountId(1), CharacterId(1), ConnectionId(2)),
        Err(HostError::NotSuspended)
    ));
    assert_ne!(admit(&mut host, 1).session(), session);
}

#[test]
fn suspended_sessions_reserve_capacity_and_shutdown_releases_all() {
    let mut host = Host::default().with_reconnect_grace(2).unwrap();
    let clients: Vec<_> = (1..=MAX_PLAYERS as u64)
        .map(|id| admit(&mut host, id))
        .collect();
    for client in &clients {
        host.disconnect_fixture(client.session()).unwrap();
    }
    assert_eq!(host.world().entities().len(), MAX_PLAYERS);
    assert!(matches!(
        host.admit_fixture(
            AccountId(999),
            ConnectionId(999),
            CharacterId(999),
            0,
            Vec3::default()
        ),
        Err(HostError::World(WorldError::Capacity))
    ));
    assert_eq!(host.tick_once().unwrap().expired, 0);
    assert_eq!(host.tick_once().unwrap().expired, MAX_PLAYERS);
    let new = admit(&mut host, 999);
    host.disconnect_fixture(new.session()).unwrap();
    let active = admit(&mut host, 998);
    host.shutdown();
    assert!(host.world().entities().is_empty());
    assert_eq!(host.reconnect_deadline(new.session()), None);
    assert!(matches!(
        host.resume_fixture(
            new.session(),
            AccountId(999),
            CharacterId(999),
            ConnectionId(1000)
        ),
        Err(HostError::Stopped)
    ));
    assert!(matches!(
        active.try_submit(movement(1)),
        Err(TrySendError::Disconnected(_))
    ));
    assert!(matches!(
        Host::default().with_reconnect_grace(MAX_RECONNECT_GRACE_TICKS + 1),
        Err(HostError::InvalidReconnectGrace)
    ));
}
