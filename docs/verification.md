# Verification and merge gates

FLAREMP is private infrastructure against original synthetic fixtures only. The GitHub Actions workflow `.github/workflows/ci.yml` runs two independent jobs on Linux x86_64 and Windows x86_64:

| Job | Required evidence |
| --- | --- |
| `verify` | Stable Rust toolchain, formatting, all locked workspace tests, Clippy, native release build, simulation/transport-precursor/client/resource/replay/checkpoint smoke profiles, real verified-stage activation using the just-built local server. Three native headless artifacts per matrix target. |
| `node-fixtures` | Node 24, TypeScript data-authoring runtime, local bundle integrity tests, bounded asset/cache/visibility fixtures and original asset profile. The one native stage test is intentionally skipped when no binary is provided; this is not native verification. |

Do not merge on either job alone. The native job sets `FLARE_REQUIRE_NATIVE=1` and the matrix-specific `FLARE_SERVER_FIXTURE_BIN`: a missing path fails rather than silently skipping the native activation. The independent Node job does not depend on the Rust job, so a native failure cannot suppress the local fixture check. No tests are relaxed, neither job is allowed to fail, and published artifacts are private local headless fixtures, not public GTA software.

## Local verification

From the repository root, Node 24:

```sh
node --test sdk/fixture/index.test.ts sdk/fixture/bundle.test.ts sdk/fixture/assets.test.ts
node examples/asset-fixture/profile.ts
node examples/sdk-fixture/signed-profile.ts
```

On a machine with stable Rust and a native target toolchain:

```sh
cargo +stable fmt --all -- --check
cargo +stable test --workspace --locked
cargo +stable clippy --locked --workspace --all-targets -- -D warnings
cargo +stable build --locked --release --workspace
```

Linux shell:

```sh
FLARE_REQUIRE_NATIVE=1 FLARE_SERVER_FIXTURE_BIN=target/release/flare-server node --test sdk/fixture/bundle.test.ts
```

Windows PowerShell:

```powershell
$env:FLARE_REQUIRE_NATIVE = '1'
$env:FLARE_SERVER_FIXTURE_BIN = 'target/release/flare-server.exe'
node --test sdk/fixture/bundle.test.ts
Remove-Item Env:FLARE_REQUIRE_NATIVE, Env:FLARE_SERVER_FIXTURE_BIN
```

Use the exact checked-out commit's release binary; do not reuse an older artifact to claim exact-commit verification. Run the remaining smoke commands listed in the workflow and record hardware, commit and actual profile results separately from performance targets.

## CI diagnosis and acceptance

On 2026-11-25, workflow run 45681602462 at `cf55397` failed both matrix jobs. Both job step queries were empty, log endpoints returned 404 BlobNotFound and no artifacts were listed. One authorized retry of the same run also failed both jobs without step metadata. This does not establish whether source, runner setup, permissions, or runner infrastructure caused the failure. The current local environment provides Node 24.22.3 but no Rust compiler; local native results are historical until re-run.

For the next attempt, inspect both independent job matrices, exact commit, step conclusions and logs. If both fail before reporting steps, an owner with Actions access should check runner availability, repository Actions permissions and service/billing status through the official GitHub interface; do not change repository visibility, disable required checks, expose credentials, or use unrelated runners. If a step actually reports an error, fix that diagnosed failure and rerun the exact new commit. Require all Linux/Windows jobs green, all expected native artifacts present, no conflict or parallel head/base changes, and the recorded milestone acceptance criteria before any merge into main.
