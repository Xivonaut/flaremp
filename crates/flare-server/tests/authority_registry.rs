use flare_core::{Vec3, World};
use flare_server::authority::{
    recovery::{RecoveryDecision, RecoveryPin},
    registry::{
        append_registry_decision, claim_registered_recovery, initialize_registry, inspect_registry,
        RegistryDecision, RegistryError, RegistryHead, MAX_REGISTRY_EPOCHS, REGISTRY_RECORD_BYTES,
    },
    AuthorityIdentity, AuthorityStatus, HandoverIdentity, LocalAuthority,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Barrier,
    },
    thread,
};

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "flare-authority-registry-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn epoch(&self, epoch: u64) -> PathBuf {
        self.0.join(format!("epoch-{epoch:020}.far"))
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn genesis() -> AuthorityIdentity {
    AuthorityIdentity {
        world: 19,
        instance: 10,
        epoch: 1,
    }
}
fn other_instance(head: RegistryHead) -> u64 {
    if head.identity.instance == 10 {
        20
    } else {
        10
    }
}

// Independent original empty-world FAH shape. The digest field in these Rust
// tests is an opaque nonzero synthetic approval pointer, not a computed SHA.
// Native validation still decodes every exact captured original checkpoint.
fn proposed(
    head: RegistryHead,
    tick: u64,
    decision: RecoveryDecision,
) -> (RegistryDecision, Vec<u8>) {
    let mut world = World::default();
    for _ in 0..tick {
        world.step();
    }
    let checkpoint = world.capture_checkpoint();
    let handover = HandoverIdentity {
        source: head.identity,
        destination: other_instance(head),
        next_epoch: head.identity.epoch + 1,
        captured_tick: tick,
    };
    let recovery = RecoveryPin {
        handover,
        checkpoint_bytes: checkpoint.len() as u32,
        checkpoint_crc32: u32::from_le_bytes(
            checkpoint[checkpoint.len() - 4..].try_into().unwrap(),
        ),
    };
    let mut bytes = b"FLAUT001".to_vec();
    for number in [
        handover.source.world,
        handover.source.instance,
        handover.source.epoch,
        handover.destination,
        handover.next_epoch,
        handover.captured_tick,
    ] {
        bytes.extend(number.to_le_bytes());
    }
    bytes.extend(recovery.checkpoint_bytes.to_le_bytes());
    bytes.extend(checkpoint);
    (
        RegistryDecision {
            recovery,
            record_sha256: [handover.next_epoch as u8; 32],
            decision,
        },
        bytes,
    )
}

fn append(root: &Path, head: RegistryHead, tick: u64, choice: RecoveryDecision) -> RegistryHead {
    let (decision, bytes) = proposed(head, tick, choice);
    append_registry_decision(root, genesis(), head, decision, &bytes).unwrap()
}

#[test]
fn decisions_reopen_exact_head_and_reject_stale_or_altered_expected_head() {
    let dir = TempDir::new();
    let first = initialize_registry(&dir.0, genesis()).unwrap();
    let second = append(&dir.0, first, 1, RecoveryDecision::Commit);
    assert_eq!(second.identity.instance, 20);
    assert_eq!(second.identity.epoch, 2);
    assert_eq!(inspect_registry(&dir.0, genesis()).unwrap(), second);
    let (decision, bytes) = proposed(first, 1, RecoveryDecision::Abort);
    assert!(matches!(
        append_registry_decision(&dir.0, genesis(), first, decision, &bytes),
        Err(RegistryError::HeadMismatch)
    ));
    let mut altered = second;
    altered.last_decision.as_mut().unwrap().record_sha256[0] ^= 1;
    let (next, next_bytes) = proposed(second, 1, RecoveryDecision::Abort);
    assert!(matches!(
        append_registry_decision(&dir.0, genesis(), altered, next, &next_bytes),
        Err(RegistryError::HeadMismatch)
    ));
    let third = append_registry_decision(&dir.0, genesis(), second, next, &next_bytes).unwrap();
    assert_eq!(third.identity.instance, 20); // abort resumes source under the reserved epoch
    assert_eq!(third.identity.epoch, 3);
    assert_eq!(inspect_registry(&dir.0, genesis()).unwrap(), third);
    assert!(matches!(
        inspect_registry(
            &dir.0,
            AuthorityIdentity {
                instance: 11,
                ..genesis()
            }
        ),
        Err(RegistryError::InvalidGenesis)
    ));
    assert!(matches!(
        initialize_registry(&dir.0, genesis()),
        Err(RegistryError::NotEmpty)
    ));
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 3);
}

