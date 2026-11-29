# Local authority and future server mesh

The original Rust `flare_server::authority::LocalAuthority` is a single-process precursor, not a distributed coordinator. It owns one default-configured `Host` or one bounded immutable checkpoint. External code receives typed local tickets and clients, never the mutable host or a mutable world. Trusted local callers use `new(world, instance)`, `admit`, `tick`, `spawn_object`, `spawn_dynamic`, `assign_owner` and the read-only `world` accessor. World and instance labels are positive u64 values, separate from account, session, connection, character, entity and ownership-generation IDs.

## Transition rule

| From | Operation | To | Effect |
| --- | --- | --- | --- |
| Active (epoch n) | `prepare(source, destination)` | Quiesced (reserved n+1) | Validate current local ticket, distinct positive destination and checked epoch; stop source, close all endpoints, revoke leases, discard queued commands, capture current non-player state, drop source Host |
| Quiesced | `commit(handover)` | Active destination (n+1) | Restore a fresh Host from the retained checkpoint; issue new local ticket; no old endpoints or replica baselines |
| Quiesced | `abort(handover)` | Active source (n+1) | Recreate source from the same checkpoint, never reactivate the old Host or reuse its epoch |
| Active | `close(ticket)` | Closed | Close endpoints and discard the local Host |

Every operation requires an opaque owner-issued ticket; the coordinator checks its unique in-process scope and exact current identity/phase. Identical labels from another coordinator cannot substitute for its tickets. An invalid destination or epoch exhaustion is rejected before source shutdown. While quiesced no admission, tick or world mutation is possible. If restore fails, the retained quiesced phase remains, not a partially active destination; neither commit nor abort can activate invalid bytes. Delayed/duplicate tickets cannot regain authority after transition, including abort and repeated moves back to the same instance label. No retry loop or unbounded transfer log is retained.

Shutdown revokes leases before checkpoint capture. Native restoration advances dynamic ownership generations again; exhausted generations remain server-owned. The simulation tick and allocation high-water are preserved. No player/session, resource program, client input or replication state is transferred. At the new epoch re-admission is explicit using synthetic identities; new sessions/endpoints get baseline-free complete views. This is a cold local rejoin, not seamless character/session reconnect. The existing standalone Host and raw checkpoint workflows are unchanged and do not consult the coordinator.

## Verification

`cargo test --locked -p flare-server --test authority` runs original tests for quiescence, queued input and old snapshot rejection, exact non-player and generation behavior, abort and stale/foreign tokens, plus 128 clients/10,000 total entities (distributed and clustered worlds, four dimensions). Unit tests additionally cover epoch exhaustion and invalid retained checkpoint failure. `cargo run --locked --release -p flare-server --example authority_profile -- 20` runs bounded repeated local transitions at full capacity, measuring separate prepare, commit, re-admission and first-tick wall times and exact encoded payload sizes; CI runs three samples per layout. It verifies retained records and all fresh views with no hardware timing threshold. See [performance evidence](performance.md).

## Remaining production boundary

One local owner is the only writer **within that owner**, not a global lease on the world label. A separate process or independently created coordinator could run another world with the same numeric label. Process loss discards pending capture and epoch state; local scopes are nonserializable, not credentials. No clock-based lease, registry, signed handover command, remote service, consensus or durable one-time transfer ledger is implemented. The offline signed FLHA transfer workflow cannot activate this coordinator; it remains separately operator-controlled. Before real mesh/migration, require a durable linearizable authority record, authenticated instance identities, checkpoint identity/integrity and proof of source quiescence, externally enforced generation fencing at every authoritative write, crash recovery and idempotent transfer consumption, reconnect/session routing, and partition/duplicate/delayed-message/no-dual-authority multi-process tests. No genuine network or game integration is authorized by this model.
