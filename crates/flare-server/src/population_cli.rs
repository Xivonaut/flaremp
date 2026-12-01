//! Explicit, finite, trusted offline population host mode. No peer admission.
use flare_core::{PlayerCapacity, MAX_EXPERIMENTAL_PLAYERS};
use flare_server::{
    checkpoint::{MAX_CATALOG_ENTRIES, MAX_PERIODIC_REVISIONS},
    population::{
        read_latest_population_checkpoint_with_capacity, read_population_checkpoint_with_capacity,
        write_population_checkpoint_with_capacity, PeriodicPopulationCheckpoints,
    },
    Host,
};
use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

const USAGE: &str = "usage: flare-server --population-scope NONZERO [--player-capacity 1..=256] [--ticks 1..=108000] [--restore FILE.flwc | --restore-latest DIR] [--checkpoint NEW_FILE.flwc] [--checkpoint-dir DIR --checkpoint-every TICKS [--checkpoint-max 1..=120]]";

fn number(value: &OsString, label: &str, max: u64) -> Result<u64, String> {
    value
        .to_str()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|n| (1..=max).contains(n))
        .ok_or_else(|| format!("invalid {label}"))
}

fn require_absent(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Ok(_) => Err("population output already exists".into()),
        Err(e) => Err(format!("population output preflight: {e}")),
    }
}

fn private_directory(path: &Path) -> Result<PathBuf, String> {
    if !fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir()) {
        return Err("population directory must be an existing non-symlink directory".into());
    }
    fs::canonicalize(path).map_err(|e| format!("population directory: {e}"))
}

fn catalog_entries(path: &Path) -> Result<usize, String> {
    fs::read_dir(path)
        .map_err(|e| format!("population directory: {e}"))?
        .take(MAX_CATALOG_ENTRIES + 1)
        .try_fold(0usize, |count, entry| entry.map(|_| count + 1))
        .map_err(|e| format!("population directory entry: {e}"))
}