#[test]
fn native_fah_validation_and_transition_guards_precede_publication() {
    let dir = TempDir::new();
    let head = initialize_registry(&dir.0, genesis()).unwrap();
    let actual = TempDir::new();
    let (mut owner, source) = LocalAuthority::new(genesis().world, genesis().instance).unwrap();
    owner.spawn_object(&source, 3, Vec3::default()).unwrap();
    owner.tick(&source).unwrap();
    let transfer = owner.prepare(&source, 20).unwrap();
    let pin = owner.park(&transfer, &actual.0).unwrap();
    let native = fs::read(actual.0.join(format!(
        "handover-{:020}-{:020}.fah",
        pin.handover.source.world, pin.handover.next_epoch
    )))
    .unwrap();
    let decision = RegistryDecision {
        recovery: pin,
        record_sha256: [2; 32],
        decision: RecoveryDecision::Commit,
    };
    let mut damaged = native.clone();
    *damaged.last_mut().unwrap() ^= 1;
    assert!(matches!(
        append_registry_decision(&dir.0, genesis(), head, decision, &damaged),
        Err(RegistryError::Recovery(_))
    ));
    let mut bad = decision;
    bad.recovery.handover.source.instance = 99;
    assert!(matches!(
        append_registry_decision(&dir.0, genesis(), head, bad, &native),
        Err(RegistryError::InvalidTransition)
    ));
    let mut bad = decision;
    bad.record_sha256 = [0; 32];
    assert!(matches!(
        append_registry_decision(&dir.0, genesis(), head, bad, &native),
        Err(RegistryError::InvalidTransition)
    ));
    assert_eq!(inspect_registry(&dir.0, genesis()).unwrap(), head);
    assert!(!dir.epoch(2).exists());
    let next = append_registry_decision(&dir.0, genesis(), head, decision, &native).unwrap();
    let (lower_tick, lower_bytes) = proposed(next, 0, RecoveryDecision::Commit);
    assert!(matches!(
        append_registry_decision(&dir.0, genesis(), next, lower_tick, &lower_bytes),
        Err(RegistryError::InvalidTransition)
    ));
    assert_eq!(inspect_registry(&dir.0, genesis()).unwrap(), next);
    assert_eq!(
        fs::metadata(dir.epoch(2)).unwrap().len(),
        REGISTRY_RECORD_BYTES as u64
    );
}

#[test]
fn malformed_gap_pending_and_foreign_directory_items_fail_without_fallback() {
    let dir = TempDir::new();
    let first = initialize_registry(&dir.0, genesis()).unwrap();
    let second = append(&dir.0, first, 1, RecoveryDecision::Commit);
    let third = append(&dir.0, second, 1, RecoveryDecision::Abort);
    let bytes = fs::read(dir.epoch(2)).unwrap();
    fs::remove_file(dir.epoch(2)).unwrap();
    assert!(matches!(
        inspect_registry(&dir.0, genesis()),
        Err(RegistryError::Gap)
    ));
    fs::write(dir.epoch(2), &bytes).unwrap();
    let pending = dir.0.join("epoch-00000000000000000004.far.pending");
    fs::write(&pending, b"interrupted").unwrap();
    assert!(matches!(
        inspect_registry(&dir.0, genesis()),
        Err(RegistryError::Pending)
    ));
    assert_eq!(fs::read(&pending).unwrap(), b"interrupted");
    fs::remove_file(pending).unwrap();
    let mut corrupt = fs::read(dir.epoch(3)).unwrap();
    corrupt[103] = 1;
    fs::write(dir.epoch(3), corrupt).unwrap();
    assert!(matches!(
        inspect_registry(&dir.0, genesis()),
        Err(RegistryError::InvalidRecord)
    ));
    let (next, next_bytes) = proposed(third, 2, RecoveryDecision::Commit);
    assert!(append_registry_decision(&dir.0, genesis(), third, next, &next_bytes).is_err());
    assert!(!dir.epoch(4).exists());
    fs::write(dir.0.join("unexpected"), b"unrelated").unwrap();
    assert!(matches!(
        inspect_registry(&dir.0, genesis()),
        Err(RegistryError::InvalidDirectory)
    ));
}

#[test]
fn concurrent_same_epoch_decisions_have_one_canonical_winner() {
    let dir = TempDir::new();
    let first = initialize_registry(&dir.0, genesis()).unwrap();
    let barrier = Arc::new(Barrier::new(3));
    let handles: Vec<_> = [RecoveryDecision::Commit, RecoveryDecision::Abort]
        .into_iter()
        .map(|choice| {
            let (decision, bytes) = proposed(first, 1, choice);
            let root = dir.0.clone();
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                barrier.wait();
                append_registry_decision(&root, genesis(), first, decision, &bytes)
            })
        })
        .collect();
    barrier.wait();
    let successes: Vec<_> = handles
        .into_iter()
        .filter_map(|h| h.join().unwrap().ok())
        .collect();
    assert_eq!(successes.len(), 1);
    let head = inspect_registry(&dir.0, genesis()).unwrap();
    assert_eq!(head, successes[0]);
    assert!(matches!(head.identity.instance, 10 | 20));
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
}

fn parked_fixture(root: &Path) -> (RegistryDecision, Vec<u8>) {
    let (mut owner, source) = LocalAuthority::new(genesis().world, genesis().instance).unwrap();
    owner.spawn_object(&source, 3, Vec3::default()).unwrap();
    owner.tick(&source).unwrap();
    let transfer = owner.prepare(&source, 20).unwrap();
    let pin = owner.park(&transfer, root).unwrap();
    let bytes = fs::read(root.join(format!(
        "handover-{:020}-{:020}.fah",
        pin.handover.source.world, pin.handover.next_epoch
    )))
    .unwrap();
    (
        RegistryDecision {
            recovery: pin,
            record_sha256: [2; 32],
            decision: RecoveryDecision::Commit,
        },
        bytes,
    )
}

