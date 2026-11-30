//! Explicit trusted local combined world/character checkpoint operations.
use crate::{
    checkpoint::{publish_bytes, StoreError},
    Host, HostError, LocalClient,
};
use flare_core::{
    AccountId, CharacterId, CharacterRecord, ConnectionId, PopulationCheckpoint, PopulationError,
    SessionId, WorldError, MAX_PLAYERS, MAX_POPULATION_BYTES,
};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

pub(crate) struct SavedPopulation {
    scope: u64,
    unclaimed: Vec<CharacterRecord>,
}

impl SavedPopulation {
    pub(crate) fn conflicts(&self, account: AccountId, character: CharacterId) -> bool {
        self.unclaimed
            .iter()
            .any(|record| record.account == account || record.character == character)
    }
}

impl Host {
    /// Enable bounded local character retention before any admission. No
    /// file I/O, authentication or general account store is introduced.
    pub fn with_population_scope(mut self, scope: u64) -> Result<Self, HostError> {
        if self.stopped
            || scope == 0
            || self.saved_population.is_some()
            || !self.peers.is_empty()
            || !self.suspended.is_empty()
        {
            return Err(HostError::InvalidPopulationScope);
        }
        self.saved_population = Some(SavedPopulation {
            scope,
            unclaimed: Vec::new(),
        });
        Ok(self)
    }

    /// Used by the single writer only, after revoking the local endpoint.
    /// Transfer an existing reserved active slot to an offline record; the
    /// total capacity is unchanged. Never copy unapplied commands.
    pub(super) fn finalize_population_session(&mut self, id: SessionId) -> Result<(), WorldError> {
        let record = if self.saved_population.is_some() {
            let session = self.world.session(id).ok_or(WorldError::UnknownSession)?;
            let entity = self
                .world
                .entities()
                .get(&session.entity)
                .expect("session owns entity");
            Some(CharacterRecord {
                account: session.account,
                character: session.character,
                dimension: entity.dimension,
                position: entity.position,
            })
        } else {
            None
        };
        self.world.leave(id)?;
        if let Some(record) = record {
            let saved = self.saved_population.as_mut().expect("retained scope");
            assert!(saved.unclaimed.len() < MAX_PLAYERS);
            assert!(!saved.conflicts(record.account, record.character));
            saved.unclaimed.push(record);
        }
        Ok(())
    }

    /// A fresh host only. Old endpoints, input sequences, sessions and leases
    /// are not resurrected. The independent scope is a trusted local label.
    pub fn from_population_checkpoint(
        bytes: &[u8],
        expected_scope: u64,
    ) -> Result<Self, PopulationError> {
        let capture = PopulationCheckpoint::decode(bytes, expected_scope)?;
        let mut host =
            Self::from_checkpoint(capture.world_bytes()).map_err(PopulationError::World)?;
        host.saved_population = Some(SavedPopulation {
            scope: capture.scope(),
            unclaimed: capture.characters().to_vec(),
        });
        Ok(host)
    }

    pub fn unclaimed_character_count(&self) -> usize {
        self.saved_population
            .as_ref()
            .map_or(0, |saved| saved.unclaimed.len())
    }

    /// Capture on an explicit boundary. In scoped hosts, disconnected and
    /// shutdown-retained positions join the active and unclaimed records.
    pub fn capture_population_checkpoint(
        &self,
        scope: u64,
    ) -> Result<PopulationCheckpoint, PopulationError> {
        let records = match &self.saved_population {
            Some(saved) if saved.scope == scope => saved.unclaimed.as_slice(),
            Some(_) => return Err(PopulationError::Scope),
            None => &[],
        };
        self.world.capture_population_checkpoint(scope, records)
    }

    /// Trusted local admission for a matching saved account/character pair.
    /// The caller supplies the fresh connection; saved position/dimension come
    /// only from the validated checkpoint. Consume after a successful join.
    pub fn admit_saved_fixture(
        &mut self,
        account: AccountId,
        connection: ConnectionId,
        character: CharacterId,
    ) -> Result<LocalClient, HostError> {
        if self.stopped {
            return Err(HostError::Stopped);
        }
        let saved = self
            .saved_population
            .as_mut()
            .ok_or(HostError::SavedCharacterNotFound)?;
        let index = saved
            .unclaimed
            .iter()
            .position(|record| record.account == account && record.character == character)
            .ok_or(HostError::SavedCharacterNotFound)?;
        let record = saved.unclaimed[index];
        let session = self.world.join(
            account,
            connection,
            character,
            record.dimension,
            record.position,
        )?;
        saved.unclaimed.remove(index);
        Ok(self.attach(session))
    }
}

#[derive(Debug)]
pub enum PopulationStoreError {
    Io(io::Error),
    Invalid(PopulationError),
    Store(StoreError),
}

fn check_name(path: &Path) -> Result<(), PopulationStoreError> {
    if path.extension().is_none_or(|ext| ext != "flwc") {
        return Err(PopulationStoreError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "population checkpoint requires .flwc extension",
        )));
    }
    Ok(())
}

/// Explicit manual file only; do not add these envelopes to the FLW catalog.
pub fn read_population_checkpoint(
    path: &Path,
    scope: u64,
) -> Result<Vec<u8>, PopulationStoreError> {
    check_name(path)?;
    if !fs::symlink_metadata(path)
        .map_err(PopulationStoreError::Io)?
        .is_file()
    {
        return Err(PopulationStoreError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "population checkpoint must be a regular file",
        )));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(PopulationStoreError::Io)?
        .take(MAX_POPULATION_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(PopulationStoreError::Io)?;
    PopulationCheckpoint::decode(&bytes, scope).map_err(PopulationStoreError::Invalid)?;
    Ok(bytes)
}

/// Validate the whole envelope before exclusive same-directory publication.
/// No blocking I/O may occur on a tick path; caller owns this manual boundary.
pub fn write_population_checkpoint(
    path: &Path,
    capture: &PopulationCheckpoint,
) -> Result<usize, PopulationStoreError> {
    check_name(path)?;
    let bytes = capture.encode();
    PopulationCheckpoint::decode(&bytes, capture.scope()).map_err(PopulationStoreError::Invalid)?;
    publish_bytes(path, &bytes).map_err(PopulationStoreError::Store)?;
    Ok(bytes.len())
}
