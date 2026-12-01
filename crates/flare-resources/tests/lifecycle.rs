use flare_resources::fixture::*;
use flare_resources::{parse_config, parse_manifest, plan, Permission, Plan, ResourceId};

const CONFIG: &str = include_str!("../../../examples/synthetic-gamemode/server.flare");
const MODE: &str =
    include_str!("../../../examples/synthetic-gamemode/resources/synthetic-demo.flare");
const WORLD: &str =
    include_str!("../../../examples/synthetic-gamemode/resources/fixture-world.flare");
const UI: &str = include_str!("../../../examples/synthetic-gamemode/resources/fixture-ui.flare");

fn id(value: &str) -> ResourceId {
    ResourceId::parse(value).unwrap()
}
fn view(count: usize) -> FixtureView {
    FixtureView::new(count).unwrap()
}
fn program(
    fuel: usize,
    start: &[Instruction],
    tick: &[Instruction],
    stop: &[Instruction],
) -> FixtureProgram {
    FixtureProgram::new(fuel, start, tick, stop).unwrap()
}
fn empty() -> FixtureProgram {
    program(1, &[], &[], &[])
}
fn planning(world: &str, ui: &str, mode: &str) -> Plan {
    plan(
        parse_config(CONFIG).unwrap(),
        [world, ui, mode].map(|s| parse_manifest(s).unwrap()),
    )
    .unwrap()
}
fn standard() -> Plan {
    planning(WORLD, UI, MODE)
}
fn supervisor(
    plan: &Plan,
    world: FixtureProgram,
    ui: FixtureProgram,
    mode: FixtureProgram,
) -> Supervisor {
    Supervisor::new(
        plan,
        [
            (id("fixture-world"), world),
            (id("fixture-ui"), ui),
            (id("synthetic-demo"), mode),
        ],
    )
    .ok()
    .unwrap()
}

#[test]
fn profiled_ticks_match_unprofiled_results_and_count_committed_outputs() {
    let p = standard();
    let build = || Supervisor::new(&p, flare_resources::builtin::programs(&p).unwrap()).unwrap();
    let (mut ordinary, mut inspected) = (build(), build());
    ordinary.start(view(3)).unwrap();
    inspected.start(view(3)).unwrap();
    for tick in 1..=3 {
        let expected = ordinary.tick(tick, view(4)).unwrap();
        let measured = inspected.tick_profiled(tick, view(4)).unwrap();
        assert_eq!(expected.outcomes, measured.report.outcomes);
        assert_eq!(expected.outputs, measured.report.outputs);
        assert_eq!(measured.samples.len(), 3);
        for (sample, outcome) in measured.samples.iter().zip(&expected.outcomes) {
            assert_eq!(sample.resource, outcome.resource);
            assert_eq!(sample.generation, outcome.generation);
            assert_eq!(sample.work_units, outcome.work_units);
            let manifest = p
                .ordered()
                .iter()
                .find(|m| m.id() == &sample.resource)
                .unwrap();
            assert_eq!(sample.declared_budget, manifest.budget());
            assert!(sample.elapsed.is_some());
            assert_eq!(
                sample.committed_outputs,
                expected
                    .outputs
                    .iter()
                    .filter(|o| o.resource == sample.resource)
                    .count()
            );
            assert!(
                sample.logical_resident_bytes <= sample.declared_budget.memory_kib as usize * 1024
            );
        }
    }
}

#[test]
fn profiler_distinguishes_faulted_execution_from_dependency_skip() {
    let p = standard();
    let world = program(
        1,
        &[],
        &[
            Instruction::Set { slot: 0, value: 1 },
            Instruction::Add { slot: 0, value: 1 },
        ],
        &[],
    );
    let mut runtime = supervisor(&p, world, empty(), empty());
    runtime.start(view(1)).unwrap();
    let measured = runtime.tick_profiled(1, view(1)).unwrap();
    let fault = &measured.samples[0];
    assert_eq!(fault.state, ResourceState::Faulted);
    assert_eq!(fault.fault, Some(Fault::Fuel));
    assert_eq!(fault.work_units, 1);
    assert_eq!(fault.committed_outputs, 0);
    assert!(fault.elapsed.is_some());
    for skipped in &measured.samples[1..] {
        assert_eq!(skipped.state, ResourceState::Blocked);
        assert_eq!(skipped.elapsed, None);
        assert_eq!(skipped.work_units, 0);
        assert_eq!(skipped.committed_outputs, 0);
    }
    let next = runtime.tick_profiled(2, view(1)).unwrap();
    assert!(next.samples.iter().all(|s| s.elapsed.is_none()));
}

