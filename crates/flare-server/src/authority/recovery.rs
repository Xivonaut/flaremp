//! Explicit recovery of a parked local handover. Trusted directory and separate
//! operator pin; no global lease, authentication, or automatic activation.
use super::{
    AuthorityError, AuthorityIdentity, AuthorityStatus, AuthorityTicket, HandoverIdentity,
    HandoverTicket, LocalAuthority, Phase,
};
use crate::checkpoint::{publish_bytes, StoreError};
use flare_core::{CheckpointCapture, CheckpointError, MAX_CHECKPOINT_BYTES};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

const MAGIC: &[u8; 8] = b"FLAUT001";
const HEADER: usize = 60;
pub const MAX_PARKED_BYTES: usize = HEADER + MAX_CHECKPOINT_BYTES;

/// Retain this independently *before* parking. CRC and size detect ordinary
/// corruption, not malicious replacement; an external cryptographic pin and
/// exclusive source shutdown are operator responsibilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecoveryPin {
    pub handover: HandoverIdentity,
    pub checkpoint_bytes: u32,
    pub checkpoint_crc32: u32,
}

#[derive(Debug)]
pub enum RecoveryError {
    Authority(AuthorityError),
    Store(StoreError),
    InvalidFormat,
    InvalidPin,
    PinMismatch,
    ExactRecordMismatch,
    AlreadyPublished,
    AlreadyClaimed,
    PublicationPending,
    ClaimPending,
    Checkpoint(CheckpointError),
}

impl From<io::Error> for RecoveryError {
    fn from(value: io::Error) -> Self {
        Self::Store(value.into())
    }
}

fn validate_identity(h: HandoverIdentity) -> Result<(), RecoveryError> {
    if h.source.world == 0
        || h.source.instance == 0
        || h.source.epoch == 0
        || h.destination == 0
        || h.destination == h.source.instance
        || h.source.epoch.checked_add(1) != Some(h.next_epoch)
        || h.captured_tick > u64::MAX / 2
    {
        return Err(RecoveryError::InvalidPin);
    }
    Ok(())
}

fn pin_from_checkpoint(
    handover: HandoverIdentity,
    checkpoint: &[u8],
) -> Result<RecoveryPin, RecoveryError> {
    validate_identity(handover)?;
    let capture = CheckpointCapture::decode(checkpoint).map_err(RecoveryError::Checkpoint)?;
    if capture.tick() != handover.captured_tick {
        return Err(RecoveryError::PinMismatch);
    }
    Ok(RecoveryPin {
        handover,
        checkpoint_bytes: checkpoint.len() as u32,
        checkpoint_crc32: u32::from_le_bytes(
            checkpoint[checkpoint.len() - 4..].try_into().unwrap(),
        ),
    })
}

fn encode(pin: RecoveryPin, checkpoint: &[u8]) -> Result<Vec<u8>, RecoveryError> {
    if pin_from_checkpoint(pin.handover, checkpoint)? != pin {
        return Err(RecoveryError::PinMismatch);
    }
    let h = pin.handover;
    let mut result = Vec::with_capacity(HEADER + checkpoint.len());
    result.extend(MAGIC);
    for value in [
        h.source.world,
        h.source.instance,
        h.source.epoch,
        h.destination,
        h.next_epoch,
        h.captured_tick,
    ] {
        result.extend(value.to_le_bytes());
    }
    result.extend(pin.checkpoint_bytes.to_le_bytes());
    result.extend(checkpoint);
    Ok(result)
}

pub(super) fn decode(bytes: &[u8], expected: RecoveryPin) -> Result<Vec<u8>, RecoveryError> {
    validate_identity(expected.handover)?;
    if !(HEADER + 32..=MAX_PARKED_BYTES).contains(&bytes.len()) || &bytes[..8] != MAGIC {
        return Err(RecoveryError::InvalidFormat);
    }
    let word = |offset| u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap());
    let h = HandoverIdentity {
        source: AuthorityIdentity {
            world: word(8),
            instance: word(16),
            epoch: word(24),
        },
        destination: word(32),
        next_epoch: word(40),
        captured_tick: word(48),
    };
    let length = u32::from_le_bytes(bytes[56..60].try_into().unwrap()) as usize;
    if length != bytes.len() - HEADER {
        return Err(RecoveryError::InvalidFormat);
    }
    let checkpoint = &bytes[HEADER..];
    if pin_from_checkpoint(h, checkpoint)? != expected {
        return Err(RecoveryError::PinMismatch);
    }
    Ok(checkpoint.to_vec())
}

fn directory(path: &Path) -> Result<(), RecoveryError> {
    if !fs::symlink_metadata(path)?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected trusted nonsymlink recovery directory",
        )
        .into());
    }
    Ok(())
}

fn names(root: &Path, pin: RecoveryPin) -> Result<(PathBuf, PathBuf), RecoveryError> {
    validate_identity(pin.handover)?;
    if !(32..=MAX_CHECKPOINT_BYTES as u32).contains(&pin.checkpoint_bytes) {
        return Err(RecoveryError::InvalidPin);
    }
    let stem = format!(
        "handover-{:020}-{:020}",
        pin.handover.source.world, pin.handover.next_epoch
    );
    Ok((
        root.join(format!("{stem}.fah")),
        root.join(format!("{stem}.claimed")),
    ))
}

