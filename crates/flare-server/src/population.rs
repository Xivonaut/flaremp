//! Explicit trusted local combined world/character checkpoint operations.
use crate::{
    checkpoint::{
        publish_bytes, CheckpointRunError, PeriodicReport, PeriodicWorker, StoreError,
        MAX_CATALOG_ENTRIES,
    },
    Host, HostError, LocalClient,
};
use flare_core::{
    population_byte_limit, AccountId, CharacterId, CharacterRecord, ConnectionId, PlayerCapacity,
    PopulationCapture, PopulationCheckpoint, PopulationError, SessionId, WorldError,
};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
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
            let capacity = self.player_capacity().get();
            let saved = self.saved_population.as_mut().expect("retained scope");
            assert!(saved.unclaimed.len() < capacity);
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
        Self::from_population_checkpoint_with_capacity(
            bytes,
            expected_scope,
            PlayerCapacity::default(),
        )
    }

    pub fn from_population_checkpoint_with_capacity(
        bytes: &[u8],
        expected_scope: u64,
        capacity: PlayerCapacity,
    ) -> Result<Self, PopulationError> {
        let capture = PopulationCheckpoint::decode_with_capacity(bytes, expected_scope, capacity)?;
        let mut host = Self::from_checkpoint_with_capacity(capture.world_bytes(), capacity)
            .map_err(PopulationError::World)?;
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

    pub fn population_scope(&self) -> Option<u64> {
        self.saved_population.as_ref().map(|saved| saved.scope)
    }

    /// Capture on an explicit boundary. In scoped hosts, disconnected and
    /// shutdown-retained positions join the active and unclaimed records.
    pub fn capture_population_checkpoint(
        &self,
        scope: u64,
    ) -> Result<PopulationCheckpoint, PopulationError> {
        self.population_capture(scope)?.into_checkpoint()
    }

    pub fn population_capture(&self, scope: u64) -> Result<PopulationCapture, PopulationError> {
        let records = match &self.saved_population {
            Some(saved) if saved.scope == scope => saved.unclaimed.as_slice(),
            Some(_) => return Err(PopulationError::Scope),
            None => &[],
        };
        self.world.population_capture(scope, records)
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
    read_population_checkpoint_with_capacity(path, scope, PlayerCapacity::default())
}

pub fn read_population_checkpoint_with_capacity(
    path: &Path,
    scope: u64,
    capacity: PlayerCapacity,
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
        .take(population_byte_limit(capacity) as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(PopulationStoreError::Io)?;
    PopulationCheckpoint::decode_with_capacity(&bytes, scope, capacity)
        .map_err(PopulationStoreError::Invalid)?;
    Ok(bytes)
}

/// Validate the whole envelope before exclusive same-directory publication.
/// No blocking I/O may occur on a tick path; caller owns this manual boundary.
pub fn write_population_checkpoint(
    path: &Path,
    capture: &PopulationCheckpoint,
) -> Result<usize, PopulationStoreError> {
    write_population_checkpoint_with_capacity(path, capture, PlayerCapacity::default())
}

pub fn write_population_checkpoint_with_capacity(
    path: &Path,
    capture: &PopulationCheckpoint,
    capacity: PlayerCapacity,
) -> Result<usize, PopulationStoreError> {
    check_name(path)?;
    let bytes = capture.encode();
    PopulationCheckpoint::decode_with_capacity(&bytes, capture.scope(), capacity)
        .map_err(PopulationStoreError::Invalid)?;
    publish_bytes(path, &bytes).map_err(PopulationStoreError::Store)?;
    Ok(bytes.len())
}

/// One outstanding combined capture, including its undrained completion.
/// Encoding/checksums/validation and file publication run on the worker.
pub struct PeriodicPopulationCheckpoints {
    scope: u64,
    capacity: PlayerCapacity,
    inner: PeriodicWorker<PopulationCapture>,
}

impl PeriodicPopulationCheckpoints {
    pub fn start(
        directory: PathBuf,
        scope: u64,
        interval: u64,
        limit: u64,
    ) -> Result<Self, CheckpointRunError> {
        Self::start_with_capacity(directory, scope, interval, limit, PlayerCapacity::default())
    }

    pub fn start_with_capacity(
        directory: PathBuf,
        scope: u64,
        interval: u64,
        limit: u64,
        capacity: PlayerCapacity,
    ) -> Result<Self, CheckpointRunError> {
        if scope == 0 || !fs::symlink_metadata(&directory).is_ok_and(|metadata| metadata.is_dir()) {
            return Err(CheckpointRunError::InvalidConfig);
        }
        let inner = PeriodicWorker::spawn_with(
            interval,
            limit,
            move |tick, capture: PopulationCapture| {
                let checkpoint = capture
                    .into_checkpoint()
                    .map_err(CheckpointRunError::PopulationCapture)?;
                let path = directory.join(format!("tick-{tick:020}.flwc"));
                write_population_checkpoint_with_capacity(&path, &checkpoint, capacity)
                    .map(|_| ())
                    .map_err(|error| CheckpointRunError::PopulationRevisionFailed { tick, error })
            },
        )?;
        Ok(Self {
            scope,
            capacity,
            inner,
        })
    }

    pub fn scope(&self) -> u64 {
        self.scope
    }

    pub(crate) fn after_tick(&mut self, host: &Host) -> Result<(), CheckpointRunError> {
        if host.population_scope() != Some(self.scope) || host.player_capacity() != self.capacity {
            return Err(CheckpointRunError::InvalidConfig);
        }
        self.inner.after_tick(host.world().tick(), || {
            host.population_capture(self.scope)
                .map_err(CheckpointRunError::PopulationCapture)
        })
    }

    /// Measure only the typed copy when the bounded worker actually requests
    /// one. Disk work and encoding still execute on the worker.
    pub(crate) fn after_tick_profiled(
        &mut self,
        host: &Host,
        copy: &mut crate::soak::Histogram,
    ) -> Result<(), CheckpointRunError> {
        if host.population_scope() != Some(self.scope) || host.player_capacity() != self.capacity {
            return Err(CheckpointRunError::InvalidConfig);
        }
        self.inner.after_tick(host.world().tick(), || {
            let start = std::time::Instant::now();
            let result = host
                .population_capture(self.scope)
                .map_err(CheckpointRunError::PopulationCapture);
            copy.record(start.elapsed());
            result
        })
    }

    pub fn finish(self) -> Result<PeriodicReport, CheckpointRunError> {
        self.inner.finish()
    }
}

#[derive(Debug)]
pub enum PopulationCatalogError {
    Io(io::Error),
    EntryLimit,
    NoPublishedRevision,
    Revision {
        tick: u64,
        error: PopulationStoreError,
    },
    TickMismatch {
        expected: u64,
        actual: u64,
    },
}

#[derive(Debug)]
pub struct LatestPopulationRevision {
    pub tick: u64,
    pub bytes: Vec<u8>,
    pub pending_count: usize,
    pub newest_pending_tick: Option<u64>,
}

fn population_tick(name: &str) -> Option<u64> {
    let decimal = name.strip_prefix("tick-")?.strip_suffix(".flwc")?;
    if decimal.len() != 20 || !decimal.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    decimal.parse().ok()
}

/// Explicit offline choice of newest published combined revision. Pending
/// names are counted but never opened; corrupt newest never falls back.
pub fn read_latest_population_checkpoint(
    directory: &Path,
    scope: u64,
) -> Result<LatestPopulationRevision, PopulationCatalogError> {
    read_latest_population_checkpoint_with_capacity(directory, scope, PlayerCapacity::default())
}

pub fn read_latest_population_checkpoint_with_capacity(
    directory: &Path,
    scope: u64,
    capacity: PlayerCapacity,
) -> Result<LatestPopulationRevision, PopulationCatalogError> {
    if !fs::symlink_metadata(directory)
        .map_err(PopulationCatalogError::Io)?
        .is_dir()
    {
        return Err(PopulationCatalogError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "population catalog must be a directory",
        )));
    }
    let mut newest = None;
    let mut pending_count = 0;
    let mut newest_pending_tick = None;
    for (index, entry) in fs::read_dir(directory)
        .map_err(PopulationCatalogError::Io)?
        .enumerate()
    {
        if index == MAX_CATALOG_ENTRIES {
            return Err(PopulationCatalogError::EntryLimit);
        }
        let name = entry.map_err(PopulationCatalogError::Io)?.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if let Some(tick) = population_tick(name) {
            newest = newest.max(Some(tick));
        } else if let Some(tick) = name.strip_suffix(".pending").and_then(population_tick) {
            pending_count += 1;
            newest_pending_tick = newest_pending_tick.max(Some(tick));
        }
    }
    let tick = newest.ok_or(PopulationCatalogError::NoPublishedRevision)?;
    let path = directory.join(format!("tick-{tick:020}.flwc"));
    let bytes = read_population_checkpoint_with_capacity(&path, scope, capacity)
        .map_err(|error| PopulationCatalogError::Revision { tick, error })?;
    let capture =
        PopulationCheckpoint::decode_with_capacity(&bytes, scope, capacity).map_err(|error| {
            PopulationCatalogError::Revision {
                tick,
                error: PopulationStoreError::Invalid(error),
            }
        })?;
    if tick != capture.tick() {
        return Err(PopulationCatalogError::TickMismatch {
            expected: tick,
            actual: capture.tick(),
        });
    }
    Ok(LatestPopulationRevision {
        tick,
        bytes,
        pending_count,
        newest_pending_tick,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Command;
    use flare_core::{Input, Vec3};
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn stalled_population_worker_keeps_exact_original_boundary_and_skips_busy() {
        let (started, waiting) = mpsc::sync_channel(1);
        let (release, blocked) = mpsc::sync_channel(1);
        let (saved, received) = mpsc::sync_channel(1);
        let inner = PeriodicWorker::spawn_with(1, 120, move |tick, capture: PopulationCapture| {
            started.send(tick).unwrap();
            blocked.recv_timeout(Duration::from_secs(5)).unwrap();
            saved
                .send(capture.into_checkpoint().unwrap().encode())
                .unwrap();
            Ok(())
        })
        .unwrap();
        let mut worker = PeriodicPopulationCheckpoints {
            scope: 7,
            capacity: PlayerCapacity::default(),
            inner,
        };
        let mut host = Host::default().with_population_scope(7).unwrap();
        let player = host
            .admit_fixture(
                AccountId(1),
                ConnectionId(1),
                CharacterId(1),
                2,
                Vec3::default(),
            )
            .unwrap();
        let obj = host.spawn_fixture_object(2, Vec3::default()).unwrap();
        player
            .try_submit(Command::Input(Input {
                sequence: 1,
                x: 1.0,
                y: 0.0,
            }))
            .unwrap();
        host.tick_once().unwrap();
        let expected = host.capture_population_checkpoint(7).unwrap().encode();
        worker.after_tick(&host).unwrap();
        assert_eq!(waiting.recv_timeout(Duration::from_secs(5)).unwrap(), 1);
        host.logout_fixture(player.session()).unwrap();
        host.despawn_fixture_non_player(obj).unwrap();
        let fresh = host
            .admit_saved_fixture(AccountId(1), ConnectionId(2), CharacterId(1))
            .unwrap();
        for seq in 1..=20 {
            fresh
                .try_submit(Command::Input(Input {
                    sequence: seq,
                    x: 1.0,
                    y: 0.0,
                }))
                .unwrap();
            host.tick_once().unwrap();
            fresh.try_receive().unwrap();
            worker.after_tick(&host).unwrap();
        }
        assert_eq!(host.world().tick(), 21);
        release.send(()).unwrap();
        let report = worker.finish().unwrap();
        assert_eq!(
            (
                report.submitted,
                report.written,
                report.skipped_busy,
                report.last_written_tick
            ),
            (1, 1, 20, Some(1))
        );
        assert_eq!(received.recv().unwrap(), expected);
    }
}
