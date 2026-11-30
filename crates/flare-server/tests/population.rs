use flare_core::*;
use flare_server::{
    population::{read_population_checkpoint, write_population_checkpoint, PopulationStoreError},
    Command, Host, HostError,
};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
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
        for name in ["one.flwc", "one.flwc.pending", "bad.flwc", "oversized.flwc"] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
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
