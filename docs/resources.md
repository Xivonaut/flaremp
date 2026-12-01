# Resource and gamemode preflight contract (metadata format 2, SDK 1)

This is the typed metadata and plan foundation for third-party resources and config-selectable gamemodes, plus a fixed-operation synthetic lifecycle and explicitly opted-in local fixture host. It never executes, installs or activates arbitrary scripts or connects to a game.

## Example

```sh
cargo run --locked -p flare-server -- --check-config examples/synthetic-gamemode/server.flare --resource-dir examples/synthetic-gamemode/resources
```

The example uses only original fixture metadata. It resolves `fixture-world`, then `fixture-ui`, then the sole `synthetic-demo` gamemode. The final planned budget is 2,000 CPU microseconds/tick, 16,384 KiB RAM and 192 events/tick; these are declarations, not measured consumption or enforced runtime quotas.

## File format

The dependency-free fixture parser accepts UTF-8 lines of `key=value`, with surrounding whitespace, blank lines and full-line `#` comments. Lists are comma-separated, empty lists have an empty value. No sections, quoting, substitutions, multiline values, escapes or inline comments; this is **not TOML**. Unknown/duplicate keys and duplicate list entries are errors. Configuration is capped at 24,576 bytes (supports 64 maximum-length IDs, versions and grants) and each manifest at 8,192 bytes. Resource IDs are 1–48 ASCII characters, start lowercase, and contain only lowercase letters, digits and hyphens; portable device names are rejected. No path fields or executable entrypoints.

Server configuration:

| Key | Contract |
|---|---|
| `format` | Exactly 2 |
| `name` | Nonempty display name, max 80 UTF-8 bytes |
| `max_players` | 1–256; explicit values above 128 opt into the original local ADR-153 capacity stage. Applied to the same immutable capacity in the configured fixture host and world; preflight mode admits nobody. Not a production capacity guarantee. |
| `tick_hz` | Exactly 30 |
| `gamemode` | Exactly one ID |
| `resources` | Explicit enabled resource IDs, excluding gamemode; max 63 |
| `cpu_us_per_tick`, `memory_kib`, `events_per_tick` | Aggregate ceiling, max 10,000 / 262,144 / 4,096 |
| `grant.<id>` | Explicit comma-separated allowed permissions per selected ID; empty grant allowed |
| `pin.<id>` | Required exact package version for every selected ID, including gamemode; no extra pins |

Each selected ID must have a matching `<id>.flare` in the explicitly specified trusted resource directory:

| Key | Contract |
|---|---|
| `format` | Exactly 2 |
| `sdk` | Exactly 1 (separate API-compatibility version) |
| `id` | Must match filename and selected ID |
| `version` | Exact stable numeric package release, must equal operator pin |
| `kind` | `gamemode` or `resource`; exactly one gamemode |
| `dependencies` | Comma-separated exact `id@version` requirements, max 16 distinct IDs; must match operator pins, no auto-enable |
| `permissions` | Requested capability names, subset of its explicit operator grant |
| `cpu_us_per_tick`, `memory_kib`, `events_per_tick` | Per-resource limit, max 5,000 / 65,536 / 1,024 |

CPU and memory declarations must be positive; event quota may be zero. The sum across all selected manifests must fit all three aggregate ceilings. Permission declarations are typed enums: `world.read`, `world.command`, `events.publish`, `storage.read`, `storage.write`, `ui.publish`. They grant no actual access at this stage. There is no global implicit grant or permission inheritance through dependencies.

## Exact version selection and migration

`PackageVersion` is a typed canonical three-component numeric release (`major.minor.patch`, each 0–4,294,967,295). Leading zeros (except `0`), missing/extra components, signs, ranges, wildcards, prerelease and build suffixes are rejected. Example: `pin.fixture-world=1.0.0` in the server configuration, `version=1.0.0` in its manifest, and `dependencies=fixture-world@1.0.0` in a dependent manifest. The planner rejects missing/extra pins, version disagreement and duplicate dependency IDs even when their versions differ. It tests every dependency requirement against the selected operator pin and every manifest against its pin; no auto-upgrade/downgrade or range solver exists. The CLI prints each resolved version and its exact dependencies in deterministic plan order. This is reproducible **metadata selection**, not content-addressing, a signed lockfile or artifact verification.

