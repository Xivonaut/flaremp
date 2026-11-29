use flare_core::{AccountId, CharacterId, ConnectionId, EntityKind, Input, Vec3, World};
use flare_server::{
    authority::{
        recovery::{RecoveryDecision, RecoveryPin},
        registry::{
            append_registry_decision, claim_registered_recovery, initialize_registry,
            RegistryDecision, RegistryHead,
        },
        runtime::{
            RegisteredRuntime, RegisteredRuntimeStatus, RuntimeError, RuntimeRefreshPolicy,
            MAX_RUNTIME_OPERATIONS_PER_REFRESH, MAX_RUNTIME_REFRESH_AGE_MS,
        },
        AuthorityIdentity, HandoverIdentity, LocalAuthority,
    },
    Command,
};
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{TryRecvError, TrySendError},
    },
};

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "flare-runtime-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn setup(dir: &TempDir, operations: u32) -> (RegisteredRuntime, RegistryHead) {
    let (owner, ticket) = LocalAuthority::new(1, 10).unwrap();
    let genesis = ticket.identity();
    let head = initialize_registry(&dir.0, genesis).unwrap();
    (
        RegisteredRuntime::bind(
            owner,
            ticket,
            &dir.0,
            genesis,
            head,
            RuntimeRefreshPolicy::new(operations, 1000).unwrap(),
        )
        .unwrap(),
        head,
    )
}
fn proposed(head: RegistryHead) -> (RegistryDecision, Vec<u8>) {
    // Original empty offline fixture for simulating an independent registry event.
    let checkpoint = World::default().capture_checkpoint();
    let handover = HandoverIdentity {
        source: head.identity,
        destination: 20,
        next_epoch: head.identity.epoch + 1,
        captured_tick: 0,
    };
    let pin = RecoveryPin {
        handover,
        checkpoint_bytes: checkpoint.len() as u32,
        checkpoint_crc32: u32::from_le_bytes(
            checkpoint[checkpoint.len() - 4..].try_into().unwrap(),
        ),
    };
    let mut bytes = b"FLAUT001".to_vec();
    for n in [
        head.identity.world,
        head.identity.instance,
        head.identity.epoch,
        handover.destination,
        handover.next_epoch,
        handover.captured_tick,
    ] {
        bytes.extend(n.to_le_bytes());
    }
    bytes.extend(pin.checkpoint_bytes.to_le_bytes());
    bytes.extend(checkpoint);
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
fn credits_bound_all_attempted_mutations_and_only_same_head_refresh_resumes() {
    let dir = TempDir::new();
    let (mut runtime, head) = setup(&dir, 3);
    let client = runtime
        .admit(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    let object = runtime.spawn_object(0, Vec3::default()).unwrap();
    assert_eq!(runtime.tick().unwrap().tick, 1);
    assert_eq!(
        runtime.status(),
        RegisteredRuntimeStatus::RefreshRequired {
            identity: head.identity
        }
    );
    assert_eq!(client.try_receive().unwrap().tick, 1);
    client
        .try_submit(Command::Input(Input {
            sequence: 1,
            x: 1.0,
            y: 0.0,
        }))
        .unwrap();
    assert!(matches!(runtime.tick(), Err(RuntimeError::RefreshRequired)));
    assert!(matches!(
        runtime.spawn_object(0, Vec3::default()),
        Err(RuntimeError::RefreshRequired)
    ));
    assert!(matches!(
        runtime.spawn_dynamic(EntityKind::Vehicle, 0, Vec3::default()),
        Err(RuntimeError::RefreshRequired)
    ));
    assert!(matches!(
        runtime.admit(
            AccountId(2),
            ConnectionId(2),
            CharacterId(2),
            0,
            Vec3::default()
        ),
        Err(RuntimeError::RefreshRequired)
    ));
    assert!(matches!(
        runtime.prepare(20),
        Err(RuntimeError::RefreshRequired)
    ));
    assert_eq!(runtime.world().unwrap().tick(), 1);
    assert!(runtime.world().unwrap().entities().contains_key(&object));
    runtime.refresh().unwrap();
    let report = runtime.tick().unwrap();
    assert_eq!(report.tick, 2);
    assert_eq!(report.movement_applied, 1);
    assert!(matches!(
        runtime.spawn_dynamic(EntityKind::Player, 0, Vec3::default()),
        Err(RuntimeError::Authority(_))
    ));
    assert_eq!(
        runtime.status(),
        RegisteredRuntimeStatus::Ready {
            identity: head.identity,
            remaining_operations: 1
        }
    );
    runtime.close();
    assert_eq!(runtime.status(), RegisteredRuntimeStatus::Released);
    assert_eq!(client.try_receive(), Err(TryRecvError::Disconnected));
}

#[test]
fn observation_of_newer_head_fences_owner_and_closes_old_endpoints() {
    let dir = TempDir::new();
    let (mut runtime, head) = setup(&dir, 8);
    let client = runtime
        .admit(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    runtime.tick().unwrap();
    let (decision, bytes) = proposed(head);
    let next = append_registry_decision(&dir.0, head.identity, head, decision, &bytes).unwrap();
    assert_eq!(next.identity.epoch, 2);
    // Explicit control-plane observation, not a filesystem access in tick().
    assert!(matches!(runtime.refresh(), Err(RuntimeError::HeadMismatch)));
    assert_eq!(runtime.status(), RegisteredRuntimeStatus::Fenced);
    assert!(matches!(runtime.tick(), Err(RuntimeError::Terminal)));
    assert!(matches!(runtime.refresh(), Err(RuntimeError::Terminal)));
    assert!(matches!(runtime.world(), Err(RuntimeError::Terminal)));
    assert_eq!(client.try_receive(), Err(TryRecvError::Disconnected));
    assert!(matches!(
        client.try_submit(Command::Input(Input {
            sequence: 1,
            x: 1.0,
            y: 0.0
        })),
        Err(TrySendError::Disconnected(_))
    ));
    runtime.close();
    assert_eq!(runtime.status(), RegisteredRuntimeStatus::Fenced);
}

#[test]
fn interrupted_registry_refresh_fences_and_cannot_be_silently_reopened() {
    let dir = TempDir::new();
    let (mut runtime, _) = setup(&dir, 4);
    let client = runtime
        .admit(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    let pending = dir.0.join("epoch-00000000000000000002.far.pending");
    fs::write(&pending, b"interrupted").unwrap();
    assert!(matches!(runtime.refresh(), Err(RuntimeError::Registry(_))));
    assert_eq!(runtime.status(), RegisteredRuntimeStatus::Fenced);
    assert_eq!(client.try_receive(), Err(TryRecvError::Disconnected));
    assert_eq!(fs::read(&pending).unwrap(), b"interrupted");
    fs::remove_file(pending).unwrap(); // fixture cleanup only; runtime never repairs
    assert!(matches!(runtime.refresh(), Err(RuntimeError::Terminal)));
}

#[test]
fn invalid_binding_and_invalid_policy_never_expose_active_owner() {
    let dir = TempDir::new();
    let (mut owner, ticket) = LocalAuthority::new(1, 10).unwrap();
    let head = initialize_registry(&dir.0, ticket.identity()).unwrap();
    let client = owner
        .admit(
            &ticket,
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    let wrong = RegistryHead {
        identity: AuthorityIdentity {
            instance: 99,
            ..head.identity
        },
        ..head
    };
    assert!(matches!(
        RegisteredRuntime::bind(
            owner,
            ticket,
            &dir.0,
            head.identity,
            wrong,
            RuntimeRefreshPolicy::new(1, 1000).unwrap()
        ),
        Err(RuntimeError::HeadMismatch)
    ));
    assert_eq!(client.try_receive(), Err(TryRecvError::Disconnected));
    for (ops, age) in [
        (0, 1),
        (MAX_RUNTIME_OPERATIONS_PER_REFRESH + 1, 1),
        (1, 0),
        (1, MAX_RUNTIME_REFRESH_AGE_MS + 1),
    ] {
        assert!(matches!(
            RuntimeRefreshPolicy::new(ops, age),
            Err(RuntimeError::InvalidPolicy)
        ));
    }
}

#[test]
fn quiesced_runtime_transfers_to_registered_fresh_epoch_without_leaking_active_owner() {
    let registry = TempDir::new();
    let parked = TempDir::new();
    let (mut source, genesis) = setup(&registry, 16);
    let client = source
        .admit(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    let object = source
        .spawn_dynamic(EntityKind::Vehicle, 0, Vec3::default())
        .unwrap();
    let generation = source
        .world()
        .unwrap()
        .ownership(object)
        .unwrap()
        .generation;
    let lease = source
        .assign_owner(object, generation, client.session(), 30)
        .unwrap();
    source.tick().unwrap();
    assert!(matches!(
        source.prepare(10),
        Err(RuntimeError::Authority(_))
    ));
    assert!(matches!(
        source.status(),
        RegisteredRuntimeStatus::Ready { .. }
    ));
    let (mut owner, ticket) = source.prepare(20).unwrap();
    assert_eq!(source.status(), RegisteredRuntimeStatus::Released);
    assert!(matches!(source.tick(), Err(RuntimeError::Terminal)));
    assert_eq!(client.try_receive(), Err(TryRecvError::Disconnected));
    let pin = owner.park(&ticket, &parked.0).unwrap();
    let bytes = fs::read(parked.0.join(format!(
        "handover-{:020}-{:020}.fah",
        pin.handover.source.world, pin.handover.next_epoch
    )))
    .unwrap();
    let decision = RegistryDecision {
        recovery: pin,
        record_sha256: [2; 32],
        decision: RecoveryDecision::Commit,
    };
    let candidate = claim_registered_recovery(
        &registry.0,
        genesis.identity,
        genesis,
        &parked.0,
        decision,
        &bytes,
    )
    .unwrap();
    let mut target = candidate
        .finish_runtime(RuntimeRefreshPolicy::new(8, 1000).unwrap())
        .unwrap();
    assert_eq!(
        target.expected_head().identity,
        AuthorityIdentity {
            world: 1,
            instance: 20,
            epoch: 2
        }
    );
    assert!(
        target
            .world()
            .unwrap()
            .ownership(object)
            .unwrap()
            .generation
            > lease.generation
    );
    assert_eq!(
        target.world().unwrap().ownership(object).unwrap().owner,
        None
    );
    let fresh = target
        .admit(
            AccountId(1),
            ConnectionId(2),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    assert_ne!(fresh.session(), client.session());
    assert_eq!(target.tick().unwrap().tick, 2);
    assert_eq!(fresh.try_receive().unwrap().baseline, None);
    target.refresh().unwrap();
}
