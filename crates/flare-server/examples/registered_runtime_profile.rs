//! Local synthetic tick/refresh timings; no transport or distributed lease.
use flare_core::{AccountId, CharacterId, ConnectionId, Input, Vec3, MAX_ENTITIES, MAX_PLAYERS};
use flare_server::{
    authority::{
        registry::initialize_registry,
        runtime::{RegisteredRuntime, RegisteredRuntimeStatus, RuntimeRefreshPolicy},
        LocalAuthority,
    },
    Command,
};
use flare_sync::ClientView;
use std::{fs, path::PathBuf, time::Instant};

struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn report(label: &str, mut values: Vec<u128>) {
    values.sort_unstable();
    let percentile = |p: usize| values[(values.len() * p).div_ceil(100) - 1];
    println!(
        "{label}_samples={} {label}_p50_us={} {label}_p95_us={} {label}_p99_us={}",
        values.len(),
        percentile(50),
        percentile(95),
        percentile(99)
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let ticks = args.next().map_or(120, |v| v.parse::<usize>().unwrap());
    assert!((1..=600).contains(&ticks) && args.next().is_none());
    for layout in ["distributed", "clustered", "clustered_spread"] {
        let clustered = layout != "distributed";
        let root = std::env::temp_dir().join(format!(
            "flare-runtime-profile-{}-{layout}",
            std::process::id()
        ));
        fs::create_dir(&root).expect("exclusive fixture directory");
        let dir = TempDir(root);
        let (mut owner, ticket) = LocalAuthority::new(1, 1).unwrap();
        for i in 0..MAX_ENTITIES - MAX_PLAYERS {
            let position = if layout == "clustered_spread" {
                Vec3::new((i % 100) as f32 / 10.0, (i / 100) as f32 / 10.0, 0.0)
            } else if clustered {
                Vec3::default()
            } else {
                Vec3 {
                    x: (i % 100) as f32 * 30.0,
                    y: (i / 100) as f32 * 30.0,
                    z: 0.0,
                }
            };
            owner.spawn_object(&ticket, 0, position).unwrap();
        }
        let genesis = ticket.identity();
        let head = initialize_registry(&dir.0, genesis).unwrap();
        let mut runtime = RegisteredRuntime::bind(
            owner,
            ticket,
            &dir.0,
            genesis,
            head,
            RuntimeRefreshPolicy::new(512, 1000).unwrap(),
        )
        .unwrap();
        let mut clients = Vec::new();
        for id in 1..=MAX_PLAYERS as u64 {
            let position = if clustered {
                Vec3::default()
            } else {
                Vec3 {
                    x: ((id - 1) % 16) as f32 * 180.0,
                    y: ((id - 1) / 16) as f32 * 360.0,
                    z: 0.0,
                }
            };
            clients.push(
                runtime
                    .admit(
                        AccountId(id),
                        ConnectionId(id),
                        CharacterId(id),
                        0,
                        position,
                    )
                    .unwrap(),
            );
        }
        let mut views: Vec<_> = (0..MAX_PLAYERS).map(|_| ClientView::default()).collect();
        let mut tick_samples = Vec::new();
        let mut refresh_samples = Vec::new();
        let mut encoded_bytes = 0usize;
        for tick in 1..=ticks {
            for client in &clients {
                client
                    .try_submit(Command::Input(Input {
                        sequence: tick as u64,
                        x: if tick % 2 == 0 { 1.0 } else { -1.0 },
                        y: 0.0,
                    }))
                    .unwrap();
            }
            if (tick - 1) % 8 == 0
                || matches!(
                    runtime.status(),
                    RegisteredRuntimeStatus::RefreshRequired { .. }
                )
            {
                let start = Instant::now();
                runtime.refresh().unwrap();
                refresh_samples.push(start.elapsed().as_micros());
            }
            let start = Instant::now();
            let result = runtime.tick().unwrap();
            tick_samples.push(start.elapsed().as_micros());
            assert_eq!(result.sent, MAX_PLAYERS);
            assert_eq!(result.tick, tick as u64);
            for (client, view) in clients.iter().zip(&mut views) {
                let snapshot = client.try_receive().unwrap();
                assert_eq!(snapshot.tick, result.tick);
                assert!(view.apply(&snapshot));
                encoded_bytes += snapshot.encoded_bytes();
                client
                    .try_submit(Command::Acknowledge(snapshot.tick))
                    .unwrap();
            }
        }
        assert_eq!(runtime.world().unwrap().entities().len(), MAX_ENTITIES);
        println!("layout={layout} ticks={ticks} players={MAX_PLAYERS} entities={MAX_ENTITIES} verified_frames={} estimated_payload_bytes={encoded_bytes}", ticks * MAX_PLAYERS);
        report("tick", tick_samples);
        report("refresh", refresh_samples);
        runtime.close();
    }
}
