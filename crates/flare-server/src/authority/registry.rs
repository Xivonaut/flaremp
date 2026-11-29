//! Bounded offline decision ledger for one trusted local registry directory.
//! Records are decisions, not live leases, authority credentials or proof of activation.
use super::{
    recovery::{self, ExactRecovery, RecoveryDecision, RecoveryError, RecoveryPin},
    AuthorityError, AuthorityIdentity, AuthorityStatus, AuthorityTicket, HandoverIdentity,
    LocalAuthority,
};
use crate::checkpoint::{publish_bytes, StoreError};
use flare_core::MAX_CHECKPOINT_BYTES;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

const MAGIC: &[u8; 8] = b"FLAREG01";
pub const REGISTRY_RECORD_BYTES: usize = 104;
/// Includes genesis. Never prune or silently roll over a local registry.
pub const MAX_REGISTRY_EPOCHS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegistryDecision {
    pub recovery: RecoveryPin,
    /// Independently approved exact FAH SHA-256, retained as evidence pointer.
    /// This ledger does not itself verify signatures or the referenced record.
    pub record_sha256: [u8; 32],
    pub decision: RecoveryDecision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegistryHead {
    pub identity: AuthorityIdentity,
    pub last_decision: Option<RegistryDecision>,
}

#[derive(Debug)]
pub enum RegistryError {
    Store(StoreError),
    InvalidGenesis,
    InvalidTransition,
    InvalidRecord,
    InvalidDirectory,
    NotEmpty,
    Pending,
    MissingGenesis,
    Gap,
    Capacity,
    HeadMismatch,
    Recovery(RecoveryError),
    Authority(AuthorityError),
}
impl From<io::Error> for RegistryError {
    fn from(value: io::Error) -> Self {
        Self::Store(value.into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Genesis(AuthorityIdentity),
    Decision(RegistryDecision),
}

fn genesis_head(genesis: AuthorityIdentity) -> Result<RegistryHead, RegistryError> {
    if genesis.world == 0 || genesis.instance == 0 || genesis.epoch != 1 {
        return Err(RegistryError::InvalidGenesis);
    }
    Ok(RegistryHead {
        identity: genesis,
        last_decision: None,
    })
}

fn validate_decision(value: RegistryDecision) -> Result<(), RegistryError> {
    let h = value.recovery.handover;
    if h.source.world == 0
        || h.source.instance == 0
        || h.source.epoch == 0
        || h.destination == 0
        || h.source.instance == h.destination
        || h.source.epoch.checked_add(1) != Some(h.next_epoch)
        || h.captured_tick > u64::MAX / 2
        || !(32..=MAX_CHECKPOINT_BYTES as u32).contains(&value.recovery.checkpoint_bytes)
        || (value.recovery.checkpoint_bytes - 32) % 33 != 0
        || value.record_sha256 == [0; 32]
    {
        return Err(RegistryError::InvalidTransition);
    }
    Ok(())
}

fn advance(head: RegistryHead, value: RegistryDecision) -> Result<RegistryHead, RegistryError> {
    validate_decision(value)?;
    let h = value.recovery.handover;
    if h.source != head.identity
        || head
            .last_decision
            .is_some_and(|previous| previous.recovery.handover.captured_tick > h.captured_tick)
    {
        return Err(RegistryError::InvalidTransition);
    }
    let instance = match value.decision {
        RecoveryDecision::Commit => h.destination,
        RecoveryDecision::Abort => h.source.instance,
    };
    Ok(RegistryHead {
        identity: AuthorityIdentity {
            world: h.source.world,
            instance,
            epoch: h.next_epoch,
        },
        last_decision: Some(value),
    })
}

fn encode(entry: Entry) -> [u8; REGISTRY_RECORD_BYTES] {
    let (words, length, crc, sha, decision) = match entry {
        Entry::Genesis(id) => ([id.world, 0, 0, id.instance, id.epoch, 0], 0, 0, [0; 32], 0),
        Entry::Decision(value) => {
            let h = value.recovery.handover;
            (
                [
                    h.source.world,
                    h.source.instance,
                    h.source.epoch,
                    h.destination,
                    h.next_epoch,
                    h.captured_tick,
                ],
                value.recovery.checkpoint_bytes,
                value.recovery.checkpoint_crc32,
                value.record_sha256,
                match value.decision {
                    RecoveryDecision::Commit => 1,
                    RecoveryDecision::Abort => 2,
                },
            )
        }
    };
    let mut bytes = [0; REGISTRY_RECORD_BYTES];
    bytes[..8].copy_from_slice(MAGIC);
    for (i, word) in words.into_iter().enumerate() {
        bytes[8 + i * 8..16 + i * 8].copy_from_slice(&word.to_le_bytes());
    }
    bytes[56..60].copy_from_slice(&length.to_le_bytes());
    bytes[60..64].copy_from_slice(&crc.to_le_bytes());
    bytes[64..96].copy_from_slice(&sha);
    bytes[96] = decision;
    bytes
}

fn decode(bytes: &[u8]) -> Result<Entry, RegistryError> {
    if bytes.len() != REGISTRY_RECORD_BYTES || &bytes[..8] != MAGIC {
        return Err(RegistryError::InvalidRecord);
    }
    let word = |at| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
    let entry = match bytes[96] {
        0 => {
            let identity = AuthorityIdentity {
                world: word(8),
                instance: word(32),
                epoch: word(40),
            };
            genesis_head(identity)?;
            Entry::Genesis(identity)
        }
        1 | 2 => {
            let value = RegistryDecision {
                recovery: RecoveryPin {
                    handover: HandoverIdentity {
                        source: AuthorityIdentity {
                            world: word(8),
                            instance: word(16),
                            epoch: word(24),
                        },
                        destination: word(32),
                        next_epoch: word(40),
                        captured_tick: word(48),
                    },
                    checkpoint_bytes: u32::from_le_bytes(bytes[56..60].try_into().unwrap()),
                    checkpoint_crc32: u32::from_le_bytes(bytes[60..64].try_into().unwrap()),
                },
                record_sha256: bytes[64..96].try_into().unwrap(),
                decision: if bytes[96] == 1 {
                    RecoveryDecision::Commit
                } else {
                    RecoveryDecision::Abort
                },
            };
            validate_decision(value)?;
            Entry::Decision(value)
        }
        _ => return Err(RegistryError::InvalidRecord),
    };
    if encode(entry).as_slice() != bytes {
        return Err(RegistryError::InvalidRecord);
    }
    Ok(entry)
}

fn directory(root: &Path) -> Result<(), RegistryError> {
    if !fs::symlink_metadata(root)?.is_dir() {
        return Err(RegistryError::InvalidDirectory);
    }
    Ok(())
}
fn filename(epoch: u64) -> String {
    format!("epoch-{epoch:020}.far")
}
fn parse_name(name: &str) -> Option<u64> {
    let value = name.strip_prefix("epoch-")?.strip_suffix(".far")?;
    if value.len() != 20 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let epoch: u64 = value.parse().ok()?;
    (epoch > 0 && filename(epoch) == name).then_some(epoch)
}

fn entries(root: &Path) -> Result<BTreeMap<u64, PathBuf>, RegistryError> {
    directory(root)?;
    let mut result = BTreeMap::new();
    for (count, item) in fs::read_dir(root)?.enumerate() {
        if count >= MAX_REGISTRY_EPOCHS {
            return Err(RegistryError::Capacity);
        }
        let item = item?;
        let name = item.file_name();
        let name = name.to_str().ok_or(RegistryError::InvalidDirectory)?;
        if name.strip_suffix(".pending").and_then(parse_name).is_some() {
            return Err(RegistryError::Pending);
        }
        let epoch = parse_name(name).ok_or(RegistryError::InvalidDirectory)?;
        if epoch > MAX_REGISTRY_EPOCHS as u64 || !item.file_type()?.is_file() {
            return Err(RegistryError::InvalidDirectory);
        }
        if result.insert(epoch, item.path()).is_some() {
            return Err(RegistryError::InvalidDirectory);
        }
    }
    Ok(result)
}

fn read_entry(path: &Path) -> Result<Entry, RegistryError> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(RegistryError::InvalidDirectory);
    }
    let mut bytes = Vec::with_capacity(REGISTRY_RECORD_BYTES + 1);
    File::open(path)?
        .take((REGISTRY_RECORD_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    decode(&bytes)
}

/// Create a new single-world local registry only in an existing empty trusted
/// directory. The independently retained genesis is required on every reopen.
pub fn initialize_registry(
    root: &Path,
    genesis: AuthorityIdentity,
) -> Result<RegistryHead, RegistryError> {
    let head = genesis_head(genesis)?;
    directory(root)?;
    if fs::read_dir(root)?.next().is_some() {
        return Err(RegistryError::NotEmpty);
    }
    publish_bytes(&root.join(filename(1)), &encode(Entry::Genesis(genesis)))
        .map_err(RegistryError::Store)?;
    Ok(head)
}

/// Validate the entire bounded canonical chain. Any gap, malformed entry or
/// pending file fails closed; never fall back to an older head.
pub fn inspect_registry(
    root: &Path,
    genesis: AuthorityIdentity,
) -> Result<RegistryHead, RegistryError> {
    let mut head = genesis_head(genesis)?;
    let paths = entries(root)?;
    if paths.is_empty() {
        return Err(RegistryError::MissingGenesis);
    }
    for (index, (epoch, path)) in paths.into_iter().enumerate() {
        if epoch != index as u64 + 1 {
            return Err(RegistryError::Gap);
        }
        match (index, read_entry(&path)?) {
            (0, Entry::Genesis(identity)) if identity == genesis => (),
            (0, _) => return Err(RegistryError::InvalidGenesis),
            (_, Entry::Decision(value)) if value.recovery.handover.next_epoch == epoch => {
                head = advance(head, value)?
            }
            _ => return Err(RegistryError::InvalidRecord),
        }
    }
    Ok(head)
}

/// Compare the independently expected complete head and append exactly one
/// next-epoch decision. Competing writers for the same epoch share a single
/// canonical no-replace path. An ambiguous I/O error requires re-inspection.
/// This API does not activate, shut down or fence any Host.
pub fn append_registry_decision(
    root: &Path,
    genesis: AuthorityIdentity,
    expected: RegistryHead,
    decision: RegistryDecision,
    approved_record: &[u8],
) -> Result<RegistryHead, RegistryError> {
    let current = inspect_registry(root, genesis)?;
    if current != expected {
        return Err(RegistryError::HeadMismatch);
    }
    if current.identity.epoch >= MAX_REGISTRY_EPOCHS as u64 {
        return Err(RegistryError::Capacity);
    }
    let next = advance(current, decision)?;
    // Revalidate native semantics on the exact bytes captured by the trusted
    // approval caller. The supplied SHA-256 is an evidence pointer, not a Rust
    // digest computation or signature check.
    recovery::decode(approved_record, decision.recovery).map_err(RegistryError::Recovery)?;
    publish_bytes(
        &root.join(filename(next.identity.epoch)),
        &encode(Entry::Decision(decision)),
    )
    .map_err(RegistryError::Store)?;
    Ok(next)
}

/// A local synthetic candidate claimed and recorded, still quiesced. Final
/// activation also checks the recorded head. It is not a durable distributed
/// lease: caller must enforce external exclusivity before any live use.
pub struct RegisteredRecovery {
    exact: ExactRecovery,
    registry: PathBuf,
    genesis: AuthorityIdentity,
    head: RegistryHead,
}
impl RegisteredRecovery {
    pub fn status(&self) -> AuthorityStatus {
        self.exact.status()
    }
    pub fn head(&self) -> RegistryHead {
        self.head
    }
    pub fn finish(self) -> Result<(LocalAuthority, AuthorityTicket), RegistryError> {
        if inspect_registry(&self.registry, self.genesis)? != self.head {
            return Err(RegistryError::HeadMismatch);
        }
        self.exact.finish().map_err(RegistryError::Authority)
    }

    /// Optional runtime path: consume the registered recovery into an owned
    /// bounded refresh gate rather than exposing the active raw authority.
    pub fn finish_runtime(
        self,
        policy: super::runtime::RuntimeRefreshPolicy,
    ) -> Result<super::runtime::RegisteredRuntime, super::runtime::RuntimeError> {
        let registry = self.registry.clone();
        let genesis = self.genesis;
        let head = self.head;
        let (owner, ticket) = self
            .finish()
            .map_err(super::runtime::RuntimeError::Registry)?;
        super::runtime::RegisteredRuntime::bind(owner, ticket, &registry, genesis, head, policy)
    }
}

/// Local offline preflight, exact claim, and compare-and-append decision.
/// Distinct recovery roots sharing a registry compete for one decision record.
/// A failure after claim is deliberately terminal for that claim; no rollback
/// or activation on ambiguous publication. No tick-loop I/O or production lease.
pub fn claim_registered_recovery(
    registry: &Path,
    genesis: AuthorityIdentity,
    expected: RegistryHead,
    recovery_root: &Path,
    decision: RegistryDecision,
    approved_record: &[u8],
) -> Result<RegisteredRecovery, RegistryError> {
    let current = inspect_registry(registry, genesis)?;
    if current != expected {
        return Err(RegistryError::HeadMismatch);
    }
    if current.identity.epoch >= MAX_REGISTRY_EPOCHS as u64 {
        return Err(RegistryError::Capacity);
    }
    advance(current, decision)?;
    let exact = LocalAuthority::recover_parked_exact(
        recovery_root,
        decision.recovery,
        approved_record,
        decision.decision,
    )
    .map_err(RegistryError::Recovery)?;
    let head = append_registry_decision(registry, genesis, current, decision, approved_record)?;
    Ok(RegisteredRecovery {
        exact,
        registry: registry.to_path_buf(),
        genesis,
        head,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_record_rejects_truncated_reserved_and_wrong_discriminant() {
        let entry = Entry::Genesis(AuthorityIdentity {
            world: 1,
            instance: 2,
            epoch: 1,
        });
        let encoded = encode(entry);
        assert_eq!(decode(&encoded).unwrap(), entry);
        for length in 0..encoded.len() {
            assert!(decode(&encoded[..length]).is_err());
        }
        for offset in [0, 16, 24, 56, 60, 64, 96, 97, 103] {
            let mut changed = encoded;
            changed[offset] ^= 4;
            assert!(decode(&changed).is_err());
        }
    }
}
