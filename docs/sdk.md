# FLAREMP internal fixture authoring SDK (version 1)

This is a source-only, typed TypeScript authoring helper for original synthetic development fixtures. It is not a published SDK, game adapter, JavaScript host, package installer or general-purpose mod runtime. The authoring code runs locally at development time; the server never executes TypeScript or JavaScript. Use only reviewed operator-owned source and generated data in owned local test directories. No third-party downloads or executable paths are accepted by this interface.

## Example

Creator-language direction (planned): TypeScript first for config-selected gamemodes and independent server/client plugins, JavaScript-compatible authoring through the same versioned API after runtime verification. Server plugins compose resources under explicit budgets and permissions; client plugins are presentation-only, with HTML/CSS/TypeScript UI. C# and Lua are optional later runtime candidates, not currently supported or committed release requirements. No native DLL plugin loading or unrestricted scripting in the simulation writer. See the first-class package acceptance gate in [ROADMAP.md](../ROADMAP.md).

Node 24 can run erasable TypeScript syntax directly. From the repository root:

```sh
node --test sdk/fixture/index.test.ts
node examples/sdk-fixture/print.ts
cargo run --locked -p flare-server -- --fixture-config examples/sdk-fixture/server.flare --resource-dir examples/sdk-fixture/resources --program-dir examples/sdk-fixture/programs --ticks 3
```

`print.ts` prints the deterministic authored data to stdout; the checked-in `sdk-demo.flp` is the canonical sample. Its LF-normalized content is compared against the actual encoder in the Node tests and consumed by the Rust tests. If an operator edits the authoring source, review its generated output and supply matching program files in their own trusted directory. Running without `--program-dir` resolves only the three compiled-in example IDs, not SDK data files. The example `sdk-demo` (version `0.1.0`) is unavailable in that catalogue. The CLI should report three ticks, twelve completed work units, six inert resource outputs and zero faults. Rust integration tests also run the authored program with actual synthetic client admission and entity-count observations.

The authoring library `sdk/fixture/index.ts` exports the `FixtureProgram`, `Operation` and `Register` types, limits and `encodeFixtureProgram`. Example:

```ts
import { encodeFixtureProgram, type FixtureProgram } from "../../sdk/fixture/index.ts";

const authored = {
    id: "sdk-demo", version: "0.1.0", fuel: 2,
    start: [],
    tick: [{ op: "read-count", slot: 0 }, { op: "emit", slot: 0 }],
    stop: [],
} as const satisfies FixtureProgram;

const data = encodeFixtureProgram(authored);
```

The `Register` type restricts slots to 0–15; `set` and `add` require `bigint` to avoid JavaScript number rounding of signed i64 values. The encoder validates bounds and portable IDs even if callers bypass static types. The runtime tests use Node's type stripping, not a static compiler. A strict no-emit [`tsconfig.json`](../sdk/fixture/tsconfig.json) is included for locally installed TypeScript 5.8+ (`tsc -p sdk/fixture/tsconfig.json`); compiler availability and static verification remain pending in the current offline environment. No npm dependencies are installed or published.

## Typed metadata authoring (format 2)

`sdk/fixture/metadata.ts` exports `FixtureManifest`, `FixtureConfig`, `FixtureSelection`, `FixtureDependency`, `FixtureBudget`, `FixturePermission` and the pure `encodeFixtureManifest`, `encodeFixtureConfig`, `planFixtureMetadata` helpers. The config models one explicit gamemode and up to 63 other selections, each carrying its exact package version and explicit grant list (including empty grants). Manifests declare exact dependency versions, requested permissions and per-resource budget. The encoder preserves the existing format 2 / SDK 1, always 30 Hz, with canonical LF records. IDs/dependencies and grants/pins are sorted deterministically; permissions use the fixed native enum order. It checks portable IDs, exact numeric versions, bounded UTF-8 name, player ceiling, list/byte limits and integer declared budgets even when static types are bypassed. It does not parse arbitrary metadata or discover files.

`planFixtureMetadata(config, manifests)` returns an immutable config string, dependency-ordered manifest strings and declared aggregate budget. It checks exactly the selected set, correct kind, selected pin matches, every dependency's exact pin, requested permission subset of operator grants, aggregate budget, and a finite topological pass that chooses the lexicographically first ready resource before the gamemode. A rejected authoring plan has no effects. The native Rust parser/planner and supervisor independently validate actual selected files; authoring success is not activation authority, signature verification, real CPU/RAM enforcement or a replacement for native parity tests.

