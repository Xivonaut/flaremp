# Local world checkpoint revisions (v1)

The original synthetic world can be restored before admitting any local endpoint. A capture represents committed state, not input waiting for the next tick. The CLI supports explicit after-shutdown saves and opt-in periodic background persistence; no file operations execute inside the 30 Hz tick loop.

## Operator workflow

Use a private, operator-controlled directory and unique filenames on a local hard-link-capable filesystem (for example ext4 or NTFS). The file store never replaces an existing revision.

```sh
cargo run --locked -p flare-server -- --ticks 3 --checkpoint world-001.flw
cargo run --locked -p flare-server -- --ticks 3 --restore world-001.flw --checkpoint world-002.flw
```

The initial CLI host without a restore is empty. To create non-player fixtures, use the trusted local Host APIs and capture with `host.world().capture_checkpoint()`; use `checkpoint::write_revision` to publish.

## Periodic background persistence

Use an existing trusted directory, preferably a fresh directory for each new offline history. The optional arguments must be supplied together:

```sh
mkdir world-revisions
cargo run --locked -p flare-server -- --ticks 90 --checkpoint-dir world-revisions --checkpoint-every 30 --checkpoint-max 3
```

At completed positive world ticks divisible by the interval (1–108,000), the writer copies the committed world if no checkpoint is outstanding. A separate worker encodes the existing format, validates it and publishes `tick-00000000000000000030.flw` (for tick 30), etc. An optional `--checkpoint-max` limits accepted revisions to 1–120 per run (default 120; at most 39,603,840 bytes of final full-size files per run). Files are never overwritten or automatically deleted. When restoring, the interval follows the restored world tick, not the elapsed run tick. Use a new directory or ensure no due revision filename exists; existing files cause a reported failure. Choose a different path if also using the final `--checkpoint NEW_FILE`.

Only one capture is permitted in flight, including a completion awaiting consumption. A due tick while busy is skipped, not queued; a due tick after the per-run budget is exhausted is also skipped. The CLI reports submitted/written counts, skipped-busy/limit counts and the last successfully written tick. Simulation stops before graceful worker drain/join; a storage error stops an opted-in run at the next observed boundary (or returns an error at shutdown) with its revision tick. A wedged OS filesystem call can delay final joining, not the active tick loop. There is no automatic retry, guaranteed recovery interval, database/journal, cross-process writer coordination or automatic lifetime disk retention. The operator must preserve and manage old revisions explicitly.

After interruption, a sibling `.pending` file may remain. It is never accepted as a revision; leave it for inspection and choose a new final filename. Verify the intended final revision before retrying: a directory-sync or staging-cleanup failure can be reported after a valid final file has been published. If the newest final file is damaged, explicitly restore an earlier known revision into a fresh host and save with a new name. Keep the damaged file for investigation. No automatic retention, deletion, fallback, or audit journal is implemented. Do not start concurrent writers from the same history or restore while the old host is alive.

## Read-only catalog and explicit latest-published recovery

Stop the old authority and its persistence worker first. The directory and all parents must be operator-controlled and remain unchanged during inspection/recovery. For the periodic filename format only:

```sh
cargo run --locked -p flare-server -- --inspect-checkpoints world-revisions
cargo run --locked -p flare-server -- --restore-latest world-revisions --ticks 3 --checkpoint recovered.flw
```

The catalog reads only one directory level, counts **all** entries against a 256-entry cap and rejects overflow instead of returning a partial catalog. Exact `tick-<20 decimal digits>.flw` names whose numeric value fits u64 are sorted by numeric tick. Each file is regular, bounded and independently decoded/CRC-checked; its internal tick must match the name. Direct symlink files and direct symlink catalog roots are rejected. Other names are counted as ignored, not opened; canonical `.flw.pending` siblings are counted separately, including the highest pending tick, and never read or deleted. A published file with the same tick as a leftover pending name can still be valid. The inspection command is exclusive and does not start a host, publish or alter anything. It returns a diagnostic summary and a status per published tick (`Valid`, `Invalid`, `Unreadable`, `TickMismatch`); successful inspection does not mean all revisions are valid.

