# FLAREMP

Dedicated multiplayer infrastructure for a future, authorized GTA VI integration. Until a supported integration path exists, all development and verification use an original synthetic test world. No Rockstar code, assets, binaries, internal protocols or protection bypasses are required or part of this project.

## Initial milestone

The Rust core implements an authoritative 30 Hz simulation, independent connection/session/character/entity identities, bounded movement inputs, dimensions, spatial streaming with hysteresis, and acknowledged-baseline replication. The simulator exercises the same world and replication code with independent clients.

```sh
cargo test --workspace
cargo run -p flare-sim
```

Run the original synthetic load profile on the target machine:

```sh
cargo run --release -p flare-sim --example load_profile -- 120
```

The profile runs 128 synthetic players and 10,000 total entities in distributed and clustered layouts. It prints measured simulation/replication tick percentiles and snapshot event counts. See [local benchmark results](docs/performance.md) for real timing and process-memory measurements, including scope and limitations. Actual wire bandwidth and network latency remain unmeasured. Linux and Windows CI target the same Rust workspace; CI artifacts currently target the headless simulator only.

`flare-core` owns world state and simulation; `flare-sync` owns interest and replication; `flare-sim` is the standalone verification harness. The production network transport, authentication, visual client and scripting runtime are subsequent milestones. See [architecture](docs/architecture.md), [roadmap](ROADMAP.md) and [security](SECURITY.md).

## Development

Use Rust stable (edition 2021). Run `cargo fmt --all`, `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` before submitting changes.
