//! Original bounded fixture frames. No transport, credentials or game integration.
pub mod negotiation;
pub mod pipe_fixture;
pub mod record;
use flare_core::{
    Entity, EntityId, EntityKind, Input, OwnedInput, OwnershipGeneration, Vec3, WORLD_LIMIT,
};
use flare_sync::{
    Snapshot, MAX_DELTA_FRAME_BYTES, MAX_VISIBLE, REMOVE_BYTES, SNAPSHOT_FRAME_OVERHEAD,
    UPSERT_BYTES,
};

pub const VERSION: u16 = 1;
const MAGIC: [u8; 4] = *b"FLMP";
const HEADER: usize = 8;
const SNAPSHOT_PREFIX: usize = SNAPSHOT_FRAME_OVERHEAD - HEADER;
const ENTITY_BYTES: usize = UPSERT_BYTES;
const INPUT: u8 = 1;
const ACK: u8 = 2;
const RESYNC: u8 = 3;
const SNAPSHOT: u8 = 4;
const OWNED_INPUT: u8 = 5;
const LEASE_VIEW: u8 = 6;
const LEASE_POSE_VIEW: u8 = 7;
pub const OWNED_INPUT_FRAME_BYTES: usize = HEADER + 32;
pub const LEASE_VIEW_PREFIX_BYTES: usize = HEADER + 10;
pub const LEASE_VIEW_ENTRY_BYTES: usize = 32;
pub const MAX_LEASE_VIEW_FRAME_BYTES: usize =
    LEASE_VIEW_PREFIX_BYTES + MAX_VISIBLE * LEASE_VIEW_ENTRY_BYTES;
pub const LEASE_POSE_ENTRY_BYTES: usize = 24;
pub const MAX_LEASE_POSE_FRAME_BYTES: usize =
    LEASE_VIEW_PREFIX_BYTES + MAX_VISIBLE * LEASE_POSE_ENTRY_BYTES;
pub const MAX_FRAME_BYTES: usize = MAX_DELTA_FRAME_BYTES;
const _: () = assert!(MAX_LEASE_VIEW_FRAME_BYTES <= MAX_FRAME_BYTES);
const _: () = assert!(MAX_LEASE_POSE_FRAME_BYTES <= MAX_FRAME_BYTES);

/// Committed authoritative position at the paired lease sequence's tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeasePoseEntry {
    pub entity: EntityId,
    pub dimension: u32,
    pub position: Vec3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeasePoseView {
    pub tick: u64,
    pub entries: Vec<LeasePoseEntry>,
}

impl LeasePoseView {
    pub fn encoded_bytes(&self) -> usize {
        LEASE_VIEW_PREFIX_BYTES + self.entries.len() * LEASE_POSE_ENTRY_BYTES
    }
}

/// A server-issued self-owned visible lease; no owner/session identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeaseViewEntry {
    pub entity: EntityId,
    pub generation: OwnershipGeneration,
    pub expires_at_tick: u64,
    pub last_applied_input: u64,
}

/// Complete list (including empty) for one paired authoritative snapshot tick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaseView {
    pub tick: u64,
    pub entries: Vec<LeaseViewEntry>,
}