`--restore-latest` is a separate explicit operator choice, mutually exclusive with `--restore FILE`. It selects the highest canonical published name and validates that file and its internal tick before host startup. If no published name exists or the newest published file fails validation, recovery fails without trying any older file. Older files are not validated by this selection; use inspection for the full catalog. A newer pending-only name is reported, not treated as committed. Manual files with noncanonical names are still usable through explicit `--restore FILE`. For intentional rollback choose a specific reviewed revision and a new history directory; never remove/overwrite pending or final files automatically. This is offline recovery, not live failover, freshness proof, cryptographic authentication, crash/power-loss validation, or database migration.

## Native process restart fixture (ADR-129)

Build `cargo build --locked --release -p flare-server --example checkpoint_restart_fixture`, then set `FLARE_CHECKPOINT_RESTART_BIN` to the freshly built example (use `.exe` on Windows). Run `node examples/transport-fixture/checkpoint-restart-profile.ts 9999`. The supervisor creates a unique private temporary directory and uses two local owned native processes. The first publishes tick 4 with 9,999 non-player entities and one ephemeral player, moves a leased vehicle and NPC for two later unpersisted ticks, and leaves an intentionally incomplete pending file. The supervisor captures the exact saved bytes and confirms the source process was forcibly stopped before launching recovery. The fresh host verifies every saved entity, restores tick 4, advances saved lease generations, discards the old session and admits a new one, sends a full initial view and moves the newly leased vehicle. A new manual tick-5 file is written without replacing any source. The supervisor checks exact source and pending file preservation and independently checks recovered header/generations. Its temporary files are removed after the owned processes stop. The output SHA-256 is an exact-byte observation, not an approved checkpoint signature.

This intentionally loses the two unpersisted live ticks; the pending file is a deliberately constructed incomplete fixture, not evidence of a real interrupted disk write. No simultaneous live worlds, automatic startup, arbitrary crash detection, persistent players/accounts/resources, advanced filesystem durability (including Windows power loss), or global ownership fencing is established by this profile. Real ownership epochs and durable allocation across lost unpersisted updates remain separate gates.

## Combined world/character position checkpoint (ADR-130)

The opt-in `Host::capture_population_checkpoint(scope)` captures a committed tick, with the existing non-player FLW checkpoint plus up to 128 original synthetic account/character IDs and their authoritative position/dimension. `write_population_checkpoint(path, &capture)` publishes a new `.flwc` file using the existing exclusive local publication procedure. `read_population_checkpoint(path, expected_scope)` reads a bounded regular non-symlink file and validates the exact envelope; `Host::from_population_checkpoint(&bytes, expected_scope)` creates a fresh host with no active client/session. The scope is an independently specified nonzero local world label, not authentication. `admit_saved_fixture(account, new_connection, character)` is trusted local only, requires an exact matching unclaimed pair, allocates fresh IDs above the saved high-water and starts a new input/replication history. A failed admission does not consume the record. Remaining unclaimed slots are reserved against ordinary admission/spawn; recapture at the same scope preserves remaining unclaimed records and current players. No client input record can select a saved position or account. In an unscoped host, still capture before disconnect/shutdown; the opt-in scoped lifecycle below retains offline records.

FLWPC v1 layout (little endian): 8-byte `FLWPC001` magic, u64 scope, u32 embedded FLW length, u32 character count, exact FLW v1 bytes, character records of 32 bytes (u64 account, u64 character, u32 dimension, three f32 coordinates), CRC-32/ISO-HDLC over all preceding bytes. Maximum accepted buffer bound 334,156 bytes; total population ≤10,000, at most 128 characters; unique account/character and increasing nonzero character IDs, finite world-bounded coordinates. The original FLW CRC and validation also apply. CRC detects incidental corruption, not authorization or signature. No implicit restore, old input queues, old players/entities/session IDs, owner leases, automatic account journal or historic FLH correction interoperability; `.flwc` is explicitly selected only, not a canonical FLW revision. Future storage must provide transactional character/economy/resource persistence, scope identity and anti-rollback, durable authority fencing and authenticated admission.

ADR-153 explicit local capacity: the previous limits above describe the default. `PlayerCapacity::new(256)` and the corresponding `*_with_capacity` reader, writer, latest catalog, host restore and periodic worker APIs accept up to 256 records, bounded to 338,252 bytes, still with total entities plus unclaimed characters ≤10,000. The independently supplied capacity (not a file field) governs validation; legacy readers reject larger rosters and the same v1 bytes remain canonical. In offline population CLI mode use `--player-capacity 256` explicitly for restore/restore-latest and subsequent checkpoint publication; no default change or automatic upgrade. Workers reject mismatched configured capacity before capturing. This is trusted offline fixture handling, not a database or network migration feature.

