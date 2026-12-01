use flare_core::{AccountId, CharacterId, ConnectionId, Vec3};
use flare_resources::fixture::{Fault, FixtureProgram, Instruction, ResourceState, RuntimeError};
use flare_resources::{builtin, parse_config, parse_manifest, plan, Plan, ResourceId};
use flare_server::resources::{Error, FixtureHost};
use flare_server::{FrameError, HostError, LocalClient};
use std::sync::atomic::AtomicBool;

const CONFIG: &str = include_str!("../../../examples/synthetic-gamemode/server.flare");
const WORLD: &str =
    include_str!("../../../examples/synthetic-gamemode/resources/fixture-world.flare");
const UI: &str = include_str!("../../../examples/synthetic-gamemode/resources/fixture-ui.flare");
const MODE: &str =
    include_str!("../../../examples/synthetic-gamemode/resources/synthetic-demo.flare");

fn id(value: &str) -> ResourceId {
    ResourceId::parse(value).unwrap()
}
fn example(config: &str, mode: &str) -> Plan {
    plan(
        parse_config(config).unwrap(),
        [WORLD, UI, mode].map(|s| parse_manifest(s).unwrap()),
    )
    .unwrap()
}
fn standard() -> Plan {
    example(CONFIG, MODE)
}
fn admit(host: &mut FixtureHost, n: u64) -> Result<LocalClient, Error> {
    host.admit_fixture(
        AccountId(n),
        ConnectionId(n),
        CharacterId(n),
        0,
        Vec3::default(),
    )
}
fn failing(start: bool) -> FixtureProgram {
    let ops = [
        Instruction::Set { slot: 0, value: 1 },
        Instruction::Add { slot: 0, value: 1 },
    ];
    FixtureProgram::new(
        1,
        if start { &ops } else { &[] },
        if start { &[] } else { &ops },
        &[],
    )
    .unwrap()
}

#[test]
fn resource_inspection_observes_authoritative_tick_without_extra_simulation() {
    let (mut host, _) = FixtureHost::start_builtin(&standard()).unwrap();
    let client = admit(&mut host, 1).unwrap();
    let inspected = host.tick_once_resource_profiled().unwrap();
    assert_eq!(inspected.tick.host.tick, 1);
    assert_eq!(inspected.tick.resources.tick, 1);
    assert_eq!(host.world().tick(), 1);
    assert_eq!(client.try_receive().unwrap().tick, 1);
    assert_eq!(
        inspected
            .resources
            .iter()
            .map(|s| s.work_units)
            .sum::<usize>(),
        5
    );
    assert_eq!(
        inspected
            .resources
            .iter()
            .map(|s| s.committed_outputs)
            .sum::<usize>(),
        2
    );
    assert_eq!(host.tick_once().unwrap().host.tick, 2);
}

#[test]
fn profiled_gamemode_fault_closes_host_like_ordinary_tick() {
    let plan = standard();
    let mut programs = builtin::programs(&plan).unwrap();
    programs.last_mut().unwrap().1 = failing(false);
    let (mut host, _) = FixtureHost::start(&plan, programs).unwrap();
    let _client = admit(&mut host, 1).unwrap();
    assert!(matches!(
        host.tick_once_resource_profiled(),
        Err(Error::GamemodeUnavailable(_))
    ));
    assert!(matches!(
        host.tick_once_resource_profiled(),
        Err(Error::Host(HostError::Stopped))
    ));
    assert!(matches!(
        admit(&mut host, 2),
        Err(Error::Host(HostError::Stopped))
    ));
}

#[test]
fn config_limit_and_authoritative_tick_are_shared_with_resources() {
    let plan = example(&CONFIG.replace("max_players=128", "max_players=1"), MODE);
    let (mut host, started) = FixtureHost::start_builtin(&plan).unwrap();
    assert_eq!(started.outcomes.len(), 3);
    let client = admit(&mut host, 1).unwrap();
    assert!(matches!(admit(&mut host, 2), Err(Error::Capacity)));
    let first = host.tick_once().unwrap();
    assert_eq!(first.host.tick, first.resources.tick);
    assert_eq!(client.try_receive().unwrap().tick, first.host.tick);
    assert_eq!(host.supervisor().register(&id("fixture-world"), 0), Some(1));
    assert_eq!(first.resources.outputs.last().unwrap().value, 1);
    drop(client);
    let second = host.tick_once().unwrap();
    assert_eq!(second.host.tick, 2);
    assert_eq!(second.resources.outputs.last().unwrap().value, 0);
    assert_eq!(host.supervisor().register(&id("fixture-world"), 0), Some(0));
    admit(&mut host, 2).unwrap();
}

#[test]
fn explicit_resource_capacity_256_is_the_authoritative_world_limit() {
    let plan = example(&CONFIG.replace("max_players=128", "max_players=256"), MODE);
    let (mut host, _) = FixtureHost::start_builtin(&plan).unwrap();
    let clients: Vec<_> = (1..=256).map(|id| admit(&mut host, id).unwrap()).collect();
    assert_eq!(host.world().player_capacity().get(), 256);
    assert_eq!(host.world().session_count(), 256);
    assert!(matches!(admit(&mut host, 257), Err(Error::Capacity)));
    assert_eq!(host.tick_once().unwrap().host.sent, 256);
    assert!(clients.iter().all(|c| c.try_receive().unwrap().tick == 1));
}

