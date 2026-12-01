//! Version/capability negotiation for original local fixtures, not authentication.
use super::VERSION;

const MAGIC: &[u8; 4] = b"FLNH";
const FORMAT: u8 = 1;
const OFFER: u8 = 1;
const ACCEPT: u8 = 2;
pub const OFFER_BYTES: usize = 20;
pub const ACCEPT_BYTES: usize = 16;

pub const CAP_CONFIRMED_BASELINES: u32 = 1 << 0;
pub const CAP_RESYNC: u32 = 1 << 1;
pub const CAP_SEQUENCED_INPUT: u32 = 1 << 2;
/// Optional generation-fenced synthetic vehicle/NPC movement input.
pub const CAP_OWNED_INPUT: u32 = 1 << 3;
/// Optional complete self-owned lease view paired with each snapshot.
pub const CAP_LEASE_VIEW: u32 = 1 << 4;
/// Committed positions paired with the lease sequence (requires bit 4).
pub const CAP_LEASE_POSE: u32 = 1 << 5;
pub const CORE_CAPABILITIES: u32 = CAP_CONFIRMED_BASELINES | CAP_RESYNC | CAP_SEQUENCED_INPUT;
// Only advertise implemented v1 semantics.
pub const SUPPORTED_CAPABILITIES: u32 =
    CORE_CAPABILITIES | CAP_OWNED_INPUT | CAP_LEASE_VIEW | CAP_LEASE_POSE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    pub minimum_version: u16,
    pub maximum_version: u16,
    pub required: u32,
    pub optional: u32,
}

impl Default for Offer {
    fn default() -> Self {
        Self {
            minimum_version: VERSION,
            maximum_version: VERSION,
            required: CORE_CAPABILITIES,
            optional: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Accepted {
    pub version: u16,
    pub capabilities: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NegotiationError {
    Length,
    Header,
    InvalidOffer,
    NoCommonVersion,
    UnsupportedRequiredCapability,
    MissingCoreCapability,
    InvalidAccept,
}

fn validate_offer(offer: Offer) -> Result<(), NegotiationError> {
    if offer.minimum_version == 0
        || offer.minimum_version > offer.maximum_version
        || offer.required & offer.optional != 0
    {
        return Err(NegotiationError::InvalidOffer);
    }
    Ok(())
}

/// Only v1 is implemented. Unknown optional bits are ignored; mandatory bits fail closed.
pub fn negotiate(offer: Offer) -> Result<Accepted, NegotiationError> {
    validate_offer(offer)?;
    if !(offer.minimum_version..=offer.maximum_version).contains(&VERSION) {
        return Err(NegotiationError::NoCommonVersion);
    }
    if offer.required & !SUPPORTED_CAPABILITIES != 0 {
        return Err(NegotiationError::UnsupportedRequiredCapability);
    }
    let mut capabilities = (offer.required | offer.optional) & SUPPORTED_CAPABILITIES;
    if capabilities & CAP_LEASE_VIEW == 0 {
        if offer.required & CAP_LEASE_POSE != 0 {
            return Err(NegotiationError::MissingCoreCapability);
        }
        capabilities &= !CAP_LEASE_POSE;
    }
    if capabilities & CORE_CAPABILITIES != CORE_CAPABILITIES {
        return Err(NegotiationError::MissingCoreCapability);
    }
    Ok(Accepted {
        version: VERSION,
        capabilities,
    })
}

fn header(kind: u8, bytes: &mut [u8]) {
    bytes[..4].copy_from_slice(MAGIC);
    bytes[4] = FORMAT;
    bytes[5] = kind;
}

fn validate_header(bytes: &[u8], kind: u8, length: usize) -> Result<(), NegotiationError> {
    if bytes.len() != length {
        return Err(NegotiationError::Length);
    }
    if &bytes[..4] != MAGIC || bytes[4] != FORMAT || bytes[5] != kind || bytes[6..8] != [0, 0] {
        return Err(NegotiationError::Header);
    }
    Ok(())
}

pub fn encode_offer(offer: Offer) -> Result<[u8; OFFER_BYTES], NegotiationError> {
    validate_offer(offer)?;
    let mut bytes = [0; OFFER_BYTES];
    header(OFFER, &mut bytes);
    bytes[8..10].copy_from_slice(&offer.minimum_version.to_le_bytes());
    bytes[10..12].copy_from_slice(&offer.maximum_version.to_le_bytes());
    bytes[12..16].copy_from_slice(&offer.required.to_le_bytes());
    bytes[16..20].copy_from_slice(&offer.optional.to_le_bytes());
    Ok(bytes)
}

pub fn decode_offer(bytes: &[u8]) -> Result<Offer, NegotiationError> {
    validate_header(bytes, OFFER, OFFER_BYTES)?;
    let offer = Offer {
        minimum_version: u16::from_le_bytes(bytes[8..10].try_into().unwrap()),
        maximum_version: u16::from_le_bytes(bytes[10..12].try_into().unwrap()),
        required: u32::from_le_bytes(bytes[12..16].try_into().unwrap()),
        optional: u32::from_le_bytes(bytes[16..20].try_into().unwrap()),
    };
    validate_offer(offer)?;
    Ok(offer)
}

pub fn encode_accept(accepted: Accepted) -> Result<[u8; ACCEPT_BYTES], NegotiationError> {
    if accepted.version != VERSION
        || accepted.capabilities & CORE_CAPABILITIES != CORE_CAPABILITIES
        || accepted.capabilities & !SUPPORTED_CAPABILITIES != 0
        || (accepted.capabilities & CAP_LEASE_POSE != 0
            && accepted.capabilities & CAP_LEASE_VIEW == 0)
    {
        return Err(NegotiationError::InvalidAccept);
    }
    let mut bytes = [0; ACCEPT_BYTES];
    header(ACCEPT, &mut bytes);
    bytes[8..10].copy_from_slice(&accepted.version.to_le_bytes());
    bytes[12..16].copy_from_slice(&accepted.capabilities.to_le_bytes());
    Ok(bytes)
}

pub fn decode_accept(offer: Offer, bytes: &[u8]) -> Result<Accepted, NegotiationError> {
    validate_header(bytes, ACCEPT, ACCEPT_BYTES)?;
    if bytes[10..12] != [0, 0] {
        return Err(NegotiationError::Header);
    }
    let accepted = Accepted {
        version: u16::from_le_bytes(bytes[8..10].try_into().unwrap()),
        capabilities: u32::from_le_bytes(bytes[12..16].try_into().unwrap()),
    };
    let supported = negotiate(offer)?;
    let required = offer.required | CORE_CAPABILITIES;
    // A compatible older peer may decline optional capabilities. It may
    // neither omit required/core capabilities nor introduce unoffered bits.
    if accepted.version != supported.version
        || accepted.capabilities & required != required
        || accepted.capabilities & !supported.capabilities != 0
        || (accepted.capabilities & CAP_LEASE_POSE != 0
            && accepted.capabilities & CAP_LEASE_VIEW == 0)
    {
        return Err(NegotiationError::InvalidAccept);
    }
    Ok(accepted)
}
