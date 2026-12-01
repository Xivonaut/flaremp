use flare_core::{AccountId, CharacterId, ConnectionId, EntityKind, Vec3, World, MAX_ENTITIES};
use flare_server::authority::{
    recovery::{
        inspect_parked, ParkedStatus, RecoveryDecision, RecoveryError, RecoveryPin,
        MAX_PARKED_BYTES,
    },
    AuthorityError, AuthorityIdentity, AuthorityStatus, HandoverIdentity, LocalAuthority,
};
use std::sync::mpsc::TryRecvError;
use std::{
    fs,
    path::PathBuf,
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
            "flare-authority-recovery-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn artifact(&self, pin: RecoveryPin, extension: &str) -> PathBuf {
        self.0.join(format!(
            "handover-{:020}-{:020}.{extension}",
            pin.handover.source.world, pin.handover.next_epoch
        ))
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        // Only this exclusive test-owned directory and its own fixture files.
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn parked_handover_recovers_quiesced_with_new_scope_and_consumes_canonical_claim() {
    let dir = TempDir::new();
    let (mut source, ticket) = LocalAuthority::new(1, 10).unwrap();
    let client = source
        .admit(
            &ticket,
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    let dynamic = source
        .spawn_dynamic(&ticket, EntityKind::Vehicle, 0, Vec3::default())
        .unwrap();
    let lease = source
        .assign_owner(
            &ticket,
            dynamic,
            source
                .world(&ticket)
                .unwrap()
                .ownership(dynamic)
                .unwrap()
                .generation,
            client.session(),
            30,
        )
        .unwrap();
    source.tick(&ticket).unwrap();
    let expected_entity = source.world(&ticket).unwrap().entities()[&dynamic];
    let prepared = source.prepare(&ticket, 20).unwrap();
    let pin = source.recovery_pin(&prepared).unwrap();
    assert_eq!(source.park(&prepared, &dir.0).unwrap(), pin);
    assert_eq!(
        source.status(),
        AuthorityStatus::Closed {
            world: 1,
            last_epoch: 2
        }
    );
    assert!(matches!(
        source.commit(&prepared),
        Err(AuthorityError::NotQuiesced)
    ));
    assert!(matches!(
        source.abort(&prepared),
        Err(AuthorityError::NotQuiesced)
    ));
    assert_eq!(client.try_receive(), Err(TryRecvError::Disconnected));
    let record = dir.artifact(pin, "fah");
    let original = fs::read(&record).unwrap();
    assert_eq!(original.len(), 60 + pin.checkpoint_bytes as usize);
    assert_eq!(
        inspect_parked(&dir.0, pin).unwrap(),
        ParkedStatus::Available
    );
    // No claim is created by inspection; the original owner can now be dropped.
    assert!(!dir.artifact(pin, "claimed").exists());
    drop(source);
    let (mut recovered, fresh) = LocalAuthority::recover_parked(&dir.0, pin).unwrap();
    assert_eq!(fresh.identity(), prepared.identity());
    assert_eq!(recovered.status(), AuthorityStatus::Quiesced(pin.handover));
    assert_eq!(recovered.tick(&ticket), Err(AuthorityError::ForeignTicket));
    assert!(matches!(
        recovered.commit(&prepared),
        Err(AuthorityError::ForeignTicket)
    ));
    assert_eq!(inspect_parked(&dir.0, pin).unwrap(), ParkedStatus::Claimed);
    assert!(matches!(
        LocalAuthority::recover_parked(&dir.0, pin),
        Err(RecoveryError::AlreadyClaimed)
    ));
    let target = recovered.commit(&fresh).unwrap();
    assert_eq!(target.identity().instance, 20);
    assert_eq!(target.identity().epoch, 2);
    let world = recovered.world(&target).unwrap();
    assert_eq!(world.tick(), 1);
    assert_eq!(world.entities()[&dynamic], expected_entity);
    assert_eq!(world.entities().len(), 1);
    assert!(world.ownership(dynamic).unwrap().generation > lease.generation);
    assert_eq!(world.ownership(dynamic).unwrap().owner, None);
    assert!(world.session(client.session()).is_none());
    let new = recovered
        .admit(
            &target,
            AccountId(1),
            ConnectionId(2),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    assert_ne!(new.session(), client.session());
    assert_eq!(recovered.tick(&target).unwrap().tick, 2);
    assert_eq!(new.try_receive().unwrap().baseline, None);
    assert_eq!(fs::read(&record).unwrap(), original);
    drop(recovered);
    assert!(matches!(
        LocalAuthority::recover_parked(&dir.0, pin),
        Err(RecoveryError::AlreadyClaimed)
    ));
}

#[test]
fn independently_pinned_invalid_or_interrupted_records_do_not_issue_claims() {
    let dir = TempDir::new();
    let (mut source, ticket) = LocalAuthority::new(2, 10).unwrap();
    source.spawn_object(&ticket, 0, Vec3::default()).unwrap();
    let prepared = source.prepare(&ticket, 20).unwrap();
    let pin = source.park(&prepared, &dir.0).unwrap();
    let record = dir.artifact(pin, "fah");
    let claim = dir.artifact(pin, "claimed");
    let pending = dir.artifact(pin, "claimed.pending");
    let original = fs::read(&record).unwrap();
    let wrong = RecoveryPin {
        checkpoint_crc32: pin.checkpoint_crc32 ^ 1,
        ..pin
    };
    assert!(matches!(
        LocalAuthority::recover_parked(&dir.0, wrong),
        Err(RecoveryError::PinMismatch)
    ));
    let wrong = RecoveryPin {
        handover: flare_server::authority::HandoverIdentity {
            destination: 30,
            ..pin.handover
        },
        ..pin
    };
    assert!(matches!(
        LocalAuthority::recover_parked(&dir.0, wrong),
        Err(RecoveryError::PinMismatch)
    ));
    let mut corrupt = original.clone();
    corrupt[60] ^= 1;
    fs::write(&record, corrupt).unwrap();
    assert!(LocalAuthority::recover_parked(&dir.0, pin).is_err());
    assert!(!claim.exists());
    fs::write(&record, &original).unwrap();
    fs::write(&pending, b"interrupted claim").unwrap();
    assert_eq!(
        inspect_parked(&dir.0, pin).unwrap(),
        ParkedStatus::ClaimPending
    );
    assert!(matches!(
        LocalAuthority::recover_parked(&dir.0, pin),
        Err(RecoveryError::ClaimPending)
    ));
    assert_eq!(fs::read(&pending).unwrap(), b"interrupted claim");
    assert!(!claim.exists());
    assert_eq!(fs::read(&record).unwrap(), original);
}

#[test]
fn preflight_collisions_leave_source_quiesced_and_no_files_changed() {
    let dir = TempDir::new();
    let (mut source, ticket) = LocalAuthority::new(3, 10).unwrap();
    let prepared = source.prepare(&ticket, 20).unwrap();
    let pin = source.recovery_pin(&prepared).unwrap();
    let pending = dir.artifact(pin, "fah.pending");
    let record = dir.artifact(pin, "fah");
    fs::write(&pending, b"earlier staging").unwrap();
    assert!(matches!(
        source.park(&prepared, &dir.0),
        Err(RecoveryError::PublicationPending)
    ));
    assert_eq!(source.status(), AuthorityStatus::Quiesced(pin.handover));
    assert_eq!(fs::read(&pending).unwrap(), b"earlier staging");
    fs::write(&record, b"existing record").unwrap();
    assert!(matches!(
        source.park(&prepared, &dir.0),
        Err(RecoveryError::AlreadyPublished)
    ));
    assert_eq!(fs::read(&record).unwrap(), b"existing record");
    assert_eq!(source.status(), AuthorityStatus::Quiesced(pin.handover));
    let resumed = source.abort(&prepared).unwrap();
    assert_eq!(resumed.identity().epoch, 2);
    assert_eq!(resumed.identity().instance, 10);
}

#[test]
fn concurrent_local_claims_have_at_most_one_winner_and_abort_does_not_reopen() {
    let dir = TempDir::new();
    let (mut source, first) = LocalAuthority::new(4, 10).unwrap();
    let prepared = source.prepare(&first, 20).unwrap();
    let pin = source.park(&prepared, &dir.0).unwrap();
    let barrier = Arc::new(Barrier::new(3));
    let claims: Vec<_> = (0..2)
        .map(|_| {
            let root = dir.0.clone();
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                barrier.wait();
                LocalAuthority::recover_parked(&root, pin)
            })
        })
        .collect();
    barrier.wait();
    let mut results: Vec<_> = claims
        .into_iter()
        .filter_map(|claim| claim.join().unwrap().ok())
        .collect();
    assert_eq!(results.len(), 1);
    let (mut recovered, fresh) = results.pop().unwrap();
    let resumed = recovered.abort(&fresh).unwrap();
    assert_eq!(resumed.identity().instance, 10);
    assert_eq!(resumed.identity().epoch, 2);
    let next = recovered.prepare(&resumed, 20).unwrap();
    assert_eq!(next.identity().next_epoch, 3);
    assert_eq!(inspect_parked(&dir.0, pin).unwrap(), ParkedStatus::Claimed);
    assert!(matches!(
        LocalAuthority::recover_parked(&dir.0, pin),
        Err(RecoveryError::AlreadyClaimed)
    ));
}

#[test]
fn two_local_processes_compete_for_one_canonical_claim() {
    // The child case is entered only by this self-test command. It reconstructs
    // an independent expected pin from the same fixed original empty-world fixture.
    const CHILD_ROOT: &str = "FLARE_AUTHORITY_TEST_CHILD_ROOT";
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        let checkpoint = World::default().capture_checkpoint();
        let pin = RecoveryPin {
            handover: HandoverIdentity {
                source: AuthorityIdentity {
                    world: 7,
                    instance: 10,
                    epoch: 1,
                },
                destination: 20,
                next_epoch: 2,
                captured_tick: 0,
            },
            checkpoint_bytes: checkpoint.len() as u32,
            checkpoint_crc32: u32::from_le_bytes(
                checkpoint[checkpoint.len() - 4..].try_into().unwrap(),
            ),
        };
        match LocalAuthority::recover_parked(&PathBuf::from(root), pin) {
            Ok((mut recovered, ticket)) => {
                let active = recovered.commit(&ticket).unwrap();
                assert_eq!(active.identity().instance, 20);
                println!("CLAIM_WON");
            }
            Err(
                RecoveryError::AlreadyClaimed
                | RecoveryError::ClaimPending
                | RecoveryError::Store(_),
            ) => println!("CLAIM_DENIED"),
            Err(error) => panic!("unexpected child recovery error: {error:?}"),
        }
        return;
    }
    let dir = TempDir::new();
    let (mut owner, source) = LocalAuthority::new(7, 10).unwrap();
    let handover = owner.prepare(&source, 20).unwrap();
    let pin = owner.park(&handover, &dir.0).unwrap();
    drop(owner);
    let current = std::env::current_exe().unwrap();
    let children: Vec<_> = (0..2)
        .map(|_| {
            std::process::Command::new(&current)
                .args([
                    "--exact",
                    "two_local_processes_compete_for_one_canonical_claim",
                    "--nocapture",
                ])
                .env(CHILD_ROOT, &dir.0)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    let mut winners = 0;
    let mut denied = 0;
    for child in children {
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success(), "{result:?}");
        let stdout = String::from_utf8(result.stdout).unwrap();
        winners += usize::from(stdout.contains("CLAIM_WON"));
        denied += usize::from(stdout.contains("CLAIM_DENIED"));
    }
    assert_eq!((winners, denied), (1, 1));
    assert_eq!(inspect_parked(&dir.0, pin).unwrap(), ParkedStatus::Claimed);
}

#[test]
fn maximum_checkpoint_parks_and_recovers_exact_full_capacity() {
    let dir = TempDir::new();
    let (mut source, ticket) = LocalAuthority::new(5, 10).unwrap();
    for i in 0..MAX_ENTITIES {
        source
            .spawn_object(&ticket, (i % 4) as u32, Vec3::default())
            .unwrap();
    }
    let original = source.world(&ticket).unwrap().entities().clone();
    let prepared = source.prepare(&ticket, 20).unwrap();
    let pin = source.park(&prepared, &dir.0).unwrap();
    assert_eq!(
        fs::metadata(dir.artifact(pin, "fah")).unwrap().len(),
        MAX_PARKED_BYTES as u64
    );
    let (mut recovered, fresh) = LocalAuthority::recover_parked(&dir.0, pin).unwrap();
    let active = recovered.commit(&fresh).unwrap();
    assert_eq!(recovered.world(&active).unwrap().entities(), &original);
}

#[test]
fn exact_record_claim_preserves_independent_bytes_and_only_the_selected_decision() {
    let dir = TempDir::new();
    let (mut source, ticket) = LocalAuthority::new(8, 10).unwrap();
    let object = source.spawn_object(&ticket, 0, Vec3::default()).unwrap();
    let prepared = source.prepare(&ticket, 20).unwrap();
    let pin = source.park(&prepared, &dir.0).unwrap();
    let path = dir.artifact(pin, "fah");
    let approved = fs::read(&path).unwrap();
    let mut changed = approved.clone();
    *changed.last_mut().unwrap() ^= 1;
    assert!(matches!(
        LocalAuthority::recover_parked_exact(&dir.0, pin, &changed, RecoveryDecision::Abort),
        Err(RecoveryError::ExactRecordMismatch)
    ));
    assert_eq!(
        inspect_parked(&dir.0, pin).unwrap(),
        ParkedStatus::Available
    );
    assert!(matches!(
        LocalAuthority::recover_parked_exact(&dir.0, pin, &[], RecoveryDecision::Commit),
        Err(RecoveryError::InvalidFormat)
    ));
    let claimed =
        LocalAuthority::recover_parked_exact(&dir.0, pin, &approved, RecoveryDecision::Abort)
            .unwrap();
    assert_eq!(claimed.status(), AuthorityStatus::Quiesced(pin.handover));
    let (owner, active) = claimed.finish().unwrap();
    assert_eq!(active.identity().instance, 10);
    assert_eq!(active.identity().epoch, 2);
    assert!(owner
        .world(&active)
        .unwrap()
        .entities()
        .contains_key(&object));
    assert_eq!(fs::read(&path).unwrap(), approved);
    assert!(matches!(
        LocalAuthority::recover_parked_exact(&dir.0, pin, &approved, RecoveryDecision::Commit),
        Err(RecoveryError::AlreadyClaimed)
    ));
}

#[cfg(unix)]
#[test]
fn direct_symlink_record_and_directory_are_rejected() {
    let dir = TempDir::new();
    let (mut source, first) = LocalAuthority::new(6, 10).unwrap();
    let prepared = source.prepare(&first, 20).unwrap();
    let pin = source.park(&prepared, &dir.0).unwrap();
    let record = dir.artifact(pin, "fah");
    let renamed = dir.0.join("saved");
    fs::rename(&record, &renamed).unwrap();
    std::os::unix::fs::symlink(&renamed, &record).unwrap();
    assert!(LocalAuthority::recover_parked(&dir.0, pin).is_err());
    assert!(!dir.artifact(pin, "claimed").exists());
    let link = dir.0.join("linkdir");
    std::os::unix::fs::symlink(&dir.0, &link).unwrap();
    assert!(LocalAuthority::recover_parked(&link, pin).is_err());
}