fn manual_output(path: &Path) -> Result<PathBuf, String> {
    let filename = path
        .file_name()
        .ok_or("missing population output filename")?;
    if path.extension().is_none_or(|ext| ext != "flwc")
        || filename.to_string_lossy().starts_with("tick-")
    {
        return Err("manual population output requires a non-tick- .flwc filename".into());
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let canonical_parent = private_directory(parent)?;
    require_absent(path)?;
    let mut pending = filename.to_os_string();
    pending.push(".pending");
    require_absent(&parent.join(pending))?;
    Ok(canonical_parent)
}

pub fn run(mut args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let scope = number(&args.next().ok_or(USAGE)?, "population scope", u64::MAX)?;
    let mut ticks = None;
    let mut restore = None;
    let mut latest = None;
    let mut checkpoint = None;
    let mut directory = None;
    let mut every = None;
    let mut limit = None;
    let mut capacity = None;
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(USAGE)?;
        match flag.to_str() {
            Some("--player-capacity") if capacity.is_none() => {
                capacity = Some(
                    PlayerCapacity::new(number(
                        &value,
                        "player capacity",
                        MAX_EXPERIMENTAL_PLAYERS as u64,
                    )? as usize)
                    .map_err(|_| "invalid player capacity")?,
                );
            }
            Some("--ticks") if ticks.is_none() => ticks = Some(number(&value, "ticks", 108_000)?),
            Some("--restore") if restore.is_none() => restore = Some(PathBuf::from(value)),
            Some("--restore-latest") if latest.is_none() => latest = Some(PathBuf::from(value)),
            Some("--checkpoint") if checkpoint.is_none() => checkpoint = Some(PathBuf::from(value)),
            Some("--checkpoint-dir") if directory.is_none() => {
                directory = Some(PathBuf::from(value))
            }
            Some("--checkpoint-every") if every.is_none() => {
                every = Some(number(&value, "checkpoint interval", 108_000)?)
            }
            Some("--checkpoint-max") if limit.is_none() => {
                limit = Some(number(&value, "checkpoint limit", MAX_PERIODIC_REVISIONS)?)
            }
            _ => return Err(USAGE.into()),
        }
    }
    let capacity = capacity.unwrap_or_default();
    if (restore.is_some() && latest.is_some())
        || directory.is_some() != every.is_some()
        || (limit.is_some() && directory.is_none())
    {
        return Err(USAGE.into());
    }
    let latest = latest.as_deref().map(private_directory).transpose()?;
    let manual_parent = checkpoint.as_deref().map(manual_output).transpose()?;
    let directory = directory.as_deref().map(private_directory).transpose()?;
    let limit = limit.unwrap_or(MAX_PERIODIC_REVISIONS);
    if let Some(path) = &directory {
        // Continue a catalog only through its independently validated latest.
        // Fresh starts or explicit file restores require a fresh empty target.
        let entries = catalog_entries(path)?;
        if latest.as_ref() != Some(path) && entries != 0 {
            return Err("new population checkpoint directory must be empty; continue existing catalog with --restore-latest".into());
        }
        if entries + limit as usize + usize::from(manual_parent.as_ref() == Some(path))
            > MAX_CATALOG_ENTRIES
        {
            return Err("population catalog capacity would be exceeded; choose a smaller revision limit or fresh directory".into());
        }
    }
    // A manual output alongside a restored catalog also consumes an entry,
    // even if no new periodic writes are directed to that catalog.
    if let Some(root) = &latest {
        if manual_parent.as_ref() == Some(root)
            && directory.as_ref() != Some(root)
            && catalog_entries(root)? >= MAX_CATALOG_ENTRIES
        {
            return Err("population catalog capacity would be exceeded by manual output".into());
        }
    }
    let mut host = if let Some(root) = &latest {
        let saved = read_latest_population_checkpoint_with_capacity(root, scope, capacity)
            .map_err(|e| format!("latest population checkpoint rejected: {e:?}"))?;
        let host = Host::from_population_checkpoint_with_capacity(&saved.bytes, scope, capacity)
            .map_err(|e| format!("population restore: {e:?}"))?;
        println!(
            "restored_latest_population_tick={} pending={} newest_pending_tick={:?}",
            saved.tick, saved.pending_count, saved.newest_pending_tick
        );
        host
    } else if let Some(path) = &restore {
        let bytes = read_population_checkpoint_with_capacity(path, scope, capacity)
            .map_err(|e| format!("population checkpoint read: {e:?}"))?;
        Host::from_population_checkpoint_with_capacity(&bytes, scope, capacity)
            .map_err(|e| format!("population restore: {e:?}"))?
    } else {
        Host::with_player_capacity(capacity)
            .with_population_scope(scope)
            .map_err(|e| format!("population scope: {e:?}"))?
    };
    let ticks = ticks.unwrap_or(30);
    if host.world().tick().checked_add(ticks).is_none() {
        return Err("population simulation tick limit exhausted".into());
    }
    println!("FLAREMP local synthetic population host (no network listener), 30 Hz, scope={scope} start_tick={} retained_characters={} ticks={ticks}", host.world().tick(), host.unclaimed_character_count());
    let stop = AtomicBool::new(false);
    let report = if let (Some(directory), Some(every)) = (directory, every) {
        let worker = PeriodicPopulationCheckpoints::start_with_capacity(
            directory, scope, every, limit, capacity,
        )
        .map_err(|e| format!("periodic population checkpoints: {e:?}"))?;
        let (run, persisted) = host
            .run_with_population_checkpoints(&stop, ticks, worker)
            .map_err(|e| format!("population checkpoint run error: {e:?}"))?;
        println!("periodic_population submitted={} written={} skipped_busy={} skipped_limit={} last_written_tick={:?}", persisted.submitted, persisted.written, persisted.skipped_busy, persisted.skipped_limit, persisted.last_written_tick);
        run
    } else {
        host.run(&stop, ticks)
            .map_err(|e| format!("population host error: {e:?}"))?
    };
    if let Some(path) = checkpoint {
        let capture = host
            .capture_population_checkpoint(scope)
            .map_err(|e| format!("population capture: {e:?}"))?;
        let bytes =
            write_population_checkpoint_with_capacity(&path, &capture, capacity).map_err(|e| {
                format!("population checkpoint write (inspect output before retry): {e:?}")
            })?;
        println!(
            "population_checkpoint tick={} bytes={bytes}",
            capture.tick()
        );
    }
    println!("ticks={} end_tick={} overruns={} max_tick_us={} retained_characters={} backpressure={} snapshot_bytes={} shutdown=complete", report.ticks, host.world().tick(), report.overruns, report.max_tick_time.as_micros(), host.unclaimed_character_count(), report.backpressure, report.snapshot_bytes);
    Ok(())
}
