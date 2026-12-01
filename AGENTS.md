# FLAREMP engineering rules

- Product scope: infrastructure for GTA VI multiplayer. Develop the core exclusively against original synthetic fixtures until a supported, authorized game interface exists. Do not use leaked code, data, assets or binaries, or implement security bypasses.
- Infrastructure first; the official gamemode follows the completed infrastructure and SDK.
- One authoritative writer per world; no blocking I/O on the simulation path.
- Inputs are validated and bounded; the server owns entity creation, dimensions and authoritative position. Keep account, session, connection, character and entity identities separate.
- Keep protocol/transport, simulation, streaming, scripts and management services separate. No cyclic dependencies.
- Establish correctness with reproducible tests before optimization. Benchmark clustered and distributed players, document measured limits, and distinguish targets from results.
- No unbounded queues, buffers or retry loops. Use checked identity allocation and bounded replication history.
- Document decisions and acceptance criteria in `docs/`. Update the roadmap when a milestone changes.