Run `cargo run --locked --release -p flare-server --example population_profile -- 128 10000` for an original full-capacity combined capture, exclusive publication, cold restore, matching fresh readmission and 128 initial full views. No real game/network, no database or production failover timing.

### Scoped logout and re-admission lifecycle (ADR-131)

Enable `Host::default().with_population_scope(scope)` before admitting synthetic players (an already scoped, stopped or active/suspended host refuses reconfiguration). Restored `.flwc` hosts are automatically scoped. A scoped host refuses zero account/character IDs. Permanent disconnect without grace, grace expiration, explicit trusted `logout_fixture(session)` even during grace, and graceful shutdown transfer the last committed position/dimension into the reserved unclaimed set while removing the session, entity, endpoint, pending inputs and lease owners. A suspended session stays in the world during grace and may resume with the same session/entity/sequence; only permanent finalization creates the retained record. `admit_saved_fixture` creates a new session/entity/input sequence after permanent logout; normal admission cannot reuse a reserved account/character. The bounded population includes active, suspended and offline records together (128 total original synthetic characters, not an unlimited offline account catalogue). Unclaimed capacity remains reserved. Repeated shutdown is idempotent.

This retention is in memory until an explicit `.flwc` publication; capture after graceful shutdown is supported on a scoped host. No disk I/O on ticks, no automatic logout journal or crash-proof commits of later unpersisted changes. The old unscoped behavior and FLW format are unchanged. Run `cargo run --locked --release -p flare-server --example population_profile -- 128 10000 --logout-cycle` to verify 128 explicit logouts, two separate immutable `.flwc` captures/restores and matching fresh admissions.

### Periodic background combined checkpoints (ADR-132)

Create `PeriodicPopulationCheckpoints::start(private_directory, scope, interval_ticks, revision_limit)` and pass it to `Host::run_with_population_checkpoints` (or the bounded measured `run_profiled_with_population_checkpoints`). Host must already have the matching scope. The interval is 1–108,000 ticks and limit 1–120 accepted revisions; at most one outstanding job including undrained completion. Capture is an immutable typed copy from the committed world/character roster after a due tick. No FLW encoding, CRC, disk I/O or waiting for the worker in the tick hook. Worker performs the original envelope validation and exclusive publication under `tick-<20 digits>.flwc`. Busy or limit skips are counted; storage errors stop the host and are reported after draining. Accepted work drains after shutdown. A final shutdown checkpoint is not automatic if the last tick was skipped or not due. An operator may manually publish a new revision after shutdown.

For explicit offline recovery, `read_latest_population_checkpoint(directory, expected_scope)` scans at most 256 directory entries, selects only the largest canonical published `.flwc` tick, independently validates the expected scope and internal tick, counts pending names without opening them, returns the captured exact bytes and never tries an older revision on corruption. FLW catalog remains separate. This does not authenticate the source or prove a global revision lineage; trusted private storage and stopped previous authority required. The revision limit is per worker, not a global retention policy. Run `cargo run --locked --release -p flare-server --example population_periodic_profile -- 90 30` to exercise two full-capacity original paced layouts and validate each latest restored roster. No guaranteed durable per-logout commit or power-loss recovery.

### Scoped population CLI (ADR-133)

In the finite native server executable, `--population-scope` must be the first option, followed by an independently specified nonzero scope. It opts into an isolated local mode (default 30 ticks, maximum 108,000 per run). No client connects or claims a retained character through this CLI. Stop any previous authority first.

```sh
# First create an empty, private population-revisions directory.
cargo run --locked -p flare-server -- --population-scope 7 --ticks 30 --checkpoint initial.flwc
cargo run --locked -p flare-server -- --population-scope 7 --restore initial.flwc --ticks 30 --checkpoint-dir population-revisions --checkpoint-every 30 --checkpoint-max 1
cargo run --locked -p flare-server -- --population-scope 7 --restore-latest population-revisions --ticks 30 --checkpoint-dir population-revisions --checkpoint-every 30 --checkpoint-max 1 --checkpoint final.flwc
```

