//! Local synthetic authority handover. One coordinator owns the only Host it can
//! advance; opaque in-process tickets are not credentials or distributed fencing.
pub mod recovery;
pub mod registry;
pub mod runtime;
use crate::{Host, HostError, LocalClient, TickReport};
use flare_core::{
    AccountId, CharacterId, CheckpointError, ConnectionId, EntityId, EntityKind,
    OwnershipGeneration, OwnershipLease, SessionId, Vec3, World,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuthorityIdentity {
    pub world: u64,
    pub instance: u64,
    pub epoch: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandoverIdentity {
    pub source: AuthorityIdentity,
    pub destination: u64,
    pub next_epoch: u64,
    pub captured_tick: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthorityStatus {
    Active(AuthorityIdentity),
    Quiesced(HandoverIdentity),
    Closed { world: u64, last_epoch: u64 },
}

#[derive(Clone, Debug)]
pub struct AuthorityTicket {
    scope: Arc<()>,
    identity: AuthorityIdentity,
}

impl AuthorityTicket {
    pub fn identity(&self) -> AuthorityIdentity {
        self.identity
    }
}

#[derive(Clone, Debug)]
pub struct HandoverTicket {
    scope: Arc<()>,
    identity: HandoverIdentity,
}

impl HandoverTicket {
    pub fn identity(&self) -> HandoverIdentity {
        self.identity
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthorityError {
    InvalidIdentity,
    ForeignTicket,
    StaleTicket,
    NotActive,
    NotQuiesced,
    EpochExhausted,
    Checkpoint(CheckpointError),
    Host(HostError),
}

impl From<HostError> for AuthorityError {
    fn from(value: HostError) -> Self {
        Self::Host(value)
    }
}

enum Phase {
    Active {
        identity: AuthorityIdentity,
        host: Box<Host>,
    },
    Quiesced {
        identity: HandoverIdentity,
        checkpoint: Vec<u8>,
    },
    Closed,
}

/// Owns one default-configured synthetic Host or one immutable bounded checkpoint,
/// never two live hosts. The source is stopped before a new Host is constructed.
/// No host, mutable world, arbitrary closure, or external checkpoint ingress is exposed.
pub struct LocalAuthority {
    scope: Arc<()>,
    world: u64,
    last_epoch: u64,
    phase: Phase,
}

impl LocalAuthority {
    pub fn new(world: u64, instance: u64) -> Result<(Self, AuthorityTicket), AuthorityError> {
        if world == 0 || instance == 0 {
            return Err(AuthorityError::InvalidIdentity);
        }
        let scope = Arc::new(());
        let identity = AuthorityIdentity {
            world,
            instance,
            epoch: 1,
        };
        let ticket = AuthorityTicket {
            scope: Arc::clone(&scope),
            identity,
        };
        Ok((
            Self {
                scope,
                world,
                last_epoch: 1,
                phase: Phase::Active {
                    identity,
                    host: Box::default(),
                },
            },
            ticket,
        ))
    }

    pub fn status(&self) -> AuthorityStatus {
        match &self.phase {
            Phase::Active { identity, .. } => AuthorityStatus::Active(*identity),
            Phase::Quiesced { identity, .. } => AuthorityStatus::Quiesced(*identity),
            Phase::Closed => AuthorityStatus::Closed {
                world: self.world,
                last_epoch: self.last_epoch,
            },
        }
    }

    fn validate_active(&self, ticket: &AuthorityTicket) -> Result<(), AuthorityError> {
        if !Arc::ptr_eq(&self.scope, &ticket.scope) {
            return Err(AuthorityError::ForeignTicket);
        }
        match &self.phase {
            Phase::Active { identity, .. } if *identity == ticket.identity => Ok(()),
            Phase::Active { .. } => Err(AuthorityError::StaleTicket),
            _ => Err(AuthorityError::NotActive),
        }
    }

    fn active_mut(&mut self, ticket: &AuthorityTicket) -> Result<&mut Host, AuthorityError> {
        self.validate_active(ticket)?;
        match &mut self.phase {
            Phase::Active { host, .. } => Ok(host),
            _ => unreachable!("validated active phase"),
        }
    }

    pub fn world(&self, ticket: &AuthorityTicket) -> Result<&World, AuthorityError> {
        self.validate_active(ticket)?;
        match &self.phase {
            Phase::Active { host, .. } => Ok(host.world()),
            _ => unreachable!("validated active phase"),
        }
    }

    pub fn tick(&mut self, ticket: &AuthorityTicket) -> Result<TickReport, AuthorityError> {
        Ok(self.active_mut(ticket)?.tick_once()?)
    }

    pub fn admit(
        &mut self,
        ticket: &AuthorityTicket,
        account: AccountId,
        connection: ConnectionId,
        character: CharacterId,
        dimension: u32,
        position: Vec3,
    ) -> Result<LocalClient, AuthorityError> {
        Ok(self
            .active_mut(ticket)?
            .admit_fixture(account, connection, character, dimension, position)?)
    }

    pub fn spawn_object(
        &mut self,
        ticket: &AuthorityTicket,
        dimension: u32,
        position: Vec3,
    ) -> Result<EntityId, AuthorityError> {
        Ok(self
            .active_mut(ticket)?
            .spawn_fixture_object(dimension, position)?)
    }

    pub fn spawn_dynamic(
        &mut self,
        ticket: &AuthorityTicket,
        kind: EntityKind,
        dimension: u32,
        position: Vec3,
    ) -> Result<EntityId, AuthorityError> {
        Ok(self
            .active_mut(ticket)?
            .spawn_fixture_dynamic(kind, dimension, position)?)
    }

    pub fn assign_owner(
        &mut self,
        ticket: &AuthorityTicket,
        entity: EntityId,
        expected: OwnershipGeneration,
        session: SessionId,
        ttl_ticks: u64,
    ) -> Result<OwnershipLease, AuthorityError> {
        Ok(self
            .active_mut(ticket)?
            .assign_fixture_owner(entity, expected, session, ttl_ticks)?)
    }

    /// Quiesce the source at its current completed tick. Close endpoints and revoke
    /// leases before capturing non-player state. Queued commands are discarded.
    /// No writer exists in the quiesced phase. Reserve the next epoch before stopping.
    pub fn prepare(
        &mut self,
        source: &AuthorityTicket,
        destination: u64,
    ) -> Result<HandoverTicket, AuthorityError> {
        self.validate_active(source)?;
        if destination == 0 || destination == source.identity.instance {
            return Err(AuthorityError::InvalidIdentity);
        }
        let next_epoch = self
            .last_epoch
            .checked_add(1)
            .ok_or(AuthorityError::EpochExhausted)?;
        let captured_tick = self.world(source)?.tick();
        if captured_tick > u64::MAX / 2 {
            return Err(AuthorityError::Checkpoint(CheckpointError::InvalidTick));
        }
        let host = self.active_mut(source)?;
        host.shutdown();
        let checkpoint = host.world().capture_checkpoint();
        let identity = HandoverIdentity {
            source: source.identity,
            destination,
            next_epoch,
            captured_tick,
        };
        self.last_epoch = next_epoch;
        self.phase = Phase::Quiesced {
            identity,
            checkpoint,
        };
        Ok(HandoverTicket {
            scope: Arc::clone(&self.scope),
            identity,
        })
    }

    fn finish(
        &mut self,
        handover: &HandoverTicket,
        instance: u64,
    ) -> Result<AuthorityTicket, AuthorityError> {
        if !Arc::ptr_eq(&self.scope, &handover.scope) {
            return Err(AuthorityError::ForeignTicket);
        }
        let Phase::Quiesced {
            identity,
            checkpoint,
        } = &self.phase
        else {
            return Err(AuthorityError::NotQuiesced);
        };
        if *identity != handover.identity {
            return Err(AuthorityError::StaleTicket);
        }
        // Decode while no writer exists; failure retains the quiesced state.
        let host = Host::from_checkpoint(checkpoint).map_err(AuthorityError::Checkpoint)?;
        let identity = AuthorityIdentity {
            world: self.world,
            instance,
            epoch: identity.next_epoch,
        };
        self.phase = Phase::Active {
            identity,
            host: Box::new(host),
        };
        Ok(AuthorityTicket {
            scope: Arc::clone(&self.scope),
            identity,
        })
    }

    /// Activate the prepared destination, with a fresh host and no old sessions.
    pub fn commit(&mut self, handover: &HandoverTicket) -> Result<AuthorityTicket, AuthorityError> {
        self.finish(handover, handover.identity.destination)
    }

    /// Cancel after quiescence by recreating the source under the reserved new
    /// epoch. Never resurrect the old Host, sessions, tickets or queued inputs.
    pub fn abort(&mut self, handover: &HandoverTicket) -> Result<AuthorityTicket, AuthorityError> {
        self.finish(handover, handover.identity.source.instance)
    }

    pub fn close(&mut self, ticket: &AuthorityTicket) -> Result<(), AuthorityError> {
        self.active_mut(ticket)?.shutdown();
        self.phase = Phase::Closed;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhausted_epoch_rejects_before_quiescing() {
        let (mut authority, source) = LocalAuthority::new(1, 10).unwrap();
        authority.last_epoch = u64::MAX;
        assert!(matches!(
            authority.prepare(&source, 20),
            Err(AuthorityError::EpochExhausted)
        ));
        assert_eq!(
            authority.status(),
            AuthorityStatus::Active(source.identity())
        );
        assert_eq!(authority.tick(&source).unwrap().tick, 1);
    }

    #[test]
    fn invalid_retained_checkpoint_never_activates_either_host() {
        let (mut authority, source) = LocalAuthority::new(1, 10).unwrap();
        let transfer = authority.prepare(&source, 20).unwrap();
        if let Phase::Quiesced { checkpoint, .. } = &mut authority.phase {
            checkpoint[0] ^= 1;
        }
        for result in [authority.commit(&transfer), authority.abort(&transfer)] {
            assert!(matches!(
                result,
                Err(AuthorityError::Checkpoint(CheckpointError::Version))
            ));
        }
        assert_eq!(
            authority.status(),
            AuthorityStatus::Quiesced(transfer.identity())
        );
        assert_eq!(authority.tick(&source), Err(AuthorityError::NotActive));
    }
}
