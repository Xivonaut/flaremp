//! Bounded original offline parked-handover file benchmark; no sockets or live disk I/O.
use flare_core::{Vec3, MAX_ENTITIES};
use flare_server::authority::{
    recovery::{inspect_parked, ParkedStatus, MAX_PARKED_BYTES},
    LocalAuthority,
};
use std::{fs, path::PathBuf, time::Instant};

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("flare-authority-profile-{}", std::process::id()));
        fs::create_dir(&root).expect("exclusive fixture directory");
        Self(root)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn report(name: &str, mut times: Vec<u128>) {
    times.sort_unstable();
    let percentile = |p: usize| times[(times.len() * p).div_ceil(100) - 1];
    println!(
        "{name}_p50_us={} {name}_p95_us={} {name}_p99_us={}",
        percentile(50),
        percentile(95),
        percentile(99)
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let samples = args
        .next()
        .map_or(10, |text| text.parse::<usize>().expect("samples"));
    assert!((1..=20).contains(&samples) && args.next().is_none());
    let root = TempDir::new();
    let (mut owner, mut active) = LocalAuthority::new(1, 1).unwrap();
    for i in 0..MAX_ENTITIES {
        owner
            .spawn_object(&active, (i % 4) as u32, Vec3::default())
            .unwrap();
    }
    let expected = owner.world(&active).unwrap().entities().clone();
    let mut park_times = Vec::with_capacity(samples);
    let mut claim_times = Vec::with_capacity(samples);
    let mut activate_times = Vec::with_capacity(samples);
    for sample in 0..samples {
        let handover = owner
            .prepare(&active, if sample % 2 == 0 { 2 } else { 1 })
            .unwrap();
        let pin = owner.recovery_pin(&handover).unwrap();
        let start = Instant::now();
        owner.park(&handover, &root.0).unwrap();
        park_times.push(start.elapsed().as_micros());
        drop(owner);
        let start = Instant::now();
        let (mut restored, fresh) = LocalAuthority::recover_parked(&root.0, pin).unwrap();
        claim_times.push(start.elapsed().as_micros());
        let start = Instant::now();
        active = restored.commit(&fresh).unwrap();
        activate_times.push(start.elapsed().as_micros());
        assert_eq!(restored.world(&active).unwrap().entities(), &expected);
        assert_eq!(inspect_parked(&root.0, pin).unwrap(), ParkedStatus::Claimed);
        owner = restored;
    }
    let files: Vec<_> = fs::read_dir(&root.0)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(files.len(), samples * 2);
    let records: Vec<_> = files
        .iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "fah"))
        .collect();
    assert_eq!(records.len(), samples);
    assert!(records
        .iter()
        .all(|path| fs::metadata(path).unwrap().len() == MAX_PARKED_BYTES as u64));
    println!("samples={samples} non_players={MAX_ENTITIES} record_bytes={MAX_PARKED_BYTES} retained_record_bytes={} claim_files={samples} final_epoch={}", samples * MAX_PARKED_BYTES, active.identity().epoch);
    report("park", park_times);
    report("recover_claim", claim_times);
    report("activate", activate_times);
    owner.close(&active).unwrap();
}
