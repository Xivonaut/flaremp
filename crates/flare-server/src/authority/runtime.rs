//! Bounded local runtime gate for an independently expected registry head.
//! Explicit control-plane refresh performs I/O; simulation operations never do.
use super::{
    registry::{inspect_registry, RegistryError, RegistryHead},
    AuthorityError, AuthorityIdentity, AuthorityStatus, AuthorityTicket, HandoverTicket,
    LocalAuthority,
};
use crate::{LocalClient, TickReport};
use flare_core::{
    AccountId, CharacterId, ConnectionId, EntityId, EntityKind, OwnershipGeneration,
    OwnershipLease, SessionId, Vec3, World,
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub const MAX_RUNTIME_OPERATIONS_PER_REFRESH: u32 = 512;
pub const MAX_RUNTIME_REFRESH_AGE_MS: u64 = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeRefreshPolicy {
    max_operations: u32,
    max_age: Duration,
}
impl RuntimeRefreshPolicy {
    pub fn new(max_operations: u32, max_age_ms: u64) -> Result<Self, RuntimeError> {
        if !(1..=MAX_RUNTIME_OPERATIONS_PER_REFRESH).contains(&max_operations)
            || !(1..=MAX_RUNTIME_REFRESH_AGE_MS).contains(&max_age_ms)
        {
            return Err(RuntimeError::InvalidPolicy);
        }
        Ok(Self {
            max_operations,
            max_age: Duration::from_millis(max_age_ms),
        })
    }
}

#[derive(Debug)]
pub enum RuntimeError {
    InvalidPolicy,
    HeadMismatch,
    RefreshRequired,
    Terminal,
    Registry(RegistryError),
    Authority(AuthorityError),
}
impl From<AuthorityError> for RuntimeError {
    fn from(value: AuthorityError) -> Self {
        Self::Authority(value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegisteredRuntimeStatus {
    Ready {
        identity: AuthorityIdentity,
        remaining_operations: u32,
    },
    RefreshRequired {
        identity: AuthorityIdentity,
    },
    Fenced,
    Released,
}

/// No mutable Host/authority escapes while active. This opt-in gate protects
/// one owned synthetic runtime, not independent raw Hosts or remote writers.
/// The head is pinned; a newer observation never silently rebinds this owner.
pub struct RegisteredRuntime {
    owner: Option<LocalAuthority>,
    ticket: AuthorityTicket,
    registry: PathBuf,
    genesis: AuthorityIdentity,
    expected: RegistryHead,
    policy: RuntimeRefreshPolicy,
    refreshed_at: Instant,
    remaining: u32,
    fenced: bool,
}

impl RegisteredRuntime {
    /// Consume an existing trusted local owner and validate exact head before
    /// exposing it. Invalid binding drops the owner and closes its endpoints.
    pub fn bind(
        owner: LocalAuthority,
        ticket: AuthorityTicket,
        registry: &Path,
        genesis: AuthorityIdentity,
        expected: RegistryHead,
        policy: RuntimeRefreshPolicy,
    ) -> Result<Self, RuntimeError> {
        let started = Instant::now();
        if owner.status() != AuthorityStatus::Active(expected.identity)
            || ticket.identity() != expected.identity
        {
            return Err(RuntimeError::HeadMismatch);
        }
        owner.world(&ticket)?;
        if inspect_registry(registry, genesis).map_err(RuntimeError::Registry)? != expected {
            return Err(RuntimeError::HeadMismatch);
        }
        Ok(Self {
            owner: Some(owner),
            ticket,
            registry: registry.to_path_buf(),
            genesis,
            expected,
            policy,
            refreshed_at: started,
            remaining: policy.max_operations,
            fenced: false,
        })
    }

    fn fresh(&self, now: Instant) -> bool {
        self.remaining > 0 && now.saturating_duration_since(self.refreshed_at) < self.policy.max_age
    }

    pub fn status(&self) -> RegisteredRuntimeStatus {
        if self.owner.is_none() {
            if self.fenced {
                RegisteredRuntimeStatus::Fenced
            } else {
                RegisteredRuntimeStatus::Released
            }
        } else if self.fresh(Instant::now()) {
            RegisteredRuntimeStatus::Ready {
                identity: self.expected.identity,
                remaining_operations: self.remaining,
            }
        } else {
            RegisteredRuntimeStatus::RefreshRequired {
                identity: self.expected.identity,
            }
        }
    }

    pub fn expected_head(&self) -> RegistryHead {
        self.expected
    }

    fn terminate(&mut self, fenced: bool) {
        if let Some(mut owner) = self.owner.take() {
            let _ = owner.close(&self.ticket);
        }
        self.remaining = 0;
        self.fenced = fenced;
    }

    /// Control-plane operation only. Refill credits only for the unchanged
    /// complete head. Any read/validation mismatch permanently fences this
    /// owner and closes endpoints; never implicitly accepts a newer epoch.
    pub fn refresh(&mut self) -> Result<(), RuntimeError> {
        if self.owner.is_none() {
            return Err(RuntimeError::Terminal);
        }
        let started = Instant::now();
        match inspect_registry(&self.registry, self.genesis) {
            Ok(head) if head == self.expected => {
                self.refreshed_at = started;
                self.remaining = self.policy.max_operations;
                Ok(())
            }
            Ok(_) => {
                self.terminate(true);
                Err(RuntimeError::HeadMismatch)
            }
            Err(error) => {
                self.terminate(true);
                Err(RuntimeError::Registry(error))
            }
        }
    }

    fn authorize_at(&mut self, now: Instant) -> Result<(), RuntimeError> {
        if self.owner.is_none() {
            return Err(RuntimeError::Terminal);
        }
        if !self.fresh(now) {
            return Err(RuntimeError::RefreshRequired);
        }
        // Count attempts, even a subsequently invalid Host operation.
        self.remaining -= 1;
        Ok(())
    }
    fn authorize(&mut self) -> Result<(), RuntimeError> {
        self.authorize_at(Instant::now())
    }

    pub fn world(&self) -> Result<&World, RuntimeError> {
        Ok(self
            .owner
            .as_ref()
            .ok_or(RuntimeError::Terminal)?
            .world(&self.ticket)?)
    }
    pub fn tick(&mut self) -> Result<TickReport, RuntimeError> {
        self.authorize()?;
        Ok(self.owner.as_mut().unwrap().tick(&self.ticket)?)
    }
    pub fn admit(
        &mut self,
        account: AccountId,
        connection: ConnectionId,
        character: CharacterId,
        dimension: u32,
        position: Vec3,
    ) -> Result<LocalClient, RuntimeError> {
        self.authorize()?;
        Ok(self.owner.as_mut().unwrap().admit(
            &self.ticket,
            account,
            connection,
            character,
            dimension,
            position,
        )?)
    }
    pub fn spawn_object(
        &mut self,
        dimension: u32,
        position: Vec3,
    ) -> Result<EntityId, RuntimeError> {
        self.authorize()?;
        Ok(self
            .owner
            .as_mut()
            .unwrap()
            .spawn_object(&self.ticket, dimension, position)?)
    }
    pub fn spawn_dynamic(
        &mut self,
        kind: EntityKind,
        dimension: u32,
        position: Vec3,
    ) -> Result<EntityId, RuntimeError> {
        self.authorize()?;
        Ok(self
            .owner
            .as_mut()
            .unwrap()
            .spawn_dynamic(&self.ticket, kind, dimension, position)?)
    }
    pub fn assign_owner(
        &mut self,
        entity: EntityId,
        expected: OwnershipGeneration,
        session: SessionId,
        ttl_ticks: u64,
    ) -> Result<OwnershipLease, RuntimeError> {
        self.authorize()?;
        Ok(self.owner.as_mut().unwrap().assign_owner(
            &self.ticket,
            entity,
            expected,
            session,
            ttl_ticks,
        )?)
    }

    /// Release only a successfully quiesced owner to offline handover tooling.
    /// The runtime is terminal afterwards. A failed prepare retains the owner.
    pub fn prepare(
        &mut self,
        destination: u64,
    ) -> Result<(LocalAuthority, HandoverTicket), RuntimeError> {
        self.authorize()?;
        let handover = self
            .owner
            .as_mut()
            .unwrap()
            .prepare(&self.ticket, destination)?;
        self.remaining = 0;
        Ok((self.owner.take().unwrap(), handover))
    }

    /// Safety shutdown is always allowed, even if refresh credit expired.
    pub fn close(&mut self) {
        if self.owner.is_some() {
            self.terminate(false);
        }
    }
}

impl Drop for RegisteredRuntime {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authority::registry::initialize_registry;
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
    };

    #[test]
    fn monotonic_refresh_age_is_strict_and_write_budget_is_not_renewed_by_clock() {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "flare-runtime-clock-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let (owner, ticket) = LocalAuthority::new(1, 10).unwrap();
        let genesis = ticket.identity();
        let head = initialize_registry(&root, genesis).unwrap();
        let mut runtime = RegisteredRuntime::bind(
            owner,
            ticket,
            &root,
            genesis,
            head,
            RuntimeRefreshPolicy::new(2, 100).unwrap(),
        )
        .unwrap();
        let time = runtime.refreshed_at;
        assert!(runtime
            .authorize_at(time + Duration::from_millis(99))
            .is_ok());
        assert!(matches!(
            runtime.authorize_at(time + Duration::from_millis(100)),
            Err(RuntimeError::RefreshRequired)
        ));
        assert_eq!(runtime.remaining, 1);
        runtime.refresh().unwrap();
        assert_eq!(runtime.remaining, 2);
        runtime.close();
        fs::remove_dir_all(root).unwrap();
    }
}
