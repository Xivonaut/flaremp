//! Combined population recovery in two owned synthetic processes.
use super::{input, COMMITTED, LOST, PENDING, VEHICLE};
use flare_core::{
    advance_position, AccountId, CharacterId, CheckpointCapture, ConnectionId, EntityId,
    EntityKind, OwnershipGeneration, PopulationCheckpoint, SessionId, Vec3, MAX_ENTITIES,
    MAX_PLAYERS,
};
use flare_server::{
    population::{read_latest_population_checkpoint, write_population_checkpoint},
    Command, Host, LocalClient,
};
use std::{
    fs::OpenOptions,
    io::{self, Read, Write},
    path::Path,
};

const SCOPE: u64 = 42;
const NON_PLAYERS: usize = MAX_ENTITIES - MAX_PLAYERS;

fn initial(id: u64) -> Vec3 {
    Vec3::new(id as f32, 0.0, 0.0)
}

fn saved_position(id: u64, ticks: u64) -> Vec3 {
    (1..=ticks).fold(initial(id), |position, seq| {
        advance_position(position, input(seq, 1.0, 0.0)).unwrap()
    })
}

fn dimension(id: u64) -> u32 {
    (id % 4) as u32
}

fn old_session(id: u64) -> SessionId {
    SessionId(NON_PLAYERS as u64 + id * 2 - 1)
}

fn check_saved(capture: &PopulationCheckpoint, players: usize) -> CheckpointCapture {
    assert_eq!(capture.scope(), SCOPE);
    assert_eq!(capture.tick(), COMMITTED);
    assert_eq!(capture.characters().len(), players);
    let world = CheckpointCapture::decode(capture.world_bytes()).unwrap();
    assert_eq!(world.high_water(), (NON_PLAYERS + players * 2) as u64);
    assert_eq!(world.entities().len(), NON_PLAYERS);
    for (index, record) in world.entities().enumerate() {
        let id = index as u64 + 1;
        let (kind, dim, pos, generation) = if id == 1 {
            (EntityKind::Vehicle, 1, Vec3::default(), 2)
        } else {
            (
                EntityKind::Object,
                dimension(id),
                super::object_position(id),
                0,
            )
        };
        assert_eq!(
            (
                record.entity.id,
                record.entity.kind,
                record.entity.dimension,
                record.entity.position,
                record.generation
            ),
            (EntityId(id), kind, dim, pos, generation)
        );
    }
    for (index, record) in capture.characters().iter().enumerate() {
        let id = index as u64 + 1;
        assert_eq!(
            (
                record.account,
                record.character,
                record.dimension,
                record.position
            ),
            (
                AccountId(id),
                CharacterId(id),
                dimension(id),
                saved_position(id, COMMITTED)
            )
        );
    }
    world
}

fn advance(host: &mut Host, peers: &[(u64, LocalClient)], sequence: u64) {
    for (_, client) in peers {
        client
            .try_submit(Command::Input(input(sequence, 1.0, 0.0)))
            .unwrap();
    }
    let tick = host.tick_once().unwrap();
    assert_eq!(
        (
            tick.movement_applied,
            tick.sent,
            tick.backpressure,
            tick.rejected
        ),
        (peers.len(), peers.len(), 0, 0)
    );
    for (id, client) in peers {
        assert_eq!(client.try_receive().unwrap().tick, tick.tick);
        let session = host.world().session(client.session()).unwrap();
        assert_eq!(
            host.world().entities()[&session.entity].position,
            saved_position(*id, sequence)
        );
    }
}

pub(super) fn prepare(root: &Path, players: usize) -> Result<(), String> {
    let mut host = Host::default()
        .with_population_scope(SCOPE)
        .unwrap()
        .with_reconnect_grace(30)
        .unwrap();
    assert_eq!(
        host.spawn_fixture_dynamic(EntityKind::Vehicle, 1, Vec3::default())
            .unwrap(),
        VEHICLE
    );
    for id in 2..=NON_PLAYERS as u64 {
        assert_eq!(
            host.spawn_fixture_object(dimension(id), super::object_position(id))
                .unwrap(),
            EntityId(id)
        );
    }
    let mut peers: Vec<_> = (1..=players as u64)
        .map(|id| {
            let client = host
                .admit_fixture(
                    AccountId(id),
                    ConnectionId(id),
                    CharacterId(id),
                    dimension(id),
                    initial(id),
                )
                .unwrap();
            assert_eq!(client.session(), old_session(id));
            (id, client)
        })
        .collect();
    assert_eq!(
        host.assign_fixture_owner(VEHICLE, OwnershipGeneration(1), peers[0].1.session(), 100)
            .unwrap()
            .generation,
        OwnershipGeneration(2)
    );
    for seq in 1..=COMMITTED {
        advance(&mut host, &peers, seq);
    }
    // All three lifecycle classes share the same committed capture boundary.
    let mut active = Vec::new();
    let mut suspended = 0;
    let mut offline = 0;
    for (id, client) in peers.drain(..) {
        match id % 3 {
            1 => active.push((id, client)),
            2 => {
                host.disconnect_fixture(client.session()).unwrap();
                suspended += 1;
            }
            _ => {
                host.logout_fixture(client.session()).unwrap();
                offline += 1;
            }
        }
    }
    assert_eq!(host.unclaimed_character_count(), offline);
    let capture = host.capture_population_checkpoint(SCOPE).unwrap();
    let world = check_saved(&capture, players);
    let bytes =
        write_population_checkpoint(&root.join(format!("tick-{COMMITTED:020}.flwc")), &capture)
            .map_err(|e| format!("population publication: {e:?}"))?;
    for seq in COMMITTED + 1..=COMMITTED + LOST {
        advance(&mut host, &active, seq);
    }
    for (_, client) in &active {
        client
            .try_submit(Command::Input(input(COMMITTED + LOST + 1, 1.0, 0.0)))
            .unwrap();
    }
    let mut partial = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(format!("tick-{:020}.flwc.pending", COMMITTED + LOST)))
        .map_err(|e| e.to_string())?;
    partial
        .write_all(PENDING)
        .and_then(|()| partial.sync_all())
        .map_err(|e| e.to_string())?;
    drop(partial);
    let mut out = io::stdout().lock();
    writeln!(out, "population_ready published_tick={COMMITTED} live_tick={} players={players} entities={} active={} suspended={suspended} offline={offline} bytes={bytes} high_water={}", host.world().tick(), NON_PLAYERS + players, active.len(), world.high_water()).and_then(|()| out.flush()).map_err(|e| e.to_string())?;
    let _ = io::stdin().lock().read(&mut [0; 1]);
    Err("population restart barrier released without supervisor termination".into())
}