impl LeaseView {
    pub fn encoded_bytes(&self) -> usize {
        LEASE_VIEW_PREFIX_BYTES + self.entries.len() * LEASE_VIEW_ENTRY_BYTES
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClientMessage {
    Input(Input),
    Acknowledge(u64),
    Resync,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodecError {
    Length,
    Magic,
    Version,
    Reserved,
    Direction,
    InvalidValue,
    Count,
    EntityOrder,
    Baseline,
}

fn header(kind: u8, payload_length: usize) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(HEADER + payload_length);
    bytes.extend(MAGIC);
    bytes.extend(VERSION.to_le_bytes());
    bytes.push(kind);
    bytes.push(0);
    bytes
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn frame(bytes: &'a [u8]) -> Result<(u8, Self), CodecError> {
        if !(HEADER..=MAX_FRAME_BYTES).contains(&bytes.len()) {
            return Err(CodecError::Length);
        }
        let mut reader = Self(bytes);
        if reader.take::<4>()? != MAGIC {
            return Err(CodecError::Magic);
        }
        if reader.u16()? != VERSION {
            return Err(CodecError::Version);
        }
        let kind = reader.u8()?;
        if reader.u8()? != 0 {
            return Err(CodecError::Reserved);
        }
        Ok((kind, reader))
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N], CodecError> {
        let (head, tail) = self.0.split_at_checked(N).ok_or(CodecError::Length)?;
        self.0 = tail;
        head.try_into().map_err(|_| CodecError::Length)
    }
    fn u8(&mut self) -> Result<u8, CodecError> {
        Ok(self.take::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, CodecError> {
        Ok(u16::from_le_bytes(self.take()?))
    }
    fn u32(&mut self) -> Result<u32, CodecError> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn u64(&mut self) -> Result<u64, CodecError> {
        Ok(u64::from_le_bytes(self.take()?))
    }
    fn f32(&mut self) -> Result<f32, CodecError> {
        Ok(f32::from_le_bytes(self.take()?))
    }
    fn finish(self) -> Result<(), CodecError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(CodecError::Length)
        }
    }
}

fn validate_input(input: &Input) -> Result<(), CodecError> {
    if input.sequence == 0
        || [input.x, input.y]
            .iter()
            .any(|v| !v.is_finite() || v.abs() > 1.0)
    {
        return Err(CodecError::InvalidValue);
    }
    Ok(())
}

pub fn encode_client(message: ClientMessage) -> Result<Vec<u8>, CodecError> {
    let mut bytes = match message {
        ClientMessage::Input(input) => {
            validate_input(&input)?;
            let mut bytes = header(INPUT, 16);
            bytes.extend(input.sequence.to_le_bytes());
            bytes.extend(input.x.to_le_bytes());
            bytes.extend(input.y.to_le_bytes());
            bytes
        }
        ClientMessage::Acknowledge(_) => header(ACK, 8),
        ClientMessage::Resync => header(RESYNC, 0),
    };
    if let ClientMessage::Acknowledge(tick) = message {
        bytes.extend(tick.to_le_bytes());
    }
    Ok(bytes)
}

pub fn decode_client(bytes: &[u8]) -> Result<ClientMessage, CodecError> {
    let (kind, mut reader) = Reader::frame(bytes)?;
    let message = match kind {
        INPUT => {
            let input = Input {
                sequence: reader.u64()?,
                x: reader.f32()?,
                y: reader.f32()?,
            };
            validate_input(&input)?;
            ClientMessage::Input(input)
        }
        ACK => ClientMessage::Acknowledge(reader.u64()?),
        RESYNC => ClientMessage::Resync,
        _ => return Err(CodecError::Direction),
    };
    reader.finish()?;
    Ok(message)
}

/// Optional v1 frame. Only a transport that negotiated CAP_OWNED_INPUT may
/// admit it. No session identity, authority grant, or position is encoded.
pub fn encode_owned_input(command: OwnedInput) -> Result<Vec<u8>, CodecError> {
    validate_owned_input(&command)?;
    let mut bytes = header(OWNED_INPUT, OWNED_INPUT_FRAME_BYTES - HEADER);
    bytes.extend(command.entity.0.to_le_bytes());
    bytes.extend(command.generation.0.to_le_bytes());
    bytes.extend(command.input.sequence.to_le_bytes());
    bytes.extend(command.input.x.to_le_bytes());
    bytes.extend(command.input.y.to_le_bytes());
    Ok(bytes)
}

fn validate_owned_input(command: &OwnedInput) -> Result<(), CodecError> {
    if command.entity.0 == 0 || command.generation.0 == 0 {
        return Err(CodecError::InvalidValue);
    }
    validate_input(&command.input)
}

pub fn decode_owned_input(bytes: &[u8]) -> Result<OwnedInput, CodecError> {
    let (kind, mut reader) = Reader::frame(bytes)?;
    if kind != OWNED_INPUT {
        return Err(CodecError::Direction);
    }
    let command = OwnedInput {
        entity: EntityId(reader.u64()?),
        generation: OwnershipGeneration(reader.u64()?),
        input: Input {
            sequence: reader.u64()?,
            x: reader.f32()?,
            y: reader.f32()?,
        },
    };
    reader.finish()?;
    validate_owned_input(&command)?;
    Ok(command)
}

pub fn validate_lease_view(view: &LeaseView) -> Result<(), CodecError> {
    if view.entries.len() > MAX_VISIBLE {
        return Err(CodecError::Count);
    }
    if view
        .entries
        .windows(2)
        .any(|pair| pair[0].entity >= pair[1].entity)
    {
        return Err(CodecError::EntityOrder);
    }
    if view.entries.iter().any(|entry| {
        entry.entity.0 == 0
            || entry.generation.0 == 0
            || entry.expires_at_tick <= view.tick
            || entry.expires_at_tick - view.tick > flare_core::MAX_OWNERSHIP_TICKS
    }) {
        return Err(CodecError::InvalidValue);
    }
    Ok(())
}

pub fn encode_lease_view(view: &LeaseView) -> Result<Vec<u8>, CodecError> {
    validate_lease_view(view)?;
    let mut bytes = header(LEASE_VIEW, view.encoded_bytes() - HEADER);
    bytes.extend(view.tick.to_le_bytes());
    bytes.extend((view.entries.len() as u16).to_le_bytes());
    for entry in &view.entries {
        bytes.extend(entry.entity.0.to_le_bytes());
        bytes.extend(entry.generation.0.to_le_bytes());
        bytes.extend(entry.expires_at_tick.to_le_bytes());
        bytes.extend(entry.last_applied_input.to_le_bytes());
    }
    Ok(bytes)
}

pub fn decode_lease_view(bytes: &[u8]) -> Result<LeaseView, CodecError> {
    let (kind, mut reader) = Reader::frame(bytes)?;
    if kind != LEASE_VIEW {
        return Err(CodecError::Direction);
    }
    let tick = reader.u64()?;
    let count = usize::from(reader.u16()?);
    if count > MAX_VISIBLE {
        return Err(CodecError::Count);
    }
    if reader.0.len() != count * LEASE_VIEW_ENTRY_BYTES {
        return Err(CodecError::Length);
    }
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        entries.push(LeaseViewEntry {
            entity: EntityId(reader.u64()?),
            generation: OwnershipGeneration(reader.u64()?),
            expires_at_tick: reader.u64()?,
            last_applied_input: reader.u64()?,
        });
    }
    reader.finish()?;
    let view = LeaseView { tick, entries };
    validate_lease_view(&view)?;
    Ok(view)
}

pub fn validate_lease_pose_view(view: &LeasePoseView) -> Result<(), CodecError> {
    if view.entries.len() > MAX_VISIBLE {
        return Err(CodecError::Count);
    }
    if view.entries.windows(2).any(|p| p[0].entity >= p[1].entity) {
        return Err(CodecError::EntityOrder);
    }
    if view.entries.iter().any(|entry| {
        entry.entity.0 == 0
            || [entry.position.x, entry.position.y, entry.position.z]
                .iter()
                .any(|v| !v.is_finite() || v.abs() > WORLD_LIMIT)
    }) {
        return Err(CodecError::InvalidValue);
    }
    Ok(())
}

/// The two complete sidecars must contain exactly the same ordered membership
/// at exactly the same tick before an applied sequence can be paired to a pose.
pub fn validate_lease_pose_pair(
    leases: &LeaseView,
    poses: &LeasePoseView,
) -> Result<(), CodecError> {
    validate_lease_view(leases)?;
    validate_lease_pose_view(poses)?;
    if leases.tick != poses.tick
        || leases.entries.len() != poses.entries.len()
        || leases
            .entries
            .iter()
            .zip(&poses.entries)
            .any(|(lease, pose)| lease.entity != pose.entity)
    {
        return Err(CodecError::InvalidValue);
    }
    Ok(())
}

pub fn encode_lease_pose_view(view: &LeasePoseView) -> Result<Vec<u8>, CodecError> {
    validate_lease_pose_view(view)?;
    let mut bytes = header(LEASE_POSE_VIEW, view.encoded_bytes() - HEADER);
    bytes.extend(view.tick.to_le_bytes());
    bytes.extend((view.entries.len() as u16).to_le_bytes());
    for entry in &view.entries {
        bytes.extend(entry.entity.0.to_le_bytes());
        bytes.extend(entry.dimension.to_le_bytes());
        bytes.extend(entry.position.x.to_le_bytes());
        bytes.extend(entry.position.y.to_le_bytes());
        bytes.extend(entry.position.z.to_le_bytes());
    }
    Ok(bytes)
}

pub fn decode_lease_pose_view(bytes: &[u8]) -> Result<LeasePoseView, CodecError> {
    let (kind, mut reader) = Reader::frame(bytes)?;
    if kind != LEASE_POSE_VIEW {
        return Err(CodecError::Direction);
    }
    let tick = reader.u64()?;
    let count = usize::from(reader.u16()?);
    if count > MAX_VISIBLE {
        return Err(CodecError::Count);
    }
    if reader.0.len() != count * LEASE_POSE_ENTRY_BYTES {
        return Err(CodecError::Length);
    }
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        entries.push(LeasePoseEntry {
            entity: EntityId(reader.u64()?),
            dimension: reader.u32()?,
            position: Vec3::new(reader.f32()?, reader.f32()?, reader.f32()?),
        });
    }
    reader.finish()?;
    let view = LeasePoseView { tick, entries };
    validate_lease_pose_view(&view)?;
    Ok(view)
}

