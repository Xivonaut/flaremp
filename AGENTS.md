# FLAREMP development rules

## Invariants

- Keep the world core engine-independent, single-writer and free of I/O.
- Never import proprietary leaked code, assets or build dependencies.
- Treat IDs as identifiers, never authentication credentials. Bind network sessions on the server.
- Bound every queue, frame, collection from the wire and unit of tick work.
- Validate finite input and lifecycle transitions before mutating state.
- Keep account, session, connection, character and entity lifetimes distinct as they are implemented.
- Record architectural changes and tradeoffs in `docs/adr/`.
- Full snapshots are canonical. Do not add deltas without acknowledged baselines and recovery tests.
- Do not widen the loopback listener until the production security gate in SECURITY.md is met.
- Preserve the public API's engine separation; implement game behavior through explicit adapter capabilities.

## Workflow

Keep changes small and reviewable. Add meaningful tests for changed invariants and failure paths.
Use stable Rust 1.85.1 (edition 2021) and Python 3.12 for the smoke runner. No third-party
Rust dependencies are currently required. Update the committed lockfile deliberately.

Run before submitting code changes:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
cargo test --workspace --locked --offline
cargo doc --workspace --no-deps --locked --offline
python3 scripts/smoke.py
```

Document actual test results and limitations. Do not claim GTA compatibility, account
authentication, production safety, or player capacity without the corresponding implementation
and evidence. Keep secrets, local toolchains and generated build output out of Git.

When several contributors work concurrently, agree on file ownership and public contracts
before editing. Review integrated behavior, not only individual packages.
