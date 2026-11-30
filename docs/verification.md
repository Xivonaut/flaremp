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

## CI diagnosis and acceptance

On 2026-11-25, workflow run 45681602462 at `cf55397` failed both matrix jobs. Both job step queries were empty, log endpoints returned 404 BlobNotFound and no artifacts were listed. One authorized retry of the same run also failed both jobs without step metadata. This does not establish whether source, runner setup, permissions, or runner infrastructure caused the failure. On 2026-11-28, run 46152600800 at `885185a` still failed all four configured jobs without step/log evidence. A previously available local Rust 1.85.1 toolchain was located and used for a fresh offline Linux rebuild; incompatible newer library calls, format and lint findings were fixed. Local format, all 176 Rust tests, Clippy, all-target check, release build, 22 native smoke commands, all 184 strict Node tests and 19 Node smoke commands passed. GitHub stable Linux/Windows outcomes and published private CI artifacts still require verification.

For the next attempt, inspect both independent job matrices, exact commit, step conclusions and logs. If both fail before reporting steps, an owner with Actions access should check runner availability, repository Actions permissions and service/billing status through the official GitHub interface; do not change repository visibility, disable required checks, expose credentials, or use unrelated runners. If a step actually reports an error, fix that diagnosed failure and rerun the exact new commit. Require all Linux/Windows jobs green, all expected native artifacts present, no conflict or parallel head/base changes, and the recorded milestone acceptance criteria before any merge into main.