fn validate_snapshot(snapshot: &Snapshot) -> Result<(), CodecError> {
    if snapshot.upserts.len() > MAX_VISIBLE || snapshot.removes.len() > MAX_VISIBLE {
        return Err(CodecError::Count);
    }
    if snapshot
        .baseline
        .is_some_and(|baseline| baseline >= snapshot.tick)
        || (snapshot.baseline.is_none() && !snapshot.removes.is_empty())
    {
        return Err(CodecError::Baseline);
    }
    if snapshot
        .upserts
        .windows(2)
        .any(|pair| pair[0].id >= pair[1].id)
        || snapshot.removes.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return Err(CodecError::EntityOrder);
    }
    for entity in &snapshot.upserts {
        if entity.id.0 == 0
            || [entity.position.x, entity.position.y, entity.position.z]
                .iter()
                .any(|v| !v.is_finite() || v.abs() > WORLD_LIMIT)
        {
            return Err(CodecError::InvalidValue);
        }
        if snapshot.removes.binary_search(&entity.id).is_ok() {
            return Err(CodecError::EntityOrder);
        }
    }
    if snapshot.removes.iter().any(|id| id.0 == 0) {
        return Err(CodecError::InvalidValue);
    }
    Ok(())
}

fn kind_to_byte(kind: EntityKind) -> u8 {
    match kind {
        EntityKind::Player => 1,
        EntityKind::Vehicle => 2,
        EntityKind::Npc => 3,
        EntityKind::Object => 4,
    }
}

