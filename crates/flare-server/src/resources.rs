//! Config-selected local fixture host. No executable loader, sockets or live game adapter.
use crate::{Host, HostError, LocalClient, RunReport, TickReport, MAX_PROFILE_TICKS};
use flare_core::{AccountId, CharacterId, ConnectionId, EntityId, Vec3, World};
use flare_resources::fixture::{
    FixtureProgram, FixtureView, PhaseReport, ReloadReceipt, ResourceState, ResourceTickSample,
    RuntimeError, Supervisor,
};
use flare_resources::{builtin, Plan, ResourceId};
use std::sync::atomic::AtomicBool;

#[derive(Debug)]
pub enum Error {
    Host(HostError),
    Runtime(RuntimeError),
    Capacity,
    StartFailed(Box<PhaseReport>),
    GamemodeUnavailable(Box<PhaseReport>),
}
impl From<HostError> for Error {
    fn from(value: HostError) -> Self {
        Self::Host(value)
    }
}
impl From<RuntimeError> for Error {
    fn from(value: RuntimeError) -> Self {
        Self::Runtime(value)
    }
}

#[derive(Debug)]
pub struct FixtureTick {
    pub host: TickReport,
    pub resources: PhaseReport,
}

#[derive(Debug)]
pub struct ProfiledFixtureTick {
    pub tick: FixtureTick,
    pub resources: Vec<ResourceTickSample>,
}

/// Bounded aggregate counters, not CPU time, RSS or network measurements.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResourceTotals {
    pub work_units: u64,
    pub outputs: u64,
    pub faults: u64,
}
impl ResourceTotals {
    fn observe(&mut self, report: &PhaseReport) {
        self.outputs += report.outputs.len() as u64;
        for outcome in &report.outcomes {
            self.work_units += outcome.work_units as u64;
            self.faults += u64::from(outcome.fault.is_some());
        }
    }
}

#[derive(Debug)]
pub struct FixtureRun {
    pub host: RunReport,
    pub resources: ResourceTotals,
    pub stopped: PhaseReport,
}

/// Owns the single writer and supervisor together. A caller cannot advance the world
/// independently of resources or obtain mutable access to either component.
pub struct FixtureHost {
    host: Host,
    supervisor: Supervisor,
    gamemode: ResourceId,
    max_players: usize,
}

fn view(world: &World) -> Result<FixtureView, RuntimeError> {
    FixtureView::new(world.entities().len())
}

fn resource_tick(
    supervisor: &mut Supervisor,
    gamemode: &ResourceId,
    world: &World,
) -> Result<PhaseReport, Error> {
    let report = supervisor.tick(world.tick(), view(world)?)?;
    if supervisor.state(gamemode) != Some(ResourceState::Running) {
        return Err(Error::GamemodeUnavailable(Box::new(report)));
    }
    Ok(report)
}

impl FixtureHost {
    pub fn start_builtin(plan: &Plan) -> Result<(Self, PhaseReport), Error> {
        Self::start(plan, builtin::programs(plan)?)
    }

    /// Trusted typed fixture programs only. All resources must start successfully
    /// before returning any admission capability.
    pub fn start(
        plan: &Plan,
        programs: impl IntoIterator<Item = (ResourceId, FixtureProgram)>,
    ) -> Result<(Self, PhaseReport), Error> {
        let host = Host::with_player_capacity(plan.config().player_capacity());
        let mut supervisor = Supervisor::new(plan, programs)?;
        let started = supervisor.start(view(host.world())?)?;
        if started
            .outcomes
            .iter()
            .any(|outcome| outcome.state != ResourceState::Running)
        {
            // Discard startup outputs and clean up independent resources.
            supervisor.stop(view(host.world())?)?;
            return Err(Error::StartFailed(Box::new(started)));
        }
        Ok((
            Self {
                host,
                supervisor,
                gamemode: plan.config().gamemode().clone(),
                max_players: plan.config().max_players(),
            },
            started,
        ))
    }

