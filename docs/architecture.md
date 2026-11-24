# Architecture — FLAREMP

FLAREMP is exclusively aimed at a future authorized GTA VI multiplayer integration. The original simulator is the development fixture, not another supported game. Keep any future authorized adapter isolated from the server's source, wire format and gameplay semantics.

## Dependency direction

```mermaid
flowchart TD
  Core[flare-core: authoritative world]
  Sync[flare-sync: interest and replication] --> Core
  Protocol[flare-protocol: bounded fixture frames] --> Sync
  Protocol --> Core
  Sim[flare-sim: synthetic clients] --> Sync
  Sim --> Core
  Net[flare-net: planned transport] --> Sync
  Net --> Server[flare-server: local host runtime]
  Server --> Core
  Server --> Sync
  Server --> Protocol
  SDK[flare-sdk: planned script contract] --> Server
```

## ADR-001 — Single-writer simulation

**Problem:** Concurrent world writes make state ordering, testing and ownership migration difficult. **Alternatives:** shared locks, actors per entity, single simulation writer per world. **Decision:** one owner of the world, fixed steps at 30 Hz, validated commands applied at the next step. I/O tasks communicate through bounded queues. **Consequences:** parallelize read-only replication and I/O only after measuring; no database calls in a tick. **Acceptance:** identical input streams produce identical states; stale, NaN and out-of-range inputs do not move players, and diagonal motion respects speed limits.

## ADR-002 — Player lifecycle and world identities

**Problem:** a network connection can end without ending an account or character. **Alternatives:** one player ID or distinct typed identities. **Decision:** AccountId, ConnectionId, SessionId, CharacterId and EntityId are distinct types and duplicate active login is rejected; entity IDs are non-reused within a world process. Future entity ID reuse requires generations. The current simulator supports join/active/leave; the complete state machine will add authentication, negotiation, world loading, spawn, reconnect grace and cleanup. **Acceptance:** simultaneous account, connection or character reuse rejected; reconnect and dimension transitions tested before enabling network play.

## ADR-003 — Spatial streaming and acknowledged deltas

**Problem:** all-to-all replication scales poorly and packet loss can corrupt a client state. **Alternatives:** unrestricted snapshots, per-client distance scans, spatial partitions. **Decision:** dimension-separated 2D grid with 3D distance filtering. Enter at 180 m; retain until 210 m; cap at 512 entities, prioritize the controlling entity then distance and stable ID. Initial full snapshot, subsequent deltas reference only a client-acknowledged snapshot. History is bounded. On missing baseline request a full snapshot and reset replica; a network resync control message is a pending milestone. **Consequences:** rebuild the grid once per tick initially, measure before introducing incremental indexing; adaptive scheduling, byte budgets, fair aging and dormancy are next-stage changes. **Acceptance:** test dimension isolation, hysteresis, despawn, dropped and reordered updates, duplicate ACKs and baseline recovery.

## ADR-004 — Gameplay and simulation ownership

**Problem:** vehicles and NPCs may require engine physics while sensitive gameplay needs trustworthy state. **Alternatives:** client authority or server authority with delegated simulation. **Decision:** server owns entity creation, identity, dimensions and persistent data. Future delegated vehicle/NPC simulation uses one server-issued ownership lease and monotonically increasing generation, with bounded validity and validated state; client prediction is presentation only. **Acceptance:** stale ownership generations never apply, disconnect triggers reassignment, no duplicate authoritative owners. No live-game integration is implemented.

## ADR-005 — Protocol and infrastructure boundaries

**Problem:** reliable lifecycle and transactions differ from transient movement snapshots. **Alternatives:** one reliable stream, UDP with custom reliability, established authenticated datagram transport. **Decision:** evaluate GameNetworkingSockets and FlatBuffers against a local original test client; separate reliable controls from sequenced transient data and HTTPS resources. Require version negotiation, authenticated encrypted transport, length bounds, timeouts and backpressure before an external network listener. Use Rust dedicated server; management services later use Symfony, PostgreSQL and Redis. The server stays autonomous when management is unavailable. **Acceptance:** two independent test clients establish a secure session, exchange inputs/snapshots and demonstrate recovery at simulated loss and jitter.

