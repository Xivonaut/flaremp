//! Wall-clock paced original local fixture. No listener or external networking.
use flare_core::{
    AccountId, CharacterId, ConnectionId, EntityId, Input, Vec3, MAX_ENTITIES, MAX_PLAYERS,
};
use flare_protocol::{decode_snapshot, encode_client};
use flare_server::{
    checkpoint::PeriodicCheckpoints,
    soak::{Bound, Histogram, TimingSummary},
    Command, FrameError, Host, LocalClient, PacedProfile, RunReport, MAX_SOAK_TICKS,
    OUTPUT_CAPACITY,
};
use flare_sync::{ApplyStatus, ClientView, ReplicationPolicy, MAX_FULL_FRAME_BYTES};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const MAX_RUN_TICKS: usize = 3_600;

struct Client {
    endpoint: LocalClient,
    own: EntityId,
    view: ClientView,
    last_input_tick: u64,
}

#[derive(Default)]
struct Observed {
    upstream: u64,
    downstream: u64,
    ingress_backpressure: u64,
    closed_submissions: u64,
    applied: u64,
    missing: u64,
    stale: u64,
    received: u64,
    full: u64,
    arrivals: Vec<(u64, Instant)>,
    last_ticks: Vec<u64>,
}

fn submit(client: &LocalClient, message: Command, observed: &mut Observed) {
    let bytes = encode_client(message).expect("original fixture message");
    match client.try_submit_frame(&bytes) {
        Ok(()) => observed.upstream += bytes.len() as u64,
        Err(FrameError::Backpressure) => observed.ingress_backpressure += 1,
        Err(FrameError::Closed) => observed.closed_submissions += 1,
        Err(error) => panic!("unexpected fixture submission: {error:?}"),
    }
}

fn movement(sequence: u64) -> Command {
    Command::Input(Input {
        sequence,
        x: 1.0,
        y: 0.0,
    })
}

fn consume(
    mut clients: Vec<Client>,
    done: &AtomicBool,
    ticks: usize,
    policy: Option<ReplicationPolicy>,
    mut observed: Observed,
    retain_arrivals: bool,
) -> Observed {
    // One bounded observation for each successfully applied per-client snapshot.
    if retain_arrivals {
        observed.arrivals = Vec::with_capacity(clients.len() * ticks);
    }
    while !done.load(Ordering::Acquire) {
        let mut all_closed = true;
        for client in &mut clients {
            for _ in 0..OUTPUT_CAPACITY {
                let bytes = match client.endpoint.try_receive_frame() {
                    Ok(bytes) => {
                        all_closed = false;
                        bytes
                    }
                    Err(FrameError::Empty) => {
                        all_closed = false;
                        break;
                    }
                    Err(FrameError::Closed) => break,
                    Err(error) => panic!("unexpected local receive: {error:?}"),
                };
                observed.received += 1;
                observed.downstream += bytes.len() as u64;
                let snapshot = decode_snapshot(&bytes).expect("valid original fixture snapshot");
                assert_eq!(snapshot.encoded_bytes(), bytes.len());
                if snapshot.baseline.is_none() {
                    observed.full += 1;
                    assert!(bytes.len() <= MAX_FULL_FRAME_BYTES);
                } else if let Some(policy) = policy {
                    assert!(bytes.len() <= policy.delta_bytes());
                }
                match client.view.apply_status(&snapshot) {
                    ApplyStatus::Applied => {
                        assert!(client.view.entities().unwrap().contains_key(&client.own));
                        observed.applied += 1;
                        if retain_arrivals {
                            assert!(observed.arrivals.len() < clients_capacity(ticks));
                            observed.arrivals.push((snapshot.tick, Instant::now()));
                        }
                        submit(
                            &client.endpoint,
                            Command::Acknowledge(snapshot.tick),
                            &mut observed,
                        );
                    }
                    ApplyStatus::MissingBaseline => {
                        observed.missing += 1;
                        submit(&client.endpoint, Command::Resync, &mut observed);
                    }
                    ApplyStatus::Stale => observed.stale += 1,
                    ApplyStatus::InvalidSnapshot => panic!("invalid synthetic snapshot"),
                }
                let next = snapshot.tick + 1;
                if next > client.last_input_tick {
                    client.last_input_tick = next;
                    // Fresh input only: no retry loop or replay of queued old inputs.
                    submit(&client.endpoint, movement(next), &mut observed);
                }
            }
        }
        if all_closed {
            break;
        }
        thread::sleep(Duration::from_millis(1));
    }
    observed.last_ticks = clients
        .iter()
        .map(|client| client.view.latest_tick().unwrap_or(0))
        .collect();
    observed
}

