//! Wall-clock paced original local fixture. No listener or external networking.
use flare_core::{
    AccountId, CharacterId, CheckpointCapture, ConnectionId, EntityId, PopulationCheckpoint, Vec3,
    MAX_ENTITIES, MAX_PLAYERS,
};
use flare_protocol::{decode_snapshot, encode_client};
use flare_server::{
    checkpoint::PeriodicCheckpoints,
    population::{
        read_latest_population_checkpoint, read_population_checkpoint,
        PeriodicPopulationCheckpoints,
    },
    soak::{
        fixture_movement, tick_start_clock, Bound, DeadlineSummary, FixtureInputClock, Histogram,
        PhaseTimingSummary, ProcessMemorySampler, RssSummary, SoakOptions, TickStartReader,
        TimingSummary, ViewLatencySummary, WorkWindow, RSS_SAMPLE_INTERVAL, RSS_WINDOW,
        WORK_WINDOW_TICKS,
    },
    Command, FrameError, Host, LocalClient, PacedProfile, PopulationPhaseProfile, RunReport,
    MAX_SOAK_TICKS, OUTPUT_CAPACITY,
};
use flare_sync::{ApplyStatus, ClientView, ReplicationPolicy, MAX_FULL_FRAME_BYTES};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const MAX_RUN_TICKS: usize = 3_600;
const POPULATION_INTERVAL: u64 = 30;
const POPULATION_SCOPE: u64 = 42;

struct PopulationTemp {
    path: PathBuf,
    ticks: u64,
}
impl Drop for PopulationTemp {
    fn drop(&mut self) {
        for tick in (POPULATION_INTERVAL..=self.ticks).step_by(POPULATION_INTERVAL as usize) {
            for suffix in [".flwc", ".flwc.pending"] {
                let _ = std::fs::remove_file(self.path.join(format!("tick-{tick:020}{suffix}")));
            }
        }
        let _ = std::fs::remove_dir(&self.path);
    }
}

struct Client {
    endpoint: LocalClient,
    own: EntityId,
    initial_position: Vec3,
    view: ClientView,
    last_input_tick: u64,
    last_applied_input: u64,
    checkpoint_view: Option<(u64, Vec3)>,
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
    full_bytes: u64,
    max_first_view_tick: u64,
    max_delivery_gap_ticks: u64,
    arrivals: Vec<(u64, Instant)>,
    latency_summary: Option<Box<ViewLatencySummary>>,
    last_ticks: Vec<u64>,
    movement_attempted: u64,
    movement_submitted: u64,
    movement_backpressure: u64,
    movement_closed: u64,
    movement_coalesced: u64,
    movement_unreached: u64,
    applied_input_min: u64,
    applied_input_max: u64,
    fixed_input: bool,
    oscillating: bool,
    max_displacement_squared: f32,
    max_final_displacement_squared: f32,
    sampled_entities: u64,
    max_view_entities: usize,
    population: bool,
    checkpoint_views: Vec<Option<(u64, Vec3)>>,
}

fn submit(client: &LocalClient, message: Command, observed: &mut Observed) {
    let movement = matches!(message, Command::Input(_));
    observed.movement_attempted += u64::from(movement);
    let bytes = encode_client(message).expect("original fixture message");
    match client.try_submit_frame(&bytes) {
        Ok(()) => {
            observed.upstream += bytes.len() as u64;
            observed.movement_submitted += u64::from(movement);
        }
        Err(FrameError::Backpressure) => {
            observed.ingress_backpressure += 1;
            observed.movement_backpressure += u64::from(movement);
        }
        Err(FrameError::Closed) => {
            observed.closed_submissions += 1;
            observed.movement_closed += u64::from(movement);
        }
        Err(error) => panic!("unexpected fixture submission: {error:?}"),
    }
}

enum ArrivalMode<'a> {
    Exact,
    Summary(&'a TickStartReader),
}