fn read_kind(reader: &mut Reader<'_>) -> Result<EntityKind, CodecError> {
    match reader.u8()? {
        1 => Ok(EntityKind::Player),
        2 => Ok(EntityKind::Vehicle),
        3 => Ok(EntityKind::Npc),
        4 => Ok(EntityKind::Object),
        _ => Err(CodecError::InvalidValue),
    }
}

pub fn encode_snapshot(snapshot: &Snapshot) -> Result<Vec<u8>, CodecError> {
    validate_snapshot(snapshot)?;
    let mut bytes = header(
        SNAPSHOT,
        SNAPSHOT_PREFIX
            + snapshot.upserts.len() * ENTITY_BYTES
            + snapshot.removes.len() * REMOVE_BYTES,
    );
    bytes.extend(snapshot.tick.to_le_bytes());
    bytes.push(u8::from(snapshot.baseline.is_some()));
    bytes.extend(snapshot.baseline.unwrap_or(0).to_le_bytes());
    bytes.extend(snapshot.last_input.to_le_bytes());
    bytes.extend((snapshot.upserts.len() as u16).to_le_bytes());
    bytes.extend((snapshot.removes.len() as u16).to_le_bytes());
    for entity in &snapshot.upserts {
        bytes.extend(entity.id.0.to_le_bytes());
        bytes.push(kind_to_byte(entity.kind));
        bytes.extend(entity.dimension.to_le_bytes());
        for value in [entity.position.x, entity.position.y, entity.position.z] {
            bytes.extend(value.to_le_bytes());
        }
    }
    for id in &snapshot.removes {
        bytes.extend(id.0.to_le_bytes());
    }
    Ok(bytes)
}

pub fn decode_snapshot(bytes: &[u8]) -> Result<Snapshot, CodecError> {
    let (kind, mut reader) = Reader::frame(bytes)?;
    if kind != SNAPSHOT {
        return Err(CodecError::Direction);
    }
    let tick = reader.u64()?;
    let has_baseline = reader.u8()?;
    let baseline_value = reader.u64()?;
    let baseline = match has_baseline {
        0 if baseline_value == 0 => None,
        1 => Some(baseline_value),
        _ => return Err(CodecError::Baseline),
    };
    let last_input = reader.u64()?;
    let upsert_count = usize::from(reader.u16()?);
    let remove_count = usize::from(reader.u16()?);
    if upsert_count > MAX_VISIBLE || remove_count > MAX_VISIBLE {
        return Err(CodecError::Count);
    }
    if reader.0.len() != upsert_count * ENTITY_BYTES + remove_count * REMOVE_BYTES {
        return Err(CodecError::Length);
    }
    let mut upserts = Vec::with_capacity(upsert_count);
    let mut removes = Vec::with_capacity(remove_count);
    for _ in 0..upsert_count {
        upserts.push(Entity {
            id: EntityId(reader.u64()?),
            kind: read_kind(&mut reader)?,
            dimension: reader.u32()?,
            position: Vec3::new(reader.f32()?, reader.f32()?, reader.f32()?),
        });
    }
    for _ in 0..remove_count {
        removes.push(EntityId(reader.u64()?));
    }
    reader.finish()?;
    let snapshot = Snapshot {
        tick,
        baseline,
        last_input,
        upserts,
        removes,
    };
    validate_snapshot(&snapshot)?;
    Ok(snapshot)
}
