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

#[test]
fn explicit_256_capacity_preserves_reserved_slots_and_checkpoint_compatibility() {
    use flare_server::population::{
        read_population_checkpoint_with_capacity, write_population_checkpoint_with_capacity,
    };
    let capacity = PlayerCapacity::new(256).unwrap();
    assert_eq!(PlayerCapacity::default().get(), 128);
    for rejected in [0, 257, usize::MAX] {
        assert_eq!(PlayerCapacity::new(rejected), Err(WorldError::Capacity));
    }
    let mut host = Host::with_player_capacity(capacity)
        .with_population_scope(91)
        .unwrap()
        .with_reconnect_grace(2)
        .unwrap();
    let mut clients: Vec<_> = (1..=256)
        .map(|id| {
            host.admit_fixture(
                AccountId(id),
                ConnectionId(id),
                CharacterId(id),
                0,
                Vec3::default(),
            )
            .unwrap()
        })
        .collect();
    assert_eq!(host.world().session_count(), 256);
    let first = clients[0].session();
    let second = clients[1].session();
    host.disconnect_fixture(first).unwrap();
    host.logout_fixture(second).unwrap();
    assert_eq!(host.world().session_count(), 255);
    assert_eq!(host.unclaimed_character_count(), 1);
    let admit_new = |h: &mut Host| {
        h.admit_fixture(
            AccountId(257),
            ConnectionId(257),
            CharacterId(257),
            0,
            Vec3::default(),
        )
    };
    assert!(matches!(
        admit_new(&mut host),
        Err(HostError::World(WorldError::Capacity))
    ));
    assert!(host
        .admit_saved_fixture(AccountId(2), ConnectionId(3), CharacterId(2))
        .is_err());
    assert_eq!(host.unclaimed_character_count(), 1);
    clients[1] = host
        .admit_saved_fixture(AccountId(2), ConnectionId(258), CharacterId(2))
        .unwrap();
    // The failed admissions did not consume identities.
    assert_eq!(clients[1].session(), SessionId(513));
    assert!(host
        .resume_fixture(first, AccountId(1), CharacterId(1), ConnectionId(3))
        .is_err());
    assert!(host.reconnect_deadline(first).is_some());
    clients[0] = host
        .resume_fixture(first, AccountId(1), CharacterId(1), ConnectionId(259))
        .unwrap();
    assert_eq!(clients[0].session(), first);
    assert!(matches!(
        admit_new(&mut host),
        Err(HostError::World(WorldError::Capacity))
    ));
    let capture = host.capture_population_checkpoint(91).unwrap();
    let bytes = capture.encode();
    assert!(PopulationCheckpoint::decode(&bytes, 91).is_err());
    assert_eq!(
        PopulationCheckpoint::decode_with_capacity(&bytes, 91, capacity)
            .unwrap()
            .encode(),
        bytes
    );
    assert!(Host::from_population_checkpoint(&bytes, 91).is_err());
    let dir = Temp::new();
    let path = dir.0.join("final.flwc");
    assert!(write_population_checkpoint(&path, &capture).is_err());
    assert!(!path.exists());
    write_population_checkpoint_with_capacity(&path, &capture, capacity).unwrap();
    assert!(read_population_checkpoint(&path, 91).is_err());
    assert_eq!(
        read_population_checkpoint_with_capacity(&path, 91, capacity).unwrap(),
        bytes
    );
    let revision_path = dir.0.join("tick-00000000000000000000.flwc");
    write_population_checkpoint_with_capacity(&revision_path, &capture, capacity).unwrap();
    assert!(read_latest_population_checkpoint(&dir.0, 91).is_err());
    assert_eq!(
        flare_server::population::read_latest_population_checkpoint_with_capacity(
            &dir.0, 91, capacity
        )
        .unwrap()
        .bytes,
        bytes
    );
    fs::remove_file(&revision_path).unwrap();
    // The offline CLI also requires explicit opt-in to a larger restore.
    let output = dir.0.join("next.flwc");
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_flare-server"))
        .args([
            "--population-scope",
            "91",
            "--player-capacity",
            "256",
            "--ticks",
            "1",
            "--restore",
        ])
        .arg(&path)
        .arg("--checkpoint")
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let restored_bytes = read_population_checkpoint_with_capacity(&output, 91, capacity).unwrap();
    assert_eq!(
        PopulationCheckpoint::decode_with_capacity(&restored_bytes, 91, capacity)
            .unwrap()
            .characters()
            .len(),
        256
    );
    let mut restored = Host::from_population_checkpoint_with_capacity(&bytes, 91, capacity)
        .unwrap()
        .with_reconnect_grace(1)
        .unwrap();
    assert_eq!(restored.unclaimed_character_count(), 256);
    assert!(matches!(
        admit_new(&mut restored),
        Err(HostError::World(WorldError::Capacity))
    ));
    let ordered: Vec<_> = (1..=256)
        .map(|id| {
            restored
                .admit_saved_fixture(AccountId(id), ConnectionId(id + 300), CharacterId(id))
                .unwrap()
        })
        .collect();
    assert_eq!(ordered.len(), 256);
    assert_eq!(restored.world().session_count(), 256);
    assert_eq!(restored.unclaimed_character_count(), 0);
    assert!(matches!(
        admit_new(&mut restored),
        Err(HostError::World(WorldError::Capacity))
    ));
    restored.disconnect_fixture(ordered[0].session()).unwrap();
    assert_eq!(restored.tick_once().unwrap().expired, 1);
    assert_eq!(restored.world().session_count(), 255);
    assert_eq!(restored.unclaimed_character_count(), 1);
    assert!(matches!(
        admit_new(&mut restored),
        Err(HostError::World(WorldError::Capacity))
    ));
}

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
            "final.flwc",
            "final.flwc.pending",
            "next.flwc",
            "oversized.flwc",
            "tick-00000000000000000001.flwc",
            "tick-00000000000000000001.flwc.pending",
            "tick-00000000000000000002.flwc",
            "tick-00000000000000000003.flwc",
            "tick-00000000000000000004.flwc",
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
fn population_cli_retains_roster_through_direct_and_latest_process_restarts() {
    let source = Temp::new();
    let catalog = Temp::new();
    let output = Temp::new();
    let mut host = Host::default().with_population_scope(37).unwrap();
    host.spawn_fixture_object(3, Vec3::new(1.0, 2.0, 0.0))
        .unwrap();
    let client = host
        .admit_fixture(
            AccountId(1),
            ConnectionId(1),
            CharacterId(7),
            3,
            Vec3::new(5.0, 0.0, 0.0),
        )
        .unwrap();
    host.logout_fixture(client.session()).unwrap();
    let initial = host.capture_population_checkpoint(37).unwrap();
    let initial_path = source.0.join("one.flwc");
    write_population_checkpoint(&initial_path, &initial).unwrap();
    let original = fs::read(&initial_path).unwrap();
    let bin = env!("CARGO_BIN_EXE_flare-server");
    let final_path = output.0.join("final.flwc");
    let first = std::process::Command::new(bin)
        .args(["--population-scope", "37", "--ticks", "2", "--restore"])
        .arg(&initial_path)
        .arg("--checkpoint-dir")
        .arg(&catalog.0)
        .args([
            "--checkpoint-every",
            "2",
            "--checkpoint-max",
            "1",
            "--checkpoint",
        ])
        .arg(&final_path)
        .output()
        .unwrap();
    assert!(first.status.success(), "{:?}", first);
    let stdout = String::from_utf8(first.stdout).unwrap();
    assert!(stdout.contains("start_tick=0 retained_characters=1"));
    assert!(stdout.contains("periodic_population submitted=1 written=1"));
    assert!(stdout.contains("ticks=2 end_tick=2"));
    let latest = read_latest_population_checkpoint(&catalog.0, 37).unwrap();
    assert_eq!(latest.tick, 2);
    assert_eq!(latest.bytes, fs::read(&final_path).unwrap());
    let pending = catalog.0.join("tick-00000000000000000009.flwc.pending");
    fs::write(&pending, b"original pending").unwrap();
    let next_path = output.0.join("next.flwc");
    let second = std::process::Command::new(bin)
        .args([
            "--population-scope",
            "37",
            "--ticks",
            "2",
            "--restore-latest",
        ])
        .arg(&catalog.0)
        .arg("--checkpoint-dir")
        .arg(&catalog.0)
        .args([
            "--checkpoint-every",
            "2",
            "--checkpoint-max",
            "1",
            "--checkpoint",
        ])
        .arg(&next_path)
        .output()
        .unwrap();
    assert!(second.status.success(), "{:?}", second);
    let stdout = String::from_utf8(second.stdout).unwrap();
    assert!(
        stdout.contains("restored_latest_population_tick=2 pending=1 newest_pending_tick=Some(9)")
    );
    assert!(stdout.contains("ticks=2 end_tick=4"));
    let last = read_latest_population_checkpoint(&catalog.0, 37).unwrap();
    assert_eq!(last.tick, 4);
    assert_eq!(last.bytes, fs::read(&next_path).unwrap());
    let decoded = PopulationCheckpoint::decode(&last.bytes, 37).unwrap();
    assert_eq!(decoded.characters(), initial.characters());
    let mut restored = Host::from_population_checkpoint(&last.bytes, 37).unwrap();
    assert_eq!(restored.world().entities().len(), 1);
    assert_eq!(restored.unclaimed_character_count(), 1);
    assert!(restored
        .admit_saved_fixture(AccountId(1), ConnectionId(2), CharacterId(7))
        .is_ok());
    assert_eq!(fs::read(&initial_path).unwrap(), original);
    assert_eq!(
        fs::read(catalog.0.join("tick-00000000000000000002.flwc")).unwrap(),
        latest.bytes
    );
    assert_eq!(fs::read(&pending).unwrap(), b"original pending");
}