fn exists(path: &Path) -> Result<bool, RecoveryError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn pending(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".pending");
    PathBuf::from(name)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParkedStatus {
    Available,
    ClaimPending,
    Claimed,
}

fn claim_status(claim: &Path) -> Result<ParkedStatus, RecoveryError> {
    if exists(claim)? {
        Ok(ParkedStatus::Claimed)
    } else if exists(&pending(claim))? {
        Ok(ParkedStatus::ClaimPending)
    } else {
        Ok(ParkedStatus::Available)
    }
}

fn read_record_bytes(
    root: &Path,
    expected: RecoveryPin,
) -> Result<(Vec<u8>, PathBuf), RecoveryError> {
    directory(root)?;
    let (path, claim) = names(root, expected)?;
    if !fs::symlink_metadata(&path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected regular parked handover file",
        )
        .into());
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_PARKED_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_PARKED_BYTES {
        return Err(RecoveryError::InvalidFormat);
    }
    Ok((bytes, claim))
}

fn read_record(root: &Path, expected: RecoveryPin) -> Result<(Vec<u8>, PathBuf), RecoveryError> {
    let (bytes, claim) = read_record_bytes(root, expected)?;
    Ok((decode(&bytes, expected)?, claim))
}

/// A decision supplied only by a trusted caller after independent approval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryDecision {
    Commit,
    Abort,
}

/// Claimed but still quiesced; exposes no other activation choice.
/// This is not an authentication credential: the caller must verify the approval.
pub struct ExactRecovery {
    owner: LocalAuthority,
    ticket: HandoverTicket,
    decision: RecoveryDecision,
}

impl ExactRecovery {
    pub fn status(&self) -> AuthorityStatus {
        self.owner.status()
    }
    pub fn finish(mut self) -> Result<(LocalAuthority, AuthorityTicket), AuthorityError> {
        let active = match self.decision {
            RecoveryDecision::Commit => self.owner.commit(&self.ticket)?,
            RecoveryDecision::Abort => self.owner.abort(&self.ticket)?,
        };
        Ok((self.owner, active))
    }
}

/// Inspect only the explicitly pinned path. A consumed record remains readable
/// for review, but never authorizes another local recovery in this directory.
pub fn inspect_parked(root: &Path, expected: RecoveryPin) -> Result<ParkedStatus, RecoveryError> {
    let (_, claim) = read_record(root, expected)?;
    claim_status(&claim)
}

impl LocalAuthority {
    fn parked_checkpoint(&self, ticket: &HandoverTicket) -> Result<&[u8], RecoveryError> {
        if !Arc::ptr_eq(&self.scope, &ticket.scope) {
            return Err(RecoveryError::Authority(AuthorityError::ForeignTicket));
        }
        let Phase::Quiesced {
            identity,
            checkpoint,
        } = &self.phase
        else {
            return Err(RecoveryError::Authority(AuthorityError::NotQuiesced));
        };
        if *identity != ticket.identity {
            return Err(RecoveryError::Authority(AuthorityError::StaleTicket));
        }
        Ok(checkpoint)
    }

    /// Read-only operator pin; retain it outside the parked record before calling park.
    pub fn recovery_pin(&self, ticket: &HandoverTicket) -> Result<RecoveryPin, RecoveryError> {
        pin_from_checkpoint(ticket.identity, self.parked_checkpoint(ticket)?)
    }

    /// Irreversibly close the original local coordinator before the publication
    /// attempt. Even an ambiguous I/O error cannot allow it to commit/abort later.
    /// No mutation on preflight failure; after beginning publication, fail closed.
    pub fn park(
        &mut self,
        ticket: &HandoverTicket,
        root: &Path,
    ) -> Result<RecoveryPin, RecoveryError> {
        self.park_with(ticket, root, publish_bytes)
    }

    fn park_with(
        &mut self,
        ticket: &HandoverTicket,
        root: &Path,
        publish: impl FnOnce(&Path, &[u8]) -> Result<(), StoreError>,
    ) -> Result<RecoveryPin, RecoveryError> {
        let pin = self.recovery_pin(ticket)?;
        directory(root)?;
        let (path, claim) = names(root, pin)?;
        match claim_status(&claim)? {
            ParkedStatus::Claimed => return Err(RecoveryError::AlreadyClaimed),
            ParkedStatus::ClaimPending => return Err(RecoveryError::ClaimPending),
            ParkedStatus::Available => (),
        }
        if exists(&path)? {
            return Err(RecoveryError::AlreadyPublished);
        }
        if exists(&pending(&path))? {
            return Err(RecoveryError::PublicationPending);
        }
        let record = encode(pin, self.parked_checkpoint(ticket)?)?;
        self.phase = Phase::Closed;
        publish(&path, &record).map_err(RecoveryError::Store)?;
        Ok(pin)
    }

