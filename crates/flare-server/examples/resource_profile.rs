//! Original local config-selected resource host under the same two synthetic layouts.
use flare_core::{AccountId, CharacterId, ConnectionId, Input, Vec3, MAX_ENTITIES, MAX_PLAYERS};
use flare_protocol::{decode_snapshot, encode_client};
use flare_resources::{fixture::ResourceTickSample, load_plan, Plan, ResourceId};
use flare_server::{resources::FixtureHost, Command};
use std::{collections::BTreeMap, path::Path, time::Instant};

fn position(index: usize, clustered: bool) -> Vec3 {
    let spacing = if clustered { 1.0 } else { 100.0 };
    Vec3::new(
        (index % 100) as f32 * spacing,
        (index / 100) as f32 * spacing,
        0.0,
    )
}
fn percentile(sorted: &[u128], p: usize) -> u128 {
    sorted[(sorted.len() * p).div_ceil(100) - 1]
}
fn profile(plan: &Plan, ticks: usize, clustered: bool, inspect: bool) {
    let (mut host, _) = FixtureHost::start_builtin(plan).unwrap();
    let mut clients = Vec::with_capacity(MAX_PLAYERS);
    for i in 0..MAX_PLAYERS {
        let id = i as u64 + 1;
        let at = if clustered {
            i
        } else {
            i * MAX_ENTITIES / MAX_PLAYERS
        };
        clients.push(
            host.admit_fixture(
                AccountId(id),
                ConnectionId(id),
                CharacterId(id),
                0,
                position(at, clustered),
            )
            .unwrap(),
        );
    }
    for i in MAX_PLAYERS..MAX_ENTITIES {
        host.spawn_fixture_object(0, position(i, clustered))
            .unwrap();
    }
    let mut samples = Vec::with_capacity(ticks);
    let mut observations: BTreeMap<ResourceId, Vec<ResourceTickSample>> = BTreeMap::new();
    let (mut upstream, mut downstream, mut outputs, mut work_units, mut backpressure) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    for tick in 1..=ticks {
        let input = encode_client(Command::Input(Input {
            sequence: tick as u64,
            x: 1.0,
            y: 0.0,
        }))
        .unwrap();
        for client in &clients {
            client.try_submit_frame(&input).unwrap();
            upstream += input.len();
        }
        let start = Instant::now();
        let (report, resource_samples) = if inspect {
            let profiled = host.tick_once_resource_profiled().unwrap();
            (profiled.tick, profiled.resources)
        } else {
            (host.tick_once().unwrap(), Vec::new())
        };
        samples.push(start.elapsed().as_micros());
        for sample in resource_samples {
            observations
                .entry(sample.resource.clone())
                .or_default()
                .push(sample);
        }
        assert_eq!(report.host.tick, tick as u64);
        assert_eq!(report.resources.tick, report.host.tick);
        assert_eq!(report.host.sent, MAX_PLAYERS);
        assert_eq!(report.host.rejected, 0);
        assert!(report.resources.outcomes.iter().all(|o| o.fault.is_none()));
        assert_eq!(
            report.resources.outputs.last().unwrap().value,
            MAX_ENTITIES as i64
        );
        outputs += report.resources.outputs.len();
        work_units += report
            .resources
            .outcomes
            .iter()
            .map(|o| o.work_units)
            .sum::<usize>();
        backpressure += report.host.backpressure;
        for client in &clients {
            let bytes = client.try_receive_frame().unwrap();
            downstream += bytes.len();
            let decoded = decode_snapshot(&bytes).unwrap();
            assert_eq!(decoded.tick, tick as u64);
            let ack = encode_client(Command::Acknowledge(decoded.tick)).unwrap();
            client.try_submit_frame(&ack).unwrap();
            upstream += ack.len();
        }
    }
    samples.sort_unstable();
    println!("layout={} players={} entities={} ticks={ticks} p50_us={} p95_us={} p99_us={} max_us={} upstream_bytes={upstream} downstream_bytes={downstream} resource_outputs={outputs} resource_work_units={work_units} backpressure={backpressure}", if clustered { "clustered" } else { "distributed" }, clients.len(), host.world().entities().len(), percentile(&samples,50), percentile(&samples,95), percentile(&samples,99), samples[ticks-1]);
    assert_eq!(outputs, ticks * 2);
    assert_eq!(work_units, ticks * 5);
    assert_eq!(backpressure, 0);
    for (id, observations) in observations {
        assert_eq!(observations.len(), ticks);
        let latest = observations.last().unwrap();
        let mut elapsed: Vec<u128> = observations
            .iter()
            .map(|sample| sample.elapsed.unwrap().as_nanos())
            .collect();
        elapsed.sort_unstable();
        let work: usize = observations.iter().map(|s| s.work_units).sum();
        let outputs: usize = observations.iter().map(|s| s.committed_outputs).sum();
        println!("resource={} generation={} samples={} elapsed_ns_p50={} p95={} p99={} max={} logical_bytes={} declared_memory_kib={} declared_cpu_us={} fuel={} work={} committed_outputs={} declared_events={} (local elapsed, not CPU/RSS/wire)", id.as_str(), latest.generation, elapsed.len(), percentile(&elapsed,50), percentile(&elapsed,95), percentile(&elapsed,99), elapsed[elapsed.len()-1], latest.logical_resident_bytes, latest.declared_budget.memory_kib, latest.declared_budget.cpu_us_per_tick, latest.fuel, work, outputs, latest.declared_budget.events_per_tick);
    }
    host.shutdown().unwrap();
}
fn main() {
    let ticks = std::env::args()
        .nth(1)
        .map(|v| v.parse::<usize>().unwrap())
        .unwrap_or(120);
    let mode = std::env::args().nth(2);
    assert!(
        (1..=3600).contains(&ticks)
            && mode.as_deref().is_none_or(|v| v == "inspect")
            && std::env::args().nth(3).is_none()
    );
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/synthetic-gamemode");
    let plan = load_plan(&root.join("server.flare"), &root.join("resources")).unwrap();
    println!("original local unpaced eager host including fixed resource ticks; encode/decode outside timing; no wire bandwidth or actual scripts");
    profile(&plan, ticks, false, mode.is_some());
    profile(&plan, ticks, true, mode.is_some());
}
