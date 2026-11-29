//! Bounded local metadata ledger timing; synthetic proof pointers, no live authority.
use flare_core::World;
use flare_server::authority::{
    recovery::{RecoveryDecision, RecoveryPin},
    registry::{
        append_registry_decision, initialize_registry, inspect_registry, RegistryDecision,
        MAX_REGISTRY_EPOCHS, REGISTRY_RECORD_BYTES,
    },
    AuthorityIdentity, HandoverIdentity,
};
use std::{fs, path::PathBuf, time::Instant};

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("flare-registry-profile-{}", std::process::id()));
        fs::create_dir(&root).expect("exclusive fixture directory");
        Self(root)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn report(label: &str, mut samples: Vec<u128>) {
    samples.sort_unstable();
    let percentile = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1];
    println!(
        "{label}_p50_us={} {label}_p95_us={} {label}_p99_us={}",
        percentile(50),
        percentile(95),
        percentile(99)
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let count = args.next().map_or(MAX_REGISTRY_EPOCHS, |v| {
        v.parse::<usize>().expect("epoch count")
    });
    assert!((2..=MAX_REGISTRY_EPOCHS).contains(&count) && args.next().is_none());
    let dir = TempDir::new();
    let genesis = AuthorityIdentity {
        world: 1,
        instance: 1,
        epoch: 1,
    };
    let mut head = initialize_registry(&dir.0, genesis).unwrap();
    let checkpoint = World::default().capture_checkpoint();
    let mut append_samples = Vec::with_capacity(count - 1);
    for _ in 1..count {
        let identity = HandoverIdentity {
            source: head.identity,
            destination: if head.identity.instance == 1 { 2 } else { 1 },
            next_epoch: head.identity.epoch + 1,
            captured_tick: 0,
        };
        let recovery = RecoveryPin {
            handover: identity,
            checkpoint_bytes: checkpoint.len() as u32,
            checkpoint_crc32: u32::from_le_bytes(
                checkpoint[checkpoint.len() - 4..].try_into().unwrap(),
            ),
        };
        let mut bytes = b"FLAUT001".to_vec();
        for word in [
            identity.source.world,
            identity.source.instance,
            identity.source.epoch,
            identity.destination,
            identity.next_epoch,
            identity.captured_tick,
        ] {
            bytes.extend(word.to_le_bytes());
        }
        bytes.extend(recovery.checkpoint_bytes.to_le_bytes());
        bytes.extend(&checkpoint);
        // Deliberately opaque original test pointer, not a cryptographic claim.
        let decision = RegistryDecision {
            recovery,
            record_sha256: [identity.next_epoch as u8; 32],
            decision: RecoveryDecision::Commit,
        };
        let start = Instant::now();
        head = append_registry_decision(&dir.0, genesis, head, decision, &bytes).unwrap();
        append_samples.push(start.elapsed().as_micros());
    }
    let mut inspect_samples = Vec::with_capacity(20);
    for _ in 0..20 {
        let start = Instant::now();
        let reopened = inspect_registry(&dir.0, genesis).unwrap();
        inspect_samples.push(start.elapsed().as_micros());
        assert_eq!(reopened, head);
    }
    assert_eq!(head.identity.epoch, count as u64);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), count);
    println!("epoch_records={count} record_bytes={REGISTRY_RECORD_BYTES} total_record_bytes={} final_instance={}", count*REGISTRY_RECORD_BYTES, head.identity.instance);
    report("append", append_samples);
    report("inspect_full_chain", inspect_samples);
}
