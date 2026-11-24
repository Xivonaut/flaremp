# FLAREMP Roadmap

Status key: **code** = implementation present, verification still required; **planned** = acceptance not reached; **verified** requires a successful exact-commit check and recorded evidence. No measured target is asserted by this roadmap.

## Milestones and acceptance gates

| ID | Milestone | Status | Acceptance gate |
|---|---|---|---|
| M01 | Foundation | code | Monorepo, ADRs, tests, Linux/Windows CI and native simulator artifacts; exact commit verified |
| M02 | Core | code | Dedicated Linux x86_64 host, fixed 30 Hz, single-writer simulation, bounded commands, entity and session identities, graceful shutdown |
| M03 | Net | code | Original local v1 codec, version/capability negotiation, bounded ordered-record assembly, local framed endpoint adapter and opt-in local reconnect grace tested; vetted encrypted/authenticated transport, independent networked headless clients, transport rate limits, idle timeouts, datagram/keyframe delivery and network reconnect pending |
| M04 | Sync | code | Confirmed delta baselines, expiration/resync, sequenced inputs, backpressure, deterministic virtual impairment, local prediction/reconciliation/interpolation and generation-fenced local ownership leases tested; ownership wire metadata, broader loss coverage, real transport and visual correction smoothing pending |
| M05 | Streaming | code | Exact pruned fine-grid interest, dimensions, hysteresis; opt-in adaptive cadence, fair aging, dormancy and encoded delta budget locally tested. Repeated unpaced and 300-tick wall-clock profiles at 128 players/10,000 entities (including checkpoints) meet P99 <25 ms; dedicated-hardware, deadline stability and 72-hour soak acceptance, total/keyframe throughput budget, asynchronous modular streaming of original/authorized licensed assets and cache integrity pending |
| M06 | World | code | Original local vehicle/NPC creation, scoped movement leases, despawn, bounded offline recovery and opt-in asynchronous periodic file checkpoints tested; database persistence, transactional revisions/audit, traffic, weather, population budgets and instance lifecycle pending |
| M07 | Client | code | Headless local presentation fixture, full-snapshot reset after local reconnect and native artifact configuration present; primary Windows x86_64 client/launcher, secondary Linux where feasible; visual smoothing, asynchronous streaming, resource cache, voice/funk/phone, HTML/CSS/TypeScript UI, signed updates with rollback, network reconnect/crash recovery and performance overlay pending |
| M08 | Guard | code | Local session-bound input validation, generation-fenced ownership and declarative per-resource permissions/aggregate budget validation tested; production authentication, runtime isolation/enforcement, auditable admin actions pending |
| M09 | SDK | code | Typed local configuration/manifest planner, exact SDK metadata version, dependency sorting, explicit one-gamemode selection and example verified locally; isolated script execution, public typed TypeScript SDK, package versions/signatures, config activation, self-hosted mods and hot reload pending |
| M10 | Studio | planned | FLARE Studio visual gamemode development, live world editor with role checks/undo, visual entity inspector, live server/resource CPU/RAM/network profiler, replay debugger, integrated synthetic load tests, FLARE Sandbox, isolated AI developer interface solely for owned development instances |
| M11 | Platform | planned | Registry, account management, privacy-friendly optional cross-server identity, server browser, native localization, signed/reviewed resource marketplace, FLARE Insights aggregated analytics |
| M12 | Mesh | planned | Sharding with single authority and generation-fenced handover, seamless reconnect, migration/export/import, auditable revisions and recovery, synthetic multi-process verification |
| M13 | Reallife | planned | First official modular gamemode after infrastructure acceptance; real-life simulation requirements below |
| M14 | Game integration | planned / conditional | Only after release and availability of a supported authorized interface. No leaked files, proprietary assets, reverse engineering, intrusion or bypass; synthetic simulator remains independent |
| M15 | Web Experience | code / separate draft | Parallel prototype in Draft PR #3 on `feature/web-experience`; final integration after core gates. Responsive original site, city/coastal visuals, neon/sunset palette, animated explanations of streaming/sync/mesh, Windows/Linux downloads only if available, SDK/mods/Reallife/docs, accessibility/reduced motion, mobile performance and SEO; no official affiliation or Rockstar assets; verification and final acceptance pending, no public deployment |