fn clients_capacity(ticks: usize) -> usize {
    MAX_PLAYERS * ticks
}

fn percentile(sorted: &[u128], p: usize) -> u128 {
    if sorted.is_empty() {
        0
    } else {
        sorted[(sorted.len() * p).div_ceil(100) - 1]
    }
}

fn print_distribution(label: &str, mut samples: Vec<u128>) {
    samples.sort_unstable();
    if samples.is_empty() {
        println!("metric={label} samples=0");
    } else {
        println!(
            "metric={label} samples={} p50_us={} p95_us={} p99_us={} max_us={}",
            samples.len(),
            percentile(&samples, 50),
            percentile(&samples, 95),
            percentile(&samples, 99),
            samples.last().unwrap()
        );
    }
}

fn position(index: usize, clustered: bool) -> Vec3 {
    let spacing = if clustered { 1.0 } else { 100.0 };
    Vec3::new(
        (index % 100) as f32 * spacing,
        (index / 100) as f32 * spacing,
        0.0,
    )
}

fn report(profile: PacedProfile, observed: Observed, ticks: usize, layout: &str) {
    assert_eq!(profile.run.ticks, ticks as u64);
    assert_eq!(profile.samples.len(), ticks);
    assert_eq!(
        profile
            .samples
            .iter()
            .filter(|sample| sample.overrun)
            .count() as u64,
        profile.run.overruns
    );
    assert_eq!(
        profile
            .samples
            .iter()
            .map(|sample| sample.work)
            .max()
            .unwrap(),
        profile.run.max_tick_time
    );
    println!("layout={layout} players={MAX_PLAYERS} entities={MAX_ENTITIES} ticks={} elapsed_ms={} overruns={} host_backpressure={}",
        profile.run.ticks, profile.run.elapsed.as_millis(), profile.run.overruns, profile.run.backpressure);
    if ticks > 1 {
        let elapsed = profile
            .samples
            .last()
            .unwrap()
            .started_at
            .duration_since(profile.samples[0].started_at);
        println!(
            "mean_tick_start_hz={:.3}",
            (ticks - 1) as f64 / elapsed.as_secs_f64()
        );
    }
    print_distribution(
        "tick_work",
        profile.samples.iter().map(|s| s.work.as_micros()).collect(),
    );
    print_distribution(
        "start_lateness",
        profile
            .samples
            .iter()
            .map(|s| s.start_lateness.as_micros())
            .collect(),
    );
    print_distribution(
        "tick_start_to_applied_view",
        observed
            .arrivals
            .iter()
            .map(|(tick, at)| {
                let sample = &profile.samples[(*tick - 1) as usize];
                assert_eq!(sample.tick, *tick);
                at.checked_duration_since(sample.started_at)
                    .expect("monotonic snapshot arrival")
                    .as_micros()
            })
            .collect(),
    );
    report_counts(&observed);
    if let Some(checkpoints) = profile.checkpoints {
        println!("checkpoints={checkpoints:?}");
        assert_eq!(checkpoints.submitted, checkpoints.written);
    }
}

fn report_counts(observed: &Observed) {
    println!("encoded_bytes upstream={} downstream={} received={} applied={} full={} missing={} stale={} ingress_backpressure={} closed_submissions={}",
        observed.upstream, observed.downstream, observed.received, observed.applied, observed.full,
        observed.missing, observed.stale, observed.ingress_backpressure, observed.closed_submissions);
    println!("observed_last_tick min={} max={} clients_with_view={} (shutdown closes local endpoints; last queued snapshots may be unobserved)",
        observed.last_ticks.iter().min().unwrap(), observed.last_ticks.iter().max().unwrap(),
        observed.last_ticks.iter().filter(|&&tick| tick > 0).count());
}

fn print_histogram(label: &str, histogram: &Histogram) {
    let format = |p| match histogram.percentile(p) {
        Some(Bound::AtMost(d)) => format!("<={}", d.as_micros()),
        Some(Bound::Above(d)) => format!(">{}", d.as_micros()),
        None => "unobserved".to_string(),
    };
    println!(
        "metric={label} samples={} p50_us={} p95_us={} p99_us={} max_us={} overflow={}",
        histogram.count(),
        format(50),
        format(95),
        format(99),
        histogram.max().map_or(0, |d| d.as_micros()),
        histogram.overflow()
    );
}

