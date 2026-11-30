# Original fixture frame schema v1

The `flare-protocol` crate defines a dependency-free, versioned binary representation for original synthetic worlds. These frames pass through in-process channels and an explicit finite owned-process pipe fixture using the unchanged v1 record representation. No GTA game packets, game binaries, private interfaces or production transport are involved. This is a development schema; a production transport must supply authenticated encrypted sessions, reliable control delivery, connection limits and independently verified network semantics. Do not implement custom cryptography.

All integers and IEEE-754 `f32` values use little-endian order. A complete frame is at most 16,933 bytes. The v1 message decoder rejects mismatched version, length, direction and reserved flags before returning a typed message. A separate ordered-record assembler (below) can provide that complete slice without changing the v1 payload.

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
| Client → host | 5 | Optional owned input: `u64` entity ID, `u64` ownership generation, `u64` input sequence, `f32` X, `f32` Y; total 40 bytes. Only after capability bit 3 is selected. |

Core client commands carry no account, entity, connection or target session ID. The optional owned-input frame carries a nominated entity and generation, never a session/owner identity, position, grant or revocation. The trusted local endpoint binds commands to its own session before submitting them to the world writer. Input sequence and owned entity/generation must be nonzero; axes must be finite and within [-1, 1]. Freshness and authoritative movement are still checked by the world. ACKs must reference actual retained snapshots; resync clears the replica baseline. Local pre-generation output skips have no ACKable tick and do not invalidate already enqueued frames; baseline expiry and mandatory byte limits still apply to the next snapshot. This is not a guarantee for a lossy transport.

## Snapshot payload

The fixed 29-byte prefix contains `u64` tick, `u8` baseline-present flag (0 or 1), `u64` baseline tick (zero when absent), `u64` last applied input sequence, `u16` upsert count and `u16` removal count. An established baseline must be strictly older than the snapshot tick; full snapshots have no removals.

Each upsert is 25 bytes: `u64` entity ID, `u8` entity kind (1 player, 2 vehicle, 3 NPC, 4 object), `u32` dimension, three `f32` position values. Each removal is an 8-byte entity ID. Each list is at most 512 entries (shared with the streaming cap), sorted by strictly increasing, nonzero identity; the lists cannot overlap. Positions are finite and bounded by the world coordinate limit. Count and exact remaining length are checked before allocating list storage.

The receiving replica additionally rejects a delta whose reconstructed view would exceed 512 entities; it keeps the previous valid view and history unchanged. Schema compatibility is intentionally exact v1 only. An unsupported version fails closed. Codec work runs outside the simulation writer; typed messages enter the same bounded mailbox. Tests cover full/delta round trips, sizes, canonical order, supported version, numeric validity, view capacity, and two independently bound local clients. Existing synthetic profiles record v1 payload bytes, excluding record, transport and encryption overhead.

### Local presentation-only full-view interchange

`sdk/fixture/entity-view-frame.ts` implements a bounded Node-side adapter for the original v1 **full** snapshot representation. The native client now has an explicit read-only accepted-view exporter in source (`flare_client::asset_view_export::export_full_view`), using the existing protocol encoder and inspector validation. It reconstructs canonical full bytes from the latest accepted view, not the latest received delta, and sets last applied input metadata to zero. The Node adapter accepts exactly one complete record of 62–12,837 bytes (1–512 upserts), not an ordered-record stream, delta, unknown version/direction, nonzero reserved byte, baseline or removal list. Counts and exact length precede list allocation; IDs must be strictly increasing nonzero uint64, and kinds/coordinates valid. The caller supplies the trusted local connection epoch separately as BigInt; it is not inferred from payload data. The last applied input field is ignored for presentation. `syncLocalFullView` then applies the existing exact epoch, strictly increasing tick, own-player and complete same-dimension checks before any resource membership changes. Full records are independent and do not carry ACK/resync authority.

The original [shared golden hex fixture](../sdk/fixture/testdata/entity-view-v1.hex) specifies a two-entity record containing an exact large tick, maximum uint64 entity ID and signed float coordinates. The Node encoder/decoder and a Rust protocol regression test both reference the same bytes. The Node and Rust suites and fresh native cross-language integration passed locally on Linux x86_64 on 2026-11-28; Windows and CI verification remain pending. The Node encoder is for original synthetic test generation only. No new wire format, network listener, game packets, transport decode, live IPC or game integration is claimed.

The optional local `offerLocalFullView` path passes the decoded complete record through the same view validation into a one-pending-view mailbox. Strictly newer valid full views coalesce; deltas remain rejected and no partial record, baseline, ACK, network queue or external command is introduced. The caller explicitly applies the latest view before scheduling resource work.

`sdk/fixture/entity-view-record.ts` optionally assembles this exact local full-view subset from segmented ordered bytes using the existing four-byte little-endian length prefix. Before allocating, require `37 + 25*n` payload bytes for 1≤n≤512 (62–12,837 bytes); a maximum complete record is 12,841 bytes including the prefix. A single ingress instance owns at most a four-byte partial prefix and one allocated payload. Each `push(chunk)` consumes at most one complete record and returns the consumed count plus `queued`/`replaced` or null; unread coalesced tails stay caller-owned. No loop, socket, pipe listener or queue inside the ingress. Completed frames undergo all full-record and owner validation before staging, never direct projection. Malformed length/content, stale/foreign/inconsistent view or truncated EOF terminates that ingress and clears its partial buffer without changing the separately retained last valid owner/pending view. Clean EOF is also terminal. Explicit `close()` discards any partial data without closing the owner. The caller controls scheduling, boundary lifecycle and fresh epoch/owner on reconnect.

