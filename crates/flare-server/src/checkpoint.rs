//! Trusted local file persistence for original world fixtures. No tick-loop file I/O.
pub mod correction;
pub mod history;
use crate::HostError;
use flare_core::{
    CheckpointCapture, CheckpointDiff, CheckpointError, CorrectionError, CorrectionPlan, EntityId,
    World, MAX_CHECKPOINT_BYTES,
};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::thread::{self, JoinHandle};

pub const MAX_PERIODIC_REVISIONS: u64 = 120;
pub const MAX_CHECKPOINT_INTERVAL_TICKS: u64 = 108_000;
/// Limit every directory entry, not just matching filenames; no recursive scan.
pub const MAX_CATALOG_ENTRIES: usize = 256;

#[derive(Debug)]
pub enum StoreError {
    Io(io::Error),
    Invalid(CheckpointError),
}

impl From<io::Error> for StoreError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

fn validate_revision_name(path: &Path) -> Result<(), StoreError> {
    if path.file_name().is_none()
        || path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pending"))
    {
        return Err(
            io::Error::new(io::ErrorKind::InvalidInput, "invalid revision filename").into(),
        );
    }
    Ok(())
}

/// Read at most the format limit + one byte and validate before returning.
pub fn read_revision(path: &Path) -> Result<Vec<u8>, StoreError> {
    read_validated_revision(path).map(|(bytes, _)| bytes)
}

fn read_validated_revision(path: &Path) -> Result<(Vec<u8>, CheckpointCapture), StoreError> {
    validate_revision_name(path)?;
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "checkpoint must be a regular file",
        )
        .into());
    }
    let file = File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_CHECKPOINT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    let capture = CheckpointCapture::decode(&bytes).map_err(StoreError::Invalid)?;
    Ok((bytes, capture))
}

/// Offline comparison of two explicitly selected, validated checkpoint files.
/// The order is caller-specified and is not proof of a shared history.
pub fn compare_revisions(before: &Path, after: &Path) -> Result<CheckpointDiff, StoreError> {
    let (_, before) = read_validated_revision(before)?;
    let (_, after) = read_validated_revision(after)?;
    Ok(before.compare(&after))
}

#[derive(Debug)]
pub enum CorrectionStoreError {
    Store(StoreError),
    Invalid(CorrectionError),
    CanonicalOutputName,
}

/// Prepare from two explicit validated files. No changes to either file or any
/// world; the operator must independently establish the offline shared history.
pub fn prepare_correction(
    current: &Path,
    historical: &Path,
    selected: &[EntityId],
) -> Result<CorrectionPlan, CorrectionStoreError> {
    let (_, current) = read_validated_revision(current).map_err(CorrectionStoreError::Store)?;
    let (_, historical) =
        read_validated_revision(historical).map_err(CorrectionStoreError::Store)?;
    current
        .prepare_spatial_correction(&historical, selected)
        .map_err(CorrectionStoreError::Invalid)
}

/// A correction preserves simulation tick; publish only a new explicit manual
/// filename, never a canonical periodic name that could disguise a branch.
pub fn publish_correction(
    path: &Path,
    plan: &CorrectionPlan,
) -> Result<usize, CorrectionStoreError> {
    if path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(canonical_tick)
        .is_some()
    {
        return Err(CorrectionStoreError::CanonicalOutputName);
    }
    let bytes = plan.candidate().encode();
    write_revision(path, &bytes).map_err(CorrectionStoreError::Store)?;
    Ok(bytes.len())
}

#[derive(Debug)]
pub enum CatalogError {
    Io(io::Error),
    EntryLimit,
    NoPublishedRevision,
    Revision { tick: u64, status: RevisionStatus },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RevisionStatus {
    Valid { bytes: usize, entities: usize },
    Unreadable(io::ErrorKind),
    Invalid(CheckpointError),
    TickMismatch { actual: u64 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RevisionEntry {
    pub tick: u64,
    pub status: RevisionStatus,
}

#[derive(Debug)]
pub struct RevisionCatalog {
    pub revisions: Vec<RevisionEntry>,
    pub pending_count: usize,
    pub newest_pending_tick: Option<u64>,
    pub ignored_count: usize,
}

#[derive(Debug)]
pub struct LatestRevision {
    pub tick: u64,
    pub bytes: Vec<u8>,
    pub pending_count: usize,
    pub newest_pending_tick: Option<u64>,
}

#[derive(Default)]
struct CatalogNames {
    ticks: Vec<u64>,
    pending_count: usize,
    newest_pending_tick: Option<u64>,
    ignored_count: usize,
}

fn canonical_tick(name: &str) -> Option<u64> {
    let decimal = name.strip_prefix("tick-")?.strip_suffix(".flw")?;
    if decimal.len() != 20 || !decimal.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    decimal.parse().ok()
}

fn scan_names(directory: &Path) -> Result<CatalogNames, CatalogError> {
    if !fs::symlink_metadata(directory)
        .map_err(CatalogError::Io)?
        .is_dir()
    {
        return Err(CatalogError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "catalog must be a regular directory",
        )));
    }
    let mut names = CatalogNames::default();
    for (index, entry) in fs::read_dir(directory)
        .map_err(CatalogError::Io)?
        .enumerate()
    {
        if index == MAX_CATALOG_ENTRIES {
            return Err(CatalogError::EntryLimit);
        }
        let entry = entry.map_err(CatalogError::Io)?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            names.ignored_count += 1;
            continue;
        };
        if let Some(tick) = canonical_tick(name) {
            names.ticks.push(tick);
        } else if let Some(tick) = name.strip_suffix(".pending").and_then(canonical_tick) {
            names.pending_count += 1;
            names.newest_pending_tick = names.newest_pending_tick.max(Some(tick));
        } else {
            names.ignored_count += 1;
        }
    }
    names.ticks.sort_unstable();
    Ok(names)
}

