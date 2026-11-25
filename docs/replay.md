# Local deterministic replay precursor

`flare_sim::replay::ReplayTape` records and replays an original, isolated movement fixture. It creates its own synthetic world from a bounded typed setup (1–128 players, up to 10,000 total entities, distributed or clustered layout). It cannot attach to a running host, import game data, send network traffic or restore an external authority. No persistent replay format is defined.

Each recorded tick accepts up to 128 ordered typed movement inputs referencing synthetic player slots, invokes the existing `World::move_input` validation, steps exactly once and captures each result and authoritative player state. Slot and count validation occurs before mutation. Repeated or invalid axes/sequences are observed as ordinary validation failures, not replay errors. One local observer receives an encoded application snapshot with immediate acknowledgement; full/delta selection uses the existing replica. Tape capacity is 120 ticks, at most 15,360 input records, the same number of player states, and 120 bounded observer frames (at most `MAX_DELTA_FRAME_BYTES` each). The tape stops recording at capacity; it is not a sliding or unbounded queue.

`verify()` reconstructs a fresh world from the setup and replays the stored inputs in order, returning the first differing observation (tick, input outcome, player state, or observer bytes). `compare()` compares two fixture runs and reports the first divergence or mismatched setup/length. This compares observed outputs rather than proving all internal state identical: only player states and one observer are recorded, static objects are generated reproducibly, and no other client, ownership lease, lifecycle, resource execution, storage, latency or external game state is included. It is local deterministic regression evidence within the tested build, not a promise of cross-platform bit reproducibility.

```sh
cargo test --locked -p flare-sim --test replay
cargo run --locked --release -p flare-sim --example replay_profile -- 120
```

The release example generates 128 players and 10,000 entities in both layouts, records 120 ticks, then verifies the exact observed trace in a fresh world. Total recording/replay elapsed time and observer encoded bytes are reported separately from server tick throughput. Five-percent loss/jitter and reconnect remain exercised by the existing separate impairment tests; integrated replay of those conditions, live recording, bounded persistent file format, timeline UI and visual inspector are future gates. Do not capture personal information or accept replay files from untrusted parties.
