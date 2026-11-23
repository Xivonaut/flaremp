# Synthetic replication performance

## 2026-11-23 UTC — local Linux profile

Reproducible command: `cargo run --locked --release -p flare-sim --example load_profile -- 120`. The original test harness builds 128 players and 10,000 total entities, then measures 120 ticks per layout, including world input processing, simulation, spatial-index rebuild, replication, and immediate acknowledgements. It does not pace ticks to real time or use sockets, an actual game engine, rendering, encryption, or a production persistence layer.

Environment: Debian 13 x86_64, Rust 1.100.0, AMD EPYC 9V74 virtual CPU (9 visible logical CPUs); single-threaded profile on a shared virtualized environment. Hardware and load conditions are not controlled dedicated-server production measurements.

| Layout | Version | P50 (ms) | P95 (ms) | P99 (ms) | Max (ms) |
|---|---|---:|---:|---:|---:|
| Distributed | Baseline `ac61e98` | 1.193 | 1.326 | 1.474 | 1.699 |
| Clustered | Baseline `ac61e98` | 89.589 | 105.869 | 168.815 | 179.922 |
| Distributed | Borrowed spatial index | 0.904 | 1.031 | 1.143 | 2.130 |
| Clustered | Borrowed spatial index | 14.098 | 15.979 | 18.953 | 58.060 |
| Distributed | Repeat, peak RSS measurement | 0.967 | 1.196 | 1.251 | 1.410 |
| Clustered | Repeat, peak RSS measurement | 14.472 | 16.892 | 20.608 | 63.995 |

Peak RSS in the repeat was 8,448 KiB for the single standalone profile process containing both sequential scenarios, reported by Linux `getrusage(RUSAGE_CHILDREN)` from a Python wrapper that launched the release executable directly. This is not per-client memory or a soak-test result. On every run, the distributed scenario emitted 16,608 upserts, zero removes and 128 full snapshots; the crowded scenario emitted 796,098 upserts, 43,743 removes and 128 full snapshots. These are logical event counts, not encoded byte counts.

The optimization stores borrowed entity references in the per-tick spatial index, eliminates repeated map lookups during candidate traversal, avoids visibility-set lookups inside the entry radius, and selects the same bounded set using deterministic distance and identity tie-breaking. The index borrows the world, preventing mutable world access while a replication index is live. No change was made to streaming radii or the visible-entity cap. Identical event counts provide an additional coarse comparison; the regression suite explicitly covers entry, retention and exit behavior.

Both optimized runs met the synthetic P99 <25 ms target for this profile. Individual crowded ticks exceeded the 33.3 ms simulation budget, so pacing stability is not established. Do not extrapolate these results to actual networking, 1,000 concurrent clients, live game performance, or the 72-hour stability requirement. Pending evidence: actual encoded bandwidth, measured network latency, loss/jitter and reordering, prolonged memory monitoring, fixed-rate server scheduler and Windows CI.
