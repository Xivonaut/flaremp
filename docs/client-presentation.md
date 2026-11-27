# Client presentation and correction smoothing (original fixture)

`flare-client` is an independent synthetic presentation library, not an engine adapter. The server remains the authoritative single writer; the wire protocol contains sequenced input axes and server snapshots, never a client-rendered position. The existing `Predictor` validates input, bounds pending history to 128, applies authoritative snapshots immediately, discards acknowledged inputs and replays the rest. The `RemoteScene` tracks visible remote IDs with up to 32 samples and holds instead of extrapolating past available samples or across long gaps.

## Local entity-to-asset presentation bridge

`sdk/fixture/entity-assets.ts` is a typed local Node adapter for original synthetic views, not a Rust binding or transport decoder. The trusted caller supplies one complete accepted view, exact nonzero unsigned-64-bit BigInt connection epoch and entity IDs, a strictly increasing unsigned-64-bit BigInt tick, same-dimension records and the own player. It validates all 1–512 records (including omitted entities), uniqueness, coordinates within ±20,000, kinds and uint32 dimensions before mutation. Four trusted kind-to-catalog bindings are copied at construction; no entity supplies a path or asset ID. The own player is excluded.

Select at most 64 nearest remote entities by squared 3D distance, then exact entity ID, with a configurable lower limit. The rank becomes a bounded priority for the existing visibility scheduler; this subset is not a replacement for the authoritative replication interest index or native entity-stream policy. Retained members of unchanged kind/dimension keep their local slot, age, state and retry allowance; deselection, kind/dimension change or re-entry allocates a fresh monotonically increasing uint32 local slot, even if the asset binding is identical. Exhaustion fails before mutation. No unbounded mapping history. Use a fresh owner and trusted fresh epoch on reconnect. The `sync` operation performs no I/O; explicit `step` drives normal bounded digest-coalesced job/cache/residency handling. Read by exact currently selected synthetic ID only; explicit failed-member re-arm uses the current tick and existing per-member bound. `settlePhysical()` waits only for previously admitted physical groups (including draining cancellations), never applies or retries new work.

The aggregate readout reports selected/omitted counts and the existing resource report. A local 512-record synthetic profile verifies two disjoint 64-entity views, four distinct original assets and a warm disk-cache transition. This is an adapter contract and fixture demonstration, not a native view IPC path, renderer, real transport, graphical inspector or engine integration.

### Latest-view mailbox

`offer(view)` or `offerLocalFullView(owner, bytes, trustedEpoch)` validates the complete view and makes an owned immutable copy of its records before retaining it. One pending view maximum (512 records). A strictly newer valid offer replaces the pending view; invalid, stale or foreign offers leave the prior pending view and all counters unchanged. No projection, resource admission, I/O or background work happens on offer. `applyLatest()` applies at most one retained view, using the existing stable membership and cancellation rules; nothing happens when no view is pending. `sync`, `step` and failed-member re-arm reject while a newer view is pending so the caller cannot enqueue resource work against the superseded view. Readiness and reads describe only the last applied view until the explicit apply. Already admitted work may settle or be cancelled by ordinary retirement on application; use `settlePhysical()` for its bounded cleanup, not an automatic retry. Close discards the pending view and retires the owner. Reconnect still requires a fresh owner and trusted fresh epoch.

The `mailboxStats()` aggregate and the bridge `stats().mailbox` distinguish accepted offers, replacements/coalesced views, successful applies, close discards, pending view count (0 or 1), and pending entity count. Counters saturate, no retained history. A 300-view local burst profile applies only the last view of each 10-view burst, then uses normal bounded resource steps; it reports separate offer and apply-to-settlement percentiles. This is a local scheduling policy fixture, not real-time IPC, a background frame loop, network backpressure or rendering synchronization.

For segmented local input, `LocalFullViewRecordIngress(owner, trustedEpoch)` accepts byte chunks with the existing four-byte length prefix and stages at most one complete valid view per call. Keep unread tails at the caller, check `consumed`, and explicitly apply the latest staged view. The ingress holds at most one partial record (12,837-byte payload plus four prefix bytes), while the owner retains at most one complete pending view. `finish`/`close` clears partial bytes, not resources; the owner closes separately. Length/content/stale/foreign rejection or partial EOF is terminal for the ingress, preserving the owner's prior valid state. The burst profile exercises split prefixes and payloads through this layer. There is still no continuous native process or pipe reader, external transport, rendering or automatic scheduling.