fn read_catalog_entry(directory: &Path, tick: u64) -> Result<(Vec<u8>, usize), RevisionStatus> {
    let path = directory.join(format!("tick-{tick:020}.flw"));
    let (bytes, capture) = read_validated_revision(&path).map_err(|error| match error {
        StoreError::Io(error) => RevisionStatus::Unreadable(error.kind()),
        StoreError::Invalid(error) => RevisionStatus::Invalid(error),
    })?;
    if capture.tick() != tick {
        return Err(RevisionStatus::TickMismatch {
            actual: capture.tick(),
        });
    }
    let entities = capture.entities().len();
    Ok((bytes, entities))
}

/// Inspect every canonical published name in numeric tick order. Pending and
/// unrelated entries are counted, never opened or removed. Only one revision
/// body is decoded at a time. The directory must be offline and trusted.
pub fn inspect_revisions(directory: &Path) -> Result<RevisionCatalog, CatalogError> {
    let names = scan_names(directory)?;
    let revisions = names
        .ticks
        .into_iter()
        .map(|tick| {
            let status = match read_catalog_entry(directory, tick) {
                Ok((bytes, entities)) => RevisionStatus::Valid {
                    bytes: bytes.len(),
                    entities,
                },
                Err(status) => status,
            };
            RevisionEntry { tick, status }
        })
        .collect();
    Ok(RevisionCatalog {
        revisions,
        pending_count: names.pending_count,
        newest_pending_tick: names.newest_pending_tick,
        ignored_count: names.ignored_count,
    })
}

/// Explicit offline recovery of the newest *published* canonical name. Never
/// fall back to an older revision when that file is corrupt or unreadable.
/// Return the actual verified bytes; pending files are never recovery inputs.
pub fn read_latest_revision(directory: &Path) -> Result<LatestRevision, CatalogError> {
    let names = scan_names(directory)?;
    let tick = *names
        .ticks
        .last()
        .ok_or(CatalogError::NoPublishedRevision)?;
    let (bytes, _) = read_catalog_entry(directory, tick)
        .map_err(|status| CatalogError::Revision { tick, status })?;
    Ok(LatestRevision {
        tick,
        bytes,
        pending_count: names.pending_count,
        newest_pending_tick: names.newest_pending_tick,
    })
}

/// Publish a new immutable revision in a trusted directory. The same-directory
/// staging file is exclusively created, flushed, then hard-linked to the final
/// path, which must not already exist. A failed publication never replaces
/// an existing revision. Filesystems lacking hard links fail closed.
pub fn write_revision(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    validate_revision_name(path)?;
    CheckpointCapture::decode(bytes).map_err(StoreError::Invalid)?;
    publish_bytes(path, bytes)
}