#[test]
fn unknown_builtin_and_failed_start_cannot_open_host() {
    let unknown = example(
        &CONFIG.replace("synthetic-demo", "unknown-mode"),
        &MODE.replace("synthetic-demo", "unknown-mode"),
    );
    assert!(
        matches!(FixtureHost::start_builtin(&unknown), Err(Error::Runtime(RuntimeError::MissingProgram(name))) if name == id("unknown-mode"))
    );
    let plan = standard();
    let mut programs = builtin::programs(&plan).unwrap();
    programs[0].1 = failing(true);
    match FixtureHost::start(&plan, programs) {
        Err(Error::StartFailed(report)) => {
            assert_eq!(report.outcomes[0].fault, Some(Fault::Fuel));
            assert_eq!(report.outcomes[2].state, ResourceState::Blocked);
        }
        _ => panic!("faulted startup must not return a host"),
    }
}

#[test]
fn valid_but_unavailable_package_version_does_not_activate() {
    let config = CONFIG.replace("pin.synthetic-demo=1.0.0", "pin.synthetic-demo=2.0.0");
    let mode = MODE.replace("version=1.0.0", "version=2.0.0");
    let plan = example(&config, &mode);
    assert_eq!(
        plan.ordered().last().unwrap().version(),
        flare_resources::PackageVersion::new(2, 0, 0)
    );
    assert!(
        matches!(FixtureHost::start_builtin(&plan), Err(Error::Runtime(RuntimeError::UnsupportedPackageVersion(resource, version))) if resource == id("synthetic-demo") && version == flare_resources::PackageVersion::new(2, 0, 0))
    );
}

#[test]
fn sdk_authored_program_observes_authoritative_entities_and_configured_limit() {
    use std::path::Path;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/sdk-fixture");
    let plan =
        flare_resources::load_plan(&root.join("server.flare"), &root.join("resources")).unwrap();
    let programs = flare_resources::program::load(&plan, &root.join("programs")).unwrap();
    let (mut host, _) = FixtureHost::start(&plan, programs).unwrap();
    let clients: Vec<_> = (1..=8).map(|n| admit(&mut host, n).unwrap()).collect();
    assert!(matches!(admit(&mut host, 9), Err(Error::Capacity)));
    host.spawn_fixture_object(0, Vec3::default()).unwrap();
    let report = host.tick_once().unwrap();
    assert_eq!(report.host.tick, report.resources.tick);
    assert_eq!(report.resources.outputs[0].value, 9);
    assert_eq!(report.resources.outputs[1].value, 1);
    assert_eq!(
        report.resources.outcomes[0].version,
        flare_resources::PackageVersion::new(0, 1, 0)
    );
    for client in &clients {
        assert_eq!(client.try_receive().unwrap().tick, 1);
    }
    drop(clients);
    let report = host.tick_once().unwrap();
    assert_eq!(report.resources.outputs[0].value, 1);
    assert_eq!(report.resources.outputs[1].value, 2);
}

#[test]
fn gamemode_failure_stops_admission_and_closes_endpoint() {
    let plan = standard();
    let mut programs = builtin::programs(&plan).unwrap();
    programs[2].1 = failing(false);
    let (mut host, _) = FixtureHost::start(&plan, programs).unwrap();
    let client = admit(&mut host, 1).unwrap();
    assert!(
        matches!(host.tick_once(), Err(Error::GamemodeUnavailable(r)) if r.tick == 1 && r.outcomes[2].fault == Some(Fault::Fuel))
    );
    assert!(matches!(
        admit(&mut host, 2),
        Err(Error::Host(HostError::Stopped))
    ));
    assert_eq!(client.try_receive_frame(), Err(FrameError::Closed));
    assert!(host.world().entities().is_empty());
    assert!(host.shutdown().unwrap().is_none());
}

#[test]
fn reload_uses_live_view_and_preserves_old_generation_on_fault() {
    let (mut host, _) = FixtureHost::start_builtin(&standard()).unwrap();
    let _client = admit(&mut host, 1).unwrap();
    host.tick_once().unwrap();
    let world = id("fixture-world");
    assert!(matches!(
        host.reload(&world, failing(true)),
        Err(Error::Runtime(RuntimeError::ReloadFault(Fault::Fuel)))
    ));
    assert_eq!(host.supervisor().generation(&world), Some(1));
    host.tick_once().unwrap();
    let program =
        FixtureProgram::new(1, &[Instruction::ReadEntityCount { slot: 4 }], &[], &[]).unwrap();
    let receipt = host.reload(&world, program).unwrap();
    assert_eq!(receipt.generation, 2);
    assert_eq!(host.supervisor().register(&world, 4), Some(1));
    assert_eq!(
        host.tick_once().unwrap().resources.outcomes[0].generation,
        2
    );
}