Choose direct manual restore or latest catalog restore, never both. A fresh host or explicit file restore may publish periodic revisions only in an existing empty private directory; continuation of a nonempty catalog requires that same canonical directory as the validated latest source. A different empty destination is allowed for an explicit stopped migration. All existing entries plus the requested periodic revision budget and any colocated manual output must fit the 256-entry scan bound; an additional manual output alongside a latest catalog must also fit. No automatic pruning, rollback, overwrite or recovery fallback. Pending entries count toward the bound and remain untouched. Specify a smaller limit as needed (default 120). The global simulation tick plus requested run length must not overflow.

The optional final manual capture occurs only after successful host stop and worker drain, to a new non-`tick-` filename ending in `.flwc`. A pre-existing output or pending name is rejected before ticking; the actual publication still uses exclusive creation and validates the full envelope. Periodic and manual publications are separate, not one transaction. A failed manual write after successful periodic writes does not delete those revisions; inspect all outputs before retrying. Paths and all parents must remain private and operator-controlled; preflight is not a cross-process lock. Scope is not authentication. The old FLW, resource/config, correction/history and pipe modes cannot be combined with this mode. The CLI reports start/end ticks, retained roster count, latest pending count, periodic outcomes and encoded snapshot totals, not identity values or authenticated administrative data.

### Combined population owned-process restart (ADR-134)

Build the existing separate test example `cargo build --locked --release -p flare-server --example checkpoint_restart_fixture`, set `FLARE_CHECKPOINT_RESTART_BIN` to that owned executable (with `.exe` on Windows), and run `node examples/transport-fixture/checkpoint-restart-profile.ts 128 --population`. Only 1–128 players are accepted; every run has 9,872 original non-player entities, including one leased vehicle. This is intentionally separate from the server CLI and never opens a socket.

The first process admits fixed original identities, commits four movements, then assigns the deterministic active/suspended/offline classes (43/43/42 at full capacity). It publishes the scoped combined tick-4 file, advances active players two ticks, queues one more movement per active client without applying it, and exclusively creates an incomplete pending fixture. A bounded supervisor independently validates the fixed report, lengths, header, identities, positions, scope, expected tick and generation. It confirms termination of the owned source before starting the recovery executable. No arbitrary process selection or retry.

The replacement reads only the validated latest published tick 4; all old player sessions, queued inputs and lease owners are absent. It verifies every non-player saved record, reconstructs fresh sessions/entities above the saved high-water from exact trusted account/character matches, emits a full view with sequence zero for every participant at tick 5, commits one independently chosen new movement per participant at tick 6, then shuts down and publishes a distinct recovered manual `.flwc`. The supervisor validates the exact saved and recovered character records (saved x unchanged, new y movement only), non-player parity except the fenced vehicle generation, and unchanged source and pending bytes. Original ticks 5–6 are intentionally lost, not replayed. A corrupt newest publication, mismatched count, existing output or unsupported arguments fail closed; no fallback to an older revision. This is a supervised deterministic unpaced local test, not zero-data-loss, a crash-safe account database, automatic external restart, or proof of real-world recovery time.

### Moving population persistence profile (ADR-135)

```sh
cargo run --locked --release -p flare-server --example paced_profile -- 600 1024 --fixed-input --oscillating --population-checkpoints --phases
```

The population-specific phase summary accepts 30–3,600 ticks and requires fixed oscillating input and phase mode. It starts a scoped host, reuses the exact existing 128/10,000 distributed and clustered moving fixtures, validates received encoded views, and creates only a newly owned temporary directory per layout. The worker is limited to one outstanding capture, every 30 ticks, at most 120 accepted publications; due and skipped counts are explicit. All tick work, phase and local applied-view delay statistics use fixed histograms. The extra hook histogram covers every tick; the copy histogram covers only actual typed captures, not busy/limit skips. Both are subsets of tick work and overlap unattributed time. The worker encodes and publishes off-thread; elapsed run metrics exclude final worker drain. No disk completion timestamp or I/O attribution claimed.

After shutdown, validate all published scoped files and their saved internal tick, original roster identities and unchanged non-player records. Compare latest to final retained roster only when the tick matches; compare exact positions against same-tick locally accepted client views only where available, reporting coverage even if zero. Explicitly recover latest, verify all 128 matching admissions above saved high-water and fresh full views, outside timing. No assumption that the last publication was the final tick, no automatic retry or fallback. This is local finite load evidence, not a database/physical-network/soak guarantee.

## Compare saved revisions before recovery

Use two explicitly selected trusted files from a stopped history:

