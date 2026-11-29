//! Bounded self-contained offline correction evidence. No live authority.
use super::{
    publish_bytes, publish_correction, read_validated_revision, CorrectionStoreError, StoreError,
};
use flare_core::{
    CheckpointCapture, CheckpointError, CorrectionError, CorrectionPlan, EntityId,
    MAX_CHECKPOINT_BYTES, MAX_CORRECTION_ENTITIES,
};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

const MAGIC: &[u8; 8] = b"FLCOR001";
const HEADER: usize = 24;
const MIN_CHECKPOINT_BYTES: usize = 32;
pub const MAX_CORRECTION_BUNDLE_BYTES: usize =
    HEADER + 8 * MAX_CORRECTION_ENTITIES + 3 * MAX_CHECKPOINT_BYTES;

#[derive(Debug)]
pub enum BundleError {
    Store(StoreError),
    Correction(CorrectionError),
    InvalidCheckpoint(CheckpointError),
    InvalidName,
    InvalidFormat,
    InvalidSelection,
    CandidateMismatch,
    Extraction(CorrectionStoreError),
}

/// Exact embedded historical/current inputs and immutable replayed candidate.
/// The artifact establishes internal consistency, not authentication or lineage.
#[derive(Debug)]
pub struct CorrectionBundle {
    historical: Vec<u8>,
    current: Vec<u8>,
    plan: CorrectionPlan,
}

impl CorrectionBundle {
    pub fn from_sources(
        current: Vec<u8>,
        historical: Vec<u8>,
        selected: &[EntityId],
    ) -> Result<Self, BundleError> {
        let current_capture =
            CheckpointCapture::decode(&current).map_err(BundleError::InvalidCheckpoint)?;
        let historical_capture =
            CheckpointCapture::decode(&historical).map_err(BundleError::InvalidCheckpoint)?;
        Self::from_validated(
            current,
            historical,
            &current_capture,
            &historical_capture,
            selected,
        )
    }

    fn from_validated(
        current: Vec<u8>,
        historical: Vec<u8>,
        current_capture: &CheckpointCapture,
        historical_capture: &CheckpointCapture,
        selected: &[EntityId],
    ) -> Result<Self, BundleError> {
        let plan = current_capture
            .prepare_spatial_correction(historical_capture, selected)
            .map_err(BundleError::Correction)?;
        Ok(Self {
            historical,
            current,
            plan,
        })
    }

    pub fn plan(&self) -> &CorrectionPlan {
        &self.plan
    }
    pub fn current_bytes(&self) -> &[u8] {
        &self.current
    }
    pub fn historical_bytes(&self) -> &[u8] {
        &self.historical
    }

    /// Canonical v1 envelope: magic, count and three lengths (u32 LE),
    /// sorted selected IDs (u64 LE), historical/current/candidate FLW bodies.
    pub fn encode(&self) -> Vec<u8> {
        let candidate = self.plan.candidate().encode();
        let changes = &self.plan.receipt().changes;
        let mut bytes = Vec::with_capacity(
            HEADER
                + 8 * changes.len()
                + self.historical.len()
                + self.current.len()
                + candidate.len(),
        );
        bytes.extend(MAGIC);
        for n in [
            changes.len(),
            self.historical.len(),
            self.current.len(),
            candidate.len(),
        ] {
            bytes.extend((n as u32).to_le_bytes());
        }
        for change in changes {
            bytes.extend(change.before.entity.id.0.to_le_bytes());
        }
        bytes.extend(&self.historical);
        bytes.extend(&self.current);
        bytes.extend(candidate);
        bytes
    }