#[test]
fn population_cli_rejects_mixed_flags_and_unsafe_output_before_running() {
    let dir = Temp::new();
    let output = dir.0.join("final.flwc");
    let bin = env!("CARGO_BIN_EXE_flare-server");
    for flags in [
        vec!["--population-scope", "0"],
        vec!["--population-scope", "1", "--ticks", "0"],
        vec!["--population-scope", "1", "--ticks", "108001"],
        vec!["--population-scope", "1", "--ticks", "1", "--ticks", "1"],
        vec!["--population-scope", "1", "--checkpoint-every", "1"],
        vec!["--population-scope", "1", "--checkpoint-max", "1"],
        vec!["--population-scope", "1", "--fixture-config", "ignored"],
        vec![
            "--population-scope",
            "1",
            "--compare-checkpoints",
            "ignored",
        ],
        vec![
            "--population-scope",
            "1",
            "--restore",
            "a.flwc",
            "--restore-latest",
            "ignored",
        ],
    ] {
        let result = std::process::Command::new(bin)
            .args(flags)
            .arg("--checkpoint")
            .arg(&output)
            .output()
            .unwrap();
        assert!(!result.status.success(), "{:?}", result);
        assert!(!output.exists());
    }
    for name in ["tick-00000000000000000001.flwc", "wrong.flw"] {
        let path = dir.0.join(name);
        assert!(!std::process::Command::new(bin)
            .args(["--population-scope", "1", "--ticks", "1", "--checkpoint"])
            .arg(&path)
            .output()
            .unwrap()
            .status
            .success());
        assert!(!path.exists());
    }
    let pending = dir.0.join("final.flwc.pending");
    fs::write(&pending, b"original pending").unwrap();
    let run = || {
        std::process::Command::new(bin)
            .args(["--population-scope", "1", "--ticks", "1", "--checkpoint"])
            .arg(&output)
            .output()
            .unwrap()
    };
    assert!(!run().status.success());
    assert!(!output.exists());
    assert_eq!(fs::read(&pending).unwrap(), b"original pending");
    fs::remove_file(&pending).unwrap();
    assert!(run().status.success());
    let original = fs::read(&output).unwrap();
    assert!(!run().status.success());
    assert_eq!(fs::read(&output).unwrap(), original);
}

