# Local world checkpoint revisions (v1)

The original synthetic world can be restored before admitting any local endpoint. A capture represents committed state, not input waiting for the next tick. The CLI saves after controlled shutdown; no file operations execute inside the 30 Hz tick loop.

## Operator workflow

Use a private, operator-controlled directory and unique filenames on a local hard-link-capable filesystem (for example ext4 or NTFS). The file store never replaces an existing revision.

```sh
cargo run --locked -p flare-server -- --ticks 3 --checkpoint world-001.flw
cargo run --locked -p flare-server -- --ticks 3 --restore world-001.flw --checkpoint world-002.flw
```

The initial CLI host without a restore is empty. To create non-player fixtures, use the trusted local Host APIs and capture with `host.world().capture_checkpoint()`; use `checkpoint::write_revision` to publish.

After interruption, a sibling `.pending` file may remain. It is never accepted as a revision; leave it for inspection and choose a new final filename. Verify the intended final revision before retrying: a directory-sync or staging-cleanup failure can be reported after a valid final file has been published. If the newest final file is damaged, explicitly restore an earlier known revision into a fresh host and save with a new name. Keep the damaged file for investigation. No automatic retention, deletion, fallback, or audit journal is implemented. Do not start concurrent writers from the same history or restore while the old host is alive.

## Binary layout

All integer and IEEE-754 floats are little-endian. The fixed 28-byte header is ASCII `FLWCP001` (8 bytes), simulation tick (u64), allocation high-water mark (u64), and non-player entity count (u32). The tick must be at most half the u64 range. Up to 10,000 canonical 33-byte entity records follow:

| Field | Bytes |
|---|---:|
| Nonzero ascending entity ID, no higher than high-water mark | 8 |
| Kind (2 vehicle, 3 NPC, 4 object) | 1 |
| Dimension | 4 |
| X, Y, Z (finite, within world bounds) | 12 |
| Ownership generation (nonzero dynamic, zero static) | 8 |

The final 4 bytes are standard CRC-32/ISO-HDLC of all preceding bytes. Exact total size is 32 + 33 × count, at most 330,032 bytes. The reader reads at most one extra byte to detect oversize inputs. Wrong version, invalid count/length, checksum failure, duplicate or noncanonical IDs, invalid kinds/coordinates/generations and out-of-range ticks fail restoration before admission.

No account/character/player records, session tokens, player entities, pending commands, active owners, or replication baselines are stored. On restoration dynamic entities become server-owned and generations advance (exhausted generations stay exhausted). Allocation resumes above the recorded high-water mark. Choosing an earlier revision forks that offline history; newer discarded IDs may recur, so a fresh host and fresh endpoints are mandatory. This is not a global identity or mesh fencing mechanism.

## Durability and limitations

Validate bytes before writing, exclusively create the sibling staging file, write and sync it, then publish with a hard link that fails if the target already exists. Remove only the staging path created by this call. A filesystem without hard links fails closed. Linux also syncs the parent directory; Windows has no directory-sync guarantee in this implementation. No claims of power-loss recovery on specific disks or network filesystems. CRC is not cryptographic authentication; do not import untrusted checkpoints.

Future work: bounded asynchronous checkpoint worker, transactional storage, journal/replay, revision audit and targeted compensation, identity epochs, retention and backup policy, migration/export/import tooling, and crash/power-loss testing. The current format does not implement persistent player economy or production database recovery.