For the native integration boundary, `syncLocalFullView(owner, bytes, trustedEpoch)` in `sdk/fixture/entity-view-frame.ts` decodes the existing original full snapshot v1 layout, then projects via the same typed owner. It accepts only complete baseline-free records. The new `flare_client::asset_view_export::export_full_view(&view, own)` uses the same inspector validation and existing protocol encoder to export the latest reconstructed `ClientView` as a full record with last-input metadata zeroed; the view is borrowed read-only. No external request, file path or connection identity enters the function. The opt-in `flare-client-fixture --asset-view` writes exactly one binary record to a pipe, separate from text and JSON diagnostics, after the original four-tick fixture. A new strict Node integration test invokes only the explicit freshly built binary, checks that output is canonical, projects the remote member and verifies local resource bytes. Native code and acceptance tests are present, but not yet successfully built/executed with a fresh toolchain. Continuous IPC, native cache/engine attachment and production integration remain planned. See [protocol details](protocol.md#local-presentation-only-full-view-interchange) and [verification](verification.md).

## Local render correction

`SmoothedPredictor` owns an ordinary `Predictor` and a bounded display-only offset. It exposes `predicted_position()` for the logical prediction and `render_position()` for presentation. A local input advances the same pure prediction step immediately; presentation follows that motion while retaining its temporary correction offset. No displayed position is fed back into prediction, world state or commands.

Default policy: 120 ms blend duration, 2.0 original position units maximum correction/residual. `SmoothingPolicy::new` accepts an explicit 1–500 ms duration and finite positive distance up to 10 units. These are tuning values for original fixtures, not GTA VI movement constants.

At a valid newer authoritative update, reconcile/replay normally. For a sufficiently small same-dimension correction, compute `offset = previous_render - new_predicted`; the displayed pose stays continuous and linearly decays toward the corrected prediction. `advance_frame(Duration)` uses caller-provided elapsed time, bounded to the configured duration. At completion the offset is exactly cleared. It is partition-independent for the same elapsed duration (not a per-frame multiplicative decay). Repeated corrections rebase from the current display; both raw correction distance and new residual must fit the bound. An unchanged ACK does not restart the timer. A large correction, excessive accumulated residual or dimension change immediately snaps. Rejected/stale/invalid snapshots leave prediction and smoothing unchanged. Display positions are clamped to the original world bounds.

`SmoothedPresentation::from_full_snapshot` constructs a fresh validated client view, predictor and remote scene on reconnect; the old endpoint's prediction history and render offset do not carry over. Complete snapshot required. This is an opt-in local trusted reconnect path, not network authentication or crash recovery.

```sh
cargo run --locked -p flare-client --bin flare-client-fixture
cargo run --locked --release -p flare-sim --example prediction_profile -- 128 10000 1024
```

The headless client example deliberately simulates a coalesced input: logical `x=0.8`, display `x=1.0` at correction, `0.9` after 60 ms, `0.8` after 120 ms. Remote interpolation stays separate. The virtual prediction profile advances display time at the 30 Hz polling boundary, measures the instantaneous displacement specifically caused by accepted reconciliation (not normal input motion or frame-to-frame motion) and final prediction/display convergence. See [performance evidence](performance.md). It does not render frames, measure graphics latency/FPS, test real network transport or establish production motion quality. Large snaps remain deliberate and need visual review after an authorized game interface exists.

## Adaptive remote presentation clock

`AdaptiveRemoteScene` owns a `RemoteScene` and a `PresentationClock`. Call `sync(&accepted_view, arrival)` only after a snapshot is successfully reconstructed; stale, missing-baseline or invalid snapshots are not timing observations. `arrival` is the caller's absolute monotonic elapsed time at accepted application. Multiple newer snapshots may share one polling timestamp. Non-increasing source ticks or earlier caller times are rejected before scene mutation. Reset by constructing a fresh scene and clock from the validated full view after reconnect; do not carry timing history across connections.

`ClockPolicy` supports a minimum and maximum target delay of 1–8 ticks; default 2–8 (about 67–267 ms at 30 Hz). The fixed reference uses 2–2. Each accepted interval compares local arrival time against the source tick gap, rounds the absolute discrepancy to the nearest tick, and caps it at the policy's extra delay allowance. Retain a finite window of 16 intervals. Target delay is the minimum plus the largest recent discrepancy, so jitter can enlarge the buffer and stable arrivals eventually shrink it. Quantization below half a tick does not increase the buffer. This is a deliberately conservative synthetic heuristic, not a clock synchronization/RTT algorithm.

Advance using caller time, not wall-clock reads in the library. The clock uses exact integer subticks (one billion per server tick) to compute a bounded target behind the latest observed tick plus elapsed time. The cursor never moves backwards when delay rises, never exceeds the newest accepted tick, and catches up at at most 125% nominal rate during ordinary advancement. A delay increase may hold the cursor until the desired buffer recovers. A source discontinuity leaving the target more than 32 ticks ahead triggers an explicit forward-only reanchor. This avoids arbitrarily far-behind playback after long gaps; it can skip old display times. A prolonged outage holds at the latest available tick rather than extrapolating. The policy bounds the target delay, not actual elapsed server-to-display latency. Per-entity interpolation still holds across missing/long samples, clears on dimension discontinuity and removes departed entities; unchanged positions do not invent new samples. No own entity is interpolated by this scene.

```sh
cargo run --locked --release -p flare-sim --example prediction_profile -- 128 10000 1024 fixed
cargo run --locked --release -p flare-sim --example prediction_profile -- 128 10000 1024 adaptive
```

Both local profiles use the same virtual link and authoritative simulation. The harness checks cursor monotonicity and upper bound on each poll and samples one visible remote track where available. It reports the count of cursor samples exactly at the newest accepted snapshot (no future global snapshot available for interpolation), unchanged-cursor intervals, target-delay peak, explicit reanchors and the cursor lag relative to that newest snapshot. These are not per-entity underruns, frame freezes, wire latency or visual quality. The adaptive policy trades additional display lag for fewer newest-boundary samples; see [measured comparison](performance.md). No claim of improvement under all network distributions is made.

## Budgeted asynchronous entity placeholder lifecycle

`flare_client::entity_stream::EntityStream` consumes only the latest accepted `ClientView`, including its own valid player entity. It validates all positions/IDs/dimensions and new tick before atomically replacing desired remote membership. Position-only changes coalesce to the latest state without creating another job. Leaving view, changing dimension or kind, or re-entering creates a distinct checked local membership generation. The own player is never queued. A ticket includes a trusted caller-provided nonzero connection epoch; a new streamer on reconnect must use a fresh epoch and full view. Tickets are local presentation identities, not server entity IDs or ownership credentials.

| State | Behavior |
|---|---|
| Desired / pending | Keep one current entry per visible remote ID; oldest entry first, nearer entity then deterministic ID within same age |
| In-flight | Worker receives immutable ID/generation/epoch and original kind; no live world or path |
| Ready | Matching prepared marker waits for activation within the frame action budget |
| Resident | Latest accepted visible metadata accessible through `visible_entity`; interpolation remains a separate presentation step |
| Stale / retiring | Hide immediately when no longer current; emit retirement or one cancellation notice within budget; old completion never activates |

Default policy: at most **32 lifecycle actions** per caller frame and **16 outstanding jobs**; configurable 1–512 actions and 1–64 inflight. The sum of resident (including retiring), ready and inflight slots is at most 512; desired metadata is at most 511 remote entities. The ordered actions are retire, cancel, activate, then dispatch. A cancellation notice does not free an occupied in-flight slot: wait for a matching completion, including cancellation acknowledgement. This prevents rapid churn from creating unbounded external work. A completion for a removed/replaced generation is discarded as stale; a duplicate or old epoch is unknown. Failures for current membership do not automatically retry; a later new membership can request again. A stale prepared marker has no real asset handle and can be discarded immediately. Actions are bounded operation counts, not a measured CPU/GPU time budget.

`FixtureLoadWorker` demonstrates a real separate standard-library thread with bounded input/result channels (1–64 each), nonblocking `try_submit`/`try_receive` on the presentation side, and pure placeholder preparation. No file I/O, actual assets, driver, engine, network or external callback. The caller must deliver dispatched jobs (keep bounded by the scheduler inflight count), apply retirement/activation actions in order before the next `frame`, and report failed/cancelled submission/completion if needed; no hidden retry queue exists. Drop both channels before joining the pure worker so a full result queue cannot deadlock shutdown. Cancellation in this primitive is logical, not interruption of an arbitrary OS/engine loader; a real integration must acknowledge disposal before reclaiming physical asset capacity and provide bounded shutdown semantics.

```sh
cargo run --locked --release -p flare-sim --example entity_stream_profile -- 60 100
```

The separate original synthetic profile builds 128 observers with 10,000 entities, 60 moving and 100 settling ticks, replaces 32 objects at two movement ticks, and supplies prepared markers after a two-tick virtual worker delay. It measures each independent client's `sync`, completion and `frame` work, excludes simulation/replication/graphics/real loading, and verifies bounded jobs/actions and exact final membership convergence. The test suite separately exercises the real bounded worker. See [measured results](performance.md).

An independent [local asset transfer/cache fixture](asset-streaming.md) now exercises bounded chunks and SHA-256-pinned disk content through the internal Node development tool. It is not yet attached to `EntityStream` or the native Rust client. Next: native resource association/cache using vetted dependencies, a diagnostic UI and eventual authorized engine bindings. No access to proprietary game assets or internals is required for these fixtures.

## Client diagnostic data (local headless overlay precursor)

`flare_client::diagnostics::Diagnostics` aggregates local observations without touching simulation, replication or presentation decisions. One instance per connection epoch; replace on reconnect. The caller records one outcome per received snapshot (`apply_status`), actual encoded application bytes or the explicitly labelled codec-size estimate, successful reconciliation outcomes, and completed presentation frames. Time is caller-provided monotonic `Duration` from the same local origin. Backward observations, repeated frame timestamps, non-increasing accepted ticks and nonfinite/negative correction values fail without changing measurements. Rejected snapshots count by reason but never reset the last accepted age. Counters saturate.

| Field | Meaning |
|---|---|
| Frame interval | Time between successive recorded local frames; first frame has no interval |
| Frame work | Caller-measured elapsed presentation work, distinct from interval |
| P50/P95/P99/max | Nearest-rank percentiles over the latest 120 samples per metric; no samples means `None` |
| Snapshot counters / bytes | Applied, stale, missing baseline, invalid; cumulative application bytes, not wire bandwidth |
| Snapshot age | Local elapsed time since latest accepted snapshot, not RTT or server-to-client latency |
| Corrections | Blended, snapped, unchanged counts and peak correction/visual jump |
| Presentation gauges | Pending inputs, correction residual, remote tracks/target delay, stream desired/visible/pending/in-flight/ready/failed/slots and pressure frames |

The two fixed-size rings allocate no heap; recording is constant work besides the existing fixed-cost predictor gauge. Reports sort copies of at most 120 values and should be refreshed at a lower rate than rendering. Reports are read-only and contain no individual entity identifiers, addresses or payloads. No new external interface, upload, logging, actual renderer/GPU measurements, process RSS, audio or authenticated network telemetry exists. The headless client fixture prints a report with simulated frame timestamps and measured local presentation elapsed work; no real FPS or transport latency is inferred. Graphical overlay and native resource-cache attribution remain planned.

Run `cargo test --locked -p flare-client --test diagnostics` and `cargo run --locked -p flare-client --bin flare-client-fixture`.

### Native terminal readout and versioned diagnostic report

The original headless fixture now prints a grouped human-readable local console report (frame timing, snapshot outcomes, corrections and last-recorded presentation gauges) instead of a Rust debug dump. Missing observations are shown as `not observed`, distinct from a measured zero. Frame intervals use simulated caller timestamps, work uses local elapsed measurements; snapshot bytes are codec-size estimates, and acceptance age is not RTT. The presentation gauges describe the last recorded frame, not the later settled render position in the demo.

```sh
cargo run --locked -p flare-client --bin flare-client-fixture
cargo run --locked -p flare-client --bin flare-client-fixture -- --diagnostics-json
cargo run --locked -p flare-client --bin flare-client-fixture -- --help
```

`--diagnostics-json` emits exactly one JSON object to stdout: `schema_version: 1`, explicit scope and timing sources, nearest-rank percentile objects in integer microseconds, local acceptance age, accepted tick, snapshot/correction counters, last recorded presentation and stream gauges. Optional observations are `null`; invalid nonfinite distances are defensively emitted as `null`. The report is intended as a local adapter precursor for an eventual graphical client overlay; no file/network upload, actual FPS, real latency, or game engine is involved. Unknown or combined CLI arguments return exit code 2 before starting the fixture. Formatting runs only on demand, outside frame recording.

Local verification: four new tests cover empty/zero observations, JSON defensive formatting, actual CLI outputs and help/invalid arguments. A Node JSON parser also verified the real fixture output (schema 1, four applied snapshots, one visible placeholder). No graphical client acceptance is claimed.

### Local entity inspector precursor

The human-readable fixture output also includes a small read-only entity table (`entity_inspector::Inspector`). The typed inspector borrows a reconstructed `ClientView` at one accepted tick, checks that the supplied own entity is a player and all entries are finite, nonzero-ID and in its dimension. `get` returns only an entity already in that view. `page` filters by kind, radius and optional own entity inclusion (default excludes own), in ascending ID order, with at most 64 copied rows per call. Rows carry accepted authoritative position and squared distance from the own accepted position, not interpolated/rendered coordinates. The view is bounded to 512 entries. Continuation cursors are local convenience values tied to tick, own entity and filter; discard them on reconnect and on any replacement view, not authentication tokens. No extra remote query, writes, world access, history, engine visibility claim or real-game data. The JSON aggregate diagnostics output stays unchanged and contains no entity rows. Four tests cover filtering, exact full-capacity pagination, cursor invalidation/removals, and invalid views and filters. A graphical entity inspector and authorized role-scoped live server tooling remain planned.