/// Only called after the complete file format has been independently validated.
pub(crate) fn publish_bytes(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    validate_revision_name(path)?;
    let filename = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing revision filename"))?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut pending_name = filename.to_os_string();
    pending_name.push(".pending");
    let pending = parent.join(pending_name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&pending)?;
    let staged = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let published = staged.and_then(|()| fs::hard_link(&pending, path));
    // Remove only our own staging path. Never remove a final revision.
    let cleanup = fs::remove_file(&pending);
    published?;
    cleanup?;
    // Linux dedicated server durability: flush the directory entry as well.
    // The Windows fixture guarantees no replacement, not power-loss durability.
    #[cfg(unix)]
    File::open(parent)?.sync_all()?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PeriodicReport {
    pub submitted: u64,
    pub written: u64,
    pub skipped_busy: u64,
    pub skipped_limit: u64,
    pub last_written_tick: Option<u64>,
}

#[derive(Debug)]
pub enum CheckpointRunError {
    Host(HostError),
    InvalidConfig,
    Store(StoreError),
    RevisionFailed {
        tick: u64,
        error: StoreError,
    },
    PopulationCapture(flare_core::PopulationError),
    PopulationRevisionFailed {
        tick: u64,
        error: crate::population::PopulationStoreError,
    },
    WorkerClosed,
    WorkerPanicked,
}

impl From<HostError> for CheckpointRunError {
    fn from(error: HostError) -> Self {
        Self::Host(error)
    }
}
impl From<StoreError> for CheckpointRunError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

struct Completion {
    tick: u64,
    result: Result<(), CheckpointRunError>,
}

/// One outstanding checkpoint maximum, including its undrained completion.
/// The operator selects a private directory and a finite revision budget.
pub(crate) struct PeriodicWorker<C> {
    interval: u64,
    limit: u64,
    pending: Option<u64>,
    report: PeriodicReport,
    sender: Option<SyncSender<(u64, C)>>,
    completions: Receiver<Completion>,
    worker: Option<JoinHandle<()>>,
}

pub struct PeriodicCheckpoints {
    inner: PeriodicWorker<CheckpointCapture>,
}

impl PeriodicCheckpoints {
    pub fn start(
        directory: PathBuf,
        interval: u64,
        limit: u64,
    ) -> Result<Self, CheckpointRunError> {
        if !directory.is_dir() {
            return Err(CheckpointRunError::InvalidConfig);
        }
        Self::spawn_with(interval, limit, move |capture| {
            let revision = directory.join(format!("tick-{:020}.flw", capture.tick()));
            write_revision(&revision, &capture.encode())
        })
    }

    fn spawn_with(
        interval: u64,
        limit: u64,
        mut write: impl FnMut(CheckpointCapture) -> Result<(), StoreError> + Send + 'static,
    ) -> Result<Self, CheckpointRunError> {
        let inner = PeriodicWorker::spawn_with(interval, limit, move |tick, capture| {
            write(capture).map_err(|error| CheckpointRunError::RevisionFailed { tick, error })
        })?;
        Ok(Self { inner })
    }

    pub(crate) fn after_tick(&mut self, world: &World) -> Result<(), CheckpointRunError> {
        self.inner
            .after_tick(world.tick(), || Ok(world.checkpoint_capture()))
    }

    pub fn finish(self) -> Result<PeriodicReport, CheckpointRunError> {
        self.inner.finish()
    }
}

impl<C: Send + 'static> PeriodicWorker<C> {
    pub(crate) fn spawn_with(
        interval: u64,
        limit: u64,
        mut write: impl FnMut(u64, C) -> Result<(), CheckpointRunError> + Send + 'static,
    ) -> Result<Self, CheckpointRunError> {
        if !(1..=MAX_CHECKPOINT_INTERVAL_TICKS).contains(&interval)
            || !(1..=MAX_PERIODIC_REVISIONS).contains(&limit)
        {
            return Err(CheckpointRunError::InvalidConfig);
        }
        let (sender, requests) = mpsc::sync_channel::<(u64, C)>(1);
        let (completed, completions) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("flare-checkpoint".into())
            .spawn(move || {
                while let Ok((tick, capture)) = requests.recv() {
                    let result = write(tick, capture);
                    let failed = result.is_err();
                    if completed.send(Completion { tick, result }).is_err() || failed {
                        break;
                    }
                }
            })
            .map_err(StoreError::Io)?;
        Ok(Self {
            interval,
            limit,
            pending: None,
            report: PeriodicReport::default(),
            sender: Some(sender),
            completions,
            worker: Some(worker),
        })
    }

    fn accept_completion(&mut self, completion: Completion) -> Result<(), CheckpointRunError> {
        if self.pending.take() != Some(completion.tick) {
            return Err(CheckpointRunError::WorkerClosed);
        }
        completion.result?;
        self.report.written += 1;
        self.report.last_written_tick = Some(completion.tick);
        Ok(())
    }

    /// Called only at a committed simulation boundary by the host writer.
    /// Never wait for disk, a worker, or for capacity to become available.
    pub(crate) fn after_tick(
        &mut self,
        tick: u64,
        capture: impl FnOnce() -> Result<C, CheckpointRunError>,
    ) -> Result<(), CheckpointRunError> {
        if self.pending.is_some() {
            match self.completions.try_recv() {
                Ok(completion) => self.accept_completion(completion)?,
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => return Err(CheckpointRunError::WorkerClosed),
            }
        }
        if tick == 0 || tick % self.interval != 0 {
            return Ok(());
        }
        if self.report.submitted >= self.limit {
            self.report.skipped_limit += 1;
            return Ok(());
        }
        if self.pending.is_some() {
            self.report.skipped_busy += 1;
            return Ok(());
        }
        let capture = capture()?;
        match self
            .sender
            .as_ref()
            .ok_or(CheckpointRunError::WorkerClosed)?
            .try_send((tick, capture))
        {
            Ok(()) => {
                self.pending = Some(tick);
                self.report.submitted += 1;
                Ok(())
            }
            // The one-outstanding invariant normally makes Full impossible.
            Err(TrySendError::Full(_)) => {
                self.report.skipped_busy += 1;
                Ok(())
            }
            Err(TrySendError::Disconnected(_)) => Err(CheckpointRunError::WorkerClosed),
        }
    }

    /// Only call after simulation has stopped. Finish the accepted checkpoint,
    /// report its outcome and join the worker; never enqueue a retry.
    pub(crate) fn finish(mut self) -> Result<PeriodicReport, CheckpointRunError> {
        self.sender.take();
        if self
            .worker
            .take()
            .is_some_and(|worker| worker.join().is_err())
        {
            return Err(CheckpointRunError::WorkerPanicked);
        }
        if self.pending.is_some() {
            let completion = self
                .completions
                .try_recv()
                .map_err(|_| CheckpointRunError::WorkerClosed)?;
            self.accept_completion(completion)?;
        }
        Ok(self.report)
    }
}

