//! Trusted offline file persistence for original world fixtures. No tick-loop I/O.
use flare_core::{CheckpointError, World, MAX_CHECKPOINT_BYTES};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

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