    /// Recompute the entire candidate from exact embedded sources and selected
    /// IDs. A matching valid candidate is required byte-for-byte, not just CRC.
    pub fn decode(bytes: &[u8]) -> Result<Self, BundleError> {
        if !(HEADER..=MAX_CORRECTION_BUNDLE_BYTES).contains(&bytes.len()) || &bytes[..8] != MAGIC {
            return Err(BundleError::InvalidFormat);
        }
        let read_u32 =
            |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
        let count = read_u32(8);
        let historical_len = read_u32(12);
        let current_len = read_u32(16);
        let candidate_len = read_u32(20);
        if !(1..=MAX_CORRECTION_ENTITIES).contains(&count) {
            return Err(BundleError::InvalidSelection);
        }
        if [historical_len, current_len, candidate_len]
            .iter()
            .any(|n| !(MIN_CHECKPOINT_BYTES..=MAX_CHECKPOINT_BYTES).contains(n))
        {
            return Err(BundleError::InvalidFormat);
        }
        let ids_end = HEADER + 8 * count;
        let historical_end = ids_end + historical_len;
        let current_end = historical_end + current_len;
        if current_end + candidate_len != bytes.len() {
            return Err(BundleError::InvalidFormat);
        }
        let mut selected = Vec::with_capacity(count);
        for raw in bytes[HEADER..ids_end].chunks_exact(8) {
            let id = EntityId(u64::from_le_bytes(raw.try_into().unwrap()));
            if id.0 == 0 || selected.last().is_some_and(|previous| *previous >= id) {
                return Err(BundleError::InvalidSelection);
            }
            selected.push(id);
        }
        let bundle = Self::from_sources(
            bytes[historical_end..current_end].to_vec(),
            bytes[ids_end..historical_end].to_vec(),
            &selected,
        )?;
        if bundle.plan.candidate().encode() != bytes[current_end..] {
            return Err(BundleError::CandidateMismatch);
        }
        Ok(bundle)
    }
}

pub fn prepare_bundle(
    current: &Path,
    historical: &Path,
    selected: &[EntityId],
) -> Result<CorrectionBundle, BundleError> {
    let (current, current_capture) =
        read_validated_revision(current).map_err(BundleError::Store)?;
    let (historical, historical_capture) =
        read_validated_revision(historical).map_err(BundleError::Store)?;
    CorrectionBundle::from_validated(
        current,
        historical,
        &current_capture,
        &historical_capture,
        selected,
    )
}

fn validate_name(path: &Path) -> Result<(), BundleError> {
    if path.extension().is_none_or(|ext| ext != "flc") {
        return Err(BundleError::InvalidName);
    }
    Ok(())
}

/// Single no-replace publication contains both sources and the candidate.
pub fn publish_bundle(path: &Path, bundle: &CorrectionBundle) -> Result<usize, BundleError> {
    validate_name(path)?;
    let bytes = bundle.encode();
    publish_bytes(path, &bytes).map_err(BundleError::Store)?;
    Ok(bytes.len())
}

pub fn read_bundle(path: &Path) -> Result<CorrectionBundle, BundleError> {
    validate_name(path)?;
    if !fs::symlink_metadata(path)
        .map_err(|e| BundleError::Store(e.into()))?
        .is_file()
    {
        return Err(BundleError::Store(StoreError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "correction bundle must be a regular file",
        ))));
    }
    let file = File::open(path).map_err(|e| BundleError::Store(e.into()))?;
    let mut bytes = Vec::new();
    file.take(MAX_CORRECTION_BUNDLE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| BundleError::Store(e.into()))?;
    CorrectionBundle::decode(&bytes)
}