```sh
cargo run --locked -p flare-server -- --compare-checkpoints world-001.flw --against world-002.flw
cargo run --locked -p flare-server -- --compare-checkpoints world-001.flw --against world-002.flw --entity 42
```

Both files must independently pass the same v1 decoder before any output. The decoder returns the exact saved records; it does not start a world, advance ownership generations or restore sessions. The directional summary identifies both snapshot ticks and allocation high-water marks, and exact added, removed, modified and unchanged counts. A modified entity compares same numeric ID, kind, dimension, f32 position bits (including signed zero) and raw saved ownership generation. All change records are ordered by ID and bounded to at most 20,000 (the union of two 10,000-entity snapshots). The CLI prints at most the first 64 with the omitted count, or a single explicitly requested changed entity; `change=none` means unchanged or absent in both. It is exclusive with all restore, host, checkpoint and config flags and cannot modify any file.

IDs are comparable only within a known logical history; the diff does not prove lineage, authenticate either snapshot or establish causality between ticks. The before/after order is explicit even if ticks or high-water marks regress. Comparing raw saved generations matters because actual restore intentionally advances/fences them. The comparison is a read-only inspection precursor to targeted compensating corrections; no automatic patch, live world injection, ID revival, generation rollback, role authorization, durable audit or database transaction is implemented.

## Prepare a targeted offline spatial correction

For a stopped, independently understood common history, choose the current checkpoint and a strictly older historical checkpoint. Preview selected existing non-player IDs first:

```sh
cargo run --locked -p flare-server -- --correct-checkpoint current.flw --from historical.flw --entity 42 --entity 73
cargo run --locked -p flare-server -- --correct-checkpoint current.flw --from historical.flw --entity 42 --entity 73 --output corrected.flw
```

The first command is read-only. The second independently revalidates both sources and the same selection, then publishes a single new immutable candidate via the existing no-replace file store. The current simulation tick and allocation high-water remain unchanged; this is an offline alternative at that tick, not a simulated step. A canonical periodic `tick-<20 digits>.flw` output name is rejected, as is a `.pending` destination; choose a new manual filename. The candidate is not automatically selected by `--restore-latest`. Keep both source files, review the candidate with `--compare-checkpoints`, and explicitly restore it into a fresh offline history only after confirming it is intended. Do not start the old authority concurrently.

All-or-nothing validation requires a nonempty selection of at most 128 distinct nonzero IDs, present in both captures with the same kind, historical tick strictly older and historical high-water no greater than current. The source generation for a selected dynamic record cannot be greater than the current generation. Only position (exact bits) and dimension are copied; no-op selections fail. All selected records must pass before a candidate is produced. All other current records, membership, kinds, raw generations and allocation marker are preserved byte-for-byte. No entity resurrection, deletion, ID reuse, ownership rollback, player restoration or live operation. Actual restoration still fences dynamic generations and excludes live sessions.

Both modes print a bounded sorted receipt with historical/current ticks, allocation markers, and each selected entity's historical, before and after records. Retain it with the two independent source files and candidate if reviewing an offline change. The receipt is derived from an immutable plan, not a durable authenticated audit record. Preview is not an approval pin; publication rereads and revalidates sources, and source files must remain unchanged and trusted. A publication failure after a final hard link may leave a valid candidate; inspect before retrying. No automatic correction, durable revision lineage, role-based editor, undo transaction or database integration is claimed.

## Self-contained correction evidence (FLC v1)

Instead of writing the bare candidate, publish one new `.flc` evidence file containing the exact two validated source captures, sorted selected IDs and exact candidate. Choose only one publication mode (`--output` or `--bundle`); preview remains read-only.

```sh
cargo run --locked -p flare-server -- --correct-checkpoint current.flw --from historical.flw --entity 42 --bundle correction-001.flc
cargo run --locked -p flare-server -- --inspect-correction correction-001.flc
cargo run --locked -p flare-server -- --extract-correction correction-001.flc --output corrected.flw
```

Publishing uses the existing exclusive sibling staging, file sync, no-replace hard link and Linux parent sync; one complete file contains all evidence without a partially published multi-file transaction. An interrupted `.flc.pending` is never accepted or overwritten. Inspection reopens a bounded regular `.flc` (direct symlinks rejected), independently validates both embedded FLW captures, reruns the same correction preflight and requires the candidate to match byte-for-byte. It prints the recomputed receipt, not a caller-supplied audit message, and needs no original paths or external files. Extraction repeats verification and writes only a new manual noncanonical FLW candidate (not `.flc`); it never starts a host. Explicit offline restore is still a separate choice. Source files and the evidence file are not modified by these operations. On publication/extraction error after a final link, inspect output before retrying.