#[test]
fn population_cli_refuses_wrong_scope_corrupt_latest_and_unrelated_catalog() {
    let dir = Temp::new();
    let output = Temp::new();
    let original_path = dir.0.join("tick-00000000000000000001.flwc");
    let mut world = World::default();
    world.step();
    write_population_checkpoint(
        &original_path,
        &world.capture_population_checkpoint(37, &[]).unwrap(),
    )
    .unwrap();
    let original = fs::read(&original_path).unwrap();
    let bin = env!("CARGO_BIN_EXE_flare-server");
    let final_path = output.0.join("final.flwc");
    let restore = |scope: &str| {
        std::process::Command::new(bin)
            .args([
                "--population-scope",
                scope,
                "--ticks",
                "1",
                "--restore-latest",
            ])
            .arg(&dir.0)
            .arg("--checkpoint")
            .arg(&final_path)
            .output()
            .unwrap()
    };
    assert!(!restore("38").status.success());
    let result = std::process::Command::new(bin)
        .args([
            "--population-scope",
            "37",
            "--ticks",
            "1",
            "--checkpoint-dir",
        ])
        .arg(&dir.0)
        .args(["--checkpoint-every", "1", "--checkpoint-max", "1"])
        .output()
        .unwrap();
    assert!(!result.status.success());
    let newer = dir.0.join("tick-00000000000000000002.flwc");
    fs::write(&newer, b"original corrupt later fixture").unwrap();
    assert!(!restore("37").status.success());
    assert!(!final_path.exists());
    assert_eq!(fs::read(&original_path).unwrap(), original);
    assert_eq!(fs::read(&newer).unwrap(), b"original corrupt later fixture");
}

