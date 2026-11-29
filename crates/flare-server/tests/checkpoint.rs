use flare_core::*;
use flare_server::{
    checkpoint::{
        compare_revisions, inspect_revisions, read_latest_revision, read_revision, write_revision,
        CatalogError, CheckpointRunError, PeriodicCheckpoints, RevisionEntry, RevisionStatus,
        StoreError, MAX_CATALOG_ENTRIES,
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
            "evidence.flc",
            "evidence.flc.pending",
            "bad.flc",
            "next.flc",
            "history-1.flh",
            "history-1.flh.pending",
            "history-2.flh",
            "history-2.flh.pending",
            "bad.flh",
            "tick-00000000000000000001.flw",
            "tick-00000000000000000001.flw.pending",
            "tick-00000000000000000002.flw",
            "tick-00000000000000000002.flw.pending",
            "tick-00000000000000000003.flw",
            "tick-00000000000000000003.flw.pending",
            "tick-00000000000000000010.flw",
            "tick-00000000000000000011.flw.pending",
            "tick-18446744073709551616.flw",
            "tick-1.flw",
            "linkdir",
        ] {
            let _ = fs::remove_file(self.0.join(name));
        }
        for index in 0..=MAX_CATALOG_ENTRIES {
            let _ = fs::remove_file(self.0.join(format!("ignored-{index}")));
        }
        let _ = fs::remove_dir(self.0.join("tick-00000000000000000003.flw"));
        let _ = fs::remove_dir(&self.0);
    }
}

fn revision_path(dir: &TempDir, tick: u64) -> PathBuf {
    dir.0.join(format!("tick-{tick:020}.flw"))
}