## Performance acceptance

Measure server simulation plus replication tick duration (P50/P95/P99), encoded bytes per client, replication latency and process memory on declared hardware. Distinguish protocol estimates from actual wire bandwidth. Separate crowded and geographically distributed original synthetic worlds. Targets (unverified): 128 concurrent players, 10,000 entities, 30 Hz, P99 <25 ms, 5% packet loss and up to 250 ms latency, 1,000 synthetic clients across test deployments, and 72-hour soak without unbounded growth. Include deterministic jitter, duplicates, reordering, reconnect, baseline expiry and ownership handover. Do not advance infrastructure acceptance until evidence exists.

## Reallife acceptance

After infrastructure/SDK acceptance, load the first official gamemode solely by configuration. Its independently testable resources cover character creation, inventory, real estate, government/elections/laws, treasury/taxes, dynamic weather, jobs/qualifications, companies/employment, supply chains/trade, gangs/factions, clubs/associations, banks, insurance and a persistent player-driven economy. Economy transactions must be atomic, idempotent and auditable; no real-money transactions. Use original synthetic assets and scenarios. Server operators can replace or disable resources through validated manifests and configuration.

## Current implementation scope

The local core, host, frame codec, spatial streaming, adaptive scheduling and virtual impairment fixture exist. `flare-client` adds shared-motion prediction, authoritative reconciliation, bounded remote interpolation and a headless client fixture. The 128-player/10,000-entity budgeted prediction profile converges all 128 predictions in both layouts after virtual loss/jitter, with peak 11 pending inputs and 1.4 simulated units maximum correction. Exact nearest-cell pruning and moving the acknowledged snapshot into the baseline reduce dense query and ACK work without changing emitted counts; the recorded 600-tick unpaced dense P99 is 12.689 ms eager / 19.688 ms adaptive, and adaptive encoded downstream bytes are 46.3% lower for that run. The 300-tick real-time paced local harness includes concurrent consumer decode/view application, encoded counters, wall-clock tick-to-view lag and optional periodic persistence. Dense P99 was 16.347 ms eager, 20.549 ms adaptive, and 19.093 ms adaptive with checkpoints; the latter wrote 10/10 revisions and all 128 observed tick 300. Other layouts had occasional deadline misses, so adaptive stays opt-in pending controlled hardware, longer soak and transport evidence. Local Linux verification passes 85 tests (75 integration, 10 unit tests), formatting, and Clippy. Single-writer ownership leases, local reconnect grace, offline checkpoint/recovery and bounded periodic file persistence are implemented. All 128 local sessions can disconnect and resume at 10,000 entities without duplicated player entities or stale endpoints. The local framed transport precursor negotiates v1, assembles bounded ordered records and preserves one pending record under pressure; QUIC/TLS dependencies are absent from the offline cache, so no real transport exists. The new `flare-resources` crate validates one synthetic gamemode selection, exact enabled manifests, declarative per-resource permission grants, aggregate CPU/RAM/event budgets and deterministic dependency order (64-resource limit), with CLI `--check-config` and original data-only example. Planning does not execute or activate scripts, enforce runtime budgets or provide the public SDK; Reallife remains planned after infrastructure acceptance. See [resource contract](docs/resources.md), [transport plan](docs/transport.md), [measured results](docs/performance.md) and [checkpoint operations](docs/checkpoints.md). Exact-commit Linux/Windows CI remains required before merging; prior CI runs failed without accessible job logs. M02–M09 have local fixture increments, but full production acceptance remains pending. Next: isolated resource lifecycle/typed capability contract and vetted dependencies; longer paced soak, transactional database persistence, authenticated network reconnect, ownership wire contract and cross-world handover remain pending. M15 prototype proceeds separately in Draft PR #3; no core branch website edits. No game integration exists.

## Detailed staged dependencies

The infrastructure is the priority. The first Reallife gamemode follows only once the infrastructure has reached the acceptance gate below.

