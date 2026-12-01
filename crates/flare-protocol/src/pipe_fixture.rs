//! Finite original fixture conversation shared by independent owned processes.
//! Not a network protocol or an identity credential.
use flare_core::{EntityId, Input, Vec3};

pub const MAX_PIPE_FIXTURE_TICKS: u64 = 3_600;
pub const RECONNECT_GAP: u64 = 3;
pub const RECONNECT_GRACE: u64 = 6;
// Fixed original scenario: world allocates the session before its entity.
// Not derived from an account, connection, offer or peer assertion.
pub const OWN: EntityId = EntityId(2);
pub const REMOTE: EntityId = EntityId(3);
pub const REMOTE_POSITION: Vec3 = Vec3 {
    x: 10.0,
    y: 0.0,
    z: 0.0,
};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub ticks: u64,
    pub full: u64,
    pub delta: u64,
    pub inputs: u64,
    pub controls: u64,
    pub bytes_in: usize,
    pub bytes_out: usize,
}

impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ticks={} full={} delta={} inputs={} controls={} bytes_in={} bytes_out={}",
            self.ticks,
            self.full,
            self.delta,
            self.inputs,
            self.controls,
            self.bytes_in,
            self.bytes_out
        )
    }
}

pub fn valid_tick_limit(ticks: u64) -> bool {
    (1..=MAX_PIPE_FIXTURE_TICKS).contains(&ticks)
}

pub fn valid_reconnect_limits(first: u64, second: u64) -> bool {
    first != 0 && second != 0 && first.checked_add(second).is_some_and(valid_tick_limit)
}

pub fn input(tick: u64) -> Input {
    Input {
        sequence: tick,
        x: if (tick.saturating_sub(1) / 30) % 2 == 0 {
            1.0
        } else {
            -1.0
        },
        y: 0.0,
    }
}

pub fn resync(tick: u64) -> bool {
    tick > 1 && tick % 17 == 0
}
