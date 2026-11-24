# Original fixture frame schema v1

The `flare-protocol` crate defines a dependency-free, versioned binary representation for original synthetic worlds. These frames are passed through in-process channels only. No GTA game packets, game binaries, private interfaces or production transport are involved. This is a development schema; a production transport must still supply authenticated encrypted sessions, reliable control delivery, bounded message assembly, version negotiation and connection limits. Do not implement custom cryptography.

All integers and IEEE-754 `f32` values use little-endian order. A complete frame is at most 16,933 bytes. Every decoder rejects mismatched version, length, direction and reserved flags before returning a typed message. A caller supplies an already-complete bounded slice; this crate is not a streaming network parser.

## Frame header (8 bytes)

| Field | Encoding |
|---|---|
| Magic | `FLMP` (4 ASCII bytes) |
| Version | `u16`, currently 1 |
| Message type | `u8`, see below |
| Reserved | `u8`, must be zero |

| Direction | Type | Payload |
|---|---:|---|
| Client → host | 1 | `u64` input sequence, `f32` X, `f32` Y; total 24 bytes with header |
| Client → host | 2 | `u64` acknowledged tick; total 16 bytes |
| Client → host | 3 | Resync request, empty payload; total 8 bytes |
| Host → client | 4 | Snapshot prefix and bounded entity lists (below) |

No client command carries an account, entity, connection or target session ID. The trusted local endpoint binds it to its own session before submitting it to the world writer. Input sequence must be nonzero; axes must be finite and within [-1, 1]. Freshness and authoritative movement are still checked by the world. ACKs must reference actual retained snapshots; resync clears the replica baseline.

## Snapshot payload

The fixed 29-byte prefix contains `u64` tick, `u8` baseline-present flag (0 or 1), `u64` baseline tick (zero when absent), `u64` last applied input sequence, `u16` upsert count and `u16` removal count. An established baseline must be strictly older than the snapshot tick; full snapshots have no removals.

Each upsert is 25 bytes: `u64` entity ID, `u8` entity kind (1 player, 2 vehicle, 3 NPC, 4 object), `u32` dimension, three `f32` position values. Each removal is an 8-byte entity ID. Each list is at most 512 entries (shared with the streaming cap), sorted by strictly increasing, nonzero identity; the lists cannot overlap. Positions are finite and bounded by the world coordinate limit. Count and exact remaining length are checked before allocating list storage.

The receiving replica additionally rejects a delta whose reconstructed view would exceed 512 entities; it keeps the previous valid view and history unchanged. Schema compatibility is intentionally exact v1 only. An unsupported version fails closed. Explicit negotiation, feature flags, delivery semantics, reconnect authentication, MTU/fragmentation and an actual vetted transport are not implemented. Codec work runs outside the simulation writer; typed messages enter the same bounded mailbox. Tests cover full/delta round trips, sizes, canonical order, supported version, numeric validity, view capacity, and two independently bound local clients. The synthetic profile records actual encoded bytes, excluding transport and encryption overhead.
