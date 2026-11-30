//! Paced original local population persistence profile. No game/network.
use flare_core::{AccountId, CharacterId, ConnectionId, Input, Vec3, MAX_ENTITIES, MAX_PLAYERS};
use flare_server::{
    population::{read_latest_population_checkpoint, PeriodicPopulationCheckpoints},
    Command, Host, OUTPUT_CAPACITY,
};
use flare_sync::ClientView;
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

struct Temp {
    root: PathBuf,
    ticks: u64,
    interval: u64,
}
impl Drop for Temp {
    fn drop(&mut self) {
        for tick in (self.interval..=self.ticks).step_by(self.interval as usize) {
            for suffix in [".flwc", ".flwc.pending"] {
                let _ = fs::remove_file(self.root.join(format!("tick-{tick:020}{suffix}")));
            }
        }
        let _ = fs::remove_dir(&self.root);
    }
}

fn position(i: usize, dense: bool) -> Vec3 {
    let scale = if dense { 0.25 } else { 20.0 };
    Vec3::new((i % 100) as f32 * scale, (i / 100) as f32 * scale, 0.0)
}

fn run(dense: bool, ticks: u64, interval: u64) {
    let label = if dense { "clustered" } else { "distributed" };
    let mut host = Host::default().with_population_scope(42).unwrap();
    let clients: Vec<_> = (0..MAX_PLAYERS)
        .map(|i| {
            let id = i as u64 + 1;
            let at = if dense {
                i
            } else {
                i * MAX_ENTITIES / MAX_PLAYERS
            };
            let client = host
                .admit_fixture(
                    AccountId(id),
                    ConnectionId(id),
                    CharacterId(id),
                    0,
                    position(at, dense),
                )
                .unwrap();
            client
                .try_submit(Command::Input(Input {
                    sequence: 1,
                    x: 1.0,
                    y: 0.0,
                }))
                .unwrap();
            (client, ClientView::default())
        })
        .collect();
    for i in MAX_PLAYERS..MAX_ENTITIES {
        host.spawn_fixture_object(0, position(i, dense)).unwrap();
    }
    let root = std::env::temp_dir().join(format!(
        "flare-population-periodic-{}-{label}",
        std::process::id()
    ));
    fs::create_dir(&root).expect("new private fixture directory");
    let temp = Temp {
        root,
        ticks,
        interval,
    };
    let worker = PeriodicPopulationCheckpoints::start(
        temp.root.clone(),
        42,
        interval,
        (ticks / interval).min(120),
    )
    .unwrap();
    let done = AtomicBool::new(false);
    let (profile, observed) = thread::scope(|s| {
        let consumer = s.spawn(|| {
            let mut clients = clients;
            let mut applied = 0u64;
            let mut downstream = 0u64;
            let mut acknowledgements = 0u64;
            while !done.load(Ordering::Acquire) {
                for (c, view) in &mut clients {
                    for _ in 0..OUTPUT_CAPACITY {
                        let Ok(snapshot) = c.try_receive() else {
                            break;
                        };
                        assert!(view.apply(&snapshot));
                        applied += 1;
                        downstream += snapshot.encoded_bytes() as u64;
                        if c.try_submit(Command::Acknowledge(snapshot.tick)).is_ok() {
                            acknowledgements += 1;
                        }
                    }
                }
                thread::sleep(Duration::from_millis(1));
            }
            (
                applied,
                downstream,
                acknowledgements,
                clients
                    .iter()
                    .filter(|(_, v)| v.latest_tick().is_some())
                    .count(),
            )
        });
        let result =
            host.run_profiled_with_population_checkpoints(&AtomicBool::new(false), ticks, worker);
        done.store(true, Ordering::Release);
        (result.unwrap(), consumer.join().unwrap())
    });
    let report = profile.checkpoints.unwrap();
    assert!(report.written >= 1);
    assert_eq!(report.submitted, report.written);
    assert_eq!(
        report.submitted + report.skipped_busy + report.skipped_limit,
        ticks / interval
    );
    assert_eq!(profile.run.ticks, ticks);
    assert_eq!(host.unclaimed_character_count(), MAX_PLAYERS);
    let start = Instant::now();
    let latest = read_latest_population_checkpoint(&temp.root, 42).unwrap();
    assert_eq!(Some(latest.tick), report.last_written_tick);
    let restored = Host::from_population_checkpoint(&latest.bytes, 42).unwrap();
    let restore_us = start.elapsed().as_micros();
    assert_eq!(restored.unclaimed_character_count(), MAX_PLAYERS);
    assert_eq!(
        restored.world().entities().len(),
        MAX_ENTITIES - MAX_PLAYERS
    );
    assert_eq!(
        restored
            .capture_population_checkpoint(42)
            .unwrap()
            .characters(),
        host.capture_population_checkpoint(42).unwrap().characters()
    );
    let mut work: Vec<_> = profile.samples.iter().map(|s| s.work.as_micros()).collect();
    work.sort_unstable();
    let percentile = |p: usize| work[(work.len() * p).div_ceil(100) - 1];
    assert!(observed.0 <= ticks * MAX_PLAYERS as u64);
    println!("population_periodic layout={label} ticks={ticks} p50_us={} p95_us={} p99_us={} max_us={} overruns={} produced_bytes={} applied_views={} observed_bytes={} ack_commands={} observed_clients={} backpressure={} written={} skipped_busy={} skipped_limit={} latest_tick={} checkpoint_bytes={} restore_us={restore_us}",percentile(50),percentile(95),percentile(99),work.last().unwrap(),profile.run.overruns,profile.run.snapshot_bytes,observed.0,observed.1,observed.2,observed.3,profile.run.backpressure,report.written,report.skipped_busy,report.skipped_limit,latest.tick,latest.bytes.len());
}

fn main() {
    let mut args = std::env::args().skip(1);
    let ticks: u64 = args.next().map_or(90, |v| v.parse().unwrap());
    let interval: u64 = args.next().map_or(30, |v| v.parse().unwrap());
    assert!(
        (1..=3600).contains(&ticks) && (1..=ticks).contains(&interval) && args.next().is_none()
    );
    run(false, ticks, interval);
    run(true, ticks, interval);
}
