use flare_server::checkpoint::{
    read_revision, write_revision, PeriodicCheckpoints, MAX_PERIODIC_REVISIONS,
};
use flare_server::Host;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

fn main() -> Result<(), String> {
    const USAGE: &str =
        "usage: flare-server [--ticks 1..=108000] [--restore FILE] [--checkpoint NEW_FILE] [--checkpoint-dir DIR --checkpoint-every TICKS [--checkpoint-max 1..=120]]";
    let mut args = std::env::args_os().skip(1);
    let mut ticks = None;
    let mut restore = None;
    let mut checkpoint = None;
    let mut directory = None;
    let mut every = None;
    let mut limit = None;
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(USAGE)?;
        match flag.to_str() {
            Some("--ticks") if ticks.is_none() => {
                ticks = Some(
                    value
                        .to_str()
                        .ok_or(USAGE)?
                        .parse::<u64>()
                        .map_err(|_| "invalid tick count")?,
                );
            }
            Some("--restore") if restore.is_none() => restore = Some(PathBuf::from(value)),
            Some("--checkpoint") if checkpoint.is_none() => checkpoint = Some(PathBuf::from(value)),
            Some("--checkpoint-dir") if directory.is_none() => {
                directory = Some(PathBuf::from(value))
            }
            Some("--checkpoint-every") if every.is_none() => {
                every = Some(
                    value
                        .to_str()
                        .ok_or(USAGE)?
                        .parse::<u64>()
                        .map_err(|_| "invalid checkpoint interval")?,
                );
            }
            Some("--checkpoint-max") if limit.is_none() => {
                limit = Some(
                    value
                        .to_str()
                        .ok_or(USAGE)?
                        .parse::<u64>()
                        .map_err(|_| "invalid checkpoint limit")?,
                );
            }
            _ => return Err(USAGE.into()),
        }
    }
    let ticks = ticks.unwrap_or(30);
    if !(1..=108_000).contains(&ticks) {
        return Err(USAGE.into());
    }
    let periodic = match (directory, every, limit) {
        (Some(directory), Some(every), limit) => Some(
            PeriodicCheckpoints::start(directory, every, limit.unwrap_or(MAX_PERIODIC_REVISIONS))
                .map_err(|e| format!("periodic checkpoints: {e:?}"))?,
        ),
        (None, None, None) => None,
        _ => return Err(USAGE.into()),
    };
    let mut host = match restore {
        Some(path) => {
            let bytes = read_revision(&path).map_err(|e| format!("checkpoint read: {e:?}"))?;
            Host::from_checkpoint(&bytes).map_err(|e| format!("checkpoint restore: {e:?}"))?
        }
        None => Host::default(),
    };
    println!("FLAREMP local synthetic host (no network listener), 30 Hz, {ticks} ticks");
    let stop = AtomicBool::new(false);
    let report = if let Some(periodic) = periodic {
        let (run, persisted) = host
            .run_with_checkpoints(&stop, ticks, periodic)
            .map_err(|e| format!("checkpoint run error: {e:?}"))?;
        println!("periodic checkpoints submitted={} written={} skipped_busy={} skipped_limit={} last_written_tick={:?}",
            persisted.submitted, persisted.written, persisted.skipped_busy, persisted.skipped_limit, persisted.last_written_tick);
        run
    } else {
        host.run(&stop, ticks)
            .map_err(|e| format!("host error: {e:?}"))?
    };
    println!(
        "ticks={} overruns={} max_tick_us={} backpressure={} shutdown=complete",
        report.ticks,
        report.overruns,
        report.max_tick_time.as_micros(),
        report.backpressure
    );
    if let Some(path) = checkpoint {
        let bytes = host.world().capture_checkpoint();
        write_revision(&path, &bytes).map_err(|e| format!("checkpoint write: {e:?}"))?;
        println!(
            "checkpoint tick={} bytes={}",
            host.world().tick(),
            bytes.len()
        );
    }
    Ok(())
}