/// Only a fully replay-verified bundle can yield a new explicit FLW candidate.
pub fn extract_bundle(path: &Path, bundle: &CorrectionBundle) -> Result<usize, BundleError> {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("flc"))
    {
        return Err(BundleError::InvalidName);
    }
    publish_correction(path, bundle.plan()).map_err(BundleError::Extraction)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flare_core::{
        AccountId, CharacterId, ConnectionId, EntityKind, Input, OwnedInput, Vec3, World,
    };

    fn fixture() -> (Vec<u8>, Vec<u8>, [EntityId; 2]) {
        let mut world = World::default();
        let a = world
            .spawn_dynamic(EntityKind::Npc, 0, Vec3::default())
            .unwrap();
        let b = world
            .spawn_dynamic(EntityKind::Vehicle, 0, Vec3::default())
            .unwrap();
        world.spawn_object(0, Vec3::default()).unwrap();
        let historical = world.capture_checkpoint();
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
        (world.capture_checkpoint(), historical, [a, b])
    }

    #[test]
    fn canonical_roundtrip_replays_exact_sources_and_candidate() {
        let (current, historical, [a, b]) = fixture();
        let bundle =
            CorrectionBundle::from_sources(current.clone(), historical.clone(), &[b, a]).unwrap();
        let bytes = bundle.encode();
        let decoded = CorrectionBundle::decode(&bytes).unwrap();
        assert_eq!(decoded.encode(), bytes);
        assert_eq!(decoded.current_bytes(), current);
        assert_eq!(decoded.historical_bytes(), historical);
        assert_eq!(
            decoded.plan().receipt().changes,
            bundle.plan().receipt().changes
        );
        assert_eq!(
            decoded
                .plan()
                .receipt()
                .changes
                .iter()
                .map(|c| c.before.entity.id)
                .collect::<Vec<_>>(),
            [a, b]
        );
        let diff = CheckpointCapture::decode(&current)
            .unwrap()
            .compare(decoded.plan().candidate());
        assert_eq!(
            (diff.added, diff.removed, diff.modified, diff.unchanged),
            (0, 0, 2, 1)
        );
        let restored = World::restore_checkpoint(&decoded.plan().candidate().encode()).unwrap();
        assert_eq!(restored.entities()[&a].position, Vec3::default());
        assert_eq!(restored.ownership(a).unwrap().owner, None);
    }

    #[test]
    fn malformed_envelope_and_noncanonical_ids_are_rejected() {
        let (current, historical, ids) = fixture();
        let bytes = CorrectionBundle::from_sources(current, historical, &ids)
            .unwrap()
            .encode();
        for end in 0..bytes.len() {
            assert!(
                CorrectionBundle::decode(&bytes[..end]).is_err(),
                "truncated at {end}"
            );
        }
        let mut modified = bytes.clone();
        modified.push(0);
        assert!(CorrectionBundle::decode(&modified).is_err());
        let mut modified = bytes.clone();
        modified[7] = b'2';
        assert!(matches!(
            CorrectionBundle::decode(&modified),
            Err(BundleError::InvalidFormat)
        ));
        for (offset, value) in [(8, 0), (8, 129), (12, 0), (16, u32::MAX), (20, 31)] {
            let mut modified = bytes.clone();
            modified[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            assert!(CorrectionBundle::decode(&modified).is_err());
        }
        let mut modified = bytes.clone();
        modified[HEADER..HEADER + 8].copy_from_slice(&ids[1].0.to_le_bytes());
        assert!(matches!(
            CorrectionBundle::decode(&modified),
            Err(BundleError::InvalidSelection)
        ));
        let mut modified = bytes.clone();
        modified[HEADER..HEADER + 8].copy_from_slice(&ids[1].0.to_le_bytes());
        modified[HEADER + 8..HEADER + 16].copy_from_slice(&ids[0].0.to_le_bytes());
        assert!(matches!(
            CorrectionBundle::decode(&modified),
            Err(BundleError::InvalidSelection)
        ));
        assert!(CorrectionBundle::decode(&vec![0; MAX_CORRECTION_BUNDLE_BYTES + 1]).is_err());
    }

    #[test]
    fn corrupted_sources_and_valid_but_wrong_candidate_are_rejected() {
        let (current, historical, ids) = fixture();
        let bytes = CorrectionBundle::from_sources(current.clone(), historical.clone(), &ids)
            .unwrap()
            .encode();
        let source_start = HEADER + ids.len() * 8;
        for index in [source_start + 30, source_start + historical.len() + 30] {
            let mut modified = bytes.clone();
            modified[index] ^= 1;
            assert!(matches!(
                CorrectionBundle::decode(&modified),
                Err(BundleError::InvalidCheckpoint(CheckpointError::Checksum))
            ));
        }
        // Current is itself a completely valid FLW body, with identical size.
        // It is not the correction candidate and must fail the replay check.
        let mut modified = bytes.clone();
        let candidate_start = source_start + historical.len() + current.len();
        assert_eq!(modified.len() - candidate_start, current.len());
        modified[candidate_start..].copy_from_slice(&current);
        assert!(matches!(
            CorrectionBundle::decode(&modified),
            Err(BundleError::CandidateMismatch)
        ));
    }
}
