# Verification and merge gates

FLAREMP is private infrastructure against original synthetic fixtures only. The GitHub Actions workflow `.github/workflows/ci.yml` runs two independent jobs on Linux x86_64 and Windows x86_64:

| Job | Required evidence |
| --- | --- |
| `verify` | Stable Rust toolchain, formatting, all locked workspace tests, Clippy, native release build, simulation/transport-precursor/client/resource/replay/checkpoint smoke profiles, strict verified-stage activation and accepted-view export/resource readiness using the just-built local server/client. Three native headless artifacts per matrix target. |
| `node-fixtures` | Node 24, TypeScript data-authoring runtime, local bundle integrity tests, bounded asset/cache/visibility fixtures, local voice routing/rotating batch admission tests and original synthetic asset, voice, signed bundle and inspector smoke profiles. Native integration tests are intentionally skipped when no binaries are provided; this is not native verification. |

Do not merge on either job alone. The native job sets `FLARE_REQUIRE_NATIVE=1` and the matrix-specific `FLARE_SERVER_FIXTURE_BIN` for server activation, and `FLARE_REQUIRE_NATIVE_CLIENT=1` plus `FLARE_CLIENT_FIXTURE_BIN` for the accepted-view export/resource test. Missing paths fail rather than silently skipping. The independent Node job does not depend on the Rust job, so a native failure cannot suppress the local fixture check. No tests are relaxed, neither job is allowed to fail, and published artifacts are private local headless fixtures, not public GTA software.

## Local verification

From the repository root, Node 24:

```sh
node --test sdk/fixture/index.test.ts sdk/fixture/bundle.test.ts sdk/fixture/assets.test.ts sdk/fixture/voice-routing.test.ts sdk/fixture/history-approval.test.ts sdk/fixture/authority-approval.test.ts
node examples/voice-fixture/profile.ts
node examples/asset-fixture/profile.ts
node examples/sdk-fixture/signed-profile.ts
node examples/sdk-fixture/print-metadata.ts
node examples/sdk-fixture/print-program-plan.ts
node examples/sdk-fixture/authored-profile.ts
node examples/sdk-fixture/review-profile.ts
node examples/sdk-fixture/review-evidence-profile.ts
node examples/sdk-fixture/reviewed-revision-profile.ts
node examples/asset-fixture/inspector.ts
node examples/asset-fixture/inspector.ts --json
node examples/asset-fixture/inspector.ts --timeline
node examples/asset-fixture/inspector.ts --client
node examples/asset-fixture/inspector.ts --client-json
node examples/asset-fixture/inspector.ts --client-html
node examples/asset-fixture/inspector.ts --client-timeline
node examples/asset-fixture/inspector.ts --client-timeline-html
node examples/asset-fixture/inspector.ts --client-channel
node examples/asset-fixture/inspector.ts --client-panel-html
```

On a machine with stable Rust and a native target toolchain (workspace minimum Rust 1.85; Linux CI also checks 1.85.1):

```sh
cargo +stable fmt --all -- --check
cargo +stable test --workspace --locked
cargo +stable clippy --locked --workspace --all-targets -- -D warnings
cargo +stable build --locked --release --workspace
```

For a clean isolated offline Linux rebuild with an already installed Rust 1.85.1 toolchain, use a new `CARGO_TARGET_DIR` and the corresponding `cargo` executable (or `cargo +1.85.1` with rustup). Run the format, workspace tests, Clippy, all-target check and release build with `--locked --offline` where supported; point both strict Node environment variables below at that new release directory. Do not substitute old binaries if any step fails.

Linux shell:

```sh
FLARE_REQUIRE_NATIVE=1 FLARE_SERVER_FIXTURE_BIN=target/release/flare-server node --test sdk/fixture/bundle.test.ts
FLARE_REQUIRE_NATIVE_CLIENT=1 FLARE_CLIENT_FIXTURE_BIN=target/release/flare-client-fixture node --test sdk/fixture/assets.test.ts
```

Windows PowerShell:

```powershell
$env:FLARE_REQUIRE_NATIVE = '1'
$env:FLARE_SERVER_FIXTURE_BIN = 'target/release/flare-server.exe'
node --test sdk/fixture/bundle.test.ts
Remove-Item Env:FLARE_REQUIRE_NATIVE, Env:FLARE_SERVER_FIXTURE_BIN
$env:FLARE_REQUIRE_NATIVE_CLIENT = '1'
$env:FLARE_CLIENT_FIXTURE_BIN = 'target/release/flare-client-fixture.exe'
node --test sdk/fixture/assets.test.ts
Remove-Item Env:FLARE_REQUIRE_NATIVE_CLIENT, Env:FLARE_CLIENT_FIXTURE_BIN
```

Use the exact checked-out commit's release binary; do not reuse an older artifact to claim exact-commit verification. Run the remaining smoke commands listed in the workflow and record hardware, commit and actual profile results separately from performance targets.

The native matrix additionally exercises `cargo +stable run --locked --release -p flare-server --example paced_profile -- 5 1024 --phases`. This is a short structural smoke, not a hardware-specific performance threshold. For meaningful local diagnosis run 300 or more ticks in each budget mode, record both layouts, counts of ≥25 ms work and scheduler overruns, phase percentile upper bounds and slow samples separately. Do not treat instrumented phase wall time as CPU attribution.

The deterministic output-pressure smoke `cargo +stable run --locked --release -p flare-server --example pressure_profile -- 12 1024` verifies exact skipped-generation counts, recovery against the actual latest acknowledged queued frame (or ordinary budget fallback), delta cap and final current views under 32 deliberately slow local consumers. Repeat with 120 ticks eager and budgeted for measurements; this is unpaced and excludes consumer encoding/application from tick work. It must not be interpreted as loss, bandwidth or deadline evidence for a network transport.

The matrix also runs `pressure_profile -- 35 eager 33` and `pressure_profile -- 70 1024 34` (same cargo prefix). The optional bounded drain interval exercises recovery just before and at/after the 32-tick expiry boundary. The host regression independently asserts age 31 versus 32 under both policies and confirms the next delta after recovery. Each profile asserts exact enqueue/dequeue and full-frame byte totals, one accepted/applied input per peer per tick, own authoritative state on current frames, decoded last-input sequence, empty queues after scheduled draining, exact recovery count and final coverage. No network or timing threshold.

The aggregate-budget smoke `cargo +stable run --locked --release -p flare-server --example host_profile -- 128 1024 65536` exercises the opt-in local cap in both original 128/10,000 layouts. It independently sums encoded frames including full frames, applies delivered views, verifies own state, and checks exact per-tick host accounting. All stable draining clients must receive a view within the conservative peer-count bound; measured gaps are printed, not a claim of fixed service latency or network throughput.

The paced aggregate-budget smoke `cargo +stable run --locked --release -p flare-server --example paced_profile -- 5 1024 --output-budget 65536 --phases` validates both layouts' host maxima against the cap and checks observed byte/frame counts against enqueued totals. Five ticks intentionally do not guarantee all clients receive their first view. Omit `--phases` and use 300 ticks for exact local tick-start-to-applied-view latency measurements. The fixed-memory summary/phase variants correlate accepted views through a 256-slot exact tick-start clock, retain only histogram and matched/unmatched totals and assert coverage, not per-frame arrival history.

Independent movement smoke `cargo +stable run --locked --release -p flare-server --example paced_profile -- 5 1024 --output-budget 65536 --fixed-input --phases` also checks exact planned input slot accounting, accepted/applied host counts and no backlog replay. The fixed clock is still driven by wall-clock elapsed time; deadline variation is explicitly reported, not hidden.

Independent keyframe allowance smokes: `cargo +stable run --locked --release -p flare-server --example host_profile -- 128 1024 262144 64185` and `cargo +stable run --locked --release -p flare-server --example paced_profile -- 5 1024 --output-budget 262144 --keyframe-budget 64185 --fixed-input --phases`. Both check actual full and aggregate bytes independently. The deterministic fixture additionally checks all stable peers' accepted views and service gaps. Unit/integration tests cover non-mutating deferral, same-tick recovery, valid and absent ACKs, continued delta service and rotation.

The confirmed-only adaptive staging regression compares the optimized path to independent ordered-map membership/own-record byte accounting and the full-sort candidate oracle across 48 deterministic states and seven spare budgets per state. The full-capacity tie test compares both scheduler paths as well. Both run in the existing native matrices alongside delayed ACK and virtual-impairment tests; no new hardware-dependent assertion is added.

`cargo +stable run --locked --release -p flare-server --example paced_profile -- 65 1024 --output-budget 262144 --keyframe-budget 128370 --fixed-input --oscillating --phases` exercises the new cyclic input and partial-window reporting in both native CI jobs. Pure tests verify 300-tick exact nearest-rank acceptance (three threshold misses pass, four fail), overflow/worst selection, nonzero starting tick, partial tail and empty stop; motion reversals and ideal repeated displacement are tested independently. Use 1,800 or more ticks for multiple complete windows; no real-time threshold is enforced by smoke CI.

Offline recovery catalog smoke: `cargo +stable run --locked --release -p flare-server --example recovery_profile -- 3`; run with `120` for the full periodic revision-count profile. The example exclusively creates its own temporary directory and original 10,000-entity world, verifies each published checkpoint and the newest selected state, preserves the interrupted pending name through inspection/recovery, then cleans up only its own fixture. The native integration tests exercise malformed/corrupt/mismatching/nonregular names, bounded scan, no fallback, CLI flags, pending preservation, full-size restore and direct symlinks on Unix. Both matrix jobs run the platform-appropriate tests; no filesystem timing threshold is imposed.

The existing native `checkpoint_profile` smoke now also measures 100 complete disjoint revision comparisons at 10,000 + 10,000 entities; confirms all 20,000 changes and exact ascending endpoints. New core oracles cover raw generation and position bit roundtrip, mixed/reverse/self comparisons and full disjoint capacity. The server CLI test proves bounded detail output and explicit entity selection, two-file validation, conflicts and no output before decode succeeds; hashes/bytes of source files remain unchanged. Cross-platform matrices run these tests without a hardware timing threshold.

The same smoke now also measures 100 offline spatial-correction preparations of 128 selected dynamic entities from a 10,000-total-entity synthetic world (9,999 saved non-player entities), using ordinary validated movement to change 129 entities. The exact candidate diff must be 128 modifications, with the additional moved entity and all other records preserved. New tests cover full 10,000 saved entities, selection errors and atomicity, lease generation fencing, current tick/high-water retention, preview and no-replace manual publication. No live mutation, storage transaction or timing threshold is part of this acceptance.

New native smoke `cargo +stable run --locked --release -p flare-server --example correction_bundle_profile -- 5` covers the maximum 991,144-byte envelope and 128 selected entities in two full 10,000-record captures. Use `100` for the measured profile. Unit and native integration tests verify exact embedded sources, sorted IDs, canonical replay, truncations and lengths, source corruption and valid-but-wrong candidate rejection; exclusive CLI, pending/collision preservation, inspection after original fixture source removal and exact candidate extraction. No network, external file discovery, live restoration or hardware threshold is involved.

New native smoke `cargo +stable run --locked --release -p flare-server --example correction_history_profile -- 3` exercises 16 maximum-size correction bundles in one 15,858,380-byte offline history, 10,000 records and 128 selected entities per correction. `-- 10` runs the measured repeat. Unit tests verify every ordinal/root/tip, stale/disconnected valid entries, truncation/length/count/overflow and cap preservation. CLI tests verify start/append no-replace, interrupted staging preservation, explicit extraction and complete replay even for root extraction. No timing threshold, live mutation or authenticated lineage is part of this acceptance.

The native accepted-view test captures the one-shot `--asset-view` through a bounded binary pipe, then asynchronously consumes `--asset-view-stream` stdout from an explicitly owned child with no shell or stdin. It requires one canonical raw record and four canonical length-prefixed records with identical final payload. The test-only supervisor requires exactly 364 bytes, four accepted records, empty stderr and a successful process close within ten seconds; failures terminate the child and allow one second for confirmed close. Only after success does the test explicitly apply the newest view and verify resource readiness. Both missing binary and pre-existing older fixture without the expected mode/contract fail the strict test locally as intended. On 2026-11-28, a clean Linux x86_64 Rust 1.85.1 release build passed the strict integration (87-byte one-shot, 364-byte stream) and verified-stage server activation; 184 Node tests including both native tests passed with zero skipped. The older artifact's 151-byte one-shot was not accepted and no assertion was relaxed. This is local evidence, not Windows or exact-head GitHub CI acceptance.

The optional independent history approval tests run with `node --test sdk/fixture/history-approval.test.ts`. The Node matrix covers canonical signature and bounded exact digest capture; native matrix jobs also set `FLARE_REQUIRE_NATIVE=1` and the fresh server binary, requiring full replay on the captured original FLH and rejection of separately approved corrupt bytes. Tests use only ephemeral local keys/fixtures and private temporary folders. No mandatory native trust enforcement, production authentication or performance threshold is claimed.

The same test file now exercises the `.flha` record and CLI workflow: canonical exact-byte roundtrip, malformed sizes/truncations/trailing bytes, independent pin and key, maximum byte bounds, regular file intake, native inspect before no-replace publication and on reopening, signed corrupt content rejected at replay, missing binary and cleanup. The two native history tests are mandatory in both fresh native matrix jobs. A pure byte-limit test uses an opaque envelope and does not claim full native replay of those bytes. No timing threshold or durability benchmark is asserted.

The existing strict history test file also exercises the offline transfer workflow: canonical independently signed destination permit and distinct keys/actors; exact native tip preview and CLI stage; valid signature on the wrong candidate, signed inconsistent history, mismatched scope, periodic name and collision rejection. The original test independently constructs expected exact FLW bytes, verifies source/record preservation and temporary cleanup. A separate full-capacity test constructs 16 exact native-validated correction entries with 128 selected entities per entry (15,858,380 FLH bytes), verifies and stages a 330,032-byte checkpoint with all 10,000 original non-player records. Both native matrix jobs require these tests with a fresh server. No authority activation, portability across real deployments or timing threshold is tested.

The native authority coordinator tests require exact local ticket/phase/scope and check old endpoint closure/queued input discard, dynamic generation fences, distinct new sessions and complete first views, fresh epoch on abort, foreign/stale/duplicate tickets, invalid destination and exhaustion, failed retained capture and 128/10,000 distributed/clustered handovers. New smoke `cargo +stable run --locked --release -p flare-server --example authority_profile -- 3` runs both layouts and repeated active/quiesced transitions with retained non-player parity and all fresh views. It imposes no timing threshold and does not claim global no-dual-authority or network reconnect acceptance.

The parked handover tests validate entire bounded independent-pin records and claim behavior, including injected publication failure before/after link, exact restored state and stale scope rejection, pending and consumed markers, wrong pin/corrupt input, same-directory competing threads and two independently spawned owned test binaries. The latter proves only one canonical local claim, not distributed fencing. New smoke `cargo +stable run --locked --release -p flare-server --example authority_recovery_profile -- 3` publishes and claims three maximum 330,092-byte original records, verifies all 10,000 non-player records and retained files, and cleans only its own temporary fixture. No timing threshold or power-loss guarantee.

The signed exact recovery fixture uses `cargo +stable build --locked --release -p flare-server --example authority_approval_fixture`, then runs `node --test sdk/fixture/authority-approval.test.ts` with `FLARE_REQUIRE_AUTHORITY_NATIVE=1` and matrix-specific `FLARE_AUTHORITY_FIXTURE_BIN`. The native test-only example generates original one/10,000-record FAH and receives captured approved bytes via bounded stdin; both commit/abort selected outcomes, SHA-256/Ed25519 and BigInt pin, after-verification file change and full native corrupt-check rejection before claim, repeated consumption rejection. Rust integration additionally covers exact claim/selected decision directly. No production signature enforcement, global lease or timing threshold is asserted.

The new native `authority_registry` tests cover canonical bounded FAR chain, exact expected head including last decision, invalid transition/native FAH, gap/pending/corrupt/foreign/direct symlink, cap, local concurrent same-epoch proposals, two separate recovery roots sharing one registry and stale finish. The strict Node/native approval fixture additionally carries the real SHA-256 of an approved maximum-size original FAH into the local registry, rejects a stale second root before claim and closes the finite host. `cargo +stable run --locked --release -p flare-server --example authority_registry_profile -- 4` is the bounded local smoke; full 128-record profile is reproducible. No global authority or timing threshold assertion.

The `authority_runtime` tests plus a deterministic unit test verify bounded attempts and exact age boundary, same-head resumption, queue pause, terminal endpoint closure on changed/pending head, wrong scope, and fresh registered recovery. `cargo +stable run --locked --release -p flare-server --example registered_runtime_profile -- 5` now runs three original capacity layouts (distributed, coincident, dense spread), validates every frame and acknowledges it; measures explicit refresh separately, with no performance assertion. No real network, continuous lease or global writer assertion.

ADR-115 adds three full-scan oracle tests for the dense refinement path: exact coincident prefixes with late own ID, mixed runs and signed zero; individual late-ID hysteresis membership at the 3D exit radius; and exact block partitions/selection at 10,000 entities through motion, negative and positive coordinates, elevations and dimensions. Sparse empty/range and dense multi-dimension tests additionally verify block storage. Run `cargo test --locked -p flare-sync`. The extended profile compares estimated encoded payload totals and verifies accepted views, not wire bandwidth or end-to-end latency.

