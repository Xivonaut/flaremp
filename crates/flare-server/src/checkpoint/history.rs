//! Bounded ordered offline correction history. Byte continuity is not authentication.
use super::{
    canonical_tick,
    correction::{BundleError, CorrectionBundle, MAX_CORRECTION_BUNDLE_BYTES},
    publish_bytes, write_revision, StoreError,
};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

const MAGIC: &[u8; 8] = b"FLHIS001";
const HEADER: usize = 12;
pub const MAX_HISTORY_REVISIONS: usize = 16;
pub const MAX_HISTORY_BYTES: usize =
    HEADER + MAX_HISTORY_REVISIONS * (4 + MAX_CORRECTION_BUNDLE_BYTES);

#[derive(Debug)]
pub enum HistoryError {
    Store(StoreError),
    Bundle { revision: usize, error: BundleError },
    InvalidName,
    InvalidFormat,
    Limit,
    Discontinuity { revision: usize },
    InvalidRevision,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RevisionSummary {
    pub revision: usize,
    pub parent: usize,
    pub current_tick: u64,
    pub historical_tick: u64,
    pub high_water: u64,
    pub corrected: usize,
}

/// A local sequence: revision 0 is the first exact current capture; revision
/// n is the candidate of bundle n. Tick and ordinal are separate identities.
/// Retain at most 16 bounded bundle bodies, plus the root and latest capture.
#[derive(Debug)]
pub struct CorrectionHistory {
    root: Vec<u8>,
    latest: Vec<u8>,
    bundles: Vec<Vec<u8>>,
    summaries: Vec<RevisionSummary>,
}

impl CorrectionHistory {
    pub fn start(first: &CorrectionBundle) -> Self {
        let root = first.current_bytes().to_vec();
        let mut result = Self {
            latest: root.clone(),
            root,
            bundles: Vec::new(),
            summaries: Vec::new(),
        };
        // The first current bytes are the root by construction.
        result
            .append(first)
            .expect("first validated bundle matches root");
        result
    }

    pub fn summaries(&self) -> &[RevisionSummary] {
        &self.summaries
    }

    /// Fail without modifying history if the next current bytes do not exactly
    /// equal the prior candidate, or the local revision cap is exhausted.
    pub fn append(&mut self, next: &CorrectionBundle) -> Result<(), HistoryError> {
        if self.bundles.len() == MAX_HISTORY_REVISIONS {
            return Err(HistoryError::Limit);
        }
        let revision = self.bundles.len() + 1;
        if next.current_bytes() != self.latest {
            return Err(HistoryError::Discontinuity { revision });
        }
        let receipt = next.plan().receipt();
        let latest = next.plan().candidate().encode();
        let bytes = next.encode();
        self.summaries.push(RevisionSummary {
            revision,
            parent: revision - 1,
            current_tick: receipt.current_tick,
            historical_tick: receipt.historical_tick,
            high_water: receipt.current_high_water,
            corrected: receipt.changes.len(),
        });
        self.bundles.push(bytes);
        self.latest = latest;
        Ok(())
    }

    /// Explicit revision selection. Reopening a history verifies the entire
    /// sequence before any revision is exposed. Never changes a live world.
    pub fn checkpoint_at(&self, revision: usize) -> Result<Vec<u8>, HistoryError> {
        if revision == 0 {
            return Ok(self.root.clone());
        }
        if revision == self.bundles.len() {
            return Ok(self.latest.clone());
        }
        let bytes = self
            .bundles
            .get(revision - 1)
            .ok_or(HistoryError::InvalidRevision)?;
        let bundle = CorrectionBundle::decode(bytes)
            .map_err(|error| HistoryError::Bundle { revision, error })?;
        Ok(bundle.plan().candidate().encode())
    }