## ADR-006 — Resource and gamemode deployment

**Problem:** server operators need interchangeable game logic without changing core infrastructure. **Alternatives:** compile into the server, unrestricted scripts, manifest-driven resource runtime. **Decision:** one selected gamemode in server configuration; declarative manifest, versioned SDK and dependencies, scoped permissions; resource supervisor with isolation and execution budgets. First official gamemode: `reallife`, after infrastructure and SDK acceptance. No untrusted code runs directly inside the world writer. **Acceptance:** unknown/invalid resource fails startup clearly; valid resources load in dependency order, isolate failures and support graceful shutdown; replacing gamemode requires only config and resource changes.

## ADR-007 — Fixed-rate host and bounded local mailboxes

**Problem:** a slow consumer or overloaded scheduler must not block authoritative simulation. **Alternatives:** blocking channels, a single shared command queue, per-session bounded mailboxes. **Decision:** the `flare-server` host owns the world and replicas. Trusted synthetic admission assigns one private session capability; commands carry no target identity. Each peer has 32 command slots, at most eight commands processed per tick, and two outbound snapshot slots. Try-send/try-receive never wait. Inputs share the existing world validation and only the latest accepted input applies in a tick. When an outbound snapshot cannot be queued, discard replica baseline history and emit a full snapshot when capacity returns; undelivered snapshots cannot subsequently become baselines. Disconnect removes the session and entity. A monotonic schedule distributes fractional nanoseconds so 30 intervals equal one second. An overrun reanchors the next deadline a full period after completion, avoiding catch-up bursts at the cost of slower simulated time while overloaded. Sleep happens outside simulation. A caller-owned atomic stop flag is sampled between ticks; finite CLI runs shut down deterministically. Shutdown closes local channels and releases all admitted sessions. **Acceptance:** deterministic scheduler tests, two-client replication, bounded/fair command processing, slow-consumer full recovery, duplicate admission and idempotent shutdown pass. **Limitations:** in-process original fixtures only; no external listener, authentication, OS signal wiring, persistence or realistic network-loss measurement. Production admission, reliable control delivery and operating-system shutdown integration remain subsequent milestones.

## ADR-008 — Original versioned fixture frames

**Problem:** typed in-process objects cannot validate message sizes or measure encoded bandwidth. **Alternatives:** platform-native memory layout, an explicit bounded binary schema, generated production schemas. **Decision:** a small dependency-free original fixture codec with exact version 1, direction-specific types, canonical entity order, finite numeric checks, strict lengths and bounded allocations. The same local endpoint decodes commands and encodes snapshots outside the simulation writer; no socket or authentication is added. Reuse the streaming cap as the maximum list count. **Acceptance:** round-trip full and delta snapshots, input/ACK/resync, limits and invalid values; two local frame clients converge on the authoritative position; record encoded byte counts in the host profile. **Consequences:** actual message assembly, negotiated versions, reliable/unreliable channels, authenticated encrypted transport and wire overhead remain separate future work. See [fixture schema](protocol.md).

## ADR-009 — Deterministic virtual delivery fixture