The original `examples/sdk-fixture/author.ts` now authors its config, manifest and program together. The Node test compares generated metadata to the existing checked-in LF-normalized files (excluding the config comment); the original lock remains unchanged. A read-only CLI prints the typed plan as JSON for review:

```sh
node examples/sdk-fixture/print-metadata.ts
```

No files are overwritten. Explicitly review authored strings and use the existing verified lock/staging and native preflight workflow for owned test fixtures. The static no-emit TypeScript project includes the new authoring module; no compiler was available for fresh static verification.

### Complete typed program preflight

`planFixturePrograms(config, manifests, programs)` in `sdk/fixture/program-plan.ts` composes the existing validated metadata plan with exactly one original fixed-operation `FixtureProgram` per selected manifest, with matching exact ID/version. It calls the canonical program encoder before checking required operation permissions against the manifest (extra operator grants cannot substitute), then checks each start/tick/stop phase's static operation count against program fuel and its combined event/UI output count against the manifest quota. This authoring-only gate intentionally rejects deterministic quota faults; the standalone raw program encoder remains available for explicit negative runtime fixtures. It returns immutable strings in dependency order, per-resource static phase counts, required permissions, instruction count, 128 register bytes, declared memory bytes and total operations/outputs per phase. `nativeResidentCheck: "required"` explicitly means the native instruction layout and memory ceiling must still be checked; arithmetic over evolving state and real CPU/RSS are not inferred or measured. It does not execute instructions, start a host, write files, or change native semantics.

```sh
node examples/sdk-fixture/print-program-plan.ts
```

This original example emits the full local authoring plan as JSON; its program, config and manifest match the checked-in fixture semantically. Four static tick operations and two possible inert outputs are counts, not a performance claim. Tests cover all phases, exact program selection and pin/grant failures, maximum 192 instructions per program and a 64-resource/4,096-operation tick plan.

## Program record format 1 (not manifest format 2)

Each selected manifest has exactly one expected `<id>.flp` in a trusted, explicit program directory. The parser uses the same bounded UTF-8 key/value line rules as resource metadata; program byte limit 8,192; unknown/duplicate/missing keys rejected. No directory scan, filename field, executable file path, fallback or package extraction. `format=1` here identifies **program records**, not the manifest/config format, which remains 2. `sdk=1` is required; `id` and `version` must equal the manifest and validated operator pin. All inputs parse before startup.

| Field | Contract |
|---|---|
| `format`, `sdk` | Both 1 |
| `id`, `version` | Selected manifest identity and exact release |
| `fuel` | Decimal integer 1–64 completed operations per phase |
| `start`, `tick`, `stop` | Comma-separated operation records, empty phase allowed; max 64 each |

Operation records (no spaces within a phase list):

| Data | Meaning | Required manifest grant |
|---|---|---|
| `set:slot:value` | Set private register | None |
| `add:slot:value` | Checked signed addition | None |
| `read-count:slot` | Copy current authoritative synthetic entity count | `world.read` |
| `emit:slot` | Stage an inert numeric report | `events.publish` |
| `ui:slot` | Stage an inert numeric UI report | `ui.publish` |

Slots and signed operands must be canonical decimal strings; reject signs on nonnegative numbers, leading zeros, `-0`, overflow, missing/extra operands and unknown opcodes. Phase length and fuel are independent: a phase with more operations than its fuel faults transactionally at runtime. Program parsing does not grant capabilities. `FixtureHost::start` constructs a supervisor that independently validates manifest grants, logical resident memory and the selected program set, and runs the existing fuel/event budget checks with rollback. Reports are local data only; no actual client messaging/UI, file/network calls, persistent storage, live world writes, loops, branches or callbacks. The operator directory (including parents) must be trusted and not concurrently modified. No integrity/signature verification or sandbox for arbitrary code is asserted.

## Reviewed SHA-256 fixture lock and verified staging (local tooling)

The internal Node 24 tool `sdk/fixture/bundle-cli.ts` provides exact-byte content integrity using the runtime's standard `node:crypto` SHA-256 implementation. It is deliberately separate from the Rust server; no custom cryptography, npm packages or server-side process launch is needed. Only the original local data-only fixture layout is supported (`server.flare`, `resources/<id>.flare`, `programs/<id>.flp`).

