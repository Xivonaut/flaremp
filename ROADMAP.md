# FLAREMP Roadmap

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