impl<C> Drop for PeriodicWorker<C> {
    fn drop(&mut self) {
        // Explicit finish reports errors. Drop is a last-resort non-tick owner cleanup.
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flare_core::Vec3;
    use std::time::Duration;

    #[test]
    fn stalled_worker_does_not_block_ticks_or_queue_multiple_captures() {
        let (started, waiting) = mpsc::sync_channel(1);
        let (release, blocked) = mpsc::sync_channel(1);
        let (saved, bytes) = mpsc::sync_channel(1);
        let mut worker = PeriodicCheckpoints::spawn_with(1, 120, move |capture| {
            started.send(capture.tick()).unwrap();
            blocked.recv_timeout(Duration::from_secs(5)).unwrap();
            saved.send(capture.encode()).unwrap();
            Ok(())
        })
        .unwrap();
        let mut world = World::default();
        let entity = world.spawn_object(0, Vec3::default()).unwrap();
        world.step();
        worker.after_tick(&world).unwrap();
        assert_eq!(waiting.recv_timeout(Duration::from_secs(5)).unwrap(), 1);
        world.despawn_non_player(entity).unwrap();
        for _ in 0..20 {
            world.step();
            worker.after_tick(&world).unwrap();
        }
        assert_eq!(world.tick(), 21);
        release.send(()).unwrap();
        let report = worker.finish().unwrap();
        assert_eq!(report.submitted, 1);
        assert_eq!(report.written, 1);
        assert_eq!(report.skipped_busy, 20);
        assert_eq!(report.skipped_limit, 0);
        assert_eq!(report.last_written_tick, Some(1));
        let restored = World::restore_checkpoint(&bytes.recv().unwrap()).unwrap();
        assert_eq!(restored.tick(), 1);
        assert!(restored.entities().contains_key(&entity));
    }

    #[test]
    fn revision_budget_and_interval_are_bounded() {
        assert!(matches!(
            PeriodicCheckpoints::spawn_with(0, 1, |_| Ok(())),
            Err(CheckpointRunError::InvalidConfig)
        ));
        assert!(matches!(
            PeriodicCheckpoints::spawn_with(1, MAX_PERIODIC_REVISIONS + 1, |_| Ok(())),
            Err(CheckpointRunError::InvalidConfig)
        ));
        let mut worker = PeriodicCheckpoints::spawn_with(2, 1, |_| Ok(())).unwrap();
        let mut world = World::default();
        worker.after_tick(&world).unwrap();
        world.step();
        worker.after_tick(&world).unwrap();
        assert_eq!(worker.inner.report.submitted, 0);
        world.step();
        worker.after_tick(&world).unwrap();
        let completion = worker
            .inner
            .completions
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        worker.inner.accept_completion(completion).unwrap();
        for _ in 0..4 {
            world.step();
            worker.after_tick(&world).unwrap();
        }
        let report = worker.finish().unwrap();
        assert_eq!(report.submitted, 1);
        assert_eq!(report.written, 1);
        assert_eq!(report.last_written_tick, Some(2));
        assert_eq!(report.skipped_limit, 2);
    }

    #[test]
    fn worker_failure_is_reported_even_if_simulation_stops_before_completion() {
        let mut worker = PeriodicCheckpoints::spawn_with(1, 1, |_| {
            Err(io::Error::other("synthetic store failure").into())
        })
        .unwrap();
        let mut world = World::default();
        world.step();
        worker.after_tick(&world).unwrap();
        assert!(matches!(
            worker.finish(),
            Err(CheckpointRunError::RevisionFailed {
                tick: 1,
                error: StoreError::Io(_)
            })
        ));
    }
}
