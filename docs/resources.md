# Resource and gamemode preflight contract (fixture v1)

This is the typed metadata and plan foundation for third-party resources and config-selectable gamemodes. It does not execute, install or activate a script, and does not start a game host.

## Example

```sh
cargo run --locked -p flare-server -- --check-config examples/synthetic-gamemode/server.flare --resource-dir examples/synthetic-gamemode/resources
```

The example uses only original fixture metadata. It resolves `fixture-world`, then `fixture-ui`, then the sole `synthetic-demo` gamemode. The final planned budget is 2,000 CPU microseconds/tick, 16,384 KiB RAM and 192 events/tick; these are declarations, not measured consumption or enforced runtime quotas.

## File format

The dependency-free fixture parser accepts UTF-8 lines of `key=value`, with surrounding whitespace, blank lines and full-line `#` comments. Lists are comma-separated, empty lists have an empty value. No sections, quoting, substitutions, multiline values, escapes or inline comments; this is **not TOML**. Unknown/duplicate keys and duplicate list entries are errors. Configuration is capped at 16,384 bytes and each manifest at 8,192 bytes. Resource IDs are 1–48 ASCII characters, start lowercase, and contain only lowercase letters, digits and hyphens; portable device names are rejected. No path fields or executable entrypoints.

Server configuration:

| Key | Contract |
|---|---|
| `format` | 1 |
| `name` | Nonempty display name, max 80 UTF-8 bytes |
| `max_players` | 1–128; validated planning value, not applied to a running host yet |
| `tick_hz` | Exactly 30 |
| `gamemode` | Exactly one ID |
| `resources` | Explicit enabled resource IDs, excluding gamemode; max 63 |
| `cpu_us_per_tick`, `memory_kib`, `events_per_tick` | Aggregate ceiling, max 10,000 / 262,144 / 4,096 |
| `grant.<id>` | Explicit comma-separated allowed permissions per selected ID; empty grant allowed |

Each selected ID must have a matching `<id>.flare` in the explicitly specified trusted resource directory:

| Key | Contract |
|---|---|
| `format` and `sdk` | Exactly 1 |
| `id` | Must match filename and selected ID |
| `kind` | `gamemode` or `resource`; exactly one gamemode |
| `dependencies` | Explicit enabled IDs, max 16; no auto-enable |
| `permissions` | Requested capability names, subset of its explicit operator grant |
| `cpu_us_per_tick`, `memory_kib`, `events_per_tick` | Per-resource limit, max 5,000 / 65,536 / 1,024 |

CPU and memory declarations must be positive; event quota may be zero. The sum across all selected manifests must fit all three aggregate ceilings. Permission declarations are typed enums: `world.read`, `world.command`, `events.publish`, `storage.read`, `storage.write`, `ui.publish`. They grant no actual access at this stage. There is no global implicit grant or permission inheritance through dependencies.

## Planning and security boundaries

The loader reads only the exact configured set, not arbitrary files or a directory scan. Direct symlink files/root are rejected; the directory and its parent components must remain operator-controlled. Package signing and secure extraction are not implemented. The planner rejects unknown and duplicate manifests, mismatched IDs, missing dependencies, cyclic graphs and resources depending on the gamemode. Among ready regular resources choose stable lexicographic IDs, then the gamemode last. `Plan` exposes read-only validated metadata. The CLI exits nonzero on invalid input and cannot be combined with run/restore/checkpoint flags. It does not admit a session or change world state. No script execution, asset loading, network call, hot reload, real permissions enforcement, or budget measurement occurs in this milestone.

Next gates: package version/dependency pinning and signatures; vetted standard parser; isolated runtime with per-resource capability enforcement, message limits, measurable CPU/RAM/network budgets, lifecycle and audited hot reload; actual config-driven activation and typed public TypeScript SDK/examples. Reallife follows infrastructure acceptance. No real game adapter exists.