**Problem:** perfect in-process delivery cannot establish replica recovery after loss and reordering or quantify state freshness. **Alternatives:** external network manipulation, wall-clock timing, deterministic in-memory virtual time. **Decision:** each local fixture endpoint has a private upstream and downstream queue with at most 64 pending original frames. Delivery times are ordered deterministically, with a periodic 5% loss pattern, 0–250 ms scheduled delay, duplicates and variable order in both directions. Poll at the 30 Hz simulation boundary; no external network addresses or sockets. Submit decoded messages only to their bound local host endpoint. Count accepted, stale and baseline-missing snapshots, rate-limit local resync requests, and measure both applied-snapshot age and latest-view age on each virtual tick, recording absent views separately. **Acceptance:** repeated small fixture runs produce identical reports; 128-client distributed and clustered original worlds recover every current relevant entity after a settling period without queue overflow. **Limitations:** synthetic periodic link behavior is not random or burst-loss coverage, a secure transport, measured network RTT or a real-time soak. Explicit baseline-expiry and resync tests remain separate; stronger blackout, reconnect and varied-profile tests are subsequent work.

## ADR-010 — Adaptive delta scheduling and bounded recovery keyframes

**Problem:** densely grouped movement produces more change traffic than many clients need at full frequency, but dropping arbitrary updates from a delta against an older acknowledged baseline can regress a newer view. **Alternatives:** truncate serialized bytes, independent per-entity versions, staged materialized snapshots. **Decision:** the optional `ReplicationPolicy` uses an exact encoded steady-state delta-frame byte budget (default policy 1,024 bytes); static unchanged state is dormant. Near player/vehicle changes are eligible every tick, mid-range every two ticks, far changes every four; NPCs are at least two and objects at least four ticks apart. The controlled entity and removals are mandatory. Sort eligible changes by greatest time since selection, then distance and identity. Preserve the latest emitted state for all deferred changes, even with delayed ACKs. The retained snapshot is exactly the state the receiver can reconstruct. A mandatory delta that cannot fit, baseline expiry or explicit resync emits a full current keyframe, which is independently capped at 12,837 encoded bytes. That exception is visible in metrics and does not claim a total per-second or transport budget. Use linear ordered map diffs and bounded per-replica selection metadata; no unbounded queues. **Acceptance:** exact byte costs match the codec, delayed ACKs do not roll back staged updates, near/far cadence and fair selection work, stale visibility is cleared through mandatory removal or keyframe, and local virtual impairment converges. **Consequences:** the policy is opt-in through the local host/profile; eager remains default until the dense P99 target is repeatably met. Dynamic congestion estimation, token buckets including keyframes and wire overhead, transport-level coalescing, and production fairness under sustained overload remain pending.

## Performance targets (not measured)

128 players/world; 10,000 entities/world; 30 Hz; tick processing P99 < 25 ms; 1,000 simulated clients across test deployments; 5% packet loss and 250 ms latency; 72-hour soak. Benchmark crowded and distributed populations and report bandwidth, memory, CPU and tick distribution.

### Replication baseline recovery and load profile

Replica state is bound to its world session, and only one snapshot is emitted per tick. Keep at most 32 sent/client history entries. Do not reference an acknowledged baseline 32 ticks old or older: emit a complete current view instead, so missing ACKs cannot permanently stall a receiver. `ApplyStatus` distinguishes a stale snapshot from a missing baseline. `request_resync` clears the server replica history without changing session identity or allowing a duplicate tick. The future reliable control channel must authenticate and rate-limit resync requests. The server uses partial selection for the best 512 entities rather than sorting the entire candidate set; tie-breaking remains deterministic by entity identity. This reduces sorting work but still scans the relevant cells; profile before claiming any speedup.

The spatial index borrows the immutable world for the replication phase, preventing world mutation while replication reads are in progress. Candidate scans use entity references rather than repeated tree lookups, and only entities in the hysteresis band require a visibility-set membership check. The `load_profile` example constructs 128 players and 10,000 entities and records per-tick P50/P95/P99/max time and snapshot event counts for distributed and dense layouts. It measures local computation, including immediate acknowledgements, without encoding, network transfer or rendering. See [performance evidence](performance.md) for measured local results. Separately implement encoded bandwidth, latency, jitter/loss and soak testing. The CI smoke run does five ticks and has no hardware-specific performance threshold.
