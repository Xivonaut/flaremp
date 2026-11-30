use flare_client::asset_view_export::{export_full_view, AssetViewBatch, MAX_ASSET_VIEW_BATCH};
use flare_client::diagnostic_readout::{FixtureJson, FixtureReadout};
use flare_client::diagnostics::Diagnostics;
use flare_client::entity_stream::{
    Completion, EntityStream, LoadResult, StreamAction, StreamPolicy,
};
use flare_client::{
    AdaptiveRemoteScene, ClockPolicy, CorrectionMode, RemoteScene, SmoothedPredictor,
    SmoothingPolicy,
};
use flare_core::{AccountId, CharacterId, ConnectionId, Input, Vec3, World};
use flare_sync::{ApplyStatus, ClientReplica, ClientView, SpatialIndex};
use std::io::{self, Write};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
enum OutputMode {
    Human,
    DiagnosticsJson,
    AssetView,
    AssetViewStream,
}

fn write_binary_stdout(bytes: &[u8]) {
    let mut stdout = io::stdout().lock();
    if let Err(error) = stdout.write_all(bytes).and_then(|()| stdout.flush()) {
        eprintln!("local asset view output failed: {error}");
        std::process::exit(1);
    }
}

fn main() {
    let mut args = std::env::args_os().skip(1).peekable();
    if args.peek().is_some_and(|arg| {
        arg == "--pipe-fixture"
            || arg == "--pipe-reconnect-first"
            || arg == "--pipe-reconnect-crash"
            || arg == "--pipe-reconnect-input-cut"
            || arg == "--pipe-reconnect-second"
    }) {
        let mode = args.next().expect("checked mode");
        let ticks = args
            .next()
            .and_then(|arg| arg.to_str()?.parse::<u64>().ok());
        let result = match (ticks, args.next(), args.next()) {
            (Some(ticks), None, None) if mode == "--pipe-fixture" => flare_client::pipe_fixture::run(
                &mut io::stdin().lock(),
                &mut io::stdout().lock(),
                ticks,
            ),
            (Some(ticks), None, None) if mode == "--pipe-reconnect-first" => flare_client::pipe_fixture::run_first(&mut io::stdin().lock(), &mut io::stdout().lock(), ticks),
            (Some(ticks), None, None) if mode == "--pipe-reconnect-crash" => flare_client::pipe_fixture::run_crash_first(&mut io::stdin().lock(), &mut io::stdout().lock(), &mut io::stderr().lock(), ticks),
            (Some(ticks), None, None) if mode == "--pipe-reconnect-input-cut" => flare_client::pipe_fixture::run_input_cut_first(&mut io::stdin().lock(), &mut io::stdout().lock(), &mut io::stderr().lock(), ticks),
            (Some(prior), Some(second), None) if mode == "--pipe-reconnect-second" => match second.to_str().and_then(|s| s.parse::<u64>().ok()) {
                Some(ticks) => flare_client::pipe_fixture::run_resumed(&mut io::stdin().lock(), &mut io::stdout().lock(), prior, ticks),
                None => Err("invalid reconnect tick limit".into()),
            },
            _ => Err("usage: flare-client-fixture --pipe-fixture TICKS | --pipe-reconnect-first TICKS | --pipe-reconnect-crash TICKS | --pipe-reconnect-input-cut TICKS | --pipe-reconnect-second FIRST SECOND".into()),
        };
        match result {
            Ok(report) => eprintln!("pipe_fixture_client {report}"),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        return;
    }
    let mode = match (args.next(), args.next()) {
        (None, None) => OutputMode::Human,
        (Some(arg), None) if arg == "--diagnostics-json" => OutputMode::DiagnosticsJson,
        (Some(arg), None) if arg == "--asset-view" => OutputMode::AssetView,
        (Some(arg), None) if arg == "--asset-view-stream" => OutputMode::AssetViewStream,
        (Some(arg), None) if arg == "--help" => {
            println!("FLAREMP local client fixture (no game or network)\nUsage: flare-client-fixture [--diagnostics-json | --asset-view | --asset-view-stream | --help]");
            return;
        }
        _ => {
            eprintln!("Usage: flare-client-fixture [--diagnostics-json | --asset-view | --asset-view-stream | --help]");
            std::process::exit(2);
        }
    };
    let mut world = World::default();
    let own_session = world
        .join(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    let remote_session = world
        .join(
            AccountId(2),
            ConnectionId(2),
            CharacterId(2),
            0,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .unwrap();
    let own = world.session(own_session).unwrap().entity;
    let remote = world.session(remote_session).unwrap().entity;
    let mut predictor =
        SmoothedPredictor::new(world.entities()[&own], 0, 0, SmoothingPolicy::default()).unwrap();
    let mut scene = RemoteScene::new(own);
    let mut adaptive = AdaptiveRemoteScene::new(own, ClockPolicy::default());
    let mut stream = EntityStream::new(own, 1, StreamPolicy::default()).unwrap();
    let mut diagnostics = Diagnostics::default();
    let mut replica = ClientReplica::default();
    let mut view = ClientView::default();
    let mut asset_view_batch =
        matches!(mode, OutputMode::AssetViewStream).then(|| AssetViewBatch::new(own));
    for sequence in 1..=3 {
        let input = Input {
            sequence,
            x: 1.0,
            y: 0.0,
        };
        predictor.predict(input).unwrap();
        world.move_input(own_session, input).unwrap();
        world.move_input(remote_session, input).unwrap();
        world.step();
        let snapshot = replica
            .snapshot(&SpatialIndex::build(&world), own_session)
            .unwrap();
        let started = Instant::now();
        let now = Duration::from_micros(sequence * 33_334);
        let status = view.apply_status(&snapshot);
        assert_eq!(status, ApplyStatus::Applied);
        diagnostics
            .snapshot(now, snapshot.tick, snapshot.encoded_bytes() as u64, status)
            .unwrap();
        let correction = predictor
            .reconcile(
                view.entities().unwrap()[&own],
                snapshot.tick,
                snapshot.last_input,
            )
            .unwrap();
        diagnostics.correction(correction).unwrap();
        scene.sync(&view).unwrap();
        adaptive.sync(&view, now).unwrap();
        stream.sync(&view).unwrap();
        let frame = stream.frame();
        diagnostics
            .frame(now, started.elapsed(), &predictor, &adaptive, &frame)
            .unwrap();
        for action in frame.actions {
            if let StreamAction::Load(job) = action {
                stream.complete(Completion::new(job, LoadResult::Prepared));
            }
        }
        assert!(replica.acknowledge(snapshot.tick));
        if let Some(batch) = &mut asset_view_batch {
            batch.capture(&view).expect("bounded accepted local view");
        }
    }
    let interpolated = scene.track(remote).unwrap().sample_at(2, 0.5).unwrap();
    // Two locally predicted inputs coalesce into one server step. Prediction
    // immediately reconciles, but the visible correction blends for 120 ms.
    for sequence in 4..=5 {
        let input = Input {
            sequence,
            x: 1.0,
            y: 0.0,
        };
        predictor.predict(input).unwrap();
        world.move_input(own_session, input).unwrap();
    }
    world.step();
    let snapshot = replica
        .snapshot(&SpatialIndex::build(&world), own_session)
        .unwrap();
    let started = Instant::now();
    let now = Duration::from_micros(4 * 33_334);
    let status = view.apply_status(&snapshot);
    assert_eq!(status, ApplyStatus::Applied);
    diagnostics
        .snapshot(now, snapshot.tick, snapshot.encoded_bytes() as u64, status)
        .unwrap();
    let before = predictor.render_position();
    let correction = predictor
        .reconcile(
            view.entities().unwrap()[&own],
            snapshot.tick,
            snapshot.last_input,
        )
        .unwrap();
    assert_eq!(correction.mode, CorrectionMode::Blended);
    diagnostics.correction(correction).unwrap();
    adaptive.sync(&view, now).unwrap();
    stream.sync(&view).unwrap();
    diagnostics
        .frame(
            now,
            started.elapsed(),
            &predictor,
            &adaptive,
            &stream.frame(),
        )
        .unwrap();
    assert_eq!(
        predictor.predicted_position(),
        world.entities()[&own].position
    );
    assert_eq!(predictor.render_position(), before);
    let midpoint = predictor.advance_frame(Duration::from_millis(60));
    predictor.advance_frame(Duration::from_millis(60));
    assert_eq!(predictor.render_position(), predictor.predicted_position());
    let report = diagnostics.report(now).unwrap();
    assert_eq!(report.snapshots.applied, 4);
    assert_eq!(report.corrections.blended, 1);
    assert_eq!(report.presentation.unwrap().stream.visible, 1);
    if let Some(mut batch) = asset_view_batch {
        batch.capture(&view).expect("bounded accepted local view");
        assert_eq!(batch.count(), MAX_ASSET_VIEW_BATCH);
        // Only write after the finite simulation/presentation work has finished.
        write_binary_stdout(batch.as_bytes());
    } else if matches!(mode, OutputMode::AssetView) {
        let bytes = export_full_view(&view, own).expect("accepted local synthetic view");
        write_binary_stdout(&bytes);
    } else if matches!(mode, OutputMode::DiagnosticsJson) {
        println!("{}", FixtureJson(&report));
    } else {
        println!("FLAREMP local client fixture (no game or network): predicted_x={} display_before={} display_halfway={} display_settled={} remote_interpolated_x={}", predictor.predicted_position().x, before.x, midpoint.x, predictor.render_position().x, interpolated.x);
        print!("{}", FixtureReadout(&report));
        let inspector = flare_client::entity_inspector::Inspector::new(&view, own).unwrap();
        let page = inspector
            .page(flare_client::entity_inspector::Filter::default(), 16, None)
            .unwrap();
        println!(
            "LOCAL ENTITY INSPECTOR (accepted synthetic view, tick {})",
            page.tick
        );
        for row in page.rows {
            println!(
                "  id={} kind={:?} dimension={} position={:?} distance_sq={:.3}",
                row.entity.id.0,
                row.entity.kind,
                row.entity.dimension,
                row.entity.position,
                row.distance_squared
            );
        }
    }
}