#[test]
fn samples_follow_reloaded_generation_and_logical_payload() {
    let p = standard();
    let mut runtime = supervisor(&p, empty(), empty(), empty());
    runtime.start(view(1)).unwrap();
    let old = runtime.tick_profiled(1, view(1)).unwrap();
    let replacement = program(1, &[], &[Instruction::Set { slot: 0, value: 3 }], &[]);
    let bytes = replacement.resident_payload_bytes();
    runtime
        .reload(&id("fixture-world"), replacement, view(1))
        .unwrap();
    assert!(matches!(
        runtime.tick_profiled(1, view(1)),
        Err(RuntimeError::InvalidTick)
    ));
    let current = runtime.tick_profiled(2, view(1)).unwrap();
    assert_eq!(current.samples[0].generation, 2);
    assert_eq!(current.samples[0].logical_resident_bytes, bytes);
    assert!(current.samples[0].logical_resident_bytes > old.samples[0].logical_resident_bytes);
    assert_eq!(current.samples[1].generation, old.samples[1].generation);
}

#[test]
fn lifecycle_orders_dependencies_and_keeps_registers_resource_local() {
    let world = program(
        4,
        &[Instruction::ReadEntityCount { slot: 0 }],
        &[Instruction::ReadEntityCount { slot: 0 }],
        &[],
    );
    let ui = program(
        4,
        &[Instruction::Set { slot: 0, value: 2 }],
        &[
            Instruction::Add { slot: 0, value: 1 },
            Instruction::PublishUi { slot: 0 },
        ],
        &[],
    );
    let mode = program(
        4,
        &[],
        &[
            Instruction::ReadEntityCount { slot: 0 },
            Instruction::EmitEvent { slot: 0 },
        ],
        &[],
    );
    let mut runtime = supervisor(&standard(), world, ui, mode);
    assert!(matches!(
        runtime.tick(1, view(5)),
        Err(RuntimeError::InvalidState)
    ));
    let started = runtime.start(view(10)).unwrap();
    assert_eq!(
        started
            .outcomes
            .iter()
            .map(|o| o.resource.as_str())
            .collect::<Vec<_>>(),
        ["fixture-world", "fixture-ui", "synthetic-demo"]
    );
    assert!(started
        .outcomes
        .iter()
        .all(|o| o.state == ResourceState::Running));
    assert_eq!(runtime.register(&id("fixture-world"), 0), Some(10));
    assert_eq!(runtime.register(&id("fixture-ui"), 0), Some(2));
    let first = runtime.tick(1, view(15)).unwrap();
    assert_eq!(first.outputs.len(), 2);
    assert!(first
        .outputs
        .iter()
        .all(|output| output.version == flare_resources::PackageVersion::new(1, 0, 0)));
    assert!(first
        .outcomes
        .iter()
        .all(|outcome| outcome.version == flare_resources::PackageVersion::new(1, 0, 0)));
    assert_eq!(
        (first.outputs[0].kind, first.outputs[0].value),
        (OutputKind::Ui, 3)
    );
    assert_eq!(
        (first.outputs[1].kind, first.outputs[1].value),
        (OutputKind::Event, 15)
    );
    assert!(matches!(
        runtime.tick(1, view(99)),
        Err(RuntimeError::InvalidTick)
    ));
    assert!(matches!(
        runtime.tick(3, view(99)),
        Err(RuntimeError::InvalidTick)
    ));
    runtime.tick(2, view(20)).unwrap();
    assert_eq!(runtime.register(&id("fixture-ui"), 0), Some(4));
    assert_eq!(runtime.register(&id("fixture-world"), 0), Some(20));
    let stopped = runtime.stop(view(20)).unwrap();
    assert_eq!(
        stopped
            .outcomes
            .iter()
            .map(|o| o.resource.as_str())
            .collect::<Vec<_>>(),
        ["synthetic-demo", "fixture-ui", "fixture-world"]
    );
    assert!(stopped
        .outcomes
        .iter()
        .all(|o| o.state == ResourceState::Stopped));
    assert!(matches!(
        runtime.start(view(0)),
        Err(RuntimeError::InvalidState)
    ));
}

