use flare_server::checkpoint::{read_revision, write_revision};
use flare_server::Host;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

fn main() -> Result<(), String> {
    const USAGE: &str =
        "usage: flare-server [--ticks 1..=108000] [--restore FILE] [--checkpoint NEW_FILE]";
    let mut args = std::env::args_os().skip(1);
    let mut ticks = None;
    let mut restore = None;
    let mut checkpoint = None;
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
            _ => return Err(USAGE.into()),
        }
    }
    let ticks = ticks.unwrap_or(30);
    if !(1..=108_000).contains(&ticks) {
        return Err(USAGE.into());
    }
    let mut host = match restore {
        Some(path) => {
            let bytes = read_revision(&path).map_err(|e| format!("checkpoint read: {e:?}"))?;
            Host::from_checkpoint(&bytes).map_err(|e| format!("checkpoint restore: {e:?}"))?
        }
        None => Host::default(),
    };
    println!("FLAREMP local synthetic host (no network listener), 30 Hz, {ticks} ticks");
    let report = host
        .run(&AtomicBool::new(false), ticks)
        .map_err(|e| format!("host error: {e:?}"))?;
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