Binary layout: ASCII `FLCOR001` (8 bytes), selected count and historical/current/candidate lengths (four little-endian u32, total header 24 bytes), strictly ascending distinct nonzero u64 IDs (1–128), then historical, current and candidate FLW v1 bodies in that order. Each body length is 32–330,032 bytes; total is exactly `24 + 8 * count + historical_len + current_len + candidate_len`, at most 991,144 bytes. Trailing/truncated/invalid content is rejected. Both source CRCs and all semantic validation run; candidate equality is exact, including generations and position bits. The candidate is reconstructed from recomputed records on extraction. No user-provided path or executable data is embedded.

This is a durable, self-contained *consistency* artifact, not a signed or authenticated audit log, global revision identity, proof of shared lineage or proof of operator approval. An actor who replaces all evidence with another internally consistent bundle can fabricate a different history. Retain independently trusted originals and restrict filesystem access; use external authentication/pins for trust, not the format itself. Filesystem crash/power-loss guarantees, actor identity, revision chaining, retention and database transactions remain open.

## Ordered offline correction history (FLH v1)

Several verified spatial corrections may now be collected as one immutable history. The first bundle's exact current capture becomes local revision `0`; each ordered bundle contributes one subsequent ordinal. An append requires the next bundle's exact current FLW bytes to equal the prior candidate, not merely the same tick, IDs or CRC. Stale/disconnected states and over-limit appends are rejected without modifying a history or publishing a result.

```sh
cargo run --locked -p flare-server -- --start-history correction-001.flc --output history-001.flh
cargo run --locked -p flare-server -- --append-history history-001.flh --bundle correction-002.flc --output history-002.flh
cargo run --locked -p flare-server -- --inspect-history history-002.flh
cargo run --locked -p flare-server -- --extract-history history-002.flh --revision 1 --output reviewed.flw
```

Each successful append publishes a **new** `.flh` file through the existing exclusive staging and no-replace hard-link store; earlier artifacts and sources remain intact. No directory scan, global head pointer or automatic cleanup. Inspect replays every embedded FLC and validates exact continuity before printing the bounded local parent/ordinal summaries. Extraction accepts revision 0 through the tip only after full-sequence verification, and publishes a new explicit manual FLW (not a canonical periodic name or `.flh`/`.flc`); actual restore remains separate. A corrupt later revision prevents even root extraction. Interrupted `.flh.pending` files and direct symlinks are rejected, not removed. Keep trusted sources and manage the history of immutable files explicitly.

Binary layout: ASCII `FLHIS001` (8 bytes), u32 little-endian count (1–16), then each complete canonical FLC v1 body prefixed by its u32 little-endian byte length. Ordinals derive from the exact order (parent n−1 for revision n); no embedded paths or unbounded records. Total length at most 15,858,380 bytes, no trailing data. Each FLC gets full independent replay validation. The current tick and allocation marker remain unchanged throughout this **offline spatial** chain, since correction does not simulate a new tick.

Local ordinals are not globally unique revision IDs. Returning to identical bytes at a different ordinal is permitted for compensating corrections; no anti-replay or stale-head proof beyond exact state continuity. A fully consistent alternative history can still be fabricated or selected by an operator. This is not authenticated lineage, role authorization, automatic undo, transactional database persistence, power-loss validation or a global latest-revision service. Prioritize independently authenticated source/head identity and durable audit before a live editor or mesh migration.

## Optional independent history approval

The internal Node fixture `sdk/fixture/history-approval.ts` adds independent approval of exact FLH bytes, before the existing mandatory native replay. The operator retains an expected `{ world, revision, sha256 }` pin and `{ world, reviewer, role: "offline-spatial-history-reviewer", publicKey }` grant outside the history and its detached signature. World/reviewer use portable IDs, ordinal is 1–16, digest is lowercase SHA-256 hex. The public key must be Ed25519. The signature is over canonical ASCII, each line terminated by LF:

```text
FLARE-OFFLINE-SPATIAL-HISTORY-APPROVAL/1
<world>
<reviewer>
<ordinal>
<sha256>
```

