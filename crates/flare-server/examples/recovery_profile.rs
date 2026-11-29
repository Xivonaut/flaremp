//! Offline original synthetic checkpoint catalog profile; no network or live authority.
use flare_core::{Vec3, World, MAX_CHECKPOINT_BYTES, MAX_ENTITIES};
use flare_server::checkpoint::{
    inspect_revisions, read_latest_revision, write_revision, RevisionStatus, MAX_PERIODIC_REVISIONS,
};
use std::{fs, path::PathBuf, time::Instant};

struct FixtureDirectory {
    root: PathBuf,
    count: u64,
}

impl Drop for FixtureDirectory {
    fn drop(&mut self) {
        // Only fixed filenames within the exclusively created fixture directory.
        for tick in 1..=self.count + 1 {
            let _ = fs::remove_file(self.root.join(format!("tick-{tick:020}.flw")));
            let _ = fs::remove_file(self.root.join(format!("tick-{tick:020}.flw.pending")));
        }
        let _ = fs::remove_dir(&self.root);
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let count: u64 = args
        .next()
        .map_or(3, |v| v.parse().expect("revision count"));
    assert!((1..=MAX_PERIODIC_REVISIONS).contains(&count));
    assert!(args.next().is_none());
    let root = std::env::temp_dir().join(format!("flare-recovery-profile-{}", std::process::id()));
    fs::create_dir(&root).expect("new local fixture directory");
    let fixture = FixtureDirectory { root, count };
    let mut world = World::default();
    for i in 0..MAX_ENTITIES {
        world
            .spawn_object(0, Vec3::new((i % 100) as f32, (i / 100) as f32, 0.0))
            .unwrap();
    }
    let start = Instant::now();
    for tick in 1..=count {
        world.step();
        write_revision(
            &fixture.root.join(format!("tick-{tick:020}.flw")),
            &world.capture_checkpoint(),
        )
        .unwrap();
    }
    let write_time = start.elapsed();
    let pending = fixture
        .root
        .join(format!("tick-{:020}.flw.pending", count + 1));
    fs::write(&pending, b"original incomplete staging fixture").unwrap();
    let start = Instant::now();
    let catalog = inspect_revisions(&fixture.root).unwrap();
    let inspect_time = start.elapsed();
    assert_eq!(catalog.revisions.len(), count as usize);
    assert_eq!(
        (
            catalog.pending_count,
            catalog.newest_pending_tick,
            catalog.ignored_count
        ),
        (1, Some(count + 1), 0)
    );
    for (index, entry) in catalog.revisions.iter().enumerate() {
        assert_eq!(entry.tick, index as u64 + 1);
        assert_eq!(
            entry.status,
            RevisionStatus::Valid {
                bytes: MAX_CHECKPOINT_BYTES,
                entities: MAX_ENTITIES
            }
        );
    }
    let start = Instant::now();
    let latest = read_latest_revision(&fixture.root).unwrap();
    let restored = World::restore_checkpoint(&latest.bytes).unwrap();
    let restore_time = start.elapsed();
    assert_eq!(latest.tick, count);
    assert_eq!(latest.bytes, world.capture_checkpoint());
    assert_eq!(restored.entities(), world.entities());
    assert_eq!(
        fs::read(&pending).unwrap(),
        b"original incomplete staging fixture"
    );
    println!("offline_catalog revisions={count} entities_per_revision={MAX_ENTITIES} published_bytes={} pending={} restored_tick={} write_us={} inspect_us={} select_and_restore_us={}",count*MAX_CHECKPOINT_BYTES as u64,catalog.pending_count,latest.tick,write_time.as_micros(),inspect_time.as_micros(),restore_time.as_micros());
}