#[test]
fn copied_local_recovery_roots_compete_for_one_shared_registry_decision() {
    let registry = TempDir::new();
    let first = initialize_registry(&registry.0, genesis()).unwrap();
    let root_a = TempDir::new();
    let root_b = TempDir::new();
    let (decision, bytes) = parked_fixture(&root_a.0);
    let name = format!(
        "handover-{:020}-{:020}.fah",
        decision.recovery.handover.source.world, decision.recovery.handover.next_epoch
    );
    fs::write(root_b.0.join(&name), &bytes).unwrap();
    let barrier = Arc::new(Barrier::new(3));
    let handles: Vec<_> = [
        (&root_a, RecoveryDecision::Commit),
        (&root_b, RecoveryDecision::Abort),
    ]
    .into_iter()
    .map(|(root, choice)| {
        let root = root.0.clone();
        let registry = registry.0.clone();
        let barrier = Arc::clone(&barrier);
        let bytes = bytes.clone();
        let proposal = RegistryDecision {
            decision: choice,
            ..decision
        };
        thread::spawn(move || {
            barrier.wait();
            claim_registered_recovery(&registry, genesis(), first, &root, proposal, &bytes)
        })
    })
    .collect();
    barrier.wait();
    let mut successful: Vec<_> = handles
        .into_iter()
        .filter_map(|h| h.join().unwrap().ok())
        .collect();
    assert_eq!(successful.len(), 1);
    let winner = successful.pop().unwrap();
    assert_eq!(
        winner.status(),
        AuthorityStatus::Quiesced(decision.recovery.handover)
    );
    let head = inspect_registry(&registry.0, genesis()).unwrap();
    assert_eq!(winner.head(), head);
    let (owner, ticket) = winner.finish().unwrap();
    assert_eq!(ticket.identity(), head.identity);
    assert_eq!(owner.world(&ticket).unwrap().entities().len(), 1);
    let other = TempDir::new();
    fs::write(other.0.join(&name), &bytes).unwrap();
    assert!(matches!(
        claim_registered_recovery(&registry.0, genesis(), first, &other.0, decision, &bytes),
        Err(RegistryError::HeadMismatch)
    ));
    assert_eq!(fs::read_dir(&other.0).unwrap().count(), 1);
}

#[test]
fn decision_wrapper_rejects_a_newer_record_before_finishing() {
    let registry = TempDir::new();
    let root = TempDir::new();
    let first = initialize_registry(&registry.0, genesis()).unwrap();
    let (decision, bytes) = parked_fixture(&root.0);
    let candidate =
        claim_registered_recovery(&registry.0, genesis(), first, &root.0, decision, &bytes)
            .unwrap();
    let next = append(&registry.0, candidate.head(), 1, RecoveryDecision::Commit);
    assert!(matches!(
        candidate.finish(),
        Err(RegistryError::HeadMismatch)
    ));
    assert_eq!(inspect_registry(&registry.0, genesis()).unwrap(), next);
}

#[test]
fn capacity_is_bounded_and_never_prunes_or_rolls_over() {
    let dir = TempDir::new();
    let mut head = initialize_registry(&dir.0, genesis()).unwrap();
    for _ in 1..MAX_REGISTRY_EPOCHS {
        head = append(&dir.0, head, 0, RecoveryDecision::Commit);
    }
    assert_eq!(head.identity.epoch, MAX_REGISTRY_EPOCHS as u64);
    assert_eq!(inspect_registry(&dir.0, genesis()).unwrap(), head);
    let (decision, bytes) = proposed(head, 0, RecoveryDecision::Commit);
    assert!(matches!(
        append_registry_decision(&dir.0, genesis(), head, decision, &bytes),
        Err(RegistryError::Capacity)
    ));
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), MAX_REGISTRY_EPOCHS);
    assert!(!dir.epoch(MAX_REGISTRY_EPOCHS as u64 + 1).exists());
    assert!(dir.epoch(1).exists());
}

#[cfg(unix)]
#[test]
fn direct_symlink_entry_and_registry_root_fail() {
    let dir = TempDir::new();
    initialize_registry(&dir.0, genesis()).unwrap();
    let original = dir.epoch(1);
    let separate = TempDir::new();
    let copy = separate.0.join("saved");
    fs::rename(&original, &copy).unwrap();
    std::os::unix::fs::symlink(&copy, &original).unwrap();
    assert!(matches!(
        inspect_registry(&dir.0, genesis()),
        Err(RegistryError::InvalidDirectory)
    ));
    let link = separate.0.join("link");
    std::os::unix::fs::symlink(&dir.0, &link).unwrap();
    assert!(matches!(
        inspect_registry(&link, genesis()),
        Err(RegistryError::InvalidDirectory)
    ));
}
