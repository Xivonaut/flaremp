use flare_server::Host;
use std::sync::atomic::AtomicBool;

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let ticks = match args.next().as_deref() {
        None => 30,
        Some("--ticks") => args
            .next()
            .ok_or("missing tick count")?
            .parse::<u64>()
            .map_err(|_| "invalid tick count")?,
        _ => return Err("usage: flare-server [--ticks 1..=108000]".into()),
    };
    if !(1..=108_000).contains(&ticks) || args.next().is_some() {
        return Err("usage: flare-server [--ticks 1..=108000]".into());
    }
    println!("FLAREMP local synthetic host (no network listener), 30 Hz, {ticks} ticks");
    let report = Host::default()
        .run(&AtomicBool::new(false), ticks)
        .map_err(|e| format!("host error: {e:?}"))?;
    println!(
        "ticks={} overruns={} max_tick_us={} backpressure={} shutdown=complete",
        report.ticks,
        report.overruns,
        report.max_tick_time.as_micros(),
        report.backpressure
    );
    Ok(())
}
