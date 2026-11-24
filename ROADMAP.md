# FLAREMP Roadmap

Status key: **code** = implementation present, verification still required; **planned** = acceptance not reached; **verified** requires a successful exact-commit check and recorded evidence. No measured target is asserted by this roadmap.

## Milestones and acceptance gates

| ID | Milestone | Status | Acceptance gate |
|---|---|---|---|
| M01 | Foundation | code | Monorepo, ADRs, tests, Linux/Windows CI and native simulator artifacts; exact commit verified |
| M02 | Core | code | Dedicated Linux x86_64 host, fixed 30 Hz, single-writer simulation, bounded commands, entity and session identities, graceful shutdown |
| M03 | Net | code | Original local v1 codec verified locally; authorized standard encrypted/authenticated transport, version negotiation, independent networked headless clients, rate/buffer limits, reconnect grace, timeouts pending |
| M04 | Sync | code | Confirmed delta baselines, expiration/resync, sequenced inputs, backpressure and deterministic virtual impairment tested locally; prediction, reconciliation, interpolation, ownership generations and broader loss coverage pending |
| M05 | Streaming | code | Spatial index, dimensions, hysteresis; opt-in adaptive cadence, fair aging, dormancy and encoded delta budget locally tested; repeatable P99 target, total/keyframe throughput budget, asynchronous asset streaming and cache integrity pending |
| M06 | World | planned | Persistent world, checkpoint/recovery, vehicles, NPCs, traffic, weather and population budget; test instances and scoped ownership |
| M07 | Client | planned | Primary Windows x86_64 client/launcher, secondary Linux where feasible; smoothing, asynchronous streaming, resource cache, voice/funk/phone, HTML/CSS/TypeScript UI, signed updates with rollback, crash recovery/reconnect and performance overlay |
| M08 | Guard | planned | Server-side authorization and validation, resource isolation, permissions, execution limits, auditable admin actions; defensive tests |
| M09 | SDK | planned | Typed, versioned SDK, resource manifests/dependencies, examples, self-hosted third-party mods and config-selectable gamemodes, isolated hot reload |
| M10 | Studio | planned | Live world editor with role checks/undo, visual entity inspector, resource CPU/RAM/network profiler, replay debugger, synthetic load tests, FLARE Sandbox, isolated developer tooling for owned instances |
| M11 | Platform | planned | Registry, account management, privacy-friendly optional cross-server identity, server browser, native localization, signed/reviewed resource marketplace, FLARE Insights aggregated analytics |
| M12 | Mesh | planned | Sharding with single authority and generation-fenced handover, seamless reconnect, migration/export/import, auditable revisions and recovery, synthetic multi-process verification |
| M13 | Reallife | planned | First official modular gamemode after infrastructure acceptance; real-life simulation requirements below |
| M14 | Game integration | planned / conditional | Only after release and availability of a supported authorized interface. No leaked files, proprietary assets, reverse engineering, intrusion or bypass; synthetic simulator remains independent |
| M15 | Web Experience | planned | Responsive original FLAREMP website after core milestones, original city/coastal visuals, neon/sunset palette, animated explanations of streaming/sync/mesh, Windows/Linux downloads only if available, SDK/mods/Reallife/docs, accessibility/reduced motion, mobile performance and SEO; no official affiliation or Rockstar assets; locally tested, no public deployment |

## Performance acceptance

Measure server simulation plus replication tick duration (P50/P95/P99), encoded bytes per client, replication latency and process memory on declared hardware. Distinguish protocol estimates from actual wire bandwidth. Separate crowded and geographically distributed original synthetic worlds. Targets (unverified): 128 concurrent players, 10,000 entities, 30 Hz, P99 <25 ms, 5% packet loss and up to 250 ms latency, 1,000 synthetic clients across test deployments, and 72-hour soak without unbounded growth. Include deterministic jitter, duplicates, reordering, reconnect, baseline expiry and ownership handover. Do not advance infrastructure acceptance until evidence exists.

## Reallife acceptance

After infrastructure/SDK acceptance, load the first official gamemode solely by configuration. Its independently testable resources cover character creation, inventory, real estate, government/elections/laws, treasury/taxes, dynamic weather, jobs/qualifications, companies/employment, supply chains/trade, gangs/factions, clubs/associations, banks, insurance and a persistent player-driven economy. Economy transactions must be atomic, idempotent and auditable; no real-money transactions. Use original synthetic assets and scenarios. Server operators can replace or disable resources through validated manifests and configuration.

## Current implementation scope

The local core, host, frame codec, spatial streaming and virtual impairment fixture exist. Opt-in adaptive replication adds distance/type cadence, fair aging, unchanged-state dormancy, exact encoded delta limits and bounded full recovery keyframes while preserving advertised changes under delayed ACKs. The 128-player/10,000-entity budgeted profile converges in both layouts under the same virtual loss/jitter pattern, with 1,024-byte delta budget and no queue overflow. Dense encoded downstream bytes fall by about 18.7%, but P99 timing is above target in the latest measurements, so the adaptive mode remains opt-in. Local Linux verification passes 27 tests (25 integration, 2 scheduler unit tests), formatting, and Clippy. See [measured results](docs/performance.md) for actual timings, encoded bytes, memory, virtual age and limitations. Exact-commit Linux/Windows CI remains required before merging; prior CI runs failed without accessible job logs. CI targets simulator and local-host executables; no distributable client or external network server exists. M02–M05 have local fixture increments, but full production acceptance remains pending. Next: client prediction/reconciliation and further adaptive load optimization; real transport remains pending. No game integration exists.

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

Proposed config shape (design, not implemented):

```toml
[server]
name = "FLAREMP Reallife"
max_players = 128
tick_hz = 30

[gamemode]
id = "reallife"
resources = ["characters", "inventory", "economy", "vehicles", "jobs"]
```

Follow the actual repository state, not just checkbox progress. Each increment needs tests and a reviewable commit. Work on the earliest unfinished infrastructure milestone first.