fn consume(
    mut clients: Vec<Client>,
    done: &AtomicBool,
    ticks: usize,
    policy: Option<ReplicationPolicy>,
    mut observed: Observed,
    arrivals: ArrivalMode<'_>,
    mut input_clock: Option<FixtureInputClock>,
) -> Observed {
    // One bounded observation for each successfully applied per-client snapshot.
    match arrivals {
        ArrivalMode::Exact => observed.arrivals = Vec::with_capacity(clients.len() * ticks),
        ArrivalMode::Summary(_) => observed.latency_summary = Some(Box::default()),
    }
    let origin = Instant::now();
    while !done.load(Ordering::Acquire) {
        // Fixed-rate input is independent of how many snapshots were received.
        // Coalesce expired opportunities; never replay a backlog after a stall.
        if let Some(due) = input_clock
            .as_mut()
            .and_then(|clock| clock.poll(origin.elapsed()))
        {
            observed.movement_coalesced += due.coalesced * clients.len() as u64;
            for client in &mut clients {
                client.last_input_tick = due.sequence;
                submit(
                    &client.endpoint,
                    Command::Input(fixture_movement(due.sequence, observed.oscillating)),
                    &mut observed,
                );
            }
        }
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
                    observed.full_bytes += bytes.len() as u64;
                    assert!(bytes.len() <= MAX_FULL_FRAME_BYTES);
                } else if let Some(policy) = policy {
                    assert!(bytes.len() <= policy.delta_bytes());
                }
                let previous_tick = client.view.latest_tick();
                match client.view.apply_status(&snapshot) {
                    ApplyStatus::Applied => {
                        let view = client.view.entities_sorted().unwrap();
                        let own = client.view.entity(client.own).expect("accepted own entity");
                        observed.max_displacement_squared = observed
                            .max_displacement_squared
                            .max(client.initial_position.distance_squared(own.position));
                        if observed.population && snapshot.tick % POPULATION_INTERVAL == 0 {
                            client.checkpoint_view = Some((snapshot.tick, own.position));
                        }
                        observed.sampled_entities += view.len() as u64;
                        observed.max_view_entities = observed.max_view_entities.max(view.len());
                        observed.applied += 1;
                        assert!(snapshot.last_input >= client.last_applied_input);
                        client.last_applied_input = snapshot.last_input;
                        if let Some(previous_tick) = previous_tick {
                            observed.max_delivery_gap_ticks = observed
                                .max_delivery_gap_ticks
                                .max(snapshot.tick - previous_tick);
                        } else {
                            observed.max_first_view_tick =
                                observed.max_first_view_tick.max(snapshot.tick);
                        }
                        match &arrivals {
                            ArrivalMode::Exact => {
                                assert!(observed.arrivals.len() < clients_capacity(ticks));
                                observed.arrivals.push((snapshot.tick, Instant::now()));
                            }
                            ArrivalMode::Summary(reader) => {
                                observed
                                    .latency_summary
                                    .as_mut()
                                    .expect("summary initialized")
                                    .record(reader, snapshot.tick, Instant::now());
                            }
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
                if input_clock.is_none() && next > client.last_input_tick {
                    client.last_input_tick = next;
                    // Fresh input only: no retry loop or replay of queued old inputs.
                    submit(
                        &client.endpoint,
                        Command::Input(fixture_movement(next, false)),
                        &mut observed,
                    );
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
    if observed.population {
        observed.checkpoint_views = clients
            .iter()
            .map(|client| client.checkpoint_view)
            .collect();
    }
    observed.applied_input_min = clients.iter().map(|c| c.last_applied_input).min().unwrap();
    observed.applied_input_max = clients.iter().map(|c| c.last_applied_input).max().unwrap();
    observed.max_final_displacement_squared = clients
        .iter()
        .filter_map(|client| {
            client
                .view
                .entity(client.own)
                .map(|own| client.initial_position.distance_squared(own.position))
        })
        .fold(0.0f32, f32::max);
    if let Some(clock) = input_clock {
        observed.movement_unreached = clock.remaining() * clients.len() as u64;
    }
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
    println!("layout={layout} players={MAX_PLAYERS} entities={MAX_ENTITIES} ticks={} elapsed_ms={} overruns={} host_backpressure={} replication_skipped={}",
        profile.run.ticks, profile.run.elapsed.as_millis(), profile.run.overruns, profile.run.backpressure,profile.run.replication_skipped);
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
    let mut deadlines = DeadlineSummary::default();
    for sample in &profile.samples {
        deadlines.record(*sample);
    }
    print_deadlines(&deadlines, profile.run.overruns);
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
    report_counts(&observed, &profile.run, ticks);
    if let Some(checkpoints) = profile.checkpoints {
        println!("checkpoints={checkpoints:?}");
        assert_eq!(checkpoints.submitted, checkpoints.written);
    }
}

fn report_counts(observed: &Observed, run: &RunReport, ticks: usize) {
    assert_eq!(
        observed.received,
        observed.applied + observed.missing + observed.stale
    );
    assert!(observed.received <= run.sent);
    assert!(observed.downstream <= run.snapshot_bytes);
    assert!(observed.full_bytes <= run.keyframe_bytes);
    assert!(run.max_keyframe_bytes <= run.max_snapshot_bytes);
    assert_eq!(
        observed.movement_attempted,
        observed.movement_submitted + observed.movement_backpressure + observed.movement_closed
    );
    assert!(run.movement_applied <= run.movement_accepted);
    assert!(run.movement_accepted <= observed.movement_submitted);
    if observed.fixed_input {
        assert_eq!(
            observed.movement_attempted + observed.movement_coalesced + observed.movement_unreached,
            ticks as u64 * MAX_PLAYERS as u64
        );
        assert!(observed.applied_input_max <= ticks as u64);
    }
    println!("encoded_bytes upstream={} downstream={} received={} applied={} full={} missing={} stale={} ingress_backpressure={} closed_submissions={}",
        observed.upstream, observed.downstream, observed.received, observed.applied, observed.full,
        observed.missing, observed.stale, observed.ingress_backpressure, observed.closed_submissions);
    println!("observed_last_tick min={} max={} clients_with_view={} (shutdown closes local endpoints; last queued snapshots may be unobserved)",
        observed.last_ticks.iter().min().unwrap(), observed.last_ticks.iter().max().unwrap(),
        observed.last_ticks.iter().filter(|&&tick| tick > 0).count());
    let max_final_age = observed
        .last_ticks
        .iter()
        .filter(|&&tick| tick > 0)
        .map(|&tick| ticks as u64 - tick)
        .max();
    println!("output_budget_telemetry sent={} deferred={} keyframe_deferred={} enqueued_bytes={} enqueued_keyframe_bytes={} peak_tick_bytes={} peak_tick_keyframe_bytes={} observed_keyframe_bytes={} unobserved_frames={} unobserved_bytes={}", run.sent, run.budget_deferred, run.keyframe_deferred, run.snapshot_bytes, run.keyframe_bytes, run.max_snapshot_bytes, run.max_keyframe_bytes, observed.full_bytes, run.sent-observed.received, run.snapshot_bytes-observed.downstream);
    println!("view_service max_first_view_tick={} max_delivery_gap_ticks={} max_final_age_ticks={max_final_age:?}", observed.max_first_view_tick, observed.max_delivery_gap_ticks);
    println!("movement_input fixed_clock={} attempted={} submitted={} accepted={} applied={} backpressure={} closed={} coalesced={} unreached={} observed_applied_sequence_min={} observed_applied_sequence_max={}", observed.fixed_input, observed.movement_attempted, observed.movement_submitted, run.movement_accepted, run.movement_applied, observed.movement_backpressure, observed.movement_closed, observed.movement_coalesced, observed.movement_unreached, observed.applied_input_min, observed.applied_input_max);
    println!("motion oscillating={} peak_observed_displacement_mm={} final_observed_displacement_mm={} sampled_entities={} max_view_entities={} applied_views={}", observed.oscillating, (observed.max_displacement_squared.sqrt()*1000.0).round() as u64, (observed.max_final_displacement_squared.sqrt()*1000.0).round() as u64, observed.sampled_entities, observed.max_view_entities, observed.applied);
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

fn print_deadlines(summary: &DeadlineSummary, overruns: u64) {
    assert_eq!(summary.excess.count(), overruns);
    assert_eq!(
        summary.work_over_budget + summary.late_start_exhausted + summary.both + summary.combined,
        overruns
    );
    println!("deadline_misses count={overruns} work_over_budget={} late_start_exhausted={} both={} combined={} (observable timing relationships, not CPU attribution)", summary.work_over_budget, summary.late_start_exhausted, summary.both, summary.combined);
    print_histogram("deadline_excess_misses_only", &summary.excess);
    for miss in summary.worst() {
        println!("deadline_miss tick={} class={:?} budget_ns={} excess_ns={} work_ns={} start_lateness_ns={}",
            miss.tick, miss.class, miss.budget.as_nanos(), miss.excess.as_nanos(), miss.work.as_nanos(), miss.start_lateness.as_nanos());
    }
}

fn print_window(label: &str, window: WorkWindow) {
    let bound = match window.p99 {
        Bound::AtMost(d) => format!("<={}", d.as_micros()),
        Bound::Above(d) => format!(">{}", d.as_micros()),
    };
    println!("work_window={label} first_tick={} last_tick={} samples={} p99_us={bound} max_us={} work_at_least_25ms={} p99_target_met={} overruns={}",window.first_tick,window.last_tick,window.ticks,window.max.as_micros(),window.target_misses,window.p99_target_met(),window.overruns);
}

enum Profile {
    Exact(PacedProfile),
    Summary(RunReport, Box<TimingSummary>),
    Phases(RunReport, Box<PhaseTimingSummary>),
    Population(Box<PopulationPhaseProfile>),
}

#[derive(Clone, Copy)]
struct ProfileMode {
    summary: bool,
    phase_summary: bool,
    fixed_input: bool,
    oscillating: bool,
    population: bool,
    memory: bool,
}

fn report_memory(layout: &str, summary: Option<RssSummary>) {
    let Some(summary) = summary else {
        println!("memory_rss layout={layout} status=unsupported_platform");
        return;
    };
    println!("memory_rss layout={layout} status={} sample_interval_ms={} valid={} unavailable={} first_kib={:?} first_elapsed_ms={:?} last_kib={:?} last_elapsed_ms={:?} min_kib={:?} max_kib={:?} (whole-process sampled RSS, not heap or proof of leak absence)",
        if summary.samples == 0 { "unavailable" } else { "observed" },
        RSS_SAMPLE_INTERVAL.as_millis(), summary.samples, summary.unavailable,
        summary.first.map(|s| s.kib), summary.first.map(|s| s.elapsed.as_millis()),
        summary.last.map(|s| s.kib), summary.last.map(|s| s.elapsed.as_millis()), summary.min_kib, summary.max_kib);
    for (label, window) in [
        ("first", summary.first_window),
        ("last_closed", summary.last_closed_window),
        ("last", summary.last_window),
    ] {
        if let Some(window) = window {
            println!("memory_window layout={layout} label={label} window_secs={} index={} valid={} first_elapsed_ms={} last_elapsed_ms={} first_kib={} last_kib={} min_kib={} max_kib={} (observed window, may be partial)",
                RSS_WINDOW.as_secs(), window.index, window.samples, window.first.elapsed.as_millis(), window.last.elapsed.as_millis(), window.first.kib, window.last.kib, window.min_kib, window.max_kib);
        }
    }
}

fn run(
    clustered: bool,
    ticks: usize,
    policy: Option<ReplicationPolicy>,
    root: Option<&Path>,
    mode: ProfileMode,
    output_budget: Option<usize>,
    keyframe_budget: Option<usize>,
) {
    let layout = if clustered {
        "clustered"
    } else {
        "distributed"
    };
    let mut host = policy.map_or_else(Host::default, Host::with_replication_policy);
    if mode.population {
        host = host.with_population_scope(POPULATION_SCOPE).unwrap();
    }
    if let Some(bytes) = output_budget {
        host = host
            .with_output_budget(bytes)
            .expect("valid aggregate fixture budget");
    }
    if let Some(bytes) = keyframe_budget {
        host = host
            .with_keyframe_budget(bytes)
            .expect("valid keyframe fixture budget");
    }
    let mut clients = Vec::with_capacity(MAX_PLAYERS);
    let mut observed = Observed {
        fixed_input: mode.fixed_input,
        oscillating: mode.oscillating,
        population: mode.population,
        ..Observed::default()
    };
    let mut input_clock = mode
        .fixed_input
        .then(|| FixtureInputClock::new(ticks as u64).unwrap());
    if let Some(clock) = input_clock.as_mut() {
        assert_eq!(clock.poll(Duration::ZERO).unwrap().sequence, 1);
    }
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
        submit(
            &endpoint,
            Command::Input(fixture_movement(1, mode.oscillating)),
            &mut observed,
        );
        clients.push(Client {
            endpoint,
            own,
            initial_position: position(at, clustered),
            view: ClientView::default(),
            last_input_tick: 1,
            last_applied_input: 0,
            checkpoint_view: None,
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
    let population_temp = mode.population.then(|| {
        let path = std::env::temp_dir().join(format!(
            "flare-paced-population-{}-{layout}",
            std::process::id()
        ));
        std::fs::create_dir(&path).expect("new private population fixture directory");
        PopulationTemp {
            path,
            ticks: ticks as u64,
        }
    });
    let population_worker = population_temp.as_ref().map(|temp| {
        PeriodicPopulationCheckpoints::start(
            temp.path.clone(),
            POPULATION_SCOPE,
            POPULATION_INTERVAL,
            ticks as u64 / POPULATION_INTERVAL,
        )
        .unwrap()
    });
    let done = AtomicBool::new(false);
    let (mut clock, reader) = if mode.summary {
        let (clock, reader) = tick_start_clock();
        (Some(clock), Some(reader))
    } else {
        (None, None)
    };
    let memory = mode.memory.then(ProcessMemorySampler::start).flatten();
    let (profile, observed) = thread::scope(|scope| {
        let consumer = scope.spawn(|| {
            consume(
                clients,
                &done,
                ticks,
                policy,
                observed,
                reader
                    .as_ref()
                    .map_or(ArrivalMode::Exact, ArrivalMode::Summary),
                input_clock,
            )
        });
        let stop = AtomicBool::new(false);
        let result = if let Some(worker) = population_worker {
            host.run_phase_summary_with_population_checkpoints(
                &stop,
                ticks as u64,
                clock.take().expect("summary clock"),
                worker,
            )
            .map(|profile| Profile::Population(Box::new(profile)))
        } else if mode.phase_summary {
            host.run_phase_summary_with_view_clock(
                &stop,
                ticks as u64,
                clock.take().expect("summary clock"),
            )
            .map(|(run, timing)| Profile::Phases(run, Box::new(timing)))
            .map_err(flare_server::checkpoint::CheckpointRunError::from)
        } else if mode.summary {
            host.run_summary_with_view_clock(
                &stop,
                ticks as u64,
                clock.take().expect("summary clock"),
            )
            .map(|(run, timing)| Profile::Summary(run, Box::new(timing)))
            .map_err(flare_server::checkpoint::CheckpointRunError::from)
        } else {
            host.run_profiled(&stop, ticks as u64, checkpoints)
                .map(Profile::Exact)
        };
        done.store(true, Ordering::Release);
        (result.unwrap(), consumer.join().unwrap())
    });
    if mode.memory {
        report_memory(
            layout,
            memory.map(|sampler| sampler.finish().expect("memory sampler joined")),
        );
    }
    let profile = match profile {
        Profile::Population(profile) => {
            verify_population(
                &host,
                &observed,
                &profile,
                population_temp.as_ref().unwrap(),
            );
            Profile::Phases(profile.run, Box::new(profile.timing))
        }
        other => other,
    };
    match profile {
        Profile::Exact(profile) => {
            assert!(output_budget.is_none_or(|cap| profile.run.max_snapshot_bytes <= cap));
            assert!(keyframe_budget.is_none_or(|cap| profile.run.max_keyframe_bytes <= cap));
            report(profile, observed, ticks, layout)
        }
        Profile::Summary(run, timing) => {
            assert!(output_budget.is_none_or(|cap| run.max_snapshot_bytes <= cap));
            assert!(keyframe_budget.is_none_or(|cap| run.max_keyframe_bytes <= cap));
            report_summary(run, &timing, &observed, ticks, layout)
        }
        Profile::Phases(run, timing) => {
            assert!(output_budget.is_none_or(|cap| run.max_snapshot_bytes <= cap));
            assert!(keyframe_budget.is_none_or(|cap| run.max_keyframe_bytes <= cap));
            report_summary(run, &timing.timing, &observed, ticks, layout);
            assert_eq!(timing.overruns, run.overruns);
            for (name, histogram) in [
                ("commands", &timing.commands),
                ("simulation", &timing.simulation),
                ("spatial_index", &timing.spatial_index),
                ("replication", &timing.replication),
                ("replication_relevance", &timing.replication_relevance),
                ("replication_staging", &timing.replication_staging),
                ("replication_selection", &timing.replication_selection),
                ("replication_frame", &timing.replication_frame),
                ("replication_enqueue", &timing.replication_enqueue),
                ("replication_other", &timing.replication_other),
                ("unattributed", &timing.unattributed),
            ] {
                assert_eq!(histogram.count(), run.ticks);
                print_histogram(name, histogram);
            }
            println!("phase_summary work_at_least_25ms={} deadline_overruns={} (wall-clock attribution, no CPU/preemption inference)",timing.target_misses,timing.overruns);
            let windows = &timing.work_windows;
            let partial = windows.partial();
            assert_eq!(
                windows.completed * WORK_WINDOW_TICKS + partial.map_or(0, |w| w.ticks),
                run.ticks
            );
            println!("work_windows window_ticks={WORK_WINDOW_TICKS} completed={} failed_p99_target={} (partial tail excluded)",windows.completed,windows.failed);
            for (label, window) in [
                ("first", windows.first),
                ("last", windows.last),
                ("worst_bound", windows.worst),
                ("partial", partial),
            ] {
                if let Some(window) = window {
                    print_window(label, window);
                }
            }
            for sample in timing.slowest() {
                println!("slow_tick tick={} work_us={} start_lateness_us={} overrun={} commands_us={} simulation_us={} spatial_index_us={} replication_us={} unattributed_us={}",
                    sample.tick,sample.work.as_micros(),sample.start_lateness.as_micros(),sample.overrun,
                    sample.phases.commands.as_micros(),sample.phases.simulation.as_micros(),sample.phases.spatial_index.as_micros(),sample.phases.replication.as_micros(),sample.unattributed.as_micros());
                println!("slow_replication tick={} relevance_us={} staging_us={} selection_us={} frame_us={} enqueue_us={} other_us={}", sample.tick, sample.phases.replica.relevance.as_micros(), sample.phases.replica.staging.as_micros(), sample.phases.replica.selection.as_micros(), sample.phases.replica.frame.as_micros(), sample.phases.enqueue.as_micros(), sample.phases.replication_other().as_micros());
            }
        }
        Profile::Population(_) => unreachable!("population evidence already handled"),
    }
}

fn verify_population(
    host: &Host,
    observed: &Observed,
    profile: &PopulationPhaseProfile,
    temp: &PopulationTemp,
) {
    let persisted = profile.checkpoints;
    assert_eq!(persisted.submitted, persisted.written);
    assert_eq!(profile.checkpoint_hook.count(), profile.run.ticks);
    assert_eq!(profile.capture_copy.count(), persisted.submitted);
    assert_eq!(
        persisted.written + persisted.skipped_busy + persisted.skipped_limit,
        temp.ticks / POPULATION_INTERVAL
    );
    assert!(persisted.written > 0);
    assert!(profile.run.movement_applied > 0);
    assert_eq!(host.unclaimed_character_count(), MAX_PLAYERS);
    let final_capture = host
        .capture_population_checkpoint(POPULATION_SCOPE)
        .unwrap();
    let final_world = CheckpointCapture::decode(final_capture.world_bytes()).unwrap();
    let mut verified = 0;
    let mut total_bytes = 0;
    for tick in (POPULATION_INTERVAL..=temp.ticks).step_by(POPULATION_INTERVAL as usize) {
        let path = temp.path.join(format!("tick-{tick:020}.flwc"));
        if !path.exists() {
            continue;
        }
        let bytes = read_population_checkpoint(&path, POPULATION_SCOPE).unwrap();
        let capture = PopulationCheckpoint::decode(&bytes, POPULATION_SCOPE).unwrap();
        assert_eq!(capture.tick(), tick);
        assert_eq!(capture.characters().len(), MAX_PLAYERS);
        for (index, r) in capture.characters().iter().enumerate() {
            assert_eq!(
                (r.account, r.character, r.dimension),
                (
                    AccountId(index as u64 + 1),
                    CharacterId(index as u64 + 1),
                    0
                )
            );
        }
        let world = CheckpointCapture::decode(capture.world_bytes()).unwrap();
        assert_eq!(world.high_water(), final_world.high_water());
        assert!(world.entities().eq(final_world.entities()));
        verified += 1;
        total_bytes += bytes.len();
    }
    assert_eq!(verified, persisted.written);
    let started = Instant::now();
    let latest = read_latest_population_checkpoint(&temp.path, POPULATION_SCOPE).unwrap();
    assert_eq!(Some(latest.tick), persisted.last_written_tick);
    assert_eq!(latest.pending_count, 0);
    let capture = PopulationCheckpoint::decode(&latest.bytes, POPULATION_SCOPE).unwrap();
    assert_eq!(capture.characters().len(), MAX_PLAYERS);
    let final_match = latest.tick == host.world().tick();
    if final_match {
        assert_eq!(capture.characters(), final_capture.characters());
    }
    let mut matching_view_samples = 0;
    assert_eq!(observed.checkpoint_views.len(), MAX_PLAYERS);
    for (r, view) in capture.characters().iter().zip(&observed.checkpoint_views) {
        if let Some((tick, position)) = view {
            if *tick == latest.tick {
                assert_eq!(r.position, *position);
                matching_view_samples += 1;
            }
        }
    }
    let mut restored = Host::from_population_checkpoint(&latest.bytes, POPULATION_SCOPE).unwrap();
    let restore_us = started.elapsed().as_micros();
    let clients: Vec<_> = capture
        .characters()
        .iter()
        .map(|r| {
            let client = restored
                .admit_saved_fixture(r.account, ConnectionId(r.account.0 + 1000), r.character)
                .unwrap();
            let session = restored.world().session(client.session()).unwrap();
            assert!(session.entity.0 > final_world.high_water());
            assert_eq!(session.last_applied_input, 0);
            let entity = restored.world().entities()[&session.entity];
            assert_eq!(
                (entity.position, entity.dimension),
                (r.position, r.dimension)
            );
            client
        })
        .collect();
    let full = restored.tick_once().unwrap();
    assert_eq!((full.sent, full.backpressure), (MAX_PLAYERS, 0));
    for client in clients {
        let view = client.try_receive().unwrap();
        assert_eq!(
            (view.tick, view.baseline, view.last_input),
            (latest.tick + 1, None, 0)
        );
    }
    println!("population_persistence submitted={} written={} skipped_busy={} skipped_limit={} verified={} total_checkpoint_bytes={} latest_tick={} final_tick={} final_roster_comparison={} matching_client_view_samples={} fresh_views={} restore_us={restore_us}", persisted.submitted, persisted.written, persisted.skipped_busy, persisted.skipped_limit, verified, total_bytes, latest.tick, host.world().tick(), final_match, matching_view_samples, full.sent);
    print_histogram("population_checkpoint_hook", &profile.checkpoint_hook);
    print_histogram("population_capture_copy", &profile.capture_copy);
}

fn report_summary(
    run: RunReport,
    timing: &TimingSummary,
    observed: &Observed,
    ticks: usize,
    layout: &str,
) {
    assert_eq!(run.ticks, ticks as u64);
    assert_eq!(timing.work.count(), run.ticks);
    assert_eq!(timing.start_lateness.count(), run.ticks);
    assert_eq!(timing.work.max(), Some(run.max_tick_time));
    assert!(observed.arrivals.is_empty());
    let latency = observed
        .latency_summary
        .as_ref()
        .expect("summary latency initialized");
    assert_eq!(
        latency.latency.count() + latency.unmatched,
        observed.applied
    );
    println!("layout={layout} players={MAX_PLAYERS} entities={MAX_ENTITIES} ticks={} elapsed_ms={} overruns={} host_backpressure={} replication_skipped={} (fixed-memory summary; no per-frame transcript)", run.ticks, run.elapsed.as_millis(), run.overruns, run.backpressure,run.replication_skipped);
    print_histogram("tick_work", &timing.work);
    print_histogram("start_lateness", &timing.start_lateness);
    print_deadlines(&timing.deadlines, run.overruns);
    print_histogram("tick_start_to_applied_view", &latency.latency);
    println!(
        "view_latency_coverage matched={} unmatched={} applied={}",
        latency.latency.count(),
        latency.unmatched,
        observed.applied
    );
    report_counts(observed, &run, ticks);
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
    let mut third = args.next();
    let output_budget = if third.as_deref().is_some_and(|v| v == "--output-budget") {
        let bytes = args
            .next()
            .expect("aggregate budget bytes")
            .to_str()
            .unwrap()
            .parse()
            .unwrap();
        // Validate before creating any checkpoint directories or running either layout.
        assert!(
            Host::default().with_output_budget(bytes).is_ok(),
            "invalid aggregate output budget"
        );
        third = args.next();
        Some(bytes)
    } else {
        None
    };
    let keyframe_budget = if third.as_deref().is_some_and(|v| v == "--keyframe-budget") {
        let bytes = args
            .next()
            .expect("keyframe budget bytes")
            .to_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            Host::default().with_keyframe_budget(bytes).is_ok(),
            "invalid keyframe budget"
        );
        third = args.next();
        Some(bytes)
    } else {
        None
    };
    let fixed_input = third.as_deref().is_some_and(|v| v == "--fixed-input");
    if fixed_input {
        third = args.next();
    }
    let oscillating = third.as_deref().is_some_and(|v| v == "--oscillating");
    if oscillating {
        assert!(fixed_input, "oscillating motion requires fixed input");
        third = args.next();
    }
    let population = third
        .as_deref()
        .is_some_and(|v| v == "--population-checkpoints");
    if population {
        third = args.next();
        assert!(
            fixed_input
                && oscillating
                && (POPULATION_INTERVAL as usize..=MAX_RUN_TICKS).contains(&ticks),
            "population profile requires fixed oscillating inputs and 30..=3600 ticks"
        );
        assert!(
            third.as_deref().is_some_and(|v| v == "--phases"),
            "population profile requires --phases"
        );
    }
    let phase_summary = third.as_deref().is_some_and(|v| v == "--phases");
    let summary = phase_summary || third.as_deref().is_some_and(|v| v == "--summary");
    let options = if summary {
        SoakOptions::parse(args.by_ref()).expect("valid summary options")
    } else {
        SoakOptions::default()
    };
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
    println!("paced original fixture; one concurrent local consumer, no network; budget={:?}, output_budget={output_budget:?}, keyframe_budget={keyframe_budget:?}, fixed_input={fixed_input}, checkpoints={}, population_checkpoints={population}, phase_summary={phase_summary}, layout={:?}, memory={}", policy.map(ReplicationPolicy::delta_bytes), root.is_some() || population, options.layout, options.memory);
    let mode = ProfileMode {
        summary,
        phase_summary,
        fixed_input,
        oscillating,
        population,
        memory: options.memory,
    };
    for &clustered in options.layout.clustered_flags() {
        run(
            clustered,
            ticks,
            policy,
            root.as_deref(),
            mode,
            output_budget,
            keyframe_budget,
        );
    }
}