#[test]
fn program_validation_checks_exact_set_permissions_and_memory() {
    let plan = standard();
    assert!(matches!(
        Supervisor::new(&plan, [(id("fixture-world"), empty())]),
        Err(RuntimeError::MissingProgram(_))
    ));
    assert!(matches!(
        Supervisor::new(&plan, [(id("unknown"), empty())]),
        Err(RuntimeError::UnknownResource(_))
    ));
    assert!(matches!(
        Supervisor::new(
            &plan,
            [
                (id("fixture-world"), empty()),
                (id("fixture-world"), empty())
            ]
        ),
        Err(RuntimeError::DuplicateProgram(_))
    ));
    let unauthorized = program(1, &[], &[Instruction::EmitEvent { slot: 0 }], &[]);
    assert!(
        matches!(Supervisor::new(&plan, [(id("fixture-world"), unauthorized), (id("fixture-ui"), empty()), (id("synthetic-demo"), empty())]),
        Err(RuntimeError::PermissionDenied(resource, Permission::EventsPublish)) if resource == id("fixture-world"))
    );
    let tiny = WORLD.replace("memory_kib=4096", "memory_kib=1");
    let tiny_plan = planning(&tiny, UI, MODE);
    let ops = [Instruction::Set { slot: 0, value: 0 }; MAX_PHASE_OPERATIONS];
    let oversized = program(MAX_PHASE_OPERATIONS, &ops, &ops, &ops);
    assert!(oversized.resident_payload_bytes() > 1024);
    assert!(
        matches!(Supervisor::new(&tiny_plan, [(id("fixture-world"), oversized), (id("fixture-ui"), empty()), (id("synthetic-demo"), empty())]),
        Err(RuntimeError::MemoryBudget(resource)) if resource == id("fixture-world"))
    );
    assert!(matches!(
        FixtureProgram::new(0, &[], &[], &[]),
        Err(RuntimeError::InvalidProgram)
    ));
    assert!(matches!(
        FixtureProgram::new(1, &[Instruction::Set { slot: 16, value: 0 }], &[], &[]),
        Err(RuntimeError::InvalidProgram)
    ));
    assert!(matches!(
        FixtureView::new(10_001),
        Err(RuntimeError::InvalidView)
    ));
}

#[test]
fn fuel_failure_rolls_back_phase_and_blocks_only_dependents() {
    // UI is deliberately independent so it can continue when the world resource faults.
    let independent_ui = UI.replace("dependencies=fixture-world@1.0.0", "dependencies=");
    let plan = planning(WORLD, &independent_ui, MODE);
    let world = program(
        1,
        &[Instruction::Set { slot: 0, value: 7 }],
        &[
            Instruction::Set { slot: 0, value: 99 },
            Instruction::ReadEntityCount { slot: 1 },
        ],
        &[],
    );
    let ui = program(
        2,
        &[],
        &[
            Instruction::Add { slot: 0, value: 1 },
            Instruction::PublishUi { slot: 0 },
        ],
        &[],
    );
    let mut runtime = supervisor(&plan, world, ui, empty());
    runtime.start(view(10)).unwrap();
    let report = runtime.tick(1, view(42)).unwrap();
    let fault = report
        .outcomes
        .iter()
        .find(|o| o.resource == id("fixture-world"))
        .unwrap();
    assert_eq!(fault.fault, Some(Fault::Fuel));
    assert_eq!(fault.work_units, 1);
    assert_eq!(runtime.register(&id("fixture-world"), 0), Some(7));
    assert_eq!(
        runtime.state(&id("synthetic-demo")),
        Some(ResourceState::Blocked)
    );
    assert_eq!(
        runtime.state(&id("fixture-ui")),
        Some(ResourceState::Running)
    );
    assert_eq!(report.outputs.len(), 1);
    assert_eq!(runtime.tick(2, view(42)).unwrap().outputs[0].value, 2);
}

#[test]
fn event_budget_and_arithmetic_faults_never_publish_partial_phase() {
    let low = MODE.replace("events_per_tick=128", "events_per_tick=1");
    let plan = planning(WORLD, UI, &low);
    let mode = program(
        4,
        &[],
        &[
            Instruction::Set { slot: 0, value: 99 },
            Instruction::EmitEvent { slot: 0 },
            Instruction::EmitEvent { slot: 0 },
        ],
        &[],
    );
    let mut runtime = supervisor(&plan, empty(), empty(), mode);
    runtime.start(view(0)).unwrap();
    let report = runtime.tick(1, view(0)).unwrap();
    assert!(report.outputs.is_empty());
    assert_eq!(
        report.outcomes.last().unwrap().fault,
        Some(Fault::EventBudget)
    );
    assert_eq!(runtime.register(&id("synthetic-demo"), 0), Some(0));
    let world = program(
        3,
        &[Instruction::Set {
            slot: 0,
            value: i64::MAX,
        }],
        &[Instruction::Add { slot: 0, value: 1 }],
        &[],
    );
    let mut runtime = supervisor(&standard(), world, empty(), empty());
    runtime.start(view(0)).unwrap();
    let report = runtime.tick(1, view(0)).unwrap();
    assert_eq!(report.outcomes[0].fault, Some(Fault::Arithmetic));
    assert_eq!(runtime.register(&id("fixture-world"), 0), Some(i64::MAX));
}