ADR-116 adds two tests: exact bounded age map parity under overlapping/disjoint/sparse membership, full reset, reverse insertion and clearing; direct client history-tail presentation under eviction, stale/missing/malformed/over-capacity rejection and delta applied to the oldest retained baseline. Existing independent map/cost/cadence, delayed-ACK, keyframe deferral and resync tests remain unchanged. Reproduce full-capacity periodic-loss evidence with `cargo run --locked --release -p flare-sim --example impairment_profile -- 128 10000 120 1024` (all 128 converged in each layout; no overflow). Repeat local work/latency with `paced_profile 600 1024 --fixed-input --oscillating` and `--phases`; results are shared-host observations with persistent deadline misses, not real network or production acceptance.

ADR-117 adds independent 100-tick BTreeMap reconstruction parity (unordered/duplicate raw frames, older named baselines, overflow rejection) and exact bit-parity tests for the optional compatibility map, plus strengthens history eviction/presentation/cap tests. The two `client_history_profile -- 40 [map]` CI smoke commands cross the 32-entry history boundary in both access modes, verify every reconstructed record across 128 independent 512-entity views and include older-baseline and churn fixtures. Use 300 ticks for the recorded paired local profile. Tests do not change the wire decoder, server authority, or actual game integration.

ADR-118 adds three tests: exact local clock correlation and overwritten/negative observations, concurrent atomic ring wrap without mixed timestamp/tick, both paced summary APIs using actual world ticks and stopped runs. Existing `--phases` and `--summary` CI smoke modes assert every applied view is either matched or unmatched. Reproduce the longer local run with `paced_profile 3600 1024 --fixed-input --oscillating --phases` and the capped run `paced_profile 1800 1024 --output-budget 262144 --keyframe-budget 128370 --fixed-input --oscillating --phases`. Both are local concurrent consumers, not actual network or 72-hour acceptance. Histogram coverage and complete-window failures accompany all reported quantiles.

ADR-119 adds two independent reference tests: a partial spatial candidate batch below the intermediate partition threshold must still replace far IDs with later closer ones at the final cut, keeping own priority; direct batch updates verify exact state/age map parity at empty, sparse, threshold, dense and 512-entry edges. Existing mixed-cost/refund/negative-budget, confirmed/unconfirmed staging, hysteresis and full-capacity spatial oracle tests remain unchanged. Repeat `host_profile 300 1024` and `host_profile 300 eager` to compare exact aggregate encoded counts/limits, and repeat both longer paced profiles. No timing or wire acceptance asserted by tests.

ADR-121 adds exact scheduler period/deadline-boundary tests (including a one-nanosecond excess before reanchor) and independent miss-class, overflow, bounded top-eight and tie-order tests. Existing exact, summary and phase-smoke commands now assert the sum of the four exhaustive classes and the number of positive-excess observations equal actual scheduler overruns. Use `paced_profile 1200 1024 --fixed-input --oscillating --phases` and `paced_profile 600 1024 --output-budget 262144 --keyframe-budget 128370 --fixed-input --oscillating --phases` for the finite synthetic measurements. Compare count, excess and class with work and view delay; do not interpret the classes as hardware/OS cause or assume no misses in CI.

ADR-122 adds direct old-versus-new canonical-state conversion parity at nine cardinalities with three orders, strict unique ID order and bit-exact coordinates (including signed zero), in addition to spatial full-scan/ownership/hysteresis and adaptive byte-cost reference tests. Compare three alternating pairs per policy of `host_profile 300 1024` and `host_profile 300 eager`, then run `paced_profile 600 1024 --fixed-input --oscillating --phases` and the independently capped variant. Counts and encoded bytes must remain invariant for deterministic paired runs; timing results are observations, not CI thresholds.

ADR-123 adds warm/repeated query capacity and independent spatial-oracle tests with alternating dense/refined, isolated dimension and changed hysteresis membership. Shared-query and individual-wrapper replicas are compared over 40 ticks including full admission deferral/retry, delayed ACK expiry and resync, with exact snapshot and internal history/age equality. Existing host tests exercise the shared path under eager/adaptive output pressure, aggregate/keyframe budget rotation and recovery; same alternating unpaced pairs and finite paced examples as ADR-122. No numeric timing threshold in CI.

ADR-124 adds a direct indexed-diff offset test including unchanged, changed, inserted and removed records and both tails, plus compact candidate size on x86_64, reusable capacity at full/empty/sparse/full cardinality with different IDs and exact independent-map selection/age parity. Existing exhaustive mixed-cost and budget tests remain. Compare three alternating `host_profile 300 1024` and `300 eager` pairs, then `paced_profile 1800 1024 --fixed-input --oscillating --phases` and the independently capped variant. No hardware-specific CI timing assertion.

Fresh local Linux x86_64 ADR-124 verification (2026-11-30, Rust 1.85.1/Node 24.22.3): 280 Rust and 201 strict Node tests, 41 native and 19 Node smoke commands passed with no failures/skips; format, warning-denied Clippy, all-target check and release build passed. Full-capacity virtual impairment and longer paced/paired outcomes recorded in `performance.md`. Previous exact-head PR 46345122247 and push 46345117017 failed with null steps and no artifacts. Native Windows and green exact-commit CI still mandatory.

Fresh local Linux x86_64 ADR-123 verification (2026-11-30, Rust 1.85.1/Node 24.22.3): 278 Rust and 201 strict Node tests, 41 native and 19 Node smoke commands passed with no failures/skips; format, warning-denied Clippy, all-target check and release build passed. Full-capacity virtual impairment and paced/paired outcomes recorded in `performance.md`. Previous exact-head PR 46338966533 and push 46338960194 both failed with null steps and no artifacts. Native Windows and green exact-commit CI still mandatory.

Fresh local Linux x86_64 ADR-122 verification (2026-11-30, Rust 1.85.1/Node 24.22.3): 276 Rust and 201 strict Node tests passed, no failures/skips; format, warning-denied Clippy, all-target check, release build, 41 native and 19 Node smoke commands passed. Full-capacity virtual impairment and paced/paired outcomes recorded in `performance.md`. Previous exact-head PR run 46327617467 (including retry) and push run 46327612075 failed with null steps and no artifacts. Native Windows and green exact-commit CI still mandatory.

Fresh local Linux x86_64 ADR-121 verification (2026-11-30, Rust 1.85.1/Node 24.22.3): 275 Rust and 201 strict Node tests passed, no failures/skips; format, warning-denied Clippy, all-target check, release build, 41 native and 19 Node smoke commands passed. Full-capacity virtual impairment and paced outcomes recorded in `performance.md`. Previous exact-head run 46321141152 failed all four matrix jobs with null steps and no artifacts; native Windows and green exact-commit CI still mandatory.

Fresh local Linux x86_64 ADR-119 verification (Rust 1.85.1, Node 24.22.3): 272 Rust and 201 strict Node tests, zero failures/skips, 39 native and 19 Node smoke commands, format, warning-denied Clippy, all-target check and release build passed. Full-capacity virtual impairment and both longer paced runs recorded in `performance.md`. Previous exact-head GitHub Actions run 46310686409 failed all four matrix jobs without steps/artifacts; sampled log 404 BlobNotFound. Native Windows/exact-commit green CI still required.

Fresh local Linux x86_64 ADR-118 verification (2026-11-29, Rust 1.85.1, Node 24.22.3): 270 Rust and 201 strict Node tests, zero failures/skips; 39 native and 19 Node smoke commands, format, warnings-denied Clippy, all-target check and release build passed. Previous exact-head Actions run 46305054337 failed all four jobs without usable steps/artifacts; sampled log 404 BlobNotFound. Native Windows and green exact-commit CI remain required.

Fresh local Linux x86_64 ADR-117 verification (Rust 1.85.1, Node 24.22.3): 267 Rust and 201 strict Node tests passed, zero failures/skips; 39 native and 19 Node smoke commands, formatting, warning-denied Clippy, all-target check and release build passed. Full-capacity virtual impairment/prediction and 600-tick paced evidence are recorded in `performance.md`. Previous exact-head CI run 46298803845 failed four jobs without usable step/log data or artifacts. Green exact-commit Linux/Windows CI still required.

Fresh local Linux x86_64 verification (Rust 1.85.1, Node 24.22.3) for ADR-116: 265 Rust and 201 strict Node tests, zero failed/skipped; 37 native and 19 Node smoke commands, format, Clippy with warnings denied, all-target check and release build passed. Previous exact-head Actions run 46293292748 failed all four jobs with no step data or artifacts and a sampled 404 BlobNotFound log. Native Windows and green exact-commit CI remain unverified.

Fresh local Linux x86_64 verification (Rust 1.85.1, Node 24.22.3) on 2026-11-29: 263 Rust and 201 strict Node tests passed, zero failed/skipped; 37 native and 19 Node smoke commands, formatting, Clippy with warnings denied, all-target check and release build passed. Previous exact-head CI run 46288728879 failed all four matrix jobs with no steps or artifacts, sample log 404 BlobNotFound. Windows native evidence and exact-commit green CI remain mandatory.

Fresh local Linux x86_64 verification of ADR-114 on 2026-11-29 with Rust 1.85.1 and Node 24.22.3: 260 Rust tests, 201 strict Node tests, 37 native and 19 Node smoke commands passed with no failed/skipped tests; format, Clippy (warnings denied), all-target check and release build passed. Prior exact-head Actions run 46282342520 still failed all four jobs without usable step evidence. Native Windows CI and artifacts remain unverified.

## Independent native process fixture (ADR-125)

After the release workspace build set `FLARE_SERVER_FIXTURE_BIN` and `FLARE_CLIENT_FIXTURE_BIN` to the fresh binaries (with `.exe` on Windows), and `FLARE_REQUIRE_NATIVE=1`, `FLARE_REQUIRE_NATIVE_CLIENT=1`. Run `node --test sdk/fixture/pipe-transport.test.ts` and `node examples/transport-fixture/pipe-profile.ts 35`. Both native matrix jobs require these tests, including the supervised deadline for two waiting owned children; the Node-only matrix remains independent. The pure Rust transcript tests and record-reader tests run in the workspace suite. Local Linux x86_64 evidence on 2026-11-30: Rust 1.85.1, Node 24.22.3, format, 283 Rust tests, strict 205 Node tests, 41 native and 20 Node smoke commands, Clippy with warnings denied, all-target check and release build passed. No skipped tests. The previous head's push/PR runs 46351273992 and 46351278628 failed all jobs, without step evidence or artifacts; exact-head native Windows verification remains pending.

## Independent client replacement (ADR-126)

The existing strict pipe suite additionally checks two sequential native client processes with a single retained server (1+1, 16+17, 31+35 and 1,799+1,801 active ticks), invalid combined limits and a stalled negotiation deadline. The new smoke `node examples/transport-fixture/pipe-profile.ts 31 35` runs with the same fresh release executable paths in both native CI jobs. Rust tests verify a fresh full snapshot after exactly three suspended ticks, continued sequence and exact phase transcripts, missing/incompatible replacement offers, and compatibility-before-reattachment with old endpoint rejection. Local Linux x86_64 on 2026-11-30: Rust 1.85.1 and Node 24.22.3, 286 Rust and 206 strict Node tests, 41 native and 21 Node smoke commands, no skipped/failed tests; format, Clippy, all-target check and release build passed. Prior exact-head push/PR runs 46358318718/46358324728 failed all four matrix jobs with unavailable step/log evidence and no artifacts. Native Windows remains unverified.

## Supervised hard-stop recovery (ADR-127)

The two native CI matrix jobs also run `node examples/transport-fixture/pipe-profile.ts 31 35 --hard-stop` with fresh binaries. The strict pipe suite compares controlled hard-stop and graceful replacement at 1+1, 16+17, 31+35, and 1,799+1,801 active ticks, requiring one confirmed forced stop and exactly equal protocol byte/frame totals. Rust tests check that EOF/extra bytes cannot return success from the barrier, its exact diagnostic and command transcript, and interrupted final views cannot announce readiness. The supervisor also rejects invalid total limits, missing binary and an incorrect fixture role. Local Linux x86_64 verification on 2026-11-30 (Rust 1.85.1, Node 24.22.3): 287 Rust and 208 strict Node tests, no failed/skipped tests, 41 native and 22 Node smoke commands, format, Clippy, all-target check and release build passed. Previous exact-head push/PR runs 46363488030/46363493894 failed all four jobs, empty step metadata, unavailable log and no artifacts. Windows exact-head acceptance remains pending.

## In-flight input recovery (ADR-128)

Both native matrix jobs additionally run `node examples/transport-fixture/pipe-profile.ts 17 35 --input-cut` with fresh binaries. The strict suite compares ordinary replacement and in-flight input cut across 1+1, 16+17, 17+16, 31+35 and 1,799+1,801 active ticks; the server-produced totals must match, exactly one client view is withheld, and its independently expected record length is 66 or 91 bytes. Rust tests verify exact accepted prefix/command counters, pending prediction where initialized, error on barrier release and no marker when the earlier prefix is incomplete. Local Linux x86_64 (Rust 1.85.1, Node 24.22.3), 2026-11-30: 288 Rust and 209 strict Node tests with zero failures/skips, 41 native and 23 Node smoke commands, formatting, Clippy, all-target check and release build passed. Previous exact-head runs 46371188954/46371194992 failed all matrix jobs without usable step data/logs or artifacts. Native Windows and exact-head CI acceptance remain pending.

## Owned native server checkpoint restart (ADR-129)

Both native matrix jobs build the separate test-only `checkpoint_restart_fixture` example, set `FLARE_CHECKPOINT_RESTART_BIN` to its exact path and `FLARE_REQUIRE_CHECKPOINT_RESTART=1`, and run `node --test sdk/fixture/checkpoint-restart.test.ts` plus `node examples/transport-fixture/checkpoint-restart-profile.ts 9999`. Covers 2, 100 and 9,999 saved entities, one actual source-process hard stop, no session resurrection, fresh full view, saved dynamic state and lease generations, exact static record parity, preserved published/pending bytes, refusal of corrupt newest publication and output collision, EOF before requested stop, invalid counts and missing executable. Local Linux x86_64 (Rust 1.85.1, Node 24.22.3), 2026-11-30: 288 Rust and 212 strict Node tests, no failed/skipped tests, 41 native and 24 Node smoke commands, format, Clippy, all-target check and release builds passed. Previous exact-head push/PR runs 46379139152/46379148971 failed all matrix jobs without usable step/log data or artifacts. Native Windows remains unverified.

## Local combined checkpoint and character readmission (ADR-130)

Both native matrix jobs run `cargo +stable run --locked --release -p flare-server --example population_profile -- 128 10000`. Core tests cover canonical binary envelope, committed vs pending state, scope/checksum/length/record validation, combined count limits and no partial identity allocation on rejected join. Host tests cover immutable `.flwc` publication, wrong scope/mismatched account and character, ordinary admission reservation, duplicate connection failure preserving claim, unclaimed recapture, fresh full view and 128/10,000 complete readmission with reserved capacity. Local Linux x86_64 on 2026-11-30 (Rust 1.85.1, Node 24.22.3): 293 Rust and 212 strict Node tests, no failed/skipped tests, 42 native and 24 Node smoke commands, format, Clippy, all-target check and release builds passed. Prior exact-head push/PR runs 46387775308/46387783029 failed all four jobs without usable step/log evidence or artifacts. Native Windows and exact-head green checks remain pending.

## Scoped offline character lifecycle (ADR-131)

Both native matrix jobs also run `cargo +stable run --locked --release -p flare-server --example population_profile -- 128 10000 --logout-cycle`. The profile tests 128 permanent logouts and verifies two separate immutable checkpoints, exact committed positions and dimensions, fresh IDs and full views at each admission, preserved previous file and scoped capture after shutdown. Rust tests cover zero identity/scope, explicit active/suspended logout, dropped endpoint with pending input, grace expiry, resume within grace, old endpoint/ownership fencing and idempotent shutdown, unchanged unscoped behavior. Local Linux x86_64 (Rust 1.85.1, Node 24.22.3) on 2026-11-30: 296 Rust and 212 strict Node tests, no failures/skips, 43 native and 24 Node smoke commands, format, Clippy, all-target check and release builds passed. Prior exact-head push/PR runs 46397639388/46397648220 failed all jobs without usable step/log evidence or artifacts. Native Windows remains unverified.

## Background combined population checkpoints (ADR-132)

Both native matrix jobs additionally run `cargo +stable run --locked --release -p flare-server --example population_periodic_profile -- 5 2`. Tests cover a deliberately stalled worker with an immutable earlier captured roster, busy-skip accounting, shutdown drain, exclusive publication collision, wrong scope, pending exclusion, filename/tick mismatch, corrupt latest refusal and the bounded directory scan. The full local profile command uses `-- 300 30` for ten revisions in each 128/10,000 paced layout; all published and restored, but timing acceptance remains open (see performance evidence). Local Linux x86_64 on 2026-11-30 (Rust 1.85.1, Node 24.22.3): 299 Rust and 212 strict Node tests, no failed/skipped tests, format, Clippy (warnings denied), all-target check, release build, 44 native and 24 Node smoke commands passed. Prior exact-head push/PR runs 46406921183/46406934000 failed all four matrix jobs without usable steps/logs or artifacts; native Windows remains unverified.

## Native scoped population server CLI (ADR-133)

