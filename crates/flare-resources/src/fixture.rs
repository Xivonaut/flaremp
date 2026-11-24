//! Fixed-operation synthetic resource supervisor. Not a general script engine or OS sandbox.
use crate::{Budget, Manifest, PackageVersion, Permission, Plan, ResourceId};
use flare_core::MAX_ENTITIES;
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

pub const REGISTER_COUNT: usize = 16;
pub const MAX_PHASE_OPERATIONS: usize = 64;
pub const MAX_RELOAD_AUDIT: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Instruction {
    Set { slot: u8, value: i64 },
    Add { slot: u8, value: i64 },
    ReadEntityCount { slot: u8 },
    EmitEvent { slot: u8 },
    PublishUi { slot: u8 },
}

impl Instruction {
    fn slot(self) -> usize {
        usize::from(match self {
            Self::Set { slot, .. }
            | Self::Add { slot, .. }
            | Self::ReadEntityCount { slot }
            | Self::EmitEvent { slot }
            | Self::PublishUi { slot } => slot,
        })
    }
    fn required(self) -> Option<Permission> {
        match self {
            Self::ReadEntityCount { .. } => Some(Permission::WorldRead),
            Self::EmitEvent { .. } => Some(Permission::EventsPublish),
            Self::PublishUi { .. } => Some(Permission::UiPublish),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FixtureProgram {
    start: Box<[Instruction]>,
    tick: Box<[Instruction]>,
    stop: Box<[Instruction]>,
    fuel: usize,
}

impl FixtureProgram {
    pub fn new(
        fuel_per_phase: usize,
        start: &[Instruction],
        tick: &[Instruction],
        stop: &[Instruction],
    ) -> Result<Self, RuntimeError> {
        if !(1..=MAX_PHASE_OPERATIONS).contains(&fuel_per_phase)
            || [start, tick, stop]
                .iter()
                .any(|phase| phase.len() > MAX_PHASE_OPERATIONS)
            || [start, tick, stop]
                .into_iter()
                .flatten()
                .any(|instruction| instruction.slot() >= REGISTER_COUNT)
        {
            return Err(RuntimeError::InvalidProgram);
        }
        Ok(Self {
            start: start.into(),
            tick: tick.into(),
            stop: stop.into(),
            fuel: fuel_per_phase,
        })
    }
    /// Logical fixed instruction storage and register payload, not process RSS.
    pub fn resident_payload_bytes(&self) -> usize {
        (self.start.len() + self.tick.len() + self.stop.len()) * std::mem::size_of::<Instruction>()
            + REGISTER_COUNT * std::mem::size_of::<i64>()
    }
    fn code(&self, phase: Phase) -> &[Instruction] {
        match phase {
            Phase::Start => &self.start,
            Phase::Tick => &self.tick,
            Phase::Stop => &self.stop,
        }
    }
}

/// Bounded value copy. Programs never borrow the live world or mutate it.
#[derive(Clone, Copy, Debug)]
pub struct FixtureView {
    entity_count: usize,
}
impl FixtureView {
    pub fn new(entity_count: usize) -> Result<Self, RuntimeError> {
        if entity_count > MAX_ENTITIES {
            return Err(RuntimeError::InvalidView);
        }
        Ok(Self { entity_count })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Start,
    Tick,
    Stop,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceState {
    Ready,
    Running,
    Faulted,
    Blocked,
    Stopped,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputKind {
    Event,
    Ui,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Permission(Permission),
    Fuel,
    EventBudget,
    Arithmetic,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeError {
    InvalidProgram,
    InvalidView,
    InvalidState,
    InvalidTick,
    DuplicateProgram(ResourceId),
    MissingProgram(ResourceId),
    UnsupportedPackageVersion(ResourceId, PackageVersion),
    UnknownResource(ResourceId),
    PermissionDenied(ResourceId, Permission),
    MemoryBudget(ResourceId),
    ReloadAlreadyAttempted,
    GenerationExhausted,
    ReloadFault(Fault),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub resource: ResourceId,
    pub version: PackageVersion,
    pub generation: u64,
    pub kind: OutputKind,
    pub value: i64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub resource: ResourceId,
    pub version: PackageVersion,
    pub generation: u64,
    pub state: ResourceState,
    pub fault: Option<Fault>,
    pub work_units: usize,
}
#[derive(Debug)]
pub struct PhaseReport {
    pub tick: u64,
    pub phase: Phase,
    pub outcomes: Vec<Outcome>,
    pub outputs: Vec<Output>,
}

/// One bounded per-resource observation, emitted only by the opt-in tick profiler.
/// Elapsed wall time includes evaluation and committing the inert phase report,
/// not CPU time; logical bytes exclude allocator overhead and process RSS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceTickSample {
    pub resource: ResourceId,
    pub version: PackageVersion,
    pub generation: u64,
    pub state: ResourceState,
    pub fault: Option<Fault>,
    pub elapsed: Option<Duration>,
    pub work_units: usize,
    pub committed_outputs: usize,
    pub logical_resident_bytes: usize,
    pub fuel: usize,
    pub declared_budget: Budget,
}

#[derive(Debug)]
pub struct ProfiledTick {
    pub report: PhaseReport,
    pub samples: Vec<ResourceTickSample>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReloadReceipt {
    pub previous_generation: u64,
    pub generation: u64,
    pub discarded_outputs: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReloadAudit {
    pub tick: u64,
    pub resource: ResourceId,
    pub version: PackageVersion,
    pub result: Result<ReloadReceipt, RuntimeError>,
}

type Registers = [i64; REGISTER_COUNT];
struct Evaluation {
    registers: Registers,
    outputs: Vec<(OutputKind, i64)>,
    work_units: usize,
}
struct Failed {
    fault: Fault,
    work_units: usize,
}

fn validate_program(manifest: &Manifest, program: &FixtureProgram) -> Result<(), RuntimeError> {
    if program.resident_payload_bytes() > manifest.budget().memory_kib as usize * 1024 {
        return Err(RuntimeError::MemoryBudget(manifest.id().clone()));
    }
    for instruction in program
        .start
        .iter()
        .chain(program.tick.iter())
        .chain(program.stop.iter())
    {
        if let Some(permission) = instruction.required() {
            if !manifest.permissions().contains(&permission) {
                return Err(RuntimeError::PermissionDenied(
                    manifest.id().clone(),
                    permission,
                ));
            }
        }
    }
    Ok(())
}

fn evaluate(
    manifest: &Manifest,
    program: &FixtureProgram,
    phase: Phase,
    registers: Registers,
    view: FixtureView,
) -> Result<Evaluation, Failed> {
    let mut result = Evaluation {
        registers,
        outputs: Vec::new(),
        work_units: 0,
    };
    for &instruction in program.code(phase) {
        let fail = |fault| Failed {
            fault,
            work_units: result.work_units,
        };
        if result.work_units >= program.fuel {
            return Err(fail(Fault::Fuel));
        }
        if let Some(permission) = instruction.required() {
            if !manifest.permissions().contains(&permission) {
                return Err(fail(Fault::Permission(permission)));
            }
        }
        let slot = instruction.slot();
        match instruction {
            Instruction::Set { value, .. } => result.registers[slot] = value,
            Instruction::Add { value, .. } => {
                result.registers[slot] = result.registers[slot]
                    .checked_add(value)
                    .ok_or_else(|| fail(Fault::Arithmetic))?;
            }
            Instruction::ReadEntityCount { .. } => {
                result.registers[slot] = view.entity_count as i64
            }
            Instruction::EmitEvent { .. } | Instruction::PublishUi { .. } => {
                if result.outputs.len() >= manifest.budget().events_per_tick as usize {
                    return Err(fail(Fault::EventBudget));
                }
                let kind = if matches!(instruction, Instruction::EmitEvent { .. }) {
                    OutputKind::Event
                } else {
                    OutputKind::Ui
                };
                result.outputs.push((kind, result.registers[slot]));
            }
        }
        result.work_units += 1;
    }
    Ok(result)
}

#[derive(Debug)]
struct Resource {
    manifest: Manifest,
    program: FixtureProgram,
    registers: Registers,
    state: ResourceState,
    generation: u64,
    last_reload_attempt: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lifecycle {
    Prepared,
    Running,
    Stopped,
}

#[derive(Debug)]
pub struct Supervisor {
    resources: Vec<Resource>,
    lifecycle: Lifecycle,
    last_tick: u64,
    audit: VecDeque<ReloadAudit>,
}

impl Supervisor {
    pub fn new(
        plan: &Plan,
        programs: impl IntoIterator<Item = (ResourceId, FixtureProgram)>,
    ) -> Result<Self, RuntimeError> {
        let mut by_id = BTreeMap::new();
        for (id, program) in programs {
            if !plan.ordered().iter().any(|m| m.id() == &id) {
                return Err(RuntimeError::UnknownResource(id));
            }
            if by_id.insert(id.clone(), program).is_some() {
                return Err(RuntimeError::DuplicateProgram(id));
            }
        }
        let mut resources = Vec::with_capacity(plan.ordered().len());
        for manifest in plan.ordered() {
            let program = by_id
                .remove(manifest.id())
                .ok_or_else(|| RuntimeError::MissingProgram(manifest.id().clone()))?;
            validate_program(manifest, &program)?;
            resources.push(Resource {
                manifest: manifest.clone(),
                program,
                registers: [0; REGISTER_COUNT],
                state: ResourceState::Ready,
                generation: 1,
                last_reload_attempt: None,
            });
        }
        Ok(Self {
            resources,
            lifecycle: Lifecycle::Prepared,
            last_tick: 0,
            audit: VecDeque::new(),
        })
    }

    pub fn state(&self, id: &ResourceId) -> Option<ResourceState> {
        self.resources
            .iter()
            .find(|r| r.manifest.id() == id)
            .map(|r| r.state)
    }
    pub fn generation(&self, id: &ResourceId) -> Option<u64> {
        self.resources
            .iter()
            .find(|r| r.manifest.id() == id)
            .map(|r| r.generation)
    }
    pub fn register(&self, id: &ResourceId, slot: usize) -> Option<i64> {
        self.resources
            .iter()
            .find(|r| r.manifest.id() == id)
            .and_then(|r| r.registers.get(slot).copied())
    }
    pub fn reload_audit(&self) -> &VecDeque<ReloadAudit> {
        &self.audit
    }

    fn dependencies_running(&self, index: usize) -> bool {
        self.resources[index]
            .manifest
            .dependencies()
            .keys()
            .all(|id| self.state(id) == Some(ResourceState::Running))
    }

    fn report(&self, phase: Phase) -> PhaseReport {
        PhaseReport {
            tick: self.last_tick,
            phase,
            outcomes: Vec::with_capacity(self.resources.len()),
            outputs: Vec::new(),
        }
    }

    fn execute(resource: &mut Resource, phase: Phase, view: FixtureView, report: &mut PhaseReport) {
        let mut fault = None;
        let work_units;
        match evaluate(
            &resource.manifest,
            &resource.program,
            phase,
            resource.registers,
            view,
        ) {
            Ok(result) => {
                resource.registers = result.registers;
                work_units = result.work_units;
                resource.state = if phase == Phase::Stop {
                    ResourceState::Stopped
                } else {
                    ResourceState::Running
                };
                report
                    .outputs
                    .extend(result.outputs.into_iter().map(|(kind, value)| Output {
                        resource: resource.manifest.id().clone(),
                        version: resource.manifest.version(),
                        generation: resource.generation,
                        kind,
                        value,
                    }));
            }
            Err(failed) => {
                fault = Some(failed.fault);
                work_units = failed.work_units;
                resource.state = ResourceState::Faulted;
            }
        }
        report.outcomes.push(Outcome {
            resource: resource.manifest.id().clone(),
            version: resource.manifest.version(),
            generation: resource.generation,
            state: resource.state,
            fault,
            work_units,
        });
    }

    fn skip(resource: &Resource, report: &mut PhaseReport) {
        report.outcomes.push(Outcome {
            resource: resource.manifest.id().clone(),
            version: resource.manifest.version(),
            generation: resource.generation,
            state: resource.state,
            fault: None,
            work_units: 0,
        });
    }

    pub fn start(&mut self, view: FixtureView) -> Result<PhaseReport, RuntimeError> {
        if self.lifecycle != Lifecycle::Prepared {
            return Err(RuntimeError::InvalidState);
        }
        let mut report = self.report(Phase::Start);
        for index in 0..self.resources.len() {
            if self.dependencies_running(index) {
                Self::execute(&mut self.resources[index], Phase::Start, view, &mut report);
            } else {
                self.resources[index].state = ResourceState::Blocked;
                Self::skip(&self.resources[index], &mut report);
            }
        }
        self.lifecycle = Lifecycle::Running;
        Ok(report)
    }

    pub fn tick(&mut self, tick: u64, view: FixtureView) -> Result<PhaseReport, RuntimeError> {
        self.tick_inner::<false>(tick, view)
            .map(|profile| profile.report)
    }

    pub fn tick_profiled(
        &mut self,
        tick: u64,
        view: FixtureView,
    ) -> Result<ProfiledTick, RuntimeError> {
        self.tick_inner::<true>(tick, view)
    }

    fn tick_inner<const PROFILE: bool>(
        &mut self,
        tick: u64,
        view: FixtureView,
    ) -> Result<ProfiledTick, RuntimeError> {
        if self.lifecycle != Lifecycle::Running {
            return Err(RuntimeError::InvalidState);
        }
        if self.last_tick.checked_add(1) != Some(tick) {
            return Err(RuntimeError::InvalidTick);
        }
        self.last_tick = tick;
        let mut report = self.report(Phase::Tick);
        let mut samples = if PROFILE {
            Vec::with_capacity(self.resources.len())
        } else {
            Vec::new()
        };
        for index in 0..self.resources.len() {
            let mut elapsed = None;
            let outputs_before = report.outputs.len();
            let mut executed = false;
            if self.resources[index].state == ResourceState::Running {
                if self.dependencies_running(index) {
                    let started = PROFILE.then(Instant::now);
                    Self::execute(&mut self.resources[index], Phase::Tick, view, &mut report);
                    elapsed = started.map(|at| at.elapsed());
                    executed = true;
                } else {
                    self.resources[index].state = ResourceState::Blocked;
                }
            }
            let resource = &self.resources[index];
            if !executed {
                Self::skip(resource, &mut report);
            }
            if PROFILE {
                let outcome = report.outcomes.last().expect("one outcome per resource");
                samples.push(ResourceTickSample {
                    resource: outcome.resource.clone(),
                    version: outcome.version,
                    generation: outcome.generation,
                    state: outcome.state,
                    fault: outcome.fault,
                    elapsed,
                    work_units: outcome.work_units,
                    committed_outputs: report.outputs.len() - outputs_before,
                    logical_resident_bytes: resource.program.resident_payload_bytes(),
                    fuel: resource.program.fuel,
                    declared_budget: resource.manifest.budget(),
                });
            }
        }
        Ok(ProfiledTick { report, samples })
    }

    pub fn stop(&mut self, view: FixtureView) -> Result<PhaseReport, RuntimeError> {
        if self.lifecycle != Lifecycle::Running {
            return Err(RuntimeError::InvalidState);
        }
        let mut report = self.report(Phase::Stop);
        for resource in self.resources.iter_mut().rev() {
            if resource.state == ResourceState::Running {
                Self::execute(resource, Phase::Stop, view, &mut report);
            } else {
                resource.state = ResourceState::Stopped;
                Self::skip(resource, &mut report);
            }
        }
        self.lifecycle = Lifecycle::Stopped;
        Ok(report)
    }

    /// Transactional local replacement of one program under its existing manifest.
    /// Preview old stop/new start without publishing their outputs; commit only on success.
    /// The new generation uses fresh registers; no external side effects exist.
    pub fn reload(
        &mut self,
        id: &ResourceId,
        program: FixtureProgram,
        view: FixtureView,
    ) -> Result<ReloadReceipt, RuntimeError> {
        if self.lifecycle != Lifecycle::Running {
            return Err(RuntimeError::InvalidState);
        }
        let index = self
            .resources
            .iter()
            .position(|r| r.manifest.id() == id)
            .ok_or_else(|| RuntimeError::UnknownResource(id.clone()))?;
        let resource = &mut self.resources[index];
        if resource.state != ResourceState::Running {
            return Err(RuntimeError::InvalidState);
        }
        if resource.last_reload_attempt == Some(self.last_tick) {
            return Err(RuntimeError::ReloadAlreadyAttempted);
        }
        resource.last_reload_attempt = Some(self.last_tick);
        let result = (|| {
            validate_program(&resource.manifest, &program)?;
            let generation = resource
                .generation
                .checked_add(1)
                .ok_or(RuntimeError::GenerationExhausted)?;
            let stopped = evaluate(
                &resource.manifest,
                &resource.program,
                Phase::Stop,
                resource.registers,
                view,
            )
            .map_err(|e| RuntimeError::ReloadFault(e.fault))?;
            let started = evaluate(
                &resource.manifest,
                &program,
                Phase::Start,
                [0; REGISTER_COUNT],
                view,
            )
            .map_err(|e| RuntimeError::ReloadFault(e.fault))?;
            let receipt = ReloadReceipt {
                previous_generation: resource.generation,
                generation,
                discarded_outputs: stopped.outputs.len() + started.outputs.len(),
            };
            resource.registers = started.registers;
            resource.program = program;
            resource.generation = generation;
            Ok(receipt)
        })();
        if self.audit.len() == MAX_RELOAD_AUDIT {
            self.audit.pop_front();
        }
        self.audit.push_back(ReloadAudit {
            tick: self.last_tick,
            resource: id.clone(),
            version: resource.manifest.version(),
            result: result.clone(),
        });
        result
    }
}
