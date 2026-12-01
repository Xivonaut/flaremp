//! Single-writer runtime for original, in-process synthetic clients only.
pub mod authority;
pub mod checkpoint;
pub mod framed;
pub mod pipe_fixture;
pub mod population;
pub mod resources;
pub mod soak;
use flare_core::{
    AccountId, CharacterId, ConnectionId, EntityId, EntityKind, OwnedInput, OwnershipGeneration,
    OwnershipLease, PlayerCapacity, SessionId, Vec3, World, WorldError, MAX_PLAYERS, TICK_HZ,
};
pub use flare_protocol::ClientMessage as Command;
use flare_protocol::{
    decode_client, encode_snapshot, CodecError, LeasePoseEntry, LeasePoseView, LeaseView,
    LeaseViewEntry, MAX_LEASE_POSE_FRAME_BYTES, MAX_LEASE_VIEW_FRAME_BYTES,
};
use flare_sync::{
    ClientReplica, KeyframeDeferred, ReplicaPhases, ReplicationPolicy, Snapshot, SpatialIndex,
    MAX_DELTA_FRAME_BYTES, MAX_FULL_FRAME_BYTES,
};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const INPUT_CAPACITY: usize = 32;
pub const OUTPUT_CAPACITY: usize = 2;
pub const COMMANDS_PER_SESSION_TICK: usize = 8;
pub const MAX_RECONNECT_GRACE_TICKS: u64 = 300;
pub const MAX_PROFILE_TICKS: u64 = 108_000;
pub const MAX_SOAK_TICKS: u64 = 72 * 60 * 60 * TICK_HZ as u64;
pub const MAX_OUTPUT_BUDGET: usize = MAX_PLAYERS * MAX_DELTA_FRAME_BYTES;
pub const MAX_LEASE_DELIVERY_BYTES: usize = MAX_DELTA_FRAME_BYTES + MAX_LEASE_VIEW_FRAME_BYTES;
pub const MAX_LEASE_POSE_DELIVERY_BYTES: usize =
    MAX_LEASE_DELIVERY_BYTES + MAX_LEASE_POSE_FRAME_BYTES;
pub const MAX_KEYFRAME_BUDGET: usize = MAX_PLAYERS * MAX_FULL_FRAME_BYTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    Codec(CodecError),
    Backpressure,
    Empty,
    Closed,
}

enum LocalCommand {
    Standard(Command),
    Owned(OwnedInput),
}

struct SnapshotDelivery {
    snapshot: Snapshot,
    lease_view: Option<LeaseView>,
    lease_pose: Option<LeasePoseView>,
}

// One host producer and one endpoint consumer. Count a reservation before the
// snapshot is constructed/published; release it only after dequeue or failed send.
// The sync_channel remains the actual bounded queue. A concurrent dequeue can
// make a full observation conservative, never over-admit another snapshot.
#[derive(Default)]
struct SnapshotSlots(AtomicUsize);

impl SnapshotSlots {
    fn reserve(&self) -> bool {
        if self.0.load(Ordering::Acquire) >= OUTPUT_CAPACITY {
            return false;
        }
        let previous = self.0.fetch_add(1, Ordering::AcqRel);
        debug_assert!(previous < OUTPUT_CAPACITY);
        true
    }

    fn release(&self) {
        let previous = self.0.fetch_sub(1, Ordering::AcqRel);
        debug_assert!(previous > 0 && previous <= OUTPUT_CAPACITY);
    }
}

/// A local capability for exactly one synthetic session. Commands contain no session ID.
pub struct LocalClient {
    session: SessionId,
    commands: SyncSender<LocalCommand>,
    snapshots: Receiver<SnapshotDelivery>,
    snapshot_slots: Arc<SnapshotSlots>,
    open: Arc<AtomicBool>,
}

impl Drop for LocalClient {
    fn drop(&mut self) {
        self.open.store(false, Ordering::Release);
    }
}

impl LocalClient {
    pub fn session(&self) -> SessionId {
        self.session
    }

    pub fn try_submit(&self, command: Command) -> Result<(), TrySendError<Command>> {
        if !self.open.load(Ordering::Acquire) {
            return Err(TrySendError::Disconnected(command));
        }
        self.commands
            .try_send(LocalCommand::Standard(command))
            .map_err(|err| match err {
                TrySendError::Full(_) => TrySendError::Full(command),
                TrySendError::Disconnected(_) => TrySendError::Disconnected(command),
            })
    }

    /// Typed local fixture ingress; optional framed ingress delegates here
    /// only after negotiation and structural validation.
    pub fn try_submit_owned(&self, command: OwnedInput) -> Result<(), TrySendError<OwnedInput>> {
        if !self.open.load(Ordering::Acquire) {
            return Err(TrySendError::Disconnected(command));
        }
        self.commands
            .try_send(LocalCommand::Owned(command))
            .map_err(|err| match err {
                TrySendError::Full(_) => TrySendError::Full(command),
                TrySendError::Disconnected(_) => TrySendError::Disconnected(command),
            })
    }

    pub fn try_receive(&self) -> Result<Snapshot, TryRecvError> {
        self.try_receive_delivery()
            .map(|delivery| delivery.snapshot)
    }

    fn try_receive_delivery(&self) -> Result<SnapshotDelivery, TryRecvError> {
        if !self.open.load(Ordering::Acquire) {
            return Err(TryRecvError::Disconnected);
        }
        let snapshot = self.snapshots.try_recv()?;
        self.snapshot_slots.release();
        Ok(snapshot)
    }

