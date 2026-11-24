//! Trusted local file persistence for original world fixtures. No tick-loop file I/O.
use crate::HostError;
use flare_core::{CheckpointCapture, CheckpointError, World, MAX_CHECKPOINT_BYTES};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::thread::{self, JoinHandle};

pub const MAX_PERIODIC_REVISIONS: u64 = 120;
pub const MAX_CHECKPOINT_INTERVAL_TICKS: u64 = 108_000;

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
    validate_revision_name(path)?;
    if !fs::metadata(path)?.is_file() {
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
    World::restore_checkpoint(&bytes).map_err(StoreError::Invalid)?;
    Ok(bytes)
}

/// Publish a new immutable revision in a trusted directory. The same-directory
/// staging file is exclusively created, flushed, then hard-linked to the final
/// path, which must not already exist. A failed publication never replaces
/// an existing revision. Filesystems lacking hard links fail closed.
pub fn write_revision(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    validate_revision_name(path)?;
    World::restore_checkpoint(bytes).map_err(StoreError::Invalid)?;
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
    RevisionFailed { tick: u64, error: StoreError },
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
    result: Result<(), StoreError>,
}

/// One outstanding checkpoint maximum, including its undrained completion.
/// The operator selects a private directory and a finite revision budget.
pub struct PeriodicCheckpoints {
    interval: u64,
    limit: u64,
    pending: Option<u64>,
    report: PeriodicReport,
    sender: Option<SyncSender<CheckpointCapture>>,
    completions: Receiver<Completion>,
    worker: Option<JoinHandle<()>>,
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
        if !(1..=MAX_CHECKPOINT_INTERVAL_TICKS).contains(&interval)
            || !(1..=MAX_PERIODIC_REVISIONS).contains(&limit)
        {
            return Err(CheckpointRunError::InvalidConfig);
        }
        let (sender, requests) = mpsc::sync_channel::<CheckpointCapture>(1);
        let (completed, completions) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("flare-checkpoint".into())
            .spawn(move || {
                while let Ok(capture) = requests.recv() {
                    let tick = capture.tick();
                    let result = write(capture);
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
        completion
            .result
            .map_err(|error| CheckpointRunError::RevisionFailed {
                tick: completion.tick,
                error,
            })?;
        self.report.written += 1;
        self.report.last_written_tick = Some(completion.tick);
        Ok(())
    }

    /// Called only at a committed simulation boundary by the host writer.
    /// Never wait for disk, a worker, or for capacity to become available.
    pub(crate) fn after_tick(&mut self, world: &World) -> Result<(), CheckpointRunError> {
        if self.pending.is_some() {
            match self.completions.try_recv() {
                Ok(completion) => self.accept_completion(completion)?,
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => return Err(CheckpointRunError::WorkerClosed),
            }
        }
        if world.tick() == 0 || !world.tick().is_multiple_of(self.interval) {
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
        let capture = world.checkpoint_capture();
        match self
            .sender
            .as_ref()
            .ok_or(CheckpointRunError::WorkerClosed)?
            .try_send(capture)
        {
            Ok(()) => {
                self.pending = Some(world.tick());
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
    pub fn finish(mut self) -> Result<PeriodicReport, CheckpointRunError> {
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

impl Drop for PeriodicCheckpoints {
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
        assert_eq!(worker.report.submitted, 0);
        world.step();
        worker.after_tick(&world).unwrap();
        let completion = worker
            .completions
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        worker.accept_completion(completion).unwrap();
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