Both native matrix jobs additionally run `cargo +stable run --locked -p flare-server -- --population-scope 7 --ticks 3`. Four native integration tests cover direct and latest recovery across separate actual server processes, source/pending preservation and fresh local readmission; duplicate/mixed options, scope/tick bounds, invalid periodic flag combinations, manual output and pending collisions; wrong scope, corrupt latest and unrelated nonempty catalog rejection; exact 256-entry catalog capacity with accepted and rejected revision budgets. Local Linux x86_64 on 2026-11-30 (Rust 1.85.1, Node 24.22.3): 303 Rust and 212 strict Node tests with no failures/skips; format, Clippy (warnings denied), all-target check, release build, 45 native and 24 Node smoke commands passed. Previous exact-head push/PR runs 46416733924/46416746029 failed all four jobs without usable step/log evidence or artifacts; Windows remains unverified.

## Combined native process restart and readmission (ADR-134)

Both native matrix jobs keep building `checkpoint_restart_fixture` and requiring `FLARE_REQUIRE_CHECKPOINT_RESTART=1` for `sdk/fixture/checkpoint-restart.test.ts`. The test suite now runs the separate combined contract at 1, 3 and 128 characters with 9,872 non-player records, including active/suspended/offline capture, confirmed hard stop, exact saved/recovered positions, new sessions, full views, fresh input sequence and old ownership fencing. Tests reject invalid counts, absent binary, EOF barrier, bad newest revision, wrong count and repeated output, preserving earlier bytes. New smoke `node examples/transport-fixture/checkpoint-restart-profile.ts 128 --population`; previous FLW tests and profile unchanged. Local Linux x86_64 on 2026-11-30 (Rust 1.85.1, Node 24.22.3): 303 Rust and 215 strict Node tests, no failures/skips; formatting, Clippy with warnings denied, all-target check, release build, 45 native and 25 Node smoke commands passed. Prior exact-head push/PR runs 46424443300/46424454433 failed all four matrix jobs without usable step/log evidence or artifacts; Windows remains unverified.

## Moving population persistence phase summary (ADR-135)

Both native matrix jobs additionally run `cargo +stable run --locked --release -p flare-server --example paced_profile -- 30 1024 --fixed-input --oscillating --population-checkpoints --phases`. The existing population integration suite now tests the scoped summary's exact hook/copy sample counts, committed movement, skipped budget, view-clock correlation, scope/tick limit refusal and exclusive publication collision; existing ordinary persistence tests unchanged. Full moving profile at 600 ticks/layout validates every file, exact final roster, sample coverage, fresh readmission/full views. Local Linux x86_64 on 2026-11-30 (Rust 1.85.1, Node 24.22.3): 305 Rust and 215 strict Node tests, no failures/skips; format, Clippy with warnings denied, all-target check, release builds, 46 native and 25 Node smoke commands passed. Prior exact-head push/PR runs 46435610053/46435624435 failed all four jobs without usable step/log evidence or artifacts. Windows remains unverified.

## Compact exact spatial cell sorting (ADR-136)

Existing Rust CI test and deterministic/real-paced smoke matrix cover the compact private spatial index, plus two new unit tests for all signed 12-bit axis samples, unsigned dimension order and every admitted cell boundary with adjacent floats. Independent full-scan and shared-query parity checks continue to constrain exact membership. Alternating old/new 300-tick per-layout profiles compare deterministic aggregate encoded/event signatures, with an additional final-source repeat after a lint-only parentheses correction; 600-tick moving persistence profile also measured. Local Linux x86_64 on 2026-11-30 (Rust 1.85.1, Node 24.22.3): 307 Rust and 215 strict Node tests, no failures/skips; fmt, Clippy with warnings denied, all-target check, release builds, 46 native and 25 Node smoke commands passed. Prior exact-head push/PR runs 46447293710/46447313163 failed all four matrix jobs without useful step/log evidence or artifacts; Windows remains unverified. Timing stability remains open.

## Fused confirmed-only adaptive staging (ADR-137)

Existing native CI suites/profile matrix run the changed adaptive path. The expanded confirmed-only map oracle independently compares fused mandatory intersection/cost, all entity kinds and budget selection; new tests pin equal signed-zero bits, scratch clearing between observers and atomic mandatory fallback deferral/retry. Delayed ACK/mixed-cost reference, resync, adaptive parity, keyframe/backpressure and impairment tests unchanged. Local Linux x86_64 on 2026-11-30 (Rust 1.85.1, Node 24.22.3) passed 309 Rust and 215 strict Node tests, no skips/failures, format, Clippy (warnings denied), all-target check, release builds and 46 native / 25 Node smoke commands. Alternating deterministic and paced comparison results in docs/performance.md. Prior exact-head push/PR runs 46458729756/46458751167 failed all four jobs per run without useful step/log evidence or artifacts. Windows and sustained capacity acceptance remain open.

## Replication subphase profiling (ADR-138)

The profiled shared-query regression compares frames, confirmation/history and age state with the ordinary independent query across delayed ACKs, resync and same-tick keyframe admission retries; deferred attempts leave selection and frame timings exactly zero. The real-host regression checks equal tick reports/frames and the elapsed partition; fixed-summary regression checks histogram sample counts, residual, known maxima and size below 128 KiB. The existing phase and persistence CI smoke commands automatically exercise the detail output. Local Linux x86_64 2026-11-30, Rust 1.85.1/Node 24.22.3: 309 Rust tests, 215 strict Node tests, zero failures/skips, formatting, Clippy warnings denied, all-target check and release builds passed, 46 native and 25 Node smoke commands passed. Separate full-capacity virtual impairment (5% loss, jitter 0–250 ms, duplicates/reordering) converged 128/128 clients per layout, virtual accepted-view P99 133.333 ms, zero missing baselines and pressure. See docs/performance.md for finite paced results; no physical network or sustained capacity claim. Prior head `97f086e` push/PR runs 46470479637/46470493949 failed all four jobs per run, no step/log evidence or artifacts. Native Windows and exact-head CI remain open.

## Tick-local relevant-state allocation reuse (ADR-139)

New tests prove exact-capacity pointer reuse and signed-zero bit preservation, a sparse observer leaving dense scratch unconsumed, two real adaptive replicas reusing one temporary pointer with neither published state aliasing it, and eager full publication not consuming the scratch. Existing 40-tick shared-versus-independent query parity through ACK delay, resync, expiry and keyframe deferral/retry now additionally checks that the scratch has zero live records and capacity at most 512. The 128/10,000 immediate-ACK profiles have exact aggregate signatures across all old/new runs. The per-peer retired history storage alternative was tested but rejected after timing/CPU regressions; it is not present in the candidate. See docs/performance.md for both experiments and paced persistence evidence. Prior exact-head `ee1217c` push and PR runs 46480008486/46480022570 failed all four jobs each without step details, log (404 BlobNotFound) or artifacts. No Windows/native CI acceptance or merge.

Final local Linux x86_64 on 2026-11-30, Rust 1.85.1 / Node 24.22.3: 311 Rust and 215 strict Node tests passed with zero failures/skips. Format, Clippy warnings denied, all-target check, release builds, 46 native and 25 Node smoke commands passed. Separate 128/10,000 virtual impairment repeated 128/128 convergence per layout, virtual accepted-view P99 133.333 ms, no missing baseline or queue pressure. Native Windows and real network remain unverified.

## Opt-in resident-memory sampling (ADR-140)

Three new local tests cover exact Linux status parsing (missing, duplicate, malformed and overflowing values), timestamped fixed-space aggregation across failed samples and skipped 10-second windows, and worker disconnect/join or explicit unsupported platform. CI's existing eager summary and moving population-checkpoint phase smokes now enable `--memory` on both native OS matrix entries; Linux reports observed/unavailable sample coverage and Windows reports `unsupported_platform`, never a synthetic zero. Reads use a fixed self-process path and bounded size on a dedicated thread, not the authoritative tick. Prior exact-head `4b32112` push/PR runs 46491500864/46491511742 failed all four jobs each without steps, sampled log 404 BlobNotFound, zero artifacts. Native CI and Windows artifact acceptance are still open.

Final local Linux x86_64 on 2026-11-30, Rust 1.85.1 / Node 24.22.3: 314 Rust and 215 strict Node tests, zero failures/skips; format, Clippy warnings denied, all-target check, release builds, 46 native and 25 Node smoke commands passed. The full 3,600-tick/layout moving checkpoint run verified 240/240 files; all 24 complete 300-tick windows meet P99 criterion, six deadline overruns remain. 120/121 valid RSS samples and zero unavailable; dense last window only one sample. Separate virtual impairment repeated 128/128 convergence per layout at 5% loss and 0–250 ms jitter, virtual accepted-view P99 133.333 ms, zero baseline misses/pressure. See docs/performance.md for measurements and limits.

## Isolated layout selection and closed RSS window (ADR-141)

Two additional deterministic tests cover strict summary-only layout/memory arguments (default both, either option order, exact selection, rejection of duplicate/unknown/missing values) and preserving the most recent closed observed RSS window across a one-sample terminal window and later failed read. The prior fixed-space memory-summary regression now checks the closed output on missing-read rollover too; summary remains below 512 bytes. Two native matrix smoke commands invoke single distributed and single clustered layouts, covering both summary and moving-checkpoint phase modes without changing the existing default smoke commands. Prior exact commit `be9a247` push/PR 46503510931/46503524186 failed all four jobs each without steps, sampled log 404 BlobNotFound and zero artifacts; native Windows and exact-commit CI remain open.

Final local Linux x86_64 on 2026-11-30, Rust 1.85.1 / Node 24.22.3: 316 Rust and 215 strict Node tests passed with zero failures/skips. Format, Clippy warnings denied, all-target check, release builds, 48 native and 25 Node smoke commands passed. Two fresh isolated 3,600-tick/layout processes emitted exactly one layout each and verified 240/240 files; 23/24 complete 300-tick windows meet P99 criterion, 12 dense deadline overruns. RSS last closed windows each ten samples; no missing reading. A separate virtual impairment run again converged all 128 clients in each layout at 5% loss and 0–250 ms jitter, virtual accepted-view P99 133.333 ms, zero baseline misses/pressure. See docs/performance.md for complete finite evidence and limits.

## Optional negotiated local owned movement (ADR-142)

New codec/record regressions pin the 40-byte type-5 representation, validation and exact lengths, all fragmentation splits, core-only prefix rejection before allocation, optional/mandatory capability acceptance and legacy fallback. Framed local integration verifies authoritative motion observed by separate clients, wrong-session and stale-generation/replayed inputs rejected by the existing writer, revoked ownership, core-only closure, resume renegotiation, bounded pending retry and stale retained bytes after a generation change. The finite core-pipe regression confirms an optional offer receives a core-only answer and a required offer fails before output. Existing default pipe/native integration, snapshots, impairment and pressure profiles remain unchanged. Prior exact head `71b824a` push/PR 46513397832/46513408841 failed all four jobs each without steps, sampled log 404 BlobNotFound and no artifacts. Native Windows and real transport remain open.

Final local Linux x86_64 on 2026-11-30, Rust 1.85.1 / Node 24.22.3: 326 Rust tests (ten additional), 215 strict Node tests, zero failures/skips; format, Clippy warnings denied, all-target check, release builds, 48 native and 25 Node smoke commands passed. Separate original core-path 128/10,000 virtual impairment profile again converged all 128 clients per layout at 5% loss and 0–250 ms jitter, virtual accepted-view P99 133.333 ms, zero baseline misses/pressure. This is not a new owned-input loss profile, physical network or sustained performance result.

## Paired authoritative local lease metadata (ADR-143)

New regressions cover empty/max canonical lease view codec and bounds, explicit optional capability and record shape, recipient isolation and complete list replacement after transfer/expiry, exact advertised membership exclusion, atomic two-slot FIFO/backpressure, combined payload cap and fair deferral (optional fallback/required rejection), adaptive position versus authoritative sequence mismatch, fresh resume and a full 128-player/10,000-entity three-tick paired fixture. Client tracker rejects stale/mismatched/invalid or regressing metadata and hides older lists once accepted snapshots advance. The existing pipe regression also checks both optional bits declined/required bits rejected. Prior exact head `b65af1d` push/PR 46523548770/46523557379 failed all four jobs each without steps, sampled log 404 BlobNotFound and zero artifacts; native Windows and real transport remain open.

Final local Linux x86_64 on 2026-12-01, Rust 1.85.1 / Node 24.22.3: 336 Rust tests (ten additional), 215 strict Node tests, zero failures/skips; format, Clippy warnings denied, all-target check, release builds, 48 native and 25 Node smoke commands passed. The full-capacity paired fixture had 128 deliveries/tick for three ticks, each with exactly one scoped 50-byte lease view, 6,400 metadata payload bytes/tick and no pressure/rejection; exact snapshot-plus-metadata accounting matched each tick. Separate original core-path virtual impairment again converged all 128 clients per layout, virtual accepted-view P99 133.333 ms at 5% loss and 0–250 ms jitter, zero baseline misses/pressure. No new owned metadata impairment or elapsed capacity benchmark claimed.

## Committed owned pose and prediction (ADR-144)

Six additional Rust regressions cover maximum/empty pose codec and exact pairing, capability dependency and fragmented records, fallback/required rejection under the combined budget, atomic triplet FIFO/pressure, the adaptive delayed snapshot versus committed pose at the applied sequence, and 128/10,000 original synthetic scoped triplets. The single-entity predictor regression covers accepted view/pair matching, aligned replay, expiry, generation reset, omission, regressing generation and same-generation reappearance with sequence high-water/duplicate estimated tick. Core-only native pipes still decline all optional ownership extensions. Prior exact head `559d9159a4988804b4adb1c54a970b51a48ee094` push/PR 46534466289/46534473140 failed all four jobs each without steps, sampled log 404 BlobNotFound and no artifacts; root cause remains undiagnosed.

Local Linux x86_64 on 2026-12-01: 342 Rust and 215 strict Node tests, zero failures/skips; format, Clippy warnings denied, all-target check, release builds, 48 native and 25 Node smoke commands passed. Three-tick full-capacity original synthetic fixture: 128 pose deliveries/tick, each one 42-byte pose and one 50-byte lease view, 5,376 pose and 6,400 lease payload bytes/tick, zero rejection/pressure, exact snapshot-plus-sidecar accounting. Separate core-path virtual impairment repeated 128/128 convergence per layout at 5% loss and 0–250 ms jitter, virtual accepted-view P99 133.333 ms with zero baseline misses/pressure. No new owned-pose impairment, physical network, elapsed capacity or native Windows result.

## Complete owned-sync virtual impairment (ADR-145)

Prior exact head `c21e65f84b0d349d03537e52b11b797589506ab5` passed all four Linux/Windows jobs in PR 46543987771 and push 46543960840; six non-expired native artifacts each. The new profile adds deterministic repeat-equality in both small layouts, full-capacity release smoke on both platform matrices, exact conservation of virtual records/bytes and host payload accounting. Original local Linux: 344 Rust tests and 215 strict Node tests, zero failures/skips, format, warning-denied Clippy, all-target check, release builds, 50 native and 25 Node smoke commands passed.

The 128/10,000 profile (120 movement + 60 settle + 17 expiry ticks; adaptive 1,024-byte delta limit) in each layout produced 25,216 downstream complete triplets, 1,260 lost (~5%), 653 duplicate copies, 24,353 delivered and 256 still pending at finite stop. Upstream: 33,586 records offered, 1,683 lost, 908 duplicate copies, 32,544 delivered and 267 pending. Both layouts: 10,698 accepted snapshots, 13,655 stale, zero missing baselines or resync requests, 128 initialized and 128 replaced generations, 3,874 nonzero corrections, 22,412 replayed and 22,888 discarded input observations, 11 maximum pending inputs; 128/128 settled and expired. Repeated empty lease observations count toward the report's `retired` counter, not unique clients; `expired_clients` is the distinct final acceptance. No pressure or overflow. All exact byte balances include the pending tails rather than silently discarding them from accounting.

In the timed Linux run, elapsed host-only tick P50/P95/P99/max was 0.516/0.831/0.929/1.011 ms distributed, 4.619/5.918/8.497/8.747 ms coincident; virtual accepted-view delivery age P50/P95/P99/max was 0/66.667/133.333/133.334 ms both. Logical downstream offered bytes 3,888,525/32,228,875 (37.01/306.75 kbit/s average per client over 197 virtual ticks), upstream 1,221,032 bytes per layout (~11.62 kbit/s/client). Maximum queued logical payload per individual upstream/downstream link was 348/2,080 bytes distributed and 348/77,646 bytes coincident. The combined sequential release process peak RSS was 85,940 KiB via Linux child `getrusage(RUSAGE_CHILDREN).ru_maxrss` (one child, both layouts). Timings exclude framing, link delivery, client reconciliation, setup and shutdown; no physical wire throughput, production hardware or sustained-memory result. This verifies the synthetic complete-triplet impairment model only. Explicit owned baseline outage/resync and reconnect remain open.

Exact ADR-145 head `2fcf9b52b7f1da567b306763bf16adce8a35a662` (push 46550136760 / PR 46550143465) reached stable Rust warning-denied lint but the increment immediately before a terminal unexpected ingress-backpressure panic triggered a new compiler unused-assignment diagnostic. Remove the unreachable result counter from the owned-only report; the fixture still fails immediately on ingress pressure. No limit changes or lint suppression. Repeat exact-head CI before merge.