#[test]
fn cli_history_append_is_exact_and_publishes_new_artifact_only() {
    use flare_server::checkpoint::{
        correction::{publish_bundle, CorrectionBundle},
        history::read_history,
    };
    let dir = TempDir::new();
    let first_path = dir.0.join("evidence.flc");
    let next_path = dir.0.join("next.flc");
    let stale_path = dir.0.join("bad.flc");
    let first_history = dir.0.join("history-1.flh");
    let next_history = dir.0.join("history-2.flh");
    let pending = dir.0.join("history-2.flh.pending");
    let root_output = dir.0.join("first");
    let tip_output = dir.0.join("second");
    let mut world = World::default();
    let a = world
        .spawn_dynamic(EntityKind::Npc, 0, Vec3::default())
        .unwrap();
    let b = world
        .spawn_dynamic(EntityKind::Vehicle, 0, Vec3::default())
        .unwrap();
    let old = world.capture_checkpoint();
    let session = world
        .join(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    for id in [a, b] {
        let lease = world
            .assign_owner(id, world.ownership(id).unwrap().generation, session, 30)
            .unwrap();
        world
            .move_owned_input(
                session,
                OwnedInput {
                    entity: id,
                    generation: lease.generation,
                    input: Input {
                        sequence: 1,
                        x: 1.0,
                        y: 0.0,
                    },
                },
            )
            .unwrap();
    }
    world.step();
    let base = world.capture_checkpoint();
    let first = CorrectionBundle::from_sources(base.clone(), old.clone(), &[a]).unwrap();
    let next = CorrectionBundle::from_sources(first.plan().candidate().encode(), old.clone(), &[b])
        .unwrap();
    let stale = CorrectionBundle::from_sources(base.clone(), old, &[b]).unwrap();
    for (path, bundle) in [
        (&first_path, &first),
        (&next_path, &next),
        (&stale_path, &stale),
    ] {
        publish_bundle(path, bundle).unwrap();
    }
    let bin = env!("CARGO_BIN_EXE_flare-server");
    let start = || {
        let mut cmd = Command::new(bin);
        cmd.arg("--start-history")
            .arg(&first_path)
            .arg("--output")
            .arg(&first_history);
        cmd
    };
    let result = start().output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(String::from_utf8(result.stdout)
        .unwrap()
        .contains("root_revision=0 latest_revision=1"));
    let original = fs::read(&first_history).unwrap();
    assert!(!start().output().unwrap().status.success());
    assert_eq!(fs::read(&first_history).unwrap(), original);
    let append = |bundle: &std::path::Path| {
        let mut cmd = Command::new(bin);
        cmd.arg("--append-history")
            .arg(&first_history)
            .arg("--bundle")
            .arg(bundle)
            .arg("--output")
            .arg(&next_history);
        cmd
    };
    assert!(!append(&stale_path).output().unwrap().status.success());
    assert!(!next_history.exists());
    fs::write(&pending, b"interrupted history").unwrap();
    assert!(read_history(&pending).is_err());
    assert!(!append(&next_path).output().unwrap().status.success());
    assert_eq!(fs::read(&pending).unwrap(), b"interrupted history");
    fs::remove_file(&pending).unwrap();
    let result = append(&next_path).output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(String::from_utf8(result.stdout)
        .unwrap()
        .contains("revision=2 parent=1"));
    assert_eq!(fs::read(&first_history).unwrap(), original);
    let new = fs::read(&next_history).unwrap();
    assert!(!append(&next_path).output().unwrap().status.success());
    assert_eq!(fs::read(&next_history).unwrap(), new);
    let inspect = Command::new(bin)
        .arg("--inspect-history")
        .arg(&next_history)
        .output()
        .unwrap();
    assert!(inspect.status.success());
    assert!(String::from_utf8(inspect.stdout)
        .unwrap()
        .contains("mode=verified root_revision=0 latest_revision=2"));
    assert!(!Command::new(bin)
        .arg("--inspect-history")
        .arg(&next_history)
        .arg("--output")
        .arg(&root_output)
        .output()
        .unwrap()
        .status
        .success());
    assert!(!root_output.exists());
    for (id, path, expected) in [
        (0, &root_output, base),
        (2, &tip_output, next.plan().candidate().encode()),
    ] {
        let result = Command::new(bin)
            .arg("--extract-history")
            .arg(&next_history)
            .arg("--revision")
            .arg(id.to_string())
            .arg("--output")
            .arg(path)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        assert_eq!(read_revision(path).unwrap(), expected);
    }
    let reopened = read_history(&next_history).unwrap();
    assert_eq!(
        reopened.checkpoint_at(1).unwrap(),
        first.plan().candidate().encode()
    );
    assert!(!Command::new(bin)
        .arg("--extract-history")
        .arg(&next_history)
        .args(["--revision", "3", "--output"])
        .arg(dir.0.join("third"))
        .output()
        .unwrap()
        .status
        .success());
    assert!(!dir.0.join("third").exists());
    assert!(!Command::new(bin)
        .arg("--extract-history")
        .arg(&next_history)
        .args(["--revision", "2", "--output"])
        .arg(revision_path(&dir, 1))
        .output()
        .unwrap()
        .status
        .success());
    assert!(!revision_path(&dir, 1).exists());
    let bad = dir.0.join("bad.flh");
    assert!(!Command::new(bin)
        .arg("--extract-history")
        .arg(&next_history)
        .args(["--revision", "2", "--output"])
        .arg(&bad)
        .output()
        .unwrap()
        .status
        .success());
    assert!(!bad.exists());
    let mut tampered = new;
    *tampered.last_mut().unwrap() ^= 1;
    fs::write(&bad, tampered).unwrap();
    let result = Command::new(bin)
        .arg("--inspect-history")
        .arg(&bad)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(!Command::new(bin)
        .arg("--extract-history")
        .arg(&bad)
        .args(["--revision", "0", "--output"])
        .arg(dir.0.join("third"))
        .output()
        .unwrap()
        .status
        .success());
    assert!(!dir.0.join("third").exists());
}

#[test]
fn cli_bundle_publication_inspection_and_extraction_are_bounded_and_no_replace() {
    use flare_server::checkpoint::correction::{
        publish_bundle, read_bundle, MAX_CORRECTION_BUNDLE_BYTES,
    };
    let dir = TempDir::new();
    let historical_path = dir.0.join("first");
    let current_path = dir.0.join("second");
    let evidence = dir.0.join("evidence.flc");
    let pending = dir.0.join("evidence.flc.pending");
    let output = dir.0.join("third");
    let mut world = World::default();
    let entity = world
        .spawn_dynamic(EntityKind::Npc, 0, Vec3::default())
        .unwrap();
    world.spawn_object(0, Vec3::default()).unwrap();
    let historical = world.capture_checkpoint();
    write_revision(&historical_path, &historical).unwrap();
    let session = world
        .join(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    let lease = world
        .assign_owner(
            entity,
            world.ownership(entity).unwrap().generation,
            session,
            30,
        )
        .unwrap();
    world
        .move_owned_input(
            session,
            OwnedInput {
                entity,
                generation: lease.generation,
                input: Input {
                    sequence: 1,
                    x: 1.0,
                    y: 0.0,
                },
            },
        )
        .unwrap();
    world.step();
    let current = world.capture_checkpoint();
    write_revision(&current_path, &current).unwrap();
    let bin = env!("CARGO_BIN_EXE_flare-server");
    let publish = || {
        let mut cmd = Command::new(bin);
        cmd.arg("--correct-checkpoint")
            .arg(&current_path)
            .arg("--from")
            .arg(&historical_path)
            .arg("--entity")
            .arg(entity.0.to_string())
            .arg("--bundle")
            .arg(&evidence);
        cmd
    };
    assert!(!publish()
        .arg("--output")
        .arg(&output)
        .output()
        .unwrap()
        .status
        .success());
    assert!(!evidence.exists());
    assert!(!output.exists());
    fs::write(&pending, b"interrupted bundle").unwrap();
    assert!(read_bundle(&pending).is_err());
    assert!(!publish().output().unwrap().status.success());
    assert_eq!(fs::read(&pending).unwrap(), b"interrupted bundle");
    assert!(!evidence.exists());
    fs::remove_file(&pending).unwrap();
    let result = publish().output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(String::from_utf8(result.stdout)
        .unwrap()
        .contains("correction_bundle mode=published"));
    let content = fs::read(&evidence).unwrap();
    assert!(!publish().output().unwrap().status.success());
    assert_eq!(fs::read(&evidence).unwrap(), content);
    assert!(!pending.exists());
    let bundle = read_bundle(&evidence).unwrap();
    assert!(publish_bundle(&output, &bundle).is_err());
    assert!(!output.exists());
    assert_eq!(bundle.historical_bytes(), historical);
    assert_eq!(bundle.current_bytes(), current);
    // Embedded copies permit verification independently of the original files.
    fs::remove_file(&historical_path).unwrap();
    fs::remove_file(&current_path).unwrap();
    let result = Command::new(bin)
        .arg("--inspect-correction")
        .arg(&evidence)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(String::from_utf8(result.stdout)
        .unwrap()
        .contains("mode=verified historical_tick=0 current_tick=1"));
    assert!(!Command::new(bin)
        .arg("--inspect-correction")
        .arg(&evidence)
        .arg("--output")
        .arg(&output)
        .output()
        .unwrap()
        .status
        .success());
    assert!(!output.exists());
    let extract = || {
        let mut cmd = Command::new(bin);
        cmd.arg("--extract-correction")
            .arg(&evidence)
            .arg("--output")
            .arg(&output);
        cmd
    };
    assert!(extract().output().unwrap().status.success());
    assert_eq!(
        read_revision(&output).unwrap(),
        bundle.plan().candidate().encode()
    );
    assert!(!extract().output().unwrap().status.success());
    assert_eq!(fs::read(&evidence).unwrap(), content);
    let bad = dir.0.join("bad.flc");
    let mut corrupted = content;
    *corrupted.last_mut().unwrap() ^= 1;
    fs::write(&bad, corrupted).unwrap();
    let result = Command::new(bin)
        .arg("--inspect-correction")
        .arg(&bad)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    let result = Command::new(bin)
        .arg("--extract-correction")
        .arg(&bad)
        .arg("--output")
        .arg(revision_path(&dir, 1))
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!revision_path(&dir, 1).exists());
    fs::write(&bad, vec![0; MAX_CORRECTION_BUNDLE_BYTES + 1]).unwrap();
    assert!(read_bundle(&bad).is_err());
}

#[test]
fn cli_spatial_correction_previews_and_publishes_only_selected_offline_state() {
    let dir = TempDir::new();
    let historical_path = dir.0.join("first");
    let current_path = dir.0.join("second");
    let output_path = dir.0.join("third");
    let mut world = World::default();
    let selected = world
        .spawn_dynamic(EntityKind::Npc, 0, Vec3::default())
        .unwrap();
    let unrelated = world
        .spawn_dynamic(EntityKind::Vehicle, 0, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    let unchanged = world.spawn_object(0, Vec3::default()).unwrap();
    let historical = world.capture_checkpoint();
    write_revision(&historical_path, &historical).unwrap();
    let session = world
        .join(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    for id in [selected, unrelated] {
        let lease = world
            .assign_owner(id, world.ownership(id).unwrap().generation, session, 30)
            .unwrap();
        world
            .move_owned_input(
                session,
                OwnedInput {
                    entity: id,
                    generation: lease.generation,
                    input: Input {
                        sequence: 1,
                        x: 1.0,
                        y: 0.0,
                    },
                },
            )
            .unwrap();
    }
    world.step();
    let added = world.spawn_object(3, Vec3::default()).unwrap();
    let current = world.capture_checkpoint();
    write_revision(&current_path, &current).unwrap();
    let bin = env!("CARGO_BIN_EXE_flare-server");
    let command = || {
        let mut cmd = Command::new(bin);
        cmd.arg("--correct-checkpoint")
            .arg(&current_path)
            .arg("--from")
            .arg(&historical_path)
            .arg("--entity")
            .arg(selected.0.to_string());
        cmd
    };
    let preview = command().output().unwrap();
    assert!(preview.status.success(), "{preview:?}");
    let stdout = String::from_utf8(preview.stdout).unwrap();
    assert!(stdout.contains("mode=preview historical_tick=0 current_tick=1"));
    assert!(stdout.contains("corrected=1 published_bytes=0"));
    assert!(!output_path.exists());
    let failed = command()
        .arg("--entity")
        .arg(unchanged.0.to_string())
        .arg("--output")
        .arg(&output_path)
        .output()
        .unwrap();
    assert!(!failed.status.success());
    assert!(failed.stdout.is_empty());
    assert!(!output_path.exists());
    let failed = command()
        .arg("--output")
        .arg(revision_path(&dir, 1))
        .output()
        .unwrap();
    assert!(!failed.status.success());
    assert!(!revision_path(&dir, 1).exists());
    let failed = command()
        .arg("--output")
        .arg(&current_path)
        .output()
        .unwrap();
    assert!(!failed.status.success());
    assert_eq!(fs::read(&current_path).unwrap(), current);
    assert!(!command()
        .args(["--ticks", "1"])
        .output()
        .unwrap()
        .status
        .success());
    let published = command()
        .arg("--output")
        .arg(&output_path)
        .output()
        .unwrap();
    assert!(published.status.success(), "{published:?}");
    assert!(String::from_utf8(published.stdout)
        .unwrap()
        .contains("mode=published"));
    let result = read_revision(&output_path).unwrap();
    let corrected = CheckpointCapture::decode(&result).unwrap();
    let current_capture = CheckpointCapture::decode(&current).unwrap();
    let diff = current_capture.compare(&corrected);
    assert_eq!(
        (diff.added, diff.removed, diff.modified, diff.unchanged),
        (0, 0, 1, 3)
    );
    assert_eq!(diff.changes[0].id(), selected);
    assert_eq!(corrected.tick(), current_capture.tick());
    assert_eq!(corrected.high_water(), current_capture.high_water());
    let restored = Host::from_checkpoint(&result).unwrap();
    assert_eq!(
        restored.world().entities()[&selected].position,
        Vec3::default()
    );
    assert_eq!(
        restored.world().entities()[&unrelated],
        world.entities()[&unrelated]
    );
    assert_eq!(
        restored.world().entities()[&added],
        world.entities()[&added]
    );
    assert!(restored.world().session(session).is_none());
    assert!(
        restored.world().ownership(selected).unwrap().generation
            > world.ownership(selected).unwrap().generation
    );
    assert!(!command()
        .arg("--output")
        .arg(&output_path)
        .output()
        .unwrap()
        .status
        .success());
    assert_eq!(fs::read(&output_path).unwrap(), result);
    assert_eq!(fs::read(&current_path).unwrap(), current);
    assert_eq!(fs::read(&historical_path).unwrap(), historical);
}

#[test]
fn cli_comparison_is_read_only_bounded_and_supports_targeted_lookup() {
    let dir = TempDir::new();
    let before_path = dir.0.join("first");
    let after_path = dir.0.join("second");
    let mut world = World::default();
    let ids: Vec<_> = (0..70)
        .map(|_| world.spawn_object(0, Vec3::default()).unwrap())
        .collect();
    let before = world.capture_checkpoint();
    write_revision(&before_path, &before).unwrap();
    for id in ids {
        world.despawn_non_player(id).unwrap();
    }
    world.spawn_object(3, Vec3::new(5.0, 0.0, 0.0)).unwrap();
    world.step();
    let after = world.capture_checkpoint();
    write_revision(&after_path, &after).unwrap();
    let result = compare_revisions(&before_path, &after_path).unwrap();
    assert_eq!(
        (
            result.added,
            result.removed,
            result.modified,
            result.unchanged
        ),
        (1, 70, 0, 0)
    );
    let bin = env!("CARGO_BIN_EXE_flare-server");
    let output = Command::new(bin)
        .arg("--compare-checkpoints")
        .arg(&before_path)
        .arg("--against")
        .arg(&after_path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("before_tick=0 after_tick=1 before_high_water=70 after_high_water=71 added=1 removed=70 modified=0 unchanged=0"));
    assert!(stdout.contains("details=64 omitted=7"));
    assert_eq!(
        stdout
            .lines()
            .filter(|line| line.starts_with("entity="))
            .count(),
        64
    );
    assert!(!stdout.contains("entity=70 change="));
    let output = Command::new(bin)
        .arg("--compare-checkpoints")
        .arg(&before_path)
        .arg("--against")
        .arg(&after_path)
        .args(["--entity", "70"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("entity=70 change=Removed"));
    assert_eq!(
        stdout
            .lines()
            .filter(|line| line.starts_with("entity="))
            .count(),
        1
    );
    let output = Command::new(bin)
        .arg("--compare-checkpoints")
        .arg(&before_path)
        .arg("--against")
        .arg(&after_path)
        .args(["--entity", "73"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8(output.stdout)
        .unwrap()
        .contains("entity=73 change=none"));
    let target = dir.0.join("third");
    let output = Command::new(bin)
        .arg("--compare-checkpoints")
        .arg(&before_path)
        .arg("--against")
        .arg(&after_path)
        .arg("--checkpoint")
        .arg(&target)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!target.exists());
    assert!(!Command::new(bin)
        .arg("--compare-checkpoints")
        .arg(&before_path)
        .output()
        .unwrap()
        .status
        .success());
    assert!(!Command::new(bin)
        .arg("--compare-checkpoints")
        .arg(&before_path)
        .arg("--against")
        .arg(&after_path)
        .args(["--entity", "0"])
        .output()
        .unwrap()
        .status
        .success());
    assert_eq!(fs::read(&before_path).unwrap(), before);
    assert_eq!(fs::read(&after_path).unwrap(), after);
    let bad = dir.0.join("bad");
    fs::write(&bad, b"bad checkpoint").unwrap();
    let output = Command::new(bin)
        .arg("--compare-checkpoints")
        .arg(&before_path)
        .arg("--against")
        .arg(&bad)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
}

#[test]
fn catalog_is_sorted_and_pending_files_never_become_recovery_inputs() {
    let dir = TempDir::new();
    assert!(inspect_revisions(&dir.0).unwrap().revisions.is_empty());
    let pending = dir.0.join("tick-00000000000000000011.flw.pending");
    fs::write(&pending, b"interrupted").unwrap();
    assert!(matches!(
        read_latest_revision(&dir.0),
        Err(CatalogError::NoPublishedRevision)
    ));
    let mut world = World::default();
    world.spawn_object(2, Vec3::new(1.0, 2.0, 3.0)).unwrap();
    world.step();
    let first = world.capture_checkpoint();
    // Deliberately publish out of directory insertion order.
    for _ in 1..10 {
        world.step();
    }
    let tenth = world.capture_checkpoint();
    write_revision(&revision_path(&dir, 10), &tenth).unwrap();
    write_revision(&revision_path(&dir, 1), &first).unwrap();
    // Final plus leftover staging name (crash after publication) is valid.
    fs::write(dir.0.join("tick-00000000000000000001.flw.pending"), &first).unwrap();
    fs::write(dir.0.join("tick-1.flw"), &tenth).unwrap();
    fs::write(dir.0.join("tick-18446744073709551616.flw"), &tenth).unwrap();
    let catalog = inspect_revisions(&dir.0).unwrap();
    assert_eq!(
        catalog.revisions,
        [
            RevisionEntry {
                tick: 1,
                status: RevisionStatus::Valid {
                    bytes: first.len(),
                    entities: 1
                }
            },
            RevisionEntry {
                tick: 10,
                status: RevisionStatus::Valid {
                    bytes: tenth.len(),
                    entities: 1
                }
            }
        ]
    );
    assert_eq!(
        (
            catalog.pending_count,
            catalog.newest_pending_tick,
            catalog.ignored_count
        ),
        (2, Some(11), 2)
    );
    let selected = read_latest_revision(&dir.0).unwrap();
    assert_eq!(
        (
            selected.tick,
            selected.pending_count,
            selected.newest_pending_tick
        ),
        (10, 2, Some(11))
    );
    assert_eq!(selected.bytes, tenth);
    let restored = Host::from_checkpoint(&selected.bytes).unwrap();
    assert_eq!(restored.world().entities(), world.entities());
    assert_eq!(fs::read(&pending).unwrap(), b"interrupted");
    assert_eq!(fs::read(revision_path(&dir, 1)).unwrap(), first);
    fs::write(revision_path(&dir, 1), b"damaged older revision").unwrap();
    assert!(matches!(
        inspect_revisions(&dir.0).unwrap().revisions[0].status,
        RevisionStatus::Invalid(_)
    ));
    assert_eq!(read_latest_revision(&dir.0).unwrap().bytes, tenth);
}

#[test]
fn latest_corruption_tick_mismatch_and_nonregular_file_fail_without_fallback() {
    let dir = TempDir::new();
    let mut world = World::default();
    world.step();
    let first = world.capture_checkpoint();
    write_revision(&revision_path(&dir, 1), &first).unwrap();
    let second = revision_path(&dir, 2);
    write_revision(&second, &first).unwrap();
    assert!(matches!(
        read_latest_revision(&dir.0),
        Err(CatalogError::Revision {
            tick: 2,
            status: RevisionStatus::TickMismatch { actual: 1 }
        })
    ));
    assert_eq!(
        inspect_revisions(&dir.0).unwrap().revisions[1].status,
        RevisionStatus::TickMismatch { actual: 1 }
    );
    world.step();
    let mut bytes = world.capture_checkpoint();
    bytes[10] ^= 1;
    fs::write(&second, &bytes).unwrap();
    assert!(matches!(
        read_latest_revision(&dir.0),
        Err(CatalogError::Revision {
            tick: 2,
            status: RevisionStatus::Invalid(CheckpointError::Checksum)
        })
    ));
    assert_eq!(read_revision(&revision_path(&dir, 1)).unwrap(), first);
    fs::create_dir(revision_path(&dir, 3)).unwrap();
    assert!(matches!(
        read_latest_revision(&dir.0),
        Err(CatalogError::Revision {
            tick: 3,
            status: RevisionStatus::Unreadable(std::io::ErrorKind::InvalidInput)
        })
    ));
    assert_eq!(inspect_revisions(&dir.0).unwrap().revisions.len(), 3);
    assert_eq!(fs::read(&second).unwrap(), bytes);
}

#[test]
fn catalog_entry_limit_counts_unrelated_names_and_rejects_overflow() {
    let dir = TempDir::new();
    for index in 0..MAX_CATALOG_ENTRIES {
        fs::write(dir.0.join(format!("ignored-{index}")), []).unwrap();
    }
    assert_eq!(
        inspect_revisions(&dir.0).unwrap().ignored_count,
        MAX_CATALOG_ENTRIES
    );
    fs::write(dir.0.join(format!("ignored-{MAX_CATALOG_ENTRIES}")), []).unwrap();
    assert!(matches!(
        inspect_revisions(&dir.0),
        Err(CatalogError::EntryLimit)
    ));
    assert!(matches!(
        read_latest_revision(&dir.0),
        Err(CatalogError::EntryLimit)
    ));
}

#[cfg(unix)]
#[test]
fn catalog_and_explicit_reader_do_not_follow_direct_symlinks() {
    use std::os::unix::fs::symlink;
    let dir = TempDir::new();
    let mut world = World::default();
    world.step();
    let first = revision_path(&dir, 1);
    write_revision(&first, &world.capture_checkpoint()).unwrap();
    let alias = revision_path(&dir, 2);
    symlink(&first, &alias).unwrap();
    assert!(read_revision(&alias).is_err());
    assert!(matches!(
        read_latest_revision(&dir.0),
        Err(CatalogError::Revision {
            tick: 2,
            status: RevisionStatus::Unreadable(std::io::ErrorKind::InvalidInput)
        })
    ));
    let root_alias = dir.0.join("linkdir");
    symlink(&dir.0, &root_alias).unwrap();
    assert!(inspect_revisions(&root_alias).is_err());
}

#[test]
fn cli_inspects_without_writing_and_recovers_latest_only_on_explicit_request() {
    let dir = TempDir::new();
    let mut world = World::default();
    world.spawn_object(0, Vec3::default()).unwrap();
    world.step();
    write_revision(&revision_path(&dir, 1), &world.capture_checkpoint()).unwrap();
    world.step();
    write_revision(&revision_path(&dir, 2), &world.capture_checkpoint()).unwrap();
    fs::write(
        dir.0.join("tick-00000000000000000003.flw.pending"),
        b"partial",
    )
    .unwrap();
    let bin = env!("CARGO_BIN_EXE_flare-server");
    let inspect = Command::new(bin)
        .arg("--inspect-checkpoints")
        .arg(&dir.0)
        .output()
        .unwrap();
    assert!(inspect.status.success());
    let stdout = String::from_utf8(inspect.stdout).unwrap();
    assert!(stdout.contains("published=2 valid=2 invalid=0 pending=1 newest_pending_tick=Some(3)"));
    assert!(!stdout.contains("shutdown=complete"));
    let target = dir.0.join("third");
    let conflict = Command::new(bin)
        .arg("--inspect-checkpoints")
        .arg(&dir.0)
        .arg("--checkpoint")
        .arg(&target)
        .output()
        .unwrap();
    assert!(!conflict.status.success());
    assert!(!target.exists());
    let conflict = Command::new(bin)
        .arg("--restore-latest")
        .arg(&dir.0)
        .arg("--restore")
        .arg(revision_path(&dir, 1))
        .output()
        .unwrap();
    assert!(!conflict.status.success());
    let recover = Command::new(bin)
        .args(["--ticks", "1", "--restore-latest"])
        .arg(&dir.0)
        .arg("--checkpoint")
        .arg(&target)
        .output()
        .unwrap();
    assert!(recover.status.success(), "{recover:?}");
    assert!(String::from_utf8(recover.stdout)
        .unwrap()
        .contains("restored_latest_published_tick=2 pending=1"));
    let restored = Host::from_checkpoint(&read_revision(&target).unwrap()).unwrap();
    assert_eq!(restored.world().tick(), 3);
    assert_eq!(restored.world().entities(), world.entities());
    assert_eq!(
        fs::read(dir.0.join("tick-00000000000000000003.flw.pending")).unwrap(),
        b"partial"
    );
    // Newest published is corrupt; the CLI must not silently roll back or publish.
    fs::write(revision_path(&dir, 2), b"bad").unwrap();
    let target = dir.0.join("second");
    let failed = Command::new(bin)
        .args(["--ticks", "1", "--restore-latest"])
        .arg(&dir.0)
        .arg("--checkpoint")
        .arg(&target)
        .output()
        .unwrap();
    assert!(!failed.status.success());
    assert!(!target.exists());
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
    assert_eq!(
        inspect_revisions(&dir.0).unwrap().revisions,
        [RevisionEntry {
            tick: 1,
            status: RevisionStatus::Valid {
                bytes: MAX_CHECKPOINT_BYTES,
                entities: MAX_ENTITIES
            }
        }]
    );
    assert_eq!(read_latest_revision(&dir.0).unwrap().bytes, bytes);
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