#[test]
fn population_cli_reserves_catalog_capacity_before_starting() {
    let dir = Temp::new();
    let mut world = World::default();
    world.step();
    let revision = dir.0.join("tick-00000000000000000001.flwc");
    write_population_checkpoint(
        &revision,
        &world.capture_population_checkpoint(7, &[]).unwrap(),
    )
    .unwrap();
    for i in 0..flare_server::checkpoint::MAX_CATALOG_ENTRIES - 2 {
        fs::write(dir.0.join(format!("ignored-{i}")), []).unwrap();
    }
    let original = fs::read(&revision).unwrap();
    let bin = env!("CARGO_BIN_EXE_flare-server");
    let run = |limit: &str| {
        std::process::Command::new(bin)
            .args([
                "--population-scope",
                "7",
                "--ticks",
                "1",
                "--restore-latest",
            ])
            .arg(&dir.0)
            .arg("--checkpoint-dir")
            .arg(&dir.0)
            .args(["--checkpoint-every", "1", "--checkpoint-max", limit])
            .output()
            .unwrap()
    };
    let rejected = run("2");
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("catalog capacity"));
    let next = dir.0.join("tick-00000000000000000002.flwc");
    assert!(!next.exists());
    let accepted = run("1");
    assert!(accepted.status.success(), "{accepted:?}");
    assert_eq!(
        read_latest_population_checkpoint(&dir.0, 7).unwrap().tick,
        2
    );
    assert_eq!(fs::read(&revision).unwrap(), original);
    assert!(!run("1").status.success());
    assert!(!dir.0.join("tick-00000000000000000003.flwc").exists());
    let manual = dir.0.join("final.flwc");
    let rejected = std::process::Command::new(bin)
        .args([
            "--population-scope",
            "7",
            "--ticks",
            "1",
            "--restore-latest",
        ])
        .arg(&dir.0)
        .arg("--checkpoint")
        .arg(&manual)
        .output()
        .unwrap();
    assert!(!rejected.status.success());
    assert!(!manual.exists());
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
fn population_phase_summary_counts_actual_copies_and_correlates_view_clock() {
    let dir = Temp::new();
    let mut host = Host::default().with_population_scope(17).unwrap();
    let client = host
        .admit_fixture(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            2,
            Vec3::default(),
        )
        .unwrap();
    client
        .try_submit(Command::Input(Input {
            sequence: 1,
            x: 1.0,
            y: 0.0,
        }))
        .unwrap();
    let worker = PeriodicPopulationCheckpoints::start(dir.0.clone(), 17, 1, 1).unwrap();
    let (clock, reader) = flare_server::soak::tick_start_clock();
    let profile = host
        .run_phase_summary_with_population_checkpoints(&AtomicBool::new(false), 3, clock, worker)
        .unwrap();
    assert_eq!(profile.run.ticks, 3);
    assert_eq!(profile.run.movement_applied, 1);
    assert_eq!(profile.timing.timing.work.count(), 3);
    assert_eq!(
        profile.timing.timing.work.max(),
        Some(profile.run.max_tick_time)
    );
    assert_eq!(profile.timing.replication.count(), 3);
    assert_eq!(profile.checkpoint_hook.count(), 3);
    assert_eq!(profile.capture_copy.count(), 1);
    assert_eq!(profile.checkpoints.written, 1);
    assert_eq!(profile.checkpoints.submitted, 1);
    assert_eq!(
        profile.checkpoints.skipped_busy + profile.checkpoints.skipped_limit,
        2
    );
    assert_eq!(profile.checkpoints.last_written_tick, Some(1));
    let now = std::time::Instant::now();
    assert!(reader.latency(1, now).unwrap() > reader.latency(3, now).unwrap());
    assert_eq!(reader.latency(4, now), None);
    let latest = read_latest_population_checkpoint(&dir.0, 17).unwrap();
    let capture = PopulationCheckpoint::decode(&latest.bytes, 17).unwrap();
    assert_eq!(
        capture.characters(),
        host.capture_population_checkpoint(17).unwrap().characters()
    );
}