After that fix, local 344 Rust tests, format, warning-denied Clippy, all-target check and release build passed again. The full-capacity profile reproduced the exact deterministic report in both layouts (excluding the removed redundant field). Elapsed host-only P50/P95/P99/max was 0.515/0.765/1.032/1.068 ms distributed and 4.817/7.139/9.010/41.335 ms coincident. The latter single shared-host outlier exceeds a 30 Hz interval; this remains short local evidence, not sustained deadline acceptance.

Exact corrected head `8fcf02089370a1da33cb3d5a524237b7365b927c` passed [PR run 46550455359](https://github.com/Xivonaut/flaremp/actions/runs/46550455359) and [push run 46550449612](https://github.com/Xivonaut/flaremp/actions/runs/46550449612), four green jobs each, including the full-capacity owned profile on both native platforms. Each lists six expected non-expired native artifacts with nonzero size and SHA-256 metadata. PR #4 was conflict-free, head/base unchanged, and merged at `de296b3d5fe35647f4eda52380a86f10f39c9698`. This is the verified bounded synthetic impairment submilestone, not the whole M04 production gate.

The next branch adds `owned_pose_resync_recovers_discarded_client_baseline_without_replaying_old_pose`: four original host ticks, actual negotiated local records, explicit client baseline-cache loss, missing-baseline rejection, retained pending prediction, explicit resync and full matched pose reconciliation, delayed old triplet rejection and resumed input on the same lease generation. Targeted local test and all 345 Rust tests passed, with format, warning-denied Clippy, all-target check and release build. No production or Node source changes. This is not a reconnect or a sustained virtual outage profile.

## Owned virtual baseline and endpoint recovery (ADR-146)

Prior exact `54803cac3fb6f2699343c5a274d1a3df7d342ce2` passed PR 46551502405 and push 46551478528, all four Linux/Windows jobs and six valid native artifacts each. The new opt-in scenario adds the deterministic repeat-equality regression and a full-capacity native matrix smoke. Local final Linux: 346 Rust and 215 strict Node tests, zero failures/skips, format, warning-denied Clippy, all-target check, release builds, 51 native and 25 Node smoke commands passed.

Both original 128/10,000 layouts: 197 virtual ticks, cache reset at tick 40, renewal at 60, disconnect at 90 and resume at 93. 128 cache resets/recovered, 128 resumed/ready, 128 converged/expired; 620 missing baselines, 160 resync requests, max 10 ticks cache recovery and 5 ticks endpoint recovery (includes suspension). 10,117 accepted triplets, 12,499 stale; 256 initialized, 128 replaced, peak 11 pending inputs, 518 discarded on replacement. Exact old-queue disposal: 601 upstream and 497 downstream records; 22,172 upstream bytes, 81,127 / 554,652 distributed/coincident downstream bytes. Each layout offered 31,927 upstream (1,594 lost, 862 duplicated, 30,399 delivered, 195 pending, 601 fenced), 24,832 downstream (1,242 lost, 643 duplicated, 23,236 delivered, 500 pending, 497 fenced). Zero overflow or host pressure; unexpected ingress pressure fails the fixture. Byte reconciliation includes 12 bytes of framing per triplet and all fenced/pending tails.

Final timed run: host-only P50/P95/P99/max 0.482/2.197/4.469/15.428 ms distributed and 4.620/7.921/16.726/19.362 ms coincident. Virtual accepted-view P50/P95/P99/max 0/66.667/133.333/133.334 ms both; recovery exceeds a single record's delay because full resync is a multi-step lifecycle. Downstream logical offered bytes 4,101,931 / 55,961,281 (39.04 / 532.63 kbit/s/client averaged over virtual time); upstream 1,156,860 bytes (11.01 kbit/s/client) each. Final sequential child process Linux peak RSS 86,148 KiB; prior run before additional identity/pose assertions had identical deterministic counters, P99 0.898/7.317 ms, peak RSS 192,868 KiB. Distinct shared-host observations, not a sustained guarantee. Peak queue logical downstream bytes per link 2,496/77,646. These are not physical wire rates, network reconnect timings or production authentication; synchronized recovery bursts under explicit aggregate keyframe/output caps are the next gate.

Exact ADR-146 head `cd7aad8e53614ac2fba74889305e3fb9ca7ea862` passed [PR run 46557818238](https://github.com/Xivonaut/flaremp/actions/runs/46557818238) and [push run 46557810227](https://github.com/Xivonaut/flaremp/actions/runs/46557810227), four green jobs each, including both native full-capacity recovery profiles. Each lists six expected non-expired native artifacts with nonzero size and SHA-256 metadata. PR #5 was clean, head/base unchanged, and merged at `2da24d625be5bfe006a52484ced345af7438348b`. The bounded local baseline and endpoint recovery submilestone is verified; production network, paced sustained acceptance and explicit aggregate recovery burst caps remain open.

Next branch: `simultaneous_owned_resync_rotates_under_independent_output_and_keyframe_caps` runs eight dense local framed clients plus 600 original static entities, two explicit aggregate caps and one maximum full-frame keyframe allowance. It verifies independent aggregate/keyframe deferral, initial and simultaneous resync full triplets for every participant within a finite 16-tick polling bound per cycle, exact host payload accounting, recipient and pose equality, no queue pressure. Targeted local test and all 347 Rust tests passed, with format, warning-denied Clippy, all-target check and release build. No production or Node source changes. The full impaired recovery-storm profile is not yet implemented.

## Capped simultaneous owned recovery (ADR-147)

Prior exact `f7f3ba71aa60c8a7b558f4b224ceddc2bfcf90f3` passed PR 46558819500 and push 46558796391, all four Linux/Windows jobs and six valid native artifacts each. The new small 8/616 deterministic repeat tests exercise one and two maximum-triplet aggregate allowances and one maximum full-frame allowance; the full capacity native matrix smoke uses both explicit caps. Final local Linux: 348 Rust and 215 strict Node tests, zero failures/skips, format, warning-denied Clippy, all-target check, release builds, 52 native and 25 Node smoke commands passed.

The original 128/10,000 scenario uses 257 finite virtual ticks (180 movement + 60 settle + 17 expiry, including three suspended ticks), 1,024-byte adaptive delta limit, 150,000 aggregate and 102,696 full-keyframe logical payload bytes/tick. Both layouts: 128 initialized, 128 cache resets/recovered, 128 resumed/ready, 128 converged/expired; no overflow or host pressure. Distributed: 32,512 host triplets, zero deferrals, 254 enqueues/client, max consecutive deferral 0, peak aggregate/keyframe 50,562/38,786 bytes. Coincident: 18,383 host triplets, 11,765 aggregate plus 2,364 keyframe deferrals, 141–175 enqueues/client, maximum 15 consecutive active deferrals, peak aggregate/keyframe 121,096/102,696 bytes. Both exactly sum to 32,512 active opportunities. Full output/keyframes within configured limits every tick; no deferred opportunity is counted as a dropped packet or an ACK.

Distributed/coincident max initial/cache/rebind accepted-view ticks 5/11/7 and 23/33/25, missing baselines 624/451, resync requests 160/138, stale endpoint queue records fenced 947/824. Virtual accepted-view P50/P95/P99/max 0/66.667/133.333/133.334 ms and 0/133.334/266.666/266.667 ms. The latter includes integer polling after the 250 ms maximum scheduled delay. Offered downstream logical bytes 5,428,561/22,459,097 (39.61/163.86 kbit/s/client over 257 virtual ticks), upstream 1,538,020/1,295,944 (11.22/9.45 kbit/s/client). Peak queued logical downstream bytes per link 2,496/64,705; maximum pending predicted inputs 10/22. Exact conservation includes 12 bytes framing per triplet and loss, duplicates, pending, fenced and overflow records/bytes.

Final local host-only P50/P95/P99/max 0.494/0.678/0.848/0.908 ms distributed and 3.076/4.137/5.072/6.526 ms coincident. Sequential child process Linux peak RSS 83,256 KiB. Earlier run reproduced deterministic counters with P99 1.458/9.806 ms. Same 257-tick uncapped reference dense peak aggregate/keyframe 1,654,912/1,643,136 bytes, downstream offered 71,388,511 bytes, 254 enqueues/client, max cache/rebind 11/7 ticks and virtual P99 133.333 ms. The cap reduces dense logical peak output 92.68% and total offered bytes 68.54%, at lower cadence and longer recovery; not equivalent freshness or physical wire savings. No elapsed comparison guarantee; shared host, unpaced local runs, no physical network or sustained memory/deadline evidence.

Exact ADR-147 head `59ec893be8f13b367afb76f3c89e41d68d780119` passed [PR run 46566399852](https://github.com/Xivonaut/flaremp/actions/runs/46566399852) and [push run 46566394768](https://github.com/Xivonaut/flaremp/actions/runs/46566394768), four green jobs each, including both native full-capacity capped recovery layouts. Each lists six expected non-expired native artifacts with nonzero size and SHA-256 metadata. PR #6 was clean, head/base unchanged, and merged at `3b63891d3a89fd1f75a06e2c1372926491073cc1`. The finite capped recovery submilestone is verified; sustained and production acceptance remain open.

## Paced finite owned recovery precursor (ADR-148)

The new paced/unpaced parity test checks exact deterministic report equality, 137 measured loop samples and minimum elapsed schedule for two original clients. The original host scheduler is reused, including no catch-up after an overrun. Both layout selector smoke modes are in the native matrix; invalid and duplicate trailing selection rejected locally. Final local Linux: 349 Rust and 215 strict Node tests, zero failures/skips, format, warning-denied Clippy, all-target check, release builds, 54 native and 25 Node smoke commands passed. Six full-capacity 257-tick paced samples (initial sequential pair plus two fresh processes per layout) reproduce every deterministic ADR-147 counter, including 128/128 recovered, resumed, converged and expired, no pressure. Elapsed timings deliberately differ.

| Layout / run | Host P50/P95/P99/max ms | Full-loop P50/P95/P99/max ms | Deadline overruns | Elapsed s | Peak RSS KiB |
|---|---:|---:|---:|---:|---:|
| Distributed, sequential | 0.965/2.475/16.717/49.662 | 1.292/3.684/40.543/72.415 | 3 | 8.695 | combined 265,040 |
| Coincident, sequential | 4.155/7.931/40.497/100.477 | 4.844/10.415/65.040/137.615 | 5 | 8.961 | combined 265,040 |
| Distributed, isolated 1 | 1.107/1.633/6.579/9.387 | 1.519/2.684/13.529/17.192 | 0 | 8.534 | 8,448 |
| Distributed, isolated 2 | 0.986/1.857/7.092/10.499 | 1.390/2.485/17.286/35.311 | 1 | 8.571 | 8,448 |
| Coincident, isolated 1 | 4.633/8.548/11.676/24.483 | 5.505/13.563/15.654/46.565 | 1 | 8.586 | 82,984 |
| Coincident, isolated 2 | 4.018/7.418/12.694/13.578 | 4.735/10.019/14.684/19.890 | 0 | 8.538 | 82,984 |

Max deadline excess ms sequential 39.699/104.758, isolated distributed 0/2.335, coincident 14.091/0. Linux child peak RSS via fresh `getrusage(RUSAGE_CHILDREN).ru_maxrss` per isolated run, or combined sequential process; not a sampled memory trend. Host P99 exceeds 25 ms in the initial coincident run; nonzero full-loop deadline overruns occur even in isolated runs. Do not mark sustained timing/72-hour or memory stability accepted. Virtual latency remains tick-based; wall-time rebase and full-loop samples are not physical network measurements. Longer repeated runs with isolated bounded RSS windows and phase evidence remain next.

### Paced repeated recovery increment (ADR-148)

Local sequential fresh processes, Linux x86_64 shared host, Rust 1.85.1 release, 128/10,000, 180 moving + 60 settle + 17 expiry, adaptive 1,024-byte delta target, `--paced-budgeted-recovery --layout distributed|clustered --repeat 6 --memory`. Across 3,084 paced ticks, all 12 cycles satisfy 128/128 cache recovery, rebind, convergence and expiry; exact report parity within each layout; all ADR-147 caps, deferral and conservation assertions pass. No logical overflow or host backpressure. Every cycle measures 257 samples. Host and loop times in milliseconds, elapsed includes pacing (excludes world setup). All results retained, including the two misses.

| Layout/cycle | Host P50/P95/P99/max ms | Loop P50/P95/P99/max ms | Overruns | Elapsed s |
|---|---:|---:|---:|---:|
| Distributed 1 | 0.959/1.622/2.759/3.312 | 1.310/2.440/3.337/7.003 | 0 | 8.535 |
| Distributed 2 | 0.964/1.392/2.920/4.128 | 1.290/2.027/7.097/9.084 | 0 | 8.535 |
| Distributed 3 | 0.886/1.168/1.556/3.882 | 1.201/1.603/2.341/6.746 | 0 | 8.535 |
| Distributed 4 | 0.963/1.293/1.576/1.879 | 1.291/1.778/1.920/2.121 | 0 | 8.535 |
| Distributed 5 | 0.979/1.259/1.680/2.500 | 1.336/1.722/2.264/2.925 | 0 | 8.535 |
| Distributed 6 | 0.941/1.307/2.161/6.952 | 1.276/1.857/3.294/10.246 | 0 | 8.534 |
| Coincident 1 | 4.174/7.330/9.891/11.072 | 4.846/10.917/12.371/13.367 | 0 | 8.538 |
| Coincident 2 | 3.875/6.424/8.586/15.976 | 4.411/7.675/12.143/27.538 | 0 | 8.540 |
| Coincident 3 | 4.192/7.039/14.148/29.601 | 4.846/9.705/16.941/40.419 | 1 | 8.580 |
| Coincident 4 | 3.779/6.493/8.086/8.163 | 4.457/8.256/11.314/19.611 | 0 | 8.538 |
| Coincident 5 | 3.800/7.076/12.463/17.880 | 4.315/10.099/13.682/27.880 | 0 | 8.538 |
| Coincident 6 | 3.993/7.449/9.835/32.355 | 4.580/9.673/12.971/50.772 | 1 | 8.589 |

| Worst deadline | Excess ms | Lag/pre/host/post ms | Host commands/sim/index/replication ms |
|---|---:|---:|---:|
| Coincident 3 tick 246 | 7.924 | 0.838/7.420/29.601/3.397 | 6.276/0.032/4.914/18.373 |
| Coincident 6 tick 185 | 17.592 | 0.152/16.012/32.355/2.405 | 5.439/0.026/7.723/19.127 |

Dominant miss counts lag/pre/host/post = [0,0,0,0] distributed; [0,0,2,0] dense. Per-cycle P99 phase arrays are independent; do not sum them. Attribution is elapsed, not causal. Observed process RSS windows (KiB), sampler on separate worker, 52 successful samples and zero unavailable in each process; window 0 and 4 each have 10 samples, final window 5 has 2. Intermediary windows not retained by design.

| Layout | First/last sample | Overall min/max | First window min/max | Last closed window min/max | Partial final window min/max |
|---|---:|---:|---:|---:|---:|
| Distributed | 1,816/6,448 | 1,816/6,612 | 1,816/6,432 | 6,152/6,552 | 6,444/6,448 |
| Coincident | 1,788/83,180 | 1,788/83,612 | 1,788/81,156 | 39,872/76,172 | 59,996/83,180 |

RSS includes world recreation and allocator retention; these ~51-second observation periods are not proof of a stable memory trend or a long-lived world. New test covers stable attribution tie-break; paced/unpaced parity test checks one attribution per missed deadline and worst-tick consistency. Native matrix uses two full-capacity cycles per layout with exact parity and RSS diagnostic (unsupported outside Linux). Target P99 met in all current cycles, but earlier failures and two actual dense misses remain documented. Dedicated sustained 30 Hz, continuous-world recovery, 72-hour and physical network acceptance remain open.

Seven invalid CLI combinations rejected locally: repeats without a layout, memory outside paced mode, counts 0/13, and duplicate repeat, memory or layout flags. The first Clippy run identified test-module placement (`items_after_test_module`); moving the test module to the end of the file resolves the lint without suppression. Final local format, 350 Rust tests, warning-denied Clippy, all-target check, release builds, 215 strict Node tests, all 54 native and 25 Node smoke commands passed with no test failures or skips.

ADR-148 exact-head acceptance: `96a28ef13ed222f3185f3e2c5fa0113f4b693ed3` passed [PR 46573554551](https://github.com/Xivonaut/flaremp/actions/runs/46573554551) and [push 46573549384](https://github.com/Xivonaut/flaremp/actions/runs/46573549384), eight green jobs with six expected native artifacts per run (non-expired, nonzero archives, SHA-256 metadata). PR #7 merged with clean unchanged head/base at `be309c48f3efaa1d53c84d3b425c6416ab454841`. Only the finite diagnostic increment is accepted, not sustained timing or memory stability.

ADR-149 follow-up begins with nested replication attribution and worst-tick workload counters. Local format, 351 Rust tests (0 failed/skipped), Clippy, all-target check and release example build passed. Initial one-cycle-per-layout sequential isolated 128/10,000 observations (same original scenario, 257 ticks): host P99 4.081/15.066 ms, loop P99 4.938/21.408 ms, 0/1 overruns. Dense cycle tick 24 had 41.228 ms excess, 50.195 ms host and 46.849 ms inclusive replication; relevance/staging/selection/frame/enqueue/residual 10.206/18.915/3.875/5.992/5.310/2.550 ms. 56 deliveries, 72 aggregate deferrals, 0 keyframe deferrals; aggregate/keyframe payload 109,124/51,348 bytes within caps. Both reports preserve all deterministic ADR-147 outcomes. This initial observation does not identify a causal CPU bottleneck or establish sustained performance. Matched longer repetitions, actual outlier investigation and any evidence-backed optimization remain to be completed before this submilestone can be accepted.

### ADR-149 repeated full-capacity replication-tail evidence (2026-12-01)

Measured the exact working source at `b6d4dbf215e48ead1cdc7d6680abe7a017f890a3` (prior draft head) in an original local fixture: Rust 1.85.1 release, shared Linux x86_64, 9 logical processors available, CPU model unavailable. Two sequential isolated processes, 12 fresh-world cycles per layout, 257 paced ticks per cycle, 3,084 ticks/layout (6,168 total). Command: `owned_impairment_profile 128 10000 180 1024 --paced-budgeted-recovery --layout distributed|clustered --repeat 12 --memory`; replace the layout with one literal per invocation. Both exit successfully with exact repeated report parity, including a separate unpaced full-capacity reference per layout. All cycles recover all 128 clients, reconnect, converge and expire; all budget, fairness and conservation assertions pass. Timing is wall-clock including profiling, not CPU-time or physical-wire latency.

| Layout/cycle | Host P50/P95/P99/max ms | Loop P50/P95/P99/max ms | Replication subphase P99 ms (rel/stage/select/frame/enqueue/residual) | Misses |
|---|---:|---:|---:|---:|
| Distributed 1 | 1.025/1.385/2.691/3.313 | 1.379/1.820/3.479/3.939 | 0.306/0.175/0.067/0.073/0.152/0.148 | 0 |
| Distributed 2 | 0.997/1.261/3.892/5.034 | 1.320/1.698/8.650/16.640 | 0.423/0.148/0.104/0.054/0.190/0.115 | 0 |
| Distributed 3 | 0.917/1.277/2.375/6.171 | 1.215/1.770/4.651/8.854 | 0.347/0.122/0.068/0.100/0.224/0.142 | 0 |
| Distributed 4 | 0.991/1.419/2.320/5.451 | 1.348/2.004/3.650/9.265 | 0.379/0.134/0.091/0.098/0.449/0.134 | 0 |
| Distributed 5 | 0.975/1.308/3.250/5.791 | 1.319/1.905/4.396/14.484 | 0.418/0.211/0.060/0.091/0.197/0.124 | 0 |
| Distributed 6 | 0.966/1.605/3.021/4.095 | 1.336/2.140/6.359/7.738 | 0.502/0.254/0.098/0.072/0.336/0.184 | 0 |
| Distributed 7 | 1.003/1.313/3.407/8.199 | 1.369/1.903/6.120/12.682 | 0.372/0.113/0.085/0.096/0.326/0.160 | 0 |
| Distributed 8 | 0.953/1.285/3.244/4.161 | 1.314/1.852/6.530/8.999 | 0.302/0.104/0.086/0.104/0.222/0.192 | 0 |
| Distributed 9 | 1.038/1.302/1.524/1.576 | 1.407/1.795/2.213/2.302 | 0.378/0.133/0.066/0.048/0.191/0.112 | 0 |
| Distributed 10 | 0.987/1.316/1.533/2.960 | 1.342/1.816/2.115/6.721 | 0.349/0.126/0.112/0.063/0.266/0.123 | 0 |
| Distributed 11 | 0.936/1.255/1.375/1.550 | 1.318/1.689/1.797/2.198 | 0.255/0.102/0.088/0.042/0.177/0.119 | 0 |
| Distributed 12 | 0.997/1.487/3.690/4.393 | 1.367/2.048/6.706/9.340 | 0.512/0.136/0.083/0.086/0.200/0.224 | 0 |
| Coincident 1 | 4.497/8.493/10.690/11.626 | 5.280/12.471/14.808/15.017 | 2.311/4.725/1.778/0.628/1.729/0.155 | 0 |
| Coincident 2 | 4.359/7.009/9.647/18.332 | 5.072/9.228/14.395/23.611 | 2.451/3.736/1.925/0.585/1.448/0.179 | 0 |
| Coincident 3 | 4.437/7.040/9.103/15.687 | 5.102/9.046/12.583/20.816 | 2.360/2.677/1.734/0.560/1.575/0.125 | 0 |
| Coincident 4 | 4.164/6.974/10.596/19.858 | 4.774/8.369/13.871/23.063 | 2.174/3.301/1.967/0.830/2.576/0.125 | 0 |
| Coincident 5 | 4.035/6.980/14.209/34.438 | 4.696/8.968/17.840/43.619 | 2.542/4.979/2.491/0.934/1.668/0.696 | 2 |
| Coincident 6 | 4.126/7.179/10.015/21.328 | 4.776/8.979/12.967/28.661 | 2.083/3.447/1.970/0.751/1.553/0.170 | 0 |
| Coincident 7 | 4.352/6.771/13.080/20.017 | 4.953/8.783/19.106/30.814 | 2.218/3.822/2.639/0.833/1.407/0.122 | 0 |
| Coincident 8 | 4.126/6.488/7.390/15.726 | 4.702/7.771/10.519/21.860 | 2.089/2.897/1.742/0.535/1.565/0.203 | 0 |
| Coincident 9 | 4.080/6.464/12.089/18.446 | 4.689/9.284/18.287/29.008 | 2.044/3.759/1.760/0.566/1.454/0.261 | 0 |
| Coincident 10 | 3.993/6.621/8.986/25.762 | 4.581/8.134/13.456/28.002 | 2.229/3.176/1.645/0.527/1.495/0.116 | 0 |
| Coincident 11 | 3.919/7.342/13.608/45.087 | 4.631/10.277/16.914/66.423 | 2.627/3.636/1.734/0.547/2.188/0.137 | 1 |
| Coincident 12 | 4.087/7.027/10.972/22.264 | 4.820/8.760/14.925/30.985 | 2.096/3.882/2.229/0.750/1.634/0.138 | 0 |

No P99 values exceed 25 ms in this series; the dense host nevertheless reaches 45.087 ms maximum and the loop 66.423 ms. Three dense misses occurred (two in cycle 5, one in cycle 11), all attributed to the largest top-level host elapsed contribution. Exactly one worst sample per missed cycle is retained; the second miss in cycle 5 is counted but its individual detail is not retained. All earlier missed samples remain valid, including the initial ADR-149 dense tick 24 above.

| Worst cycle/tick | Excess ms | Lag/pre/host/post ms | Commands/sim/index/replication ms | Replication rel/stage/select/frame/enqueue/residual ms | Sent/aggregate-deferred/keyframe-deferred | Aggregate/keyframe bytes |
|---|---:|---:|---:|---:|---:|---:|
| Coincident 5 / 62 | 11.100 | 0.813/7.232/33.786/2.601 | 17.665/0.160/5.088/10.776 | 1.074/4.979/1.400/1.172/1.028/1.120 | 34/94/0 | 108,486/77,022 |
| Coincident 11 / 184 | 33.225 | 0.135/1.779/45.087/19.556 | 1.204/0.023/2.087/41.100 | 6.778/14.701/3.766/6.108/5.986/3.759 | 89/39/0 | 109,106/12,837 |

Cycle 5's worst tick falls shortly after baseline loss at cycle tick 60; commands exceed inclusive replication. Cycle 11's worst tick is in settling after the movement interval; replication dominates and staging is its largest subdivision. Both retain logical caps; no consistent single cause or causal CPU attribution follows from these wall-clock samples. Dense staging has the highest independent replication-subphase P99 in most cycles, but this alone does not justify changing authoritative scheduling or baseline behavior. No candidate optimization was made or claimed.

| RSS layout | Successful/unavailable samples | First/last sample KiB | Overall min/max KiB | First window min/max | Last closed window min/max | Partial final window min/max |
|---|---:|---:|---:|---:|---:|---:|
| Distributed | 103/0 | 1,836/6,588 | 1,836/6,664 | 1,836/6,540 | 6,040/6,588 | 6,184/6,588 |
| Coincident | 103/0 | 1,832/77,548 | 1,832/83,588 | 1,832/81,292 | 34,656/83,488 | 34,656/77,548 |

Each process was observed for ~102 seconds; window 0 and last closed window 9 have ten samples each, final partial window 10 three samples. Includes setup/recreation and allocator retention; not proof of no growth in a retained world. Windows RSS remains explicitly unsupported.

Every report preserves the prior 150,000-byte aggregate and 102,696-byte keyframe caps; observed aggregate/keyframe maxima 50,562/38,786 bytes distributed and 121,096/102,696 bytes dense. Dense host offered 18,383 complete triplets per cycle, 11,765 aggregate / 2,364 keyframe deferrals; longest deferral streak 15, every client received 141–175 host enqueues, maximum initial/base recovery/reconnect durations 23/33/25 ticks. Distributed 32,512 host enqueues, zero deferrals, 254 enqueues/client; corresponding durations 5/11/7 ticks. No host backpressure or link overflow. Logical downstream offered bytes per cycle 5,428,561 / 22,459,097 and virtual accepted-view P99 133.333 / 266.666 ms (includes polling delay; not wire RTT). This is finite diagnostic acceptance only: dedicated-hardware, continuous-world, sustained 30 Hz, physical transport and 72-hour evidence remain open.

Final local verification: format, 351 Rust tests (0 failed/skipped), warning-denied Clippy, all-target check, release workspace build, 215 strict Node tests (0 failed/skipped), 54 native smoke commands and 25 Node smoke commands passed. The previous exact source head `b6d4dbf215e48ead1cdc7d6680abe7a017f890a3` has eight green native/Node Linux/Windows jobs ([PR 46574697843](https://github.com/Xivonaut/flaremp/actions/runs/46574697843), [push 46574691894](https://github.com/Xivonaut/flaremp/actions/runs/46574691894)) and six valid native artifacts per run. Final documentation head still requires its own CI.

ADR-149 exact-head acceptance: `7f57814a9dffc17b0ab4f8f19eaeeb22d22a102d` passed [PR 46580373481](https://github.com/Xivonaut/flaremp/actions/runs/46580373481) and [push 46580365025](https://github.com/Xivonaut/flaremp/actions/runs/46580365025), eight green jobs and six expected non-expired nonzero native artifacts with SHA-256 metadata per run. PR #8 merged cleanly with unchanged head/base at `8eb6749873a9410000cf69ebf36518399a562039`. Finite diagnosis accepted; no sustainable performance or memory claim.

### ADR-150 retained-world recovery precursor (in progress)

New three-cycle deterministic two-client test in both layouts, one-cycle parity, cumulative recovery/expiry/convergence and active opportunities. Local final format, 352 Rust tests (0 failed/skipped), Clippy, all-target check and release example build pass. Six invalid retained CLI combinations rejected (no layout, non-budgeted recovery, 0/13, duplicate retained and retained+repeat). Final local 128/10,000 retained two-cycle runs (514 ticks/layout) have exact independent unpaced report parity; the one-cycle unpaced output is byte-for-byte identical to the ADR-149 report in both layouts. The same 128 clients complete 256 client-cycle recoveries, reconnects, convergences and expiries; no overflow/backpressure. Dense host offered 39,648 deliveries and 21,554 aggregate/3,822 keyframe deferrals; every peer received 305–348 deliveries over the two cycles (longest consecutive deferral 15), caps 121,096/102,696 bytes. Distributed 65,024 deliveries, no deferrals, 508/client, caps 50,562/38,786 bytes. Total logical downstream offered bytes 10,758,072/44,678,881; virtual accepted-view P99 133.333/200.000 ms. No physical wire claim.

| Layout | Host P50/P95/P99/max ms | Loop P50/P95/P99/max ms | Misses | Worst excess ms | Sampled RSS max KiB |
|---|---:|---:|---:|---:|---:|
| Distributed | 0.977/2.214/9.545/52.826 | 1.337/2.724/23.171/64.167 | 3 | 31.703 | 6,796 |
| Coincident | 4.526/7.640/16.314/46.332 | 5.477/9.467/20.559/75.639 | 2 | 43.164 | 84,228 |

18 valid RSS samples/layout, zero unavailable; distributed first/last 1,688/6,796 KiB, first closed window 1,688–6,544 and partial final window 6,544–6,796 KiB; dense 1,972/83,712 KiB, first closed window 1,972–84,228 and partial final window 72,220–83,712 KiB. Worst distributed tick 375: host 52.826 ms (commands/sim/index/replication 1.492/0.124/27.231/23.858 ms), 128 enqueues, 19,637 payload bytes, zero keyframes/deferrals. Worst dense tick 265: host 46.332 ms (13.085/0.075/6.496/26.607 ms), pre-host 24.280 ms, 99 enqueues/29 aggregate deferrals, 109,296 payload bytes, no keyframes. All misses attributed host, not a causal explanation. Initial two-cycle runs before the final rollover tick/entity-count assertions also passed parity: host P99 5.402/10.548 ms, loop P99 11.427/15.065 ms, 0/1 misses (dense tick 474, excess 36.797 ms). These short shared-host samples vary, including misses in both layouts; not a sustained acceptance. Next: longer retained runs with exact parity, per-cycle fairness/expiry/convergence and bounded window evidence, investigate measured tails without claiming a speculative speedup.

### ADR-150 twelve-cycle retained-world evidence (2026-12-01)

Original synthetic 128-player/10,000-entity fixture, Rust 1.85.1 release, shared Linux x86_64, 9 logical processors available, CPU model unavailable. Two isolated sequential processes: `owned_impairment_profile 128 10000 180 1024 --paced-budgeted-recovery --layout distributed|clustered --retained 12 --memory` (one literal layout per process); independent unpaced `--budgeted-recovery --layout ... --retained 12` reports match exactly, including all new per-cycle records. Each world persists for 3,084 ticks, 6,168 ticks combined. Every cycle asserts monotonic world tick, preserved session at reconnect, increasing connection and lease generation, all 128 baseline/reconnect recoveries, convergence and expiry, complete delivery/deferral accounting and no overflow or backpressure. All prior logical byte/record conservation assertions pass. The one-cycle path carries an empty new cycle list; excluding this additive field its prior report is unchanged.

| Dense cycle | End tick | Host deliveries | Aggregate deferrals | Keyframe deferrals | Enqueues/client min–max | Longest deferral streak |
|---|---:|---:|---:|---:|---:|---:|
| 1 | 257 | 18383 | 11765 | 2364 | 141–175 | 15 |
| 2 | 514 | 21265 | 9789 | 1458 | 164–177 | 15 |
| 3 | 771 | 20979 | 10307 | 1226 | 162–176 | 15 |
| 4 | 1028 | 20892 | 10496 | 1124 | 162–179 | 15 |
| 5 | 1285 | 20684 | 10520 | 1308 | 160–172 | 15 |
| 6 | 1542 | 20789 | 10385 | 1338 | 160–176 | 15 |
| 7 | 1799 | 21029 | 10271 | 1212 | 162–178 | 15 |
| 8 | 2056 | 20813 | 10525 | 1174 | 161–177 | 15 |
| 9 | 2313 | 21269 | 10069 | 1174 | 165–178 | 15 |
| 10 | 2570 | 20785 | 10468 | 1259 | 161–177 | 15 |
| 11 | 2827 | 20962 | 10253 | 1297 | 162–179 | 15 |
| 12 | 3084 | 21645 | 9678 | 1189 | 167–184 | 15 |

Distributed: each of the twelve cycles has 32,512 deliveries, 254/client, zero deferrals and 128/128 completion for each recovery, convergence and expiry. Dense all 12 cycles likewise have 128/128 completion; no peer starved and the longest deferral streak is 15. Aggregate/keyframe peak bytes 50,562/38,786 distributed and 121,268/102,696 dense under 150,000/102,696 caps. Total logical downstream offered bytes 63,386,882/268,929,398 (about 0.617/2.616 decimal MB per simulated second, not physical throughput); accepted-view virtual latency P50/P95/P99/max 0/66.667/133.333/133.334 ms distributed and 0/133.333/200.000/266.667 ms dense. Maximum baseline recovery/reconnect delays 20/8 and 35/29 ticks; 1,536 client-cycle completions of each event per layout.

| Layout | Host P50/P95/P99/max ms | Loop P50/P95/P99/max ms | Misses | Worst excess ms | Replication subphase P99 ms (rel/stage/select/frame/enqueue/residual) |
|---|---:|---:|---:|---:|---|
| Distributed | 1.002/1.520/3.112/16.520 | 1.378/2.138/4.527/21.536 | 0 | 0 | 0.452/0.178/0.100/0.089/0.254/0.141 |
| Coincident | 5.722/8.659/11.315/38.038 | 6.332/9.547/12.247/40.279 | 3 | 7.075 | 2.159/2.395/1.840/0.524/1.459/0.128 |

Elapsed 102.768/102.889 s. All three dense misses are attributed to the largest top-level host elapsed contribution. Worst global tick 2026 (cycle 8, local tick 227): lag/pre/host/post 0.129/0.368/38.038/1.872 ms; commands/sim/index/replication 0.497/0.019/9.389/28.122 ms; replication subphases 3.040/14.845/5.512/0.375/3.014/1.333 ms. All 128 deliveries, no deferrals or keyframes, actual payload 16,512 bytes. Remaining two misses counted but individual details not retained. These are elapsed wall-clock measurements; no causal CPU diagnosis or proven optimization. Historical distributed/dense misses remain documented above.

| RSS layout | Successful/unavailable | First/last sample KiB | Overall min/max KiB | First window min/max | Last closed window min/max | Partial final window min/max |
|---|---:|---:|---:|---:|---:|---:|
| Distributed | 103/0 | 1,992/9,188 | 1,992/9,188 | 1,992/6,544 | 9,040/9,152 | 9,164/9,188 |
| Coincident | 103/0 | 1,856/84,804 | 1,856/85,048 | 1,856/84,220 | 84,704/84,780 | 84,784/84,804 |

Window 0 and last closed window 9 have ten samples, final window 10 three. Process RSS includes allocator retention and sample vectors, which grow with the (bounded) tick count; these data neither prove a leak nor stable memory. Both numerical P99 targets pass for these short isolated runs, but a sustained dedicated-hardware 30 Hz/72-hour gate remains open. Next increment: fixed-memory timing/latency histogram and bounded per-cycle summaries for longer retained-world observations without retaining each individual sample.

Final local verification: 353 Rust tests, 215 strict Node tests (zero failures/skips), format, warning-denied Clippy, all-target check, release builds, 56 native and 25 Node smoke commands passed. One-cycle full report fields match the recorded ADR-149 references exactly in both layouts after excluding only the new empty cycle-list field. The initial ADR-150 head `79977456def4b6eded1dfac83ce5bca8010c6e61` has eight green jobs and six valid native artifacts per run ([PR 46581831890](https://github.com/Xivonaut/flaremp/actions/runs/46581831890), [push 46581827347](https://github.com/Xivonaut/flaremp/actions/runs/46581827347)); new exact-head CI remains required.

ADR-150 exact-head acceptance: `0b7fe8ee784765363ed79efab30f0b517a2cf6aa` passed [PR 46596536307](https://github.com/Xivonaut/flaremp/actions/runs/46596536307) and [push 46596528088](https://github.com/Xivonaut/flaremp/actions/runs/46596528088), eight green jobs and six expected non-expired nonzero native artifacts with SHA-256 metadata per run. PR #9 merged cleanly with unchanged head/base at `d6feba6861b814cb9e4c7dcfd9b9b7ab3c217f20`. Finite retained-world recovery accepted; sustained performance and memory remain open.

ADR-151 initial virtual-latency increment: fixed 18-counter exact histogram, no sample vector or sort for owned accepted-view latency. New unit test checks empty/zero, every tick-gap/rounding phase, duplicates and all percentile ranks 1–100 against sorted samples, including 266,667 µs maximum. Local format, 354 Rust tests (0 failed/skipped), Clippy, all-target check and release example build pass. Both twelve-cycle 128/10,000 unpaced retained reports match ADR-150 byte-for-byte, including all deterministic latency fields and per-cycle fairness records. Elapsed timing vectors still remain; opt-in fixed-memory elapsed timing/phase windows and longer isolated evidence are pending. No new elapsed performance or RSS improvement claimed.

### ADR-151 fixed-memory 24-cycle evidence (2026-12-01)

Original synthetic 128-player/10,000-entity fixture, Rust 1.85.1 release, shared Linux x86_64, 9 logical processors available, CPU model unavailable. Separate sequential layout processes, `owned_impairment_profile 128 10000 180 1024 --paced-budgeted-recovery --layout distributed|clustered --retained 24 --fixed-timing --memory`, plus independent unpaced fixed-mode references. Both complete with exact deterministic report parity including all 24 cycle records. Each world retains 6,168 ticks, 12,336 total. All 3,072 client-cycle baseline recoveries, reconnects, convergences and expiries per layout pass; every cycle checks identity, generation, fairness and conservation, zero overflow/backpressure or budget violations. Distributed 780,288 host enqueues (254/client/cycle), no deferrals; dense 503,543 enqueues, 245,890 aggregate and 30,855 keyframe deferrals, 141–184 enqueues/client/cycle, longest streak 15. Aggregate/keyframe maxima remain 50,562/38,786 and 121,268/102,696 bytes. Logical downstream offered bytes 126,592,739/537,993,944; accepted-view virtual P50/P95/P99/max 0/66.667/133.333/133.334 ms and 0/133.333/200.000/266.667 ms. No physical wire claim.

| Layout | Host P50/P95/P99 upper bounds / exact max ms | Loop P50/P95/P99 upper bounds / exact max ms | Misses | Host/loop >100 ms samples | RSS max KiB |
|---|---:|---:|---:|---:|---:|
| Distributed | 1.1/2.0/6.4/78.978 | 1.5/2.9/10.3/107.235 | 16 | 0/1 | 6,912 |
| Coincident | 6.3/11.7/22.8/99.963 | 7.0/13.5/30.9/109.522 | 59 | 0/4 | 84,456 |

All 16 global elapsed histograms have 6,168 samples; only loop has overflow in either layout. Every finite rank is an upper bound rounded to 100 µs, not an exact percentile; exact observed maxima shown. Elapsed 206.452/208.936 s. Phase P99 upper bounds lag/pre/host/post 2.4/3.2/6.4/1.0 and 3.0/3.3/22.8/4.6 ms; host phases commands/sim/index/replication 0.8/0.2/3.3/2.1 and 1.5/0.1/7.4/15.4 ms; replication subphases relevance/staging/selection/frame/enqueue/residual 1.0/0.3/0.2/0.2/0.5/0.3 and 5.2/6.1/4.0/1.6/4.0/0.7 ms. Independent ranks are not additive.

| Layout/window (end tick) | Host P99 bound/max ms | Loop P99 bound/max ms | Misses | Loop overflow |
|---|---:|---:|---:|---:|
| Distributed first (257) | 13.6/29.906 | 26.0/32.067 | 0 | 0 |
| Distributed worst (4626) | 14.1/76.609 | 30.3/107.235 | 2 | 1 |
| Distributed last (6168) | 6.2/24.335 | 10.7/54.858 | 2 | 0 |
| Coincident first (257) | 37.8/66.685 | 57.7/99.891 | 5 | 0 |
| Coincident worst (4883) | 33.3/99.963 | 63.5/109.522 | 6 | 1 |
| Coincident last (6168) | 15.9/62.082 | 17.9/65.493 | 1 | 0 |

Each retained window is a complete 257-tick cycle, 24 completed per layout; worst by loop maximum. Dense first/worst cycle host P99 fail 25 ms even accounting for bucket rounding. Overall host P99 upper bounds meet the numerical target but 75 total deadline misses and window failures rule out sustained acceptance. Distributed dominant miss counts lag/pre/host/post 0/3/13/0; dense 1/4/51/3. Worst distributed tick 4523, excess 74.003 ms: lag/pre/host/post 0.101/1.029/76.609/29.595 ms; host phases 0.249/0.018/23.001/53.237 ms; replication 26.950/3.859/1.932/1.774/9.998/8.721 ms. 128 deliveries, 18,962 payload bytes, zero deferral/keyframes. Worst dense tick 4878, excess 81.947 ms: lag/pre/host/post 5.758/8.461/99.963/1.097 ms; host phases 10.764/0.180/8.694/80.243 ms; replication 20.791/35.396/6.688/0.832/11.924/4.609 ms; 128 deliveries, 9,344 payload bytes, no deferral/keyframes. Elapsed attribution is not causal CPU profiling; no candidate optimization claimed.

| RSS layout | Successful/unavailable | First/last sample KiB | Overall min/max KiB | First window min/max | Last closed window min/max | Partial final window min/max |
|---|---:|---:|---:|---:|---:|---:|
| Distributed | 207/0 | 1,908/6,780 | 1,908/6,912 | 1,908/6,620 | 6,328/6,860 | 6,324/6,780 |
| Coincident | 209/0 | 1,872/71,576 | 1,872/84,456 | 1,872/84,456 | 45,428/83,296 | 35,536/83,540 |

First and last closed windows contain ten samples each, final partial windows seven/nine samples. RSS samples include setup and allocator retention; lower maxima than earlier 12-cycle sample-vector runs are observations only, not matched causal memory improvement or leak proof. Fixed-mode storage shape is bounded by construction; longer dedicated hardware and sustained 72-hour evidence, physical transport and real game integration remain open.

Final local verification: 356 Rust tests, 215 strict Node tests (zero failures/skips), format, warning-denied Clippy, all-target check, release builds, 58 native and 25 Node smoke commands passed. Both 12-cycle fixed unpaced reports exactly match the earlier ADR-150 reference fields; both 24-cycle fixed paced reports match their independent unpaced references. Initial head `3aa43f31218bbab7634d97a89fb2cccada4a8b65` passed [PR 46597732148](https://github.com/Xivonaut/flaremp/actions/runs/46597732148) and [push 46597723960](https://github.com/Xivonaut/flaremp/actions/runs/46597723960), eight green jobs and six valid native artifacts per run; final exact-head CI required for finite diagnostics only.

ADR-151 exact-head acceptance: `e8f12eb702d3ef5b1872d62baa3d3796cc7ca62e` passed [PR 46610271860](https://github.com/Xivonaut/flaremp/actions/runs/46610271860) and [push 46610265563](https://github.com/Xivonaut/flaremp/actions/runs/46610265563), eight green jobs, six expected non-expired nonzero native artifacts with SHA-256 metadata per run. PR #10 merged cleanly with unchanged head/base at `13523bce2a862a23f3560c26a115b5777e6d5023`. No sustained acceptance.

### ADR-152 concurrent 1,024-client scale precursor (2026-12-01)

Separate sequential layout processes on shared Linux x86_64, Rust 1.85.1 release, 9 logical processors available. `owned_scale_profile 8 128 10000 2 distributed` and `clustered`: eight independent worlds, 1,024 clients and 80,000 entities total, 514 ticks/world, 4,112 pooled samples/layout. All eight worlds pass exact full report parity against the independent unpaced reference (run after RSS sampling), all per-world caps/fairness/recovery/convergence/expiry and link conservation checks, 2,048 client-cycle completions of each event/layout, zero host backpressure or link overflow. Numeric IDs are local to the world namespace; no world-to-world traffic. Pooled ranks are merged bucket counts, not averages. Actual overlap uses earliest final completion minus latest first tick.

| Layout | Actual common active s | Start spread ms | Pooled host P50/P95/P99 bound / max ms | Pooled loop P50/P95/P99 bound / max ms | Misses | Host/loop >100 ms samples | RSS max KiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| Distributed | 17.099 | 2.049 | 1.1/2.2/6.8/52.438 | 1.5/3.4/14.8/83.037 | 14 | 0/0 | 41,696 |
| Clustered | 17.302 | 2.392 | 4.7/11.1/16.7/150.949 | 5.6/14.1/21.7/165.733 | 24 | 6/8 | 660,712 |

| World | Host P99 bound ms | Loop P99 bound ms | Misses | Worst excess ms |
|---|---:|---:|---:|---:|
| distributed 0 | 6.8 | 12.6 | 2 | 11.294 |
| distributed 1 | 7.0 | 17.5 | 4 | 49.909 |
| distributed 2 | 7.7 | 19.6 | 3 | 9.482 |
| distributed 3 | 5.4 | 11.7 | 0 | 0.000 |
| distributed 4 | 4.9 | 11.9 | 0 | 0.000 |
| distributed 5 | 5.0 | 12.8 | 0 | 0.000 |
| distributed 6 | 9.0 | 22.8 | 3 | 14.009 |
| distributed 7 | 6.0 | 13.9 | 2 | 9.988 |
| clustered 0 | 15.8 | 16.4 | 4 | 116.409 |
| clustered 1 | 15.9 | 18.8 | 3 | 127.569 |
| clustered 2 | 17.2 | 21.4 | 2 | 125.990 |
| clustered 3 | 15.9 | 19.3 | 2 | 137.183 |
| clustered 4 | 16.1 | 23.7 | 4 | 97.281 |
| clustered 5 | 13.8 | 20.4 | 3 | 95.063 |
| clustered 6 | 15.4 | 22.1 | 3 | 121.873 |
| clustered 7 | 17.9 | 22.5 | 3 | 76.290 |

Worst distributed world 1 tick 288, 49.909 ms excess, lag/pre/host/post 0.205/22.027/52.438/8.571 ms; 128 deliveries, 19,687 payload bytes, zero deferrals. Worst dense world 3 tick 19, 137.183 ms excess, lag/pre/host/post 4.782/14.703/142.900/8.129 ms; host replication 120.960 ms, 24 deliveries, 104 aggregate deferrals, 121,096 aggregate / 102,696 keyframe bytes (within caps). No causal CPU inference. Total logical downstream offered bytes 86,064,576/357,431,048, not physical throughput. Process RSS has 18 samples each, zero unavailable; distributed first closed window 1,828–39,092 KiB and partial final 38,704–41,696; dense 1,960–660,712 and 519,600–657,352. Overall P99 bounds pass numeric target, but 38 deadline misses and dense overflows remain. This is measured 1,024 concurrent synthetic clients across isolated worlds, NOT single-world/mesh capacity or sustained/real-network acceptance. Longer overlapping runs and exact-head CI pending.

Initial local verification: 358 Rust tests (0 failed/skipped), format, warning-denied Clippy, all-target check and release scale example build pass. New tests verify histogram pooling against exact reference including overflow, and concurrent two-world identity/overlap, pooled count and report parity. Native one-cycle full-capacity smoke commands added in both layouts; exact-head CI pending.

**Longer overlapping evidence (2026-12-01), exact source of `db463d17246a5a4df43fbceed4610cb52ab236c6`:** separately run `cargo run --offline --locked --release -p flare-sim --example owned_scale_profile -- 8 128 10000 8 distributed` and `... 8 128 10000 8 clustered`. Shared Linux x86_64 AMD EPYC 9V74, nine available logical processors, Rust 1.85.1. All tracked source blobs matched the GitHub tree; each run completed successfully. 2,056 ticks/world, 16,448 pooled samples/layout, eight exact unpaced reference matches/layout and 8,192 client-cycle completions each for recovery, reconnect, convergence and expiry. All link conservation, fairness and independent byte-cap assertions passed. No code change between the two-cycle and eight-cycle measurements; do not infer a speedup or a dedicated-machine memory requirement.

| Layout | Actual common active s | Start spread ms | Host bound P50/P95/P99/max ms | Loop bound P50/P95/P99/max ms | Misses | Host/loop >100 ms samples | RSS max KiB |
|---|---:|---:|---:|---:|---:|---:|---:|
| Distributed | 68.501 | 0.685 | 1.2/1.8/3.2/21.810 | 1.6/2.6/4.4/34.667 | 1 | 0/0 | 42,048 |
| Clustered | 68.550 | 1.011 | 6.0/9.5/13.5/46.250 | 6.7/11.1/16.6/60.142 | 26 | 0/0 | 660,684 |

| World | Distributed host/loop P99 bound ms | Misses | Worst excess ms | Clustered host/loop P99 bound ms | Misses | Worst excess ms |
|---|---:|---:|---:|---:|---:|---:|
| 0 | 2.5/3.5 | 0 | 0 | 12.6/15.9 | 1 | 12.380 |
| 1 | 2.5/3.6 | 0 | 0 | 12.1/15.7 | 4 | 12.031 |
| 2 | 2.8/4.4 | 1 | 4.675 | 13.9/15.9 | 5 | 27.601 |
| 3 | 3.4/4.3 | 0 | 0 | 16.4/20.5 | 5 | 11.200 |
| 4 | 2.5/3.3 | 0 | 0 | 13.9/16.5 | 3 | 16.704 |
| 5 | 4.3/5.3 | 0 | 0 | 13.3/16.0 | 1 | 8.954 |
| 6 | 4.0/5.5 | 0 | 0 | 13.2/16.3 | 2 | 3.986 |
| 7 | 2.5/3.3 | 0 | 0 | 13.6/15.1 | 5 | 22.529 |

Worst distributed world 2 tick 1718, lag/pre/host/post 3.341/30.407/4.049/0.210 ms; 128 deliveries, 19,387 payload bytes, zero deferrals. Worst dense world 2 tick 1734, 0.791/0.930/46.165/13.046 ms; host ingress/simulation/index/replication 10.235/0.070/6.111/29.745 ms, replication relevance/staging/selection/frame/enqueue/residual 10.673/6.394/5.143/2.905/4.184/0.445 ms; 108 deliveries, 20 aggregate deferrals, 108,682 payload bytes, zero keyframes. This is elapsed attribution, not proof of CPU causality. Both layouts had zero host backpressure and link overflow. Per-world peak payload/keyframe 50,562/38,786 distributed and 121,268/102,696 dense against unchanged 150,000/102,696 caps; dense 84,058 aggregate and 11,204 keyframe deferrals/world, maximum consecutive active deferrals 15, 1,272–1,377 deliveries/client (distributed 2,032 each). Accepted-view virtual P50/P95/P99 0/66.667/133.333 ms distributed and 0/133.333/200.000 ms dense. Total logical downstream offered bytes 338,534,304/1,434,060,968, not physical throughput.

Each process RSS capture has 69 available samples. Distributed first closed window 1,832–38,988 KiB; last closed 42,000–42,000; final partial 42,000–42,000. Dense first closed 1,788–660,684; last closed 525,520–656,508; final partial 525,520–656,644. The sampled maximum is ~645 MiB dense for the entire in-process fixture including synthetic clients, not the full server stack. No dedicated-hardware, 32-GiB machine, 72-hour, single-world or network acceptance. Despite both pooled P99 bounds below 25 ms, 27 observed deadline misses and prior >100 ms tails remain open. No optimization claim or relaxed timing target.

Exact previous code head `db463d17246a5a4df43fbceed4610cb52ab236c6` passed [PR run 46612184832](https://github.com/Xivonaut/flaremp/actions/runs/46612184832): Linux/Windows native and Node jobs all green (including both full-scale one-cycle smokes), six non-expired nonzero native artifacts with SHA-256 metadata at that exact head. The follow-up documentation head needs its own checks before merge.

Fresh local verification after the eight-cycle runs: 358 Rust tests, zero failures/ignored; offline locked workspace format, warning-denied all-target Clippy and all-target check passed. The follow-up changes documentation only; source is unchanged.

ADR-152 finite diagnostic acceptance: exact final head `ebdc91c00b07514e6c5f79592b1d9c600b1043b0` passed [PR 46623710333](https://github.com/Xivonaut/flaremp/actions/runs/46623710333) and [push 46623700491](https://github.com/Xivonaut/flaremp/actions/runs/46623700491), all eight jobs green, six non-expired nonzero native artifacts with SHA-256 metadata at that head per run. PR #11 merged with unchanged base/head at `0ec10789b238e21161a4a798ad3bf0fc760f36e1`. No one-world, sustained or full-stack acceptance.

### ADR-153 original shared-world 256-client capacity precursor (2026-12-01)

Single Host, one authoritative World (dimension 0), 256 unique sessions and 10,000 original entities (256 players, 256 owned NPCs, remainder objects). Explicit trusted capacity; no independent shards or duplicated world. 180 movement ticks plus recovery/settle/expiry, 257 ticks per cycle; every cycle suspends the same cohort for three ticks and resumes exact sessions with generation/connection fences. `owned_impairment_profile 256 10000 180 1024 --paced-budgeted-recovery --layout distributed --retained 8 --fixed-timing --memory`, repeat separately with `clustered`; independent unpaced references via `--budgeted-recovery` without `--memory`. Shared Linux x86_64 AMD EPYC 9V74, nine available logical processors, Rust 1.85.1 release. 1,024-byte adaptive delta allowance, 300,000 aggregate and 205,392 keyframe payload bytes/tick, unchanged 512-view protocol. Original deterministic loss/duplication/reordering and 0–250 ms virtual delay. Successful commands include full report equality (all original fields, cycle counters and visibility diagnostics) between paced/unpaced at 2 and 8 cycles in both layouts; old 128/10,000 two-cycle reference outputs are exactly equal for every preexisting report field after adding the optional visibility field (`None` in legacy mode).

| Layout / cycles | Wall elapsed s | Host P50/P95/P99/max ms | Loop P50/P95/P99/max ms | Misses | RSS max KiB |
|---|---:|---:|---:|---:|---:|
| Distributed / 2 | 17.954 | 1.6/4.9/32.5/85.391 | 2.4/6.5/66.4/128.060 | 12 | 9,892 |
| Clustered / 2 | 17.680 | 9.7/16.5/31.8/135.941 | 11.4/20.6/43.2/143.143 | 8 | 163,180 |
| Distributed / 8 | 69.312 | 1.7/3.1/13.2/35.087 | 2.5/4.6/28.7/67.160 | 17 | 9,992 |
| Clustered / 8 | 70.670 | 10.2/16.7/35.7/210.633 | 12.1/20.2/49.2/252.392 | 29 | 164,276 |

Eight-cycle runs: 2,056 host and loop histogram samples each; host/loop >100 ms samples 0/0 distributed and 2/5 dense. Worst complete host/loop windows selected by loop maximum P99 bounds 26.1/48.7 ms and 35.7/42.1 ms respectively. All 2,048 client-cycle baseline recoveries, reconnect-ready, convergence and expiry completions per layout; zero host backpressure and virtual link overflow. All record/byte conservation checks passed. Proportional stage caps are not a same-budget speed comparison to 128.

| Eight-cycle workload evidence | Distributed | Clustered |
|---|---:|---:|
| Peak aggregate / keyframe bytes per tick | 99,974 / 76,422 | 271,215 / 205,392 |
| Aggregate / keyframe deferrals | 0 / 0 | 115,669 / 34,892 |
| Longest active consecutive deferral (ticks) | 0 | 15 |
| Min/max deliveries/client | 2,032 / 2,032 | 1,408 / 1,551 |
| Initial/cache/reconnect recovery max ticks | 5 / 20 / 8 | 23 / 30 / 30 |
| Virtual accepted-view latency P50/P95/P99 ms | 0 / 66.667 / 133.333 | 0 / 100 / 200 |
| Logical downstream offered bytes incl. prefixes | 84,516,751 | 438,611,925 |
| Max view entities / accepted views at 512 cap | 11 / 0 | 512 / 159,620 |
| Min/max visible players in settled views | 1 / 1 | 256 / 256 |
| Settled views containing all 256 players | 0 / 2,048 | 2,048 / 2,048 |
| Max settled view age / any accepted tick gap | 5 / 21 | 5 / 31 |

An accepted view always includes the client's own player. Distributed fixtures intentionally separate observers; clustered settled visibility proves all players appear in the same original-world view here, not every arbitrary moving or crowded arrangement. Tick gaps include intentional outage/recovery, not physical network RTT or per-entity freshness. Average logical downstream offered rate over 68.533 virtual seconds is approximately 9.87/51.20 Mbit/s for the fixture, not physical wire bandwidth or a system-wide bandwidth requirement.

Worst distributed eight-cycle deadline tick 758, excess 35.616 ms, lag/pre/host/post 1.788/30.779/35.087/1.293 ms; host ingress/sim/index/replication 16.190/0.146/14.760/3.986 ms; 256 deliveries, payload 18,688 bytes, no deferrals. Worst dense tick 509, excess 222.211 ms, lag/pre/host/post 3.152/24.950/210.633/16.807 ms; host ingress/sim/index/replication 43.415/1.153/25.262/140.704 ms; relevance/staging/selection/frame/enqueue/residual 7.372/102.201/17.466/1.604/8.565/3.494 ms; 256 deliveries, payload 18,688 bytes, no deferrals. Different phases also spiked in short runs. These are elapsed shared-host attributions, not proof of CPU causality. Do not claim stable 30 Hz or optimize blindly; dense P99 exceeds 25 ms and 46 long-run deadlines missed.

RSS sampled 70/71 times, no unavailable samples. Distributed first closed window 2,168–9,492 KiB, last closed 9,296–9,676, final window 9,356–9,992. Dense first closed 1,696–162,824, last closed 80,012–164,276, final single sample 156,512. Max dense ~160.4 MiB (entire combined in-process fixture including synthetic clients); not server-only or full stack. No 32-GiB machine, 16-GiB stretch, 72-hour, real transport, 512/1,000 or production acceptance. The independent 512-entity view cap becomes a specific future close-crowd interaction/freshness gate above this stage.

Regression coverage: direct World 128/256 full admission and immutable count including suspended sessions; failed join preserves ID allocation; Host active/suspended/reserved accounting, invalid resume/restore and failed readmission preserve records, scoped expiry, larger v1 checkpoint explicit/manual/latest/CLI restore and legacy rejection; resource config/SDK max and authoritative admission; independent budget ceilings. Native CI adds two unpaced 256/10,000 smoke cases per OS; exact-head results pending.

Separate sequential unpaced 514-tick process CPU measurements (Bash `time`, user+system; same release binary, same 10,000 entities and two-cycle workload, proportional caps at 256, not identical budget). One run per size/layout; all four deterministic reports matched their prior references. Ratios normalize combined host+synthetic-client process work, including setup; not isolated server-thread CPU or marginal cost. No speedup claim.

| Layout / players | User+system CPU s | CPU ms/tick | CPU µs/player/tick | CPU µs/entity/tick |
|---|---:|---:|---:|---:|
| Distributed / 128 | 0.391 | 0.761 | 5.94 | 0.076 |
| Distributed / 256 | 0.563 | 1.095 | 4.28 | 0.110 |
| Clustered / 128 | 2.187 | 4.255 | 33.24 | 0.425 |
| Clustered / 256 | 5.291 | 10.294 | 40.21 | 1.029 |

Combined sampled peak RSS normalized by 256 players is ~39/642 KiB/player, or ~1.0/16.4 KiB/entity at 10,000 entities (ratios, not per-player/entity allocation). Dense CPU grows faster than player count in this observation, so retain identical 256 workload/visibility and separately profile CPU versus scheduler/allocator contention before optimization. Shared-host elapsed misses are not explained by the CPU averages alone.

Fresh final Linux verification: 362 Rust tests, 215 strict Node tests against rebuilt native binaries and fixture examples, zero failures or skips; fmt, warning-denied Clippy, all-target check and release workspace/fixture builds passed. Exact-head Linux/Windows CI remains required.

ADR-153 finite 256-client stage acceptance: exact final head `39c41e3a55fdac727f57d50fd5d702e0b86b124e` passed [PR 46633871504](https://github.com/Xivonaut/flaremp/actions/runs/46633871504) and [push 46633861700](https://github.com/Xivonaut/flaremp/actions/runs/46633861700): all eight jobs green, both new full-scale single-world smoke profiles successful on Linux and Windows, six non-expired nonzero native artifacts with SHA-256 metadata at that head per run. PR #12 merged unchanged/conflict-free at `497832a87b08a34e6de19a500e2206cf0d9a861f`. No sustained 256, 512/1,000, full-stack or real transport acceptance. ADR-154 now diagnoses dense tails before raising capacity.

### ADR-155 candidate: same-replica immutable consecutive-state sharing (2026-12-01)

Finite original synthetic workload, not production capacity: 256 active clients in one world, 10,000 entities, 514 ticks/two retained cycles, 300,000 aggregate/205,392 keyframe/1,024 delta byte caps and unchanged 512-view limit. Rust 1.85.1 release, shared Linux x86_64 AMD EPYC 9V74, nine available logical processors, reported MemTotal 10,206,472 KiB. No dedicated 32-GiB machine or enforced production memory budget. Separate sequential fresh processes, no competing tests deliberately run during measurement; shared runner load is uncontrolled.

The initial diagnostic-only build found 44,707,840 committed records, 37,822 identical adjacent states containing 19,364,864 records, 673,792 abandoned staged records and peak per-replica retained vector capacity 8,192 records in the dense layout. A first full-comparison sharing prototype had a dense median unpaced CPU cost of 4.633 s versus 4.314 s before (three pairs); do not retain its extra full-state comparison on adaptive ordinary frames. The revised candidate derives exact identity during staging/selection, independently asserts it in debug builds, and still compares full frames bitwise.

The following are fresh unpaced three-pair CPU user+system seconds (alternating baseline/candidate, identical command; no elapsed samples interpreted as CPU):

| Layout | Baseline trials | Candidate trials | Median before → after |
|---|---|---|---|
| Distributed | 0.669 / 0.574 / 0.549 | 0.742 / 0.655 / 0.810 | 0.574 → 0.742 |
| Clustered | 5.062 / 4.408 / 4.340 | 4.375 / 4.276 / 4.415 | 4.408 → 4.375 |

Unpaced command: `owned_impairment_profile 256 10000 180 1024 --budgeted-recovery --layout <distributed|clustered> --retained 2 --fixed-timing`. Paced command uses `--paced-budgeted-recovery` and adds `--memory`; control adds `--unprofiled-host`. One isolated before/after paced process per mode/layout, same 514 ticks; earlier prototype measurements excluded from this table.

| Layout / mode | Baseline host P50/P95/P99/max ms | Candidate host P50/P95/P99/max ms | Loop P99 before → after ms | Misses before → after | CPU s before → after | RSS peak KiB before → after |
|---|---|---|---|---|---|---|
| Distributed control | 1.4/3.0/7.0/15.436 | 1.6/3.4/21.5/70.443 | 14.3 → 61.7 | 0 → 8 | 1.325 → 1.972 | 9,884 → 9,356 |
| Distributed profile | 1.5/3.1/12.2/36.006 | 1.5/4.5/18.4/78.157 | 31.9 → 46.9 | 6 → 10 | 1.722 → 1.935 | 9,904 → 9,356 |
| Clustered control | 9.3/16.0/39.1/102.686 | 9.3/17.1/25.7/83.858 | 46.4 → 32.9 | 10 → 5 | 6.078 → 6.154 | 163,204 → 161,700 |
| Clustered profile | 9.6/15.0/23.0/68.705 | 9.0/15.7/23.4/52.549 | 36.0 → 27.1 | 6 → 5 | 5.617 → 5.835 | 163,400 → 161,652 |

Candidate profile work (514 ticks): distributed committed 1,360,424, duplicates 99,701 states / 1,043,113 records, distinct retained 317,311, abandoned zero, peak capacity 77; clustered committed 44,707,840, duplicates 37,822 states / 19,364,864 records, distinct retained 25,342,976, abandoned 673,792, peak capacity 7,680. Thus 43.3% of dense committed logical records reuse preceding storage, but peak retained capacity falls only 6.25% at the busiest individual replica, and whole fixture RSS falls only about 1%. Counts are not heap bytes or allocations; fixture RSS includes all simulated clients. The dense candidate control first/last RSS window peaks were 159,660/161,700 KiB; the baseline was 162,768/163,204 KiB. Both had 18 available samples, zero unavailable. Worst candidate control tick 22 exceeded deadline by 86.157 ms (outer phase microseconds 338/10,454/83,858/24,839); all five misses dominated by host. Distributed candidate control worst tick 246 exceeded deadline by 72.695 ms (1,232/24,318/70,444/10,034), with four host and four ingress dominated misses. These are elapsed observations, not causal CPU attribution.

All six paired unpaced 256 runs, both 128-player 10,000-entity layouts, and all four final paced reports exactly match the original deterministic report for the same layout. Dense settled views 512/512 contain all 256 players, max settled view age five ticks, max accepted gap 31 ticks, convergence, expiry and recovery all 512/512 client-cycles, no queue overflow, peak tick payload 271,068 bytes and keyframe 205,392 bytes. No change to wire/fairness/freshness. Local workspace tests: 367 passed, including explicit signed-zero identity, ACK/expiry/resync and unchanged state sharing.

**Disposition:** implementation candidate, not an accepted optimization or sustained capacity claim. The dense control P99 is still 25.7 ms; distributed unpaced median CPU increased and paced misses worsened. More controlled repetition/attribution and/or an allocation strategy avoiding sparse-view overhead are required before merging this candidate. 512/1,000 shared-world stages, real transport, integrated application RSS and 32-GiB self-hosting gate remain open.

#### ADR-155 follow-up: exact small-view no-op and dense stage reserve

The previous candidate head `fef3b056d3c4a39bda75d08394de9458f67c8abe` passed [PR CI](https://github.com/Xivonaut/flaremp/actions/runs/46648844454) and [push CI](https://github.com/Xivonaut/flaremp/actions/runs/46648835376) but was not merged. Scratch-only prototype testing (three interleaved baseline/previous-candidate/prototype trials, same 514 ticks) showed distributed median CPU 0.635 / 0.620 / 0.759 seconds and dense 4.439 / 4.200 / 4.109 seconds. It therefore did not solve the small-view overhead.

The follow-up skips stage copying only for authoritative relevant views of at most 64 records that are bit-identical to the latest advertised state, checking mandatory carried delta bytes against the older confirmed ACK first. It retains the normal encoder and age update. Large stages reuse only cleared exact-capacity reserves, and those buffers never alias retained history. Same machine, Rust 1.85.1, original workload/commands above. Three sequential independent before/after CPU pairs:

| Layout | Pre-ADR-155 baseline CPU s | Follow-up CPU s | Median before → after |
|---|---|---|---|
| Distributed | 0.619 / 0.602 / 0.678 | 0.577 / 0.557 / 0.533 | 0.619 → 0.557 (-10.0%) |
| Clustered | 4.742 / 4.278 / 4.748 | 4.668 / 4.454 / 5.025 | 4.742 → 4.668 (-1.6%) |

Fresh independent 514-tick paced windows (baseline/follow-up, profiled/control):

| Layout/mode | Baseline host P50/P95/P99/max ms | Follow-up host P50/P95/P99/max ms | Loop P99 ms before → after | Misses before → after | CPU s before → after | RSS peak KiB before → after |
|---|---|---|---|---|---|---|
| Distributed control | 1.5/3.8/11.2/26.069 | 1.6/2.9/5.7/38.405 | 25.8 → 10.9 | 5 → 1 | 1.651 → 1.442 | 9,888 → 9,360 |
| Distributed profile | 1.8/3.1/8.1/16.620 | 1.7/2.4/4.9/11.956 | 18.5 → 8.3 | 1 → 0 | 1.651 → 1.336 | 9,908 → 9,364 |
| Clustered control | 9.2/15.2/19.1/53.344 | 9.4/16.6/25.1/56.265 | 26.2 → 31.4 | 3 → 5 | 5.817 → 5.942 | 163,200 → 161,708 |
| Clustered profile | 9.1/15.1/19.0/28.724 | 9.0/15.9/23.5/39.239 | 24.0 → 27.7 | 2 → 3 | 5.287 → 5.447 | 163,400 → 161,740 |

Distributed profile skips 89,472 complete no-op stage operations / 936,009 records; 33,552 ordinary stages acquire fresh buffers, zero large reserve acquisitions. Dense profile has 38,880 exact-capacity reused and 46,566 fresh stage acquisitions, no small no-op frames. The original history-duplicate record counts and all exact deterministic reports remain unchanged. Candidate control worst deadlines: distributed tick 30, 18.442 ms excess, outer phase microseconds 389/7,042/38,406/5,937; clustered tick 39, 47.032 ms excess, 1,609/14,081/56,265/8,409. All six candidate-control misses are host-dominant. These observations cannot isolate causes of scheduler delays.

All six paired unpaced 256-player and both 128-player 10,000-entity reports exactly match the pre-ADR-155 reference. All eight 514-tick paced reports also match exactly, with no change in delivered state, fairness, recovery, expiry, freshness, or budgets. Unit tests cover exact-size reserve pointer reuse without history aliasing, independent per-replica sharing, ACK/expiry/resync and small no-op mandatory carried upserts at the exact 62-byte limit, in addition to signed-zero and existing selection oracles. Local workspace: 368 passed; formatting and Clippy all-targets passed.

The sparse CPU regression from the first history-sharing candidate is not present in the new three-pair 514-tick workload. Dense CPU differences are small/mixed; the 25.1 ms control P99 and five misses are still above the sustained target. Do not equate 43.3% logical dense duplicate records with total RAM savings (fixture RSS fell only ~0.9%).

Additional independently launched four-retained-cycle control windows (1,028 ticks each; same args except `--retained 4`, candidate first, then baseline):

| Layout | Baseline host P50/P95/P99/max ms | Follow-up host P50/P95/P99/max ms | Loop P99 ms before → after | Misses before → after | CPU s before → after | RSS peak KiB before → after |
|---|---|---|---|---|---|---|
| Distributed | 1.5/2.7/18.2/46.704 | 1.6/4.7/26.1/153.007 | 43.1 → 64.8 | 12 → 27 | 3.261 → 4.658 | 9,884 → 9,472 |
| Clustered | 9.9/15.2/44.6/259.172 | 9.8/15.2/23.9/115.867 | 76.4 → 32.4 | 20 → 9 | 13.290 → 11.871 | 163,336 → 161,932 |

Both original and candidate complete reports match exactly over 1,028 ticks. Dense settled views 1,024/1,024 contain all 256 players, max settled view age five ticks, max accepted gap 31 ticks, peak payload/keyframe 271,215/205,392 bytes. RSS first/last closed/last window peaks in KiB: distributed baseline 9,500/9,852/9,852 vs candidate 8,940/9,472/9,304; clustered baseline 162,768/163,336/162,664 vs candidate 153,024/161,932/161,100. Each window had 35–37 samples total per process and zero unavailable. Worst candidate dense deadline tick 386, excess 116.258 ms, phase microseconds 1,347/39,569/101,830/6,844 (all nine host dominant); distributed tick 407, excess 155.687 ms, 829/23,874/153,007/11,310 (17 ingress and 10 host dominant). These observations include uncontrolled shared-host scheduling.

The longer distributed paced regression prompted a separate 1,028-tick unpaced CPU check pinned to logical CPU 2 using `taskset -c 2` (candidate first then baseline, three pairs, no paced sleeps). Original CPU s 1.293/1.763/1.759, candidate 1.405/1.348/1.367; median 1.759 → 1.367 (-22.3%), with one slower pair. The affinity pin is not exclusive core isolation. Exact reports unchanged. Collectively the deterministic work reduction and repeated unpaced CPU measurements support the finite optimization experiment, not a universal CPU or elapsed-tail speedup. The latest long distributed paced control fails P99 and misses; the long dense control meets P99 but misses deadlines. No sustainable/full-stack or 512/1,000-player acceptance; repeat on isolated target hardware and retain phase attribution.

### ADR-154 bounded replica work and paced control (2026-12-01)

Original 256-client single world, 10,000 entities, 514 ticks/two retained cycles, two fresh sequential processes per mode/layout. Same release toolchain (Rust 1.85.1), shared Linux x86_64 AMD EPYC 9V74, nine available logical processors, same 300,000 aggregate/205,392 keyframe/1,024 delta payload caps, 512 view entries, virtual loss and delay. `owned_impairment_profile 256 10000 180 1024 --paced-budgeted-recovery --layout <distributed|clustered> --retained 2 --fixed-timing --memory`, add `--unprofiled-host` for the control. Bash `time` user+system CPU separately from elapsed tick timings. Profiled mode includes inner clocks and aggregate counters, control only the outer timing. All eight complete deterministic reports match the ADR-153 exact independent unpaced reference, including visibility/freshness, 512 client-cycle outcomes each, no pressure/overflow; fresh 128/10,000 unpaced two-cycle reports match both legacy reference layouts exactly.

| Layout / mode / repeat | Host P50/P95/P99/max ms | Loop P50/P95/P99/max ms | Misses | CPU user+sys s | RSS peak KiB |
|---|---:|---:|---:|---:|---:|
| Distributed profile 1 | 1.5/3.8/27.0/101.832 | 2.2/4.8/73.6/157.900 | 17 | 2.439 | 9,892 |
| Distributed profile 2 | 1.5/3.9/25.3/59.790 | 2.2/5.3/49.0/115.862 | 8 | 1.940 | 9,892 |
| Distributed control 1 | 1.5/2.2/3.6/37.922 | 2.2/3.3/5.8/68.395 | 2 | 1.323 | 9,884 |
| Distributed control 2 | 1.5/3.0/31.2/99.821 | 2.3/4.5/50.9/148.964 | 11 | 1.937 | 9,884 |
| Clustered profile 1 | 10.6/18.9/35.0/178.973 | 12.6/24.3/56.9/200.432 | 12 | 6.926 | 163,188 |
| Clustered profile 2 | 9.9/16.1/47.5/120.032 | 11.7/18.3/73.5/127.592 | 11 | 6.448 | 163,180 |
| Clustered control 1 | 9.2/16.0/27.5/138.974 | 10.9/18.2/32.4/176.181 | 5 | 5.700 | 163,176 |
| Clustered control 2 | 9.7/15.9/26.5/46.486 | 11.2/18.2/33.2/75.833 | 5 | 5.706 | 163,176 |

All runs sampled first ten-second RSS window and final partial window (18–19 total available samples, zero unavailable); distributed first peaks 9,472–9,496 and final peaks 9,884–9,892 KiB, dense first peaks 162,772–162,840 and final peaks 163,176–163,188 KiB. Dense final minima 84,432–84,440 profiled versus 148,724 control. Short isolated whole-process measurements, not leak-free or full-stack acceptance. Control host subphase samples absent, outer P99/histograms remain comparable; tails exist without inner instrumentation. Same exact work-counter totals in both profiled repetitions of a layout:

| Logical count per 514 ticks | Distributed | Clustered |
|---|---:|---:|
| No usable baseline / confirmed-only / carried stage | 7,024 / 9,228 / 113,796 | 1,924 / 8,229 / 77,217 |
| Relevant records | 1,360,424 | 44,733,440 |
| Carried clone input records | 1,190,457 | 39,535,104 |
| Staged records | 1,286,907 | 43,748,352 |
| Mandatory fallback decisions | 0 | 1,316 |
| Selection candidates / admitted | 27,390 / 27,390 | 11,448,440 / 995,558 |
| Emitted upserts / removes | 145,407 / 0 | 3,904,660 / 0 |

Worst profiled dense run 1 tick 37: 167.284 ms excess, 178.973 ms host (167.720 ms replication; relevance/staging/selection/frame/enqueue/residual 29.400/72.685/20.242/15.665/23.405/6.322 ms), 142 deliveries, 114 aggregate deferrals, 263,193 payload bytes/115,533 keyframe bytes; 142 carried stages, 72,704 clone input records, 32,122 selection candidates/3,593 admitted. Run 2 tick 266: 94.447 ms excess, host 120.032 ms (118.082 replication, staging 68.337 ms), 235 deliveries, 21 deferrals, 221 carried and 14 confirmed stages; 113,152 clone input records and 53,854 candidates/3,819 admitted. Distributed worst run 1 tick 284: 126.757 ms excess, host 101.909 ms and pre-host 47.536 ms; second run tick 13 pre-host 88.438 ms and host 24.435 ms. No claim that staging alone causes shared-host spikes. Logical counter totals do not measure actual memory traffic.

**Controlled optimization experiment:** dense eligible candidate volume motivates avoiding repeated baseline binary lookups over already ID-sorted candidates. Same Rust release, exact unpaced two-cycle workload, separate processes, no profiling in the host, user+system process CPU. Initial unrestricted cursor prototype: three before/after dense pairs 5.121→4.342, 4.894→4.637, 4.359→4.253 seconds; distributed 0.555→0.681, 0.628→0.548, 0.569→0.679 seconds, inconsistent. Retain the old binary lookup for small baselines (<=64) and use the forward cursor only above that bound; final comparison in reverse execution order (candidate then baseline) on the same conditions:

| Layout / pair | Baseline CPU s | Gated cursor CPU s |
|---|---:|---:|
| Distributed 1 | 0.663 | 0.819 |
| Distributed 2 | 0.894 | 0.602 |
| Distributed 3 | 0.591 | 0.621 |
| Clustered 1 | 5.227 | 4.724 |
| Clustered 2 | 4.997 | 4.775 |
| Clustered 3 | 4.736 | 4.485 |

All three final dense pairs reduce combined process CPU by 4.4–9.6%; median 4.997→4.724 s (5.5%). Distributed variations are inconclusive; no claim of improvement. The cursor changes lookup work only, not copies, selection priorities or caps. These are whole-fixture CPU measurements including client emulation/setup, not isolated writer CPU or a proof of scaling. All 24 candidate experiment reports (including discarded unrestricted prototype) match the exact prior reference.

Final gated-cursor paced repeat, same configuration/commands as the initial table. All eight final reports and all four profiled aggregate work counters match their pre-optimization references exactly.

| Layout / mode / repeat | Host P50/P95/P99/max ms | Loop P50/P95/P99/max ms | Misses | CPU user+sys s | RSS peak KiB |
|---|---:|---:|---:|---:|---:|
| Distributed profile 1 | 1.6/5.3/29.8/89.373 | 2.3/15.3/73.5/154.440 | 14 | 2.576 | 9,892 |
| Distributed profile 2 | 1.7/5.8/29.2/78.567 | 2.5/7.4/55.2/108.679 | 16 | 2.474 | 9,892 |
| Distributed control 1 | 1.7/2.1/4.3/48.948 | 2.3/3.4/5.9/95.506 | 2 | 1.411 | 9,888 |
| Distributed control 2 | 1.5/2.6/6.1/13.101 | 2.2/3.8/7.0/31.087 | 0 | 1.308 | 9,888 |
| Clustered profile 1 | 9.6/15.4/33.6/298.963 | 11.6/20.0/34.8/318.625 | 6 | 6.418 | 163,192 |
| Clustered profile 2 | 9.3/14.9/32.6/153.052 | 11.0/17.4/44.2/178.227 | 7 | 5.809 | 163,188 |
| Clustered control 1 | 9.3/15.3/29.7/136.151 | 11.1/17.9/38.0/171.559 | 7 | 5.931 | 163,184 |
| Clustered control 2 | 9.4/16.5/27.9/47.721 | 11.0/18.8/38.5/92.182 | 8 | 5.877 | 163,180 |

Final RSS 18–19 available samples each: first/final peaks 9,476–9,496 / 9,888–9,892 KiB distributed, 162,780–162,840 / 163,180–163,192 dense. Dense profile worst tick 38, excess 285.478 ms, lag/pre/host/post 0.186/5.227/298.963/14.433 ms, inclusive replication 296.008 ms (relevance 66.791, staging 113.813, selection 23.195, frame 33.735, enqueue 47.042, residual 11.430 ms); 196 deliveries/60 aggregate deferrals, 263,684 payload/51,348 keyframe bytes, 192 carried and 4 confirmed stages; 98,304 cloned records, 45,574 candidates/4,017 admitted. Dense outer-only control still misses 25 ms P99; paced CPU does not establish improvement in control mode even though unpaced dense paired CPU did. Retain the proven exact ordered lookup and document mixed elapsed evidence, no sustained performance or memory acceptance. Next: isolate carried-state cloning/retention and immutable history duplication with allocation-aware counters and controlled comparisons, then explicit versioned 512+ crowd visibility contract. Do not claim 512 or 1,000 acceptance from this result.

Final local verification: 365 Rust tests (three additions: branch/counter parity, paced outer-only control parity, 64/65-record lookup boundary and sparse late/missing baseline IDs against the independent map oracle); 215 strict Node tests against rebuilt native binaries and fixture examples, zero failures/ignored/skips. fmt, warning-denied Clippy, workspace all-target check, release workspace/fixture builds passed. Both new one-cycle dense paced smoke commands passed with exact report parity. Final 128/10,000 two-cycle reports still equal ADR-153 references in both layouts. Exact Linux/Windows CI remains required.

ADR-154 exact-head acceptance: `26a6110251c3669f9cdf356f37036131248b3df4` passed [PR 46643452089](https://github.com/Xivonaut/flaremp/actions/runs/46643452089) and [push 46643440774](https://github.com/Xivonaut/flaremp/actions/runs/46643440774): eight green jobs, both new paced 256-client smoke modes on both platforms, six non-expired nonzero artifacts per run with exact head and SHA-256 metadata. Local core blobs matched all 201 paths; already merged website and web-ops blobs were retained byte-for-byte, synchronized main unchanged through merge. PR #13 merged at `b1c1d7bac486944bbbd79e1c5d329d2c6e3befa3`. Private owner-server archival of all six exact PR ZIPs completed, each SHA256SUMS verification OK. No game deployment, release or sustained performance acceptance. Next ADR-155.

## CI diagnosis and acceptance

On 2026-12-01, exact head `6cd2e5540616fca890bd692adeee7c38f7ee000d` (push 46542444540 / PR 46542453716) reached actual runner steps on both platforms. Both independent Node fixture jobs passed. The Linux and Windows native jobs reached the warning-denied Clippy step after their workspace tests and failed on the same `clippy::assertions_on_constants` diagnostic (Rust stable 1.100.1, `crates/flare-server/src/soak.rs:904`). Replace the runtime constant platform assertion in the existing sampler test with compile-time platform selection: Linux must start and finish the sampler; other platforms must return unsupported. No lint suppression, CI weakening or platform feature change. Recheck the new exact head and artifacts before merge.

M01 acceptance: follow-up exact head `063b241e9c192d16085a0358258b612e9b2e6a75` [PR run 46542814281](https://github.com/Xivonaut/flaremp/actions/runs/46542814281) and [push run 46542807800](https://github.com/Xivonaut/flaremp/actions/runs/46542807800) both completed successfully. Each has four green jobs (Linux/Windows native, Linux/Windows Node), and six expected non-expired artifacts with nonzero archive size and SHA-256 metadata. PR artifacts: Linux simulator 15435964814, server 15436568716, client 15435829806; Windows simulator 15436269353, server 15436798612, client 15437023184. The checked head and base were unchanged and clean; PR #1 merged at `fca7b59e1706a9db755f20c48812a6aea6a28acb`. This verifies the configured foundation fixture CI, not a released production client/server.

Next owned-sync branch: `owned_pose_prediction_recovers_explicit_input_loss_reordering_and_handover` in `flare-sim/tests/impairment.rs` exercises two actual framed local endpoints with negotiated triplets and the same client predictor. Six ticks include one held input replayed until a newer committed sequence supersedes it, a rejected reordered input, and one rejected old-generation submission after transfer. The prior owner's pending history is retired on omission, the new owner's generation starts its own sequence, and its final predicted pose equals the committed server position. Local targeted test and full 343 Rust tests, format, Clippy, all-target check and release build passed. No Node or production source changes. This is a deterministic explicit fault regression, not a statistical virtual loss profile, elapsed capacity or network test.

On 2026-11-25, workflow run 45681602462 at `cf55397` failed both matrix jobs. Both job step queries were empty, log endpoints returned 404 BlobNotFound and no artifacts were listed. One authorized retry of the same run also failed both jobs without step metadata. This does not establish whether source, runner setup, permissions, or runner infrastructure caused the failure. On 2026-11-28, run 46152600800 at `885185a` still failed all four configured jobs without step/log evidence. A previously available local Rust 1.85.1 toolchain was located and used for a fresh offline Linux rebuild; incompatible newer library calls, format and lint findings were fixed. Local format, all 176 Rust tests, Clippy, all-target check, release build, 22 native smoke commands, all 184 strict Node tests and 19 Node smoke commands passed. GitHub stable Linux/Windows outcomes and published private CI artifacts still require verification.

For the next attempt, inspect both independent job matrices, exact commit, step conclusions and logs. If both fail before reporting steps, an owner with Actions access should check runner availability, repository Actions permissions and service/billing status through the official GitHub interface; do not change repository visibility, disable required checks, expose credentials, or use unrelated runners. If a step actually reports an error, fix that diagnosed failure and rerun the exact new commit. Require all Linux/Windows jobs green, all expected native artifacts present, no conflict or parallel head/base changes, and the recorded milestone acceptance criteria before any merge into main.

On 2026-11-30, exact previous head `d71a85ac1c5f97845e8232d20faff56cfc5d4b15` check-run metadata additionally showed one annotation per failed job (eight jobs across push and PR), with empty output title/summary/text. The available GitHub connector rejects the linked annotation endpoint, so the annotations could not be inspected. An authorized repository owner should first inspect the check annotations in the official Actions run UI (push 46435610053 / PR 46435624435); no root cause can be inferred from annotation counts alone.