| Priority | Milestone | Acceptance |
|---|---|---|
| P0 | Core and streaming | Fixed 30 Hz simulation, validated movement, identity separation, spatial interest and confirmed delta replication tested in original simulator |
| P0 | Dedicated server and protocol | Versioned schemas, authenticated encrypted transport, bounded queues, independent localhost headless clients, tick scheduler and graceful shutdown |
| P0 | Connection lifecycle | Negotiation, session tokens, duplicate login handling, reconnect grace, timeouts and permission checks |
| P0 | Advanced sync | Generational entity IDs, ownership leases, adaptive priorities, network dormancy, prediction, reconciliation, interpolation, resync, packet loss simulation |
| P0 | World and population | Dimensions, instance lifecycle, server-controlled spawning, vehicles, NPCs, objects and ambient population budgets |
| P1 | Infrastructure operations | Docker development, structured logs, tick and bandwidth metrics, load tests, configuration validation and CI |
| P1 | Resource runtime and SDK | Versioned TypeScript API, manifests, scoped permissions, dependency graph, bounded isolated execution, lifecycle and reload |
| P1 | Gamemode selection | Config selects one gamemode, validates manifest and loads enabled resources; invalid config fails before accepting sessions |
| P1 | Persistence | PostgreSQL transaction boundaries, idempotency, outbox, asynchronous checkpoint and recovery |
| P2 | Platform | Symfony server registry, accounts, server browser, management and developer tools |
| P2 | Client tools | Original visual simulation, authorized engine capability negotiation, launcher and diagnostics |
| P2 | Infrastructure acceptance | Automated tests green, benchmark targets measured, deployment docs and independent two-client simulation working |
| P3 | **Reallife** | Official config-loadable GTA-style Reallife gamemode: character creation, inventory, economy, banks, jobs, property, vehicles, factions, permissions and persistence as modular resources |
| Future | GTA VI integration | Only after release and availability of a supported, authorized interface; no leaked builds, security bypass or proprietary data |

## Later platform decisions and evidence gates (all planned)

These are architecture commitments, not implemented features. Keep the original isolated simulator as the acceptance harness.

| Feature | Design direction and acceptance evidence |
|---|---|
| Server mesh / seamless reconnect | One authoritative writer per shard, durable authority epoch and fenced handover; test interrupted transitions, duplicate and delayed messages, reconnect to the correct shard and no dual authority |
| Live world editor / FLARE Studio | Versioned typed SDK, declarative visual graphs, server-side role and revision checks, undo as a new audited revision; demonstrate edit, conflict rejection, undo and export of a config-loadable original gamemode |
| Modular asset streaming | Manifest-addressed original or licensed content, asynchronous bounded requests, verified cache before activation; test interrupted transfer, corrupt cache, budget exhaustion and version changes |
| Resource inspector / live profiler | Per-resource CPU, memory and network attribution with bounded instrumentation; measure overhead and isolate a resource exceeding its declared budget |
| Resource marketplace | Versioned signed packages, review and permission manifests; reject invalid signatures and incompatible dependencies, support explicit version pinning and rollback |
| Targeted recovery / migration | Transactional revision history, auditable compensating changes and versioned export/import; demonstrate targeted correction without reverting unrelated state, backup restore and validated destination cutover. Offline whole-world checkpoint implemented separately in M06; these richer features remain planned |
| Native localization | Stable translation keys, locale fallbacks and per-client language configuration; test missing strings, formatting and runtime language changes |
| Optional cross-server identity | Opt-in pseudonymous identity links, minimal disclosed claims and revocation; prove independent local accounts work with no registry and revoked links cannot be reused |
| FLARE Insights | Server-side aggregate metrics with defined retention and privacy defaults; verify accurate aggregates from synthetic events, resource budgets and no unnecessary personal data |
| FLARE Sandbox / AI developer interface | Explicit opt-in, isolated owned test instances, typed capability-scoped development operations, no production or external target access; demonstrate resource limits, auditability, reproducible fixture reset and refusal of out-of-scope operations |

Current config-planning example: [synthetic-gamemode/server.flare](examples/synthetic-gamemode/server.flare). It is a restricted versioned data-only fixture format, not TOML and not a script activation mechanism. A standard production configuration format and actual Reallife resources follow infrastructure/SDK acceptance.

Follow the actual repository state, not just checkbox progress. Each increment needs tests and a reviewable commit. Work on the earliest unfinished infrastructure milestone first.
