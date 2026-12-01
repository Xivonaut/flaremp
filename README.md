# FLAREMP

Dedicated multiplayer infrastructure for a future, authorized GTA VI integration. Until a supported integration path exists, all development and verification use an original synthetic test world. No Rockstar code, assets, binaries, internal protocols or protection bypasses are required or part of this project.

## Initial milestone

The Rust core implements an authoritative 30 Hz simulation, independent connection/session/character/entity identities, bounded movement inputs, dimensions, spatial streaming with hysteresis, and acknowledged-baseline replication. The simulator exercises the same world and replication code with independent clients.

```sh
cargo test --workspace
cargo run -p flare-sim
```

Run the single-writer, paced local host for a finite 30-tick smoke test:

```sh
cargo run --locked -p flare-server -- --ticks 30
cargo run --locked -p flare-client --bin flare-client-fixture
```

The host has independent in-process synthetic client channels, per-session work budgets and snapshot backpressure, a 30 Hz monotonic clock, and a controlled stop API. It does not open network sockets or accept game clients. The [local client fixture](docs/client-presentation.md) demonstrates prediction, authoritative reconciliation, bounded display-only correction smoothing and remote interpolation without a real game or external network. Linux is the primary server target; Windows is the primary future client target and is included in the portable fixture CI matrix.

Profile the bounded asynchronous remote entity placeholder lifecycle (no asset I/O or renderer):

```sh
cargo run --locked --release -p flare-sim --example entity_stream_profile -- 60 100
```

