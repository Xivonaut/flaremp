# FLAREMP internal fixture authoring SDK (version 1)

This is a source-only, typed TypeScript authoring helper for original synthetic development fixtures. It is not a published SDK, game adapter, JavaScript host, package installer or general-purpose mod runtime. The authoring code runs locally at development time; the server never executes TypeScript or JavaScript. Use only reviewed operator-owned source and generated data in owned local test directories. No third-party downloads or executable paths are accepted by this interface.

## Example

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

## Remaining SDK gates

Artifact hashes/signatures with vetted libraries, signed package review and rollback, validated script runtime with real CPU/RAM isolation, public typed SDK methods/bindings, tooling, and independent authorized game integration remain separate milestones. The currently exported types are private development interfaces and not a stable public API.