```sh
node sdk/fixture/bundle-cli.ts lock examples/sdk-fixture
node sdk/fixture/bundle-cli.ts verify examples/sdk-fixture examples/sdk-fixture/fixture.fll
node sdk/fixture/bundle-cli.ts stage examples/sdk-fixture examples/sdk-fixture/fixture.fll target
```

`lock` prints a candidate for review; it does not write or approve it. The checked-in `fixture.fll` was generated from the original example. Keep the reviewed lock in a trusted location separate from any untrusted source. `verify` regenerates the canonical lock from a bounded exact file capture and compares every byte to that expected lock. No automatic update or fallback if a mismatch occurs. It reports verified file and byte counts. The tool only inspects the config's resource selection; Rust still validates all metadata, versions, dependencies, budgets, grants and program semantics independently.

The lock has `format=1`, `algorithm=sha256`, followed by `config=<64 lowercase hex>`, then paired `resource.<id>` and `program.<id>` SHA-256 entries for each lexicographically sorted selected ID. The lock, config and each selected manifest/program are limited to 24,576 / 24,576 / 8,192 bytes respectively. At most 64 selected IDs, 129 source files and 1,073,152 captured source bytes; no directory scan, executable path, archive or network access. Exact lock equality rejects missing/extra/duplicate/reordered/malformed pins, CRLF differences and any raw content change. Git attributes pin LF checkout for `.flare`, `.flp` and `.fll` examples on both operating systems; never silently normalize source bytes when hashing.

`stage` performs the same verification, then writes the **captured bytes** (not a second source read) and the reviewed lock into a unique fresh subdirectory of an explicitly provided existing trusted destination parent. It never overwrites an existing file or stage. It prints that path on success. Start the local fixture by supplying that directory's `server.flare`, `resources` and `programs` paths to the ordinary `--fixture-config` command. The Node integration test performs this exact sequence against the repo's own built release binary, then verifies output and shutdown. No executable source is accepted by the fixture host. If a source file changes afterwards, the stage remains the originally captured copy.

Trust boundary: the reviewed lock, source and destination directories (including parents) must be controlled by the operator. Direct symlinks and nonregular files are rejected; this is not a race-proof filesystem sandbox against an attacker who can mutate those directories concurrently. SHA-256 pins detect content changes relative to the trusted expected lock; they are **not signatures or publisher authentication**. A writable stage can be changed by a privileged/same-user process. Rust does not independently rehash on activation, and raw `--program-dir` remains the explicit trusted-local development mode; the verified-stage flow is an opt-in development gate, not mandatory production package enforcement. The optional local signature check below is separate; in-process verification using vetted Rust dependencies, atomic package upgrade and native streamed assets/client cache remain pending.

### Authored exact-byte staging

The same integrity tool now accepts original typed config/manifest/program inputs via `createAuthoredFixtureLock(config, manifests, programs)`, `verifyAuthoredFixture(config, manifests, programs, lockPath)` and `stageVerifiedAuthoredFixture(config, manifests, programs, lockPath, destinationParent)`. It reruns `planFixturePrograms`, captures canonical UTF-8 config/manifest and ASCII program bytes, then builds exactly the existing format-1 SHA-256 lock in lexical portable-ID order. No arbitrary path or raw plan is accepted. Candidate generation writes no file and grants no approval. Retain and review the generated lock separately; verification/staging compare newly captured bytes to that exact bounded lock. Because canonical authoring emits LF and no comments, the existing original fixture's commented config produces a different lock; the checked-in bytes and lock are deliberately unchanged.

`stageSignedAuthoredFixture(config, manifests, programs, lockPath, destinationParent, signature, trustedKey, pin)` optionally uses the existing independent detached Ed25519 lock verification before capture. Both staging modes write only the already checked data to a fresh directory using exclusive files, leaving earlier stages untouched. The ordinary disk `verifyFixture`/`verifySignedFixture` work on the result. Native semantic/memory validation and explicit activation are still separate. No automatic approval, trust discovery, signing key persistence, file rewrite, download or host launch.

```sh
node examples/sdk-fixture/authored-profile.ts
```