`encodeHistoryApproval(pin, reviewer)` forms these bytes for an independent reviewer; no private key or signing service is part of the verifier. The reviewer must inspect the exact history and its lineage before signing. `captureApprovedHistory(bytes, signature, expected, grant)` checks scope, exact signature, bounded header/count and digest and returns a detached copy. Store that copy exclusively in a trusted private directory and run native `--inspect-history` on those exact unchanged bytes before considering any manual extraction. The native replay validates all FLC bodies and continuity; signing alone never proves those invariants. The integration test uses an original native-generated FLH, plus independently signed corrupt bytes which native replay rejects. No automatic extraction, restore, rollout or role management. The operator must independently know the intended current head; a stale but independently selected pin is still valid. No global freshness, key rotation/revocation, durable identity service, multi-writer transaction or database enforcement.

Run `node --test sdk/fixture/history-approval.test.ts` for local signature checks. For strict native coverage, set `FLARE_SERVER_FIXTURE_BIN` to the freshly built release binary and `FLARE_REQUIRE_NATIVE=1`; both native matrix jobs are configured to require this integration.

### Single-file reviewed history (FLHA v1)

The optional local `history-review-cli.ts` owns the explicit two-gate workflow: capture a finalized `.flh`, raw 64-byte detached signature and independently retained world/head pin and reviewer public key (canonical 44-byte Ed25519 SPKI DER), verify the signature and digest, inspect the captured FLH with the separately selected trusted native server, and exclusively publish one `.flha` file. Reopening checks the stored statement against the independent pin, re-verifies the signature and digest, and reruns native replay. The key and expected pin must be independently maintained; never reconstruct trust from the record itself. No private key is accepted by the CLI.

```sh
node sdk/fixture/history-review-cli.ts publish history.flh reviewer.sig new.flha WORLD REVISION SHA256 REVIEWER reviewer-public.der target/release/flare-server
node sdk/fixture/history-review-cli.ts verify new.flha WORLD REVISION SHA256 REVIEWER reviewer-public.der target/release/flare-server
```

Replace the uppercase placeholders with the independently retained values and select the corresponding trusted `.exe` on Windows. The reviewer has already inspected and signed the canonical ADR-107 statement using an independent signing workflow. No key creation, signing, extraction or restoration is performed by these commands. Output is one JSON summary (world, reviewer, local ordinal, SHA-256, history and record lengths, mode). The original history and any previous records remain unchanged.

Canonical binary layout: ASCII `FLHAP001` (8 bytes), little-endian u32 statement length (1–256), u32 FLH length (12–15,858,380), exact canonical ASCII approval statement, raw 64-byte signature, exact FLH bytes. Total cap 15,858,716 bytes; no trailing data, keys, paths or executable payload. The pure encoder/capture verifies only cryptographic approval, not semantics; file publication/reopening additionally requires the native replay gate. One trusted local native server invocation with fixed `--inspect-history` arguments, a 10-second timeout and 16 KiB output bound; no shell. Private temporary sibling staging is removed on settlement. Publication flushes the new file and hard-links it without replacement. Filesystem parents must remain operator-controlled and protected from concurrent modifications, as in the existing recovery tooling; interrupted staging may remain and directory/power-loss durability is not claimed. If an error follows the final link, inspect the explicit result before retrying. Verification uses temporary disk space but does not change the record or publish anything.

This is self-contained local signed approval evidence, not a mandatory native restore policy, global authenticated revision log, trusted timestamp, freshness guarantee, multi-party approval, key registry/revocation or live administrative workflow. Old approved evidence remains valid if its old head pin is explicitly chosen.

### Offline world transfer preparation

The finalized `.flha` archive is a portable source artifact for original non-player world state. The explicit `world-transfer-cli.ts preview` verifies the independently pinned review and invokes native full-history extraction of the approved **tip only** in a temporary private directory. It reports the exact derived FLW SHA-256 and byte count, never writes a persistent checkpoint. A different operator/key must independently approve the source and destination instance IDs, transfer ID, history world/tip/digest and exact derived checkpoint digest. Both keys are independently trusted public Ed25519 SPKI DER; the locally configured reviewer and transfer approver must have distinct IDs and keys. The transfer role is limited to `offline-world-transfer-approver` and the exact world/source/destination. Canonical permit bytes from `encodeOfflineTransferPermit(pin, approver)` are ASCII LF-terminated lines:

