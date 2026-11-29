//! Bounded asynchronous presentation lifecycle for original local entity placeholders.
//! No engine, asset files, socket, or authoritative mutation.
use crate::valid_position;
use flare_core::{Entity, EntityId, EntityKind, Vec3};
use flare_sync::{ClientView, MAX_VISIBLE};
use std::{
    collections::BTreeMap,
    io,
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
    thread::{self, JoinHandle},
};

pub const MAX_STREAM_INFLIGHT: usize = 64;
pub const MAX_STREAM_SLOTS: usize = MAX_VISIBLE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamError {
    InvalidPolicy,
    InvalidIdentity,
    NoView,
    StaleView,
    InvalidView,
    GenerationExhausted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamPolicy {
    actions: usize,
    inflight: usize,
}
impl StreamPolicy {
    pub fn new(actions: usize, inflight: usize) -> Result<Self, StreamError> {
        if !(1..=MAX_STREAM_SLOTS).contains(&actions)
            || !(1..=MAX_STREAM_INFLIGHT).contains(&inflight)
        {
            return Err(StreamError::InvalidPolicy);
        }
        Ok(Self { actions, inflight })
    }
    pub fn actions(self) -> usize {
        self.actions
    }
    pub fn inflight(self) -> usize {
        self.inflight
    }
}
impl Default for StreamPolicy {
    fn default() -> Self {
        Self {
            actions: 32,
            inflight: 16,
        }
    }
}

/// Local presentation identity only. Epoch must be unique for each reconnect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    epoch: u64,
    entity: EntityId,
    generation: u64,
}
impl Ticket {
    pub fn epoch(self) -> u64 {
        self.epoch
    }
    pub fn entity(self) -> EntityId {
        self.entity
    }
    pub fn generation(self) -> u64 {
        self.generation
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadJob {
    ticket: Ticket,
    kind: EntityKind,
}
impl LoadJob {
    pub fn ticket(self) -> Ticket {
        self.ticket
    }
    pub fn kind(self) -> EntityKind {
        self.kind
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadResult {
    Prepared,
    Failed,
    Cancelled,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Completion {
    ticket: Ticket,
    result: LoadResult,
}
impl Completion {
    pub fn new(job: LoadJob, result: LoadResult) -> Self {
        Self {
            ticket: job.ticket,
            result,
        }
    }
    pub fn ticket(self) -> Ticket {
        self.ticket
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionStatus {
    Ready,
    Stale,
    Failed,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StreamAction {
    Retire(Ticket),
    Cancel(Ticket),
    Activate { ticket: Ticket, entity: Entity },
    Load(LoadJob),
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamStats {
    pub desired: usize,
    pub visible: usize,
    pub retiring: usize,
    pub inflight: usize,
    pub ready: usize,
    pub pending: usize,
    pub failed: usize,
    pub slots: usize,
}
#[derive(Debug)]
pub struct FrameReport {
    pub actions: Vec<StreamAction>,
    pub stats: StreamStats,
    pub slot_backpressure: bool,
}

#[derive(Clone, Copy)]
struct Desired {
    entity: Entity,
    ticket: Ticket,
    since: u64,
    failed: bool,
}
#[derive(Clone, Copy)]
struct Flight {
    ticket: Ticket,
    cancel_requested: bool,
}

/// Single-owner presentation queue: desired membership is an accepted view, not a
/// backlog of historical changes. Every outstanding physical slot stays bounded.
pub struct EntityStream {
    own: EntityId,
    epoch: u64,
    policy: StreamPolicy,
    next_generation: u64,
    latest_tick: Option<u64>,
    observer: Vec3,
    desired: BTreeMap<EntityId, Desired>,
    inflight: BTreeMap<EntityId, Flight>,
    ready: BTreeMap<EntityId, Ticket>,
    resident: BTreeMap<EntityId, Ticket>,
}

impl EntityStream {
    pub fn new(own: EntityId, epoch: u64, policy: StreamPolicy) -> Result<Self, StreamError> {
        if own.0 == 0 || epoch == 0 {
            return Err(StreamError::InvalidIdentity);
        }
        Ok(Self {
            own,
            epoch,
            policy,
            next_generation: 0,
            latest_tick: None,
            observer: Vec3::default(),
            desired: BTreeMap::new(),
            inflight: BTreeMap::new(),
            ready: BTreeMap::new(),
            resident: BTreeMap::new(),
        })
    }

    fn current(&self, ticket: Ticket) -> bool {
        self.desired
            .get(&ticket.entity)
            .is_some_and(|d| d.ticket == ticket)
    }
    fn slots(&self) -> usize {
        self.inflight.len() + self.ready.len() + self.resident.len()
    }
    fn pending(&self, desired: &Desired) -> bool {
        let id = desired.entity.id;
        !desired.failed
            && self.resident.get(&id) != Some(&desired.ticket)
            && self.ready.get(&id) != Some(&desired.ticket)
            && !self
                .inflight
                .get(&id)
                .is_some_and(|f| f.ticket == desired.ticket)
    }

    /// Latest accepted full logical view (including own entity). Validate completely
    /// before changing generations; position-only changes coalesce in-place.
    pub fn sync(&mut self, view: &ClientView) -> Result<(), StreamError> {
        let tick = view.latest_tick().ok_or(StreamError::NoView)?;
        let state = view.entities_sorted().ok_or(StreamError::NoView)?;
        if self.latest_tick.is_some_and(|last| tick <= last) {
            return Err(StreamError::StaleView);
        }
        let own = view.entity(self.own).ok_or(StreamError::InvalidView)?;
        if state.len() > MAX_VISIBLE
            || own.kind != EntityKind::Player
            || state
                .iter()
                .any(|e| e.id.0 == 0 || e.dimension != own.dimension || !valid_position(e.position))
        {
            return Err(StreamError::InvalidView);
        }
        let mut next = BTreeMap::new();
        let mut generation = self.next_generation;
        for entity in state.iter().filter(|e| e.id != self.own) {
            let item = if let Some(old) = self.desired.get(&entity.id).filter(|old| {
                old.entity.kind == entity.kind && old.entity.dimension == entity.dimension
            }) {
                Desired {
                    entity: *entity,
                    ..*old
                }
            } else {
                generation = generation
                    .checked_add(1)
                    .ok_or(StreamError::GenerationExhausted)?;
                Desired {
                    entity: *entity,
                    ticket: Ticket {
                        epoch: self.epoch,
                        entity: entity.id,
                        generation,
                    },
                    since: tick,
                    failed: false,
                }
            };
            next.insert(entity.id, item);
        }
        self.next_generation = generation;
        self.latest_tick = Some(tick);
        self.observer = own.position;
        self.desired = next;
        // Prepared markers carry no engine handles. Stale ready results are simply
        // discarded; physical in-flight/active slots remain until acknowledgement/retire.
        self.ready
            .retain(|id, ticket| self.desired.get(id).is_some_and(|d| d.ticket == *ticket));
        Ok(())
    }

    /// Immediate logical hide: stale resident markers never remain displayable while retirement waits.
    pub fn visible_entity(&self, id: EntityId) -> Option<Entity> {
        let ticket = self.resident.get(&id)?;
        self.desired
            .get(&id)
            .filter(|d| d.ticket == *ticket)
            .map(|d| d.entity)
    }
    pub fn stats(&self) -> StreamStats {
        let visible = self
            .resident
            .values()
            .filter(|ticket| self.current(**ticket))
            .count();
        StreamStats {
            desired: self.desired.len(),
            visible,
            retiring: self.resident.len() - visible,
            inflight: self.inflight.len(),
            ready: self.ready.len(),
            pending: self.desired.values().filter(|d| self.pending(d)).count(),
            failed: self.desired.values().filter(|d| d.failed).count(),
            slots: self.slots(),
        }
    }

    /// Nonblocking bounded work: retire first, request cancellation once, activate ready
    /// markers, then dispatch oldest desired entries (nearer first within the same age).
    pub fn frame(&mut self) -> FrameReport {
        let limit = self.policy.actions;
        let mut actions = Vec::with_capacity(limit);
        let stale: Vec<_> = self
            .resident
            .values()
            .filter(|ticket| !self.current(**ticket))
            .take(limit)
            .copied()
            .collect();
        for ticket in stale {
            self.resident.remove(&ticket.entity);
            actions.push(StreamAction::Retire(ticket));
        }
        let cancel: Vec<_> = self
            .inflight
            .values()
            .filter(|f| !f.cancel_requested && !self.current(f.ticket))
            .take(limit - actions.len())
            .map(|f| f.ticket)
            .collect();
        for ticket in cancel {
            self.inflight
                .get_mut(&ticket.entity)
                .expect("known flight")
                .cancel_requested = true;
            actions.push(StreamAction::Cancel(ticket));
        }
        let ready: Vec<_> = self
            .ready
            .values()
            .take(limit - actions.len())
            .copied()
            .collect();
        for ticket in ready {
            self.ready.remove(&ticket.entity);
            let entity = self.desired[&ticket.entity].entity;
            self.resident.insert(ticket.entity, ticket);
            actions.push(StreamAction::Activate { ticket, entity });
        }
        let capacity = (MAX_STREAM_SLOTS - self.slots())
            .min(self.policy.inflight - self.inflight.len())
            .min(limit - actions.len());
        if capacity > 0 {
            let mut candidates: Vec<_> = self
                .desired
                .values()
                .filter(|d| {
                    !d.failed
                        && !self.resident.contains_key(&d.entity.id)
                        && !self.ready.contains_key(&d.entity.id)
                        && !self.inflight.contains_key(&d.entity.id)
                })
                .copied()
                .collect();
            candidates.sort_unstable_by(|a, b| {
                a.since
                    .cmp(&b.since)
                    .then_with(|| {
                        a.entity
                            .position
                            .distance_squared(self.observer)
                            .total_cmp(&b.entity.position.distance_squared(self.observer))
                    })
                    .then_with(|| a.entity.id.cmp(&b.entity.id))
            });
            for item in candidates.into_iter().take(capacity) {
                self.inflight.insert(
                    item.entity.id,
                    Flight {
                        ticket: item.ticket,
                        cancel_requested: false,
                    },
                );
                actions.push(StreamAction::Load(LoadJob {
                    ticket: item.ticket,
                    kind: item.entity.kind,
                }));
            }
        }
        let stats = self.stats();
        FrameReport {
            actions,
            stats,
            slot_backpressure: stats.pending > 0
                && (stats.slots == MAX_STREAM_SLOTS || stats.inflight == self.policy.inflight),
        }
    }

    /// A cancellation request does not release a physical slot. Release only on
    /// matching completion; never admit an obsolete generation or foreign epoch.
    pub fn complete(&mut self, completion: Completion) -> CompletionStatus {
        let ticket = completion.ticket;
        if !self
            .inflight
            .get(&ticket.entity)
            .is_some_and(|f| f.ticket == ticket)
        {
            return CompletionStatus::Unknown;
        }
        self.inflight.remove(&ticket.entity);
        if !self.current(ticket) {
            return CompletionStatus::Stale;
        }
        match completion.result {
            LoadResult::Prepared => {
                self.ready.insert(ticket.entity, ticket);
                CompletionStatus::Ready
            }
            LoadResult::Failed | LoadResult::Cancelled => {
                self.desired
                    .get_mut(&ticket.entity)
                    .expect("current desired")
                    .failed = true;
                CompletionStatus::Failed
            }
        }
    }
}

/// Original placeholder preparation on a separate worker; both channels bounded.
/// No actual asset I/O. Only explicit test job descriptors cross the thread boundary.
pub struct FixtureLoadWorker {
    input: Option<SyncSender<LoadJob>>,
    output: Option<Receiver<Completion>>,
    thread: Option<JoinHandle<()>>,
}
impl FixtureLoadWorker {
    pub fn new(capacity: usize) -> io::Result<Self> {
        if !(1..=MAX_STREAM_INFLIGHT).contains(&capacity) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid fixture worker capacity",
            ));
        }
        let (input, jobs) = mpsc::sync_channel::<LoadJob>(capacity);
        let (results, output) = mpsc::sync_channel::<Completion>(capacity);
        let thread = thread::Builder::new()
            .name("flare-fixture-load".into())
            .spawn(move || {
                while let Ok(job) = jobs.recv() {
                    if results
                        .send(Completion::new(job, LoadResult::Prepared))
                        .is_err()
                    {
                        break;
                    }
                }
            })?;
        Ok(Self {
            input: Some(input),
            output: Some(output),
            thread: Some(thread),
        })
    }
    pub fn try_submit(&self, job: LoadJob) -> Result<(), TrySendError<LoadJob>> {
        self.input.as_ref().expect("worker input").try_send(job)
    }
    pub fn try_receive(&self) -> Result<Completion, TryRecvError> {
        self.output.as_ref().expect("worker output").try_recv()
    }
}
impl Drop for FixtureLoadWorker {
    fn drop(&mut self) {
        // Drop both channels before joining; an idle receiver or full result queue
        // cannot deadlock shutdown. This fixture worker performs no blocking asset I/O.
        drop(self.input.take());
        drop(self.output.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