    pub fn world(&self) -> &World {
        self.host.world()
    }
    pub fn supervisor(&self) -> &Supervisor {
        &self.supervisor
    }

    /// Trusted test setup only; resource instructions cannot invoke this method.
    pub fn spawn_fixture_object(
        &mut self,
        dimension: u32,
        position: Vec3,
    ) -> Result<EntityId, Error> {
        Ok(self.host.spawn_fixture_object(dimension, position)?)
    }

    pub fn admit_fixture(
        &mut self,
        account: AccountId,
        connection: ConnectionId,
        character: CharacterId,
        dimension: u32,
        position: Vec3,
    ) -> Result<LocalClient, Error> {
        if self.host.stopped {
            return Err(HostError::Stopped.into());
        }
        if self.host.world().session_count() >= self.max_players {
            return Err(Error::Capacity);
        }
        Ok(self
            .host
            .admit_fixture(account, connection, character, dimension, position)?)
    }

    pub fn tick_once(&mut self) -> Result<FixtureTick, Error> {
        let host = self.host.tick_once()?;
        match resource_tick(&mut self.supervisor, &self.gamemode, self.host.world()) {
            Ok(resources) => Ok(FixtureTick { host, resources }),
            Err(error) => {
                let _ = self.shutdown();
                Err(error)
            }
        }
    }

    /// Opt-in local inspector; same authority and failure semantics as tick_once.
    /// No telemetry endpoint and no retained sample history in the host.
    pub fn tick_once_resource_profiled(&mut self) -> Result<ProfiledFixtureTick, Error> {
        let host = self.host.tick_once()?;
        let result = (|| {
            let profile = self
                .supervisor
                .tick_profiled(host.tick, view(self.host.world())?)?;
            if self.supervisor.state(&self.gamemode) != Some(ResourceState::Running) {
                return Err(Error::GamemodeUnavailable(Box::new(profile.report)));
            }
            Ok(ProfiledFixtureTick {
                tick: FixtureTick {
                    host,
                    resources: profile.report,
                },
                resources: profile.samples,
            })
        })();
        if result.is_err() {
            let _ = self.shutdown();
        }
        result
    }

    /// Local operator-only replacement, between authoritative ticks.
    pub fn reload(
        &mut self,
        id: &ResourceId,
        program: FixtureProgram,
    ) -> Result<ReloadReceipt, Error> {
        if self.host.stopped {
            return Err(HostError::Stopped.into());
        }
        Ok(self
            .supervisor
            .reload(id, program, view(self.host.world())?)?)
    }

    /// The same 30 Hz deadline scheduler as the plain host includes all resource
    /// tick work. Outputs are counted and dropped, never queued or executed.
    pub fn run(&mut self, stop: &AtomicBool, tick_limit: u64) -> Result<FixtureRun, Error> {
        if self.host.stopped {
            return Err(HostError::Stopped.into());
        }
        if !(1..=MAX_PROFILE_TICKS).contains(&tick_limit) {
            return Err(HostError::InvalidProfileLimit.into());
        }
        let mut resources = ResourceTotals::default();
        let supervisor = &mut self.supervisor;
        let gamemode = &self.gamemode;
        let host = self.host.run_inner::<false, _>(
            stop,
            tick_limit,
            None,
            |host| {
                let report = resource_tick(supervisor, gamemode, host.world())?;
                resources.observe(&report);
                Ok::<(), Error>(())
            },
            |_, _| {},
        );
        // run_inner closes all endpoints even on a failed tick. Stop programs
        // afterwards against the post-session-cleanup world, even on error.
        let stopped = self.supervisor.stop(view(self.host.world())?);
        Ok(FixtureRun {
            host: host?,
            resources,
            stopped: stopped?,
        })
    }

    /// Idempotent: close admission and endpoints, then stop resources once.
    pub fn shutdown(&mut self) -> Result<Option<PhaseReport>, Error> {
        if self.host.stopped {
            return Ok(None);
        }
        self.host.shutdown();
        Ok(Some(self.supervisor.stop(view(self.host.world())?)?))
    }
}

impl Drop for FixtureHost {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
