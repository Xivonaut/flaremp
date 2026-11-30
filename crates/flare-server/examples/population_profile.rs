//! Original bounded world/character checkpoint roundtrip; no game integration.
use flare_core::{
    AccountId, CharacterId, CheckpointCapture, ConnectionId, Input, Vec3, MAX_ENTITIES, MAX_PLAYERS,
};
use flare_server::{
    population::{read_population_checkpoint, write_population_checkpoint},
    Command, Host,
};
use std::{fs, path::PathBuf, time::Instant};

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        for name in [
            "population.flwc",
            "population.flwc.pending",
            "population-next.flwc",
            "population-next.flwc.pending",
        ] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let players: usize = args
        .next()
        .map_or(MAX_PLAYERS, |s| s.parse().expect("players"));
    let entities: usize = args
        .next()
        .map_or(MAX_ENTITIES, |s| s.parse().expect("entities"));
    let logout_cycle = match args.next().as_deref() {
        None => false,
        Some("--logout-cycle") => true,
        _ => panic!("invalid population profile mode"),
    };
    assert!(
        (1..=MAX_PLAYERS).contains(&players)
            && (players..=MAX_ENTITIES).contains(&entities)
            && args.next().is_none()
    );
    let mut source = if logout_cycle {
        Host::default().with_population_scope(42).unwrap()
    } else {
        Host::default()
    };
    for i in 0..entities - players {
        source
            .spawn_fixture_object(
                (i % 4) as u32,
                Vec3::new((i % 100) as f32, (i / 100) as f32, 0.0),
            )
            .unwrap();
    }
    let clients: Vec<_> = (1..=players as u64)
        .map(|id| {
            source
                .admit_fixture(
                    AccountId(id),
                    ConnectionId(id),
                    CharacterId(id),
                    (id % 4) as u32,
                    Vec3::new(id as f32, 0.0, 0.0),
                )
                .unwrap()
        })
        .collect();
    for c in &clients {
        c.try_submit(Command::Input(Input {
            sequence: 1,
            x: 1.0,
            y: 0.0,
        }))
        .unwrap();
    }
    let tick = source.tick_once().unwrap();
    assert_eq!(tick.movement_applied, players);
    let logout_us = if logout_cycle {
        let before = source.capture_population_checkpoint(42).unwrap();
        let start = Instant::now();
        for c in &clients {
            source.logout_fixture(c.session()).unwrap();
        }
        let elapsed = start.elapsed().as_micros();
        assert_eq!(source.unclaimed_character_count(), players);
        assert_eq!(source.world().entities().len(), entities - players);
        assert_eq!(
            source
                .capture_population_checkpoint(42)
                .unwrap()
                .characters(),
            before.characters()
        );
        assert!(clients.iter().all(|c| c.try_receive().is_err()));
        elapsed
    } else {
        0
    };
    let start = Instant::now();
    let capture = source.capture_population_checkpoint(42).unwrap();
    let capture_us = start.elapsed().as_micros();
    let high_water = CheckpointCapture::decode(capture.world_bytes())
        .unwrap()
        .high_water();
    let root =
        std::env::temp_dir().join(format!("flare-population-profile-{}", std::process::id()));
    fs::create_dir(&root).expect("new owned fixture directory");
    let dir = Temp(root);
    let path = dir.0.join("population.flwc");
    let start = Instant::now();
    let bytes = write_population_checkpoint(&path, &capture).unwrap();
    let write_us = start.elapsed().as_micros();
    source.shutdown();
    drop(clients);
    let start = Instant::now();
    let saved = read_population_checkpoint(&path, 42).unwrap();
    let mut recovered = Host::from_population_checkpoint(&saved, 42).unwrap();
    let restore_us = start.elapsed().as_micros();
    assert_eq!(saved, capture.encode());
    assert_eq!(recovered.world().tick(), 1);
    assert_eq!(recovered.unclaimed_character_count(), players);
    let start = Instant::now();
    let clients: Vec<_> = capture
        .characters()
        .iter()
        .map(|r| {
            let client = recovered
                .admit_saved_fixture(r.account, ConnectionId(r.account.0 + 1000), r.character)
                .unwrap();
            let session = recovered.world().session(client.session()).unwrap();
            let entity = recovered.world().entities()[&session.entity];
            assert!(session.entity.0 > high_water);
            assert_eq!(
                (
                    entity.dimension,
                    entity.position,
                    session.last_applied_input
                ),
                (r.dimension, r.position, 0)
            );
            client
        })
        .collect();
    let admission_us = start.elapsed().as_micros();
    let start = Instant::now();
    let report = recovered.tick_once().unwrap();
    let first_tick_us = start.elapsed().as_micros();
    assert_eq!((report.sent, report.backpressure), (players, 0));
    for c in &clients {
        let snapshot = c.try_receive().unwrap();
        assert_eq!(
            (snapshot.tick, snapshot.baseline, snapshot.last_input),
            (2, None, 0)
        );
    }
    assert_eq!(recovered.world().entities().len(), entities);
    assert_eq!(recovered.unclaimed_character_count(), 0);
    assert_eq!(
        recovered
            .capture_population_checkpoint(42)
            .unwrap()
            .characters(),
        capture.characters()
    );
    let mut second_restore_us = 0;
    let mut second_login_us = 0;
    if logout_cycle {
        recovered.shutdown();
        assert_eq!(recovered.unclaimed_character_count(), players);
        let next = recovered.capture_population_checkpoint(42).unwrap();
        assert_eq!(next.characters(), capture.characters());
        let next_path = dir.0.join("population-next.flwc");
        write_population_checkpoint(&next_path, &next).unwrap();
        let start = Instant::now();
        let raw = read_population_checkpoint(&next_path, 42).unwrap();
        let mut replacement = Host::from_population_checkpoint(&raw, 42).unwrap();
        second_restore_us = start.elapsed().as_micros();
        let next_high_water = CheckpointCapture::decode(next.world_bytes())
            .unwrap()
            .high_water();
        let start = Instant::now();
        let second: Vec<_> = next
            .characters()
            .iter()
            .map(|r| {
                let c = replacement
                    .admit_saved_fixture(r.account, ConnectionId(r.account.0 + 2000), r.character)
                    .unwrap();
                let session = replacement.world().session(c.session()).unwrap();
                let own = replacement.world().entities()[&session.entity];
                assert!(own.id.0 > next_high_water);
                assert_eq!(
                    (own.position, own.dimension, session.last_applied_input),
                    (r.position, r.dimension, 0)
                );
                c
            })
            .collect();
        second_login_us = start.elapsed().as_micros();
        assert_eq!(replacement.tick_once().unwrap().sent, players);
        assert!(second
            .iter()
            .all(|c| c.try_receive().unwrap().baseline.is_none()));
        assert_eq!(replacement.unclaimed_character_count(), 0);
        assert_eq!(fs::read(&path).unwrap(), saved);
    }
    println!("original_population players={players} entities={entities} logout_cycle={logout_cycle} logout_us={logout_us} checkpoint_bytes={bytes} capture_us={capture_us} publish_us={write_us} read_restore_us={restore_us} admission_us={admission_us} first_tick_us={first_tick_us} fresh_views={} full_view_bytes={} second_restore_us={second_restore_us} second_login_us={second_login_us}",report.sent,report.snapshot_bytes);
}