```text
FLARE-OFFLINE-WORLD-TRANSFER/1
<world>
<source-instance>
<destination-instance>
<transfer-id>
<tip-ordinal>
<history-sha256>
<checkpoint-sha256>
<approver>
```

Retain the approved archive, independent expected pins, both public keys and raw 64-byte transfer signature separately. Copy these original data artifacts through an operator-controlled offline channel; the CLI does not perform transport. Example invocation (replace the uppercase placeholders using the independently retained operator configuration):

```sh
node sdk/fixture/world-transfer-cli.ts preview review.flha WORLD REVISION HEAD_SHA256 REVIEWER reviewer.der target/release/flare-server
node sdk/fixture/world-transfer-cli.ts stage review.flha WORLD REVISION HEAD_SHA256 REVIEWER reviewer.der target/release/flare-server SOURCE DESTINATION TRANSFER CHECKPOINT_SHA256 APPROVER approver.der permit.sig transfer-TRANSFER.flw
```

At the destination, `stage` verifies the permit signature and independent scope, reopens the exact approved archive, replays the entire native history and extracts only the pinned tip in private temporary staging. It compares the actual exact derived bytes to the approved checkpoint digest before writing a new manual checkpoint named `transfer-<transfer-id>.flw` in an explicit existing trusted destination directory. Publication flushes and links without replacement; no periodic tick filename is accepted. The source archive and all prior files remain unchanged. The review input's parent and output parent must be writable and trusted throughout; the native executable is selected separately by the operator. Extraction uses the fixed native `--extract-history` command, no shell, ten-second timeout and 16 KiB output bound; checkpoint size at most 330,032 bytes.

The strict native tests cover a one-record exact roundtrip and maximum 16-entry history with 10,000 records (128 corrections per entry), checking exact staging of the 330,032-byte tip without activation. The transfer permit confirms only local offline preparation. Instance IDs are independently supplied labels, not authenticated machine identity, and the transfer ID is not a global one-time token (the identical permit could stage into another directory). There is no automatic startup, restore, source shutdown, authority fencing, account/session migration, transport, durable consumption register or active handover. Before separately invoking raw `--restore`, the operator must stop the source, verify exclusive authority through a future fenced procedure, and recheck the exact destination bytes. This is not sufficient for live migration or global transactional recovery; dynamic ownership generations still advance on actual native restoration.

## Binary layout

All integer and IEEE-754 floats are little-endian. The fixed 28-byte header is ASCII `FLWCP001` (8 bytes), simulation tick (u64), allocation high-water mark (u64), and non-player entity count (u32). The tick must be at most half the u64 range. Up to 10,000 canonical 33-byte entity records follow:

| Field | Bytes |
|---|---:|
| Nonzero ascending entity ID, no higher than high-water mark | 8 |
| Kind (2 vehicle, 3 NPC, 4 object) | 1 |
| Dimension | 4 |
| X, Y, Z (finite, within world bounds) | 12 |
| Ownership generation (nonzero dynamic, zero static) | 8 |

The final 4 bytes are standard CRC-32/ISO-HDLC of all preceding bytes. Exact total size is 32 + 33 × count, at most 330,032 bytes. The reader reads at most one extra byte to detect oversize inputs. Wrong version, invalid count/length, checksum failure, duplicate or noncanonical IDs, invalid kinds/coordinates/generations and out-of-range ticks fail restoration before admission.

No account/character/player records, session tokens, player entities, pending commands, active owners, or replication baselines are stored. On restoration dynamic entities become server-owned and generations advance (exhausted generations stay exhausted). Allocation resumes above the recorded high-water mark. Choosing an earlier revision forks that offline history; newer discarded IDs may recur, so a fresh host and fresh endpoints are mandatory. This is not a global identity or mesh fencing mechanism.

## Durability and limitations

Validate bytes before writing, exclusively create the sibling staging file, write and sync it, then publish with a hard link that fails if the target already exists. Remove only the staging path created by this call. A filesystem without hard links fails closed. Linux also syncs the parent directory; Windows has no directory-sync guarantee in this implementation. No claims of power-loss recovery on specific disks or network filesystems. CRC is not cryptographic authentication; do not import untrusted checkpoints.

Future work: transactional storage, journal/replay, revision audit and targeted compensation, identity epochs, retention and backup policy, migration/export/import tooling, and crash/power-loss testing. The current format does not implement persistent player economy or production database recovery.
