//! Original owned-process checkpoint recovery fixture. No game or network.
use flare_core::{
    advance_position, AccountId, CharacterId, CheckpointCapture, ConnectionId, EntityId,
    EntityKind, Input, OwnedInput, OwnershipGeneration, SessionId, Vec3, MAX_ENTITIES,
};
use flare_server::{
    checkpoint::{read_latest_revision, write_revision},
    Host, LocalClient,
};
use std::{
    fs::OpenOptions,
    io::{self, Read, Write},
    path::Path,
};

#[path = "checkpoint_restart_fixture/population.rs"]
mod population;

const COMMITTED: u64 = 4;
const LOST: u64 = 2;
const VEHICLE: EntityId = EntityId(1);
const NPC: EntityId = EntityId(2);
const PENDING: &[u8] = b"original incomplete next revision\n";

fn input(sequence: u64, x: f32, y: f32) -> Input {
    Input { sequence, x, y }
}
fn vehicle_position(ticks: u64) -> Vec3 {
    (1..=ticks).fold(Vec3::default(), |p, s| {
        advance_position(p, input(s, 1.0, 0.0)).unwrap()
    })
}
fn npc_position(ticks: u64) -> Vec3 {
    (1..=ticks).fold(Vec3::new(0.0, 5.0, 0.0), |p, s| {
        advance_position(p, input(s, 0.0, 1.0)).unwrap()
    })
}
fn object_position(id: u64) -> Vec3 {
    Vec3::new((id % 100) as f32, ((id / 100) % 100) as f32, 0.0)
}
fn object_dimension(id: u64) -> u32 {
    (id % 4) as u32
}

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

fn move_both(host: &mut Host, client: &LocalClient, sequence: u64) {
    for (entity, motion) in [
        (VEHICLE, input(sequence, 1.0, 0.0)),
        (NPC, input(sequence, 0.0, 1.0)),
    ] {
        let generation = host.world().ownership(entity).unwrap().generation;
        client
            .try_submit_owned(OwnedInput {
                entity,
                generation,
                input: motion,
            })
            .unwrap();
    }
    let tick = host.tick_once().unwrap();
    assert_eq!((tick.rejected, tick.sent, tick.backpressure), (0, 1, 0));
    assert_eq!(client.try_receive().unwrap().tick, tick.tick);
    assert_eq!(
        host.world().entities()[&VEHICLE].position,
        vehicle_position(sequence)
    );
    assert_eq!(
        host.world().entities()[&NPC].position,
        npc_position(sequence)
    );
}

fn check_saved(bytes: &[u8], count: usize) -> CheckpointCapture {
    let capture = CheckpointCapture::decode(bytes).unwrap();
    assert_eq!(capture.tick(), COMMITTED);
    assert_eq!(capture.high_water(), count as u64 + 2);
    assert_eq!(capture.entities().len(), count);
    for (index, record) in capture.entities().enumerate() {
        let id = (index + 1) as u64;
        let (kind, dimension, position, generation) = match id {
            1 => (EntityKind::Vehicle, 0, vehicle_position(COMMITTED), 2),
            2 => (EntityKind::Npc, 0, npc_position(COMMITTED), 2),
            _ => (
                EntityKind::Object,
                object_dimension(id),
                object_position(id),
                0,
            ),
        };
        assert_eq!(
            (
                record.entity.id,
                record.entity.kind,
                record.entity.dimension,
                record.entity.position,
                record.generation
            ),
            (EntityId(id), kind, dimension, position, generation)
        );
    }
    capture
}

fn prepare(root: &Path, count: usize) -> Result<(), String> {
    let mut host = Host::default();
    assert_eq!(
        host.spawn_fixture_dynamic(EntityKind::Vehicle, 0, Vec3::default())
            .unwrap(),
        VEHICLE
    );
    assert_eq!(
        host.spawn_fixture_dynamic(EntityKind::Npc, 0, npc_position(0))
            .unwrap(),
        NPC
    );
    for id in 3..=count as u64 {
        assert_eq!(
            host.spawn_fixture_object(object_dimension(id), object_position(id))
                .unwrap(),
            EntityId(id)
        );
    }
    let client = admit(&mut host, 1);
    for entity in [VEHICLE, NPC] {
        assert_eq!(
            host.assign_fixture_owner(entity, OwnershipGeneration(1), client.session(), 100)
                .unwrap()
                .generation,
            OwnershipGeneration(2)
        );
    }
    for seq in 1..=COMMITTED {
        move_both(&mut host, &client, seq);
    }
    let bytes = host.world().capture_checkpoint();
    check_saved(&bytes, count);
    write_revision(&root.join(format!("tick-{COMMITTED:020}.flw")), &bytes)
        .map_err(|e| format!("publish: {e:?}"))?;
    for seq in COMMITTED + 1..=COMMITTED + LOST {
        move_both(&mut host, &client, seq);
    }
    // Deliberately incomplete original staging fixture, not a published revision.
    let mut partial = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(format!("tick-{:020}.flw.pending", COMMITTED + LOST)))
        .map_err(|e| e.to_string())?;
    partial
        .write_all(PENDING)
        .and_then(|()| partial.sync_all())
        .map_err(|e| e.to_string())?;
    drop(partial);
    let mut out = io::stdout().lock();
    writeln!(out, "restart_ready published_tick={COMMITTED} live_tick={} entities={count} bytes={} high_water={}", host.world().tick(), bytes.len(), count + 2).and_then(|()| out.flush()).map_err(|e| e.to_string())?;
    // Only the owned supervisor may stop this process. No graceful shutdown.
    let _ = io::stdin().lock().read(&mut [0; 1]);
    Err("restart barrier released without supervisor termination".into())
}