pub(super) fn restore(root: &Path, players: usize) -> Result<(), String> {
    let latest = read_latest_population_checkpoint(root, SCOPE)
        .map_err(|e| format!("population latest rejected: {e:?}"))?;
    assert_eq!(
        (
            latest.tick,
            latest.pending_count,
            latest.newest_pending_tick
        ),
        (COMMITTED, 1, Some(COMMITTED + LOST))
    );
    let capture = PopulationCheckpoint::decode(&latest.bytes, SCOPE).unwrap();
    let saved = check_saved(&capture, players);
    let mut host = Host::from_population_checkpoint(&latest.bytes, SCOPE).unwrap();
    assert_eq!(host.unclaimed_character_count(), players);
    assert_eq!(host.world().entities().len(), NON_PLAYERS);
    for r in saved.entities() {
        assert_eq!(host.world().entities()[&r.entity.id], r.entity);
    }
    let lease = host.world().ownership(VEHICLE).unwrap();
    assert_eq!(
        (
            lease.generation,
            lease.owner,
            lease.expires_at_tick,
            lease.last_applied_input
        ),
        (OwnershipGeneration(3), None, None, 0)
    );
    let mut peers = Vec::new();
    for r in capture.characters() {
        assert!(host.world().session(old_session(r.account.0)).is_none());
        let c = host
            .admit_saved_fixture(r.account, ConnectionId(r.account.0 + 1000), r.character)
            .unwrap();
        let session = host.world().session(c.session()).unwrap();
        assert!(session.entity.0 > saved.high_water() && c.session().0 > saved.high_water());
        let entity = host.world().entities()[&session.entity];
        assert_eq!(
            (
                entity.position,
                entity.dimension,
                session.last_applied_input
            ),
            (r.position, r.dimension, 0)
        );
        peers.push((r, c));
    }
    assert_eq!(host.unclaimed_character_count(), 0);
    assert_eq!(host.world().entities().len(), NON_PLAYERS + players);
    let full = host.tick_once().unwrap();
    assert_eq!(
        (full.tick, full.sent, full.backpressure, full.rejected),
        (COMMITTED + 1, players, 0, 0)
    );
    for (_, c) in &peers {
        let view = c.try_receive().unwrap();
        assert_eq!(
            (view.tick, view.baseline, view.last_input),
            (COMMITTED + 1, None, 0)
        );
        let own = host.world().session(c.session()).unwrap().entity;
        assert!(view.upserts.iter().any(|entity| entity.id == own));
        c.try_submit(Command::Input(input(1, 0.0, 1.0))).unwrap();
    }
    let moved = host.tick_once().unwrap();
    assert_eq!(
        (
            moved.movement_applied,
            moved.sent,
            moved.backpressure,
            moved.rejected
        ),
        (players, players, 0, 0)
    );
    for (r, c) in &peers {
        let view = c.try_receive().unwrap();
        assert_eq!((view.tick, view.last_input), (COMMITTED + 2, 1));
        let session = host.world().session(c.session()).unwrap();
        assert_eq!(
            host.world().entities()[&session.entity].position,
            advance_position(r.position, input(1, 0.0, 1.0)).unwrap()
        );
    }
    host.shutdown();
    assert_eq!(host.unclaimed_character_count(), players);
    let recovered = host.capture_population_checkpoint(SCOPE).unwrap();
    let high_water = CheckpointCapture::decode(recovered.world_bytes())
        .unwrap()
        .high_water();
    assert_eq!(high_water, saved.high_water() + players as u64 * 2);
    let bytes = write_population_checkpoint(&root.join("recovered.flwc"), &recovered)
        .map_err(|e| format!("population recovery publication: {e:?}"))?;
    println!("population_restored restored_tick={COMMITTED} recovered_tick={} players={players} entities={} bytes={bytes} high_water={high_water} full_views={} applied_inputs={} fresh_generation={} pending={}", recovered.tick(), NON_PLAYERS + players, full.sent, moved.movement_applied, lease.generation.0, latest.pending_count);
    Ok(())
}