    /// Decode one complete original fixture frame outside the simulation tick.
    pub fn try_submit_frame(&self, bytes: &[u8]) -> Result<(), FrameError> {
        let message = decode_client(bytes).map_err(FrameError::Codec)?;
        self.try_submit(message).map_err(|e| match e {
            TrySendError::Full(_) => FrameError::Backpressure,
            TrySendError::Disconnected(_) => FrameError::Closed,
        })
    }

    /// Encode a snapshot on the local consumer side, not on the simulation writer.
    pub fn try_receive_frame(&self) -> Result<Vec<u8>, FrameError> {
        let snapshot = self.try_receive().map_err(|e| match e {
            TryRecvError::Empty => FrameError::Empty,
            TryRecvError::Disconnected => FrameError::Closed,
        })?;
        encode_snapshot(&snapshot).map_err(FrameError::Codec)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostError {
    Stopped,
    World(WorldError),
    InvalidReconnectGrace,
    NotSuspended,
    InvalidProfileLimit,
    InvalidOutputBudget,
    InvalidKeyframeBudget,
    SavedCharacterRequired,
    SavedCharacterNotFound,
    InvalidPopulationScope,
    InvalidPopulationIdentity,
}

impl From<WorldError> for HostError {
    fn from(value: WorldError) -> Self {
        Self::World(value)
    }
}

struct Peer {
    commands: Receiver<LocalCommand>,
    snapshots: SyncSender<SnapshotDelivery>,
    lease_view: bool,
    lease_pose: bool,
    snapshot_slots: Arc<SnapshotSlots>,
    replica: ClientReplica,
    open: Arc<AtomicBool>,
}

impl Drop for Peer {
    fn drop(&mut self) {
        self.open.store(false, Ordering::Release);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TickReport {
    pub tick: u64,
    pub commands: usize,
    pub rejected: usize,
    pub movement_accepted: usize,
    pub movement_applied: usize,
    pub sent: usize,
    pub backpressure: usize,
    /// Full output slot detected before snapshot construction (subset of backpressure).
    pub replication_skipped: usize,
    /// Eligible output generation deferred by the optional aggregate byte cap.
    pub budget_deferred: usize,
    /// Full frame would exceed separate keyframe allowance (not total deferral).
    pub keyframe_deferred: usize,
    /// Encoded snapshot bytes successfully enqueued (including full frames).
    pub snapshot_bytes: usize,
    /// Optional paired lease-view bytes; part of aggregate delivery budget.
    pub lease_view_bytes: usize,
    pub lease_pose_bytes: usize,
    pub keyframe_bytes: usize,
    pub disconnected: usize,
    pub expired: usize,
}

/// Opt-in timing samples for local profiling. No wall-clock reads in the normal tick path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TickPhases {
    pub commands: Duration,
    pub simulation: Duration,
    pub spatial_index: Duration,
    pub replication: Duration,
    pub replica: ReplicaPhases,
    pub enqueue: Duration,
}

impl TickPhases {
    /// Replication work not covered by the subphase clocks (including reservations).
    pub fn replication_other(&self) -> Duration {
        self.replication.saturating_sub(
            self.replica
                .relevance
                .saturating_add(self.replica.staging)
                .saturating_add(self.replica.selection)
                .saturating_add(self.replica.frame)
                .saturating_add(self.enqueue),
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunReport {
    pub ticks: u64,
    pub overruns: u64,
    pub max_tick_time: Duration,
    pub backpressure: u64,
    pub replication_skipped: u64,
    pub budget_deferred: u64,
    pub keyframe_deferred: u64,
    pub snapshot_bytes: u64,
    pub lease_view_bytes: u64,
    pub lease_pose_bytes: u64,
    pub keyframe_bytes: u64,
    pub sent: u64,
    pub max_snapshot_bytes: usize,
    pub max_delivery_bytes: usize,
    pub max_keyframe_bytes: usize,
    pub movement_accepted: u64,
    pub movement_applied: u64,
    pub elapsed: Duration,
}

/// Wall-clock evidence for the local paced scheduler; no network RTT implied.
#[derive(Clone, Copy, Debug)]
pub struct TickTiming {
    pub tick: u64,
    pub started_at: Instant,
    pub work: Duration,
    pub start_lateness: Duration,
    /// Exact rational period before any overrun reanchor.
    pub deadline_budget: Duration,
    /// Completion past the original next deadline, zero if met.
    pub deadline_excess: Duration,
    pub overrun: bool,
}

#[derive(Debug)]
pub struct PacedProfile {
    pub run: RunReport,
    pub samples: Vec<TickTiming>,
    pub checkpoints: Option<checkpoint::PeriodicReport>,
}

/// Opt-in bounded histogram evidence for the paced population worker.
/// The hook/copy histograms are subsets of total work (not additive phases).
#[derive(Debug)]
pub struct PopulationPhaseProfile {
    pub run: RunReport,
    pub timing: soak::PhaseTimingSummary,
    pub checkpoints: checkpoint::PeriodicReport,
    pub checkpoint_hook: soak::Histogram,
    pub capture_copy: soak::Histogram,
}

/// Monotonic relative deadlines with an integer remainder: 30 periods = 1 second.
#[derive(Default)]
pub struct TickSchedule {
    deadline: Duration,
    remainder: u32,
}

impl TickSchedule {
    /// Relative deadline of the next simulation tick.
    pub fn deadline(&self) -> Duration {
        self.deadline
    }

    fn advance(&mut self) {
        self.remainder += 1_000_000_000 % TICK_HZ;
        let extra = self.remainder / TICK_HZ;
        self.remainder %= TICK_HZ;
        self.deadline += Duration::from_nanos(u64::from(1_000_000_000 / TICK_HZ + extra));
    }

    /// Report the rational period and lateness; rebase after an overrun,
    /// without scheduling a burst of catch-up ticks.
    pub fn complete(&mut self, completed: Duration) -> (Duration, Duration) {
        let started_deadline = self.deadline;
        self.advance();
        let budget = self.deadline - started_deadline;
        let excess = completed.saturating_sub(self.deadline);
        if !excess.is_zero() {
            // Never run a burst of catch-up ticks after an overrun.
            self.deadline = completed;
            self.remainder = 0;
            self.advance();
        }
        (budget, excess)
    }
}

#[derive(Default)]
pub struct Host {
    world: World,
    peers: BTreeMap<SessionId, Peer>,
    stopped: bool,
    policy: Option<ReplicationPolicy>,
    output_budget: Option<usize>,
    keyframe_budget: Option<usize>,
    output_cursor: Option<SessionId>,
    reconnect_grace: u64,
    suspended: BTreeMap<SessionId, u64>,
    saved_population: Option<population::SavedPopulation>,
}

impl Host {
    pub fn with_player_capacity(capacity: PlayerCapacity) -> Self {
        Self {
            world: World::with_player_capacity(capacity),
            ..Self::default()
        }
    }

    /// Restore before admission. All original local endpoint and replica state starts fresh.
    pub fn from_checkpoint(bytes: &[u8]) -> Result<Self, flare_core::CheckpointError> {
        Self::from_checkpoint_with_capacity(bytes, PlayerCapacity::default())
    }

    pub fn from_checkpoint_with_capacity(
        bytes: &[u8],
        capacity: PlayerCapacity,
    ) -> Result<Self, flare_core::CheckpointError> {
        Ok(Self {
            world: World::restore_checkpoint_with_capacity(bytes, capacity)?,
            ..Self::default()
        })
    }

    /// Explicitly opt into adaptive replication for this local fixture host.
    pub fn with_replication_policy(policy: ReplicationPolicy) -> Self {
        Self::with_replication_policy_and_capacity(policy, PlayerCapacity::default())
    }

    pub fn with_replication_policy_and_capacity(
        policy: ReplicationPolicy,
        capacity: PlayerCapacity,
    ) -> Self {
        Self {
            policy: Some(policy),
            ..Self::with_player_capacity(capacity)
        }
    }

    pub fn player_capacity(&self) -> PlayerCapacity {
        self.world.player_capacity()
    }

    /// Trusted local configuration only, before any endpoint is admitted.
    /// The minimum can carry any one legal complete snapshot or delta.
    pub fn with_output_budget(mut self, bytes: usize) -> Result<Self, HostError> {
        if self.stopped
            || !self.peers.is_empty()
            || !self.suspended.is_empty()
            || !(MAX_DELTA_FRAME_BYTES..=self.player_capacity().get() * MAX_DELTA_FRAME_BYTES)
                .contains(&bytes)
        {
            return Err(HostError::InvalidOutputBudget);
        }
        self.output_budget = Some(bytes);
        Ok(self)
    }

    /// Optional independent per-tick full-frame cap. At least one maximum
    /// complete frame fits, so a rotating eligible peer can always recover.
    pub fn with_keyframe_budget(mut self, bytes: usize) -> Result<Self, HostError> {
        if self.stopped
            || !self.peers.is_empty()
            || !self.suspended.is_empty()
            || !(MAX_FULL_FRAME_BYTES..=self.player_capacity().get() * MAX_FULL_FRAME_BYTES)
                .contains(&bytes)
        {
            return Err(HostError::InvalidKeyframeBudget);
        }
        self.keyframe_budget = Some(bytes);
        Ok(self)
    }

    /// Opt in before admission; zero preserves immediate cleanup. Grace is in simulation ticks.
    pub fn with_reconnect_grace(mut self, ticks: u64) -> Result<Self, HostError> {
        if self.stopped
            || !self.peers.is_empty()
            || !self.suspended.is_empty()
            || ticks > MAX_RECONNECT_GRACE_TICKS
        {
            return Err(HostError::InvalidReconnectGrace);
        }
        self.reconnect_grace = ticks;
        Ok(self)
    }

    pub fn reconnect_deadline(&self, session: SessionId) -> Option<u64> {
        self.suspended.get(&session).copied()
    }
    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn spawn_fixture_dynamic(
        &mut self,
        kind: EntityKind,
        dimension: u32,
        position: Vec3,
    ) -> Result<EntityId, HostError> {
        if self.stopped {
            return Err(HostError::Stopped);
        }
        if self.world.entities().len() + self.unclaimed_character_count()
            >= flare_core::MAX_ENTITIES
        {
            return Err(WorldError::Capacity.into());
        }
        Ok(self.world.spawn_dynamic(kind, dimension, position)?)
    }

    pub fn assign_fixture_owner(
        &mut self,
        entity: EntityId,
        expected: OwnershipGeneration,
        owner: SessionId,
        ttl_ticks: u64,
    ) -> Result<OwnershipLease, HostError> {
        if self.stopped {
            return Err(HostError::Stopped);
        }
        Ok(self
            .world
            .assign_owner(entity, expected, owner, ttl_ticks)?)
    }

    pub fn revoke_fixture_owner(
        &mut self,
        entity: EntityId,
        expected: OwnershipGeneration,
    ) -> Result<OwnershipLease, HostError> {
        if self.stopped {
            return Err(HostError::Stopped);
        }
        Ok(self.world.revoke_owner(entity, expected)?)
    }

    pub fn despawn_fixture_non_player(&mut self, entity: EntityId) -> Result<(), HostError> {
        if self.stopped {
            return Err(HostError::Stopped);
        }
        Ok(self.world.despawn_non_player(entity)?)
    }

    /// Server-owned object creation for original local fixtures.
    pub fn spawn_fixture_object(
        &mut self,
        dimension: u32,
        position: Vec3,
    ) -> Result<EntityId, HostError> {
        if self.stopped {
            return Err(HostError::Stopped);
        }
        if self.world.entities().len() + self.unclaimed_character_count()
            >= flare_core::MAX_ENTITIES
        {
            return Err(WorldError::Capacity.into());
        }
        Ok(self.world.spawn_object(dimension, position)?)
    }

    /// Trusted fixture admission; an external transport must authenticate and authorize first.
    pub fn admit_fixture(
        &mut self,
        account: AccountId,
        connection: ConnectionId,
        character: CharacterId,
        dimension: u32,
        position: Vec3,
    ) -> Result<LocalClient, HostError> {
        if self.stopped {
            return Err(HostError::Stopped);
        }
        if self.saved_population.is_some() && (account.0 == 0 || character.0 == 0) {
            return Err(HostError::InvalidPopulationIdentity);
        }
        if self
            .saved_population
            .as_ref()
            .is_some_and(|saved| saved.conflicts(account, character))
        {
            return Err(HostError::SavedCharacterRequired);
        }
        let reserved = self.unclaimed_character_count();
        if self.world.entities().len() + reserved >= flare_core::MAX_ENTITIES
            || self.world.session_count() + reserved >= self.player_capacity().get()
        {
            return Err(WorldError::Capacity.into());
        }
        let session = self
            .world
            .join(account, connection, character, dimension, position)?;
        Ok(self.attach(session))
    }

    fn attach(&mut self, session: SessionId) -> LocalClient {
        let (command_tx, command_rx) = mpsc::sync_channel(INPUT_CAPACITY);
        let (snapshot_tx, snapshot_rx) = mpsc::sync_channel(OUTPUT_CAPACITY);
        let open = Arc::new(AtomicBool::new(true));
        let snapshot_slots = Arc::new(SnapshotSlots::default());
        self.peers.insert(
            session,
            Peer {
                commands: command_rx,
                snapshots: snapshot_tx,
                lease_view: false,
                lease_pose: false,
                snapshot_slots: Arc::clone(&snapshot_slots),
                replica: self
                    .policy
                    .map_or_else(ClientReplica::default, ClientReplica::with_policy),
                open: Arc::clone(&open),
            },
        );
        LocalClient {
            session,
            commands: command_tx,
            snapshots: snapshot_rx,
            snapshot_slots,
            open,
        }
    }

    /// Trusted local lifecycle only: a real transport must authenticate this identity first.
    /// The previous endpoints and replication history are never reused.
    pub fn resume_fixture(
        &mut self,
        session: SessionId,
        account: AccountId,
        character: CharacterId,
        connection: ConnectionId,
    ) -> Result<LocalClient, HostError> {
        if self.stopped {
            return Err(HostError::Stopped);
        }
        if self
            .reconnect_deadline(session)
            .is_none_or(|deadline| self.world.tick() >= deadline)
        {
            return Err(HostError::NotSuspended);
        }
        self.world
            .resume_session(session, account, character, connection)?;
        self.suspended.remove(&session);
        Ok(self.attach(session))
    }

    /// Explicitly detach an endpoint at a trusted host boundary. No client message exposes this.
    pub fn disconnect_fixture(&mut self, session: SessionId) -> Result<(), HostError> {
        if self.stopped {
            return Err(HostError::Stopped);
        }
        if self.peers.remove(&session).is_none() {
            return Err(WorldError::UnknownSession.into());
        }
        if self.reconnect_grace != 0 {
            self.world
                .suspend_session(session)
                .expect("active peer owns a connected session");
            let deadline = self.world.tick().saturating_add(self.reconnect_grace);
            self.suspended.insert(session, deadline);
        } else {
            self.finalize_population_session(session)
                .expect("active peer owns a session");
        }
        Ok(())
    }

    /// Trusted explicit permanent logout, even during reconnect grace. This
    /// is not a client message. A scoped host retains the committed character
    /// position in memory and discards session/connection/input state.
    pub fn logout_fixture(&mut self, session: SessionId) -> Result<(), HostError> {
        if self.stopped {
            return Err(HostError::Stopped);
        }
        if self.peers.remove(&session).is_none() && self.suspended.remove(&session).is_none() {
            return Err(WorldError::UnknownSession.into());
        }
        self.finalize_population_session(session)
            .expect("local endpoint owns session");
        Ok(())
    }

    fn expire_suspended(&mut self) -> usize {
        let tick = self.world.tick();
        let expired: Vec<_> = self
            .suspended
            .iter()
            .filter(|(_, deadline)| tick >= **deadline)
            .map(|(&session, _)| session)
            .collect();
        for session in &expired {
            self.suspended.remove(session);
            self.finalize_population_session(*session)
                .expect("retained session exists");
        }
        expired.len()
    }

    /// Executes one unpaced, deterministic simulation step. No blocking I/O or waits.
    pub fn tick_once(&mut self) -> Result<TickReport, HostError> {
        self.tick_once_inner::<false>().map(|(report, _)| report)
    }

    pub fn tick_once_profiled(&mut self) -> Result<(TickReport, TickPhases), HostError> {
        self.tick_once_inner::<true>()
    }

    fn tick_once_inner<const PROFILE: bool>(
        &mut self,
    ) -> Result<(TickReport, TickPhases), HostError> {
        if self.stopped {
            return Err(HostError::Stopped);
        }
        let mut last = PROFILE.then(Instant::now);
        let mut mark = || {
            last.as_mut()
                .map(|previous| {
                    let now = Instant::now();
                    let elapsed = now.duration_since(*previous);
                    *previous = now;
                    elapsed
                })
                .unwrap_or_default()
        };
        let mut report = TickReport::default();
        let mut disconnected = Vec::new();
        for (&session, peer) in &mut self.peers {
            if !peer.open.load(Ordering::Acquire) {
                disconnected.push(session);
                continue;
            }
            for _ in 0..COMMANDS_PER_SESSION_TICK {
                match peer.commands.try_recv() {
                    Ok(command) => {
                        report.commands += 1;
                        let accepted = match command {
                            LocalCommand::Standard(Command::Input(input)) => {
                                let ok = self.world.move_input(session, input).is_ok();
                                report.movement_accepted += usize::from(ok);
                                ok
                            }
                            LocalCommand::Standard(Command::Acknowledge(tick)) => {
                                peer.replica.acknowledge(tick)
                            }
                            LocalCommand::Standard(Command::Resync) => {
                                peer.replica.request_resync();
                                true
                            }
                            LocalCommand::Owned(input) => {
                                self.world.move_owned_input(session, input).is_ok()
                            }
                        };
                        if !accepted {
                            report.rejected += 1;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected.push(session);
                        break;
                    }
                }
            }
            // A disconnect observed while dequeueing invalidates unapplied inputs as well.
            if !peer.open.load(Ordering::Acquire) && disconnected.last() != Some(&session) {
                disconnected.push(session);
            }
        }
        for session in disconnected.drain(..) {
            self.disconnect_fixture(session).expect("known peer");
            report.disconnected += 1;
        }
        let commands = mark();
        report.movement_applied = self.world.step_with_input_count();
        report.expired = self.expire_suspended();
        report.tick = self.world.tick();
        let simulation = mark();
        let index = SpatialIndex::build(&self.world);
        let spatial_index = mark();
        let mut query = index.query();
        let mut remaining = self
            .output_budget
            .unwrap_or(self.player_capacity().get() * MAX_LEASE_POSE_DELIVERY_BYTES);
        let mut remaining_keyframes = self
            .keyframe_budget
            .unwrap_or(self.player_capacity().get() * MAX_FULL_FRAME_BYTES);
        let limited = self.output_budget.is_some();
        let mut first_deferred = None;
        let mut replica = ReplicaPhases::default();
        let mut enqueue = Duration::ZERO;
        let mut replicate = |session: SessionId, peer: &mut Peer| {
            if !peer.open.load(Ordering::Acquire) {
                disconnected.push(session);
                return;
            }
            if !peer.snapshot_slots.reserve() {
                report.backpressure += 1;
                report.replication_skipped += 1;
                // Nothing was generated or dropped: the reliable local FIFO
                // still owns every previously enqueued frame. Preserve those
                // ACKable states; normal expiry and byte limits govern recovery.
                return;
            }
            // Reserve the maximum legal frame before mutating replica history.
            // A deferral creates no ACKable state and retains the existing FIFO.
            let ceiling = peer.replica.max_encoded_bytes(report.tick)
                + if peer.lease_view {
                    MAX_LEASE_VIEW_FRAME_BYTES
                } else {
                    0
                }
                + if peer.lease_pose {
                    MAX_LEASE_POSE_FRAME_BYTES
                } else {
                    0
                };
            if limited && remaining < ceiling {
                peer.snapshot_slots.release();
                report.budget_deferred += 1;
                first_deferred.get_or_insert(session);
                return;
            }
            let result = if PROFILE {
                peer.replica.snapshot_with_query_budget_profiled(
                    &mut query,
                    session,
                    remaining_keyframes,
                    &mut replica,
                )
            } else {
                peer.replica
                    .snapshot_with_query_budget(&mut query, session, remaining_keyframes)
            };
            let snapshot = match result {
                Ok(snapshot) => snapshot.expect("one replica per active peer per tick"),
                Err(KeyframeDeferred) => {
                    peer.snapshot_slots.release();
                    report.keyframe_deferred += 1;
                    first_deferred.get_or_insert(session);
                    return;
                }
            };
            let enqueue_start = PROFILE.then(Instant::now);
            let bytes = snapshot.encoded_bytes();
            let full = snapshot.baseline.is_none();
            let lease_view = peer.lease_view.then(|| {
                let (tick, entities) = peer
                    .replica
                    .advertised_entities()
                    .expect("generated advertised state");
                debug_assert_eq!(tick, snapshot.tick);
                LeaseView {
                    tick,
                    entries: entities
                        .iter()
                        .filter_map(|entity| {
                            let lease = self.world.ownership(entity.id)?;
                            let expiry = lease.expires_at_tick?;
                            (lease.owner == Some(session) && expiry > tick).then_some(
                                LeaseViewEntry {
                                    entity: entity.id,
                                    generation: lease.generation,
                                    expires_at_tick: expiry,
                                    last_applied_input: lease.last_applied_input,
                                },
                            )
                        })
                        .collect(),
                }
            });
            let lease_bytes = lease_view.as_ref().map_or(0, LeaseView::encoded_bytes);
            let lease_pose = peer.lease_pose.then(|| {
                let leases = lease_view.as_ref().expect("pose requires lease view");
                LeasePoseView {
                    tick: leases.tick,
                    entries: leases
                        .entries
                        .iter()
                        .map(|lease| {
                            let entity = &self.world.entities()[&lease.entity];
                            LeasePoseEntry {
                                entity: entity.id,
                                dimension: entity.dimension,
                                position: entity.position,
                            }
                        })
                        .collect(),
                }
            });
            let pose_bytes = lease_pose.as_ref().map_or(0, LeasePoseView::encoded_bytes);
            debug_assert!(bytes + lease_bytes + pose_bytes <= ceiling);
            match peer.snapshots.try_send(SnapshotDelivery {
                snapshot,
                lease_view,
                lease_pose,
            }) {
                Ok(()) => {
                    report.sent += 1;
                    remaining -= bytes + lease_bytes + pose_bytes;
                    report.snapshot_bytes += bytes;
                    report.lease_view_bytes += lease_bytes;
                    report.lease_pose_bytes += pose_bytes;
                    if full {
                        remaining_keyframes -= bytes;
                        report.keyframe_bytes += bytes;
                    }
                }
                Err(TrySendError::Full(_)) => {
                    peer.snapshot_slots.release();
                    report.backpressure += 1;
                    // Do not retain a dropped snapshot as an acknowledgeable baseline.
                    peer.replica.request_resync();
                }
                Err(TrySendError::Disconnected(_)) => {
                    peer.snapshot_slots.release();
                    disconnected.push(session);
                }
            }
            if let Some(start) = enqueue_start {
                enqueue = enqueue.saturating_add(start.elapsed());
            }
        };
        if let Some(cursor) = self.output_cursor {
            for (&session, peer) in self.peers.range_mut(cursor..) {
                replicate(session, peer);
            }
            for (&session, peer) in self.peers.range_mut(..cursor) {
                replicate(session, peer);
            }
        } else {
            for (&session, peer) in &mut self.peers {
                replicate(session, peer);
            }
        }
        // First eligible deferred peer starts next tick; removed cursor IDs
        // naturally select the next greater ID (then wrap). No wait or backlog.
        self.output_cursor = first_deferred;
        for session in disconnected {
            self.disconnect_fixture(session).expect("known peer");
            report.disconnected += 1;
        }
        let replication = mark();
        Ok((
            report,
            TickPhases {
                commands,
                simulation,
                spatial_index,
                replication,
                replica,
                enqueue,
            },
        ))
    }

    /// Fixed-rate local host loop. Stop flag/limit checked between ticks; no catch-up burst.
    /// The caller owns the stop signal and can set it from a control thread.
    pub fn run(&mut self, stop: &AtomicBool, tick_limit: u64) -> Result<RunReport, HostError> {
        self.run_inner::<false, _>(stop, tick_limit, None, |_| Ok(()), |_, _| {})
    }

    /// Run with bounded, opt-in local periodic checkpoints. The worker is drained
    /// only after the host stops, including when a storage error ends the run.
    pub fn run_with_checkpoints(
        &mut self,
        stop: &AtomicBool,
        tick_limit: u64,
        mut checkpoints: checkpoint::PeriodicCheckpoints,
    ) -> Result<(RunReport, checkpoint::PeriodicReport), checkpoint::CheckpointRunError> {
        let run = self.run_inner::<false, _>(
            stop,
            tick_limit,
            None,
            |host| checkpoints.after_tick(host.world()),
            |_, _| {},
        );
        let persisted = checkpoints.finish();
        Ok((run?, persisted?))
    }

    /// Same paced scheduler with opt-in combined world/character captures.
    /// Only a scoped host with the exact expected scope is allowed.
    pub fn run_with_population_checkpoints(
        &mut self,
        stop: &AtomicBool,
        tick_limit: u64,
        mut checkpoints: population::PeriodicPopulationCheckpoints,
    ) -> Result<(RunReport, checkpoint::PeriodicReport), checkpoint::CheckpointRunError> {
        if self.population_scope() != Some(checkpoints.scope()) {
            return Err(checkpoint::CheckpointRunError::InvalidConfig);
        }
        let run = self.run_inner::<false, _>(
            stop,
            tick_limit,
            None,
            |host| checkpoints.after_tick(host),
            |_, _| {},
        );
        let persisted = checkpoints.finish();
        Ok((run?, persisted?))
    }

    /// Bounded measurement of the same population-checkpoint scheduler.
    pub fn run_profiled_with_population_checkpoints(
        &mut self,
        stop: &AtomicBool,
        tick_limit: u64,
        mut checkpoints: population::PeriodicPopulationCheckpoints,
    ) -> Result<PacedProfile, checkpoint::CheckpointRunError> {
        if !(1..=MAX_PROFILE_TICKS).contains(&tick_limit) {
            return Err(HostError::InvalidProfileLimit.into());
        }
        if self.population_scope() != Some(checkpoints.scope()) {
            return Err(checkpoint::CheckpointRunError::InvalidConfig);
        }
        let mut samples = Vec::with_capacity(tick_limit as usize);
        let run = self.run_inner::<false, _>(
            stop,
            tick_limit,
            None,
            |host| checkpoints.after_tick(host),
            |sample, _| samples.push(sample),
        );
        let persisted = checkpoints.finish();
        Ok(PacedProfile {
            run: run?,
            samples,
            checkpoints: Some(persisted?),
        })
    }

    /// Fixed-memory timing and view correlation while committed population
    /// captures are submitted to the existing nonblocking periodic worker.
    /// Final worker drain is outside tick and elapsed measurements.
    pub fn run_phase_summary_with_population_checkpoints(
        &mut self,
        stop: &AtomicBool,
        tick_limit: u64,
        mut clock: soak::TickStartRecorder,
        mut checkpoints: population::PeriodicPopulationCheckpoints,
    ) -> Result<PopulationPhaseProfile, checkpoint::CheckpointRunError> {
        if !(1..=MAX_PROFILE_TICKS).contains(&tick_limit) {
            return Err(HostError::InvalidProfileLimit.into());
        }
        if self.population_scope() != Some(checkpoints.scope()) {
            return Err(checkpoint::CheckpointRunError::InvalidConfig);
        }
        let mut timing = soak::PhaseTimingSummary::default();
        let mut checkpoint_hook = soak::Histogram::default();
        let mut capture_copy = soak::Histogram::default();
        let run = self.run_inner::<true, _>(
            stop,
            tick_limit,
            Some(&mut clock),
            |host| {
                let start = Instant::now();
                let result = checkpoints.after_tick_profiled(host, &mut capture_copy);
                checkpoint_hook.record(start.elapsed());
                result
            },
            |sample, phases| timing.record(sample, phases),
        );
        let persisted = checkpoints.finish();
        Ok(PopulationPhaseProfile {
            run: run?,
            timing,
            checkpoints: persisted?,
            checkpoint_hook,
            capture_copy,
        })
    }

    /// Opt-in bounded measurements of the actual paced scheduler. Periodic capture
    /// copy time is included in work; final checkpoint drain is outside elapsed time.
    pub fn run_profiled(
        &mut self,
        stop: &AtomicBool,
        tick_limit: u64,
        mut checkpoints: Option<checkpoint::PeriodicCheckpoints>,
    ) -> Result<PacedProfile, checkpoint::CheckpointRunError> {
        if !(1..=MAX_PROFILE_TICKS).contains(&tick_limit) {
            return Err(HostError::InvalidProfileLimit.into());
        }
        let mut samples = Vec::with_capacity(tick_limit as usize);
        let run = self.run_inner::<false, _>(
            stop,
            tick_limit,
            None,
            |host| {
                if let Some(worker) = &mut checkpoints {
                    worker.after_tick(host.world())?;
                }
                Ok::<_, checkpoint::CheckpointRunError>(())
            },
            |sample, _| samples.push(sample),
        );
        let persisted = checkpoints
            .map(checkpoint::PeriodicCheckpoints::finish)
            .transpose();
        Ok(PacedProfile {
            run: run?,
            samples,
            checkpoints: persisted?,
        })
    }

    /// Same scheduler, fixed-size histograms instead of per-tick history. No
    /// persistence or network activity. The explicit tick cap is 72 hours at 30 Hz.
    pub fn run_summary(
        &mut self,
        stop: &AtomicBool,
        tick_limit: u64,
    ) -> Result<(RunReport, soak::TimingSummary), HostError> {
        self.run_summary_inner(stop, tick_limit, None)
    }

    /// Same local summary, with a single-use bounded clock correlation token.
    pub fn run_summary_with_view_clock(
        &mut self,
        stop: &AtomicBool,
        tick_limit: u64,
        mut clock: soak::TickStartRecorder,
    ) -> Result<(RunReport, soak::TimingSummary), HostError> {
        self.run_summary_inner(stop, tick_limit, Some(&mut clock))
    }

    fn run_summary_inner(
        &mut self,
        stop: &AtomicBool,
        tick_limit: u64,
        clock: Option<&mut soak::TickStartRecorder>,
    ) -> Result<(RunReport, soak::TimingSummary), HostError> {
        if !(1..=MAX_SOAK_TICKS).contains(&tick_limit) {
            return Err(HostError::InvalidProfileLimit);
        }
        let mut summary = soak::TimingSummary::default();
        let run = self.run_inner::<false, _>(
            stop,
            tick_limit,
            clock,
            |_| Ok::<_, HostError>(()),
            |sample, _| summary.record(sample),
        )?;
        Ok((run, summary))
    }

    /// Opt-in fixed-memory phase attribution through the same paced scheduler.
    /// No checkpoint, network activity or per-tick transcript is retained.
    pub fn run_phase_summary(
        &mut self,
        stop: &AtomicBool,
        tick_limit: u64,
    ) -> Result<(RunReport, soak::PhaseTimingSummary), HostError> {
        self.run_phase_summary_inner(stop, tick_limit, None)
    }

    /// Opt-in local phase summary with bounded view-delay correlation.
    pub fn run_phase_summary_with_view_clock(
        &mut self,
        stop: &AtomicBool,
        tick_limit: u64,
        mut clock: soak::TickStartRecorder,
    ) -> Result<(RunReport, soak::PhaseTimingSummary), HostError> {
        self.run_phase_summary_inner(stop, tick_limit, Some(&mut clock))
    }

    fn run_phase_summary_inner(
        &mut self,
        stop: &AtomicBool,
        tick_limit: u64,
        clock: Option<&mut soak::TickStartRecorder>,
    ) -> Result<(RunReport, soak::PhaseTimingSummary), HostError> {
        if !(1..=MAX_SOAK_TICKS).contains(&tick_limit) {
            return Err(HostError::InvalidProfileLimit);
        }
        let mut summary = soak::PhaseTimingSummary::default();
        let run = self.run_inner::<true, _>(
            stop,
            tick_limit,
            clock,
            |_| Ok::<_, HostError>(()),
            |sample, phases| summary.record(sample, phases),
        )?;
        Ok((run, summary))
    }

    fn run_inner<const PHASES: bool, E: From<HostError>>(
        &mut self,
        stop: &AtomicBool,
        tick_limit: u64,
        mut view_clock: Option<&mut soak::TickStartRecorder>,
        mut after_tick: impl FnMut(&Host) -> Result<(), E>,
        mut observe: impl FnMut(TickTiming, TickPhases),
    ) -> Result<RunReport, E> {
        if self.stopped {
            return Err(HostError::Stopped.into());
        }
        let origin = Instant::now();
        let mut schedule = TickSchedule::default();
        let mut report = RunReport::default();
        let result = (|| {
            while report.ticks < tick_limit && !stop.load(Ordering::Acquire) {
                let wait = schedule.deadline.saturating_sub(origin.elapsed());
                if !wait.is_zero() {
                    std::thread::sleep(wait);
                }
                if stop.load(Ordering::Acquire) {
                    break;
                }
                let start = Instant::now();
                let start_since_origin = start.duration_since(origin);
                let start_lateness = start_since_origin.saturating_sub(schedule.deadline);
                if let Some(clock) = view_clock.as_deref_mut() {
                    clock.record(
                        self.world
                            .tick()
                            .checked_add(1)
                            .expect("simulation tick exhausted"),
                        start,
                    );
                }
                let (tick, phases) = self.tick_once_inner::<PHASES>()?;
                after_tick(self)?;
                let completed = origin.elapsed();
                let work = completed.saturating_sub(start_since_origin);
                report.max_tick_time = report.max_tick_time.max(work);
                report.ticks += 1;
                report.backpressure += tick.backpressure as u64;
                report.replication_skipped += tick.replication_skipped as u64;
                report.budget_deferred += tick.budget_deferred as u64;
                report.keyframe_deferred += tick.keyframe_deferred as u64;
                report.snapshot_bytes += tick.snapshot_bytes as u64;
                report.lease_view_bytes += tick.lease_view_bytes as u64;
                report.lease_pose_bytes += tick.lease_pose_bytes as u64;
                report.keyframe_bytes += tick.keyframe_bytes as u64;
                report.sent += tick.sent as u64;
                report.max_snapshot_bytes = report.max_snapshot_bytes.max(tick.snapshot_bytes);
                report.max_delivery_bytes = report
                    .max_delivery_bytes
                    .max(tick.snapshot_bytes + tick.lease_view_bytes + tick.lease_pose_bytes);
                report.max_keyframe_bytes = report.max_keyframe_bytes.max(tick.keyframe_bytes);
                report.movement_accepted += tick.movement_accepted as u64;
                report.movement_applied += tick.movement_applied as u64;
                let (deadline_budget, deadline_excess) = schedule.complete(completed);
                let overrun = !deadline_excess.is_zero();
                if overrun {
                    report.overruns += 1;
                }
                observe(
                    TickTiming {
                        tick: tick.tick,
                        started_at: start,
                        work,
                        start_lateness,
                        deadline_budget,
                        deadline_excess,
                        overrun,
                    },
                    phases,
                );
            }
            report.elapsed = origin.elapsed();
            Ok(report)
        })();
        self.shutdown();
        result
    }

    /// Stop admission, release sessions and close the local command/snapshot channels.
    /// The caller may persist a checkpoint after this returns; no disk I/O here.
    pub fn shutdown(&mut self) {
        self.stopped = true;
        while let Some((session, _)) = self.peers.pop_first() {
            self.finalize_population_session(session)
                .expect("host peer owns an active session");
        }
        while let Some((session, _)) = self.suspended.pop_first() {
            self.finalize_population_session(session)
                .expect("retained session exists");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_is_exact_at_thirty_hz() {
        let mut schedule = TickSchedule::default();
        for _ in 0..30 {
            assert_eq!(schedule.complete(schedule.deadline).1, Duration::ZERO);
        }
        assert_eq!(schedule.deadline, Duration::from_secs(1));
    }

    #[test]
    fn overrun_reanchors_without_catch_up() {
        let mut schedule = TickSchedule::default();
        assert_eq!(
            schedule.complete(Duration::from_millis(100)),
            (
                Duration::from_nanos(33_333_333),
                Duration::from_nanos(66_666_667)
            )
        );
        assert_eq!(schedule.deadline, Duration::from_nanos(133_333_333));
        assert_eq!(
            schedule.complete(Duration::from_millis(140)).1,
            Duration::ZERO
        );
    }

    #[test]
    fn exact_deadline_and_one_nanosecond_late_preserve_period_accounting() {
        let mut schedule = TickSchedule::default();
        assert_eq!(
            schedule.complete(Duration::from_nanos(33_333_333)),
            (Duration::from_nanos(33_333_333), Duration::ZERO)
        );
        assert_eq!(
            schedule.complete(Duration::from_nanos(66_666_666)),
            (Duration::from_nanos(33_333_333), Duration::ZERO)
        );
        assert_eq!(
            schedule.complete(Duration::from_nanos(100_000_001)),
            (Duration::from_nanos(33_333_334), Duration::from_nanos(1))
        );
        assert_eq!(schedule.deadline, Duration::from_nanos(133_333_334));
    }
}