fn restore(root: &Path, count: usize) -> Result<(), String> {
    let latest = read_latest_revision(root).map_err(|e| format!("latest rejected: {e:?}"))?;
    assert_eq!(
        (
            latest.tick,
            latest.pending_count,
            latest.newest_pending_tick
        ),
        (COMMITTED, 1, Some(COMMITTED + LOST))
    );
    let capture = check_saved(&latest.bytes, count);
    let mut host =
        Host::from_checkpoint(&latest.bytes).map_err(|e| format!("restore rejected: {e:?}"))?;
    assert_eq!(host.world().tick(), COMMITTED);
    assert_eq!(host.world().entities().len(), count);
    assert!(host.world().session(SessionId(count as u64 + 1)).is_none());
    for record in capture.entities() {
        assert_eq!(host.world().entities()[&record.entity.id], record.entity);
    }
    for entity in [VEHICLE, NPC] {
        let lease = host.world().ownership(entity).unwrap();
        assert_eq!(lease.generation, OwnershipGeneration(3));
        assert_eq!(
            (lease.owner, lease.expires_at_tick, lease.last_applied_input),
            (None, None, 0)
        );
    }
    let client = admit(&mut host, 2);
    assert_eq!(client.session(), SessionId(count as u64 + 3));
    let own = host.world().session(client.session()).unwrap().entity;
    assert_eq!(own, EntityId(count as u64 + 4));
    let lease = host
        .assign_fixture_owner(VEHICLE, OwnershipGeneration(3), client.session(), 100)
        .unwrap();
    assert_eq!(lease.generation, OwnershipGeneration(4));
    client
        .try_submit_owned(OwnedInput {
            entity: VEHICLE,
            generation: lease.generation,
            input: input(1, 1.0, 0.0),
        })
        .unwrap();
    let tick = host.tick_once().unwrap();
    assert_eq!((tick.tick, tick.rejected, tick.sent), (COMMITTED + 1, 0, 1));
    let view = client.try_receive().unwrap();
    assert_eq!((view.tick, view.baseline), (COMMITTED + 1, None));
    assert!(view.upserts.iter().any(|e| e.id == own));
    assert_eq!(
        host.world().entities()[&VEHICLE].position,
        vehicle_position(COMMITTED + 1)
    );
    assert_eq!(
        host.world().entities()[&NPC].position,
        npc_position(COMMITTED)
    );
    let bytes = host.world().capture_checkpoint();
    let recovered = CheckpointCapture::decode(&bytes).unwrap();
    assert_eq!(
        (
            recovered.tick(),
            recovered.high_water(),
            recovered.entities().len()
        ),
        (COMMITTED + 1, count as u64 + 4, count)
    );
    write_revision(&root.join("recovered.flw"), &bytes)
        .map_err(|e| format!("recovery publication: {e:?}"))?;
    host.shutdown();
    println!("restart_restored restored_tick={COMMITTED} recovered_tick={} entities={count} bytes={} high_water={} fresh_generation={} pending={}", recovered.tick(), bytes.len(), recovered.high_water(), lease.generation.0, latest.pending_count);
    Ok(())
}

fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let command = args.next().ok_or("missing fixture command")?;
    let root = args.next().ok_or("missing trusted fixture directory")?;
    let count = args
        .next()
        .and_then(|v| v.to_str()?.parse::<usize>().ok())
        .ok_or("invalid fixture count")?;
    if args.next().is_some() {
        return Err("invalid restart fixture arguments".into());
    }
    let root = Path::new(&root);
    if command == "prepare-population" || command == "restore-population" {
        if !(1..=flare_core::MAX_PLAYERS).contains(&count) {
            return Err("invalid population restart fixture arguments".into());
        }
        return if command == "prepare-population" {
            population::prepare(root, count)
        } else {
            population::restore(root, count)
        };
    }
    if !(2..MAX_ENTITIES).contains(&count) {
        return Err("invalid restart fixture arguments".into());
    }
    if command == "prepare" {
        prepare(root, count)
    } else if command == "restore" {
        restore(root, count)
    } else {
        Err("invalid restart fixture command".into())
    }
}