This owned synthetic smoke uses an ephemeral key and explicitly treats its generated candidate as test approval; it is not a production signing workflow. The trusted directories and independent lock/key/pin requirements remain unchanged.

### Optional signed fixture lock

The Node helper additionally exports `encodeSignedFixtureLock(pin, lockBytes)`, `verifySignedFixture(root, lockPath, signature, trustedKey, pin)` and `stageSignedFixture(root, lockPath, destinationParent, signature, trustedKey, pin)`. The signature payload is exactly the ASCII domain marker `FLARE-FIXTURE-LOCK/1`, portable bundle ID, positive uint32 revision, each followed by LF, then the exact raw canonical SHA-256 lock bytes (max 24,576). Bundle ID/revision are separately trusted operator release pins, not individual resource IDs/versions in metadata. The detached Ed25519 signature is exactly 64 bytes, verified with an independently provisioned public KeyObject before source capture. The same captured lock bytes are compared against the regenerated canonical lock; staging copies the captured source bytes only after both checks. A correctly signed malformed lock still fails canonical equality. No alternate paths, key discovery, automatic trust, package download or installation.

Keep the expected pin, public key and detached signature separately for future re-verification of the stage. Existing stages are not replaced. A newer pin rejects an older signed stage unless an operator deliberately supplies the older pin; this is exact revision selection, **not** a durable anti-rollback mechanism, transactional activation, recovery or key rotation. No private-key storage in the repository. The local test/profile generates ephemeral keys; it is not a production publisher. The Rust host still independently validates program/manifest semantics, not signatures, and no executable code is loaded.

```sh
node examples/sdk-fixture/signed-profile.ts
```

The four signature tests cover staging independence, modified content and regenerated unsigned locks, wrong keys/pins/signatures, bounded input, noncanonical signed locks and exact revision selection. The profile performs 100 local verifications of the original three-file fixture. The strict native activation test now also uses the signed stage, but requires the freshly built local Rust fixture.

### Bounded local revision selection and rollback

`LocalFixtureRevisions` in `sdk/fixture/bundle-revisions.ts` is an in-memory operator-owned selection state for one bundle identity and trusted public key. `prepare(root, lockPath, signature, revision)` admits one higher approved revision at a time, uses signed staging and captures the detached signature. It returns an immutable local candidate ticket; the currently selected stage stays unchanged. `promote(ticket)` accepts only exact candidate identity and revalidates the staged lock and files before changing selection; the former selection becomes the one previous rollback candidate. A corrupt candidate leaves the old selection untouched; `abort(ticket)` retires just that pending candidate without deleting its stage.

`rollback(expectedCurrentRevision)` is an explicit guarded selection change to the one previously promoted stage, with no pending candidate. It first revalidates that previous stage. It clears the previous pointer after success and retains the highest promoted revision; a subsequent prepare must exceed that high-water even after rollback. `selection()` revalidates the current stage before returning its local path. These methods never start/stop the Rust host or toggle a running service. The operator must supply trusted approved revisions; a new owner instance starts with an empty high-water, so this is not crash-safe or multi-process anti-rollback.

`prepareAuthored(config, manifests, programs, lockPath, signature, revision)` is an alternative preparation input for the same owner. It uses the existing strict typed authored preflight and separately approved signed lock, not a raw plan or automatic signing. Both file-based and typed candidates share one pending slot, stage budget, highest promoted revision and history. The owner copies the signature before staging; invalid input/lock/signature consumes no slot or successful-stage budget. A successfully staged but aborted/corrupt candidate still counts toward the lifetime cap. Both return the exact same immutable ticket type, so explicit promotion, rollback, selection and the existing checkpoint format work unchanged, including mixed source kinds. The original authored smoke stages two synthetic revisions, saves/restores a digest-pinned checkpoint and explicitly rolls the selection back. No executable update or process launch is performed.

One owner has a maximum of 16 successfully staged directories (configurable lower), including aborted and superseded stages; no automatic overwrite, deletion or filesystem discovery. Each stage has the existing per-bundle bounds. Metadata tracks only current/previous/pending and a bounded in-memory audit of successful prepare/promote/abort/rollback events (at most three per staged directory). Stage directories remain for operator review; the owner does not enforce global disk quotas across independent instances. Persistent journal/atomic selection, durable trusted high-water, key revocation, native restart/health checks and automatic recovery remain separate work.