The native `AssetViewBatch` source reuses the server record encoder for at most four validated reconstructed full views, enforcing increasing ticks and an exact logical byte cap of 51,364 (four maximum records). The fixed `--asset-view-stream` fixture mode captures the four existing accepted ticks in memory and writes all records only after simulation work, with no new blocking I/O in that work. Expected output for the two-entity fixture is four 91-byte records (364 bytes), with the final payload identical to `--asset-view`. Strict cross-language acceptance checks both outputs, then segmented/coalesced consumption and verified resource readiness. Fresh native Linux execution passed on 2026-11-28, as did the identical four-record harness with original Node fixture data; Windows/CI remains pending. This is a finite native batch source, not a continuous producer, live pipe service or network transport.

The optional Node asynchronous local reader in `sdk/fixture/entity-view-stream.ts` owns one trusted fresh binary `Readable` for a finite read session and pulls bounded chunks through ingress, retaining no record transcript. Record, cumulative-byte, chunk-count, per-chunk and deadline limits plus local cancellation are enforced; invalid input/dropped source/truncated EOF terminates the reader without applying views. Prior accepted owner state stays available for explicit apply or close. This is original local fixture plumbing only; no socket, authentication, new external message or continuous native process coupling.

The strict native acceptance test now supervises the finite child stdout while reading; a separate test-only fixed 364-byte capture supports canonical record/tick and raw final-payload equality checks. Complete valid EOF alone is insufficient: stderr must be empty and the child must close successfully within the deadline. Failure terminates the owned child; no new protocol messages, production launcher or continuous transport are introduced.

## Local ordered records and compatibility negotiation

The optional local ordered-record layer prepends a little-endian u32 payload byte count (four bytes) to each record. The receiver selects the record kind from its trusted negotiated state, not the prefix. Negotiation permits 16 or 20 bytes, core client frames permit exactly 8, 16 or 24, `ClientWithOwnership` additionally permits 40, and server frames permit 37 through 16,933. Validate the declared size before allocating; preserve at most one partial bounded record. One call returns consumed byte count and at most one complete payload. Extra coalesced bytes remain with the caller. On malformed length or partial EOF the decoder becomes terminal; do not reuse it across connections. Semantic validation is still performed by the appropriate payload codec.

Negotiation is a separate fixed compatibility envelope, not an extension of the v1 message header:

| Field | Offer (20 bytes) | Accept (16 bytes) |
|---|---|---|
| Magic | `FLNH` (4) | `FLNH` (4) |
| Format / kind / reserved | u8 1 / u8 1 / u16 0 | u8 1 / u8 2 / u16 0 |
| Versions | u16 minimum, u16 maximum | u16 selected, u16 reserved 0 |
| Capability bits | u32 required, u32 optional | u32 selected |

Version lower bound must be nonzero and at most upper bound. Required and optional masks must not overlap. Implemented bits are confirmed baselines (bit 0), resync (bit 1), sequenced inputs (bit 2); all three are necessary for current v1 semantics. Generation-fenced owned input (bit 3) is optional for the extended framed local endpoint. Reject unknown required bits, missing core bits and a range excluding v1; ignore unknown optional bits. An answer must include every required/core bit and no unoffered or unsupported bit; a compatible peer may decline optional capabilities. The original finite native player-only pipe contract explicitly declines optional owned input and rejects a mandatory request, including at trusted resume. No identity, credentials, reconnect token, transport claims or game metadata is included.

The trusted local adapter validates a complete offer before creating an endpoint, then uses the record assembler and existing v1 codec. If the client command mailbox is full, retain exactly one complete bounded payload. Calls while pending attempt only it and return consumed=0; the caller must keep unread bytes and yield on backpressure. On success with consumed=0, call again with the unread input. EOF discards pending payload and closes the endpoint; a partial record is an error. Decoder/endpoint state is new for every admission or trusted local resume. No network listener, authentication, network reconnect protocol, delivery guarantees over actual sockets, MTU/fragmentation or rate/time limits are implemented. See [transport plan](transport.md).

### Optional generation-fenced owned input (ADR-142)

The core `encode_client`/`decode_client` and unnegotiated local `try_submit_frame` remain unchanged and do not accept type 5. The separate `encode_owned_input`/`decode_owned_input` codec is structural only; the negotiated `FramedLocalClient` admits type 5 into the existing typed `LocalClient::try_submit_owned` mailbox. A core-only endpoint rejects the 40-byte declared payload before allocation; the extended endpoint retains and retries at most one complete 40-byte payload under backpressure. The writer validates the current lease, bound session, generation, expiry, dimension/proximity, sequence and axes at consumption, even if a record arrived before a generation change or was buffered. No client command can grant or renew a lease. Admission/resume chooses the capability anew; prior endpoints and pending data cannot survive reconnect. Snapshots and their byte budgets are unchanged; server-to-client lease metadata delivery, client dynamic ownership prediction and encrypted transport are still pending.