#[test]
fn reload_is_transactional_generation_fenced_and_audited() {
    let initial = program(
        3,
        &[Instruction::Set { slot: 0, value: 1 }],
        &[
            Instruction::Add { slot: 0, value: 1 },
            Instruction::EmitEvent { slot: 0 },
        ],
        &[Instruction::EmitEvent { slot: 0 }],
    );
    let mut runtime = supervisor(&standard(), empty(), empty(), initial);
    runtime.start(view(0)).unwrap();
    let old = runtime.tick(1, view(0)).unwrap();
    assert_eq!((old.outputs[0].generation, old.outputs[0].value), (1, 2));
    let bad = program(
        1,
        &[
            Instruction::Set { slot: 0, value: 99 },
            Instruction::EmitEvent { slot: 0 },
        ],
        &[],
        &[],
    );
    assert_eq!(
        runtime.reload(&id("synthetic-demo"), bad, view(0)),
        Err(RuntimeError::ReloadFault(Fault::Fuel))
    );
    assert_eq!(runtime.generation(&id("synthetic-demo")), Some(1));
    assert_eq!(runtime.register(&id("synthetic-demo"), 0), Some(2));
    assert_eq!(
        runtime.reload(&id("synthetic-demo"), empty(), view(0)),
        Err(RuntimeError::ReloadAlreadyAttempted)
    );
    let old = runtime.tick(2, view(0)).unwrap();
    assert_eq!((old.outputs[0].generation, old.outputs[0].value), (1, 3));
    let replacement = program(
        3,
        &[
            Instruction::Set {
                slot: 0,
                value: 100,
            },
            Instruction::EmitEvent { slot: 0 },
        ],
        &[Instruction::EmitEvent { slot: 0 }],
        &[],
    );
    let receipt = runtime
        .reload(&id("synthetic-demo"), replacement, view(0))
        .unwrap();
    assert_eq!(
        receipt,
        ReloadReceipt {
            previous_generation: 1,
            generation: 2,
            discarded_outputs: 2
        }
    );
    let output = runtime.tick(3, view(0)).unwrap();
    assert_eq!(
        (output.outputs[0].generation, output.outputs[0].value),
        (2, 100)
    );
    assert_eq!(runtime.reload_audit().len(), 2);
    assert!(runtime.reload_audit()[0].result.is_err());
    assert!(runtime.reload_audit()[1].result.is_ok());
    let forbidden = program(1, &[], &[Instruction::PublishUi { slot: 0 }], &[]);
    assert_eq!(
        runtime.reload(&id("synthetic-demo"), forbidden, view(0)),
        Err(RuntimeError::PermissionDenied(
            id("synthetic-demo"),
            Permission::UiPublish
        ))
    );
    assert_eq!(runtime.generation(&id("synthetic-demo")), Some(2));
    assert_eq!(runtime.tick(4, view(0)).unwrap().outputs[0].value, 100);
}

#[test]
fn failed_start_blocks_dependents_and_failed_stop_does_not_interrupt_shutdown() {
    let world = program(
        1,
        &[
            Instruction::Set { slot: 0, value: 4 },
            Instruction::ReadEntityCount { slot: 0 },
        ],
        &[],
        &[],
    );
    let mut runtime = supervisor(&standard(), world, empty(), empty());
    let start = runtime.start(view(3)).unwrap();
    assert_eq!(start.outcomes[0].fault, Some(Fault::Fuel));
    assert_eq!(start.outcomes[1].state, ResourceState::Blocked);
    assert_eq!(start.outcomes[2].state, ResourceState::Blocked);
    assert_eq!(runtime.register(&id("fixture-world"), 0), Some(0));
    runtime.stop(view(3)).unwrap();
    let stop_fault = program(
        1,
        &[],
        &[],
        &[
            Instruction::Set { slot: 0, value: 99 },
            Instruction::EmitEvent { slot: 0 },
        ],
    );
    let mut runtime = supervisor(&standard(), empty(), empty(), stop_fault);
    runtime.start(view(0)).unwrap();
    let stopped = runtime.stop(view(0)).unwrap();
    assert_eq!(stopped.outcomes[0].fault, Some(Fault::Fuel));
    assert_eq!(stopped.outcomes[1].state, ResourceState::Stopped);
    assert_eq!(stopped.outcomes[2].state, ResourceState::Stopped);
    assert!(stopped.outputs.is_empty());
    assert!(matches!(
        runtime.tick(1, view(0)),
        Err(RuntimeError::InvalidState)
    ));
}

#[test]
fn reload_audit_is_bounded_and_old_generation_never_returns() {
    let mut runtime = supervisor(&standard(), empty(), empty(), empty());
    runtime.start(view(0)).unwrap();
    for tick in 1..=MAX_RELOAD_AUDIT as u64 + 10 {
        runtime.tick(tick, view(0)).unwrap();
        assert_eq!(
            runtime
                .reload(&id("synthetic-demo"), empty(), view(0))
                .unwrap()
                .generation,
            tick + 1
        );
    }
    assert_eq!(runtime.reload_audit().len(), MAX_RELOAD_AUDIT);
    assert_eq!(runtime.reload_audit().front().unwrap().tick, 11);
}