Three new tests cover exact-ticket and high-water selection, staged corruption before promotion/rollback/use, and failed preparation, bounded aborts and preserved prior stages. The signed-profile example also selects two original signed revisions and explicitly rolls back the local selection. Report this separately from executable launcher or live server rollback.

### Explicit signed-revision checkpoint and restore

After settling or aborting a pending candidate, `saveCheckpoint(path)` revalidates current and previous signed stages and captures a bounded canonical JSON checkpoint (format 1, maximum 8,192 bytes). It stores only the bundle identity, stage budget, relative trusted stage basenames, detached signatures and successful event sequence. No absolute source path or private key is stored. The new file is flushed in a private temporary sibling directory and published by exclusive hard link; an existing destination is never replaced. The helper returns its exact SHA-256 digest. Keep that latest digest independently in trusted operator state; it is the checkpoint trust pin, not a signature or self-authenticating recovery authority.

Stop using the old owner before restoring. `LocalFixtureRevisions.restoreCheckpoint(path, expectedDigest, destinationParent, id, trustedKey)` reads a bounded regular file and checks the independently supplied digest before parsing. It replays the finite event sequence to derive the stage count, current/previous revisions and highest promoted revision, rejects pending or impossible histories, verifies canonical bytes and revalidates each referenced signed stage under the operator's trusted stage parent. Only a complete valid restore produces a new owner. Its original stage limit and high-water continue to apply, including after rollback. A stale checkpoint is rejected against a newer digest pin; a trusted operator explicitly selecting an older pin can still restore that older state.

The checkpoint is manual, not automatically committed on each operation. A stage created after the last checkpoint is not discovered or included on restore; use a dedicated stage root, trusted checkpoint/pin handling and one owner at a time. Filesystem hard-link support is required; flush plus publication does not guarantee directory-entry persistence after power loss. No globally durable trusted digest store, multi-writer fencing, automatic crash recovery, checkpoint retention quota or production updater is implemented. Three additional tests cover restored selection/rollback/limits/audit, no replacement, pending/modified/oversized checkpoint rejection, malformed canonical event/path records and signed-stage corruption. The original signed profile now saves, restores and rolls back a local two-revision selection.

Tests: `cargo build --locked --release --workspace`, then `FLARE_REQUIRE_NATIVE=1 FLARE_SERVER_FIXTURE_BIN=target/release/flare-server node --test sdk/fixture/bundle.test.ts` on Linux; set the environment variables to the corresponding `.exe` on Windows. Without a binary path and strict flag only the end-to-end activation test is skipped; native CI requires both. Tests cover altered config/manifest/program bytes, invalid locks, bounded maximum selection, path types, staged-copy independence and activation. This does not require a game or any network service.

## Local typed fixture change review

`reviewFixtureChanges(before, after)` from `sdk/fixture/program-review.ts` accepts two `{config, manifests, programs}` inputs and independently runs the complete typed preflight. The format-1 result is JSON-compatible and recursively immutable. It reports config identity/player ceiling/declared budget, aggregate declared budgets and static phase totals, and up to 128 package rows in lexical ID order. Each row contains the old/new version, kind, budget, dependency pins, requested permissions, operator grants and static analysis; absent sides are `null`. Dependency pin changes are a removed old `id@version` and added new pin. Canonical manifest/program byte change flags also detect same-version edits; version-only edits change canonical bytes. Grant-only edits are reported even when program and manifest are unchanged. The config flag compares canonical config bytes. Input ordering is not itself a change.

Run `node examples/sdk-fixture/review-profile.ts` to inspect an original synthetic revision. This advisory report does not certify behavior, actual resource consumption, provenance, signature or permission approval; the independent exact-byte reviewed lock and signature gates remain mandatory for signed selection. Program contents are not executed and there is no file or network access.

### Exact-byte review evidence handoff

`createAuthoredFixtureReviewEvidence(before, after, pin)` from `sdk/fixture/bundle.ts` derives both canonical locks from the same two preflighted plans as the advisory report. The immutable evidence includes format 1, target `{id, revision}`, `beforeLock`, `afterLock`, `report` and `digest`. The digest is SHA-256 over the ASCII domain `FLARE-FIXTURE-REVIEW/1\n` followed by UTF-8 `JSON.stringify` of the preceding fixed-order fields (without `digest`). It binds both full exact-byte lock candidates even when static counts are unchanged, as well as the report and target. The operator must review and retain the digest independently; it is not a signature, provenance claim or approval.