    /// Header magic + u32 count, followed by length-prefixed canonical FLC
    /// bodies. Local ordinals derive solely from the retained order.
    pub fn encode(&self) -> Vec<u8> {
        let size = HEADER + self.bundles.iter().map(|b| 4 + b.len()).sum::<usize>();
        let mut bytes = Vec::with_capacity(size);
        bytes.extend(MAGIC);
        bytes.extend((self.bundles.len() as u32).to_le_bytes());
        for bundle in &self.bundles {
            bytes.extend((bundle.len() as u32).to_le_bytes());
            bytes.extend(bundle);
        }
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, HistoryError> {
        if !(HEADER..=MAX_HISTORY_BYTES).contains(&bytes.len()) || &bytes[..8] != MAGIC {
            return Err(HistoryError::InvalidFormat);
        }
        let count = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        if !(1..=MAX_HISTORY_REVISIONS).contains(&count) {
            return Err(HistoryError::Limit);
        }
        let mut cursor = HEADER;
        let mut result = None;
        for revision in 1..=count {
            let prefix = bytes
                .get(cursor..cursor + 4)
                .ok_or(HistoryError::InvalidFormat)?;
            let len = u32::from_le_bytes(prefix.try_into().unwrap()) as usize;
            cursor += 4;
            if len == 0 || len > MAX_CORRECTION_BUNDLE_BYTES {
                return Err(HistoryError::InvalidFormat);
            }
            let body = bytes
                .get(cursor..cursor + len)
                .ok_or(HistoryError::InvalidFormat)?;
            cursor += len;
            let bundle = CorrectionBundle::decode(body)
                .map_err(|error| HistoryError::Bundle { revision, error })?;
            match result.as_mut() {
                Some(history) => CorrectionHistory::append(history, &bundle)?,
                None => result = Some(Self::start(&bundle)),
            }
        }
        if cursor != bytes.len() {
            return Err(HistoryError::InvalidFormat);
        }
        Ok(result.expect("nonempty validated sequence"))
    }
}

fn validate_name(path: &Path) -> Result<(), HistoryError> {
    if path.extension().is_none_or(|ext| ext != "flh") {
        Err(HistoryError::InvalidName)
    } else {
        Ok(())
    }
}

pub fn read_history(path: &Path) -> Result<CorrectionHistory, HistoryError> {
    validate_name(path)?;
    if !fs::symlink_metadata(path)
        .map_err(|e| HistoryError::Store(e.into()))?
        .is_file()
    {
        return Err(HistoryError::Store(StoreError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "correction history must be a regular file",
        ))));
    }
    let file = File::open(path).map_err(|e| HistoryError::Store(e.into()))?;
    let mut bytes = Vec::new();
    file.take(MAX_HISTORY_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| HistoryError::Store(e.into()))?;
    CorrectionHistory::decode(&bytes)
}

/// Publish a new immutable history artifact, never modify an older chain.
pub fn publish_history(path: &Path, history: &CorrectionHistory) -> Result<usize, HistoryError> {
    validate_name(path)?;
    let bytes = history.encode();
    publish_bytes(path, &bytes).map_err(HistoryError::Store)?;
    Ok(bytes.len())
}