enum Profile {
    Exact(PacedProfile),
    Summary(RunReport, Box<TimingSummary>),
}

fn run(
    clustered: bool,
    ticks: usize,
    policy: Option<ReplicationPolicy>,
    root: Option<&Path>,
    summary: bool,
) {
    let layout = if clustered {
        "clustered"
    } else {
        "distributed"
    };
    let mut host = policy.map_or_else(Host::default, Host::with_replication_policy);
    let mut clients = Vec::with_capacity(MAX_PLAYERS);
    let mut observed = Observed::default();
    for i in 0..MAX_PLAYERS {
        let id = i as u64 + 1;
        let at = if clustered {
            i
        } else {
            i * MAX_ENTITIES / MAX_PLAYERS
        };
        let endpoint = host
            .admit_fixture(
                AccountId(id),
                ConnectionId(id),
                CharacterId(id),
                0,
                position(at, clustered),
            )
            .unwrap();
        let own = host.world().session(endpoint.session()).unwrap().entity;
        submit(&endpoint, movement(1), &mut observed);
        clients.push(Client {
            endpoint,
            own,
            view: ClientView::default(),
            last_input_tick: 1,
        });
    }
    for i in MAX_PLAYERS..MAX_ENTITIES {
        host.spawn_fixture_object(0, position(i, clustered))
            .unwrap();
    }
    let checkpoints = root.map(|root| {
        let directory = root.join(layout);
        std::fs::create_dir(&directory).expect("new private layout directory");
        PeriodicCheckpoints::start(directory, 30, 120).unwrap()
    });
    let done = AtomicBool::new(false);
    let (profile, observed) = thread::scope(|scope| {
        let consumer = scope.spawn(|| consume(clients, &done, ticks, policy, observed, !summary));
        let stop = AtomicBool::new(false);
        let result = if summary {
            host.run_summary(&stop, ticks as u64)
                .map(|(run, timing)| Profile::Summary(run, Box::new(timing)))
                .map_err(flare_server::checkpoint::CheckpointRunError::from)
        } else {
            host.run_profiled(&stop, ticks as u64, checkpoints)
                .map(Profile::Exact)
        };
        done.store(true, Ordering::Release);
        (result.unwrap(), consumer.join().unwrap())
    });
    match profile {
        Profile::Exact(profile) => report(profile, observed, ticks, layout),
        Profile::Summary(run, timing) => {
            assert_eq!(run.ticks, ticks as u64);
            assert_eq!(timing.work.count(), run.ticks);
            assert_eq!(timing.start_lateness.count(), run.ticks);
            assert_eq!(timing.work.max(), Some(run.max_tick_time));
            assert!(observed.arrivals.is_empty());
            println!("layout={layout} players={MAX_PLAYERS} entities={MAX_ENTITIES} ticks={} elapsed_ms={} overruns={} host_backpressure={} (fixed-memory summary; no per-frame latency samples)", run.ticks, run.elapsed.as_millis(), run.overruns, run.backpressure);
            print_histogram("tick_work", &timing.work);
            print_histogram("start_lateness", &timing.start_lateness);
            report_counts(&observed);
        }
    }
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let ticks = args
        .next()
        .map(|v| v.to_str().unwrap().parse::<usize>().unwrap())
        .unwrap_or(120);
    let policy = match args.next().as_deref().and_then(|v| v.to_str()) {
        None | Some("eager") => None,
        Some(value) => Some(ReplicationPolicy::new(value.parse().unwrap()).unwrap()),
    };
    let third = args.next();
    let summary = third.as_deref().is_some_and(|v| v == "--summary");
    let root = if summary {
        None
    } else {
        third.map(std::path::PathBuf::from)
    };
    assert!(
        ticks >= 1
            && if summary {
                ticks as u64 <= MAX_SOAK_TICKS
            } else {
                ticks <= MAX_RUN_TICKS
            }
    );
    assert!(args.next().is_none());
    if let Some(root) = &root {
        assert!(root.is_dir(), "existing private checkpoint root required");
    }
    println!("paced original fixture; one concurrent local consumer, no network; budget={:?}, checkpoints={}", policy.map(ReplicationPolicy::delta_bytes), root.is_some());
    run(false, ticks, policy, root.as_deref(), summary);
    run(true, ticks, policy, root.as_deref(), summary);
}