`verifySignedAuthoredFixtureReview(before, after, pin, expectedReviewDigest, lockPath, signature, trustedKey)` is an optional read-only dry-run. It requires the independently retained lowercase 64-hex review digest, separately approved exact candidate lock and standard detached Ed25519 signature under the existing bundle pin/key domain. It reads the approved lock once, checks the signature, recomputes the evidence and compares the captured candidate bytes' lock. It returns immutable evidence and verification counts only on success; no file is written or stage published. `before` is an explicitly supplied comparison baseline, not proof of the currently active revision. Before later selection, ensure the baseline is the intended one and use the unchanged signed staging/revision owner, which rechecks its own exact bytes and explicit progression. No successful report bypasses any of those gates.

Run `node examples/sdk-fixture/review-evidence-profile.ts` for an original synthetic local example with an ephemeral test key; never treat its simulated approval as production signing policy.

### Current-bound reviewed revision selection

For an existing canonical authored selection, `LocalFixtureRevisions.prepareReviewedAuthored(expectedCurrent, before, after, expectedReviewDigest, lockPath, signature, revision)` optionally combines the independent review and the normal signed staging transition. `expectedCurrent` must be the exact owner-issued current selection object (use `selection()` after a restore). The owner verifies the actual signed current stage under its own bundle identity/revision/key, requires its canonical lock to exactly equal the authored comparison baseline, independently rechecks the review digest and separate candidate signature/lock, and stages only those captured candidate bytes. File-based stages with different raw bytes (including comments) cannot serve as that canonical authored baseline. A valid comparison against an unrelated baseline is rejected.

The reviewed pending candidate uses the normal single pending slot, newer-than-high-water revision limit, lifetime stage cap and immutable ticket. Explicit `promote(ticket)` revalidates both the still-current baseline and the candidate before changing selection. Invalid preparation causes no successful-stage count or history update; failed promotion leaves pending/current/high-water unchanged. Abort still consumes the already successful stage budget. The pending-only baseline reference is discarded on promotion/abort; settled checkpoint format, explicit rollback and restore are unchanged. This is optional local operator data selection, not automatic approval, mandatory universal review, native runtime reload or executable update. Other existing explicitly trusted preparation paths are unchanged.

Run `node examples/sdk-fixture/reviewed-revision-profile.ts` for the original ephemeral-key example: stage and select revision 1, review and stage revision 2 against revision 1, explicitly promote, save/restore the checkpoint and roll back without lowering high-water.

### Durable bounded review receipts

A successful reviewed preparation includes an optional immutable `review` field on its existing `prepare` audit event, containing `baselineRevision` and the independently checked lowercase SHA-256 evidence `digest`. `reviewHistory()` derives immutable receipts with `prepareIndex` (zero-based event position), `revision`, `baselineRevision`, `digest` and `outcome` (`pending`, `promoted`, or `aborted`). Repeated revision attempts after an abort are distinguished by their exact event position; failed checks add no receipt. Rollback does not erase a prior promotion outcome. The owner retains at most 16 successful stages, hence at most 15 reviewed preparations (one initial baseline); no unbounded separate journal.

The settled format-1 checkpoint stores optional receipts in its already bounded event sequence. Restore checks the independent exact checkpoint digest, canonical event shape, that a receipt occurs only on a prepare event, that its baseline equals the replayed current revision, and that its digest is canonical lowercase 64-hex. It still independently verifies current/previous signed stages. Older checkpoints with no receipt field load unchanged and new non-reviewed checkpoints retain the original encoding. Older code may reject a new receipt-bearing checkpoint rather than silently discard its audit. Receipt restore reconstructs historical claims from the operator-pinned checkpoint; it does not reperform every historical review or authenticate its author. Retain full review evidence and separate digest pins independently. No runtime update, durable multi-writer journal, automatic crash recovery or marketplace approval is provided.

## Remaining SDK gates

In-process artifact hash/signature enforcement, signed package review and rollback, validated script runtime with real CPU/RAM isolation, public typed SDK methods/bindings, tooling, and independent authorized game integration remain separate milestones. The currently exported types are private development interfaces and not a stable public API.