/// A selected revision becomes a new explicit manual checkpoint only. The
/// current history remains intact, and no automatic rollback occurs.
pub fn extract_history(
    path: &Path,
    history: &CorrectionHistory,
    revision: usize,
) -> Result<usize, HistoryError> {
    if path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(canonical_tick)
        .is_some()
        || path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("flh") || ext.eq_ignore_ascii_case("flc"))
    {
        return Err(HistoryError::InvalidName);
    }
    let bytes = history.checkpoint_at(revision)?;
    write_revision(path, &bytes).map_err(HistoryError::Store)?;
    Ok(bytes.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flare_core::{
        AccountId, CharacterId, ConnectionId, EntityId, EntityKind, Input, OwnedInput, Vec3, World,
    };

    fn fixture() -> (Vec<u8>, Vec<u8>, Vec<u8>, [EntityId; 2]) {
        let mut world = World::default();
        let a = world
            .spawn_dynamic(EntityKind::Npc, 0, Vec3::default())
            .unwrap();
        let b = world
            .spawn_dynamic(EntityKind::Vehicle, 0, Vec3::default())
            .unwrap();
        world.spawn_object(0, Vec3::default()).unwrap();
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
        let mut middle = None;
        for seq in 1..=2 {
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
                                sequence: seq,
                                x: 1.0,
                                y: 0.0,
                            },
                        },
                    )
                    .unwrap();
            }
            world.step();
            if seq == 1 {
                middle = Some(world.capture_checkpoint());
            }
        }
        (world.capture_checkpoint(), middle.unwrap(), old, [a, b])
    }

    #[test]
    fn history_replays_exact_continuity_and_extracts_every_local_revision() {
        let (base, _middle, old, [a, b]) = fixture();
        let first = CorrectionBundle::from_sources(base.clone(), old.clone(), &[a]).unwrap();
        let first_candidate = first.plan().candidate().encode();
        let next =
            CorrectionBundle::from_sources(first_candidate.clone(), old.clone(), &[b]).unwrap();
        let tip = next.plan().candidate().encode();
        let mut history = CorrectionHistory::start(&first);
        let before = history.encode();
        let stale = CorrectionBundle::from_sources(base.clone(), old, &[b]).unwrap();
        assert!(matches!(
            history.append(&stale),
            Err(HistoryError::Discontinuity { revision: 2 })
        ));
        assert_eq!(history.encode(), before);
        history.append(&next).unwrap();
        let bytes = history.encode();
        let replay = CorrectionHistory::decode(&bytes).unwrap();
        assert_eq!(replay.encode(), bytes);
        assert_eq!(
            replay
                .summaries()
                .iter()
                .map(|r| (r.revision, r.parent, r.current_tick))
                .collect::<Vec<_>>(),
            [(1, 0, 2), (2, 1, 2)]
        );
        assert_eq!(replay.checkpoint_at(0).unwrap(), base);
        assert_eq!(replay.checkpoint_at(1).unwrap(), first_candidate);
        assert_eq!(replay.checkpoint_at(2).unwrap(), tip);
        assert!(matches!(
            replay.checkpoint_at(3),
            Err(HistoryError::InvalidRevision)
        ));
    }

    #[test]
    fn malformed_trailing_and_individually_valid_disconnected_bundles_fail_closed() {
        let (base, _middle, old, [a, b]) = fixture();
        let first = CorrectionBundle::from_sources(base.clone(), old.clone(), &[a]).unwrap();
        let stale = CorrectionBundle::from_sources(base, old, &[b]).unwrap();
        let history = CorrectionHistory::start(&first);
        let bytes = history.encode();
        for end in 0..bytes.len() {
            assert!(
                CorrectionHistory::decode(&bytes[..end]).is_err(),
                "truncated at {end}"
            );
        }
        let mut modified = bytes.clone();
        modified.push(0);
        assert!(CorrectionHistory::decode(&modified).is_err());
        let mut modified = bytes.clone();
        modified[7] = b'2';
        assert!(CorrectionHistory::decode(&modified).is_err());
        for count in [0u32, 17, u32::MAX] {
            let mut modified = bytes.clone();
            modified[8..12].copy_from_slice(&count.to_le_bytes());
            assert!(matches!(
                CorrectionHistory::decode(&modified),
                Err(HistoryError::Limit)
            ));
        }
        for len in [0u32, u32::MAX] {
            let mut modified = bytes.clone();
            modified[12..16].copy_from_slice(&len.to_le_bytes());
            assert!(CorrectionHistory::decode(&modified).is_err());
        }
        let mut modified = bytes.clone();
        *modified.last_mut().unwrap() ^= 1;
        assert!(matches!(
            CorrectionHistory::decode(&modified),
            Err(HistoryError::Bundle { revision: 1, .. })
        ));
        let mut modified = bytes;
        modified[8..12].copy_from_slice(&2u32.to_le_bytes());
        let extra = stale.encode();
        modified.extend((extra.len() as u32).to_le_bytes());
        modified.extend(extra);
        assert!(matches!(
            CorrectionHistory::decode(&modified),
            Err(HistoryError::Discontinuity { revision: 2 })
        ));
        assert!(CorrectionHistory::decode(&vec![0; MAX_HISTORY_BYTES + 1]).is_err());
    }

    #[test]
    fn sixteen_revision_limit_preserves_last_valid_history() {
        let (base, middle, old, [a, _]) = fixture();
        let first = CorrectionBundle::from_sources(base, old.clone(), &[a]).unwrap();
        let mut history = CorrectionHistory::start(&first);
        for ordinal in 2..=MAX_HISTORY_REVISIONS {
            let source = if ordinal % 2 == 0 { &middle } else { &old };
            let next = CorrectionBundle::from_sources(
                history.checkpoint_at(ordinal - 1).unwrap(),
                source.clone(),
                &[a],
            )
            .unwrap();
            history.append(&next).unwrap();
        }
        let before = history.encode();
        let next = CorrectionBundle::from_sources(
            history.checkpoint_at(MAX_HISTORY_REVISIONS).unwrap(),
            old,
            &[a],
        )
        .unwrap();
        assert!(matches!(history.append(&next), Err(HistoryError::Limit)));
        assert_eq!(history.encode(), before);
        assert_eq!(
            CorrectionHistory::decode(&before)
                .unwrap()
                .summaries()
                .len(),
            MAX_HISTORY_REVISIONS
        );
    }
}