Original dynamic vehicle/NPC fixtures support server-issued, generation-fenced movement leases with controlled handover, expiry, disconnect recovery and validated local inputs. The optional local framed v1 capability `CAP_OWNED_INPUT` carries a bounded 40-byte generation-fenced movement command into the same server validator; core frame/snapshot bytes remain unchanged and the finite player-only pipe fixture declines that capability. No lease-grant command, real game physics or external ownership transport is present. See [protocol](docs/protocol.md#optional-generation-fenced-owned-input-adr-142).

The separate optional `CAP_LEASE_VIEW` pairs a complete bounded self-owned visible lease list with each original snapshot (no owner/session identity). Both payloads share one output slot and aggregate admission budget. The client can observe the matched metadata through `LeaseViewState`; a newer accepted view without matched metadata exposes no stale list. Adaptive entity positions may still lag the authoritative sequence. Optional `CAP_LEASE_POSE` adds the corresponding committed poses in the same slot without altering the adaptive snapshot. `OwnedPredictor` uses that aligned pair for one synthetic vehicle/NPC track, sequence replay and generation/expiry fencing. External transport, real game integration and rendering remain pending. See [paired lease protocol](docs/protocol.md#optional-paired-authoritative-lease-metadata-adr-143) and [committed poses](docs/protocol.md#optional-committed-lease-poses-adr-144).

The local host also supports opt-in reconnect grace (up to 300 simulation ticks) through `Host::with_reconnect_grace`. During a trusted local disconnect the player remains stationary and retains identity and committed state until expiry. Resume binds a new endpoint with a complete snapshot and fresh client presentation; queued movement and ownership from the previous endpoint are discarded. This is not network authentication, automatic network reconnect or live server migration.

The local transport precursor adds v1 capability negotiation and bounded ordered-record assembly, including split and coalesced records and one pending command under mailbox pressure. A finite independent native server/client process fixture now exercises the same v1 records over supervised owned binary pipes. See the [transport design and dependency gate](docs/transport.md); no encrypted network listener exists.

After `cargo build --locked --release --workspace`, run `FLARE_SERVER_FIXTURE_BIN=target/release/flare-server FLARE_CLIENT_FIXTURE_BIN=target/release/flare-client-fixture node examples/transport-fixture/pipe-profile.ts 120` on Linux. On Windows set the two environment variables to the corresponding `.exe` paths before running the same Node command. The profile is unpaced, not network latency or a real game connection.

Pass two tick counts instead (for example `node examples/transport-fixture/pipe-profile.ts 31 35`) to exercise a controlled replacement client process against the same live in-memory server world. One old process exits, a new one negotiates, resets presentation from a full view and continues the synthetic sequence after three suspended ticks. This is not crash recovery or network reconnect.

Append `--hard-stop` to those two tick counts to inject one real forced stop of the first **owned test process** at its checked unacknowledged-view barrier. The supervisor confirms termination before replacing it. Arbitrary crashes and real network reconnect still require separate acceptance.

Use `--input-cut` instead to stop the first owned client after its last input is sent but before its server-produced view reaches it. The fresh replacement verifies the committed input was not lost or duplicated; the profile reports withheld record bytes separately from server-produced bytes. No real network is involved.

Validate the original data-only gamemode/resource example:

```sh
cargo run --locked -p flare-server -- --check-config examples/synthetic-gamemode/server.flare --resource-dir examples/synthetic-gamemode/resources
```

The [resource planner contract](docs/resources.md) validates one gamemode, exact package/dependency version pins, deterministic dependency order, scoped permission grants and aggregate declared budgets before any host startup. The example uses metadata format 2, SDK 1 and compiled-in package version 1.0.0. A separate original fixed-operation lifecycle fixture exercises capability checks, finite work/event budgets, fault rollback and transactional local replacement:

```sh
cargo run --locked -p flare-resources --example lifecycle
```

Activate the configured original compiled-in example in a fresh local 30 Hz host (no sockets or third-party scripts):

```sh
cargo run --locked -p flare-server -- --fixture-config examples/synthetic-gamemode/server.flare --resource-dir examples/synthetic-gamemode/resources --ticks 3
```

These commands execute no arbitrary scripts and connect to no game. The actual isolated script runtime and public SDK are subsequent milestones.

Try the internal [TypeScript fixture authoring SDK](docs/sdk.md), with its finite data-only example (Node 24 for authoring; the Rust server never runs Node):

```sh
node --test sdk/fixture/index.test.ts
cargo run --locked -p flare-server -- --fixture-config examples/sdk-fixture/server.flare --resource-dir examples/sdk-fixture/resources --program-dir examples/sdk-fixture/programs --ticks 3
```

Verify the reviewed local example's exact SHA-256 content lock before preparing a new local stage:

```sh
node sdk/fixture/bundle-cli.ts verify examples/sdk-fixture examples/sdk-fixture/fixture.fll
```

See [the SDK integrity flow](docs/sdk.md) for staging and its trust limitations. No package signing or production enforcement is claimed.

The internal [local asset transfer/cache fixture](docs/asset-streaming.md) tests bounded 16 KiB chunks and SHA-256-pinned disk reads using original synthetic bytes:

```sh
node --test sdk/fixture/assets.test.ts
node examples/asset-fixture/profile.ts
```

The local host can persist and explicitly restore immutable world checkpoint revisions after shutdown. Use unique filenames in a trusted local directory on a hard-link-capable filesystem:

```sh
cargo run --locked -p flare-server -- --ticks 3 --checkpoint world-001.flw
cargo run --locked -p flare-server -- --ticks 3 --restore world-001.flw --checkpoint world-002.flw
```

See [checkpoint operations](docs/checkpoints.md); this is offline world recovery, not a production database, live migration or player persistence.

After an interrupted periodic save, inspect a stopped, trusted history with `cargo run --locked -p flare-server -- --inspect-checkpoints world-revisions`. Explicitly restore the newest published canonical file with `--restore-latest world-revisions`; the command reports leftover pending names and refuses a damaged newest revision instead of falling back. Use a reviewed explicit `--restore FILE` for intentional rollback. No files are removed or replaced by inspection/recovery.

For an owned server-process hard-stop test, build `cargo build --locked --release -p flare-server --example checkpoint_restart_fixture`, set `FLARE_CHECKPOINT_RESTART_BIN` to the built example, then run `node examples/transport-fixture/checkpoint-restart-profile.ts 9999`. This restores a published non-player world in a fresh process after a confirmed source stop and intentionally loses two unpersisted ticks. It is not production crash recovery.

The same owned-process supervisor also accepts `node examples/transport-fixture/checkpoint-restart-profile.ts 128 --population`. With 128 original characters and 9,872 non-player entities, it verifies the published combined roster (43 active, 43 suspended, 42 offline at the saved tick), confirmed hard stop, fresh scoped readmission, 128 new full snapshots and 128 new sequenced inputs before exclusive recovery publication. See [combined process restart](docs/checkpoints.md#combined-population-owned-process-restart-adr-134). This is a finite local test, not an account service or network recovery.

An opt-in manual combined `.flwc` checkpoint also captures committed original character positions/dimensions at the same world tick, with fresh trusted readmission instead of resurrecting sessions. Test the full capacity with `cargo run --locked --release -p flare-server --example population_profile -- 128 10000`; see [checkpoint operations](docs/checkpoints.md#combined-worldcharacter-position-checkpoint-adr-130). This is not a production account or logout persistence service.

With `--logout-cycle` appended, the same profile uses a scoped host and tests 128 permanent logouts, retained offline positions, two fresh restore/readmission cycles and capture after shutdown. Scope retention itself is in memory; durable publication remains explicit and outside the tick path.

For periodic combined background checkpoints, run `cargo run --locked --release -p flare-server --example population_periodic_profile -- 90 30`. The same paced host scheduler copies state at due ticks and publishes bounded `.flwc` files asynchronously; explicit offline latest-population recovery validates scope and tick. Busy skips and storage errors remain visible; no guaranteed per-logout durability.

The finite native server CLI also supports an isolated local population mode. Start an empty scoped host with `--population-scope 7 --ticks 30 --checkpoint initial.flwc`, restore that file with `--population-scope 7 --restore initial.flwc --ticks 30`, or explicitly resume a stopped catalog with `--restore-latest DIR` in population mode. Add `--checkpoint-dir DIR --checkpoint-every 30 --checkpoint-max 3` for periodic publication; new targets must be empty, while existing catalogs require their own validated latest restore. See [scoped population CLI](docs/checkpoints.md#scoped-population-cli-adr-133). No network admission or production account persistence.

For revision comparison, run `cargo run --locked -p flare-server -- --compare-checkpoints world-001.flw --against world-002.flw` (optional `--entity ID`). It reports exact saved non-player entity changes and both tick/allocation markers without starting a host or changing files. This does not prove shared lineage or perform targeted corrections.

For the bounded offline spatial-correction precursor, use `--correct-checkpoint current.flw --from historical.flw --entity 42` to preview, then add `--output corrected.flw` to publish a new manual candidate. Only selected existing entities' position/dimension change; current tick, allocation marker, membership and generations remain intact. No live edit, implicit restore or durable audit. See [checkpoint operations](docs/checkpoints.md).

Alternatively add `--bundle correction-001.flc` instead of `--output` to publish self-contained evidence (both source captures, selected IDs and exact candidate). `--inspect-correction correction-001.flc` replays and verifies the entire correction; `--extract-correction correction-001.flc --output corrected.flw` verifies before publishing a new manual candidate. This is internal consistency evidence, not authenticated audit or live recovery.

Use `--start-history correction-001.flc --output history-001.flh` and `--append-history history-001.flh --bundle correction-002.flc --output history-002.flh` for up to 16 offline corrections with exact parent-state continuity. `--inspect-history` replays the entire chain; `--extract-history FILE.flh --revision N --output NEW_FILE` creates a manual checkpoint for a verified local ordinal, not a live rollback. See [checkpoint operations](docs/checkpoints.md).

Optional local TypeScript history approval verifies an independently pinned world, ordinal and exact FLH digest against a world-scoped reviewer Ed25519 key. The captured bytes still require native full replay; there is no automatic restore or production identity service. See [offline approval](docs/checkpoints.md#optional-independent-history-approval).

`node sdk/fixture/history-review-cli.ts` optionally combines signature/digest verification and native full replay into exclusive publication and reopening of a single `.flha` approval evidence file. Both gates are mandatory for this explicit workflow, not for raw native restoration. See [reviewed history](docs/checkpoints.md#single-file-reviewed-history-flha-v1).

`node sdk/fixture/world-transfer-cli.ts` derives an exact tip preview from an approved original `.flha` and stages a fresh manual `.flw` only against a separate destination-scoped signed transfer permit. It never restores or starts a server. See [offline transfer preparation](docs/checkpoints.md#offline-world-transfer-preparation).

The independent local Rust authority coordinator models cold source quiescence and destination re-admission under a new epoch. It closes old endpoints before restoring one fresh default Host; it does not migrate live sessions or enforce global authority. Run `cargo run --locked --release -p flare-server --example authority_profile -- 20` for repeated synthetic full-capacity transitions. See [mesh model](docs/mesh.md).

Explicit FAH parking persists one quiesced local transfer with its independent operator pin and exclusive canonical-directory claim on reopening; recovered state still requires commit/abort, not automatic startup. Run `cargo run --locked --release -p flare-server --example authority_recovery_profile -- 10`. See [parked recovery](docs/mesh.md#explicit-parked-handover-recovery-fah-v1).

The optional internal Node Ed25519/SHA-256 approval binds exact FAH bytes and one decision before the native exact-byte claim. The strict integration example is synthetic and finite, not production authorization. See [signed recovery approval](docs/mesh.md#optional-signed-exact-recovery-approval).

The optional bounded local FAR registry compare-and-appends one immutable decision per epoch, with a quiesced registered recovery gate and independent head checks. It is decision metadata, not globally enforced authority. See [local registry](docs/mesh.md#bounded-single-world-decision-registry-far-v1).

An opt-in registered runtime now pauses mutations after bounded refresh credits or age, and permanently fences its owner on an observed registry change. Explicit control-plane refresh performs file reads outside ticks. This is a sampled local guard, not distributed authority. See [runtime gate](docs/mesh.md#sampled-local-runtime-gate).

Opt in to bounded periodic background checkpoints with an existing private directory:

```sh
mkdir world-revisions
cargo run --locked -p flare-server -- --ticks 90 --checkpoint-dir world-revisions --checkpoint-every 30 --checkpoint-max 3
```

Only a bounded immutable copy happens on the simulation path; encoding, validation and file I/O run on the worker. Busy intervals are counted and skipped; the final accepted job is drained after controlled shutdown.

Run the original synthetic load profile on the target machine:

```sh
cargo run --release -p flare-sim --example load_profile -- 120
cargo run --locked --release -p flare-server --example host_profile -- 120
cargo run --locked --release -p flare-sim --example impairment_profile -- 128 10000 120
```

Compare the opt-in adaptive policy with eager replication by passing a steady-state delta-frame byte budget (full recovery keyframes have a separate bounded cap):

```sh
cargo run --locked --release -p flare-server --example host_profile -- 120 1024
cargo run --locked --release -p flare-sim --example impairment_profile -- 128 10000 120 1024
cargo run --locked --release -p flare-sim --example prediction_profile -- 128 10000 1024
```

Exercise negotiated owned movement, complete pose/lease triplet delivery, generation renewal and expiry with the same deterministic 5% virtual record loss and 0–250 ms jitter:

```sh
cargo run --locked --release -p flare-sim --example owned_impairment_profile -- 128 10000 120 1024
```

Add `--recovery` after the delta byte budget for synchronized original client cache loss, resync, a trusted three-tick suspension/rebind, new ownership generation and exact old-queue fencing:

```sh
cargo run --locked --release -p flare-sim --example owned_impairment_profile -- 128 10000 120 1024 --recovery
```

Use the capped simultaneous recovery-storm profile for independent aggregate and keyframe limits, explicit fair deferral and recovery-latency accounting:

```sh
cargo run --locked --release -p flare-sim --example owned_impairment_profile -- 128 10000 180 1024 --budgeted-recovery
```

For elapsed 30 Hz pacing and separate host/whole-loop deadline timing in a fresh layout process:

```sh
cargo run --locked --release -p flare-sim --example owned_impairment_profile -- 128 10000 180 1024 --paced-budgeted-recovery --layout distributed
cargo run --locked --release -p flare-sim --example owned_impairment_profile -- 128 10000 180 1024 --paced-budgeted-recovery --layout clustered
```

Virtual link times remain simulated; actual elapsed deadline misses are reported, even when the deterministic recovery succeeds.

For longer isolated observations, append `--repeat 6 --memory` to each command and run the layouts in separate processes. Repeat count is limited to 1–12; the fixture rebuilds a fresh world each cycle, asserts identical deterministic reports and samples only its own process RSS on Linux (unsupported elsewhere). This includes setup/teardown, not a continuous-world soak. Phase arrays are ordered start lag, pre-host, host, post-host; host subphases are commands, simulation, spatial index, replication. Replication subdivisions are relevance, staging, selection, frame, enqueue, residual; the worst deadline also carries actual logical delivery, deferral and byte counters. The largest observed phase is attributed once per deadline miss, not asserted to be its cause. Timing is diagnostic, not a CI hardware guarantee.

For bounded retained-world recovery, append `--retained 2 --memory` instead of `--repeat`: the same synthetic world, sessions, monotonic ticks and link counters persist across cycles. Each cycle includes explicit cache loss, ownership renewal, trusted replacement, convergence and expiry; subsequent cycles reassign fresh leases and alternate movement direction. Counts represent client-cycles, not distinct clients. The unpaced reference uses `--budgeted-recovery --layout distributed|clustered --retained 2` (no `--memory`). Retained count is 1–12 and mutually exclusive with repeat, with a mandatory single explicit layout. This is a finite precursor, not 72-hour acceptance.

For `--retained 2..12`, the deterministic report includes bounded per-cycle totals, min/max client deliveries, longest deferral streak, baseline/reconnect completion, convergence and expiry. Each cycle must pass its own accounting and fairness checks; aggregate success alone is insufficient. The one-cycle path leaves the new list empty.

For fixed-memory elapsed timing, add `--fixed-timing` with `--retained` and one explicit layout, up to 24 cycles (exact-timing mode remains capped at 12). Example: `owned_impairment_profile 128 10000 180 1024 --paced-budgeted-recovery --layout clustered --retained 24 --fixed-timing --memory`. The report retains 100 µs histogram bounds for host, loop and phases; a rank above 100 ms is explicitly `Above(100ms)` and the numeric compatibility percentile uses the observed maximum as a conservative upper bound. Only first, worst (largest loop max, then host max), and last complete timing windows are kept; deterministic per-cycle fairness records remain capped at 24. Virtual accepted-view latency stays exact. The unpaced reference accepts the same fixed-timing flag without memory. No sustained timing guarantee.

Concurrent local scale profile: `cargo run --locked --release -p flare-sim --example owned_scale_profile -- 8 128 10000 2 distributed` (repeat separately with `clustered`). Eight independent worlds, 1,024 concurrent synthetic clients and 80,000 entities total, actual overlap, pooled histogram counts, per-world deterministic parity, RSS and deadline misses. This is not a single 1,024-player world or a network benchmark.

Single-world ADR-153: default 128, explicit local `max_players=256` in validated resource config or `PlayerCapacity::new(256)` in trusted Rust fixtures. Run `cargo run --locked --release -p flare-sim --example owned_impairment_profile -- 256 10000 180 1024 --paced-budgeted-recovery --layout clustered --retained 8 --fixed-timing --memory` (repeat separately for `distributed`, and unpaced `--budgeted-recovery` without `--memory` for exact deterministic reference). The larger profile explicitly doubles per-tick total/keyframe caps; the existing 512-entity view limit remains. Report settled player visibility, accepted-view age/gaps, RSS and phase/deadline context. Offline `.flwc` restore requires matching trusted capacity via `--player-capacity 256` in population mode; default readers remain bounded to 128. No real network, released server or validated sustainable larger-world hardware requirement.

ADR-154: repeat the same paced fixed retained workload with `--unprofiled-host` to disable the host's internal phase clocks and logical work counters, keeping outer host/loop timing, deadlines, virtual report and RSS sampling unchanged. Profiled mode includes fixed aggregate `replica_work` and worst-deadline work context (no per-entity trace). Control has no inner histogram samples; compatibility numeric phase arrays are zero and must not be interpreted as measured zero work. Compare distinct processes and exact deterministic `report` output, not timing fields. `ReplicaWork` counts logical records and selections, not actual bytes copied by the allocator or CPU instructions.

This is an original local fixture; output distinguishes logical offered/received bytes and virtual accepted-view latency from elapsed server tick work. It does not open a network endpoint.

Adaptive replication preserves confirmed and already advertised state, prioritizes the controlling entity, checks mandatory removals first, and schedules eligible changes by age and distance. The local host remains eager by default until the adaptive mode consistently meets the tick-budget target. See [performance evidence](docs/performance.md).

Candidate accounting reuses the prior state from the sorted diff and computes each independent byte adjustment once. If all positive byte adjustments fit, every eligible change is admitted without sorting; if positive adjustments are uniform and exceed the budget, partial selection retains exactly the best fitting candidates. Mixed adjustments retain the full priority pass, including the rule that an earlier rejected candidate is not retried after a later refund. A reference-sort oracle verifies identical selected state and fairness metadata.

The exact fine-cell spatial index uses contiguous sorted entity entries and disjoint row/cell ranges rather than allocating a separate vector per cell. Binary-search range selection and conservative cell pruning preserve visibility, dimensions, hysteresis and the 512-entity priority cap. The local host profile reports P50/P95/P99 for command processing, simulation, index construction and replication individually; ordinary ticks do not sample those phase clocks.

Oversized cells now refine into occupied one-unit 3D blocks, using exact conservative bounds. Large runs of bit-identical coordinates can retain only the best ID prefix inside the unconditional entry radius (plus the controlled entity); the hysteresis band still tests individual membership. Three local 128-player/10,000-entity layouts (distributed, co-located, dense spread) are profiled in `registered_runtime_profile`; see [measured evidence](docs/performance.md). Production timing/transport acceptance remains open.

Server replica states now use one ID-sorted entity buffer per retained snapshot instead of a tree. Baseline copies and diff scans are contiguous; the client view retains its map API. Reference-map tests cover capacity, changes/removals/insertions and adaptive selection. Local paired capacity profiles show reduced dense replication median and process CPU; stable P99 acceptance remains open.

Adaptive selection ages are now retained in a bounded ID-sorted buffer, intersected with current relevance and scanned in diff order. The client view also presents the newest retained baseline directly instead of deep-copying it a second time. No age, baseline, resync, budget or visibility rule changes; the client map API remains unchanged.

After the original priority-ordered byte admission, accepted adaptive batches of at least 16 unique IDs merge into the compact staged state and age vectors in place (sparse batches retain keyed updates). Exact spatial selection also batches intermediate partitions while retaining a conservative cutoff and always applying the final 512-entry total-order cut. Both optimizations preserve existing deterministic output and budgets; see the reference-oracle tests and [measured evidence](docs/performance.md).

Client reconstruction now retains each accepted baseline as an ID-sorted compact state and merges the named baseline with ordered removals/upserts. Built-in presentation consumers use `ClientView::entities_sorted()` and `entity(id)` directly; `entities()` remains a read-only compatible map, lazily materialized and subsequently updated in place. Reproduce the bounded 128-view stress profile with `cargo run --locked --release -p flare-sync --example client_history_profile -- 300` (append `map` to test the legacy interface). See [performance evidence](docs/performance.md); no network or engine integration is implied.

Hysteresis now reads the newest advertised replica state (outstanding snapshot or, after its ACK, the confirmed state), eliminating a redundant per-tick visibility tree. Delayed ACKs, capacity eviction, baseline expiry and resync retain their original membership semantics.

For wall-clock pacing and actual concurrent local consumer behavior, run:

```sh
cargo run --locked --release -p flare-server --example paced_profile -- 300 eager
cargo run --locked --release -p flare-server --example paced_profile -- 300 1024
mkdir paced-revisions
cargo run --locked --release -p flare-server --example paced_profile -- 300 1024 paced-revisions
```

Each layout runs at the real 30 Hz scheduler with 128 original local endpoints and 10,000 entities. The optional existing private root must have no `distributed` or `clustered` subdirectory yet; each receives periodic checkpoint files at 30-tick intervals. The profile prints tick-work and scheduled-start percentiles, effective tick-start rate, local tick-to-view observation lag, exact encoded frame totals, pressure and missing-baseline counters, and checkpoint outcomes. The harness is bounded to 3,600 ticks per layout and does not measure network RTT.

For longer finite runs without retaining per-tick or per-client arrival samples, use `cargo run --locked --release -p flare-server --example paced_profile -- 3600 1024 --fixed-input --oscillating --phases`. Summary modes accept at most 7,776,000 ticks per layout (72 hours nominal at 30 Hz), report 100 µs histogram percentile upper bounds through 100 ms with overflow, exact maximum work, aggregate frame/outcome counts and bounded tick-to-view delay histograms with coverage. No checkpoints or per-frame transcript in summary mode; the 72-hour setting is a supported bound, not an achieved soak result.

For opt-in phase attribution, use `cargo run --locked --release -p flare-server --example paced_profile -- 300 eager --phases` and repeat with `300 1024 --phases`. It retains fixed histograms for command handling, simulation, index build, replication and unattributed work, exact counts of work ≥25 ms and deadline overruns, plus at most eight slowest tick samples per layout. Replication is further partitioned into relevance, adaptive staging, selection, frame/history, enqueue and residual work; `slow_replication` lines match `slow_tick` by tick. These are per-tick sums across observers (not individual observer percentiles), instrumented wall-clock time, not CPU utilization or proof of root cause. Ordinary ticks do not read these clocks. No per-frame latency history or checkpoint capture in this mode.

For combined moving load and population persistence, use `cargo run --locked --release -p flare-server --example paced_profile -- 600 1024 --fixed-input --oscillating --population-checkpoints --phases`. The opt-in bounded variant accepts 30–3,600 ticks, creates a private temporary directory per layout, captures combined world/character state every 30 ticks on the existing one-outstanding worker, and reports hook/copy histograms, revision accounting, record parity and fresh recovered full views. Hook and copy durations are included in total tick work and overlap the unattributed phase; disk encoding/publication drain is outside the tick. See [checkpoint profiling](docs/checkpoints.md#moving-population-persistence-profile-adr-135). No real network, production recovery or sustained acceptance.

Append `--memory` after `--phases` or `--summary` to opt into one-second Linux whole-process RSS sampling on a separate local thread, for example `cargo run --locked --release -p flare-server --example paced_profile -- 3600 1024 --fixed-input --oscillating --population-checkpoints --phases --memory --layout distributed`. Repeat as a separate invocation with `--layout clustered` for a fresh process without previous-layout allocator carryover. Omitting `--layout` preserves the original sequential both-layout run. The two trailing options may be supplied in either order; invalid or duplicate options fail before setup. Output contains valid/unavailable counts, first/last samples and elapsed times, sampled min/max, and first/last observed 10-second windows plus the most recent observed window whose boundary was crossed by a later sample attempt (`last_closed`). All windows may be partial; closure is not full sample coverage. Windows explicitly reports `unsupported_platform`. Memory is measured for the combined process including client fixture and checkpoint worker, not server heap or per-resource memory. No sampling I/O on the simulation thread, no unbounded transcript, no claim of leak absence.

The local host reserves an output slot before generating the per-peer snapshot. A full queue counts as backpressure and `replication_skipped`, avoiding interest/delta construction for that peer while continuing other peers and authoritative simulation. A skipped generation does not discard previously delivered/queued replica state: the next deliverable snapshot uses a valid confirmed baseline or a complete view under ordinary expiry/resync/byte-budget rules. Skipped ticks cannot be acknowledged. The fixed channel remains the queue bound, and a concurrent dequeue may conservatively make a tick skip rather than wait. This is local endpoint behavior, not a reliable network delivery guarantee.

The trusted local host optionally takes an aggregate encoded snapshot budget via `Host::with_output_budget(bytes)` before admission. A conservative legal-frame reservation precedes generation; unused capacity is available to later peers, and the first eligible deferred peer starts the next tick. Full/keyframe bytes count against the same cap. Try `cargo run --locked --release -p flare-server --example host_profile -- 300 1024 65536` for the bounded local synthetic comparison. It reports deferrals, exact encoded bytes, keyframe peaks, coverage and delivery gaps; this is not a wire bandwidth or production freshness guarantee.

The reservation now uses each peer's eligible confirmed baseline cardinality and per-replica policy; without a usable baseline, only the full-frame maximum is needed. `cargo run --locked --release -p flare-server --example paced_profile -- 300 1024 --output-budget 65536` exercises the same cap in the existing concurrent-consumer 30 Hz fixture and reports actual enqueued/observed bytes, peak tick/keyframe bytes, first-view tick and applied-view gaps/ages. Append `--phases` or `--summary` for the fixed-memory variant: an exact-tick 256-slot clock correlates accepted local view delay into a bounded histogram with explicit matched/unmatched counts, no individual arrival transcript.

For comparable offered input load, add `--fixed-input` before the timing/checkpoint option: `cargo run --locked --release -p flare-server --example paced_profile -- 300 1024 --output-budget 65536 --fixed-input`. The local producer offers up to one fresh 30 Hz sequence per peer independently of delivered snapshots, coalesces missed slots instead of catching up, and reports attempted/enqueued/host-accepted/actually applied player inputs separately. The default delivery-linked fixture remains available for historical comparison. Wall-clock scheduling can still vary; no network input rate is implied.

For longer near-start motion, use `cargo run --locked --release -p flare-server --example paced_profile -- 1800 1024 --output-budget 262144 --keyframe-budget 128370 --fixed-input --oscillating --phases`. The direction reverses every 30 offered sequence slots; missed inputs may still cause drift, so observed displacement and view cardinality are reported. Phase summary retains fixed-memory 300-tick window statistics (first/last/worst bound, exact P99 target misses, partial tail), not a growing transcript. Both layouts run sequentially for about one minute each; this does not constitute 72-hour soak acceptance.

All paced profiling modes also report completion-deadline misses separately from tick work: exact period (33,333,333/334 ns), positive excess before reanchor, counts for work over the period, late start exhausting the period, both, or combined, and eight greatest excess samples. Excess quantiles include **only missed deadlines**; zero misses yield no quantile. These are wall-clock relationships, not CPU/preemption attribution. The no-catch-up scheduler and normal world tick behavior are unchanged.

An independent trusted `Host::with_keyframe_budget(bytes)` caps complete frames per tick (12,837–1,643,136 bytes), in addition to any aggregate cap. A deferred keyframe leaves replica history unchanged; eligible deltas can still be sent. Try `cargo run --locked --release -p flare-server --example host_profile -- 300 1024 262144 64185` or `cargo run --locked --release -p flare-server --example paced_profile -- 300 1024 --output-budget 262144 --keyframe-budget 64185 --fixed-input`. The cap trades first-view/recovery delay for lower full-frame bursts. It is not a transport token bucket or network freshness guarantee.

To reproduce saturated output deterministically, run `cargo run --locked --release -p flare-server --example pressure_profile -- 120 eager` and `... -- 120 1024`. The original local fixture drains 32 slow peers every sixth tick (optional third argument: drain interval in ticks), while 96 peers receive every tick; after the measured ticks, one settling tick confirms all 128 accepted views converge to the latest tick. It checks skipped-generation counts, actual input application, reconstructed own state for current frames, exact encoded output/keyframe accounting, FIFO drain and recovery without scheduling-dependent consumption. Use `... -- 35 eager 33` for a first recovery at baseline age 31 and `... -- 70 1024 34` for repeated expired-baseline recovery at ages 32 and 33. These are local, unpaced fixtures, not transport throughput or soak evidence.

The profiles run 128 synthetic players and 10,000 total entities in distributed and clustered layouts. They report simulation/replication tick percentiles, actual encoded frame bytes and virtual-time replication age with deterministic 5% frame loss, jitter up to 250 ms, duplicates and reordering. See [local benchmark results](docs/performance.md) for measured results and limitations. Actual wire bandwidth and network latency remain unmeasured. Linux and Windows CI target the same Rust workspace; artifacts are configured for the headless simulator, local host and local client fixture, not a production client or server.

The exact spatial index uses compact internal ordered cell keys (full dimension and two signed coarse axes) for contiguous range construction. All relevance, refinement, hysteresis and tie rules remain unchanged. [Measured old/new comparison](docs/performance.md#compact-spatial-cell-sorting-comparison-adr-136) distinguishes index work from total tick tails; a faster median index is not itself proof of stable capacity.

For adaptive replication with an acknowledged baseline and no newer advertised state, confirmed-state staging and optional candidate discovery share one ordered scan. The existing general unconfirmed/refund path and transactional full-frame admission remain. [Measured old/new comparison](docs/performance.md#fused-confirmed-only-staging-comparison-adr-137) and independent reference tests document the local improvement and remaining timing variability.

Adaptive tick queries also reuse one cleared exact-capacity temporary relevant-state allocation across observers (up to 512 records); published states still own independent storage, and sparse/eager histories cannot inherit dense spare capacity. [Allocation experiment and measured comparison](docs/performance.md#tick-local-relevant-state-allocation-reuse-adr-139) distinguish structural reuse from elapsed performance and document the discarded per-peer variant.

`flare-core` owns world state and simulation; `flare-sync` owns interest and replication; `flare-protocol` owns the original [versioned fixture frame schema](docs/protocol.md); `flare-server` owns local host scheduling and bounded channels; `flare-client` owns presentation-only prediction and interpolation; `flare-sim` is the standalone verification harness. The production network transport, authentication, visual client and scripting runtime are subsequent milestones. See [architecture](docs/architecture.md), [roadmap](ROADMAP.md) and [security](SECURITY.md).

## Development

Use Rust stable (edition 2021, minimum Rust 1.85). Run `cargo fmt --all`, `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` before submitting changes.

See [verification and merge gates](docs/verification.md) for the independent Linux/Windows native and Node fixture checks, strict native activation and local reproduction commands. No merge without successful exact-commit verification.
