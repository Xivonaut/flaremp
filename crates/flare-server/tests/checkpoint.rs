use flare_core::*;
use flare_server::{
    checkpoint::{
        read_revision, write_revision, CheckpointRunError, PeriodicCheckpoints, StoreError,
    },
    Host, HostError,
};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "flare-checkpoint-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        // These exact paths are created inside the test-owned temporary directory.
        for name in [
            "first",
            "first.pending",
            "second",
            "second.pending",
            "bad",
            "oversized",
            "third",
            "third.pending",
            "tick-00000000000000000001.flw",
            "tick-00000000000000000001.flw.pending",
            "tick-00000000000000000002.flw",
            "tick-00000000000000000002.flw.pending",
        ] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

#[test]
fn paced_host_flushes_one_periodic_revision_on_shutdown() {
    let dir = TempDir::new();
    let mut host = Host::default();
    let entity = host
        .spawn_fixture_object(0, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    for i in 1..MAX_ENTITIES {
        host.spawn_fixture_object(0, Vec3::new(i as f32, 0.0, 0.0))
            .unwrap();
    }
    let checkpoints = PeriodicCheckpoints::start(dir.0.clone(), 1, 1).unwrap();
    let profile = host
        .run_profiled(&AtomicBool::new(false), 1, Some(checkpoints))
        .unwrap();
    let run = profile.run;
    let report = profile.checkpoints.unwrap();
    assert_eq!(profile.samples.len(), 1);
    assert_eq!(profile.samples[0].tick, 1);
    assert_eq!(profile.samples[0].work, run.max_tick_time);
    assert_eq!(run.ticks, 1);
    assert_eq!(report.written, 1);
    assert_eq!(report.last_written_tick, Some(1));
    assert_eq!(host.tick_once(), Err(HostError::Stopped));
    let file = dir.0.join("tick-00000000000000000001.flw");
    let bytes = read_revision(&file).unwrap();
    assert_eq!(bytes.len(), MAX_CHECKPOINT_BYTES);
    let restored = Host::from_checkpoint(&bytes).unwrap();
    assert_eq!(restored.world().tick(), 1);
    assert_eq!(restored.world().entities()[&entity].position.x, 10.0);
    assert_eq!(restored.world().entities(), host.world().entities());
    assert!(!dir.0.join("tick-00000000000000000001.flw.pending").exists());
}

#[test]
fn periodic_revision_collision_fails_closed_and_preserves_existing_file() {
    let dir = TempDir::new();
    let target = dir.0.join("tick-00000000000000000001.flw");
    let mut previous = World::default();
    previous.step();
    let original = previous.capture_checkpoint();
    write_revision(&target, &original).unwrap();
    let mut host = Host::default();
    host.spawn_fixture_object(0, Vec3::default()).unwrap();
    let worker = PeriodicCheckpoints::start(dir.0.clone(), 1, 1).unwrap();
    assert!(matches!(
        host.run_with_checkpoints(&AtomicBool::new(false), 1, worker),
        Err(CheckpointRunError::RevisionFailed {
            tick: 1,
            error: StoreError::Io(_)
        })
    ));
    assert_eq!(host.tick_once(), Err(HostError::Stopped));
    assert_eq!(read_revision(&target).unwrap(), original);
    assert!(!dir.0.join("tick-00000000000000000001.flw.pending").exists());
}

#[test]
fn cli_uses_periodic_revision_from_restored_world_tick_and_validates_config() {
    let dir = TempDir::new();
    let source = dir.0.join("first");
    let mut world = World::default();
    world.spawn_object(0, Vec3::default()).unwrap();
    world.step();
    write_revision(&source, &world.capture_checkpoint()).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_flare-server"))
        .args(["--ticks", "1", "--restore"])
        .arg(&source)
        .arg("--checkpoint-dir")
        .arg(&dir.0)
        .args(["--checkpoint-every", "2", "--checkpoint-max", "1"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let restored = Host::from_checkpoint(
        &read_revision(&dir.0.join("tick-00000000000000000002.flw")).unwrap(),
    )
    .unwrap();
    assert_eq!(restored.world().tick(), 2);
    assert_eq!(restored.world().entities(), world.entities());
    let output = Command::new(env!("CARGO_BIN_EXE_flare-server"))
        .args(["--ticks", "1", "--checkpoint-every", "1"])
        .output()
        .unwrap();
    assert!(!output.status.success());
}

#[test]
fn immutable_revisions_can_recover_after_corruption_or_interrupted_staging() {
    let dir = TempDir::new();
    let first = dir.0.join("first");
    let second = dir.0.join("second");
    let mut host = Host::default();
    let entity = host
        .spawn_fixture_object(0, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    host.tick_once().unwrap();
    let good = host.world().capture_checkpoint();
    write_revision(&first, &good).unwrap();
    host.tick_once().unwrap();
    let newer = host.world().capture_checkpoint();
    assert!(write_revision(&first, &newer).is_err());
    assert_eq!(read_revision(&first).unwrap(), good);
    assert!(!dir.0.join("first.pending").exists());
    // A process interruption can leave staging data. It is never a published revision.
    let staging = dir.0.join("second.pending");
    fs::write(&staging, b"incomplete").unwrap();
    assert!(write_revision(&second, &newer).is_err());
    assert!(!second.exists());
    assert_eq!(fs::read(&staging).unwrap(), b"incomplete");
    assert!(read_revision(&staging).is_err());
    fs::remove_file(&staging).unwrap();
    fs::write(&staging, &newer).unwrap();
    assert!(read_revision(&staging).is_err());
    assert!(write_revision(&staging, &newer).is_err());
    fs::remove_file(&staging).unwrap();
    write_revision(&second, &newer).unwrap();
    assert_eq!(read_revision(&second).unwrap(), newer);
    let mut damaged = newer;
    damaged[42] ^= 1;
    fs::write(&second, damaged).unwrap();
    assert!(matches!(
        read_revision(&second),
        Err(StoreError::Invalid(CheckpointError::Checksum))
    ));
    let recovered = Host::from_checkpoint(&read_revision(&first).unwrap()).unwrap();
    assert_eq!(recovered.world().tick(), 1);
    assert_eq!(recovered.world().entities()[&entity].position.x, 10.0);
    assert!(write_revision(&dir.0.join("bad"), b"bad").is_err());
    assert!(!dir.0.join("bad").exists());
    let oversized = dir.0.join("oversized");
    fs::write(&oversized, vec![0; MAX_CHECKPOINT_BYTES + 1]).unwrap();
    assert!(matches!(
        read_revision(&oversized),
        Err(StoreError::Invalid(CheckpointError::Length))
    ));
    assert!(read_revision(&dir.0).is_err());
}

#[test]
fn cli_restores_checkpoint_and_writes_new_revision_after_shutdown() {
    let dir = TempDir::new();
    let first = dir.0.join("first");
    let second = dir.0.join("second");
    let mut world = World::default();
    world
        .spawn_dynamic(EntityKind::Npc, 2, Vec3::default())
        .unwrap();
    world.step();
    write_revision(&first, &world.capture_checkpoint()).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_flare-server"))
        .args(["--ticks", "3", "--restore"])
        .arg(&first)
        .arg("--checkpoint")
        .arg(&second)
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    let restored = Host::from_checkpoint(&read_revision(&second).unwrap()).unwrap();
    assert_eq!(restored.world().tick(), 4);
    assert_eq!(restored.world().entities(), world.entities());
    let bad = dir.0.join("bad");
    fs::write(&bad, b"bad").unwrap();
    let third = dir.0.join("third");
    let output = Command::new(env!("CARGO_BIN_EXE_flare-server"))
        .args(["--ticks", "1", "--restore"])
        .arg(&bad)
        .arg("--checkpoint")
        .arg(&third)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!third.exists());
}