Format 1 is intentionally rejected instead of silently accepting unpinned metadata. Migrate operator-owned fixture files explicitly: set `format=2` in config and all manifests, declare a `version` in each manifest, add the corresponding `pin.<id>` entries (including the gamemode), and annotate each dependency `id@version`. The checked-in example is migrated. SDK compatibility stays 1 and network framing is unaffected. An operator-controlled future release can preflight successfully if all pins match, but the compiled-in example catalogue supports only version `1.0.0`; it rejects other versions before host activation.

The internal TypeScript authoring helper in [sdk.md](sdk.md#typed-metadata-authoring-format-2) can generate the exact format-2 config and manifests and preflight typed selections without reading/writing files. Its optional full program plan also checks exact program selection, required declared permissions and static per-phase fuel/output limits. It is a local convenience gate, not a substitute for this native parser/planner and supervisor, compiler-dependent memory validation or actual runtime arithmetic checks.

## Planning and security boundaries

The loader reads only the exact configured set, not arbitrary files or a directory scan. Direct symlink files/root are rejected; the directory and its parent components must remain operator-controlled. Package signing and secure extraction are not implemented. The planner rejects unknown and duplicate manifests, mismatched IDs, missing dependencies, cyclic graphs and resources depending on the gamemode. Among ready regular resources choose stable lexicographic IDs, then the gamemode last. `Plan` exposes read-only validated metadata. The CLI exits nonzero on invalid input and cannot be combined with run/restore/checkpoint flags. It does not admit a session or change world state.

## Fixed-operation fixture lifecycle (implemented)

```sh
cargo run --locked -p flare-resources --example lifecycle
```

The separate `fixture::Supervisor` consumes a validated plan and one typed `FixtureProgram` per selected resource. The example constructs original fixed programs in Rust and supplies an explicitly synthetic view of 100 entities. It does not load executable code from manifests.

| Instruction | Capability | Effect |
|---|---|---|
| `Set`, `Add` | None | Private numeric register; addition is checked |
| `ReadEntityCount` | `world.read` | Copy the bounded fixture count into a private register |
| `EmitEvent` | `events.publish` | Stage an origin/generation-tagged numeric event |
| `PublishUi` | `ui.publish` | Stage a local numeric UI output |

No instructions exist for world writes, actual storage, files, networking, processes, branches, loops or callbacks. Each resource has 16 signed 64-bit registers. Each start/tick/stop sequence contains at most 64 instructions; explicit fuel is 1–64 completed operations per phase. Logical resident size is instruction-array payload plus the 128-byte register array, checked against the manifest memory declaration. This excludes allocator/metadata/transient overhead and is not process memory. The manifest event quota counts both output kinds; at most 64 outputs per resource phase, and at most 4,096 per report. No internal event backlog is retained. Declared CPU microseconds are still preflight data; fuel is not a wall-clock time measurement.

Start follows dependency order; tick accepts only the next contiguous positive tick; stop runs reverse order and continues on a stop failure. The supervisor stages registers/output and commits only on success. Faulted resources stop executing and dependent resources block; independent ones continue. Reports expose state, origin, declared package version, generation, completed work units and fault. This is a deterministic resource-local state boundary, not an OS sandbox.

Trusted local replacement previews old stop and candidate start against copies, validates the existing manifest rights and logical memory ceiling, and commits fresh candidate state and the next generation only if both phases succeed. Preview outputs are discarded, never published to a live system. A rejected candidate leaves the old resource running unchanged. One candidate attempt per resource per tick; a bounded last-128-attempt audit records accepted/rejected candidates with the declared version (not a durable administrative audit). Generation tags allow consumers to distinguish pre-reload outputs; no asynchronous consumer is implemented. This is reloading an operator-supplied fixed fixture under the same manifest and declared version, not upgrading a package or proving byte identity. There is no automatic retry or state migration.

## Config-selected local fixture host (implemented)

```sh
cargo run --locked -p flare-server -- --fixture-config examples/synthetic-gamemode/server.flare --resource-dir examples/synthetic-gamemode/resources --ticks 3
cargo run --locked --release -p flare-server --example resource_profile -- 300
```

Unlike `--check-config`, `--fixture-config` starts a fresh in-process world and the exact plan-selected compiled-in original programs by default. Only `fixture-world`, `fixture-ui` and `synthetic-demo` in their respective kinds are in the built-in catalogue. Unknown IDs and startup failure reject activation before any endpoint exists. Explicit `--program-dir` instead reads the exact selected bounded data-only `.flp` records against pinned manifests before startup; no fallback to built-ins. See [internal fixture SDK](sdk.md) and the original `examples/sdk-fixture` project. The flags are exclusive of restore/checkpoint and preflight modes; tick count is bounded to 1–108,000. No arbitrary code loader, resource directory scan or network listener is added.

The typed Rust `flare_server::resources::FixtureHost` owns the plain host and supervisor, not exposing either as a mutable reference. Trusted local test code may supply an exact set of fixed `FixtureProgram`s, admit synthetic clients up to the configured maximum, seed original test objects, inspect immutable state or replace a program within its existing grant at a tick boundary. Client commands are unchanged and have no resource-management capability. Each resource phase receives a copy of the authoritative entity count after simulation and replication; outputs are tagged inert numeric records, never delivered to clients or applied as commands. There is no live storage, world write, UI bridge or external callback. Manual `tick_once` returns one bounded report; paced `run` uses the ordinary 30 Hz host scheduler, includes resource work in the tick deadline and retains only aggregate operation/output/fault counts. Independent optional-resource faults do not halt the running gamemode; if the gamemode or one of its dependencies becomes unavailable, admission and all endpoints close and the remaining resources shut down. Stop follows session cleanup and reverse dependency order, once, including controlled drop. Stop failures are reported; the CLI fails on observed resource faults. Resources are not persisted or recovered in this mode.

The integrated release harness uses 128 local clients and 10,000 entities in both layouts, checks authoritative count and tick equality, decoded snapshots, per-tick operation/output totals and no backpressure. See [performance](performance.md). This tests three tiny programs, not mod workloads or CPU/RSS isolation.

## Local resource inspector precursor (opt-in)

`Supervisor::tick_profiled` returns the normal transactional phase report plus at most 64 `ResourceTickSample`s, in the same deterministic order. `FixtureHost::tick_once_resource_profiled` advances exactly one authoritative host tick, then returns the same fixture tick plus these samples; a failed gamemode still closes all endpoints and returns the ordinary failure report. No history is retained by either runtime; normal `tick` and `tick_once` do not acquire profiling timestamps or allocate a sample vector. Reports are trusted local observations only.

Each sample identifies the resource, pinned version and current generation, and includes lifecycle state/fault, completed operations, committed output count, logical program/register bytes, fuel and declared CPU/memory/event budgets. Executed resources have a local elapsed wall-clock duration inclusive of evaluation and normal phase report commit; skipped/blocked resources have no duration (`None`), not a measured zero. Faulted phases record completed work but no committed outputs. Reload changes the sample's generation and logical byte count only after successful replacement. CPU budget is still declarative, logical bytes are not process RAM, and outputs are not network traffic. Timing excludes dependency checks and sample construction; preemption is included, so this is not CPU-time attribution or enforcement.

Run `cargo run --locked --release -p flare-server --example resource_profile -- 300 inspect` to exercise the inspector against both original 128-player/10,000-entity layouts; the example retains observations for at most 3,600 ticks and prints nearest-rank elapsed percentiles per resource. Compare without `inspect`; shared-host variation means paired runs alone cannot establish exact instrumentation overhead. Five tests compare profiled/unprofiled state and output parity, faults/skip semantics, generation changes, host tick identity and fail-closed shutdown. The paced scheduler, remote administration, GUI and actual CPU/RSS/network attribution/enforcement remain outside this increment.

The [internal SDK](sdk.md) now also has a local SHA-256 lock/verification and fresh verified-stage tool for the exact selected config/manifests/programs. The Rust loader independently validates semantics but does not independently rehash; the lock is not signed. Next gates: in-process content-integrity/signature enforcement and transactional package upgrade/rollback; vetted standard parser and isolated script engine; real per-resource CPU/RAM/network enforcement, broader typed host capability bridge and durable audit; public TypeScript SDK/runtime bindings and third-party package activation. Reallife follows infrastructure acceptance. No real game adapter exists.