    /// Recover only a verified quiesced capture and issue a fresh scoped handover
    /// ticket after exclusive local claim publication. Never start a Host here.
    /// A later crash cannot retry the same claim; operator recovery is explicit.
    pub fn recover_parked(
        root: &Path,
        expected: RecoveryPin,
    ) -> Result<(Self, HandoverTicket), RecoveryError> {
        let (checkpoint, claim) = read_record(root, expected)?;
        Self::claim_recovered(expected, checkpoint, &claim)
    }

    /// Bind the native claim to the exact separately verified bytes, not a
    /// second pathname read by the external verifier. Native semantics still
    /// validate the identical capture; mismatches do not claim or activate.
    /// Cryptographic verification is the trusted caller's responsibility.
    pub fn recover_parked_exact(
        root: &Path,
        expected: RecoveryPin,
        approved_record: &[u8],
        decision: RecoveryDecision,
    ) -> Result<ExactRecovery, RecoveryError> {
        if !(HEADER + 32..=MAX_PARKED_BYTES).contains(&approved_record.len()) {
            return Err(RecoveryError::InvalidFormat);
        }
        let (bytes, claim) = read_record_bytes(root, expected)?;
        if bytes != approved_record {
            return Err(RecoveryError::ExactRecordMismatch);
        }
        let checkpoint = decode(&bytes, expected)?;
        let (owner, ticket) = Self::claim_recovered(expected, checkpoint, &claim)?;
        Ok(ExactRecovery {
            owner,
            ticket,
            decision,
        })
    }

    fn claim_recovered(
        expected: RecoveryPin,
        checkpoint: Vec<u8>,
        claim: &Path,
    ) -> Result<(Self, HandoverTicket), RecoveryError> {
        match claim_status(claim)? {
            ParkedStatus::Claimed => return Err(RecoveryError::AlreadyClaimed),
            ParkedStatus::ClaimPending => return Err(RecoveryError::ClaimPending),
            ParkedStatus::Available => (),
        }
        // Store a fixed marker, never overwrite or delete it. The publication
        // primitive also rejects a pending sibling or a concurrent claimant.
        publish_bytes(claim, b"FLARE-LOCAL-HANDOVER-CLAIM/1\n").map_err(RecoveryError::Store)?;
        let scope = Arc::new(());
        let identity = expected.handover;
        let ticket = HandoverTicket {
            scope: Arc::clone(&scope),
            identity,
        };
        Ok((
            Self {
                scope,
                world: identity.source.world,
                last_epoch: identity.next_epoch,
                phase: Phase::Quiesced {
                    identity,
                    checkpoint,
                },
            },
            ticket,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flare_core::World;

    #[test]
    fn parked_envelope_rejects_any_truncation_bad_identity_length_and_corruption() {
        let h = HandoverIdentity {
            source: AuthorityIdentity {
                world: 1,
                instance: 2,
                epoch: 5,
            },
            destination: 3,
            next_epoch: 6,
            captured_tick: 0,
        };
        let checkpoint = World::default().capture_checkpoint();
        let pin = pin_from_checkpoint(h, &checkpoint).unwrap();
        let bytes = encode(pin, &checkpoint).unwrap();
        assert_eq!(decode(&bytes, pin).unwrap(), checkpoint);
        for length in 0..bytes.len() {
            assert!(decode(&bytes[..length], pin).is_err());
        }
        for offset in [0, 8, 16, 24, 32, 40, 48, 56, 60, bytes.len() - 1] {
            let mut changed = bytes.clone();
            changed[offset] ^= 1;
            assert!(decode(&changed, pin).is_err(), "offset {offset}");
        }
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(decode(&trailing, pin).is_err());
        assert!(decode(&vec![0; MAX_PARKED_BYTES + 1], pin).is_err());
    }

    #[test]
    fn ambiguous_publication_failure_never_reactivates_original_owner() {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        for after_link in [false, true] {
            let root = std::env::temp_dir().join(format!(
                "flare-park-fault-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            let (mut owner, source) = LocalAuthority::new(1, 2).unwrap();
            let transfer = owner.prepare(&source, 3).unwrap();
            let pin = owner.recovery_pin(&transfer).unwrap();
            let result = owner.park_with(&transfer, &root, |path, bytes| {
                if after_link {
                    publish_bytes(path, bytes)?;
                }
                Err(io::Error::other("injected publication uncertainty").into())
            });
            assert!(matches!(result, Err(RecoveryError::Store(_))));
            assert!(matches!(
                owner.commit(&transfer),
                Err(AuthorityError::NotQuiesced)
            ));
            assert!(matches!(
                owner.abort(&transfer),
                Err(AuthorityError::NotQuiesced)
            ));
            assert_eq!(owner.tick(&source), Err(AuthorityError::NotActive));
            if after_link {
                let (mut recovered, ticket) = LocalAuthority::recover_parked(&root, pin).unwrap();
                assert_eq!(recovered.commit(&ticket).unwrap().identity().instance, 3);
            } else {
                assert!(LocalAuthority::recover_parked(&root, pin).is_err());
            }
            fs::remove_dir_all(&root).unwrap();
        }
    }
}
