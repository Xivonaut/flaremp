# FLAREMP prototype protocol v1

All multibyte integers use little-endian byte order. Floats use IEEE 754 binary32
bits in little-endian byte order. Coordinates and input directions must be finite.
Every entity ID is a nonzero `u64`; IDs belong to one server-process lifetime.

## Framing

Each frame is `payload_length:u32` followed by precisely `payload_length` bytes.
`MAX_FRAME_LEN = 16_384` limits **payload bytes**, excluding the 4-byte prefix.
The encoded frame therefore occupies at most 16,388 bytes. The reader must check
the declared length before allocating, and must bound partially received frames
with a timeout. A zero-length payload is malformed. Decoders take a complete
payload without its prefix and reject trailing bytes.

The codec does not read sockets. The transport owns partial reads/writes,
connection binding, deadlines, queue limits and disconnect cleanup. This v1 codec
does not provide encryption or authenticated identity.

## Client payloads

| Tag | Message | Fields following the tag |
|---|---|---|
| `0x01` | Hello | `protocol_version:u16` |
| `0x02` | Input | `seq:u64`, `direction:Vec3` |
| `0x03` | Disconnect | None |

`Vec3` consists of `x:f32`, `y:f32`, `z:f32`. The codec rejects NaN/infinity;
the authoritative core validates sequence ordering and the direction's magnitude.
Protocol negotiation and legal message order belong to the connection state
machine. A different version is decoded normally so the server can send an
explicit version-mismatch rejection.

## Server payloads

| Tag | Message | Fields following the tag |
|---|---|---|
| `0x81` | Welcome | `protocol_version:u16`, `entity:u64`, `tick_hz:u32` |
| `0x82` | Snapshot | Fields below |
| `0x83` | Rejected | `code:u8` |

Snapshot fields, in order:

1. `tick:u64`
2. `self_entity:u64`
3. `last_processed_input:u64`
4. `entity_count:u16` followed by that many entity records
5. `entered_count:u16` followed by that many nonzero entity IDs
6. `left_count:u16` followed by that many nonzero entity IDs

An entity record contains `id:u64`, `position:Vec3`, `dimension:u32` (24 bytes).
Each array independently contains at most 128 items. Counts and available bytes
are checked before allocating each vector. The full `entities` array is the
current visible state; `entered` and `left` are visibility notifications, not
delta baselines. Receivers should rebuild visible state from each full snapshot.

| Rejection code | Meaning |
|---|---|
| `1` | Version mismatch |
| `2` | Malformed message |
| `3` | Capacity reached |
| `4` | Message invalid in the connection's current state |
| `5` | Invalid gameplay input |

Unknown tags, unknown rejection codes, zero entity IDs, nonfinite vectors,
oversized arrays, oversized payloads, truncation and trailing bytes are errors.
Semantic checks (authority, scope, duplicate entities, tick/sequence validity)
remain the server/client state machine's responsibility.

## Scope and future compatibility

This is a small local development protocol using full snapshots. It does not
implement production UDP delivery classes, compression, acknowledged baselines,
world epochs, reconnect credentials, or protection against hostile peers.
Those require a new documented protocol revision and explicit capability
negotiation. Do not silently change v1 field order, widths or tag assignments.