#[test]
fn population_phase_summary_rejects_bad_scope_limits_and_publication_collision() {
    let dir = Temp::new();
    let mut host = Host::default().with_population_scope(7).unwrap();
    for invalid in [0, flare_server::MAX_PROFILE_TICKS + 1] {
        let worker = PeriodicPopulationCheckpoints::start(dir.0.clone(), 7, 1, 1).unwrap();
        let (clock, _) = flare_server::soak::tick_start_clock();
        assert!(matches!(
            host.run_phase_summary_with_population_checkpoints(
                &AtomicBool::new(false),
                invalid,
                clock,
                worker
            ),
            Err(CheckpointRunError::Host(HostError::InvalidProfileLimit))
        ));
    }
    let worker = PeriodicPopulationCheckpoints::start(dir.0.clone(), 8, 1, 1).unwrap();
    let (clock, _) = flare_server::soak::tick_start_clock();
    assert!(matches!(
        host.run_phase_summary_with_population_checkpoints(
            &AtomicBool::new(false),
            1,
            clock,
            worker
        ),
        Err(CheckpointRunError::InvalidConfig)
    ));
    assert_eq!(host.world().tick(), 0);
    let mut world = World::default();
    world.step();
    let path = dir.0.join("tick-00000000000000000001.flwc");
    write_population_checkpoint(&path, &world.capture_population_checkpoint(7, &[]).unwrap())
        .unwrap();
    let original = fs::read(&path).unwrap();
    let worker = PeriodicPopulationCheckpoints::start(dir.0.clone(), 7, 1, 1).unwrap();
    let (clock, _) = flare_server::soak::tick_start_clock();
    assert!(matches!(
        host.run_phase_summary_with_population_checkpoints(
            &AtomicBool::new(false),
            1,
            clock,
            worker
        ),
        Err(CheckpointRunError::PopulationRevisionFailed { tick: 1, .. })
    ));
    assert_eq!(host.tick_once(), Err(HostError::Stopped));
    assert_eq!(fs::read(&path).unwrap(), original);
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