#[test]
fn paced_run_counts_outputs_without_retaining_them_and_stops_once() {
    let (mut host, _) = FixtureHost::start_builtin(&standard()).unwrap();
    let client = admit(&mut host, 1).unwrap();
    let run = host.run(&AtomicBool::new(false), 3).unwrap();
    assert_eq!(run.host.ticks, 3);
    assert_eq!(run.resources.work_units, 15);
    assert_eq!(run.resources.outputs, 6);
    assert_eq!(run.resources.faults, 0);
    assert_eq!(run.stopped.tick, 3);
    assert_eq!(run.stopped.outcomes[0].resource, id("synthetic-demo"));
    assert_eq!(client.try_receive_frame(), Err(FrameError::Closed));
    assert!(host.shutdown().unwrap().is_none());
}

#[test]
fn paced_run_fault_closes_endpoint_and_stops_other_resources() {
    let plan = standard();
    let mut programs = builtin::programs(&plan).unwrap();
    programs[0].1 = failing(false);
    let (mut host, _) = FixtureHost::start(&plan, programs).unwrap();
    let client = admit(&mut host, 1).unwrap();
    assert!(
        matches!(host.run(&AtomicBool::new(false), 3), Err(Error::GamemodeUnavailable(r)) if r.outcomes[2].state == ResourceState::Blocked)
    );
    assert_eq!(client.try_receive_frame(), Err(FrameError::Closed));
    assert_eq!(
        host.supervisor().state(&id("fixture-ui")),
        Some(ResourceState::Stopped)
    );
}

#[test]
fn stop_before_first_tick_and_drop_are_safe() {
    let (mut host, _) = FixtureHost::start_builtin(&standard()).unwrap();
    assert!(matches!(
        host.run(&AtomicBool::new(false), 0),
        Err(Error::Host(HostError::InvalidProfileLimit))
    ));
    let client = admit(&mut host, 1).unwrap();
    let result = host.run(&AtomicBool::new(true), 3).unwrap();
    assert_eq!(result.host.ticks, 0);
    assert_eq!(result.stopped.tick, 0);
    assert_eq!(client.try_receive_frame(), Err(FrameError::Closed));
    let (mut host, _) = FixtureHost::start_builtin(&standard()).unwrap();
    let client = admit(&mut host, 2).unwrap();
    drop(host);
    assert_eq!(client.try_receive_frame(), Err(FrameError::Closed));
}

#[test]
fn optional_fault_does_not_stop_unrelated_gamemode() {
    let plan = example(
        CONFIG,
        &MODE.replace(
            "dependencies=fixture-world@1.0.0,fixture-ui@1.0.0",
            "dependencies=fixture-world@1.0.0",
        ),
    );
    let mut programs = builtin::programs(&plan).unwrap();
    programs
        .iter_mut()
        .find(|(name, _)| name == &id("fixture-ui"))
        .unwrap()
        .1 = failing(false);
    let (mut host, _) = FixtureHost::start(&plan, programs).unwrap();
    let client = admit(&mut host, 1).unwrap();
    let report = host.tick_once().unwrap();
    assert_eq!(
        report
            .resources
            .outcomes
            .iter()
            .filter(|o| o.fault.is_some())
            .count(),
        1
    );
    assert_eq!(
        host.supervisor().state(&id("synthetic-demo")),
        Some(ResourceState::Running)
    );
    assert_eq!(client.try_receive().unwrap().tick, 1);
    assert_eq!(
        host.tick_once()
            .unwrap()
            .resources
            .outputs
            .last()
            .unwrap()
            .value,
        1
    );
    assert!(admit(&mut host, 2).is_ok());
}

#[test]
fn read_only_resources_do_not_change_replication_or_motion() {
    use flare_core::Input;
    use flare_server::{Command, Host};
    let (mut wrapped, _) = FixtureHost::start_builtin(&standard()).unwrap();
    let mut plain = Host::default();
    let a = admit(&mut wrapped, 1).unwrap();
    let b = plain
        .admit_fixture(
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    let location = Vec3::new(10.0, 0.0, 0.0);
    assert_eq!(
        wrapped.spawn_fixture_object(0, location).unwrap(),
        plain.spawn_fixture_object(0, location).unwrap()
    );
    for tick in 1..=5 {
        let input = Command::Input(Input {
            sequence: tick,
            x: 1.0,
            y: 0.0,
        });
        a.try_submit(input).unwrap();
        b.try_submit(input).unwrap();
        assert_eq!(
            wrapped.tick_once().unwrap().host,
            plain.tick_once().unwrap()
        );
        assert_eq!(
            a.try_receive_frame().unwrap(),
            b.try_receive_frame().unwrap()
        );
        a.try_submit(Command::Acknowledge(tick)).unwrap();
        b.try_submit(Command::Acknowledge(tick)).unwrap();
        assert_eq!(wrapped.world().entities(), plain.world().entities());
    }
}
