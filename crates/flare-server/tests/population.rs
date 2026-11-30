use flare_core::*;
use flare_server::{
    checkpoint::CheckpointRunError,
    population::{
        read_latest_population_checkpoint, read_population_checkpoint, write_population_checkpoint,
        PeriodicPopulationCheckpoints, PopulationCatalogError, PopulationStoreError,
    },
    Command, Host, HostError,
};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "flare-population-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        for name in [
            "one.flwc",
            "one.flwc.pending",
            "bad.flwc",
            "oversized.flwc",
            "tick-00000000000000000001.flwc",
            "tick-00000000000000000001.flwc.pending",
            "tick-00000000000000000002.flwc",
            "tick-00000000000000000003.flwc",
            "tick-00000000000000000009.flwc.pending",
        ] {
            let _ = fs::remove_file(self.0.join(name));
        }
        for i in 0..=flare_server::checkpoint::MAX_CATALOG_ENTRIES {
            let _ = fs::remove_file(self.0.join(format!("ignored-{i}")));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

#[test]
fn paced_population_worker_publishes_and_latest_restore_is_scoped_and_fail_closed() {
    let dir = Temp::new();
    let mut host = Host::default().with_population_scope(17).unwrap();
    let a = host
        .admit_fixture(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            2,
            Vec3::default(),
        )
        .unwrap();
    let b = host
        .admit_fixture(
            AccountId(2),
            ConnectionId(2),
            CharacterId(2),
            3,
            Vec3::new(4.0, 0.0, 0.0),
        )
        .unwrap();
    host.logout_fixture(b.session()).unwrap();
    a.try_submit(Command::Input(Input {
        sequence: 1,
        x: 1.0,
        y: 0.0,
    }))
    .unwrap();
    let worker = PeriodicPopulationCheckpoints::start(dir.0.clone(), 17, 1, 1).unwrap();
    let (run, report) = host
        .run_with_population_checkpoints(&AtomicBool::new(false), 1, worker)
        .unwrap();
    assert_eq!(run.ticks, 1);
    assert_eq!(
        (report.submitted, report.written, report.last_written_tick),
        (1, 1, Some(1))
    );
    assert_eq!(host.unclaimed_character_count(), 2);
    assert!(a.try_receive().is_err());
    let pending = dir.0.join("tick-00000000000000000009.flwc.pending");
    fs::write(&pending, b"original incomplete population fixture").unwrap();
    let latest = read_latest_population_checkpoint(&dir.0, 17).unwrap();
    assert_eq!(
        (
            latest.tick,
            latest.pending_count,
            latest.newest_pending_tick
        ),
        (1, 1, Some(9))
    );
    assert_eq!(
        PopulationCheckpoint::decode(&latest.bytes, 17)
            .unwrap()
            .characters(),
        host.capture_population_checkpoint(17).unwrap().characters()
    );
    let fresh = Host::from_population_checkpoint(&latest.bytes, 17).unwrap();
    assert_eq!(fresh.unclaimed_character_count(), 2);
    assert!(matches!(
        read_latest_population_checkpoint(&dir.0, 18),
        Err(PopulationCatalogError::Revision {
            tick: 1,
            error: PopulationStoreError::Invalid(PopulationError::Scope)
        })
    ));
    let newer = dir.0.join("tick-00000000000000000002.flwc");
    fs::write(&newer, &latest.bytes).unwrap();
    assert!(matches!(
        read_latest_population_checkpoint(&dir.0, 17),
        Err(PopulationCatalogError::TickMismatch {
            expected: 2,
            actual: 1
        })
    ));
    fs::write(&newer, b"original corrupt newer population fixture").unwrap();
    assert!(matches!(
        read_latest_population_checkpoint(&dir.0, 17),
        Err(PopulationCatalogError::Revision { tick: 2, .. })
    ));
    assert_eq!(
        fs::read(&pending).unwrap(),
        b"original incomplete population fixture"
    );
    assert_eq!(
        fs::read(dir.0.join("tick-00000000000000000001.flwc")).unwrap(),
        latest.bytes
    );
    for i in 0..=flare_server::checkpoint::MAX_CATALOG_ENTRIES {
        fs::write(dir.0.join(format!("ignored-{i}")), []).unwrap();
    }
    assert!(matches!(
        read_latest_population_checkpoint(&dir.0, 17),
        Err(PopulationCatalogError::EntryLimit)
    ));
}

#[test]
fn periodic_population_collision_and_scope_mismatch_never_overwrite() {
    let dir = Temp::new();
    let mut previous = World::default();
    previous.step();
    let capture = previous.capture_population_checkpoint(7, &[]).unwrap();
    let target = dir.0.join("tick-00000000000000000001.flwc");
    write_population_checkpoint(&target, &capture).unwrap();
    let original = fs::read(&target).unwrap();
    let mut host = Host::default().with_population_scope(7).unwrap();
    let worker = PeriodicPopulationCheckpoints::start(dir.0.clone(), 8, 1, 1).unwrap();
    assert!(matches!(
        host.run_with_population_checkpoints(&AtomicBool::new(false), 1, worker),
        Err(CheckpointRunError::InvalidConfig)
    ));
    assert_eq!(host.world().tick(), 0);
    let worker = PeriodicPopulationCheckpoints::start(dir.0.clone(), 7, 1, 1).unwrap();
    assert!(matches!(
        host.run_with_population_checkpoints(&AtomicBool::new(false), 1, worker),
        Err(CheckpointRunError::PopulationRevisionFailed { tick: 1, .. })
    ));
    assert_eq!(host.tick_once(), Err(HostError::Stopped));
    assert_eq!(fs::read(&target).unwrap(), original);
    assert!(!dir
        .0
        .join("tick-00000000000000000001.flwc.pending")
        .exists());
}

#[test]
fn trusted_saved_position_admission_is_atomic_and_preserves_unclaimed_records() {
    let mut source = Host::default().with_reconnect_grace(5).unwrap();
    source.spawn_fixture_object(2, Vec3::default()).unwrap();
    let a = source
        .admit_fixture(
            AccountId(11),
            ConnectionId(51),
            CharacterId(21),
            2,
            Vec3::new(1.0, 2.0, 3.0),
        )
        .unwrap();
    let b = source
        .admit_fixture(
            AccountId(12),
            ConnectionId(52),
            CharacterId(22),
            7,
            Vec3::new(4.0, 5.0, 6.0),
        )
        .unwrap();
    a.try_submit(Command::Input(Input {
        sequence: 9,
        x: 1.0,
        y: 0.0,
    }))
    .unwrap();
    source.tick_once().unwrap();
    source.disconnect_fixture(b.session()).unwrap();
    let capture = source.capture_population_checkpoint(45).unwrap();
    let expected = capture.characters().to_vec();
    let high_water = CheckpointCapture::decode(capture.world_bytes())
        .unwrap()
        .high_water();
    let dir = Temp::new();
    let path = dir.0.join("one.flwc");
    write_population_checkpoint(&path, &capture).unwrap();
    assert!(write_population_checkpoint(&path, &capture).is_err());
    assert!(write_population_checkpoint(&dir.0.join("one.flw"), &capture).is_err());
    assert!(matches!(
        read_population_checkpoint(&path, 46),
        Err(PopulationStoreError::Invalid(PopulationError::Scope))
    ));
    let bytes = read_population_checkpoint(&path, 45).unwrap();
    source.shutdown();
    let mut host = Host::from_population_checkpoint(&bytes, 45).unwrap();
    assert_eq!(host.unclaimed_character_count(), 2);
    assert_eq!(host.world().entities().len(), 1);
    assert!(
        host.world().session(a.session()).is_none() && host.world().session(b.session()).is_none()
    );
    assert!(matches!(
        host.admit_fixture(
            AccountId(11),
            ConnectionId(1),
            CharacterId(99),
            0,
            Vec3::default()
        ),
        Err(HostError::SavedCharacterRequired)
    ));
    assert!(matches!(
        host.admit_saved_fixture(AccountId(12), ConnectionId(1), CharacterId(21)),
        Err(HostError::SavedCharacterNotFound)
    ));
    let unrelated = host
        .admit_fixture(
            AccountId(99),
            ConnectionId(9),
            CharacterId(99),
            0,
            Vec3::default(),
        )
        .unwrap();
    assert!(matches!(
        host.admit_saved_fixture(AccountId(11), ConnectionId(9), CharacterId(21)),
        Err(HostError::World(WorldError::DuplicateLogin))
    ));
    assert_eq!(host.unclaimed_character_count(), 2);
    let fresh = host
        .admit_saved_fixture(AccountId(11), ConnectionId(10), CharacterId(21))
        .unwrap();
    let session = host.world().session(fresh.session()).unwrap();
    assert!(fresh.session().0 > high_water && session.entity.0 > high_water);
    assert_eq!(session.last_applied_input, 0);
    let entity = host.world().entities()[&session.entity];
    assert_eq!(
        (entity.dimension, entity.position),
        (expected[0].dimension, expected[0].position)
    );
    assert_eq!(host.unclaimed_character_count(), 1);
    assert!(matches!(
        host.admit_saved_fixture(AccountId(11), ConnectionId(11), CharacterId(21)),
        Err(HostError::SavedCharacterNotFound)
    ));
    host.tick_once().unwrap();
    assert_eq!(fresh.try_receive().unwrap().baseline, None);
    unrelated.try_receive().unwrap();
    let next = host.capture_population_checkpoint(45).unwrap();
    assert_eq!(next.characters().len(), 3);
    assert!(next.characters().contains(&expected[1]));
    assert_eq!(
        host.capture_population_checkpoint(46).unwrap_err(),
        PopulationError::Scope
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let mut bad = bytes.clone();
    bad.pop();
    fs::write(dir.0.join("bad.flwc"), bad).unwrap();
    fs::write(
        dir.0.join("oversized.flwc"),
        vec![0; MAX_POPULATION_BYTES + 1],
    )
    .unwrap();
    assert!(read_population_checkpoint(&dir.0.join("bad.flwc"), 45).is_err());
    assert!(read_population_checkpoint(&dir.0.join("oversized.flwc"), 45).is_err());
}

#[test]
fn full_capacity_population_reserves_all_restored_character_slots() {
    let mut source = Host::default();
    for i in 0..MAX_ENTITIES - MAX_PLAYERS {
        source
            .spawn_fixture_object((i % 4) as u32, Vec3::new((i % 100) as f32, 0.0, 0.0))
            .unwrap();
    }
    let clients: Vec<_> = (1..=MAX_PLAYERS as u64)
        .map(|i| {
            source
                .admit_fixture(
                    AccountId(i),
                    ConnectionId(i),
                    CharacterId(i),
                    (i % 4) as u32,
                    Vec3::new(i as f32, 0.0, 0.0),
                )
                .unwrap()
        })
        .collect();
    source.tick_once().unwrap();
    let capture = source.capture_population_checkpoint(9).unwrap();
    let high_water = CheckpointCapture::decode(capture.world_bytes())
        .unwrap()
        .high_water();
    let bytes = capture.encode();
    assert_eq!(capture.characters().len(), MAX_PLAYERS);
    source.shutdown();
    drop(clients);
    let mut host = Host::from_population_checkpoint(&bytes, 9).unwrap();
    assert!(matches!(
        host.spawn_fixture_object(0, Vec3::default()),
        Err(HostError::World(WorldError::Capacity))
    ));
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
    let clients: Vec<_> = capture
        .characters()
        .iter()
        .map(|record| {
            let c = host
                .admit_saved_fixture(
                    record.account,
                    ConnectionId(record.account.0 + 1000),
                    record.character,
                )
                .unwrap();
            let s = host.world().session(c.session()).unwrap();
            let own = host.world().entities()[&s.entity];
            assert!(s.entity.0 > high_water);
            assert_eq!(
                (own.dimension, own.position),
                (record.dimension, record.position)
            );
            c
        })
        .collect();
    assert_eq!(host.unclaimed_character_count(), 0);
    assert_eq!(host.world().entities().len(), MAX_ENTITIES);
    let report = host.tick_once().unwrap();
    assert_eq!(report.sent, MAX_PLAYERS);
    for c in clients {
        let view = c.try_receive().unwrap();
        assert_eq!(view.baseline, None);
        assert_eq!(view.last_input, 0);
    }
    assert_eq!(
        host.capture_population_checkpoint(9).unwrap().characters(),
        capture.characters()
    );
}

#[test]
fn scoped_logout_suspension_expiry_and_shutdown_retain_only_committed_positions() {
    let mut host = Host::default()
        .with_population_scope(77)
        .unwrap()
        .with_reconnect_grace(2)
        .unwrap();
    assert!(matches!(
        host.admit_fixture(
            AccountId(0),
            ConnectionId(1),
            CharacterId(2),
            0,
            Vec3::default()
        ),
        Err(HostError::InvalidPopulationIdentity)
    ));
    let a = host
        .admit_fixture(
            AccountId(11),
            ConnectionId(51),
            CharacterId(21),
            2,
            Vec3::default(),
        )
        .unwrap();
    let b = host
        .admit_fixture(
            AccountId(12),
            ConnectionId(52),
            CharacterId(22),
            7,
            Vec3::new(4.0, 5.0, 6.0),
        )
        .unwrap();
    let vehicle = host
        .spawn_fixture_dynamic(EntityKind::Vehicle, 2, Vec3::default())
        .unwrap();
    let lease = host
        .assign_fixture_owner(vehicle, OwnershipGeneration(1), a.session(), 100)
        .unwrap();
    a.try_submit(Command::Input(Input {
        sequence: 1,
        x: 1.0,
        y: 0.0,
    }))
    .unwrap();
    host.tick_once().unwrap();
    let committed =
        host.world().entities()[&host.world().session(a.session()).unwrap().entity].position;
    a.try_submit(Command::Input(Input {
        sequence: 2,
        x: 1.0,
        y: 0.0,
    }))
    .unwrap();
    host.logout_fixture(a.session()).unwrap();
    assert!(host.world().session(a.session()).is_none());
    assert!(a.try_receive().is_err());
    assert_eq!(host.world().ownership(vehicle).unwrap().owner, None);
    assert!(host.world().ownership(vehicle).unwrap().generation > lease.generation);
    assert_eq!(host.unclaimed_character_count(), 1);
    assert_eq!(
        host.capture_population_checkpoint(77).unwrap().characters()[0].position,
        committed
    );
    assert!(matches!(
        host.logout_fixture(a.session()),
        Err(HostError::World(WorldError::UnknownSession))
    ));
    assert!(matches!(
        host.admit_fixture(
            AccountId(11),
            ConnectionId(53),
            CharacterId(21),
            0,
            Vec3::default()
        ),
        Err(HostError::SavedCharacterRequired)
    ));

    let fresh = host
        .admit_saved_fixture(AccountId(11), ConnectionId(53), CharacterId(21))
        .unwrap();
    assert_ne!(fresh.session(), a.session());
    assert_eq!(
        host.world()
            .session(fresh.session())
            .unwrap()
            .last_applied_input,
        0
    );
    fresh
        .try_submit(Command::Input(Input {
            sequence: 1,
            x: 1.0,
            y: 0.0,
        }))
        .unwrap();
    host.disconnect_fixture(b.session()).unwrap();
    assert_eq!(host.unclaimed_character_count(), 0); // grace still owns the entity
    let first = host.tick_once().unwrap();
    assert_eq!(first.expired, 0);
    let full = fresh.try_receive().unwrap();
    assert_eq!(full.baseline, None);
    assert_eq!(full.last_input, 1);
    let second = host.tick_once().unwrap();
    assert_eq!(second.expired, 1);
    assert_eq!(host.unclaimed_character_count(), 1);
    assert!(host.world().session(b.session()).is_none());
    assert!(matches!(
        host.resume_fixture(
            b.session(),
            AccountId(12),
            CharacterId(22),
            ConnectionId(54)
        ),
        Err(HostError::NotSuspended)
    ));
    assert_eq!(
        host.capture_population_checkpoint(77).unwrap().characters()[1].position,
        Vec3::new(4.0, 5.0, 6.0)
    );
    let b2 = host
        .admit_saved_fixture(AccountId(12), ConnectionId(54), CharacterId(22))
        .unwrap();
    host.disconnect_fixture(b2.session()).unwrap();
    host.logout_fixture(b2.session()).unwrap(); // explicit logout of a suspended session
    assert_eq!(host.unclaimed_character_count(), 1);
    let before = host
        .capture_population_checkpoint(77)
        .unwrap()
        .characters()
        .to_vec();
    host.shutdown();
    host.shutdown();
    assert_eq!(host.unclaimed_character_count(), 2);
    let after = host.capture_population_checkpoint(77).unwrap();
    assert_eq!(after.characters(), before);
    assert_eq!(host.world().entities().len(), 1);
    assert!(matches!(
        host.admit_saved_fixture(AccountId(11), ConnectionId(99), CharacterId(21)),
        Err(HostError::Stopped)
    ));
    let dir = Temp::new();
    let path = dir.0.join("one.flwc");
    write_population_checkpoint(&path, &after).unwrap();
    let restored =
        Host::from_population_checkpoint(&read_population_checkpoint(&path, 77).unwrap(), 77)
            .unwrap();
    assert_eq!(restored.unclaimed_character_count(), 2);
    assert_eq!(
        restored
            .capture_population_checkpoint(77)
            .unwrap()
            .characters(),
        before
    );
}

#[test]
fn scoped_implicit_disconnect_discards_queued_input_and_unscoped_behavior_is_unchanged() {
    assert!(matches!(
        Host::default().with_population_scope(0),
        Err(HostError::InvalidPopulationScope)
    ));
    let mut host = Host::default().with_population_scope(3).unwrap();
    let c = host
        .admit_fixture(
            AccountId(1),
            ConnectionId(2),
            CharacterId(3),
            9,
            Vec3::new(1.0, 2.0, 3.0),
        )
        .unwrap();
    c.try_submit(Command::Input(Input {
        sequence: 1,
        x: 1.0,
        y: 0.0,
    }))
    .unwrap();
    drop(c);
    let tick = host.tick_once().unwrap();
    assert_eq!((tick.disconnected, tick.movement_applied), (1, 0));
    assert_eq!(
        host.capture_population_checkpoint(3).unwrap().characters()[0].position,
        Vec3::new(1.0, 2.0, 3.0)
    );
    assert!(matches!(
        host.with_population_scope(4),
        Err(HostError::InvalidPopulationScope)
    ));
    let mut plain = Host::default();
    let c = plain
        .admit_fixture(
            AccountId(1),
            ConnectionId(2),
            CharacterId(3),
            0,
            Vec3::default(),
        )
        .unwrap();
    plain.logout_fixture(c.session()).unwrap();
    assert_eq!(plain.unclaimed_character_count(), 0);
    assert!(plain
        .capture_population_checkpoint(3)
        .unwrap()
        .characters()
        .is_empty());
    let _new = plain
        .admit_fixture(
            AccountId(1),
            ConnectionId(4),
            CharacterId(3),
            0,
            Vec3::default(),
        )
        .unwrap();
    assert!(matches!(
        plain.with_population_scope(3),
        Err(HostError::InvalidPopulationScope)
    ));
}

#[test]
fn scoped_resume_inside_grace_preserves_session_until_explicit_logout() {
    let mut host = Host::default()
        .with_population_scope(99)
        .unwrap()
        .with_reconnect_grace(4)
        .unwrap();
    let old = host
        .admit_fixture(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    old.try_submit(Command::Input(Input {
        sequence: 7,
        x: 1.0,
        y: 0.0,
    }))
    .unwrap();
    host.tick_once().unwrap();
    let id = host.world().session(old.session()).unwrap().entity;
    let before = host.world().entities()[&id].position;
    host.disconnect_fixture(old.session()).unwrap();
    assert_eq!(host.unclaimed_character_count(), 0);
    assert!(matches!(
        host.admit_saved_fixture(AccountId(1), ConnectionId(2), CharacterId(1)),
        Err(HostError::SavedCharacterNotFound)
    ));
    host.tick_once().unwrap();
    let resumed = host
        .resume_fixture(old.session(), AccountId(1), CharacterId(1), ConnectionId(2))
        .unwrap();
    assert_eq!(resumed.session(), old.session());
    assert_eq!(host.world().session(resumed.session()).unwrap().entity, id);
    assert_eq!(
        host.world()
            .session(resumed.session())
            .unwrap()
            .last_applied_input,
        7
    );
    assert_eq!(host.world().entities()[&id].position, before);
    host.logout_fixture(resumed.session()).unwrap();
    assert_eq!(host.unclaimed_character_count(), 1);
    let fresh = host
        .admit_saved_fixture(AccountId(1), ConnectionId(3), CharacterId(1))
        .unwrap();
    assert_ne!(fresh.session(), old.session());
    assert_eq!(
        host.world()
            .session(fresh.session())
            .unwrap()
            .last_applied_input,
        0
    );
    assert_eq!(
        host.world().entities()[&host.world().session(fresh.session()).unwrap().entity].position,
        before
    );
}
