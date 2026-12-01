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

## 2026-11-24 UTC — bounded local host profile

Run `cargo run --locked --release -p flare-server --example host_profile -- 120`. Same synthetic 128-player / 10,000-entity geometry and Rust/Linux environment as above. The new harness measures only the host's `tick_once()` including bounded command dequeue, authoritative simulation, interest queries, replication and snapshot enqueue; admission, consumer dequeue and client-side processing are outside the measured interval. Clients acknowledge each received snapshot before the next tick. No socket, pacing, encryption or game integration is involved.

| Layout | P50 (ms) | P95 (ms) | P99 (ms) | Max (ms) | Backpressure events |
|---|---:|---:|---:|---:|---:|
| Distributed | 1.010 | 1.225 | 1.293 | 1.311 | 0 |
| Clustered | 14.726 | 17.706 | 21.440 | 27.799 | 0 |

Logical snapshot event counts matched the prior profile (distributed: 16,608 upserts, 0 removes, 128 full snapshots; clustered: 796,098 upserts, 43,743 removes, 128 full snapshots). Both layouts met the P99 target in this single local run with all queues promptly drained. The separate slow-consumer test verifies bounded backpressure and full snapshot recovery. These are not wire measurements or a long-duration proof of 30 Hz pacing; the paced host smoke test and deterministic scheduler tests exercise clock and stop semantics separately.

## 2026-11-24 UTC — actual encoded fixture frame bytes

The `host_profile -- 120` harness now exercises the original v1 codec in both directions for the same synthetic 128 players, 10,000 entities and 120 ticks per layout. Byte counts include frame headers and payloads; they exclude any network headers, encryption, fragmentation, retransmission and pacing. Tick duration measures the world writer (codec/consumer work is outside that interval).

| Layout | P50 (ms) | P95 (ms) | P99 (ms) | Max (ms) | Upstream bytes, total | Downstream bytes, total |
|---|---:|---:|---:|---:|---:|---:|
| Distributed | 1.001 | 1.094 | 1.383 | 1.399 | 614,400 | 983,520 |
| Clustered | 14.268 | 15.520 | 16.163 | 36.226 | 614,400 | 20,820,714 |

Each client submitted 4,800 encoded upstream bytes over the run (inputs and ACKs). Downstream per-client range was 7,440–7,690 bytes distributed and 121,464–217,700 bytes clustered. At a hypothetical 30 ticks/s these counts correspond to mean application-frame rates of roughly 9.6 kbit/s upstream, 15.4 kbit/s distributed downstream and 325.3 kbit/s clustered downstream. These are derived rates, not measured wire throughput. Backpressure count was zero in both layouts; promptly drained synthetic consumers are not a packet-loss test. Clustered maximum exceeded the nominal 33.3 ms deadline; P99 did not. Encoded budgets, adaptation, packet loss and network latency remain pending.

## 2026-11-24 UTC — deterministic virtual impairment and state age

Run `cargo run --locked --release -p flare-sim --example impairment_profile -- 128 10000 120`. Both original synthetic layouts use 128 independent local clients and 10,000 entities, 120 virtual movement ticks followed by 60 settle ticks. Every twentieth offered original frame per direction is lost (phases vary by client), selected frames are duplicated, and scheduled delay varies deterministically from 0 to 250,000 µs; delivery is polled at the 30 Hz tick boundary. The actual observed age of an applied snapshot uses its source tick, so delayed stale frames do not count as applied latency. Latest-view age is sampled for every client/tick that has a view, including ticks with no new applied snapshot. No-view samples are counted separately. This is not a measurement of wall-clock network RTT, random Internet loss or transport throughput.

| Metric | Distributed | Clustered |
|---|---:|---:|
| Downstream offered / lost original frames | 23,040 / 1,152 | 23,040 / 1,152 |
| Upstream offered / lost original frames | 25,045 / 1,254 | 25,045 / 1,254 |
| Downstream duplicated frames | 597 | 597 |
| Applied / stale snapshots | 9,685 / 12,299 | 9,685 / 12,299 |
| Applied age P50 / P95 / P99 (ms) | 0 / 66.667 / 133.333 | 0 / 66.667 / 133.333 |
| Latest-view age P50 / P95 / P99 (ms) | 33.334 / 100.000 / 133.334 | 33.334 / 100.000 / 133.334 |
| Latest-view max age (ms) | 166.667 | 166.667 |
| No-view samples at startup | 24 | 24 |
| Peak upstream / downstream pending frames per link | 9 / 6 | 9 / 6 |
| Queue overflow / host or ingress backpressure | 0 / 0 | 0 / 0 |
| Converged clients after settle | 128 / 128 | 128 / 128 |

Both layouts had 11,033 rejected stale/duplicate commands, zero missing-baseline observations and zero resync requests in this specific pattern. Other regression tests exercise explicit resync and baseline expiration. Convergence means each client has its own entity, all current entry-radius relevant entities selected by the same visibility cap, and all retained entities equal to the authoritative settled world; hysteresis may retain additional valid entities. The test repeats the small scenario and compares identical reports. A finite horizon can retain not-yet-due frames, so delivered count need not equal offered minus loss plus duplicates. The scheduled delay ceiling is 250 ms; tick-boundary delivery rounding can add up to one tick. Production transport, continuous pacing under load, burst loss, reconnect and long soak remain unverified.

## 2026-11-24 UTC — opt-in adaptive delta budget

Compare `host_profile -- 120` (eager) with `host_profile -- 120 1024` (adaptive) on the same local Linux release build, 128 players and 10,000 entities. Each regular delta has at most 1,024 encoded bytes; complete initial/recovery keyframes have a separate 12,837-byte cap. Frame lengths are checked against actual encoded bytes. Immediate consumers acknowledge every frame. The 120-tick dense profile emitted 20,820,714 downstream bytes eager versus 16,927,439 adaptive (18.7% lower); all 128 initial keyframes counted, no extra keyframes or queue overflow. Upstream bytes are unchanged (614,400). The distributed layout is unchanged (983,520 downstream bytes), because its visible change set already fits the budget.

| Layout/mode | P50 (ms) | P95 (ms) | P99 (ms) | Max (ms) | Max delta bytes | Max full bytes |
|---|---:|---:|---:|---:|---:|---:|
| Distributed eager | 0.994 | 1.079 | 1.263 | 1.474 | 87 | 287 |
| Distributed adaptive run 1 | 1.118 | 1.352 | 1.595 | 2.990 | 87 | 287 |
| Distributed adaptive repeat | 1.056 | 1.246 | 1.599 | 2.324 | 87 | 287 |
| Clustered eager | 13.691 | 16.819 | 39.683 | 69.254 | 1,851 | 12,837 |
| Clustered adaptive run 1 | 16.230 | 17.759 | 34.663 | 45.456 | 1,020 | 12,837 |
| Clustered adaptive repeat | 19.242 | 24.448 | 79.531 | 96.925 | 1,020 | 12,837 |

Dense P99 did not meet the 25 ms target in these runs, even eager on this shared environment. Keep the new scheduler opt-in until repeatable profiling and further optimization; do not treat earlier faster samples as an acceptance gate. The 1,024-byte budget is a regular frame cap, not a total per-second or network byte ceiling. A separate virtual impairment run (`impairment_profile -- 128 10000 120 1024`) converged 128/128 clients in both layouts, latest-view P99 133.334 ms, no overflow, and every delivered delta below its configured cap. That pattern measures snapshot freshness, not the age of the individual deferred entity updates; per-entity freshness under sustained congestion is pending.

## 2026-11-24 UTC — local prediction/reconciliation and interpolation

Run `cargo run --locked --release -p flare-sim --example prediction_profile -- 128 10000 1024`. The same original virtual link and 1,024-byte adaptive delta policy are used; each client predicts 120 movement inputs, then 60 neutral input ticks. The neutral heartbeat advances the server's sequence frontier even if the final motion input was lost. The test reconciles each applied authoritative snapshot and updates a bounded remote presentation scene. The measurement counts nonzero prediction corrections rounded to millimeters in the synthetic position model; it does not measure rendering performance or actual game motion.

| Metric | Distributed | Clustered |
|---|---:|---:|
| Authoritative replica and prediction converged | 128/128 | 128/128 |
| Nonzero corrections | 4,029 | 4,029 |
| Maximum correction (synthetic units) | 1.400 | 1.400 |
| Peak pending inputs per predictor | 11 | 11 |
| Peak remote tracks per client | 9 | 511 |
| Latest-view P99 age (virtual ms) | 133.334 | 133.334 |
| Host/ingress backpressure and virtual queue overflow | 0 | 0 |

Downstream offered/lost were 23,040/1,152; upstream offered/lost were 32,725/1,638, including neutral inputs and ACKs. This scenario verifies final convergence after settling, not smooth rendered motion during congestion. The largest observed correction remains a visual smoothing design input. Per-entity interpolation tests cover fractional sampling, stale samples, held endpoints, dimension changes and track removal. No new server timing acceptance or wire network throughput is claimed.

## 2026-11-24 UTC — offline checkpoint profile

Run `cargo run --locked --release -p flare-core --example checkpoint_profile`. A single local Linux x86_64 release run on a shared AMD EPYC 9V74 virtual CPU captured and restored 10,000 original entities (2,500 vehicles, 2,500 NPCs and 5,000 objects, four dimensions) 100 times. Each encoded checkpoint was 330,032 bytes; every restored entity map matched its source.

| Operation | P50 (ms) | P95 (ms) | P99 (ms) |
|---|---:|---:|---:|
| Capture + CRC | 2.039 | 2.312 | 2.642 |
| Validate + restore | 2.619 | 2.939 | 4.641 |

These are in-memory codec/restore timings, not disk latency or tick-loop performance; disk persistence is outside the running host. The local disk/CLI tests separately validate restart, corrupted revision rejection, no-replacement publication and prior-revision recovery. No asynchronous checkpoint or power-loss latency target is verified.

The repeat during full local CI-command verification measured capture P99 2.476 ms and restore P99 2.895 ms. The standard 120-tick host regression profile on the same build (no checkpoint work during ticks) gave:

| Layout/mode | P50 (ms) | P95 (ms) | P99 (ms) | Max (ms) | Downstream bytes |
|---|---:|---:|---:|---:|---:|
| Distributed eager | 1.086 | 1.399 | 2.706 | 3.339 | 983,520 |
| Distributed adaptive | 1.112 | 1.349 | 2.149 | 2.217 | 983,520 |
| Clustered eager | 13.561 | 16.533 | 19.785 | 97.477 | 20,820,714 |
| Clustered adaptive | 17.987 | 24.621 | 58.357 | 61.824 | 16,927,439 |

All four cases had zero local backpressure. Adaptive downstream savings remain 18.7% in the clustered layout, but P99 remains above target; eager maximum also exceeded the 30 Hz tick deadline. No change to the acceptance status or default policy.

## 2026-11-24 UTC — local reconnect regression

The simultaneous reconnect integration test builds a dense 128-player, 10,000-entity world, drops all original local endpoints, verifies all retained session/entity IDs and positions, resumes all 128 with new connections, then applies full snapshots and rebuilds each presentation. All 128 sessions resume, entity count remains 10,000, each view contains 512 entities and no host queue backpressure is observed. This is a local deterministic correctness test, not a reconnect latency measurement on a network.

Repeated 120-tick host profiles on the reconnect build (same original layouts, grace disabled):

| Layout/mode | P50 (ms) | P95 (ms) | P99 (ms) | Max (ms) | Downstream bytes |
|---|---:|---:|---:|---:|---:|
| Distributed eager | 1.101 | 1.816 | 3.864 | 4.245 | 983,520 |
| Distributed adaptive | 1.255 | 3.095 | 4.097 | 22.257 | 983,520 |
| Clustered eager | 16.936 | 23.519 | 85.780 | 103.524 | 20,820,714 |
| Clustered adaptive | 20.390 | 26.563 | 41.775 | 102.962 | 16,927,439 |

Both dense P99 values exceeded 25 ms in this shared environment; no stable timing acceptance or speedup is claimed. All encoded counts match previous runs and no backpressure occurred. Re-running the 128-player/10,000-entity budgeted prediction profile yielded the same virtual loss/jitter convergence (128/128 clients in both layouts, 4,029 corrections, maximum 1.400 original units, 11 pending inputs peak, latest-view P99 133.334 ms, zero queue overflow). The impairment harness does not simulate actual socket reconnect or network authentication.

## 2026-11-24 UTC — exact cell pruning and baseline move

Same local Linux x86_64 shared AMD EPYC 9V74 environment. Before/after the spatial change, run `cargo run --locked --release -p flare-server --example host_profile -- 120` and repeat with `120 1024`. The instrumented host now reports individual phases; command processing includes ACK handling, simulation includes session expiry, spatial index covers rebuild, and replication includes interest query, staging/diff and output queue. Percentiles are per phase and must not be added. Codec consumers remain outside the tick timing.

| Layout/mode | Version | P50 (ms) | P95 (ms) | P99 (ms) | Max (ms) |
|---|---|---:|---:|---:|---:|
| Distributed eager | Coarse grid / cloned ACK | 1.036 | 1.437 | 1.583 | 1.712 |
| Distributed adaptive | Coarse grid / cloned ACK | 1.102 | 1.274 | 1.841 | 2.119 |
| Clustered eager | Coarse grid / cloned ACK | 13.725 | 16.270 | 17.277 | 34.717 |
| Clustered adaptive | Coarse grid / cloned ACK | 18.799 | 22.598 | 30.338 | 32.489 |
| Distributed eager | Fine grid / moved ACK, run 1 | 1.326 | 1.562 | 2.012 | 2.737 |
| Distributed adaptive | Fine grid / moved ACK, run 1 | 1.425 | 1.861 | 2.351 | 3.048 |
| Clustered eager | Fine grid / moved ACK, run 1 | 5.786 | 6.603 | 8.375 | 75.296 |
| Clustered adaptive | Fine grid / moved ACK, run 1 | 9.469 | 11.819 | 12.528 | 15.039 |
| Distributed eager | Fine grid / moved ACK, run 2 | 1.314 | 1.926 | 5.326 | 45.395 |
| Distributed adaptive | Fine grid / moved ACK, run 2 | 1.345 | 1.426 | 1.507 | 1.651 |
| Clustered eager | Fine grid / moved ACK, run 2 | 5.888 | 7.208 | 10.385 | 15.817 |
| Clustered adaptive | Fine grid / moved ACK, run 2 | 9.190 | 11.105 | 13.518 | 70.902 |

In run 1, dense phase P50 (ms) changed from command 1.103 to 0.234 and replication 12.494 to 5.273 (eager); adaptive command 1.808 to 0.479 and replication 16.814 to 8.691. Distributed eager grid rebuild P50 increased from 0.745 to 0.965 ms, an explicit trade-off. Peak RSS for run 1, measured via Linux `getrusage(RUSAGE_CHILDREN)` of the direct profile executable (both layouts in one process), was 9,708 KiB eager and 14,296 KiB adaptive; this is not per-client memory, baseline comparison or a soak test.

All 120-tick frame and event counts match prior runs: upstream 614,400 in each layout/mode; distributed downstream 983,520; clustered eager 20,820,714 vs adaptive 16,927,439 bytes (18.7% lower). Maximum adaptive delta 1,020 bytes; full keyframe 12,837 bytes. Zero backpressure. The original loss/jitter prediction profile still converges 128/128 in each layout with all previous deterministic report values unchanged.

A longer 600-tick run (same 128 players/10,000 entities, 20 seconds of simulated time, not wall-clock paced):

| Layout/mode | P50 (ms) | P95 (ms) | P99 (ms) | Max (ms) | Downstream bytes |
|---|---:|---:|---:|---:|---:|
| Distributed eager | 1.426 | 1.975 | 2.499 | 4.173 | 4,804,194 |
| Distributed adaptive | 1.388 | 1.629 | 2.710 | 27.048 | 4,804,194 |
| Clustered eager | 6.361 | 8.318 | 12.689 | 59.606 | 147,496,980 |
| Clustered adaptive | 11.970 | 15.638 | 19.688 | 47.101 | 79,180,405 |

The longer dense adaptive run reduces encoded downstream volume by 46.3% compared with eager, with zero backpressure and 1,020-byte max regular delta. Both layouts/modes met P99 <25 ms in these local repeats; max tick duration still exceeded 33.3 ms in some runs. The implementation stays opt-in adaptive until representative hardware, paced load/soak, wire budgets and cross-platform CI provide evidence. These are original synthetic workloads, not game or network throughput.

## 2026-11-24 UTC — asynchronous checkpoint capture split

The existing release `checkpoint_profile` now measures the owned world-state copy separately from v1 encoding/CRC. A local Linux x86_64 run of 100 samples at 10,000 synthetic entities (2,500 vehicles, 2,500 NPCs, 5,000 objects, 330,032 encoded bytes) gave:

| Operation | P50 (ms) | P95 (ms) | P99 (ms) |
|---|---:|---:|---:|
| Copy (simulation boundary) | 0.348 | 0.472 | 0.574 |
| Encode + CRC (worker) | 1.646 | 1.898 | 1.938 |
| Synchronous combined capture | 2.022 | 2.263 | 2.446 |
| Validate + restore | 2.719 | 3.132 | 4.440 |

Only the copy is needed on due periodic ticks; queue polling is nonblocking. These samples exclude disk latency and concurrent replication, and phase percentiles must not be added. An injected stalled worker test proves 20 further simulation ticks progress with one outstanding capture and all 20 later due intervals counted as busy skips. The real-file paced host test writes and restores a complete 10,000-entity revision at controlled shutdown; byte size and entity map match exactly. No full-load paced persistence P99 or power-loss guarantee is claimed; this remains a separate acceptance task.

## 2026-11-24 UTC — paced host with concurrent local consumer and periodic persistence

Run `cargo run --locked --release -p flare-server --example paced_profile -- 300 eager`, repeat with `300 1024`, and with `300 1024 <existing-private-empty-root>` for checkpointing. The same shared Linux x86_64 AMD EPYC 9V74 environment; 128 synthetic clients, 10,000 entities, 300 actual wall-clock-paced ticks per layout, approximately 10 seconds. A single concurrent consumer decodes original frames, applies reconstructed views, and sends ACKs plus sequenced movement, outside the host writer. Work includes command processing, simulation, index, replication, and any due immutable checkpoint copy; it excludes final worker drain. A deadline overrun includes scheduler lateness. Effective Hz uses the interval from first to last tick start.

| Layout/mode | P50 work (ms) | P95 | P99 | Max | Overruns | Mean Hz |
|---|---:|---:|---:|---:|---:|---:|
| Distributed eager | 2.392 | 4.160 | 13.885 | 28.647 | 0 | 30.000 |
| Clustered eager | 8.328 | 11.742 | 16.347 | 19.775 | 0 | 30.000 |
| Distributed adaptive | 2.275 | 4.673 | 19.354 | 36.429 | 1 | 29.890 |
| Clustered adaptive | 13.471 | 17.148 | 20.549 | 35.170 | 1 | 29.894 |
| Distributed adaptive + checkpoints | 2.039 | 3.845 | 20.501 | 56.044 | 2 | 29.719 |
| Clustered adaptive + checkpoints | 12.949 | 16.785 | 19.093 | 20.568 | 0 | 30.000 |

| Layout/mode | Start lateness P99 (ms) | Tick-start-to-view P50 / P95 / P99 (ms) | Applied snapshots |
|---|---:|---:|---:|
| Distributed eager | 0.538 | 2.607 / 4.207 / 17.326 | 38,329 |
| Clustered eager | 0.314 | 6.852 / 14.254 / 20.426 | 38,348 |
| Distributed adaptive | 0.216 | 2.555 / 4.780 / 21.029 | 38,361 |
| Clustered adaptive | 0.346 | 8.828 / 16.047 / 21.210 | 38,400 |
| Distributed adaptive + checkpoints | 0.313 | 2.312 / 3.500 / 21.214 | 38,400 |
| Clustered adaptive + checkpoints | 0.150 | 8.490 / 15.600 / 20.042 | 38,400 |

The observation lag pairs the monotonic tick start with the consumer's completed application of its decoded view. It includes simulation and consumer scheduling/queue work, not network RTT or wire transit. All layouts/modes had 128 clients with a view, zero host/ingress backpressure, zero missing/stale snapshots, and final observed ticks between 299 and 300. Shutdown closes local endpoints, so last queued snapshots may not be observed (not packet loss). The adaptive checkpoint cases observed tick 300 for all 128 clients and wrote all ten due revisions per layout (325,808 bytes each, 9,872 non-player entities), no busy/limit skips.

| Layout/mode | Encoded upstream bytes successfully submitted | Encoded downstream bytes received |
|---|---:|---:|
| Distributed eager | 1,536,072 | 2,413,873 |
| Clustered eager | 1,536,752 | 54,257,162 |
| Distributed adaptive | 1,537,392 | 2,415,857 |
| Clustered adaptive | 1,539,072 | 40,252,819 |
| Distributed adaptive + checkpoints | 1,539,072 | 2,418,275 |
| Clustered adaptive + checkpoints | 1,539,072 | 40,252,819 |

Dense adaptive received volume is approximately 25.8% lower in these 300-tick runs; final observation counts differ, so it is not a byte-for-byte fixed-input comparison. Peak process RSS for both sequential layouts (Linux `getrusage(RUSAGE_CHILDREN)` of the direct executable) was 174,308 KiB eager, 178,712 KiB adaptive, 180,068 KiB adaptive + checkpoints. This includes the consumer's 128 reconstructed view histories, host, worker, and measurement samples. It is not server-only memory or a leak test. All six work P99s were below 25 ms; the occasional deadline miss means stable pacing is not yet guaranteed. No performance threshold is imposed on shared CI smoke runners. No actual transport, engine integration, 72-hour soak or dedicated-machine evidence is claimed.

## 2026-11-24 UTC — config-selected resource host

Run `cargo run --locked --release -p flare-server --example resource_profile -- 300`. Two local Linux x86_64 runs on a shared AMD EPYC 9V74 virtual CPU, each with 128 players, 10,000 entities and 300 eager unpaced ticks per layout. Timing includes the full host tick plus the three configured fixed-operation resources. Client frame encoding/decoding and acknowledgements are outside each measured tick; no concurrent presentation consumer, sockets, encryption or frame transit. Count assertion checks the authoritative view of all 10,000 entities on every tick; every client receives and decodes a frame with the correct tick.

| Run/layout | P50 (ms) | P95 (ms) | P99 (ms) | Max (ms) |
|---|---:|---:|---:|---:|
| 1 distributed | 1.339 | 1.582 | 1.645 | 1.649 |
| 1 clustered | 5.702 | 6.405 | 10.974 | 17.214 |
| 2 distributed | 1.421 | 1.867 | 3.088 | 3.605 |
| 2 clustered | 6.157 | 8.803 | 12.189 | 14.731 |

Both runs generated 1,536,000 upstream encoded bytes per layout; downstream bytes were 2,418,275 distributed and 54,347,719 clustered. Each layout completed 1,500 resource operations and emitted 600 inert resource outputs, with zero resource faults and zero host backpressure. Repeat peak process RSS was 9,988 KiB across both sequential layouts, measured with Linux `getrusage(RUSAGE_CHILDREN)` of the direct executable (no reconstructed client view histories). Neither the encoded bytes nor the report outputs are real network traffic. The tiny built-in programs are not representative of arbitrary mod workloads; no CPU/RSS quota or performance improvement relative to a separate run is claimed. P99 is below 25 ms for these samples only. The existing paced, virtual loss/jitter and long-soak acceptance gates remain distinct.

After introducing metadata format 2 and package-version tags, the same 300-tick local release profile was repeated: distributed P50/P95/P99/max = 1.393/1.906/3.073/4.863 ms; clustered = 6.105/8.385/12.105/21.506 ms. Both exact encoded counts, 1,500 work units, 600 outputs and zero backpressure/faults were preserved. No additional RSS or actual wire latency measurement was taken. This is a regression sample, not a controlled before/after speedup claim.

After adding the explicit SDK data-only program loader (startup only), the unchanged built-in resource profile was repeated for regression: distributed 1.326/1.631/2.552/3.727 ms P50/P95/P99/max, clustered 5.883/8.242/16.079/35.370 ms. Exact encoded counts and resource operation/output counts were unchanged; zero resource faults or backpressure. The clustered maximum exceeded the 33.3 ms deadline despite P99 below 25 ms. This is an unpaced, shared-host sample, not sustained pacing acceptance, a measurement of arbitrary mod workloads or a new wire/RSS measurement.

After adding the offline SHA-256 lock/staging tool (outside the server tick), the unchanged built-in 300-tick release regression measured distributed 1.357/1.629/1.884/3.540 ms P50/P95/P99/max and clustered 5.933/8.048/9.705/14.047 ms. Exact encoded counts (2,418,275 / 54,347,719 downstream bytes, 1,536,000 upstream per layout) and resource counts were preserved, with zero faults/backpressure. No causal performance improvement, real transport, new memory or soak acceptance is inferred.

## 2026-11-24 UTC — render-only local correction smoothing

`cargo run --locked --release -p flare-sim --example prediction_profile -- 128 10000 1024` now includes `SmoothedPredictor`, default 120 ms linear display offset decay and maximum correction/residual of 2.0 original units. Each layout has 120 movement and 60 neutral settle ticks, identical deterministic virtual 5% packet loss pattern, 0–250 ms scheduled delay, duplicates/reordering and bounded 1,024-byte regular deltas. Render time advances at the 30 Hz virtual poll boundary; no actual display, wall-clock jitter, network transmission or FPS measurement.

| Metric | Distributed | Clustered |
|---|---:|---:|
| Logical prediction corrections | 4,029 | 4,029 |
| Maximum logical correction (original units) | 1.400 | 1.400 |
| Blended corrections | 4,029 | 4,029 |
| Deliberate snap corrections | 0 | 0 |
| Max instantaneous reconciliation display jump (rounded to 0.001 units) | 0.000 | 0.000 |
| Peak display residual to prediction (original units) | 1.400 | 1.400 |
| Final authoritative view, prediction and display convergence | 128/128 each | 128/128 each |
| Peak pending inputs / remote tracks per client | 11 / 9 | 11 / 511 |
| Latest-view P99 age (virtual ms) | 133.334 | 133.334 |

Each layout offered/lost 32,725/1,638 upstream and 23,040/1,152 downstream frames, applied 9,685 and rejected 12,299 stale snapshots; no missing baselines, resync requests, queue overflow or backpressure. Reconciliation displacement is measured immediately before/after applying a snapshot, not total frame-to-frame displacement, ordinary movement or user-visible latency. The zero value is rounded at the profile's measurement resolution. Large/discontinuous corrections intentionally snap, demonstrated separately by regression tests. The final displayed position equals the authoritative world after settling. This is presentation correctness evidence only. See [client presentation](client-presentation.md).

The unchanged server resource profile (`resource_profile -- 300`) was also repeated locally: distributed P50/P95/P99/max 1.445/1.981/2.562/5.516 ms; clustered 5.896/6.776/7.215/9.662 ms. Exact encoded frame counts and resource counts unchanged, no resource faults/backpressure. Client smoothing is not in the server tick; no speedup, new RSS or production deadline acceptance is inferred.

## 2026-11-24 UTC — adaptive remote presentation clock

Compare `prediction_profile -- 128 10000 1024 fixed` and `... 1024 adaptive` for each original layout. Same 180 virtual ticks, deterministic 5% loss, 0–250 ms scheduled delay, duplicates/reordering, motion/settle and adaptive delta budget as the preceding test. Fixed clock target 2 ticks; adaptive target 2–8, 16-observation window. The clock results were identical in both layouts:

| Remote clock metric per layout | Fixed 2 ticks | Adaptive 2–8 ticks |
|---|---:|---:|
| Poll samples with accepted view | 23,016 | 23,016 |
| Cursor exactly at newest accepted tick | 3,406 | 344 |
| Unchanged-cursor intervals | 3,521 | 3,456 |
| Peak target delay (ticks) | 2 | 6 |
| Cursor lag to newest accepted tick P50/P95/P99 (ticks, rounded up to 0.001) | 2.251 / 4.001 / 5.250 | 4.000 / 6.500 / 7.001 |
| Explicit forward reanchors | 0 | 0 |

Newest-boundary samples decreased **89.9%** in this deterministic pattern (3,406 to 344), with additional interpolation delay: median lag to newest snapshot increased by 1.749 source ticks (about 58.3 ms at 30 Hz). Unchanged-cursor intervals decreased by only 65; buffering may itself hold the cursor, so this is not a claim of 89.9% fewer freezes or frame stutters. The profile checked a visible remote position at 22,836 distributed / 23,016 clustered poll samples in each policy. All cursor samples were monotonic and never beyond the newest accepted source tick. Both policies retained identical link counts, logical corrections (4,029), 128/128 authoritative view/prediction/local display convergence, zero queue overflow/backpressure and 133.334 ms virtual latest-view P99 age. These metrics concern accepted global snapshots and local cursor timing, not per-entity future samples, actual wire transit, RTT, FPS or production rendering quality. See [client presentation](client-presentation.md).

Unchanged server-only `resource_profile -- 300` regression: distributed P50/P95/P99/max 1.396/1.835/2.590/2.720 ms; clustered 5.771/6.931/9.313/10.831 ms. Encoded frame counts and resource counts remain identical, zero faults/backpressure. Remote clock work is client-side only; no server speedup, extra RSS or production acceptance is inferred.

## 2026-11-24 UTC — budgeted local entity placeholder lifecycle

Run `cargo run --locked --release -p flare-sim --example entity_stream_profile -- 60 100`. Original local world, 128 distinct observer views and 10,000 entities; 60 movement ticks, 100 settle ticks, 32 original object replacements at ticks 2 and 20; eager replica and immediate logical snapshot ACKs. Each client has default 32 action/16 in-flight scheduler limits, virtual deterministic preparation completes after two ticks (no real asset work). Timing samples per client per tick cover only `EntityStream::sync`, due completion handling and `frame` on the shared Linux release host, excluding simulation, replication, frame codec, renderer or file/network I/O. Each layout 20,480 timing samples.

| Metric | Distributed | Clustered |
|---|---:|---:|
| Scheduler P50 / P95 / P99 (ms) | 0.000681 / 0.000981 / 0.001482 | 0.147797 / 0.237169 / 0.355644 |
| Max measured scheduler work (ms) | 0.806918 | 4.321024 |
| Dispatched / activated | 1,134 / 1,128 | 70,535 / 69,845 |
| Retired / cancellation notices | 6 / 6 | 4,437 / 424 |
| Stale completions discarded | 6 | 690 |
| Slot backpressure client-frame samples | 0 | 8,559 |
| Peak actions / inflight / total slots | 9 / 12 / 12 | 32 / 16 / 511 |
| Final visible / desired remote memberships | 1,122 / 1,122 | 65,408 / 65,408 |
| Settled clients | 128/128 | 128/128 |

Backpressure here is intentional local deferral of pending presentation requests due to occupied slots, not network backpressure. Bounds were enforced at every poll. All clients converged after the settle period. The separate unit/integration tests exercise a real pure bounded worker thread and cancellation/epoch fences. No asset download, real renderer, GPU/CPU quota, memory usage, wire-latency or production FPS acceptance is inferred. See [client presentation](client-presentation.md).

Unchanged server resource profile (`resource_profile -- 300`): distributed P50/P95/P99/max 1.305/1.650/2.070/3.864 ms; clustered 5.908/7.387/8.325/13.403 ms, identical encoded/resource counts and zero server backpressure/faults. The local client scheduler is not in the server tick; no server speedup or production acceptance is inferred.

### 2026-11-24 — Local modular asset cache fixture (Linux)

`node examples/asset-fixture/profile.ts`: eight original synthetic 512 KiB files (4 MiB total), 256 cold chunks of 16 KiB, three warm passes with absent sources. Local asynchronous filesystem I/O and SHA-256 verification only. All 24/24 warm reads hit and verified the cache.

| Profile | Samples | P50 (ms) | P95 (ms) | P99 (ms) | Total (ms) |
|---|---:|---:|---:|---:|---:|
| Cold initial | 8 | 8.630 | 16.783 | 16.783 | 77.692 |
| Warm initial | 24 | 3.195 | 4.306 | 5.489 | 68.488 |
| Cold repeat | 8 | 12.944 | 14.759 | 14.759 | 81.424 |
| Warm repeat | 24 | 2.986 | 4.136 | 5.505 | 65.777 |

Small sample sizes, local storage and OS page caching; not a disk throughput, production latency, renderer or networking benchmark. Eleven new Node tests cover integrity, bounded reservations, duplicates, cancellations, catalog mismatch, malformed data, warm reads, and concurrent exclusive publication. Native client integration is still pending.

Unchanged unpaced `resource_profile -- 300` repeat (128/10,000): distributed P50/P95/P99/max 1.286/1.442/1.552/1.641 ms; clustered 5.499/5.862/6.153/7.280 ms; 600 resource outputs and 1,500 work units per layout, zero backpressure. Encoded downstream 2,418,275 / 54,347,719 bytes respectively (not wire traffic). No acceptance inference for real transport, dedicated hardware, or soak stability.

### 2026-11-24 — Local client diagnostics precursor (Linux)

Release `flare-client-fixture`: four accepted snapshots (323 estimated encoded application bytes), three unchanged and one blended reconciliation, zero measured visual jump, one remote placeholder resident. The four caller-timed presentation work observations gave P50 0.771 µs and P95/P99/max 6.880 µs; the three virtual frame intervals were 33.334 ms by construction. This measures a tiny local fixture with no renderer or transport, not FPS or a representative client-load benchmark. The separate five diagnostic tests cover rolling windows, exact percentiles, saturation, rejected observations and prediction gauges. Reports require on-demand sorting of two fixed-size copies, not in the per-frame recording path.

Unchanged 300-tick unpaced server resource profile repeat at 128/10,000: distributed P50/P95/P99/max 1.386/2.418/4.508/16.182 ms; clustered 6.559/9.381/13.244/25.806 ms. Zero backpressure, identical encoded and resource counts. Both P99 values met the local target; shared host variance and no dedicated-hardware/transport/soak validation. Diagnostic collection is a client-side component, not part of this server profile.

### 2026-11-25 — Optional local resource inspector (Linux)

`cargo run --locked --release -p flare-server --example resource_profile -- 300 [inspect]`, paired sequential runs, same original 128 players/10,000 entities geometry, immediate acknowledgements, no transport or actual mod scripts. All profiles had the same encoded counts, 600 committed outputs/1,500 work units per layout, zero backpressure.

| Layout | Inspector | P50 (ms) | P95 (ms) | P99 (ms) | Max (ms) |
|---|---|---:|---:|---:|---:|
| Distributed | Off | 1.326 | 1.818 | 2.415 | 3.043 |
| Distributed | On | 1.432 | 1.834 | 2.816 | 8.870 |
| Clustered | Off | 6.111 | 9.281 | 11.931 | 30.378 |
| Clustered | On | 6.033 | 9.238 | 11.828 | 61.674 |

| Resource | Logical bytes | Distributed P50/P95/P99 (µs) | Clustered P50/P95/P99 (µs) | Completed ops / committed outputs (300 ticks per layout) |
|---|---:|---:|---:|---:|
| fixture-world | 144 | 0.371 / 0.611 / 0.781 | 0.551 / 1.282 / 1.653 | 300 / 0 |
| fixture-ui | 160 | 0.240 / 0.351 / 0.441 | 0.330 / 0.721 / 1.011 | 600 / 300 |
| synthetic-demo | 160 | 0.251 / 0.691 / 0.871 | 0.340 / 0.721 / 1.031 | 600 / 300 |

Elapsed samples include timer/evaluation/normal report work and scheduling variation, not CPU-time accounting. Logical bytes are program/register storage, not RSS; events are inert outputs, not wire bytes. All P99s met the local 25 ms target, but the dense inspector max 61.674 ms exceeded the 33.333 ms tick budget. Do not infer negligible overhead, speedup or deadline stability from these sequential shared-VM runs. Controlled repeated profiles and real CPU/RAM/network attribution and isolation remain pending.

### 2026-11-25 — Local deterministic replay precursor (Linux)

`cargo run --locked --release -p flare-sim --example replay_profile -- 120` recorded and verified 120 ticks each at 128 players/10,000 total entities. Distributed: 7,440 observer frame bytes, 150.926 ms record/168.941 ms replay; clustered: 169,511 observer frame bytes, 37.426 ms record/46.993 ms replay. No divergent observations in either run. These are whole-run times (replay includes fresh setup), one observer and immediate ACKs; not a server tick or network benchmark. Three tests cover ordered validation, full/delta, first divergence and bounds. See [replay](replay.md).

Unchanged unpaced server `resource_profile -- 300` repeat: distributed P50/P95/P99/max 1.423/1.932/2.245/3.116 ms; clustered 5.806/7.885/8.434/32.850 ms; encoded counts unchanged, zero backpressure. This is local regression evidence only, not sustained deadline/production acceptance.

### 2026-11-25 — Local entity inspector precursor

The release client fixture showed one synthetic remote player in the accepted tick-4 view; independent tests page all 511 remote entries at the 512-entry view cap. No renderer/inspector performance claim is made. Unchanged unpaced 300-tick server profile repeat (128/10,000): distributed P50/P95/P99/max 1.295/1.470/1.649/2.826 ms; clustered 6.116/8.192/9.409/13.790 ms. Encoded/resource counts unchanged and zero backpressure, not dedicated-hardware or sustained deadline acceptance.

### 2026-11-25 — Replay explicit delivery outage (Linux)

`cargo run --locked --release -p flare-sim --example replay_profile -- 120 outage`: both 128/10,000 layouts reproduced all recorded input outcomes, player states, one exact encoded frame and accepted observer receipt/visible membership. Six omitted snapshots (5% of 120), 34 other withheld acknowledgements, one explicit resync. All delivered snapshots applied; the final omitted snapshot left view tick 119. Distributed: 7,440 emitted observer bytes, 169.306/176.303 ms record/replay; clustered: 277,727 bytes, 33.505/35.895 ms record/replay. Whole-run elapsed, not tick or wire metrics, no delay/reordering in this replay mode. Three new tests cover omission, baseline expiry/resync and receipt divergence.

Unchanged 300-tick unpaced server profile at 128/10,000: distributed P50/P95/P99/max 1.290/2.254/3.602/5.280 ms; clustered 5.886/8.051/9.927/48.619 ms. Zero backpressure, identical encoded/resource counts. Both P99s under target, but dense max exceeds 33.333 ms; no deadline/production acceptance.

### 2026-11-25 — Fixed-memory paced summary, 600 ticks per layout

`cargo run --locked --release -p flare-server --example paced_profile -- 600 eager --summary` uses the existing concurrent local consumer and real fixed-rate scheduler at 128 players/10,000 entities. Two fixed 1,002-counter histograms retain 100 µs upper-bound buckets up to 100 ms, including zero and overflow, plus exact maxima. Aggregate counters and each client's latest accepted tick replace the per-client arrival history. Capacity 7,776,000 ticks per layout, not an achieved 72-hour run. No checkpoint worker, per-frame latency observation or real wire traffic in this mode.

| Metric | Distributed | Clustered |
|---|---:|---:|
| Wall elapsed (ms) | 19,969 | 19,977 |
| Tick work P50/P95/P99 upper bounds (ms) | ≤2.9 / ≤5.2 / ≤9.5 | ≤8.9 / ≤11.5 / ≤17.7 |
| Max tick work (ms) | 23.891 | 28.091 |
| Start lateness P50/P95/P99 upper bounds (ms) | ≤0.2 / ≤0.2 / ≤0.3 | ≤0.1 / ≤0.2 / ≤0.3 |
| Deadline overruns / host backpressure | 0 / 0 | 0 / 0 |
| Encoded upstream / downstream bytes | 3,069,952 / 4,794,083 | 3,074,592 / 147,472,357 |
| Applied snapshots / missing / stale | 76,672 / 0 / 0 | 76,791 / 0 / 0 |
| Latest observed ticks min–max | 599–599 | 599–600 |

All 128 clients observed a view, no ingress pressure, six closed submissions during clustered shutdown. Final snapshots may remain unobserved because shutdown closes the channels. Peak Linux RSS across both sequential layouts in one process: 173,604 KiB (Python `getrusage(RUSAGE_CHILDREN)` wrapping the release executable directly), includes host + 128 client views; not server-only, no RSS trend or leak claim. Both P99 upper bounds below 25 ms for these samples, zero observed deadline overruns. Longer controlled/dedicated hardware runs, memory trends, real transport and full 72-hour acceptance still required.

### 2026-11-25 — Read-only catalog cache audit (Linux)

One local `node examples/asset-fixture/profile.ts` run (Node 24.22.3): eight original 512 KiB assets, 4,194,304 verified bytes, 256 cold chunks, 24/24 warm cache hits; missing/unusable bytes zero at final audit. Cold P50/P95/P99 5.554/8.147/8.147 ms (8 samples); warm 3.328/3.840/6.164 ms (24 samples). The single complete audit took 6.880 ms. This measures sequential local filesystem and hashing only, not native client, rendering, network, server tick or production throughput. No new Rust profile was run for this increment.

### 2026-11-25 — Optional signed catalog verification (Linux)

With Node 24.22.3, the original eight-asset local profile used a 714-byte canonical catalog and an ephemeral Ed25519 key pair. 100 verification samples (signature check, parse, validate and canonical round trip) yielded P50/P95/P99 0.171/0.271/0.566 ms. The resulting catalog verified 4,194,304 content bytes, 24/24 warm hits, zero missing/unusable bytes; final audit 11.995 ms. Cold P50/P95/P99 8.257/27.968/27.968 ms (8 samples); warm 1.526/4.817/5.051 ms (24 samples). This is one local Node run, with shared-host variance, no real transport, native integration, renderer, disk-wide quota or server tick performance claim. No Rust profile rerun.

### 2026-11-25 — Cooperative asset cancellation regression (Linux)

Four deterministic tests cover cancellation before use, in flight, during a chunked source transfer, before cache commit and after publication; no cancellation latency target or OS interruption is asserted. An unchanged original local signed profile verified 4,194,304 bytes and 24/24 warm hits. Cold P50/P95/P99 15.552/17.207/17.207 ms; warm 1.377/3.401/4.008 ms; audit 24.355 ms; signed catalog P50/P95/P99 0.241/0.419/0.532 ms (100 samples). The variance does not establish a speedup or regression. No fresh Rust, transport or rendering benchmark.

### 2026-11-25 — Bounded local asset-job batches (Linux)

Node 24.22.3, eight simultaneous original 512 KiB asset requests, one active/7 queued at admission, 4,194,304 expected bytes reserved. All eight cold and all eight warm jobs completed; final active/queued/reservations zero. From batch start, cold completion P50/P95/P99 34.994/70.474/70.474 ms; warm 5.802/11.248/11.248 ms (8 samples each, including queue wait). The ordinary sequential profile in the same run also had 24/24 warm cache hits and verified 4 MiB. This is local asynchronous filesystem, hashing and FIFO wait, not server tick, replication or rendering performance. Reservation totals are expected content, not RSS. No fresh Rust profile.

### 2026-11-25 — Shared synthetic presentation demand (Linux)

Node 24.22.3, 16 overlapping consumers requesting four unique 512 KiB assets, four physical job groups, 8,388,608 expected delivery-copy bytes and 2,097,152 expected job bytes reserved at admission. All 16 cold and 16 warm consumer copies verified against their pins, with zero pending groups/subscribers/reservations at completion. P50/P95/P99 completion from batch start (16 samples each) cold 20.273/32.999/32.999 ms; warm 6.000/12.052/12.052 ms. These are only local queue, file and copy observations, not actual wire bandwidth, RSS, server tick or native renderer latency. No matched uncoalesced comparison or Rust profile was run for this increment.

### 2026-11-25 — Local synthetic presentation residency (Linux)

Node 24.22.3, 16 initial synthetic slots requesting four unique 512 KiB assets in a fresh cache. Initial readiness P50/P95/P99 48.647/98.679/98.679 ms (16 samples, queue and local verification included). Added 16 more slots referencing already resident content in one 0.136 ms batch; 32 ready slots, four backing contents, 2,097,152 retained logical payload bytes. Releasing the first 16 slots retained all four contents; final release returned logical resident/reserved bytes to zero. This is one local fixture run, not GPU, process RSS, real network or server tick performance; no comparative speedup claim or fresh native profile.

### 2026-11-25 — Changing synthetic resource visibility (Linux)

Node 24.22.3, four successive complete 32-slot views over eight original 512 KiB assets, sliding by 16 slots per revision. 80 starts and 80 retirements including final empty view, ten explicit scheduling steps with up to eight starts each, 4,194,304 peak logical resident bytes and zero final reservations. Every ready slot's content digest verified. Synchronous step P50/P95/P99 0.034/0.309/0.309 ms (10 samples); set-desired plus convergence P50/P95/P99 0.158/101.653/101.653 ms (4 samples including cold filesystem and warm in-memory transitions). These small local samples are not Rust simulation tick, network, rendering, RSS or capacity acceptance. No fresh native benchmark.

### 2026-11-25 — Signed local fixture bundle (Linux)

`node examples/sdk-fixture/signed-profile.ts`, Node 24.22.3: 100 verifications of a 298-byte signature payload and three original files (548 source bytes). P50/P95/P99 0.308/1.016/1.727 ms, including signature verification, bounded local file capture, canonical lock comparison and summary; key generation/signing excluded. All 100 checks matched the unsigned exact-byte reference. These are tiny local fixture verification samples, not a production package throughput, native runtime or server tick benchmark.

### 2026-11-25 — Local signed revision selection (Linux)

Node 24.22.3, original three-file fixture: 100 repeated signature verifications P50/P95/P99 0.358/0.706/1.504 ms. Two signed stages prepared/promoted; explicit selection rollback from revision 2 to revision 1 retained high-water 2, two stages and five audit events. Single rollback revalidation/selection observation 0.538 ms. These are small local data-only observations, not runtime restart/downtime, crash recovery, durable anti-rollback, native or production benchmark evidence.

### 2026-11-25 — Manual signed revision checkpoint (Linux)

Node 24.22.3, original signed profile: 100 verifications P50/P95/P99 0.288/0.540/1.156 ms; two stages with a 590-byte settled checkpoint. Single sample save/restore/selection rollback 1.426/1.191/0.344 ms; restored high-water 2, selected revision 1 after explicit rollback, five audit events. These are local small-fixture filesystem/signature/replay observations, not real launcher restart, crash-durability, process RSS or server-tick measurements.

### 2026-11-26 — Encoded local asset chunks (Linux)

Node 24.22.3, eight original 512 KiB assets: 4,194,304 payload bytes, 256 unique frames occupying 4,203,264 bytes (8,960 envelope bytes, 0.214% of payload). Reverse-order delivery with one omitted chunk per asset, one duplicate each and explicit retry of each omission delivered 4,334,616 encoded bytes in total. All eight final byte comparisons passed and reservations returned to zero. Per-asset local encoding, receiving and verification P50/P95/P99 1.318/4.826/4.826 ms (8 samples, source file read excluded). Deliberate omission pattern only, not measured network loss, throughput, RTT, renderer or simulation tick acceptance. No fresh native benchmark.

### 2026-11-26 — Explicit budgeted local asset batches (Linux)

Node 24.22.3, eight original 512 KiB assets in two groups of four active transfers; 256 first-attempt frames, 13 deliberately omitted (5.078%) and exactly 13 retransmitted from explicit missing-offset snapshots. 72 local batches generated 4,416,711 encoded bytes including 213,447 intentionally omitted bytes; 4,203,264 delivered bytes and all eight exact content comparisons passed. Maximum batch 65,676 bytes under the configured 65,824-byte cap; peak receiver payload reservations 2,097,152 bytes, final zero (excludes source copies, frame outputs and process heap). Per-batch local selection/encoding/receiving P50/P95/P99 0.075/0.194/0.476 ms in the first run and 0.146/1.903/5.087 ms in the repeat (72 samples each; excludes source I/O and final digest/comparison). Identical counts in both runs; shared host timing varied. Deliberate loss proxy, no socket, measured network loss/RTT, throughput, renderer, new native or simulation tick result.

### 2026-11-26 — Serial framed cache integration (Linux)

Node 24.22.3, eight original 512 KiB assets, one active transfer at a time. Eight verified cold publications, 256 encoded frames occupying 4,203,264 bytes; fresh local owner returned 24/24 verified warm hits with no transfer frames, independent audit 4,194,304 verified bytes, zero final reservations. Cold time includes cache check, trusted source verification/copy, frame batches, receipt, publication and exact byte comparison (source file read excluded); warm includes revalidated cache read and digest comparison. First run P50/P95/P99 cold 3.309/8.930/8.930 ms, warm 1.375/1.659/2.696 ms; repeat cold 3.277/11.160/11.160 ms, warm 1.259/1.683/1.745 ms (8 cold and 24 warm samples each). Small synthetic filesystem/encoding observations, not actual network or game integration, process RSS, renderer or server tick benchmark.

### 2026-11-26 — Opt-in framed presentation pipeline (Linux)

Node 24.22.3, original eight 512 KiB assets, 32 synthetic slots with four references per content, explicitly scheduled eight starts per step. Cold framed job/cache/demand/residency and a fresh warm owner with no valid source paths both settled all 32 slots in four steps; each slot digest matched, eight unique contents/4,194,304 logical resident bytes and zero final reservations. Step including asynchronous settlement P50/P95/P99 cold 0.030/109.701/109.701 ms, warm 0.017/23.608/23.608 ms (four samples per mode; first step performs the physical reads, subsequent references reuse resident content). Whole-view convergence plus final per-slot digest checking 125.730 ms cold / 40.040 ms warm (one sample each). Local small fixture, not a comparative throughput guarantee, process RSS, real network, renderer or simulation tick benchmark.

### 2026-11-26 — Aggregate physical resource diagnostics (Linux)

Node 24.22.3, 32 synthetic slots/eight original 512 KiB contents per cold and fresh warm view. Both snapshots observed eight admitted successful physical jobs, 4,194,304 delivered logical bytes, peak eight jobs/4,194,304 reserved payload bytes, zero capacity rejections/failures/cancellations and zero final reservations. Cold: 256 accepted local frames/4,203,264 encoded bytes, eight local loads; warm: zero frames/bytes, eight cache hits. Queue-wait P50/P95/P99 cold 25.902/68.968/68.968 ms, warm 5.633/22.927/22.927 ms; service P50/P95/P99 cold 8.890/16.890/16.890 ms, warm 1.962/7.187/7.187 ms (eight samples per mode). Service includes file I/O, verification, local frames and publication/read; queue wait is admission-to-dispatch. These are physical local jobs, not slot counts, per-client wire bandwidth, process RSS, CPU or simulation ticks.

### 2026-11-26 — Versioned local resource inspector readout (Linux)

Node 24.22.3, both terminal and JSON examples generated one original 32,768-byte asset with two synthetic presentation references. Each verified both slots, one physical job, two local encoded frames/32,832 bytes, and zero active or queued jobs at report time. Single local service observations 7.629 ms (terminal run) / 6.233 ms (JSON run), not a statistical benchmark. Existing 32-slot profile also passed, with eight physical jobs and zero final reservations in cold/warm modes; cold 256 encoded frames, warm zero frames. No new native/server tick/network or renderer measurement.

### 2026-11-26 — Bounded local inspector timeline (Linux)

Node 24.22.3, four explicit aggregate observations (idle, two pending slots, two ready slots, closed) of one original 32 KiB asset. Retained four, dropped zero; endpoint delta one physical load, 32,768 delivered payload bytes and 32,832 local encoded bytes. Timeline JSON output 3,734 bytes including newline in this run; elapsed 10.794 ms (one observation interval, not statistical). The 64-sample ring rollover and exact counters were independently tested; existing local asset and signed profiles also passed. No fresh native, network or server-tick evidence.

### 2026-11-26 — Known-catalog cache capacity (Linux)

Node 24.22.3, eight original 512 KiB assets, framed visibility pipeline with 2,097,152-byte logical cache cap: four ready, four failed with no automatic retry, exact 2,097,152 known/verified bytes, zero available and no over-budget flag, zero final job reservations. Single local settlement observation 60.169 ms, not a statistical benchmark. No global disk/RSS, native or wire measurement.

### 2026-11-26 — Advisory capacity preflight (Linux)

Repeat original eight 512 KiB assets with 2 MiB cap after preflight: four ready, four rejected before source/receiver work, 128 accepted frames and 2,101,632 local encoded bytes (only the admitted four files), verified capacity exactly 2,097,152 bytes, zero final job reservations. Single settlement observation 39.098 ms; no comparative speedup asserted from single shared-host samples. No native/wire or server-tick benchmark.

### 2026-11-26 — Explicit capacity denial diagnostics (Linux)

Node 24.22.3, original eight 512 KiB assets with 2 MiB cap: four ready, four failures of which all four were cache capacity denials, 128 accepted local frames/2,101,632 encoded bytes, zero final job reservations. Cold and warm unrestricted profiles each recorded zero cache capacity denials. Single bounded-capacity settlement observation 32.050 ms, not a comparative benchmark. No fresh native or wire measurement.

### 2026-11-26 — Explicit local presentation failure recovery (Linux)

Node 24.22.3, two original 512 KiB assets, one initial missing source and one continuously ready slot. Restoring the original source, explicitly re-arming one failed membership and running one scheduler step yielded two ready slots, three admitted physical jobs (one failure, two verified local loads), 64 accepted local frames and zero final job reservations. Single local re-arm-to-settlement observation 6.838 ms, excluding source restoration; not a percentile or network/engine benchmark. Three regression tests additionally exercise both local backends, atomic rejection, retry exhaustion, and fresh digest verification. The 18-test strict bundle suite passed against the pre-existing Linux native fixture binary; no fresh native build or Windows evidence.

### 2026-11-26 — Local entity-to-asset projection (Linux)

Node 24.22.3, two original synthetic 512-record views (own player plus 511 remote), nearest cap 64. Each selected 64, omitted 447, and settled 64 ready in four explicit steps. Four distinct original 512 KiB contents, 2,097,152 logical resident bytes, zero final physical-job reservations. First view: four physical local loads; disjoint second view retired 64 and added four verified cache hits (eight cumulative jobs). Single sync-to-settlement observations 38.740 ms cold and 15.074 ms warm; not statistical latency or simulation ticks, excludes final digest assertions and not real wire/render/RSS evidence. Three local bridge regression tests passed; native client coupling not tested.

### 2026-11-26 — Local full-view byte interchange (Linux)

Node 24.22.3, same two original 512-record views, now encoded through the bounded full v1 representation and decoded before projection. Exactly 12,837 bytes per view, 64 ready/447 omitted each, four unique 512 KiB contents, four physical local loads then four warm verified cache hits, zero final job reservations. Observed single decode/project-to-settlement durations 32.107 ms cold and 14.871 ms warm, excluding fixture encoding and final digest assertions; not a percentile or wire/native/render benchmark. Three new local tests passed; shared Rust golden test added but unexecuted without compiler. The separate strict bundle suite passed all 18 tests with the pre-existing Linux server binary, not a fresh native build.

### 2026-11-26 — Native export acceptance gate (local Node evidence only)

The native exporter/CLI and strict integration test were added to source, but no fresh Rust toolchain was available. The independent Node suite passed 103 tests with both native integration tests intentionally skipped; strict client verification rejected both a missing binary path and the pre-existing older client binary (not a positive native result). The original Node profile again settled two 512-record full views with 64 ready/447 omitted per view, four cold loads followed by four verified hits, 2,097,152 logical resident bytes and zero final job reservations. Single local decode/project-to-settlement observations 41.060/13.988 ms, not native, wire or percentile measurements. No new native performance claim.

### 2026-11-27 — Local latest-view mailbox burst profile (Linux)

Node 24.22.3, 30 batches of 10 original full 512-record views (12,837 bytes each), explicit apply once per batch and four 16-start steps per applied view. 300 valid offers, 270 coalesced before resource admission, 30 applied; one pending view at maximum, 64 ready/447 omitted per applied view, four 512 KiB original contents (2 MiB logical residency), 120 physical jobs (four cold, 116 verified cache hits), zero final reservations and failures. Local decode/validate/copy offer P50/P95/P99 0.325/1.252/2.163 ms (300 samples). Apply-to-settlement including async loads P50/P95/P99 14.037/28.948/29.272 ms (30 samples), excluding fixture encoding and final digest assertions. These are unpaced local presentation measurements, not simulation tick time, network bandwidth/latency, rendering or RSS. Native code acceptance remains pending.

### 2026-11-27 — Segmented local full-view ingress (Linux)

Node 24.22.3, same 300 original 512-record views, each delivered in three segments splitting the four-byte prefix and payload. 3,852,300 local record bytes including prefixes; exact 12,841-byte records, peak partial payload reservation 12,837 bytes plus prefix, one retained pending view maximum. 30 applied/270 coalesced, 64 ready/447 omitted per apply, 120 physical jobs (four cold/116 verified cache hits), zero final partial or physical reservations. Segmented assembly/decode/offer P50/P95/P99 0.429/0.951/2.113 ms (300 samples); apply-to-settlement including async jobs 13.264/17.693/45.823 ms (30 samples). No real IPC/socket, renderer, simulation tick or RSS measured. Four new local regression tests passed; native verification remains pending.

### 2026-11-27 — Finite native batch acceptance harness (local Node only)

The shared four-record harness passed with original Node-produced two-entity full views (364 total prefix-inclusive bytes): four accepted, three coalesced, one applied, one verified asset job and zero final reservations. New native batch source and three Rust regressions are present but unexecuted without a fresh Rust toolchain. Existing 300-record segmented burst profile again passed, with 30 applied/270 coalesced and zero final reservations; segmented offer P50/P95/P99 0.425/1.024/2.139 ms, local apply-to-settlement 14.431/24.634/51.020 ms. These are independent local Node measurements, not native IPC, wire latency or simulation tick time.

### 2026-11-27 — Asynchronous local full-view reader (Linux)

Node 24.22.3, 300 original 512-record full views generated on demand in three chunks each: observed 900 received chunks, 3,852,300 total record bytes, peak chunk 12,832 bytes and incomplete payload reservation 12,837 bytes. 299 coalesced and one pending final view, no physical admission before explicit apply. Final application settled 64 ready/447 omitted in four bounded steps on four original 512 KiB asset loads, zero final reservations. One complete async read sample 208.428 ms including fixture generation and yields; one final apply-to-settlement sample 41.385 ms excluding final digest assertions. Existing 300-burst profile also passed. No percentile claim for these single observations, actual native pipe, network, tick or RSS measurement.

### 2026-11-27 — Supervised finite fixture pipe (Linux, Node child only)

Four new supervisor tests passed, including 364-byte/four-record actual local Node child output, three coalesced/one explicitly applied view, one verified asset and zero final reservations. No admission on rejected or timed-out batches. The 300-record generator smoke profile again passed (900 chunks, 3,852,300 bytes, 299 coalesced, 64 ready, four physical jobs); one local ingest observation 163.080 ms and final apply-to-settlement 39.169 ms. These are not native-process, tick, wire, RSS or percentile measurements. Fresh native execution and cross-platform CI remain pending.

### 2026-11-27 — Local presentation connection lifecycle (Linux)

Node 24.22.3, three explicit connection/disconnect cycles using increasing local epochs and reset tick 0. Each cycle reads one original 512-entity full view, applies 64 members (447 omitted), settles four unique 512 KiB content jobs and validates every ready member digest. First cycle four local loads, second and third four verified cache hits each; zero final reservations and no retained owner after disconnect. Individual ingest-to-settlement observations 36.894/13.410/17.198 ms; disconnect 0.125/0.055/0.102 ms for already-settled owners. Four deterministic lifecycle regressions also pass, including active-reader/asset-work drain; no distribution, native or network reconnect latency, tick duration or RSS claim.

### 2026-11-27 — Connection-scoped presentation handles (Linux)

The same three original 512-entity lifecycle cycles passed using scoped handles; each had 64 ready members and four physical jobs, first cold then two warm cycles, zero final reservations. Individual ingest-to-settlement observations 39.470/13.201/17.341 ms, already-settled disconnect 0.170/0.055/0.048 ms. Old-handle regression rejects late source, scheduling/read/retry and harmless late disconnect against a replacement owner. No new network/native/tick/RSS or percentile claim.

### 2026-11-27 — Bounded lifecycle diagnostics (Linux)

Node 24.22.3, three original 512-entity connection cycles: after final drain, aggregate 3 completed reads/38,523 local record bytes, 12 physical jobs including 8 verified warm hits, 6,291,456 physical delivered bytes, zero failed/cancelled jobs and zero remaining owners. Three timing samples each: read P50/P95/P99 1.156/1.846/1.846 ms, already-settled drain 0.079/0.146/0.146 ms. These small local observations are not representative tail-latency benchmarks. Separate 130-cycle regression verifies both timing windows retain exactly 128 samples and aggregate counts remain exact; no network, server tick, native, CPU or RSS acceptance.

### 2026-11-27 — Framed presentation session policy (Linux)

Node 24.22.3, three original 512-entity reconnections with fixed 64 selected/16 starts, 2 MiB logical residency and known-catalog capacity. Each settled 64 members with four physical 512 KiB jobs. First cycle 128 original local asset frames/2,101,632 bytes, two following cycles 8 verified cache hits and no frames, zero final reservations. Individual ingest/apply-to-settlement 53.399/16.105/14.966 ms. Three local observations only; not a tick, wire bandwidth, native engine or RSS benchmark.

### 2026-11-27 — Local synthetic voice recipient selection (Linux)

Node 24.22.3, 128 participants, 100 complete snapshots per layout, 38,400 route calls per layout (three modes per participant). Distributed: 0 proximity, 89,600 radio, 12,800 phone recipient results; dense: 409,600 proximity, 89,600 radio, 12,800 phone. Per-snapshot computation of the 384 route calls P50/P95/P99 distributed 0.630/1.915/2.090 ms, dense 2.591/3.475/6.632 ms, excluding snapshot replacement. No audio encoding, network, simulation tick, actual media bandwidth or RSS measurement.

### 2026-11-27 — Local voice plan revalidation (Linux)

128 participants, 100 batches of 128 original radio plans per layout. After each snapshot, remove half of listener grants, then consume all plans once. 12,800 plans per layout, 44,800 retained of 89,600 original recipient results. Batch recheck P50/P95/P99 distributed 0.449/0.964/1.297 ms, dense 0.430/1.635/2.274 ms. Excludes plan creation and snapshot replacement; no audio, transport, actual delivery, simulation timing or RSS measurement.

### 2026-11-27 — Local voice plan work admission

Both original 128-participant layouts admitted 1,024 plans in one revision (8 per sender) and rejected the 128 additional attempts, tracking exactly 128 senders. Separate regressions exercise a smaller global cap independently and verify budget reset only after accepted snapshots. No real media throughput, network rate or server timing measurement.

### 2026-11-27 — Local voice fanout accounting

Both original 128-participant layouts submitted 128 synthetic radio frame plans, each 400 logical encoded payload bytes and seven eligible recipients. Under the 262,144-byte revision cap the first 93 fanouts accounted 260,400 bytes, remaining 35 refused entirely. This is a deterministic logical count, not measured wire bandwidth, packet delivery or audio encoding.

### 2026-11-28 — Local voice recipient block policy

Both original 128-participant layouts with one paired-phone sender blocked per recipient produced 768 radio recipient pairs (six per sender) and zero phone pairs. Three dedicated regressions also verify generation scope, pre-cap exclusion, atomic list validation, copied metadata and revalidation before fanout accounting. Linux Node 24.22.3: 143 passed, two native-only skipped, zero failures. Counts are local synthetic routing observations, not actual audio delivery or network measurements.

### 2026-11-28 — Local rotating voice batch admission

In each original dense/distributed layout, 128 synthetic senders submitted one 400-byte radio observation per revision for 128 consecutive batches, seven recipients per admitted sender. Each batch admitted 93 senders and refused 35, charging 260,400 of 262,144 logical bytes. The first position rotated through all 128 IDs despite reverse request order; every sender was admitted exactly 93 times and refused 35 times (11,904 admissions, 4,480 refusals, 33,331,200 logical bytes per layout). Linux Node 24.22.3 suite: 146 passed, two native-only skipped, zero failures. These equal-cost stable-set counts do not establish real wire throughput, server tick latency, weighted fairness or network/media acceptance.

### 2026-11-28 — Local aggregate voice diagnostics

Linux Node 24.22.3, 128 original participants/128 accepted fair batches per layout, one observed run: distributed batch-processing P50/P95/P99 2.267/3.041/4.833 ms; dense 1.345/2.355/3.763 ms. Each retained 128 timing scalars, 16,384 requests, 11,904 admissions, 4,480 budget refusals, 83,328 admitted recipient pairs and 33,331,200 logical bytes; 1,744 bytes remaining in each final revision. Combined local inspector smoke produced two ready synthetic slots with 32,768 resident logical bytes and one admitted/one denied voice request under a 100-byte cap. Full Node suite 149 passed, two native-only skipped, zero failures; all eight Node smoke commands exited successfully. Timings measure only local batch validation/routing/accounting wall time, not server tick, replication latency, real wire bandwidth, native rendering, memory or audio.

### 2026-11-28 — Static local client HTML diagnostics

The same original combined local fixture generated a self-contained 6,226-byte HTML output including CLI newline (one observed run; cap 24 KiB), showing two ready slots, 32,768 logical resident bytes, and one admitted/one byte-budget refused voice request. Linux Node 24.22.3: 151 tests passed, two native-only skipped, zero failed, all nine local Node smoke commands passed. No browser layout, native rendering, FPS or mobile performance timing measured; Chromium executable unavailable in this environment.

### 2026-11-28 — Bounded local combined diagnostics history

Four explicit original lifecycle samples (initial/pending/ready/closed) showed one resource job, 32,768 delivered payload bytes, 32,832 encoded local bytes, one fair voice batch with one admission, one byte-budget refusal and 100 logical accounted bytes. One observed output run: JSON 6,678 bytes and script-free expandable HTML 7,077 bytes including CLI newline. Retention capped at 32 with rollover tested, HTML capped at 64 KiB. Linux Node 24.22.3: 153 passed, two native-only skipped, zero failed; all eleven local Node smoke commands passed. No actual browser/native graphics, network, CPU or real-media performance measurement.

### 2026-11-28 — Bounded local diagnostic channel

An original slow-consumer regression offered 1,024 local aggregate snapshots, replaced 1,023 pending values, retained one and consumed sequence 1,024. The original combined smoke emitted three lifecycle updates, coalesced two and consumed only the final ready report (two ready slots, 32,768 logical resident bytes, 100 logical voice fanout bytes). One observed combined JSON output: 1,933 bytes including CLI newline. Linux Node 24.22.3: 156 passed, two native-only skipped, zero failed; all twelve local Node smoke commands passed. These are bounded local counts, not actual IPC throughput, measured RTT, graphics or server tick performance.

### 2026-11-28 — Fenced local panel presentation

The original combined channel/panel smoke prepared the initial update, coalesced intervening publication, rejected the obsolete initial ticket and rendered only sequence 3: two ready synthetic slots, 32,768 logical resident bytes and 100 logical voice fanout bytes. Observed output 6,222 HTML bytes including CLI newline (24 KiB renderer cap); disconnect invalidated display. Linux Node 24.22.3: 158 passed, two native-only skipped, zero failed; all thirteen local Node smoke commands passed. This is headless HTML generation, not actual browser/native render timing or FPS.

### 2026-11-28 — Typed fixture metadata authoring

Local authoring reproduced the original checked-in single-gamemode config/manifest (ignoring its config comment), declared total 500 CPU microseconds/tick, 1,024 KiB and eight events/tick. One observed plan JSON output was 562 bytes including newline. A separate original 64-package bounded plan test and deterministic four-package dependency order passed; negative cases reject invalid metadata without side effects. Linux Node 24.22.3: 162 passed, two native-only skipped, zero failed; all fourteen local Node smoke commands passed. Declared budgets are not measured CPU/RSS/events throughput; native/static verification remains pending.

### 2026-11-28 — Complete typed fixture program preflight

The original authored program plan reported five fixed instructions (one start, four tick, zero stop), two static tick outputs, 128 register bytes and 1,048,576 declared memory bytes with native resident check required. Observed JSON output 1,131 bytes including newline. Separate boundary tests validated 192 instructions per program and 64 selected original programs totaling 4,096 static tick operations. Linux Node 24.22.3: 166 passed, two native-only skipped, zero failed; all fifteen local Node smoke commands passed. No instruction execution, runtime memory/performance, CPU or actual output throughput measurement.

### 2026-11-28 — Exact-byte typed authored fixture staging

The original signed local authored staging smoke captured and reverified three canonical files totaling 493 source bytes, 263 lock bytes and a 64-byte detached signature using an ephemeral synthetic key. Separate three-package staging reproduced the ordinary disk verifier's lexical lock order despite a different dependency order. Linux Node 24.22.3: 169 passed, two native-only skipped, zero failed; all sixteen local Node smoke commands passed. No actual runtime activation, production signing, network throughput or native memory/CPU measurement.

### 2026-11-28 — Signed authored revision selection

The original authored profile selected two signed local synthetic revisions and restored a 592-byte checkpoint, then rolled back to revision 1 with highest promoted revision 2 and two stages retained. Mixed file/authored source and failed/corrupt candidate regressions passed. Linux Node 24.22.3: 171 passed, two native-only skipped, zero failed; all sixteen local Node smoke commands passed. Selection data only, not native executable update, actual restart or automatic recovery performance measurement.

### 2026-11-28 — Typed fixture change review

Linux Node 24.22.3: 174 passed, two native-only skipped, zero failed; all seventeen local Node smoke commands passed. The 128-row maximum disjoint selection comparison passed. Original single-package revision review produced 3,829 JSON bytes including CLI newline, with a changed package pin and player ceiling plus one additional requested and granted permission. This is structural output size and static declared data, not CPU/RAM, network bandwidth, latency or runtime acceptance evidence.

### 2026-11-28 — Exact-byte review evidence handoff

Linux Node 24.22.3: 177 passed, two native-only skipped, zero failed; all eighteen local Node smoke commands passed. Two full disjoint 64-package selections produced 128 review rows and two bounded canonical locks. Original single-package evidence is 2,750 JSON bytes excluding CLI newline, dry-run verified three files totaling 494 source bytes using an ephemeral synthetic Ed25519 key. No stage, runtime activation, real publisher approval, transport or CPU/RAM performance measurement.

### 2026-11-28 — Current-bound reviewed local revision

Linux Node 24.22.3: 180 passed, two native-only skipped, zero failed; all nineteen local Node smoke commands passed. The original ephemeral-key profile prepared/promoted two local signed stages, saved/restored a 597-byte checkpoint and rolled back to selected revision 1 with highest promoted revision 2. No native process, live upgrade, real publisher approval, transport timing or CPU/RAM measurement.

### 2026-11-28 — Bounded durable local review receipts

Linux Node 24.22.3: 182 passed, two native-only skipped, zero failed; all nineteen local Node smoke commands passed. A full 16-stage owner retained 15 reviewed preparation receipts (14 aborted, one promoted) and restored them within the existing 8 KiB checkpoint cap. Original smoke saved/restored 705 checkpoint bytes, rolled back to selected revision 1 and retained the revision-2 promotion receipt. This measures structural data only, not native recovery, CPU/RAM, transport or production deployment.

### 2026-11-28 — Fresh Linux build and measured capacity repetition

Linux x86_64 shared execution host reporting Intel Xeon Platinum 8573C, Rust 1.85.1, Node 24.22.3, isolated fresh release target. 176 Rust tests and 184 strict Node tests passed with zero skipped; format, Clippy, all-target check, release build, 22 native smoke checks and 19 Node smoke checks passed. Original one-shot accepted-view payload 87 bytes, finite four-record stream 364 bytes; strict fresh cross-language resource readiness and server activation passed. Windows/stable CI remains pending.

Original unpaced simulation+spatial index+replication+immediate ACK, 128 players/10,000 entities, 300 ticks each (`load_profile 300`):

| Layout/run | P50 µs | P95 µs | P99 µs | Max µs |
|---|---:|---:|---:|---:|
| Distributed #1 | 1,522 | 2,831 | 4,128 | 47,242 |
| Clustered #1 | 8,575 | 10,617 | 16,356 | 42,273 |
| Distributed #2 | 1,835 | 3,698 | 4,691 | 15,427 |
| Clustered #2 | 11,130 | 20,967 | 33,058 | 45,640 |

Run #2 additionally measured Linux `RUSAGE_CHILDREN.ru_maxrss` at 8,448 KiB for the single profile process across both sequential layouts (not per-layout memory or long-duration retention).

Paced local host `paced_profile 300 eager --summary`, same capacity, no network, one concurrent local consumer, no checkpoints. Tick quantiles are fixed-bin upper bounds, not exact quantiles:

| Layout | P50 µs ≤ | P95 µs ≤ | P99 µs ≤ | Max µs | Overruns | Up/down encoded bytes |
|---|---:|---:|---:|---:|---:|---:|
| Distributed | 2,800 | 9,600 | 28,400 | 68,977 | 3 | 1,539,072 / 2,418,275 |
| Clustered | 10,300 | 14,100 | 20,500 | 134,915 | 2 | 1,539,072 / 54,374,772 |

Both applied all 38,400 frames, no host/ingress backpressure or missing baselines, all 128 views reached tick 300. Clustered histogram overflow 1; elapsed 10,116/10,163 ms distributed/clustered. No per-frame latency samples in summary mode. These bytes are encoded local fixture traffic, not actual wire bandwidth.

`impairment_profile 128 10000 120`: 180 virtual ticks including convergence, deterministic 5% periodic loss and 0–250 ms jitter/duplicates/reordering. Both layouts: upstream 25,045 offered/1,254 lost, downstream 23,040 offered/1,152 lost; no overflow or backpressure, all 128 clients converged. Applied-frame virtual latency P50/P95/P99/max 0/66,667/133,333/133,334 µs; freshness 33,334/100,000/133,334/166,667 µs; 24 no-view samples. Not wall-clock network latency. Fresh results show target misses in the paced distributed upper bound and second unpaced clustered measurement, and deadline overruns in both paced layouts; do not claim stable P99 <25 ms or soak acceptance. Dedicated-hardware repeat and spike investigation remain required.

### 2026-11-28 — Fixed-memory paced phase attribution and budget comparison

Fresh Linux x86_64 local Rust 1.85.1/Node 24.22.3: 178 Rust and 184 strict Node tests passed (zero failed/skipped), format, Clippy, all-target check, release build and 23 native/19 Node smoke commands passed. The new `paced_profile 300 eager --phases` and `paced_profile 300 1024 --phases` ran sequentially on a shared host at 128 players/10,000 entities, no network, one concurrent consumer, no checkpoints. Seven fixed histograms use 100 µs upper bounds; exact work ≥25 ms and deadline miss counts are separate because late starts may overrun even with short work. Eight slowest samples are retained by work duration/tick. No per-frame latency samples/CPU utilization; phase time includes any descheduling while that phase is measured, and unattributed time includes uninstrumented work such as return/drop overhead. The observer runs after the scheduler's work/completion timestamp; its bounded bookkeeping may affect later lateness but is not included in work.

| Policy/layout | P50 µs ≤ | P95 µs ≤ | P99 µs ≤ | Max µs | Work ≥25 ms | Overruns | Host pressure |
|---|---:|---:|---:|---:|---:|---:|---:|
| Eager/distributed | 2,600 | 5,300 | 12,100 | 60,350 | 1 | 2 | 0 |
| Eager/clustered | 10,600 | 13,800 | 22,900 | 41,364 | 3 | 2 | 14,915 |
| 1024/distributed | 2,400 | 5,600 | 9,300 | 9,936 | 0 | 1 | 0 |
| 1024/clustered | 11,100 | 16,600 | 21,900 | 50,238 | 2 | 2 | 15,747 |

| Policy/layout | Commands P99 µs ≤ | Simulation P99 µs ≤ | Index P99 µs ≤ | Replication P99 µs ≤ | Unattributed P99 µs ≤ |
|---|---:|---:|---:|---:|---:|
| Eager/distributed | 800 | 100 | 6,800 | 2,700 | 2,800 |
| Eager/clustered | 1,300 | 100 | 1,600 | 19,300 | 100 |
| 1024/distributed | 2,100 | 100 | 5,900 | 2,000 | 1,500 |
| 1024/clustered | 1,000 | 100 | 800 | 21,600 | 100 |

| Policy/layout | Upstream encoded bytes | Downstream encoded bytes | Applied frames | Full frames | Last-view tick range |
|---|---:|---:|---:|---:|---:|
| Eager/distributed | 1,533,952 | 2,410,339 | 38,272 | 128 | 299–299 |
| Eager/clustered | 932,912 | 157,573,445 | 23,247 | 11,155 | 292–295 |
| 1024/distributed | 1,535,944 | 2,415,671 | 38,358 | 128 | 299–300 |
| 1024/clustered | 901,312 | 183,556,081 | 22,457 | 13,614 | 294–298 |

No missing baselines or stale received frames, no ingress backpressure in these runs; all 128 clients observed a view, but some final queued frames were not observed at shutdown. Closed submissions occurred (0/2/72/2). Encoded bytes are local payload traffic, not wire throughput. The eager distributed worst tick 122 (60.350 ms) included index 25.294 ms, replication 18.460 ms, commands 8.538 ms and unexplained remainder 8.044 ms. Tick 205 (20.695 ms work) overran following 28.559 ms start lateness. Eager clustered tick 65 (41.364 ms) contained replication 39.336 ms. Budgeted clustered tick 149 (50.238 ms) contained commands 25.062 ms and replication 24.582 ms. Budgeted distributed had one overrun despite max work 9.936 ms, with max start lateness 63.384 ms. Shared-host scheduling is an uncontrolled factor; timings do not establish cause. Although all four P99 upper bounds are below 25 ms, the clustered pressure and keyframe churn, deadline overruns and previous target misses prevent any stable target or optimization claim. Next: reduce unnecessary replication work under full output queues and characterize recovery/keyframe volume under pressure, followed by paired repeat runs and dedicated hardware.

### 2026-11-28 — Reserve output before snapshot generation

Fresh Linux x86_64 Rust 1.85.1/Node 24.22.3: 181 Rust and 184 strict Node tests passed with no skips/failures; format, Clippy, all-target check, release build, 24 native and 19 Node smoke commands passed. `replication_skipped` counts the subset of local backpressure detected before snapshot construction; the queue remains capacity 2 and next-deliverable full/resync policy is unchanged.

Controlled `pressure_profile 120 eager` and `pressure_profile 120 1024`: 128 players/10,000 entities, 32 slow consumers drained every sixth tick (first/final ticks also drained), 96 fast consumers drained every tick. Unpaced, measured 120 ticks plus one settle tick (counts include settle); every layout/policy skipped 2,528 constructions, applied all 12,960 sent frames, verified 640 recovery full frames, and all views reached tick 121. Work excludes consumer encoding/application. Histogram quantiles are 100 µs upper bounds.

| Policy/layout | Work P50 µs ≤ | P95 µs ≤ | P99 µs ≤ | Max µs | Replication P99 µs ≤ | Full frames | Downstream encoded bytes |
|---|---:|---:|---:|---:|---:|---:|---:|
| Eager/distributed | 1,800 | 2,300 | 2,900 | 3,153 | 600 | 1,376 | 1,102,470 |
| Eager/clustered | 8,600 | 15,700 | 17,000 | 32,845 | 16,600 | 1,376 | 31,372,022 |
| 1024/distributed | 1,900 | 2,200 | 2,600 | 2,663 | 700 | 1,376 | 1,102,470 |
| 1024/clustered | 12,500 | 18,600 | 21,700 | 27,314 | 21,100 | 1,403 | 29,574,962 |

Fresh concurrent paced `300 eager --phases` and `300 1024 --phases` on the same shared execution environment, 128 players/10,000 entities, no checkpoints. All four had zero host/ingress pressure, zero skipped constructions, zero missing/stale frames and closed submissions. Prior pressured runs and these unpressured runs are not directly comparable; do not infer the timing improvement from this change where the optimization did not execute.

| Policy/layout | Work P50 µs ≤ | P95 µs ≤ | P99 µs ≤ | Max µs | Work ≥25 ms | Overruns | Applied/full frames | Downstream encoded bytes |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Eager/distributed | 2,400 | 6,300 | 14,300 | 53,913 | 1 | 1 | 38,332/128 | 2,414,059 |
| Eager/clustered | 10,200 | 13,100 | 17,700 | 102,248 | 3 | 2 | 38,400/128 | 54,286,692 |
| 1024/distributed | 2,400 | 4,000 | 8,900 | 30,063 | 2 | 0 | 38,400/128 | 2,418,275 |
| 1024/clustered | 20,500 | 24,000 | 51,900 | 73,070 | 12 | 7 | 38,400/145 | 40,443,151 |

Replication P99 upper bounds 1,500/16,700/1,500/31,800 µs respectively. Eager distributed worst tick had 52.452 ms index work, clustered worst 101.284 ms replication; budgeted clustered worst tick had 32.471 ms index and 32.654 ms replication. Eager clustered one histogram overflow. Upstream 1,536,352/1,539,072/1,539,072/1,539,072 bytes. Final-view tick range 299–300 for eager distributed, 300 for other layouts. All 128 observed views; concurrent shutdown can discard unobserved frames. These are local payload bytes, not wire bandwidth/network latency or guaranteed deadline stability. The slow-consumer controlled test proves the intended work avoidance and recovery correctness, not a universal speedup; dense budgeted per-peer scheduling cost and shared-host stalls need further study.

### 2026-11-28 — Exact adaptive candidate fast paths and paired repetitions

The scheduler computes independent byte costs once (reusing the previous entity from the sorted diff), avoids sorting if every positive cost fits, and partitions by the same total priority for uniform positive costs under insufficient budget. Mixed costs still use the complete ordered pass; a later refund must not retry earlier rejected candidates. Three new oracle tests compare exact states and selected-at metadata against the original reference, including full capacity, ties, 31 deterministic varied states and nine budget choices per state. A prototype scanning baseline/age maps with merged iterators was not retained: paired 120-tick process CPU totals were old 2,080.929/2,438.122 ms and prototype 2,482.525/2,519.613 ms; it did not justify the wider scans. The final code uses keyed lookups for changed candidates instead.

Final paired sequence old `58a9fe9` / candidate / candidate / old, `host_profile 300 1024`, 128 players/10,000 entities in each layout, unpaced, same shared Linux x86_64 host and Rust 1.85.1 release profile. CPU column is cumulative child user+system CPU across both layouts from Linux `getrusage(RUSAGE_CHILDREN)`, not tick CPU or wall-clock latency. Reported tick quantiles are exact measured microseconds.

| Run | Process CPU ms | Wall ms | Distributed P50/P95/P99 µs | Clustered P50/P95/P99 µs | Clustered replication P50/P95/P99 µs |
|---|---:|---:|---:|---:|---:|
| Old A | 5,756.641 | 5,762.712 | 1,844 / 2,566 / 3,020 | 15,651 / 21,883 / 51,626 | 14,572 / 20,118 / 46,214 |
| Candidate A | 6,268.536 | 6,277.442 | 1,855 / 2,705 / 3,927 | 15,706 / 35,901 / 55,148 | 14,695 / 33,673 / 48,280 |
| Candidate B | 6,207.028 | 6,217.391 | 2,204 / 3,766 / 8,284 | 15,909 / 23,874 / 80,140 | 14,801 / 22,221 / 73,141 |
| Old B | 7,030.727 | 7,051.652 | 2,113 / 3,480 / 4,459 | 19,928 / 25,488 / 58,120 | 18,786 / 23,911 / 57,192 |

Identical across all four runs: distributed 39,899 upserts/0 removals/128 full frames, 2,418,275 downstream encoded bytes, max delta/full 112/287; clustered 1,521,883 upserts/98,118 removals/128 full frames, 40,252,819 downstream encoded bytes, max delta/full 1,020/12,837. Both upstream 1,536,000 bytes and zero host backpressure. Thus the logical output counts and caps match; the unit oracle additionally compares exact selected entities and ages, rather than inferring equivalence from totals alone. Candidate process CPU lies between the old repetitions, and dense P99 remains above 25 ms. No reliable measured speedup, stable timing or production/network acceptance; keep eager default and investigate shared-host stalls and dense state construction before further policy tuning.

The final budgeted `pressure_profile 120 1024` retained exactly the prior skip/apply/recovery counts and identical downstream totals: 1,102,470 distributed / 29,574,962 clustered bytes, 1,376 / 1,403 full frames, tick 121 at all clients. Work P99 upper bound 5.6/21.7 ms; replication P99 upper bound 2.5/20.0 ms. Local fresh Rust 1.85.1 and Node 24.22.3: 184 Rust and 184 strict Node tests passed with zero skips/failures; fmt, Clippy, check, release and all 24 native/19 Node smoke checks passed. Windows/CI remains independent.

### 2026-11-28 — Contiguous spatial index ranges and paired capacity evidence

The index build uses bounded sorted entries and exactly counted cell/row ranges, no per-cell entity-vector allocation. Two additional tests verify disjoint coverage for 10,000 sparse cells and dense same-position dimension separation including `u32::MAX`; the existing full-scan oracle covers moving observers, hysteresis, negative/world-edge coordinates, exact ties and 3D bounds. The first prototype sorted by cell and ID: dense eager index P50 651/705 µs versus old 315/317 µs. Because the existing total priority already resolves identity ties, the final build sorts only by cell key. No change to accepted view.

Final paired unpaced `host_profile 300` (eager) and `host_profile 300 1024` at 128 players/10,000 entities, old `a432213` vs final candidate, Linux x86_64 shared host, Rust 1.85.1. CPU = child user+system time across both layouts; RSS = per-child `RUSAGE_CHILDREN.ru_maxrss` from a fresh measurement process (not per-layout, not isolated index allocations). Quantiles are measured wall-clock microseconds; no transport or pacing in this profile.

| Policy/run | Process CPU ms | Peak RSS KiB | Distributed work P50/P95/P99 µs | Clustered work P50/P95/P99 µs |
|---|---:|---:|---:|---:|
| Eager old A | 3,733.250 | 10,092 | 1,752 / 4,731 / 7,066 | 9,443 / 12,384 / 21,164 |
| Eager new A | 3,431.397 | 10,220 | 768 / 1,168 / 1,974 | 9,896 / 11,692 / 20,941 |
| Eager new B | 3,633.136 | 10,244 | 805 / 1,941 / 2,527 | 10,256 / 11,948 / 24,373 |
| Eager old B | 3,645.255 | 10,100 | 1,737 / 2,377 / 2,884 | 9,471 / 11,334 / 19,275 |
| 1024 old | 5,601.943 | 14,836 | 1,834 / 2,567 / 3,708 | 15,561 / 20,723 / 28,757 |
| 1024 new | 5,399.505 | 15,084 | 841 / 1,123 / 1,348 | 15,577 / 23,643 / 38,715 |

| Policy/run | Distributed index P50/P95/P99 µs | Clustered index P50/P95/P99 µs |
|---|---:|---:|
| Eager old A | 1,193 / 2,230 / 4,922 | 311 / 558 / 865 |
| Eager new A | 499 / 787 / 1,724 | 266 / 442 / 966 |
| Eager new B | 508 / 957 / 1,105 | 296 / 452 / 771 |
| Eager old B | 1,185 / 1,624 / 1,852 | 314 / 485 / 805 |
| 1024 old | 1,209 / 1,709 / 2,261 | 348 / 618 / 832 |
| 1024 new | 494 / 696 / 1,021 | 316 / 498 / 758 |

All runs preserved upstream 1,536,000 bytes, zero backpressure, distributed 39,899 upserts/0 removals/128 full frames, 2,418,275 downstream bytes, max delta/full 112/287. Eager clustered 2,085,679 upserts/98,118 removals/128 full, 54,347,719 downstream bytes, max delta/full 2,211/12,837; 1024 clustered 1,521,883 upserts/98,118 removals/128 full, 40,252,819 downstream bytes, max delta/full 1,020/12,837. New distributed median index time is about 57–59% lower in these paired runs, but clustered work/tails and process RSS are not uniformly improved. This is shared-host evidence only; production timing target remains unaccepted.

Fresh concurrent `paced_profile 300 eager --phases` and `300 1024 --phases`, same 128/10k capacity, no checkpoints; fixed-bin upper bounds (µs), not exact quantiles. Zero host/ingress backpressure, skips, missing baselines and stale received frames in all four layouts. All 128 clients have a view; eager and budgeted distributed/eager dense had some final queued frames unobserved by shutdown.

| Policy/layout | Work P50/P95/P99 µs ≤ | Work max µs | Index P99 ≤ | Replication P99 ≤ | ≥25 ms work | Overruns | Applied/full | Downstream bytes |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Eager/distributed | 1,400 / 2,200 / 3,700 | 19,341 | 1,900 | 1,600 | 0 | 1 | 38,392/128 | 2,417,779 |
| Eager/clustered | 10,700 / 14,600 / 30,400 | 41,057 | 900 | 27,600 | 6 | 1 | 38,390/144 | 54,528,500 |
| 1024/distributed | 1,100 / 2,500 / 6,500 | 9,228 | 3,100 | 2,400 | 0 | 1 | 38,293/128 | 2,411,641 |
| 1024/clustered | 19,600 / 23,000 / 26,500 | 46,535 | 900 | 25,300 | 5 | 1 | 38,400/130 | 40,280,794 |

Upstream bytes 1,538,752/1,538,552/1,534,792/1,539,072; six closed submissions in eager clustered only. Distributed start-lateness maxima 84.114/52.212 ms caused overruns despite sub-25-ms maximum work. Clustered worst ticks contained 39.896/45.642 ms replication wall time. No per-frame latency observations in summary mode; these are encoded payload bytes, not actual network throughput. Dedicated host, longer verification and stable target remain pending. Fresh Linux Rust 1.85.1/Node 24.22.3: 186 Rust and 184 strict Node passed with no failures/skips, format, Clippy, check, release build and all 24 native/19 Node smoke commands passed.

### 2026-11-28 — Contiguous server replica state

Current/staged/retained server entity records now reside in ID-sorted vectors; no client API change. A new independent map oracle checks insertion, replacement, retention, ordered exact diff and encoded size at the full 512-record cap. The adaptive reference now uses independent map lookups instead of the production diff. The earlier spatial and adaptive tests remain. Paired unpaced `host_profile 300` / `host_profile 300 1024` with 128 players and 10,000 entities, old `3a93e21` vs candidate, Linux x86_64 shared host, Rust 1.85.1. Each policy uses old/new/new/old order; process CPU/RSS from separate `RUSAGE_CHILDREN` observations across both layouts. No concurrent build/test during these final repeats.

| Policy/run | CPU ms | Peak RSS KiB | Distributed work P50/P95/P99 µs | Clustered work P50/P95/P99 µs | Clustered replication P50/P95/P99 µs |
|---|---:|---:|---:|---:|---:|
| 1024 old A | 5,298.412 | 15,092 | 864 / 1,211 / 1,421 | 15,355 / 19,114 / 52,009 | 14,399 / 18,045 / 45,292 |
| 1024 new A | 3,246.815 | 10,356 | 740 / 1,044 / 1,443 | 9,286 / 11,485 / 14,510 | 8,982 / 11,014 / 14,202 |
| 1024 new B | 3,611.205 | 10,212 | 756 / 1,399 / 1,592 | 10,125 / 13,877 / 26,007 | 9,778 / 13,359 / 25,347 |
| 1024 old B | 5,359.870 | 15,136 | 866 / 1,282 / 1,675 | 15,797 / 18,991 / 35,327 | 14,796 / 17,959 / 33,107 |
| Eager old A | 4,006.241 | 10,120 | 790 / 1,117 / 1,308 | 11,265 / 16,232 / 32,986 | 10,517 / 14,744 / 28,359 |
| Eager new A | 2,496.936 | 8,544 | 710 / 1,176 / 2,445 | 6,722 / 8,479 / 16,090 | 6,419 / 8,165 / 14,592 |
| Eager new B | 2,686.240 | 8,564 | 728 / 1,350 / 1,558 | 7,522 / 9,226 / 10,863 | 7,118 / 8,789 / 10,346 |
| Eager old B | 3,966.402 | 10,244 | 849 / 1,488 / 2,362 | 11,387 / 15,303 / 17,388 | 10,518 / 14,643 / 16,503 |

Identical totals in every run: 1,536,000 upstream bytes per layout; zero host backpressure. Distributed 39,899 upserts/0 removes/128 full frames, 2,418,275 downstream bytes, max delta/full 112/287. Eager clustered 2,085,679 upserts/98,118 removes/128 full, 54,347,719 downstream bytes, max delta/full 2,211/12,837; budgeted clustered 1,521,883 upserts/98,118 removes/128 full, 40,252,819 downstream bytes, max delta/full 1,020/12,837. CPU, RSS and dense medians improved in these paired repeats, but P99 remains variable; the distributed eager new A P99 is above both old observations, and budgeted new B exceeds 25 ms. No actual wire measurement, isolated allocation measurement or stable capacity acceptance. The initial comparison also showed higher tails during shared build/test contention; not used for the final paired estimates.

Fresh local Linux Rust 1.85.1/Node 24.22.3: 187 Rust and 184 strict Node tests passed with zero failures/skips, format, Clippy, all-target check, release build and 24 native/19 Node smoke commands passed. Native CI acceptance remains independent.

Final rebuilt candidate, concurrent local consumer `paced_profile 300 eager` and `300 1024`, 128/10,000, no checkpoints. Actual elapsed wall-clock quantiles (µs), not network RTT or renderer latency. Every layout had 128 clients with a view, zero missing/stale frames, host skips, host/ingress pressure; queue shutdown can discard the last unobserved samples.

| Policy/layout | Work P50/P95/P99 µs | Work max µs | Tick-start-to-applied-view P50/P95/P99 µs | Overruns | Applied/full | Downstream bytes |
|---|---:|---:|---:|---:|---:|---:|
| Eager distributed | 852 / 1,687 / 4,300 | 12,724 | 1,442 / 2,649 / 6,990 | 0 | 38,333/128 | 2,414,121 |
| Eager clustered | 7,045 / 12,094 / 18,359 | 23,590 | 5,238 / 16,388 / 25,052 | 0 | 38,389/172 | 54,724,557 |
| 1024 distributed | 1,031 / 2,542 / 5,770 | 8,510 | 1,568 / 2,852 / 6,035 | 0 | 38,272/128 | 2,410,339 |
| 1024 clustered | 11,022 / 14,565 / 19,890 | 87,081 | 6,779 / 12,833 / 19,628 | 2 | 38,395/128 | 40,247,737 |

Mean tick-start cadence 30.000 Hz for the first three layouts and 29.634 Hz for clustered 1024. Upstream encoded bytes 1,536,112/1,538,552/1,533,952/1,538,792 respectively. All four P99 work observations below 25 ms, but the budgeted cluster still missed deadlines and its unpaced repeat exceeded the P99 target. Dedicated 72-hour soak and network impairment acceptance remain open.

### 2026-11-28 — Latest-advertised hysteresis membership

The server no longer reconstructs a duplicate visibility set each snapshot. Latest advertised membership is borrowed from outstanding history or the confirmed state after the latest ACK. Two added integration tests for both eager and adaptive policies check entry/retention despite an old ACK, ACK movement, expiry, resync and cap eviction followed by freeing slots while the old ACK remains. Existing exact spatial and adaptive oracles remain unchanged in semantics.

Paired 300-tick unpaced `host_profile` runs, 128 players/10,000 entities, Linux x86_64 shared host, Rust 1.85.1; old `c98cb6f` / new / new / old for each policy. Whole-child process CPU and peak RSS measured across both layouts using `RUSAGE_CHILDREN`; wall-clock work and phase percentiles in µs.

| Policy/run | CPU ms | Peak RSS KiB | Distributed work P50/P95/P99 | Dense work P50/P95/P99 | Dense replication P50/P95/P99 |
|---|---:|---:|---:|---:|---:|
| Eager old A | 2,590.374 | 8,448 | 715 / 1,366 / 2,015 | 6,884 / 10,107 / 14,712 | 6,526 / 9,837 / 14,352 |
| Eager new A | 3,113.068 | 8,448 | 790 / 1,499 / 5,720 | 7,416 / 17,743 / 22,205 | 6,940 / 17,123 / 21,011 |
| Eager new B | 2,466.044 | 8,448 | 786 / 1,613 / 3,212 | 6,551 / 8,873 / 12,663 | 6,183 / 8,524 / 11,423 |
| Eager old B | 2,907.948 | 8,540 | 775 / 1,418 / 1,839 | 7,436 / 11,849 / 30,420 | 7,083 / 11,473 / 29,787 |
| 1024 old A | 3,755.330 | 10,252 | 762 / 1,558 / 3,831 | 9,939 / 16,858 / 26,696 | 9,518 / 16,453 / 21,990 |
| 1024 new A | 3,258.253 | 9,592 | 817 / 1,907 / 3,460 | 8,733 / 13,440 / 22,557 | 8,376 / 13,175 / 20,318 |
| 1024 new B | 3,211.891 | 9,568 | 751 / 1,115 / 1,494 | 8,973 / 12,583 / 22,688 | 8,597 / 11,860 / 21,286 |
| 1024 old B | 3,912.900 | 10,256 | 807 / 1,277 / 1,829 | 11,603 / 15,681 / 21,844 | 11,228 / 15,093 / 21,031 |

Every run matched the previous increment's exact aggregate totals and caps: distributed 2,418,275 downstream bytes/39,899 upserts/0 removes; eager dense 54,347,719 bytes/2,085,679 upserts/98,118 removes; budgeted dense 40,252,819 bytes/1,521,883 upserts/98,118 removes; 128 full frames, 1,536,000 upstream bytes and no backpressure in each layout. Eager results overlap with variable distributed tails; budgeted medians, RSS and CPU are lower here. No isolated allocation or actual wire measurements; no stable P99 or dedicated-host acceptance.

Fresh local Linux Rust 1.85.1/Node 24.22.3: 189 Rust and 184 strict Node tests passed with zero failures/skips; format, Clippy, all-target check, release build and 24 native/19 Node smoke commands passed.

Rebuilt candidate `paced_profile 300 eager` and two `300 1024` repetitions, 128/10,000, concurrent local consumer, no checkpoints. Wall-clock quantiles (µs) and encoded downstream bytes, not wire timings. All 128 clients observed views in each layout; no missing/stale views or ingress pressure. Shutdown may discard last unobserved samples.

| Policy/layout | Work P50/P95/P99 | Work max | Tick-start-to-view P50/P95/P99 | Overruns | Host skips | Applied/full | Downstream bytes |
|---|---:|---:|---:|---:|---:|---:|---:|
| Eager distributed | 901 / 2,258 / 5,843 | 13,390 | 1,548 / 3,333 / 9,665 | 0 | 0 | 38,272/128 | 2,410,339 |
| Eager dense | 6,588 / 9,829 / 18,165 | 24,337 | 5,224 / 14,917 / 23,414 | 0 | 0 | 38,284/128 | 54,126,091 |
| 1024 A distributed | 1,027 / 3,978 / 10,922 | 66,305 | 1,557 / 4,494 / 12,063 | 1 | 0 | 38,272/128 | 2,410,339 |
| 1024 A dense | 9,181 / 14,176 / 28,031 | 99,469 | 7,753 / 108,632 / 205,858 | 4 | 4,121 | 34,279/2,942 | 69,293,302 |
| 1024 B distributed | 891 / 5,105 / 20,081 | 42,268 | 1,445 / 5,236 / 18,554 | 1 | 0 | 38,272/128 | 2,410,339 |
| 1024 B dense | 10,672 / 13,304 / 28,721 | 40,690 | 6,841 / 13,938 / 30,936 | 3 | 0 | 38,395/131 | 40,275,008 |

The dense budgeted A run experienced substantial output pressure, independently counted as 4,121 skips and recovery keyframes with greater encoded traffic; B did not reproduce that pressure, but both dense budgeted P99 values exceed target. Mean tick-start Hz 30.000/30.000/29.715/29.265/29.871/29.666; upstream 1,533,952/1,534,352/1,533,952/1,374,232/1,533,952/1,538,832 bytes respectively. Do not infer cause from shared-host wall time; stable cadence and total/keyframe throughput remain open. Eager remains default.

Fresh `impairment_profile 128 10000 120` and `120 1024`: four original virtual runs (two policies/two layouts), 180 virtual ticks each. All 128 clients converge; periodic 5% loss/0–250 ms delay, duplicates/reordering: upstream 25,045 offered/1,254 lost, downstream 23,040 offered/1,152 lost; each 9,685 applied/12,299 stale, no missing baseline, resync, overflow or backpressure; applied virtual latency P50/P95/P99 0/66,667/133,333 µs. Not actual network latency or production impairment acceptance.

### 2026-11-28 — Preserve local confirmed state under pre-generation pressure

ADR-095 removes automatic resync only when reservation fails before snapshot construction; local FIFO previously queued frames are not discarded. Updated host tests verify exact old/queued baseline recovery, impossible skipped ACK rejection, fast-peer isolation, long pressure or explicit resync requiring full recovery, and mandatory-removal fallback. The pressure profiler classifies recovery frames, validates actual acknowledged base for deltas and applies every frame with the existing client view.

Paired `pressure_profile 120 eager` and `120 1024`, previous `374a361` versus candidate, Linux x86_64 shared host, Rust 1.85.1. 128 synthetic players/10,000 entities, 32 slow consumers (drain every six ticks), 96 fast consumers, 120 measured + one settle tick, unpaced. All eight layout runs have precisely 12,960 sent and applied, 2,528 pre-generation skips, 640 verified first recovery frames, all 128 views at tick 121. Work/replication quantiles are fixed histogram upper bounds in µs.

| Policy/layout | Full frames old/new | First recovery full→delta | Downstream bytes old/new | Work P50/P95/P99 old | Work P50/P95/P99 new |
|---|---:|---:|---:|---:|---:|
| Eager distributed | 1,376 / 128 | 640 → 640 | 1,102,470 / 835,470 | 800 / 1,400 / 1,700 | 800 / 1,200 / 1,500 |
| Eager clustered | 1,376 / 128 | 640 → 640 | 31,372,022 / 17,775,928 | 5,300 / 10,500 / 11,100 | 5,400 / 7,900 / 10,200 |
| 1024 distributed | 1,376 / 128 | 640 → 640 | 1,102,470 / 835,470 | 900 / 1,300 / 2,300 | 800 / 1,100 / 1,400 |
| 1024 clustered | 1,403 / 687 | 640 → 640 | 29,574,962 / 21,111,913 | 7,300 / 16,100 / 18,700 | 6,700 / 10,300 / 11,300 |

All 640 first recovery frames per candidate layout are deltas against the actual last applied/acknowledged view, zero recovery full; other mandatory adaptive keyframes remain. Dense encoded byte reductions 43.34% eager, 28.62% budgeted (distributed 24.22% both). Eager process CPU across both layouts 1,677.709→1,485.713 ms; peak child RSS 172,492→169,828 KiB; budgeted CPU 2,026.002→1,657.761 ms and peak RSS 173,940→174,028 KiB (`RUSAGE_CHILDREN`, includes reconstructed client histories). Dense replication P99 bound eager 10,000→9,800 µs, budgeted 16,400→10,500 µs. One paired measurement per mode, not a stable CPU/RSS/latency acceptance or network bandwidth claim. The synthetic pressure behavior is a deterministic local FIFO result, not transport delivery/loss proof.

Fresh local Linux Rust 1.85.1/Node 24.22.3: 191 Rust and 184 strict Node tests passed with zero failures/skips; format, Clippy, all-target check, release build and 24 native/19 Node smoke commands passed.

Rebuilt candidate `paced_profile 300 eager` and `300 1024`, same 128/10,000 and concurrent local consumer. Wall-clock quantiles in µs; no socket/renderer. All 128 clients observed a view in each run, zero host/ingress pressure, skips, missing or stale snapshots; shutdown may discard the last queued samples.

| Policy/layout | Work P50/P95/P99 | Work max | Tick-start-to-view P50/P95/P99 | Overruns | Applied/full | Downstream bytes |
|---|---:|---:|---:|---:|---:|---:|
| Eager distributed | 1,104 / 1,693 / 10,459 | 18,104 | 1,629 / 2,942 / 12,146 | 0 | 38,392/128 | 2,417,779 |
| Eager clustered | 6,001 / 8,812 / 25,094 | 36,439 | 5,049 / 17,222 / 38,971 | 2 | 38,366/128 | 54,085,832 |
| 1024 distributed | 1,163 / 2,056 / 14,557 | 22,465 | 1,611 / 2,684 / 16,245 | 0 | 38,400/128 | 2,418,275 |
| 1024 clustered | 11,198 / 13,991 / 19,332 | 38,873 | 7,006 / 14,868 / 25,330 | 1 | 38,397/128 | 40,249,777 |

Mean tick-start Hz 30.000/29.763/30.000/29.883; upstream encoded bytes 1,538,384/1,537,632/1,539,072/1,538,872. No concurrent pressure in these runs, so they cannot establish a real-time pressure improvement. Eager clustered P99 misses target, and both clustered layouts have deadline overruns. `impairment_profile 128 10000 120 1024` again converged all 128 clients in both layouts after 180 virtual ticks, upstream 25,045 offered/1,254 lost, downstream 23,040 offered/1,152 lost, zero missing baseline, overflow or pressure, virtual applied P99 133,333 µs. Actual network, dedicated-hardware and 72-hour soak gates remain open.

### 2026-11-28 — Optional aggregate encoded output budget

`host_profile 300 <eager|1024> <cap>` on Linux x86_64 shared host, Rust 1.85.1. Each original 128-player/10,000-entity layout uses immediate local drain, codec round-trip and independent reconstructed client views (consumer work excluded from tick timing). The same candidate with 2,167,424-byte cap is the no-deferral comparison. All 12 layout runs had 128/128 views, exact host versus encoded-size accounting and own state for every delivery, zero host backpressure. CPU/RSS below are whole child process across both layouts including views, not per-layout allocation. Work P50/P95/P99 in µs.

| Policy/cap | Distributed work | Dense work | Process CPU ms | Peak RSS KiB | Dense deferrals | Dense full frames | Dense downstream bytes | Dense peak tick/full bytes | Dense max gap/final age ticks |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Eager 2,167,424 | 1,291 / 6,586 / 8,784 | 8,115 / 23,111 / 29,277 | 7,813.943 | 172,148 | 0 | 128 | 54,347,719 | 1,643,136 / 1,643,136 | 1 / 0 |
| Eager 65,536 | 1,150 / 1,920 / 3,631 | 577 / 1,488 / 2,840 | 767.964 | 57,592 | 37,200 | 1,200 | 15,404,400 | 51,348 / 51,348 | 32 / 31 |
| Eager 262,144 | 777 / 1,219 / 1,874 | 6,371 / 8,479 / 9,943 | 4,465.789 | 171,768 | 671 | 128 | 53,529,926 | 256,740 / 256,740 | 7 / 0 |
| 1024 2,167,424 | 843 / 1,535 / 2,941 | 8,736 / 12,539 / 20,085 | 5,026.540 | 173,684 | 0 | 128 | 40,252,819 | 1,643,136 / 1,643,136 | 1 / 0 |
| 1024 65,536 | 834 / 1,719 / 2,378 | 4,209 / 5,248 / 7,807 | 2,315.702 | 163,316 | 23,740 | 128 | 16,320,119 | 64,185 / 64,185 | 26 / 2 |
| 1024 262,144 | 1,202 / 1,985 / 3,499 | 11,405 / 14,613 / 21,377 | 6,340.906 | 173,388 | 648 | 128 | 39,612,952 | 256,740 / 256,740 | 7 / 0 |

Distributed counts identical across all caps/policies: 0 deferrals, 128 full frames, 2,418,275 downstream encoded bytes, 35,986 peak tick and full bytes, one-tick max gap/zero final age. Dense 64 KiB eager sends only four full frames per tick; the 32-tick service gap causes natural baseline expiry. Adaptive allows more after bootstrapping because its conservative maximum is smaller and deltas are bounded; nevertheless 26-tick initial gap is substantial. 256 KiB caps initial clustered burst, with current last views for all clients and modest total bytes reduction. These are work/coverage tradeoffs, not equivalent output or stable performance improvements. A cap cannot by itself guarantee a freshness or latency target. No production network, separate keyframe rate, actual wire bandwidth or paced acceptance claimed.

Rebuilt reduced-cap repeats with final coverage and maximum service-gap assertions preserved all deterministic counts, peak bytes and gaps. Distributed/clustered work P99 µs: eager 65,536 = 3,431/1,846; eager 262,144 = 1,276/10,623; adaptive 65,536 = 11,815/22,335; adaptive 262,144 = 1,275/10,069. Shared-host tails vary; adaptive 65,536 max dense tick 52,928 µs in repeat. Fresh local Linux Rust 1.85.1/Node 24.22.3: 194 Rust and 184 strict Node tests passed with zero failures/skips, format, Clippy, all-target check, release build and 25 native/19 Node smoke commands passed.

### 2026-11-29 — Baseline-aware output reservation and real-time local telemetry

ADR-097 refines only the pre-generation ceiling, not replication semantics. Missing/expired ACK state requires at most a complete snapshot. A usable confirmed baseline bounds removals by its cardinality, and adaptive preserves a full fallback. The priced reservation remains conservative; actual successful enqueue is charged. New tests compare ceiling across states/policies and exact paced sums/peaks against a deterministic per-tick reference.

Rebuilt 300-tick immediate-drain `host_profile`: all eight layout runs at 64/256 KiB eager/adaptive had 128 views, zero queue pressure and exact codec accounting. Distributed totals unchanged (2,418,275 bytes, 128 full, no deferrals, peak 35,986, gap one, age zero). Dense 64 KiB eager old `20ded86` versus new: 37,200→30,095 deferrals, 1,200→128 full frames, 15,404,400→15,202,300 downstream bytes, peak tick/full 51,348→64,185, max gap 32→26, final age 31→5. New work P50/P95/P99 1,704/3,396/4,737 µs, more views delivered, not equivalent workload or a guaranteed speedup. Dense 256 KiB eager and both adaptive caps preserve previous exact event/byte totals, deferrals, peaks and gaps. New distributed/dense work P99 on 64 KiB eager 3,437/4,737, 256 KiB eager 1,326/11,965, 64 KiB adaptive 1,280/6,839, 256 KiB adaptive 1,381/27,749 µs. Shared host still misses dense P99 in one scenario.

Fresh local Linux Rust 1.85.1/Node 24.22.3: 197 Rust and 184 strict Node passed, zero failures/skips; format, Clippy, all-target check, release build, 26 native/19 Node smoke commands passed. The additional host regression asserts precisely five dense full bootstrap frames fit the 64 KiB cap versus four with the old global delta reserve.

Concurrent-consumer `paced_profile 300 <eager|1024> --output-budget <65536|262144>` with 128/10,000, no checkpoints, exact timing mode. Earlier ceiling measured with new telemetry before refinement, then rebuilt final candidate on shared Linux host. Wall-clock µs; no socket, no rendered presentation. Movement is offered in response to delivered snapshots, so the offered workload differs for deferred peers. All runs had 128/128 clients with a view, zero missing/stale and ingress pressure. Host enqueued bytes are distinct from consumer observed bytes, which can be lower at shutdown.

| Policy/cap/layout | Work P50/P95/P99 | Tick-to-view P50/P95/P99 | Overruns | Host skips | Sent/deferred | Full observed | Enqueued/observed bytes | Peak tick/full bytes | First/gap/final age ticks |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Old eager 64 KiB distributed | 814 / 1,178 / 1,813 | 1,339 / 2,109 / 4,358 | 1 | 0 | 38,400/0 | 128 | 2,418,275/2,410,339 | 35,986/35,986 | 1/1/1 |
| Old eager 64 KiB dense | 460 / 706 / 1,091 | 1,456 / 2,401 / 3,545 | 0 | 0 | 1,200/37,200 | 1,197 | 15,404,400/15,365,889 | 51,348/51,348 | 32/32/32 |
| Old 1024 64 KiB distributed | 1,144 / 1,422 / 2,511 | 1,339 / 2,169 / 4,463 | 0 | 0 | 38,400/0 | 128 | 2,418,275/2,410,339 | 35,986/35,986 | 1/1/1 |
| Old 1024 64 KiB dense | 3,863 / 5,461 / 7,697 | 3,278 / 9,813 / 11,934 | 0 | 0 | 15,258/23,142 | 128 | 16,241,335/16,218,636 | 64,185/64,185 | 26/25/2 |
| New eager 64 KiB distributed | 810 / 2,038 / 13,908 | 1,382 / 3,239 / 14,368 | 0 | 0 | 38,400/0 | 128 | 2,418,275/2,410,339 | 35,986/35,986 | 1/1/1 |
| New eager 64 KiB dense | 2,542 / 4,310 / 17,728 | 3,192 / 8,751 / 31,046 | 1 | 0 | 11,420/26,980 | 128 | 15,157,440/15,130,708 | 64,185/64,185 | 26/25/4 |
| New eager 256 KiB distributed | 859 / 7,102 / 17,884 | 1,446 / 7,740 / 20,756 | 3 | 0 | 38,400/0 | 128 | 2,418,275/2,417,965 | 35,986/35,986 | 1/1/1 |
| New eager 256 KiB dense | 6,336 / 15,323 / 29,288 | 5,864 / 29,741 / 62,305 | 4 | 108 | 37,644/648 | 128 | 52,391,577/52,325,162 | 256,740/256,740 | 7/6/1 |
| New 1024 64 KiB distributed | 945 / 2,435 / 6,593 | 1,467 / 3,107 / 8,422 | 0 | 0 | 38,400/0 | 128 | 2,418,275/2,410,339 | 35,986/35,986 | 1/1/1 |
| New 1024 64 KiB dense | 4,509 / 6,008 / 15,223 | 3,653 / 9,103 / 15,266 | 1 | 0 | 15,258/23,142 | 128 | 16,241,335/16,225,152 | 64,185/64,185 | 26/25/2 |
| New 1024 256 KiB distributed | 848 / 2,387 / 4,177 | 1,372 / 3,122 / 5,984 | 0 | 0 | 38,400/0 | 128 | 2,418,275/2,410,339 | 35,986/35,986 | 1/1/1 |
| New 1024 256 KiB dense | 8,426 / 11,010 / 15,507 | 5,541 / 12,059 / 21,303 | 0 | 0 | 37,752/648 | 128 | 39,578,512/39,578,512 | 256,740/256,740 | 7/6/0 |

Final whole-process child CPU ms/RSS KiB across both layouts: eager 64 = 3,136.888/169,912; eager 256 = 7,277.383/174,264; 1024 64 = 3,710.423/172,144; 1024 256 = 5,708.972/176,024. All final caps held. The old eager dense 64 run enqueued only keyframes, the new sends 11,420 frames including 128 complete frames, without increasing total bytes. Bootstrapping/gaps improve but small cap substantially defers views; dense 256 KiB eager P99 still above 25 ms, peak work 97,924 µs, 108 actual queue skips. Dense adaptive 256 KiB P99 15.507 ms in this run, max 29.132 ms, all peers observed final tick. Shared-host timing and different offered workload preclude a universal speedup claim or stable production capacity acceptance. Separate keyframe rate, network and soak remain open.

### 2026-11-29 — Independent 30 Hz synthetic input load

ADR-098 adds opt-in `--fixed-input`: 300 planned wall-clock slots × 128 peers (38,400), initial sequence prequeued, then newest due slot once per poll. It is independent of snapshot receipt. Missed slots are counted/coalesced, not replayed. Host counts actual player command acceptance and latest pending movement consumption; accepts can exceed applied because multiple valid inputs supersede each other before a step. Dynamic ownership input counts are separate and not included. The delivery-linked default remains for historical comparison.

Rebuilt final `paced_profile 300 <eager|1024> --output-budget <cap> --fixed-input` on Linux x86_64 shared host, Rust 1.85.1, 128 players/10,000 entities, concurrent local consumer, no checkpoints. All eight runs: 128 clients with views, no missing/stale frames, no ingress pressure or movement submission failures. Work and local tick-start-to-applied-view quantiles µs, not actual network latency. Whole-process CPU/RSS measured per process across two layouts. All reported byte caps held.

| Policy/cap/layout | Input attempted/submitted | Host accepted/applied | Coalesced/unreached | Observed applied seq min/max | Work P50/P95/P99 µs | View P50/P95/P99 µs | Overruns/queue skips |
|---|---:|---:|---:|---:|---:|---:|---:|
| 1024 64 KiB distributed | 38,400/38,400 | 38,272/36,409 | 0/0 | 298/299 | 843 / 1,338 / 5,654 | 1,355 / 2,008 / 5,846 | 0/0 |
| 1024 64 KiB clustered | 38,400/38,400 | 38,272/35,824 | 0/0 | 297/299 | 3,747 / 4,661 / 7,809 | 3,065 / 6,730 / 14,372 | 0/0 |
| 1024 256 KiB distributed | 38,144/38,144 | 38,144/35,946 | 256/0 | 300/300 | 893 / 3,452 / 9,952 | 1,472 / 4,030 / 10,621 | 1/0 |
| 1024 256 KiB clustered | 38,272/38,272 | 38,272/36,024 | 128/0 | 300/300 | 9,264 / 13,360 / 21,734 | 6,145 / 12,278 / 21,031 | 2/0 |
| 1024 max cap distributed | 38,272/38,272 | 38,272/36,994 | 0/128 | 298/298 | 917 / 1,871 / 5,210 | 1,425 / 2,521 / 6,258 | 0/0 |
| 1024 max cap clustered | 38,272/38,272 | 38,144/35,349 | 128/0 | 298/299 | 9,951 / 11,340 / 19,583 | 6,331 / 11,497 / 23,977 | 0/9 |
| Eager 64 KiB distributed | 38,400/38,400 | 38,272/37,636 | 0/0 | 298/298 | 861 / 1,617 / 4,910 | 1,368 / 2,299 / 6,503 | 0/0 |
| Eager 64 KiB clustered | 38,400/38,400 | 38,272/34,928 | 0/0 | 294/299 | 2,534 / 3,652 / 6,125 | 2,483 / 6,523 / 8,126 | 0/0 |

| Policy/cap/layout | Sent/deferred | Received/full | Enqueued/observed bytes | Peak tick/full bytes | First/gap/final age ticks |
|---|---:|---:|---:|---:|---:|
| 1024 64 KiB distributed | 38,400/0 | 38,317/128 | 2,368,500/2,363,354 | 35,986/35,986 | 1/1/1 |
| 1024 64 KiB clustered | 14,654/23,746 | 14,654/128 | 16,311,725/16,311,725 | 64,185/64,185 | 26/25/2 |
| 1024 256 KiB distributed | 38,400/0 | 38,272/128 | 2,356,925/2,352,189 | 35,986/35,986 | 1/1/1 |
| 1024 256 KiB clustered | 37,752/648 | 37,752/128 | 38,051,333/38,051,333 | 256,740/256,740 | 7/6/0 |
| 1024 max cap distributed | 38,400/0 | 38,272/128 | 2,383,125/2,375,189 | 35,986/35,986 | 1/1/1 |
| 1024 max cap clustered | 38,391/0 | 38,388/232 | 39,656,845/39,653,819 | 1,643,136/1,643,136 | 1/2/1 |
| Eager 64 KiB distributed | 38,400/0 | 38,272/128 | 2,399,175/2,391,239 | 35,986/35,986 | 1/1/1 |
| Eager 64 KiB clustered | 8,589/29,811 | 8,576/128 | 15,175,253/15,152,644 | 64,185/64,185 | 26/25/5 |

Whole-process CPU ms/peak RSS KiB: adaptive 64 3,109.656/165,872; adaptive 256 6,154.245/173,688; adaptive max 6,717.295/175,548; eager 64 18,562.793/175,548. This is single shared-host observation, not a CPU/RSS speedup claim. All clustered adaptive variants offered 38,272–38,400 movements even though output service differed greatly; actual applied counts 35,349–36,024. All observed work P99 values below 25 ms this run, but adaptive 256 clustered had two deadlines missed; peak work 35.687 ms. Max-cap dense nine pressure skips and 232 full frames. Repeated earlier shared-host measurements remain variable, so no stable capacity/soak or network acceptance. New fixed scheduler must not be interpreted as exact per-host-tick delivery; elapsed scheduling can cross host step boundaries. Total/keyframe bytes exclude real wire overhead.

Fresh Linux Rust 1.85.1/Node 24.22.3 verification after freeing reproducible older target output directories: 200 Rust and 184 strict Node tests passed, zero failures/skips; format, Clippy, all-target check, release build and 27 native/19 Node smoke commands passed. No source or prior GitHub changes removed.

### Independent complete-frame cap (2026-11-29, local Linux x86_64)

Fresh release-profile observations on the shared development host, 128 original synthetic players, 10,000 entities, 300 ticks per layout, aggregate cap 262,144 bytes. `host_profile -- 300 <eager|1024> 262144 <keyframe cap>` with immediate consumption, ACK and delivery-linked movement. The 1,643,136-byte cap is non-limiting relative to the aggregate cap. CPU and peak RSS from child `getrusage` cover both layouts, including external-to-tick encoding and application. Tick metrics exclude that work.

| Policy / cap bytes | Distributed P50/P95/P99 ms | Clustered P50/P95/P99 ms | Clustered total/full peak bytes | Clustered aggregate/full deferrals | Max service gap ticks | CPU ms / RSS KiB |
|---|---:|---:|---:|---:|---:|---:|
| Eager / 1,643,136 | 0.834/3.776/5.311 | 6.058/8.088/12.612 | 256740/256740 | 671/0 | 7 | 4725.926/171760 |
| Eager / 64,185 | 0.674/0.902/1.212 | 5.878/7.472/8.866 | 219615/64185 | 0/1575 | 26 | 3823.021/171628 |
| Eager / 128,370 | 0.867/3.150/5.241 | 9.061/14.124/17.898 | 246135/128370 | 14/756 | 13 | 6359.273/171332 |
| Adaptive / 1,643,136 | 0.890/2.883/3.645 | 14.559/35.462/43.094 | 256740/256740 | 648/0 | 7 | 10354.030/173420 |
| Adaptive / 64,185 | 0.832/1.629/5.488 | 9.349/11.928/25.175 | 183017/64185 | 0/1575 | 26 | 5298.612/173512 |
| Adaptive / 128,370 | 2.618/7.163/16.874 | 16.092/41.620/55.931 | 237416/128370 | 0/756 | 13 | 12249.538/173152 |

All six samples: all 128 views at tick 300, 128 full frames per layout, zero queue pressure. Distributed downstream 2,418,275 bytes in every sample and full peak 35,986, no deferrals. Dense downstream eager 53,529,926/52,415,744/53,402,563 and adaptive 39,612,952/38,709,844/39,513,439 bytes in table order. Both byte caps held independently. The cap changes delivery-linked offered movement, and host scheduling varies; do not infer a speedup.

Paced `paced_profile -- 300 1024 --output-budget 262144 --keyframe-budget <cap> --fixed-input` (one concurrent local consumer):

| Cap / layout | Tick work P50/P95/P99 ms | Tick-start to applied view P50/P95/P99 ms | Overruns | Sent/full deferrals | Enqueued bytes | Peak total/full bytes | First/gap/final age ticks |
|---|---:|---:|---:|---:|---:|---:|---:|
| 64,185 distributed | 0.951/3.876/13.704 | 1.445/4.009/18.931 | 1 | 38400/0 | 2359800 | 35986/35986 | 1/1/1 |
| 64,185 clustered | 11.795/23.883/32.231 | 7.253/18.954/26.416 | 3 | 36807/1593 | 37856999 | 178176/64185 | 26/2/0 |
| 128,370 distributed | 1.416/3.416/6.972 | 1.859/3.968/9.314 | 0 | 38400/0 | 2358450 | 35986/35986 | 1/1/1 |
| 128,370 clustered | 8.649/20.930/31.941 | 6.709/22.694/38.683 | 2 | 37644/756 | 38703197 | 236620/128370 | 13/1/1 |

Dense offered/accepted/applied movements 38,144/38,144/36,736 and 38,144/38,144/36,699; 256 missed slots coalesced in each dense run. All 128 clients observed a view; 133/136 observed dense full frames, zero missing/stale baseline, queue pressure or aggregate deferrals. CPU ms/peak RSS KiB for both layouts 7698.055/173248 and 7858.931/174420. Enqueued/observed differences at shutdown: 128/0 and 12/9 frames (distributed/clustered). Both dense paced runs miss P99 <25 ms, and the smaller cap delays first views to tick 26 instead of 13. The cap constrains encoded local payload, not actual wire throughput or latency. Dedicated hardware, controlled repetitions, real transport and soak remain unverified.

Fresh local verification: 205 Rust and 184 strict Node tests passed, zero failures/skips; format, Clippy, all-target check, release build and 29 native/19 Node smoke commands passed.

### Confirmed-only adaptive staging (2026-11-29, local Linux x86_64)

The adaptive scheduler now counts mandatory changes while retaining confirmed membership, and avoids keyed baseline lookups for optional candidates only when no unconfirmed newer snapshot exists. One new oracle test covers 48 deterministic states and seven spare budgets each; the full-capacity equal-priority test now checks the special path as well. The general path for unconfirmed state is unchanged. Paired `host_profile 300 1024 262144 128370` (128 players/10,000 entities, immediate local ACKs, original synthetic inputs) on the same shared host, old `23b8f20` / candidate / candidate / old order. Independent whole-process CPU and peak RSS include both layouts and consumer encoding/apply outside the tick.

| Build | Distributed work P50/P95/P99 ms | Clustered work P50/P95/P99 ms | Clustered replication P50/P95/P99 ms | CPU ms / RSS KiB |
|---|---:|---:|---:|---:|
| Old 1 | 0.845/2.007/2.851 | 9.185/12.610/14.380 | 8.798/11.749/13.772 | 5395.374/173064 |
| Candidate 1 | 0.908/2.078/3.143 | 12.506/17.639/19.286 | 11.951/16.550/18.130 | 7219.405/173188 |
| Candidate 2 | 0.777/1.214/2.375 | 8.394/12.223/15.644 | 8.054/11.730/15.319 | 5001.026/173144 |
| Old 2 | 1.343/2.540/3.052 | 12.860/19.491/22.707 | 12.196/18.635/22.270 | 7556.948/173128 |

All four repetitions have identical frame/event counts and encoded totals: distributed 39,899 upserts, no removals, 2,418,275 downstream bytes; clustered 1,494,091 upserts, 96,042 removals, 39,513,439 downstream bytes, peak aggregate 237,416 and keyframe 128,370 bytes, 756 keyframe deferrals. Each layout has 128 initial full frames, 128 current views at tick 300, zero queue pressure; clustered maximum service gap 13 ticks. These repetitions do not isolate a consistent wall-clock speedup; the optimization removes specific redundant operations and is verified for exact selection/byte parity.

Paired paced original fixture `paced_profile 300 1024 --output-budget 262144 --keyframe-budget 128370 --fixed-input`:

| Build/layout | Work P50/P95/P99 ms | Tick start to applied view P50/P95/P99 ms | Overruns | Accepted/applied movement | Enqueued bytes | Peak total/full bytes |
|---|---:|---:|---:|---:|---:|---:|
| Old distributed | 0.989/2.228/3.765 | 1.510/2.916/4.952 | 0 | 38272/36651 | 2374550 | 35986/35986 |
| Candidate distributed | 0.985/2.105/6.238 | 1.493/2.985/8.464 | 0 | 38272/36607 | 2373450 | 35986/35986 |
| Old clustered | 11.024/15.020/26.225 | 6.933/14.544/24.878 | 1 | 38272/37946 | 39534152 | 236745/128370 |
| Candidate clustered | 9.441/10.774/13.426 | 5.968/11.954/21.433 | 1 | 38400/33101 | 36548594 | 244599/128370 |

Whole-process CPU ms/peak RSS KiB old 6875.368/174964, candidate 6403.730/173904. Both caps held; all 128 observed views, no missed baseline, stale frames or host queue pressure. Dense old/candidate sent 37,632/37,643, observed 37,632/37,634, full frames 143/138, keyframe deferrals 768/757, first coverage tick 13/13, maximum subsequent gap 2/2, final age 0/1 ticks. The candidate's dense P99 is below 25 ms in this sample, but applied input counts differ and one deadline was missed. This is not proof of a durable capacity improvement. Real network latency/throughput, dedicated-hardware deadline stability and soak remain open.

Fresh full-capacity virtual impairment and prediction profiles (`impairment_profile 128 10000 120 1024`, `prediction_profile 128 10000 1024`) retain convergence at 128/128 in both layouts, including predicted and displayed own state. Both profiles: 23,040 downstream frames offered, 1,152 lost (5%), 9,685 applied, no missing baseline or link overflow, virtual applied snapshot P99 age 133.333 ms, latest-view P99 age 133.334 ms, deterministic scheduled delay 0–250 ms. Prediction has 4,029 blended corrections, zero snapped corrections. These are virtual fixture observations, not network RTT or real rendering measurements.

Fresh local Linux Rust 1.85.1/Node 24.22.3 verification: 206 Rust, 184 strict Node tests, zero failed/skipped; format, Clippy, all-target check, release build, 29 native and 19 Node smoke commands passed.

### Cyclic near-start soak and 300-tick window evidence (2026-11-29, local Linux x86_64)

Run `cargo run --locked --release -p flare-server --example paced_profile -- 1800 1024 --output-budget 262144 --keyframe-budget 128370 --fixed-input --oscillating --phases`. Original 128-player/10,000-entity layouts, 1,800 real-clock ticks each, sequential, one consumer, no sockets. Reverse movement every 30 offered sequence slots; record observed displacement and view cardinality so the dense workload cannot be inferred merely from initial placement. The phase histogram rounds up to 100 µs buckets; per-window strict target decisions use exact threshold counts, not rounded buckets. Each complete window has 300 ticks, about ten seconds at 30 Hz.

| Layout | Elapsed ms | Tick work P50/P95/P99 upper bound ms | Max work ms | Work >=25 ms / overruns | Complete windows failing P99 | First/last/worst window P99 upper bound ms |
|---|---:|---:|---:|---:|---:|---:|
| Distributed | 59967 | 0.9/1.2/2.4 | 16.497 | 0/0 | 0/6 | 4.4/1.8/4.4 |
| Clustered | 59973 | 7.6/9.3/13.2 | 26.484 | 1/0 | 0/6 | 12.1/13.4/13.5 |

Worst dense window ticks 1201–1500, worst work tick 141 (26.179 ms replication within 26.484 ms work). No deadlines missed; all 12 complete windows meet strict P99 <25 ms in this sample. Start lateness P99 upper bounds 0.5/0.3 ms, replication P99 upper bounds 0.5/11.9 ms.

| Layout | Offered/accepted/applied movement | Applied views / enqueued snapshots | Enqueued encoded payload bytes | Peak total/full bytes | Peak/final own displacement (fixture units) | Average/max observed entities per view |
|---|---:|---:|---:|---:|---:|---:|
| Distributed | 230272/230272/219814 | 230272/230400 | 14048200 | 35986/35986 | 6.006/2.603 | 9.766/10 |
| Clustered | 230400/230272/225898 | 229594/229600 | 226580358 | 236779/128370 | 7.000/1.400 | 512.000 (rounded)/512 |

All 128 peers observed a view in each run; first coverage tick 1/13, max subsequent gap 1/2 ticks, final observed age 1/1 tick. No missing baseline, stale snapshots, ingress/egress pressure or aggregate budget deferrals. Dense full frames 148, keyframe deferrals 800; distributed 128/0. Observed downstream bytes 14,040,264/226,574,304; upstream 9,210,880/9,203,088. Enqueued payload rates about 234,266/3,778,039 bytes/s (not wire rates); unobserved frames at shutdown 128/6. Phase summary retains no per-frame latency samples; use the shorter exact and separate virtual impairment profiles for those metrics.

Whole process including local consumer: direct child `getrusage` CPU 31,428.773 ms, peak RSS 175,908 KiB. External same-process `/proc/<child-pid>/status` VmRSS samples at 5-second intervals (24 samples, both layouts; not part of tick path): distributed 5–55 s 6,284 KiB each; 60 s transition 5,828; clustered 65–115 s 171,944, 171,992, 173,120, 172,660, 174,796, then 175,724 KiB for six consecutive samples; 120 s 174,960 at shutdown. Short plateau is not proof against leaks; sparse/dense reconstructed view histories differ substantially. Actual deployment hardware, repeated longer runs, real transport, 72-hour memory/delivery soak and Windows CI remain unverified. Do not promote capacity to verified on this one shared-host two-minute observation.

Fresh local verification: 208 Rust and 184 strict Node tests passed, zero failed/skipped; formatting, Clippy, all-target check, release build, 30 native and 19 Node smoke commands passed.

### Bounded offline checkpoint catalog (2026-11-29, local Linux x86_64)

`cargo run --locked --release -p flare-server --example recovery_profile -- 120` exclusively creates a new local temporary fixture directory and original world of 10,000 static entities. Publishes 120 maximum-size 330,032-byte checkpoints (39,603,840 bytes), then creates one incomplete pending sibling at tick 121. Each revision is independently validated in numeric order; newest selection and restore compare the exact encoded bytes and entity state, and the pending sibling is preserved until cleanup of the owned fixture.

| Repeat | Write and sync all revisions ms | Inspect catalog ms | Select latest and restore ms |
|---|---:|---:|---:|
| 1 | 736.491 | 377.786 | 5.883 |
| 2 | 870.483 | 411.459 | 6.154 |

Both runs restored tick 120, 10,000 entities, all 120 statuses valid, pending count 1, ignored count 0. Second direct-executable run (separate process from build) elapsed 1,303.681 ms, child CPU 1,307.040 ms, peak RSS 8,448 KiB. The catalog validates one bounded body at a time; timings are offline shared-host filesystem observations, not tick-loop, database, actual power-loss or production recovery guarantees. Per-run persistence and 256-entry scanning bounds are not a disk-retention policy.

Fresh local Linux Rust 1.85.1/Node 24.22.3 verification: 213 Rust, 184 strict Node tests, zero failed/skipped; format, Clippy, all-target check, release build, 31 native and 19 Node smoke commands passed.

### Exact saved-revision comparison (2026-11-29, local Linux x86_64)

The existing `checkpoint_profile` now validates two maximum-size captures (330,032 bytes each) and compares completely disjoint ID sets from two original 10,000-entity snapshots. Exact sorted 10,000 removals + 10,000 additions, no modifications/unchanged. Each repeat has 100 samples; the encode/copy/restore stage uses the mixed original full world, then the two-file decode and in-memory comparison are independently timed. No file I/O is included in these phases.

| Repeat | Capture P50/P95/P99 ms | Restore P50/P95/P99 ms | Decode pair P50/P95/P99 ms | Comparison P50/P95/P99 ms | Whole process CPU ms / peak RSS KiB |
|---|---:|---:|---:|---:|---:|
| 1 | 2.810/3.793/6.793 | 3.914/4.808/9.270 | 4.280/6.412/15.645 | 0.795/2.923/10.401 | 1375.016/8448 |
| 2 | 2.718/3.233/3.451 | 3.702/4.638/6.330 | 4.363/5.867/7.137 | 0.782/1.930/4.277 | 1258.620/8448 |

`recovery_profile 120` repeats using the shared decode-only validation path: write+sync 642.203/568.843 ms, inspect 291.466/285.975 ms, latest select+restore 6.011/5.978 ms; all 120 maximum-size files validated, 39,603,840 published bytes, pending count 1, exact restored tick 120 and 10,000 entities. Child CPU 950.142/870.763 ms, peak RSS 8,448 KiB in each independent process. These are shared-host observations, not a controlled filesystem speedup comparison or production recovery guarantee. No inference about 30 Hz in-tick correction (none is implemented), authentication, power-loss or database performance.

Fresh local Linux verification: 217 Rust and 184 strict Node tests, zero failed/skipped; format, Clippy, all-target check, release build, 31 native and 19 Node smoke commands passed.

### Selected offline spatial correction (2026-11-29, local Linux x86_64)

The existing release `checkpoint_profile` includes a maximum-size selection (128) in an original world of 10,000 total entities, including one local synthetic player; 9,999 non-player saved records. One authorized local session moves 129 dynamic entities through the existing validated movement path, then the offline candidate corrects 128 while preserving the additional moved entity and all other records. Each sample independently prepares the candidate/receipt, encodes and fully revalidates the result, and verifies exact current-to-candidate diff. Two 100-sample repetitions, no file I/O in either measured phase.

| Repeat | Preparation P50/P95/P99 ms | Encode + validate P50/P95/P99 ms | Whole profile CPU ms / peak RSS KiB |
|---|---:|---:|---:|
| 1 | 0.021/0.039/1.773 | 3.987/4.487/13.747 | 1642.980/8448 |
| 2 | 0.021/0.025/0.052 | 4.026/4.979/6.166 | 1711.115/8448 |

Both runs produce exactly 128 modified, 9,871 unchanged records, no additions/removals, unchanged current tick/high-water and sorted bounded receipts. Full 10,000 saved-entity capacity is additionally tested directly. Whole profile includes the earlier 100 full checkpoint capture/restore and 100 disjoint comparison samples, not correction-only CPU/RSS. Separate actual-run disjoint comparison P99 1.605/1.228 ms, decode-pair P99 6.868/5.020 ms. These measurements are offline and do not establish live-tick correction cost, durable audit or transactional database performance. Fresh Linux verification: 221 Rust, 184 strict Node, 31 native and 19 Node smoke commands, formatting, Clippy, all-target check and release build passed, zero failures/skips.

### Maximum-size correction evidence verification (2026-11-29, local Linux x86_64)

`cargo run --locked --release -p flare-server --example correction_bundle_profile -- 100` creates two original 10,000-record captures with 128 selected moved dynamic entities (ordinary validated movement; temporary synthetic session removed before current capture). Replaces one unselected object to admit the session, then preserves current membership and allocation marker across the correction. Each sample creates the bundle from copied exact source bytes, encodes its canonical envelope (991,144 bytes), then independently replays and verifies the entire candidate, followed by exact equality/diff checks. No file I/O in measured phases.

| Repeat | Preparation P50/P95/P99 ms | Encode P50/P95/P99 ms | Replay verification P50/P95/P99 ms | Process CPU ms / peak RSS KiB |
|---|---:|---:|---:|---:|
| 1 | 4.336/5.357/6.873 | 2.257/2.947/3.749 | 6.717/8.167/9.976 | 1712.278/8488 |
| 2 | 4.332/6.256/6.636 | 2.214/3.017/6.704 | 6.835/8.120/9.574 | 1760.038/8468 |

Both runs (100 samples each) preserve exact source bytes and canonical reencoding; exactly 128 modified, 9,872 unchanged, no additions/removals relative to current. Process CPU/RSS includes fixture creation and post-timing checks. Offline read/verify/extract file path separately tested, including pending/collision and damaged envelope; these are not live tick, actual durability/power-loss or database measurements. Fresh Linux verification: 225 Rust, 184 strict Node, 32 native/19 Node smoke commands, formatting, Clippy, all-target check and release passed, zero failures/skips.

### Maximum-size ordered correction history (2026-11-29, local Linux x86_64)

`cargo run --locked --release -p flare-server --example correction_history_profile -- 10` builds one 16-entry local correction history for each process, each bundle with three 10,000-record captures and 128 selected dynamic entities. Two historical positions from ordinary validated movement alternate across the offline corrections (no added simulation ticks); every next current exactly matches the previous candidate. Full envelope 15,858,380 bytes. Each sample encodes, fully replays/validates all entries, and independently checks exact canonical bytes, root/tip and current-to-tip diff. No filesystem I/O in measured phases.

| Repeat | Build chain ms | Encode P50/P95/P99 ms | Full replay P50/P95/P99 ms | Process CPU ms / peak RSS KiB |
|---|---:|---:|---:|---:|
| 1 | 156.716 | 2.373/11.808/11.808 | 175.434/222.180/222.180 | 2300.133/70736 |
| 2 | 160.848 | 2.869/10.961/10.961 | 200.192/234.905/234.905 | 2502.006/70740 |

Each repeat has 10 samples; nearest-rank P95/P99 are the maximum observation at this sample count. All 16 ordinals preserve current simulation tick 2 and 128 corrections per entry. Tip versus root exactly 128 modified and 9,872 unchanged records, no additions/removals. Whole-process CPU/RSS covers construction and post-timing checks; memory includes retained history and during replay both original and decoded copies. This offline profile neither measures live tick cost nor validates database durability, authenticated history or deployment. Fresh Linux verification: 229 Rust, 184 strict Node, 33 native/19 Node smoke commands, formatting, Clippy, all-target check and release passed, zero failures/skips.

### Repeated cold local authority handover (2026-11-29, Linux x86_64)

`cargo run --locked --release -p flare-server --example authority_profile -- 20`, then repeat the same release executable directly twice (third run with Linux child process resource counters). Each layout creates 128 synthetic clients and 9,872 original static objects in one dimension, distributed across a grid or clustered at the same position. Twenty consecutive local source/target transitions alternate instance labels, close prior endpoints, retain exact non-player records, restore a fresh host, re-admit 128 clients and send/validate 128 baseline-free views. Separate wall times include source shutdown and capture (`prepare`), checkpoint decode and fresh host (`commit`), local endpoint creation (`readmit`), and the first simulation/replication tick. Checks and client view application are outside timings. Each sample is unpaced; no socket I/O, renderer or persistence. With 20 samples nearest-rank P99 equals max.

| Repeat / layout | Prepare P50/P95/P99 ms | Commit P50/P95/P99 ms | Readmit P50/P95/P99 ms | First tick P50/P95/P99 ms |
|---|---:|---:|---:|---:|
| 1 distributed | 2.313/3.630/4.113 | 2.738/4.063/6.106 | 0.126/0.216/0.292 | 1.611/3.154/5.171 |
| 1 clustered | 2.468/3.659/3.732 | 2.841/6.167/14.601 | 0.128/0.731/1.705 | 16.566/19.629/27.139 |
| 2 distributed | 2.387/2.938/3.114 | 2.920/3.245/3.506 | 0.126/0.191/0.228 | 1.663/1.982/2.148 |
| 2 clustered | 2.468/3.149/3.178 | 2.920/3.601/4.697 | 0.130/0.227/0.355 | 15.594/19.157/20.478 |
| 3 distributed | 2.328/3.403/4.122 | 2.805/4.019/7.471 | 0.126/0.160/0.333 | 1.640/2.041/2.142 |
| 3 clustered | 2.428/2.680/4.297 | 2.856/3.122/3.216 | 0.129/0.204/0.231 | 16.346/19.349/25.983 |

Every layout/repeat retained 9,872 objects, closed all old endpoints and verified all 2,560 full frames, ending at epoch 21. Exact encoded payload size estimates total 6,921,720/32,862,720 bytes (distributed/clustered) per repeat, not actual wire bandwidth. Third run whole-process peak RSS 8,684 KiB and CPU 743.155 ms, including both layouts, setup and assertions (`getrusage(RUSAGE_CHILDREN)`). Clustered first-tick P99 exceeds 25 ms in repeats 1 and 3, so stable target not accepted even for this local workload. Separate integration tests exercise dynamic generation fencing and abort. This is not multi-process handover latency, network reconnect, crash durability or proof of global authority.

### Explicit parked handover file recovery (2026-11-29, Linux x86_64)

`cargo run --locked --release -p flare-server --example authority_recovery_profile -- 10`, then two direct repetitions. Each run parks and recovers ten consecutive maximum-size original 10,000-non-player captures, dropping closed local owner and creating fresh scoped owner after exclusive local claim; commit explicitly restores fresh default host. `park` measures bounded revalidation, record publication/flush/link; `recover_claim` includes bounded file read/native decode, pin check and claim publication; `activate` includes native checkpoint restore. Prepare and independent initial pin capture plus post-phase equality/file checks are outside measured phases. With ten samples nearest-rank P95/P99 equal max.

| Repeat | Park P50/P95/P99 ms | Recover+claim P50/P95/P99 ms | Activate P50/P95/P99 ms |
|---|---:|---:|---:|
| 1 | 4.456/5.002/5.002 | 2.368/2.857/2.857 | 3.070/3.496/3.496 |
| 2 | 4.365/5.057/5.057 | 2.082/3.137/3.137 | 3.077/3.649/3.649 |
| 3 | 5.127/5.816/5.816 | 2.300/3.145/3.145 | 3.494/4.574/4.574 |

All three runs preserved all original 10,000 records and ten immutable 330,092-byte files (3,300,920 record bytes) plus ten claim files, ending epoch 11. Third run child-process peak RSS 8,448 KiB, CPU 189.602 ms (`getrusage(RUSAGE_CHILDREN)`, CPU delta from before to after child), including setup and assertions. These are offline local shared-host filesystem timings; no actual server outage, power-loss, multi-host lease, live tick, network or production disk throughput evidence.

### Full bounded local FAR decision registry (2026-11-29, Linux x86_64)

`cargo run --locked --release -p flare-server --example authority_registry_profile -- 128`, then repeat the release executable directly. Each run initializes one original empty-world genesis, appends 127 consecutive local decision metadata records with native validation of the corresponding original empty FAH and synthetic opaque nonzero evidence pointers, then measures 20 full-chain reopens. Append includes bounded head scan, validation and flushed no-replace file publication (varying chain length); inspect includes all 128 records. Exact real signature/digest on a 10,000-record FAH is separately tested; these timings are not cryptographic or full-world transfer latency.

| Repeat | Append P50/P95/P99 ms | Full-chain inspect P50/P95/P99 ms |
|---|---:|---:|
| 1 | 0.155/0.494/1.244 | 0.438/0.539/0.591 |
| 2 | 0.292/0.778/3.769 | 0.433/0.898/1.206 |

Both runs retain 128 immutable 104-byte records (13,312 content bytes), no rollover or activation, final instance 2/epoch 128. P99 inspect equals max at 20 samples. Shared local filesystem metadata timing only, no global lease, production database durability, network, tick or actual migration performance.

### Sampled local registered runtime (2026-11-29, Linux x86_64)

`cargo run --locked --release -p flare-server --example registered_runtime_profile -- 120`, repeated directly. Original 128 players and 10,000 total entities per layout, unpaced default local authority, sequenced alternating movement, client view application and immediate ACK outside tick timing. Registry contains one genesis; explicit refresh every eight ticks outside timed tick. Nearest-rank percentiles, 120 tick and 15 refresh samples per layout (refresh P99 equals max). Measurements on the shared execution host:

| Repeat/layout | Tick P50/P95/P99 ms | Refresh P50/P95/P99 ms |
|---|---:|---:|
| 1 distributed | 1.997/2.910/3.994 | 0.028/0.043/0.043 |
| 1 clustered | 17.619/26.829/34.770 | 0.056/0.205/0.205 |
| 2 distributed | 2.073/3.153/4.344 | 0.031/0.238/0.238 |
| 2 clustered | 16.611/22.993/31.620 | 0.056/0.270/0.270 |

Every repeat verified 15,360 frames per layout; estimated encoded payload 2,004,070 distributed and 66,424,832 clustered bytes, not actual bandwidth. Dense P99 misses 25 ms in both repeats. No transport, latency impairment, real-time pacing, process memory or comparison against a matched ungated control was measured; this does not establish gate overhead or distributed authority performance.

### Exact dense-cell refinement (2026-11-29, Linux x86_64)

Same unpaced `registered_runtime_profile -- 120`, extended *before measuring baseline* with `clustered_spread`: 9,872 objects on a distinct 0.1-unit grid within a 10-unit square, 128 players at origin with alternating sequenced movement. `clustered` retains coincident objects at origin. Baseline is the previous index at `528618f` plus the same profiling change; final index uses occupied unit blocks and coincident prefixes (ADR-115). Two baseline and three final release executable repetitions on the shared Linux host, Rust 1.85.1, not isolated hardware. Every sample includes simulation, index and replication but excludes explicit registry refresh and client view/ACK submission as before.

| Version / repeat | Distributed P50/P95/P99 ms | Coincident P50/P95/P99 ms | Dense spread P50/P95/P99 ms |
|---|---:|---:|---:|
| Before 1 | 2.159/5.690/6.693 | 16.096/21.489/25.493 | 12.745/15.436/20.104 |
| Before 2 | 1.888/2.562/3.285 | 15.528/18.538/24.257 | 12.853/14.844/21.943 |
| After 1 | 2.036/3.517/5.682 | 5.783/8.754/11.745 | 9.354/10.484/11.593 |
| After 2 | 1.825/2.315/2.629 | 4.447/5.833/7.551 | 6.290/7.156/8.230 |
| After 3 | 2.151/4.309/6.476 | 4.664/7.116/7.704 | 7.539/9.876/16.594 |

All five measured runs verified 15,360 frames per layout, exactly 2,004,070 / 66,424,832 / 55,473,024 estimated encoded payload bytes (distributed/coincident/spread). Three final runs had all measured P99 values below 25 ms; coincident median tick time improved substantially, spread less consistently. An experimental prefix-only change was also measured and rejected for the spread case (P99 30.643/31.700 ms); refinement into occupied unit blocks addresses distinct crowded positions. The final profile does not assert all layouts (especially large vertical distributions), real wire bandwidth, process memory, packet loss/latency or sustained 30 Hz deadline stability. No change to replication caps or policy. Independent full-scan oracle tests assert exact selected state, not just matching aggregate payload counts.

Additional paced local concurrent-consumer runs on the same host (reported CPU: Intel Xeon Platinum 8573C): `paced_profile 300 eager --fixed-input --oscillating --phases` and `paced_profile 300 1024 --fixed-input --oscillating --phases`. Histogram percentiles are upper bin bounds, not exact samples. One 300-tick window per original distributed/coincident layout; no aggregate output cap or checkpoints. RSS is the whole child process peak over both sequential layouts (`getrusage(RUSAGE_CHILDREN)` in a fresh measurement process), not per-layout memory or long-term growth.

| Policy/layout | Work P50/P95/P99 upper bounds ms | Overruns | Host backpressure | Observed encoded downstream bytes | Observed last tick range |
|---|---:|---:|---:|---:|---:|
| Eager distributed | 1.0/10.5/22.1 | 4 | 0 | 2,321,464 | 299–299 |
| Eager coincident | 6.2/9.7/20.7 | 2 | 170 | 48,292,056 | 299–300 |
| Adaptive distributed | 1.0/3.1/11.0 | 0 | 0 | 2,346,725 | 300–300 |
| Adaptive coincident | 8.9/13.4/31.7 | 2 | 0 | 38,615,912 | 300–300 |

All 128 clients in each layout had valid views, zero missing/stale views. Eager whole-child RSS 172,772 KiB; adaptive 173,460 KiB. Adaptive dense replication phase P99 upper bound 31.3 ms, versus spatial-index 1.0 ms; further optimization should target replication/staging, not assume the index alone solves paced stability. Phase clocks include descheduling. No real wire/packet-loss/latency impairment or memory-growth assertion; summary intentionally retains no per-frame latency observations.

Separate `paced_profile 300 1024 --fixed-input --oscillating` run without summary retained bounded per-frame local observations. Distributed work P50/P95/P99 0.909/3.042/5.062 ms; coincident 12.104/16.726/25.872 ms. Tick-start-to-applied-view P50/P95/P99 1.454/3.448/7.174 ms (38,274 samples) and 7.634/19.071/33.539 ms (38,390 samples). Mean cadence 29.835/29.537 Hz, 1/3 overruns, zero host/ingress backpressure, zero missing/stale views; all clients ended at tick 299 or 300. Local encoded downstream measured 2,391,388/37,858,981 bytes over 10.023/10.132 seconds (aggregate 1.91/29.89 Mbit/s); upstream 1,533,952/1,532,736 bytes (1.22/1.21 Mbit/s). Whole-child peak RSS 174,344 KiB including both layouts and retained observations. These are in-process encoded fixture throughput and application delay, not actual wire bandwidth/network latency. Adaptive dense P99 fails again; no full infrastructure acceptance.

### Contiguous adaptive ages and single-copy client presentation (2026-11-29, Linux x86_64)

Paired local unpaced `host_profile 300 1024` (two repeats) and `host_profile 300 eager` (one repeat), previous `075e160` versus ADR-116 candidate, Rust 1.85.1. Original 128-player/10,000-entity layouts, same workload, aggregate/complete-frame caps disabled (per-delta policy still enforced); encode/decode and immediate ACK submission outside tick timing. Wall-clock samples on a shared host, not isolated CPU allocation.

| Version / policy | Distributed work P50/P95/P99 ms | Clustered work P50/P95/P99 ms | Clustered replication P50/P95/P99 ms |
|---|---:|---:|---:|
| Before adaptive 1 | 0.809/1.439/1.763 | 9.216/11.478/17.889 | 8.852/10.943/17.275 |
| Before adaptive 2 | 1.060/1.379/1.694 | 10.182/12.006/12.762 | 9.735/11.458/12.243 |
| After adaptive 1 | 0.772/1.158/1.879 | 7.398/14.080/32.440 | 7.122/12.049/31.501 |
| After adaptive 2 | 0.746/2.075/10.304 | 7.330/11.613/24.273 | 7.000/11.155/23.792 |
| Before eager | 0.714/1.041/1.352 | 6.125/7.931/10.224 | 5.783/7.596/9.910 |
| After eager | 0.679/0.948/1.498 | 5.713/7.220/12.552 | 5.411/6.924/12.289 |

All runs preserve identical aggregate frame counts, total upserts/removals (adaptive dense 1,521,883/98,118), 128 full snapshots/layout, max adaptive dense delta/full 1,020/12,837 bytes, zero backpressure. Adaptive distributed/dense encoded downstream 2,418,275/40,252,819 bytes before and after; eager 2,418,275/54,347,719. The adaptive clustered replication median decreased from 8.852–9.735 to 7.000–7.122 ms. Tail latency was worse in these shared-host samples (including a maximum 184.212 ms), so no P99 improvement or stable deadline claim. The two intermediate age+diff-only repeats also matched counts, dense replication medians 7.386/7.430 ms and tick P99 17.837/19.090 ms; those were not the final client-state candidate.

Final longer paced local runs `paced_profile 600 1024 --fixed-input --oscillating` and the same with `--phases`. Two sequential 600-tick layouts each, concurrent local consumer; no aggregate cap, actual network or artificial loss in these runs. Exact percentiles in the first, upper histogram bin bounds in the second.

| Run/layout | Work P50/P95/P99 ms | Tick-start-to-view P50/P95/P99 ms | Overruns | Encoded downstream bytes | Last tick range |
|---|---:|---:|---:|---:|---:|
| Exact distributed | 0.920/4.210/8.631 | 1.505/5.667/19.827 | 12 | 4,662,664 | 599–599 |
| Exact clustered | 7.490/10.760/15.237 | 5.059/10.237/18.452 | 1 | 74,668,045 | 599–600 |
| Summary distributed | <=0.9/3.5/14.9 | not sampled | 2 | 4,771,639 | 599–599 |
| Summary clustered | <=8.5/33.9/67.8 | not sampled | 35 | 72,577,151 | 599–600 |

Both final runs had all 128 clients with views, zero missing/stale views and zero host/ingress backpressure. Exact run mean start cadence 28.718/29.950 Hz, maximum work 117.863/33.318 ms. Encoded aggregate downstream rate 1.79/29.85 Mbit/s (20.858/20.009 s elapsed), upstream 1.16/1.23 Mbit/s; no wire bandwidth claim. Whole-child peak RSS (fresh measurement processes, both layouts, not per-layout) 168,356 KiB exact and 306,488 KiB summary, demonstrating substantial run variability; no measured RSS reduction/steady memory claim. The summary's two clustered 300-tick windows both missed P99 <25 ms (bounds 41.3 and 72.4 ms), and phase replication P99 bound was 61.9 ms; the longer local results cannot support stable 30 Hz acceptance. The intermediate age+diff-only 300-tick run had clustered P99 20.462 ms exact / 14.3 ms summary bound, also not final code. Local wall-clock phase attribution includes descheduling; do not infer root cause from a single slow tick.

Fresh full-capacity virtual impairment `cargo run --locked --release -p flare-sim --example impairment_profile -- 128 10000 120 1024`: 120 moving + 60 settling ticks, deterministic periodic 5% loss, 0–250 ms virtual jitter, duplicates/reordering in both original layouts. Each layout converged all 128 clients, 9,685 applied views, 12,299 stale deliveries discarded, 0 missing baselines/resync requests, 0 pending-link overflow/host/ingress backpressure. Offered/lost upstream 25,045/1,254, downstream 23,040/1,152; peak pending 9/6. Virtual accepted-view latency P50/P95/P99 0/66.667/133.333 ms; virtual freshness 33.334/100.000/133.334 ms. 11,033 rejected commands during impairment (original sequence/ACK validation); no claim of real transport, arbitrary loss-pattern coverage, continuous reconnect or physical latency. This fixture does not run prediction; prediction remains covered by its separate tests.

### Contiguous client baseline reconstruction (2026-11-29, Linux x86_64)

New deterministic `cargo run --locked --release -p flare-sync --example client_history_profile -- 300` (append `map` for the existing API) creates 128 independent views, each with 512 records, 16 moving entities, 32 rotating membership records, periodic full frames and selected seven-tick-old named baselines. Verify *every* reconstructed record and own-ID lookup against a separately built map each tick. Tick batch timing includes applying and comparing all 128 views, not server ticks, encoding, transport or building expected fixture. Three baseline runs on `f0d1503` with identical frame/verification fixture using the old map API; three final runs per new access mode on the shared Linux host, Rust 1.85.1. Whole-child RSS from a fresh measurement process via `getrusage(RUSAGE_CHILDREN)`, not per-view allocation accounting or a soak.

| Version / access | 128-view batch P50/P95/P99 ms | Peak RSS KiB |
|---|---:|---:|
| Before map 1 | 2.473/19.661/26.594 | 167,124 |
| Before map 2 | 2.514/9.760/18.894 | 167,124 |
| Before map 3 | 2.637/5.306/18.183 | 167,120 |
| After sorted 1 | 0.645/1.646/2.009 | 67,388 |
| After sorted 2 | 0.623/1.489/4.248 | 67,308 |
| After sorted 3 | 0.678/2.807/8.426 | 67,300 |
| After map 1 | 1.344/2.383/3.202 | 70,380 |
| After map 2 | 1.372/2.309/2.697 | 70,460 |
| After map 3 | 1.322/8.171/9.969 | 70,460 |

Each run reconstructed and verified exactly 38,400 views (19,660,800 record observations), with 63,139,328 estimated encoded payload bytes, no wire bandwidth claim. The final sorted path used about 59.7% less peak RSS and lower batch medians than the previous map history in this isolated fixture. Even compatible map access retained less memory; an intermediate invalidate/rebuild-on-every-map-access design was rejected (single observed 312,960 KiB RSS), replaced by in-place exact diff update after first materialization. Do not generalize isolated results to all client presentation workloads, transport, per-server tick deadlines or memory retention over long sessions.

Fresh full local 128-player/10,000-entity paced `paced_profile 600 1024 --fixed-input --oscillating` and same with `--phases` now use the sorted client access path. The first retains bounded per-frame delay samples, the second reports fixed-memory upper histogram bounds. Both layouts are the same original deterministic fixture as ADR-116; actual accepted inputs vary with wall-clock scheduling, so compare observations, not exact paced output counts.

| Run/layout | Work P50/P95/P99 ms | Tick-start-to-view P50/P95/P99 ms | Overruns | Observed encoded downstream bytes | Last tick range |
|---|---:|---:|---:|---:|---:|
| Exact distributed | 0.849/1.672/5.930 | 1.411/2.679/8.232 | 2 | 4,463,364 | 599–599 |
| Exact clustered | 7.258/9.184/13.825 | 4.602/8.213/12.043 | 0 | 76,423,859 | 599–600 |
| Summary distributed | <=0.9/1.8/5.0 | not sampled | 0 | 4,747,714 | 599–599 |
| Summary clustered | <=7.7/10.1/14.6 | not sampled | 2 | 76,991,267 | 599–600 |

All four layouts: 128 clients with accepted views, zero missing/stale views and zero host/ingress backpressure. Exact clustered mean start cadence 30.000 Hz, max tick work 22.937 ms; distributed 29.799 Hz, max work 72.177 ms. Exact run aggregate encoded downstream rates 1.78/30.61 Mbit/s (20.102/19.973 seconds elapsed), upstream 1.22/1.23 Mbit/s. Whole-child RSS 76,960 KiB exact and 75,280 KiB summary, against earlier ADR-116 observations 168,356 and 306,488 KiB respectively (not isolated allocation accounting). Both summary 300-tick windows per layout met P99 <25 ms; clustered worst window upper bound 15.3 ms, full clustered replication phase P99 bound 11.7 ms. These are promising finite in-process runs, not stable hardware/72-hour soak/wire-delay acceptance; the distributed exact and clustered summary still report deadline overruns.

Fresh full-capacity `impairment_profile -- 128 10000 120 1024` retained the exact ADR-116 deterministic results in both layouts (128/128 converged, 9,685 applied, 12,299 stale discarded, 0 missing baselines, 0 overflow/backpressure, virtual accepted latency P99 133.333 ms). Fresh `prediction_profile -- 128 10000 1024` with adaptive remote clock also converged all 128 authoritative, predicted and displayed views after periodic 5% virtual loss and 0–250 ms delay; each layout had 4,029 blended corrections, maximum 1.4 units, zero snaps and measured instantaneous visual jump, peak pending inputs 11, remote delay 6 ticks. Dense peak remote tracks 511. No real transport or engine evidence.

### Fixed-memory view-delay correlation and longer local soak (2026-11-29, Linux x86_64)

ADR-118 adds a bounded 256-tick start clock and accepted-view delay histogram to paced `--summary`/`--phases` (no growing frame/timestamp transcript). Exact tick tags and a double check make overwrites explicitly unmatched; coverage is counted against applied views. Histograms are upper bin bounds (100 µs bins, >100 ms overflow reported separately). `cargo run --locked --release -p flare-server --example paced_profile -- 3600 1024 --fixed-input --oscillating --phases` on the shared Linux x86_64 host, Rust 1.85.1. Two sequential layouts at original 128 players/10,000 entities, 3,600 ticks (about two minutes/layout), adaptive delta budget 1,024 bytes, no aggregate/complete-frame cap or checkpoints. Local concurrent consumer only. Results:

| Layout | Work P50/P95/P99 upper ms | Local tick-to-view P50/P95/P99 upper ms | Window failures / completed | Overruns | Applied / unmatched |
|---|---:|---:|---:|---:|---:|
| Distributed | 1.0/2.8/5.0 | 1.4/3.3/5.4 | 0/12 | 3 | 460,792/0 |
| Clustered | 10.9/18.4/22.6 | 6.4/14.4/18.3 | 3/12 | 12 | 460,784/0 |

Distributed/clustered elapsed 120.100/120.609 s; maximum work 24.610/96.364 ms; local view delay max 29.023/102.898 ms (40 clustered >100 ms samples). All 128 clients ended with tick 3599–3600, zero missing/stale views, zero host/ingress backpressure, first view and maximum delivery gap 1 tick. Observed downstream 28,003,029/453,044,407 encoded bytes (aggregate 1.87/30.05 Mbit/s), upstream 18,428,800/18,428,640 bytes (1.23/1.22 Mbit/s). Peak enqueued tick/keyframe bytes 35,986/35,986 distributed and 1,643,136/1,643,136 clustered. Clustered work ≥25 ms 26 ticks; clustered worst complete window P99 <=28.6 ms, so whole-run P99 below 25 ms **does not pass** window stability. Host-reported CPU Intel Xeon Platinum 8573C; no dedicated allocation or root-cause CPU claim from wall-clock phases.

Whole-child peak RSS reported by fresh parent `getrusage(RUSAGE_CHILDREN)`: 75,176 KiB. Separate `/proc/<child>/status` VmRSS snapshots every 15 seconds: initial pre-work 16 KiB; 15–120 s distributed range 6,168–6,240 KiB; 135–240 s clustered 74,868–75,584 KiB. Linux counters are separately sampled/accounted, not identical measures. Observed steady range over these two-minute windows only; no general memory-growth or 72-hour claim. Local encoded bytes and delay are not actual wire bandwidth/network latency.

Separate capped run `paced_profile 1800 1024 --output-budget 262144 --keyframe-budget 128370 --fixed-input --oscillating --phases` on the same host, 1,800 ticks/layout (about one minute each), verifies the configured aggregate and complete-frame caps. Same summary instrumentation.

| Layout | Work P50/P95/P99 upper ms | Local tick-to-view P50/P95/P99 upper ms | Window failures / completed | Overruns | Applied / unmatched |
|---|---:|---:|---:|---:|---:|
| Distributed | 0.9/1.5/3.4 | 1.0/2.1/4.8 | 0/6 | 2 | 230,272/0 |
| Clustered | 7.9/14.1/23.8 | 5.3/10.2/17.8 | 1/6 | 8 | 229,638/0 |

Distributed/clustered elapsed 60.073/60.375 s; max work 13.910/38.737 ms, max local accepted delay 19.380/48.215 ms; RSS peak 77,200 KiB for whole child. Observed encoded downstream 14,275,139/226,844,367 bytes (aggregate 1.90/30.06 Mbit/s), upstream 9,204,736/9,197,664 bytes (1.23/1.22 Mbit/s). Distributed no deferrals, peak tick/keyframe bytes 35,986/35,986. Clustered 756 keyframe deferrals, 0 aggregate deferrals, peak tick/keyframe bytes 236,380/128,370 (both within selected caps), all 128 first views by tick 13, subsequent maximum delivery gap 1 tick, final age <=1 tick. All 128 had valid views, 0 missing/stale and 0 host/ingress backpressure. Local tick-to-view delay measures only the accepted frame's own tick; it excludes admission/keyframe deferral time, which is shown independently. Clustered worst window P99 <=32.6 ms, 14 ticks work >=25 ms. Not stable performance acceptance, real network or 72-hour soak. Across these four layouts all 1,381,486 applied views matched an exact tick start; no unmatched samples; future runs must report coverage rather than assume it.

### Exact batched spatial partition and adaptive updates (2026-11-29, Linux x86_64)

Paired `host_profile 300 1024` (two runs) and `host_profile 300 eager` (one run), previous `d2a6e74` versus ADR-119 candidate, Rust 1.85.1, shared host, original 128-player/10,000-entity both-layout fixtures. Unpaced tick timing includes commands/simulation/index/replica work; encoded frame consumption and immediate ACK submission outside timed tick. Aggregate/keyframe caps absent, adaptive per-delta cap unchanged.

| Version / policy | Distributed work P50/P95/P99 ms | Clustered work P50/P95/P99 ms | Clustered replication P50/P95/P99 ms |
|---|---:|---:|---:|
| Before adaptive 1 | 0.789/1.347/1.807 | 7.588/9.532/24.981 | 7.280/9.264/24.611 |
| Before adaptive 2 | 0.733/1.137/1.467 | 6.919/9.300/19.753 | 6.611/8.888/18.547 |
| After adaptive 1 | 0.695/0.929/1.370 | 6.539/7.229/10.904 | 6.259/6.897/10.010 |
| After adaptive 2 | 0.676/0.783/0.946 | 6.529/7.201/11.509 | 6.247/6.935/11.055 |
| Before eager | 0.661/0.882/1.163 | 5.556/6.352/7.935 | 5.266/6.074/7.651 |
| After eager | 0.715/1.018/1.477 | 5.487/7.999/9.769 | 5.159/7.700/9.465 |

All runs preserve identical aggregate counts, dense adaptive 1,521,883 upserts / 98,118 removes, 128 full snapshots/layout, max dense delta/full 1,020/12,837 bytes, zero backpressure. Adaptive downstream 2,418,275/40,252,819 bytes distributed/clustered, eager 2,418,275/54,347,719 bytes before and after. Independent map/spatial oracle tests verify exact selected records and ages, not just byte totals. Dense adaptive medians and P99 improve in these short local repetitions; eager P99 worsened, shared-host tails vary. Two intermediate batch-update-only runs had dense adaptive work P99 11.641/15.284 ms and replication medians 6.751/6.946 ms. A 4-unit medium-density cell refinement experiment was rejected: adaptive dense work medians 12.500/11.638 ms, index medians 2.461/2.280 ms; the final patch retains the existing grid sizes. No production performance claim based on these finite runs.

Repeat ADR-118's 3,600-tick/layout `paced_profile 3600 1024 --fixed-input --oscillating --phases` with the new code. Same synthetic 128/10,000 layouts and policy; actual accepted inputs depend on wall-clock scheduling. Fixed-memory histogram upper bounds and exact coverage, no real transport.

| Layout | Work P50/P95/P99 upper ms | Local tick-to-view P50/P95/P99 upper ms | Window failures / completed | Overruns | Applied / unmatched |
|---|---:|---:|---:|---:|---:|
| Distributed | 1.0/1.8/3.8 | 1.2/2.3/4.8 | 0/12 | 3 | 460,672/0 |
| Clustered | 7.3/11.1/18.5 | 4.9/9.2/13.4 | 0/12 | 7 | 460,537/0 |

Distributed/clustered elapsed 120.191/120.428 s; maximum work 73.467/95.096 ms, delay max 74.419/116.418 ms (127 clustered >100 ms samples), whole-child peak RSS 77,256 KiB. Observed downstream 28,522,814/454,372,702 encoded bytes (1.90/30.18 Mbit/s), upstream 18,420,736/18,403,216 bytes (1.23/1.22 Mbit/s). All 128 clients ended at tick 3599 or 3600, 0 missing/stale and 0 ingress backpressure. Clustered host backpressure/replication skips 255 (bounded output slots; max delivery gap 3 ticks), distributed zero. Clustered 8 ticks >=25 ms, all 12 windows met strict P99 <25 ms; worst bound 21.0 ms, compared with 3/12 failed windows in ADR-118. Max work and delay/overruns remain significant, no stability/72-hour or real wire acceptance.

Repeat 1,800 ticks/layout with aggregate cap 262,144 bytes, independent keyframe cap 128,370 bytes and same adaptive delta budget/oscillating input: `paced_profile 1800 1024 --output-budget 262144 --keyframe-budget 128370 --fixed-input --oscillating --phases`.

| Layout | Work P50/P95/P99 upper ms | Local tick-to-view P50/P95/P99 upper ms | Window failures / completed | Overruns | Applied / unmatched |
|---|---:|---:|---:|---:|---:|
| Distributed | 1.0/1.5/3.0 | 1.5/2.2/3.8 | 0/6 | 1 | 230,327/0 |
| Clustered | 7.6/10.8/19.0 | 5.0/9.2/13.1 | 0/6 | 4 | 229,642/0 |

Distributed/clustered elapsed 60.078/60.315 s, maximum work 108.020/120.768 ms (one >100 ms sample each), maximum accepted delay 108.896/121.689 ms (128/111 >100 ms samples), whole-child peak RSS 75,080 KiB. Observed downstream 14,180,749/227,544,068 encoded bytes (1.89/30.18 Mbit/s), upstream 9,208,672/9,191,584 bytes (1.23/1.22 Mbit/s). Distributed peak tick/keyframe 35,986/35,986, no deferrals; clustered 756 keyframe deferrals, zero aggregate deferrals, peak tick/keyframe 226,814/128,370 bytes within caps, all 128 first views by tick 13, subsequent maximum gap 1 tick and final age <=1 tick. Zero missing/stale or host/ingress backpressure. All 6 dense windows met P99 target, worst upper 21.4 ms compared with 1/6 failed before; 6 ticks >=25 ms. Across both runs all 36 complete windows passed, all 1,381,178 accepted views precisely matched tick starts. This is only finite local evidence; isolated deadline misses, queue skips in uncapped run and >100 ms tails remain, and no controlled-hardware, 72-hour or physical network acceptance.

Fresh full-capacity virtual impairment `impairment_profile -- 128 10000 120 1024` reproduced the previous exact deterministic aggregate outcomes: 128/128 clients converged in both layouts, 9,685 applied views, 12,299 stale discarded, 0 missing baseline/overflow/backpressure, virtual latency P99 133.333 ms at original periodic 5% loss/0–250 ms jitter and duplicates/reordering. No actual network.

### Local pressure across exact baseline expiry (2026-11-29)

ADR-120, Linux x86_64 shared host, Rust 1.85.1 release, original synthetic 128 players/10,000 entities. 32 consumers intentionally do not drain until their configured interval; 96 drain every tick. The measured ticks exclude one final settling tick (all frame/byte counts include it). The test asserts every input is applied independently of delivery, actual keyframe and total encoded bytes equal host enqueue counters, FIFO empties at drain, and reconstructed current own state equals authoritative state. All 128 views reached the final tick in every layout. Work upper-bound quantiles are fixed 100 µs bins; consumer work is excluded.

| Ticks / policy / interval | Layout | Sent/applied | Skipped | Recovery deltas/full | Total/keyframe bytes | Work P50/P95/P99 upper ms |
|---|---|---:|---:|---:|---:|---:|
| 35 / eager / 33 | Distributed | 3,648 | 960 | 32/0 | 260,976/44,720 | 1.2/2.0/2.3 |
| 35 / eager / 33 | Clustered | 3,648 | 960 | 32/0 | 6,237,467/2,053,920 | 6.1/7.7/8.0 |
| 70 / 1024 / 34 | Distributed | 7,072 | 2,016 | 0/64 | 493,514/70,922 | 0.8/1.3/1.4 |
| 70 / 1024 / 34 | Clustered | 7,072 | 2,016 | 0/64 | 10,374,709/3,632,871 | 5.7/8.0/16.0 |
| 120 / 1024 / 6 | Distributed | 12,960 | 2,528 | 640/0 | 835,470/35,986 | 0.8/1.3/1.8 |
| 120 / 1024 / 6 | Clustered | 12,960 | 2,528 | 640/0 | 21,111,913/8,819,019 | 6.2/9.3/12.7 |

Age 31 keeps the confirmed baseline (32 recoveries per layout); ages 32 and 33 require full recovery (64 per layout). The short-interval reference has max recovery age five. Other ordinary mandatory or age-expiry full frames are independently counted in total keyframe bytes. No actual network, paced deadline or hardware-specific threshold; these results establish bounded local recovery at capacity, not remediation of previous wall-clock spikes or acceptance of M04/M05.

### Completion-deadline versus tick-work tails (2026-11-30)

ADR-121, Linux x86_64 shared host, Rust 1.85.1 release, 128 original synthetic players/10,000 entities, adaptive 1,024-byte delta cap, fixed-input oscillating motion, one concurrent local consumer. Sequential `paced_profile 1200 1024 --fixed-input --oscillating --phases` then `paced_profile 600 1024 --output-budget 262144 --keyframe-budget 128370 --fixed-input --oscillating --phases`. Timings use 100 µs upper-bound histogram bins. Exact scheduler miss counts and positive completion-excess samples are independent of all-tick work quantiles.

| Run/layout | Work P50/P95/P99 ms | Accepted local view delay P50/P95/P99 ms | Overruns | Failed/complete windows | Applied/matched views |
|---|---:|---:|---:|---:|---:|
| Uncapped distributed | 0.9/1.4/4.3 | 1.4/2.2/6.6 | 0 | 0/4 | 153,472 |
| Uncapped clustered | 8.2/17.0/26.3 | 5.6/11.2/21.4 | 7 | 1/4 | 153,600 |
| Capped distributed | 0.9/1.8/3.4 | 1.1/2.4/4.0 | 0 | 0/2 | 76,672 |
| Capped clustered | 7.5/11.1/24.2 | 5.4/9.4/19.0 | 1 | 1/2 | 76,024 |

| Dense run | Work over full period | Late start exhausted period | Both | Combined | Positive excess P50/P95/P99 upper ms |
|---|---:|---:|---:|---:|---:|
| 1,200 ticks | 6 | 1 | 0 | 0 | 27.6/72.6/72.6 (7 samples) |
| 600 ticks, capped | 1 | 0 | 0 | 0 | 22.2/22.2/22.2 (1 sample) |

Distributed runs had no misses, so excess quantiles are unobserved, not zero. Uncapped dense worst completion excess 72.597910 ms at tick 167 (work 105.829661 ms, start lateness 0.101583 ms); phase replication wall time 105.489 ms. Tick 238 was second worst by excess (51.441231 ms) despite work only 12.638823 ms and was absent from the largest-work list: start lateness 72.135741 ms alone exhausted the nominal period. Capped dense tick 172 excess 22.121251 ms (work 55.321320 ms, lateness 0.133264 ms; replication phase 55.011 ms). These relationships do not establish CPU time or preemption causes. Dense uncapped 17 ticks >=25 ms and capped 6; first uncapped window P99 <=36.1 ms and capped last window <=26.4 ms, both failed the exact work threshold. Two of twelve complete 300-tick windows missed the P99 target; the whole uncapped dense run also missed it.

Elapsed distributed/dense 39.967/40.418 s uncapped and 19.967/20.030 s capped. Observed upstream/downstream encoded bytes: 6,138,880/9,428,214; 6,137,856/151,292,078; 3,066,880/4,742,689; 3,059,584/76,527,292 respectively (1.23/1.89, 1.21/29.95, 1.23/1.90, 1.22/30.57 Mbit/s, local payload, not wire overhead). Whole-child peak RSS (Python `RUSAGE_CHILDREN`) 75,184 KiB after first process and cumulative across both, including local client views. All 128 observed a view, maximum final age <=1 tick; zero missing/stale views, host pressure/skips, ingress pressure and unmatched start samples. Capped dense peak total/keyframe 236,745/128,370 bytes within caps, 756 startup keyframe deferrals, first view by tick 13, maximum subsequent gap one tick. Shutdown can leave last queued views unobserved. Different run durations, workloads and shared-host scheduling mean this is not a causal comparison or a performance optimization. Real network, controlled-hardware and sustained deadline/72-hour evidence remain open.

Fresh rebuilt full-capacity virtual impairment run `impairment_profile -- 128 10000 120 1024` also passed both layouts: each 180 virtual ticks including recovery, 128/128 converged, 9,685 applied, 12,299 stale discarded, no missing baseline, overflow or backpressure; upstream 1,254/25,045 and downstream 1,152/23,040 periodic drops, 0–250 ms jitter/duplicates/reordering, virtual accepted-frame latency P99 133.333 ms. This is not physical network evidence.

### Canonical selected-reference ordering (2026-11-30)

ADR-122, Linux x86_64 shared host, Rust 1.85.1 release, prior exact commit `4dfc274` versus selected-reference ordering candidate. Three alternating pairs of the original `host_profile 300 1024` and `host_profile 300 eager`; 128 players/10,000 entities, both layouts, unpaced, no aggregate/keyframe cap, consumer encode/decode outside measured tick. The middle pair runs candidate first. Quantiles are measured µs.

| Policy / pair | Before distributed P50/P95/P99 | Candidate distributed P50/P95/P99 | Before dense P50/P95/P99 | Candidate dense P50/P95/P99 |
|---|---:|---:|---:|---:|
| 1024 / 1 | 566/768/1936 | 546/668/829 | 5475/7762/10548 | 5322/7414/7602 |
| 1024 / 2 | 608/907/1430 | 581/705/906 | 5552/7805/12133 | 5620/7812/11230 |
| 1024 / 3 | 560/718/811 | 617/916/1203 | 5790/8044/8998 | 5361/7754/13642 |
| Eager / 1 | 580/849/1324 | 542/682/936 | 4411/5618/10443 | 4163/5707/7061 |
| Eager / 2 | 575/837/902 | 539/893/1285 | 4215/4817/8844 | 4096/5450/6344 |
| Eager / 3 | 537/693/1172 | 539/722/985 | 4223/5858/8491 | 4034/4445/5318 |

Dense median-of-run-medians: adaptive 5.552→5.361 ms, eager 4.223→4.096 ms. Eager dense P99 improved in all three pairs; adaptive dense P99 improved in two and worsened in the third (median-of-run-P99 10.548→11.230 ms). Shared-host variability remains (candidate dense adaptive max 39.291 ms). The optimization avoids moving full entity records during canonical sorting, but this evidence does not establish a reliable wall-clock speedup or stable paced tails.

All 12 paired runs preserve the exact aggregate totals for each policy/layout: distributed 39,899 upserts/0 removals, 2,418,275 downstream bytes, max delta/full 112/287; adaptive dense 1,521,883/98,118, 40,252,819 bytes, max delta/full 1,020/12,837; eager dense 2,085,679/98,118, 54,347,719 bytes, max delta/full 2,211/12,837; all 128 full frames, 1,536,000 upstream bytes, zero backpressure per layout. Direct conversion and existing independent spatial/selection oracles check actual canonical records, not only aggregate parity.

Fresh candidate `paced_profile 600 1024 --fixed-input --oscillating --phases` and the variant with `--output-budget 262144 --keyframe-budget 128370` (options before fixed input). 128/10,000 in each layout, one concurrent local consumer, 100 µs histogram upper bounds. No real transport.

| Run/layout | Work P50/P95/P99 ms | Local view delay P50/P95/P99 ms | Overruns | Failed/complete windows | Applied/matched views |
|---|---:|---:|---:|---:|---:|
| Uncapped distributed | 1.0/1.6/15.6 | 1.5/2.6/17.1 | 0 | 0/2 | 76,672 |
| Uncapped clustered | 6.6/9.1/12.6 | 4.4/7.9/9.9 | 0 | 0/2 | 76,790 |
| Capped distributed | 0.9/1.3/10.4 | 1.5/2.2/11.5 | 1 | 0/2 | 76,672 |
| Capped clustered | 6.4/9.1/13.5 | 4.3/8.0/10.7 | 0 | 0/2 | 76,035 |

All 306,169 accepted views matched exact tick starts; all 128 peers observed a view, max final age <=1, no missing/stale, host pressure/skips or ingress pressure. Dense max work 21.944/21.297 ms; capped distributed tick 123 work 37.142652 ms, start lateness 0.239705 ms, exact deadline excess 4.049023 ms. All eight complete windows pass P99 <25 ms, but the isolated deadline miss and earlier variable runs preclude sustained acceptance. Capped dense peak total/keyframe 236,780/128,370 bytes within caps, 756 startup keyframe deferrals, first view by tick 13 and subsequent gap <=1 tick.

Elapsed seconds 19.967/19.974 uncapped distributed/dense and 20.005/19.977 capped. Observed encoded upstream/downstream bytes 3,069,952/4,664,164; 3,071,840/74,232,775; 3,069,952/4,676,139; 3,059,760/71,209,388, respectively. Output includes local fixture payload, not actual wire overhead. Applied movement counts differ from previous runs; no causal timing comparison.

For isolated memory accounting, a separately reconstructed exact old Rust workspace (96/96 matching Cargo/crate blobs) and the candidate each ran 300 ticks/layout of the same uncapped paced configuration, sequentially with per-child Linux `wait4` resource usage. Old distributed/dense work P99 <=7.9/17.0 ms, candidate <=12.7/9.7 ms; view-delay P99 <=9.5/16.0→13.2/8.9 ms. Old/candidate peak RSS 75,460/75,380 KiB, child CPU 3.679/3.316 s, elapsed 19.954/19.953 s, zero overruns/pressure/missing/stale/unmatched in both, all four complete windows passed. The 600-tick launcher initially printed a cumulative child RSS of 378,608 KiB after compiling in the same shell; not a reliable per-profile observation and excluded from RSS comparison. The isolated paired measurement includes local client views, is not server-only or proof of durable RSS/CPU improvement. Native Windows, controlled-hardware, real transport and 72-hour acceptance remain open.

Rebuilt full-capacity virtual impairment `impairment_profile -- 128 10000 120 1024`: 180 virtual ticks/layout, 128/128 converged, 9,685 applied, 12,299 stale discarded, zero missing baseline/overflow/backpressure; upstream 1,254/25,045 and downstream 1,152/23,040 periodic drops, 0–250 ms jitter/duplicates/reordering, virtual accepted-frame delay P99 133.333 ms. Not physical network evidence.

### Tick-local relevance scratch reuse (2026-11-30)

ADR-123, Linux x86_64 shared host, Rust 1.85.1 release, exact previous commit `94f1eba` versus tick-local reusable query candidate. Three alternating pairs per policy of `host_profile 300 1024` and `host_profile 300 eager`, middle pair candidate first. Original 128-player/10,000-entity both-layout fixtures, no aggregate/keyframe cap, unpaced; consumer encode/decode outside the timed tick. Work quantiles in µs.

| Policy / pair | Before distributed P50/P95/P99 | Candidate distributed | Before dense P50/P95/P99 | Candidate dense |
|---|---:|---:|---:|---:|
| 1024 / 1 | 672/941/1249 | 558/776/1353 | 5656/8011/9562 | 5357/7422/13924 |
| 1024 / 2 | 559/765/988 | 523/654/858 | 5554/7960/11328 | 5432/7693/13477 |
| 1024 / 3 | 561/910/1098 | 542/708/898 | 5635/7844/11959 | 5429/8031/12822 |
| Eager / 1 | 826/924/1080 | 498/641/950 | 4768/6205/11272 | 3880/5333/6331 |
| Eager / 2 | 539/725/863 | 545/782/1050 | 4140/5740/8655 | 4078/5437/11675 |
| Eager / 3 | 551/716/800 | 519/656/762 | 4291/5660/11141 | 4128/5405/5655 |

Median-of-run replication P50 before→candidate: adaptive distributed 134→105 µs, dense 5,344→5,132 µs; eager distributed 115→87 µs, dense 4,004→3,778 µs. Dense work P99 worsened in all three adaptive pairs; eager improved in two and worsened in one. Candidate dense maximum 44.213 ms eager. Therefore scratch capacity reuse is structural evidence only; median/runtime observations are not a stable tail-speedup claim.

Compared deterministic output invariants programmatically across all six processes per policy: every event count, upstream/downstream total and per-client byte range, and maximum delta/full size matched. Distributed 39,899 upserts/0 removals, 2,418,275 downstream bytes, max delta/full 112/287; adaptive dense 1,521,883/98,118, 40,252,819 bytes, max 1,020/12,837; eager dense 2,085,679/98,118, 54,347,719 bytes, max 2,211/12,837. All 128 full frames, 1,536,000 upstream bytes and zero pressure per layout. Independent oracle and exact snapshot/history tests also cover observer-specific state, not just aggregate parity.

Fresh `paced_profile 600 1024 --fixed-input --oscillating --phases` candidate and the capped variant (`--output-budget 262144 --keyframe-budget 128370` before fixed input), one concurrent local consumer. 100 µs histogram upper bounds, all 128 players/10,000 entities per layout.

| Run/layout | Work P50/P95/P99 ms | Local view delay P50/P95/P99 ms | Overruns | Failed/complete windows | Applied/matched views |
|---|---:|---:|---:|---:|---:|
| Uncapped distributed | 1.0/1.9/4.6 | 1.5/2.5/5.6 | 0 | 0/2 | 76,703 |
| Uncapped clustered | 6.4/8.4/10.4 | 4.3/7.5/9.0 | 0 | 0/2 | 76,785 |
| Capped distributed | 1.0/1.5/4.5 | 1.5/2.2/5.2 | 0 | 0/2 | 76,672 |
| Capped clustered | 6.6/9.5/11.9 | 4.4/8.3/10.5 | 0 | 0/2 | 76,026 |

All 306,186 observed views correlated exactly, all 128 peers per layout observed a view, zero missing/stale, host/ingress pressure and deadline misses. Eight complete windows met the exact P99 target and no work sample reached 25 ms; maximum dense work 19.024/16.669 ms. Capped dense peak total/keyframe bytes 236,745/128,370, 756 startup deferrals, first view by tick 13, subsequent gap <=1 and final age <=1 tick. Elapsed seconds 19.967/19.973/19.967/19.972; observed encoded upstream/downstream bytes 3,070,448/4,597,411; 3,071,760/74,212,150; 3,069,952/4,770,789; 3,059,616/70,885,263 (1.23/1.84, 1.23/29.72, 1.23/1.91, 1.23/28.39 Mbit/s local payload). Individual child `wait4` peak RSS 74,916/74,996 KiB for both sequential layouts, CPU 6.612/6.866 s. These include client views and exclude wire overhead; shutdown may discard queued final views.

Separate 300-tick/layout before→candidate paced pair with `wait4` memory measurement: distributed work P99 <=8.3→4.8 ms, dense <=12.7→12.0 ms; local view-delay P99 <=9.6→5.4 and 10.8→10.6 ms respectively; both no overruns/pressure/missing/stale/unmatched, all four windows pass. Whole-child peak RSS 75,668→74,860 KiB, CPU 3.646→3.443 s, elapsed 19.954 s each. Actual wall-driven movement/load varies; no causal CPU/RSS or stable P99 claim. Longer controlled hardware/72-hour, real network and exact-commit native Windows remain required.

Rebuilt full-capacity virtual impairment `impairment_profile -- 128 10000 120 1024`: 180 virtual ticks/layout, 128/128 converged, 9,685 applied, 12,299 stale discarded, zero missing baseline/overflow/backpressure, upstream 1,254/25,045 and downstream 1,152/23,040 periodic drops, 0–250 ms jitter/duplicates/reordering, virtual accepted-frame delay P99 133.333 ms. Not physical network evidence.

### Compact adaptive candidate reuse (2026-11-30)

ADR-124, Linux x86_64 shared host, Rust 1.85.1 release, exact previous commit `745a729` versus compact indexed-candidate scratch. Original unpaced `host_profile 300 1024` and `300 eager`, three alternating pairs per policy, middle pair candidate first, 128 players/10,000 entities; no aggregate/keyframe cap, consumer encode/decode outside the timed tick. Work quantiles µs.

| Policy / pair | Before distributed P50/P95/P99 | Candidate distributed | Before dense P50/P95/P99 | Candidate dense |
|---|---:|---:|---:|---:|
| 1024 / 1 | 535/717/850 | 527/684/910 | 5338/5938/7575 | 5289/6520/12444 |
| 1024 / 2 | 536/736/995 | 799/860/1071 | 5478/7556/15159 | 5357/6297/13554 |
| 1024 / 3 | 528/631/741 | 576/863/1088 | 5260/7501/10130 | 5534/7549/12580 |
| Eager / 1 | 532/756/987 | 485/543/740 | 4062/5375/6487 | 4083/6766/11483 |
| Eager / 2 | 521/698/968 | 523/702/1118 | 3975/5269/10252 | 3884/4675/10914 |
| Eager / 3 | 523/739/960 | 549/830/1353 | 3967/4443/5586 | 3818/5407/8779 |

Adaptive dense median-of-run work P50 5.338→5.357 ms, P99 10.130→12.580 ms; adaptive dense median replication P50 5.057→5.067 ms. Eager dense work median-of-run P50 3.975→3.884 ms, P99 6.487→10.914 ms. Outliers in both versions (before adaptive max 130.096 ms, candidate 102.299 ms), and even eager where selection scratch is unused; no evidence of a reliable timing improvement, no inference of OS/CPU cause. The compact 16-byte candidates and reused vector are structural evidence only.

Programmatic equality of event and encoded byte totals, per-client byte ranges and frame ceilings across all 12 runs: distributed 39,899 upserts/0 removals, 2,418,275 downstream bytes, max delta/full 112/287; adaptive dense 1,521,883/98,118, 40,252,819 bytes, max 1,020/12,837; eager dense 2,085,679/98,118, 54,347,719 bytes, max 2,211/12,837. All 128 full frames, 1,536,000 upstream bytes, zero pressure per layout. Independent map oracles and indexed-diff tests verify actual records and exact admission state, not only aggregate parity.

Longer candidate `paced_profile 1800 1024 --fixed-input --oscillating --phases` and capped variant (`--output-budget 262144 --keyframe-budget 128370` before fixed input), original 128/10,000 each layout, one concurrent local consumer, 100 µs histogram upper bounds:

| Run/layout | Work P50/P95/P99 ms | Local view delay P50/P95/P99 ms | Overruns | Failed/complete windows | Applied/matched views |
|---|---:|---:|---:|---:|---:|
| Uncapped distributed | 1.0/1.5/3.5 | 1.5/2.2/4.2 | 0 | 0/6 | 230,272 |
| Uncapped clustered | 6.4/9.0/12.0 | 4.6/8.1/9.8 | 3 | 0/6 | 230,400 |
| Capped distributed | 1.0/1.4/2.2 | 1.5/2.1/2.8 | 0 | 0/6 | 230,375 |
| Capped clustered | 6.8/9.1/10.0 | 5.2/8.2/9.5 | 0 | 0/6 | 229,643 |

All 920,690 accepted views matched exact tick starts, 128 clients observed a view per layout, max final age <=1 tick, zero missing/stale/host/ingress pressure. All 24 complete windows pass exact work P99 <25 ms; uncapped dense three deadline misses (all WorkOverBudget, largest exact excess 14.192038 ms at tick 1017, work 47.442602 ms). Uncapped and capped distributed each had one work sample >=25 ms but no overrun; capped dense no such sample. Capped dense peak total/keyframe bytes 236,745/128,370, 756 startup deferrals, first view by tick 13, subsequent gap <=1 tick. Elapsed seconds 59.967/60.089/59.967/59.975; encoded upstream/downstream bytes 9,213,952/14,172,914; 9,216,000/227,915,659; 9,215,072/14,169,775; 9,203,888/226,762,933 (1.23/1.89, 1.23/30.34, 1.23/1.89, 1.23/30.25 Mbit/s local payload). Per-child peak RSS 74,888/74,924 KiB and CPU 19.026/18.790 s across both layouts for uncapped/capped respectively; includes local client views. Capped distributed reported 33 closed submissions at shutdown; final views may be unobserved due to endpoint closure.

Separate 300-tick/layout before→candidate paced pair, per-child `wait4`: distributed work P99 <=11.0→8.9 ms, dense <=27.9→10.3 ms; view-delay P99 <=11.8→10.9 and <=21.1→9.2 ms. Before dense four samples >=25 ms (one failed 300-tick window) and three deadline misses; candidate no misses/all windows pass. Whole-child peak RSS 74,928→74,768 KiB, CPU 3.951→3.524 s, elapsed 20.119→19.953 s. Both runs all 128 observed views and zero pressure/missing/stale/unmatched. The longer and paired data show good finite results but shared-host loads/input timing vary and unpaced P99 regressed; no causal CPU/RSS/latency benefit or 72-hour stability claim. Real transport and exact-commit native Windows remain open.

Rebuilt full-capacity virtual impairment `impairment_profile -- 128 10000 120 1024` preserved exact prior aggregate outcomes in both layouts: 180 virtual ticks, 128/128 converged, 9,685 applied, 12,299 stale discarded, zero missing baseline/overflow/pressure, upstream 1,254/25,045 and downstream 1,152/23,040 periodic drops, 0–250 ms jitter/duplicates/reordering, virtual accepted-frame delay P99 133.333 ms. Not a physical network measurement.

## Independent finite native pipe profile (ADR-125)

Linux x86_64 shared host, Rust 1.85.1 release, two separate native processes supervised by Node 24.22.3. One original local client, one visible remote object, one hidden other-dimension object. Existing v1 length-prefixed records; exact reports and independently counted stream bytes must agree. Each tick verifies the confirmed reconstructed view and own motion; every 17th tick resyncs. Measurements include spawn/negotiation/teardown, are unpaced, and are not tick processing or physical network latency/bandwidth.

| Ticks | Full | Delta | Client→server bytes | Server→client bytes | Whole profile elapsed ms |
|---:|---:|---:|---:|---:|---:|
| 120 | 8 | 112 | 5,708 | 8,140 | 16.315 |
| 3,600 | 212 | 3,388 | 171,116 | 242,920 | 210.192 |

Repeat of the existing 128/10,000 virtual impairment profile after the pipe addition: 180 virtual ticks, 128/128 converged in both layouts, 9,685 applied, 12,299 stale, no missing baseline, overflow or backpressure; accepted-view virtual P99 delay 133.333 ms and freshness P99 133.334 ms. No new capacity wall-clock/RSS profile; existing M04/M05 stability, target hardware, 72-hour soak, actual network and Windows acceptance remain open.

## Sequential client replacement profile (ADR-126)

Linux x86_64 shared host, Rust 1.85.1 release, Node 24.22.3, one server and two sequential independent native clients, with one three-virtual-tick suspension between active segments. All expected views, positions, sequence and independent phase/aggregate byte counts checked; timings include startup, replacement and teardown, are unpaced, and are not physical network latency or measured reconnect downtime.

| Active tick segments | Full | Delta | Client→server bytes | Server→client bytes | Whole profile ms |
|---|---:|---:|---:|---:|---:|
| 31 + 35 | 5 | 61 | 3,152 | 4,521 | 17.470 |
| 1,799 + 1,801 | 212 | 3,388 | 171,128 | 242,940 | 198.393 |

The existing 128/10,000 virtual impairment rerun again matched prior deterministic outcomes in both layouts: 180 virtual ticks, 128/128 converged, 9,685 applied, 12,299 stale, no missing baseline/overflow/backpressure; virtual accepted-view P99 delay 133.333 ms. No new wall-clock capacity/RSS claim, no unexpected crash recovery or actual network reconnect.

## Supervised intentional hard-stop profile (ADR-127)

Linux x86_64 shared host, Rust 1.85.1 release, Node 24.22.3. One owned server and two sequential native clients, exactly one injected and OS-confirmed hard stop of the first client after its checked final view before its final application ACK. Fresh view after three virtual suspended ticks, no state retained on the client. Strict tests compare exact protocol counts with the graceful replacement. Timings include startup, supervisor stop/replace, and teardown; unpaced, not network latency or reconnect downtime.

| Active ticks | Confirmed forced stop | Full | Delta | Client→server bytes | Server→client bytes | Whole profile ms |
|---|---:|---:|---:|---:|---:|---:|
| 31 + 35 | 1 | 5 | 61 | 3,152 | 4,521 | 14.254 |
| 1,799 + 1,801 | 1 | 212 | 3,388 | 171,128 | 242,940 | 159.313 |

Repeated the existing 128/10,000 virtual impairment regression in both layouts: 180 virtual ticks, 128/128 converged, 9,685 applied, 12,299 stale, no missing baseline/overflow/backpressure, virtual accepted-view P99 delay 133.333 ms. No new capacity wall-clock/RSS claim, uncontrolled crash handling, physical network or reconnect acceptance.

## In-flight input recovery profile (ADR-128)

Linux x86_64 shared host, Rust 1.85.1 release, Node 24.22.3. One owned server and two successive native clients. First client sends its final input but never applies its resulting full/delta snapshot. Supervisor confirms the server generated the full expected record span, withholds that one record, stops the owned first child, then resumes the same world with a fresh replacement. Counts are independently checked, not network measurements. Timings include startup, replacement and teardown; unpaced.

| Active tick segments | Client-applied views | Full / delta produced | Withheld bytes | Client→server bytes | Server-produced bytes | Whole profile ms |
|---|---:|---:|---:|---:|---:|---:|
| 17 + 35 | 51 | 5 / 47 | 91 | 2,480 | 3,597 | 14.975 |
| 1,799 + 1,801 | 3,599 | 212 / 3,388 | 66 | 171,128 | 242,940 | 173.354 |

The 128/10,000 virtual impairment regression again converged 128/128 in both layouts, 180 virtual ticks, 9,685 applied, 12,299 stale, zero missing baseline/overflow/backpressure, P99 virtual accepted-view delay 133.333 ms. No new capacity wall-clock/RSS result or actual network reconnect claim.

## Native server checkpoint restart profile (ADR-129)

Linux x86_64 shared host, Rust 1.85.1 release, Node 24.22.3. At 9,999 persisted entities plus one ephemeral player, the source publishes a 329,999-byte tick-4 checkpoint, advances live state to tick 6, then the supervisor confirms one hard stop. A fresh process restores tick 4 and publishes tick 5 after fresh admission and one vehicle movement; all static objects and NPC spatial fields remain unchanged, old sessions and lease owners are discarded. Source/pending bytes remain exact. Observed whole unpaced profile 32.212 ms including both process startups, file publication/sync, stop, recovery, report validation and teardown of native processes; not production failover downtime or database performance. Source checkpoint SHA-256: `a7734fc250a10cf2226f0f5c8cb9d0c1ad4f93fae60662633d516c23f8826a07` (observation, not signature). Two unpersisted ticks intentionally lost; pending file is a constructed incomplete fixture, not a real disk-write crash. The existing 128/10,000 virtual impairment rerun remained 128/128 converged per layout, virtual P99 133.333 ms, zero baseline misses/pressure. No new paced capacity or physical network measurement, Windows or power-loss guarantee.

## Combined population checkpoint profile (ADR-130)

Linux x86_64 shared host, Rust 1.85.1 release, `population_profile -- 128 10000`, four dimensions, 9,872 original objects and 128 admitted characters with one committed movement each. One manual 329,932-byte `.flwc` file; all 128 saved positions and dimensions verified on fresh readmission above original ID high-water, each new input sequence initially zero. Measured capture 3.975 ms, exclusive publish 5.396 ms, bounded file read + fresh restore 9.969 ms, 128 matching admissions 0.166 ms, first unpaced replication tick 6.529 ms (128 full views, 1,643,136 encoded bytes, no backpressure). The single local sample is not a percentile, sustained tick guarantee, remote login or database/production failover benchmark. Existing 128/10,000 virtual impairment again converged 128/128 per layout, P99 virtual delay 133.333 ms, zero missing baseline/pressure. No new paced capacity/RSS or physical network result.

## Scoped character lifecycle profile (ADR-131)

Linux x86_64 shared host, Rust 1.85.1 release, `population_profile -- 128 10000 --logout-cycle`. 128 active original players permanently log out and all become reserved offline records, 9,872 objects remain; two separate `.flwc` files (329,932 bytes each) explicitly published with exact position/dimension preservation. One local sample: 128 logout transitions 0.184 ms; first capture 3.740 ms, publish 5.402 ms, read/restore 9.267 ms, 128 matching admissions 0.169 ms, first unpaced tick 5.657 ms (128 full views, 1,643,136 encoded bytes, zero backpressure); after scoped shutdown, second read/restore 9.223 ms and 128 matching admissions 0.187 ms, fresh IDs above second saved high-water. No production database/login latency, automatic disk durability or sustained tick claim. Full-capacity virtual impairment repeated: 128/128 converged per layout, P99 virtual delay 133.333 ms, zero missing baseline/pressure. No new paced capacity or physical network measurement.

## Background population checkpoint profile (ADR-132)

Linux x86_64 shared host, Rust 1.85.1 release; `population_periodic_profile -- 90 30` and `-- 300 30`, each with 128 original synthetic clients, 9,872 objects and one initial input per client, 30 Hz pacing and an immutable combined background checkpoint every 30 ticks. Local consumer decodes and acknowledges snapshots; no sockets. Each latest revision restored and all saved positions/dimensions verified. Tick work includes capture on due ticks, not background encoding/publication completion.

| Ticks | Layout | P50 / P95 / P99 (ms) | Max (ms) | Overruns | Produced encoded bytes | Applied views | Written / skipped |
|---:|---|---|---:|---:|---:|---:|---:|
| 90 | distributed | 3.553 / 8.128 / 37.667 | 37.667 | 1 | 1,172,190 | 11,473 | 3 / 0 |
| 90 | clustered | 6.763 / 8.218 / 22.632 | 22.632 | 0 | 2,064,640 | 11,510 | 3 / 0 |
| 300 | distributed | 3.763 / 4.944 / 7.277 | 21.744 | 0 | 2,166,750 | 38,359 | 10 / 0 |
| 300 | clustered | 7.065 / 11.432 / 24.698 | 36.633 | 1 | 3,059,200 | 38,393 | 10 / 0 |

All four runs observed 128/128 clients with zero backpressure; each checkpoint 329,932 bytes. Latest offline read/restore and roster verification for the 300-tick pair took 13.838/12.771 ms (single samples). Whole child peak RSS 75,416 KiB for the sequential 300-tick layout pair, including synthetic clients and worker, measured using Linux child rusage, not a memory trend. The short 90-tick distributed P99 exceeds the requested 25 ms target; the longer pair still has one clustered deadline overrun. These finite, lightly moving local profiles are not sustained capacity acceptance, real wire bandwidth or replication latency. The separate virtual 5% loss/0–250 ms delay regression converged 128/128 per layout, virtual accepted-view P99 133.333 ms, no missing baseline or pressure; no combined impairment plus paced persistence or physical network claim.

## Repeated moving full-capacity profile (ADR-133 verification)

2026-11-30, shared Linux x86_64 host, Rust 1.85.1 release, `paced_profile -- 600 1024 --fixed-input --oscillating --phases`; 128 original clients and 10,000 entities per layout, independent fixed 30 Hz input clock, no disk checkpoints, no aggregate output or keyframe byte cap in this run. Existing fixed-memory histogram upper bounds are rounded up to 100 µs.

| Metric | Distributed | Clustered |
|---|---:|---:|
| Tick work P50 / P95 / P99 upper bounds (ms) | 1.0 / 1.3 / 2.7 | 7.3 / 10.3 / 17.6 |
| Max work (ms) / deadline overruns | 15.736 / 0 | 71.682 / 2 |
| Worst complete 300-tick P99 bound (ms) | 2.7 | 24.8 |
| Applied-view delay P50 / P95 / P99 bounds (ms) | 1.5 / 2.1 / 3.5 | 4.8 / 8.9 / 16.0 |
| Applied views / matched latency samples | 76,672 / 76,672 | 76,794 / 76,794 |
| Encoded upstream bytes / observed downstream bytes | 3,069,952 / 4,590,514 | 3,071,904 / 70,616,501 |
| Observed downstream MiB/s (derived from elapsed) | 0.219 | 3.350 |
| Offered / submitted / host-accepted movement inputs | 76,800 / 76,800 / 76,672 | 76,800 / 76,800 / 76,800 |
| Run elapsed (ms) | 19,967 | 20,105 |

All 128 clients observed views, zero missing baselines, queue backpressure or stale views in both layouts. Maximum view membership 10 distributed and 512 clustered. Dense slow ticks 507 and 569 spent 67.079 and 60.055 ms respectively in measured replication phase (wall-clock attribution, not proof of CPU or preemption cause); dense 3 ticks at least 25 ms. The process peak child RSS was 74,784 KiB across the sequential pair including host and synthetic clients, measured via Linux child rusage. Not a memory trend, network bandwidth or RTT measurement; no combined checkpoint/moving load or 72-hour soak. Both finite overall and 300-tick window P99 bounds met the target, but the dense deadline overruns and earlier failures keep sustained acceptance open. Separate virtual 5% loss/0–250 ms jitter regression converged 128/128 per layout; virtual accepted-view P99 133.333 ms, no baseline misses or pressure.

## Combined native process restart profile (ADR-134)

Linux x86_64 shared host, Rust 1.85.1 release / Node 24.22.3. Five separate full-capacity original runs (128 characters, 9,872 non-player records). Each captures at tick 4 with 43 active, 43 suspended and 42 offline characters; source advances to tick 6, creates an incomplete pending fixture and is stopped once by its own supervisor. A fresh process restores only tick 4, verifies exact positions and dimensions, creates 128 fresh full views at tick 5, commits 128 new inputs at tick 6 and writes a fresh recovered manual file after shutdown. All 9,872 non-player records remain identical aside from the fenced vehicle generation; source and pending bytes remain exact. Two unpersisted source ticks and one queued input per active client intentionally not recovered.

Each saved and recovered file was 329,932 bytes; the source SHA-256 was identical in all five runs (`39f329ba5feae606fe34522af0ff78eed5958dfca8fb6fc8074024101b588259`, observation not signature). Whole-run unpaced times 141.337, 94.164, 118.342, 94.260 and 90.924 ms, median 94.260 ms. Includes fixture preparation, native process startups, file publication/sync, hard stop, validation and recovery, not production downtime, actual disk-loss crash, or a recovery percentile/guarantee. No new sustained capacity or physical network measurements. Separate full-capacity virtual impairment repeated 128/128 convergence per layout, virtual accepted-view P99 133.333 ms, zero baseline misses or pressure.

## Moving population checkpoint phase profile (ADR-135)

2026-11-30, shared Linux x86_64 host, Rust 1.85.1 release. `paced_profile -- 600 1024 --fixed-input --oscillating --population-checkpoints --phases`: 128 original clients, 10,000 entities, 30 Hz, combined background capture every 30 ticks, no aggregate/keyframe cap. Fixed histograms report upper bounds rounded up to 100 µs.

| Metric | Distributed | Clustered |
|---|---:|---:|
| Tick work P50/P95/P99 (ms, upper bounds) | 1.0 / 2.3 / 9.4 | 6.5 / 8.9 / 14.2 |
| Work max (ms), ticks ≥25 ms, overruns | 15.273, 0, 0 | 29.093, 1, 0 |
| Worst complete 300-tick P99 bound (ms) | 9.6 | 16.1 |
| Local applied-view delay P50/P95/P99 (ms, bounds) | 1.6 / 2.8 / 7.9 | 4.4 / 8.2 / 11.3 |
| Applied / matched latency samples | 76,695 / 76,695 | 76,790 / 76,790 |
| Encoded upstream / observed downstream bytes | 3,069,984 / 4,563,515 | 3,071,808 / 74,049,417 |
| Observed downstream MiB/s (derived) | 0.218 | 3.536 |
| Offered / submitted / host-accepted / applied inputs | 76,800 / 76,800 / 76,800 / 68,015 | 76,800 / 76,800 / 76,672 / 71,230 |
| Checkpoint hook P50/P95/P99 bound (ms, all 600 ticks) | 0.1 / 0.1 / 0.2 | 0.1 / 0.1 / 0.3 |
| Actual typed-copy P50/P95/P99 bound (ms, 20 samples) | 0.1 / 0.3 / 0.8 | 0.2 / 0.4 / 1.2 |
| Hook max / typed-copy max (ms) | 6.181 / 0.706 | 1.172 / 1.142 |
| Written/verified / busy+limit skips | 20 / 20 / 0 | 20 / 20 / 0 |
| Total checkpoint bytes | 6,598,640 | 6,598,640 |
| Final roster exact comparison / same-tick client positions | yes / 23 | yes / 118 |
| Fresh readmission full views | 128 | 128 |
| Latest catalog read + decode + host restore (ms, single sample) | 16.643 | 15.863 |
| Elapsed scheduler (ms) | 19,967 | 19,973 |

All 128 clients observed a view, zero missing/stale views or queue backpressure, all 40 revisions validated, latest tick 600 in both layouts. Position comparison uses only locally observed snapshots from the exact saved tick; shutdown may close before the last queued frame is consumed. Two hook/copy histograms overlap unattributed work and are not additive; the hook maximum may include scheduling delay. Whole-child peak RSS 76,912 KiB across the sequential pair including host, synthetic clients, worker and post-run verification, measured via Linux child rusage. No RSS trend, disk-completion latency, causal overhead comparison, actual network throughput or RTT. Dense work exceeded 25 ms once but stayed within scheduler deadlines; earlier repeats missed targets. This finite combined profile does not establish 72-hour soak/performance or production recovery acceptance.

### Longer capped moving population repeat

Same shared host and tested code with `paced_profile -- 1800 1024 --output-budget 262144 --keyframe-budget 128370 --fixed-input --oscillating --population-checkpoints --phases` (about one real minute per layout), 60 revisions of 329,932 bytes/each layout.

| Metric | Distributed | Clustered |
|---|---:|---:|
| Work P50/P95/P99 bound (ms) | 1.0 / 2.3 / 20.3 | 6.4 / 9.1 / 15.4 |
| Maximum work (ms), ticks ≥25 ms, overruns | 55.503, 14, 6 | 70.891, 7, 4 |
| Worst 300-tick P99 bound (ms), failed windows/6 | 30.3, 2 | 26.8, 1 |
| Local applied-view P50/P95/P99 bound (ms) | 1.6 / 3.0 / 20.2 | 4.3 / 8.0 / 11.4 |
| Applied views / matched delays | 230,272 / 230,272 | 229,640 / 229,640 |
| Encoded upstream / observed downstream bytes | 9,213,952 / 14,260,539 | 9,203,840 / 228,512,046 |
| Observed downstream MiB/s (derived) | 0.226 | 3.619 |
| Offered/submitted/host-accepted/applied inputs | 230,400/230,400/230,400/228,497 | 230,400/230,400/230,400/229,185 |
| Peak aggregate / keyframe bytes per tick | 35,986 / 35,986 | 236,745 / 128,370 |
| Aggregate / keyframe deferrals | 0 / 0 | 0 / 756 |
| Maximum first view tick / delivery gap / final age | 1 / 1 / 1 | 13 / 1 / 1 |
| Hook P50/P95/P99 bound (ms) | 0.1 / 0.1 / 0.3 | 0.1 / 0.1 / 0.4 |
| Actual copy P50/P95/P99 bound (ms, 60 samples) | 0.2 / 1.0 / 2.4 | 0.3 / 0.7 / 1.3 |
| Hook max / copy max (ms) | 4.572 / 2.342 | 1.305 / 1.289 |
| Written/verified / skips | 60 / 60 / 0 | 60 / 60 / 0 |
| Final roster parity / same-tick client positions | yes / 0 | yes / 124 |
| Fresh recovered full views | 128 | 128 |
| Latest read/decode/restore (ms, single sample) | 17.636 | 20.556 |
| Scheduler elapsed (ms) | 60,234 | 60,209 |

Both 128/128 views observed, zero missing baselines/stale views/backpressure, final captured tick 1800, all 120 files verified. Whole pair peak child RSS 77,248 KiB. All budget peaks respected; the dense cap defers initial full views. Both overall P99 bounds meet target but three complete windows fail and ten deadline overruns occur. Slow distributed work was largely in index/replication wall-clock phases (e.g. tick 76: 26.713/25.265 ms); dense slow work primarily replication (tick 831: 50.076 ms). Do not infer CPU or storage causality from elapsed phase attribution or compare the two runs as controlled overhead experiments. Separate full-capacity virtual 5% loss/0–250 ms jitter regression again converged 128/128 both layouts, virtual P99 133.333 ms, zero missing baselines/pressure. Stable 30 Hz/72-hour acceptance and physical network tests remain open.

## Compact spatial cell sorting comparison (ADR-136)

2026-11-30, shared Linux x86_64 host, Rust 1.85.1 release. Copied the exact parent (`71d08d7`) release host profile executable before editing, rebuilt with the packed cell key, and alternated before/after, after/before, before/after for each policy (`host_profile -- 300 eager`, `-- 300 1024`). Each of the 12 process runs covers both 128/10,000 layouts. The table is the median of three per-run percentile measurements, **not** a pooled percentile; wall-clock unpaced tick/phase work, consumer encode/decode outside measurement.

| Policy / layout | Index P50 before→after (µs) | Index P95 before→after | Index P99 before→after | Tick P99 before→after |
|---|---:|---:|---:|---:|
| eager / distributed | 407 → 245 | 707 → 409 | 1,431 → 668 | 1,773 → 781 |
| eager / clustered | 230 → 146 | 426 → 263 | 572 → 473 | 8,531 → 9,421 |
| 1,024 / distributed | 410 → 245 | 646 → 427 | 798 → 538 | 1,502 → 785 |
| 1,024 / clustered | 238 → 148 | 385 → 259 | 437 → 686 | 9,727 → 12,090 |

All three after index P50 samples are lower than all three before samples in each policy/layout; 36.5–40.2% reduction of median index P50. Dense tail timing varies and dense overall tick P99 worsened in these medians; do not claim a universal or causal end-to-end improvement. Worst after dense tick was 51.752 ms (adaptive). Exact deterministic totals across all six runs per policy/layout, including per-client min/max, full-frame/delta maxima and upstream bytes, independently compared. All had 128 full snapshots and zero backpressure; upstream 1,536,000 bytes/layout. Distributed both policies 2,418,275 downstream bytes, 39,899 upserts, zero removals. Dense eager 54,347,719 downstream bytes, 2,085,679 upserts, 98,118 removals; adaptive 40,252,819 bytes, 1,521,883 upserts, 98,118 removals. Aggregate parity does not prove exact individual frames; existing full-scan and shared-query exact-state tests independently constrain correctness. No wire, actual network or long-term acceptance.

One additional sequential before/after moving test with the exact parent and rebuilt `paced_profile -- 600 1024 --fixed-input --oscillating --population-checkpoints --phases`:

| Metric | Distributed before→after | Clustered before→after |
|---|---:|---:|
| Work P50/P95/P99 bounds (ms) | 1.0/1.4/2.2 → 0.9/1.8/7.5 | 6.4/9.6/12.1 → 6.4/8.7/11.7 |
| Index P50/P95/P99 bounds (ms) | 0.7/0.9/1.3 → 0.5/0.9/5.4 | 0.4/0.6/1.1 → 0.3/0.5/0.8 |
| Work max (ms) / overruns | 5.503/0 → 22.813/0 | 21.225/0 → 87.620/1 |
| Worst 300-tick P99 bound (ms) | 3.1 → 7.5 | 13.7 → 15.6 |
| Local applied-view P99 bound (ms) | 2.9 → 8.2 | 10.1 → 11.0 |
| Applied views | 76,672 → 76,695 | 76,786 → 76,785 |
| Observed downstream bytes | 4,588,564 → 4,516,990 | 72,555,603 → 77,188,409 |
| Submitted / applied movement | 76,800/69,074 → 76,800/66,154 | 76,800/69,108 → 76,672/76,288 |
| Checkpoints written/verified | 20/20 → 20/20 | 20/20 → 20/20 |
| Latest/final roster parity / fresh recovered full views | yes/128 → yes/128 | yes/128 → yes/128 |

All four layouts observed 128/128 clients, zero missing/stale views or queue backpressure, respectively 0/23 and 114/113 exact same-tick client position matches (coverage not inferred). Different wall-clock input application counts explain why this is not deterministic byte parity or a controlled timing improvement. Combined cumulative child peak RSS 76,992 KiB over both sequential processes, not per-version RSS or memory trend. The after dense tick 4 measured 85.430 ms in replication; earlier/new shared-host tails remain unstable, despite all overall and complete-window P99 bounds in this specific pair meeting 25 ms. No real network/production durability or sustained capacity acceptance.

After the comparisons Clippy required explicit precedence parentheses on the packed key expression (no semantic change). Reran the complete tests/build and both 300-tick deterministic profiles on that final source. Exact aggregate signatures remained identical. Final-source index P50/P95/P99 µs: eager distributed 350/416/548, clustered 133/202/325; adaptive distributed 238/301/521, clustered 149/246/1,468. Tick P99 1.034/8.650 ms eager, 1.008/27.070 ms adaptive, dense adaptive maximum 69.844 ms; the final dense P99 misses the target. Separate full-capacity virtual 5% loss/0–250 ms jitter regression remained at 128/128 convergence per layout and virtual accepted-view P99 133.333 ms, zero baseline misses/pressure. These local results justify the compact index optimization only, not stable whole-system timing.

## Fused confirmed-only staging comparison (ADR-137)

2026-11-30, shared Linux x86_64, Rust 1.85.1 release. Preserved exact parent (`17c54b1`) release executable, alternated old/new and new/old order over four pairs of `host_profile -- 300 1024` (both 128/10,000 layouts per process). Median of four per-run percentile values, not pooled percentiles; original unpaced deterministic movement, immediate ACK, encoded consumer outside tick timing.

| Metric | Distributed before→after (µs) | Clustered before→after (µs) |
|---|---:|---:|
| Tick P50 | 376 → 371 | 5,451.5 → 5,112.5 |
| Tick P95 | 604.5 → 597 | 6,958.5 → 6,983.5 |
| Tick P99 | 801.5 → 1,768 | 12,078 → 10,951.5 |
| Replication P50 | 104 → 100.5 | 5,240 → 4,928.5 |
| Replication P95 | 197 → 192.5 | 6,716 → 6,683.5 |
| Replication P99 | 326.5 → 358.5 | 11,886.5 → 10,716 |

Median dense replication P50 falls 5.9%; median whole-process CPU (both layouts incl. consumer) 1,958.673→1,894.968 ms, 3.3% lower, but one paired CPU result regressed. Maximum after dense wall-clock tick 99.614 ms; distributed tick P99 median regressed. One eager control pair (which does not use the changed path) measured dense replication P50 3,724→3,796 µs, P99 5,508→14,044 µs and total process CPU 1,404.622→1,567.039 ms, illustrating shared-host variation. No stable/causal speedup claim.

Independent comparison of exact aggregate encoded/event signatures (including per-client min/max and frame maxima) passed for all ten process runs. Adaptive distributed 2,418,275 downstream bytes, 39,899 upserts, 0 removals; dense 40,252,819 bytes, 1,521,883 upserts, 98,118 removals. Eager control dense 54,347,719 bytes, 2,085,679 upserts, 98,118 removals; distributed identical to adaptive. Every layout 1,536,000 upstream bytes, 128 full frames and zero queue backpressure. Separate independent map/full-sort unit tests check the fused staged state, exact costs, choices/ages, signed-zero retention and atomic full-frame rejection; aggregate comparison alone is not individual-frame parity. No actual wire or sustained timing acceptance.

Two additional moving/population-persistence comparisons with `paced_profile -- 600 1024 --fixed-input --oscillating --population-checkpoints --phases`, sequential before/after then after/before. The first pair completed successfully, but the captured console output for that pair was truncated; independently observed values: before distributed/dense work P99 bounds 3.5/10.3 ms and zero overruns; after dense 12.6 ms, max 72.713 ms and three overruns, after distributed max 27.096 ms and zero overruns (worst 300-tick P99 bound 17.7 ms). Confirmed dense 20/20 files verified in both and 128 fresh recovered views. Combined first-pair cumulative child peak RSS 77,140 KiB. No missing metrics are inferred; the reverse-order repeat below retains full selected evidence.

| Metric (reverse-order pair) | Distributed before→after | Clustered before→after |
|---|---:|---:|
| Work P50/P95/P99 bounds (ms) | 0.9/3.5/13.8 → 0.8/4.2/16.0 | 6.4/9.0/13.6 → 6.1/9.2/17.7 |
| Replication P50/P95/P99 bounds (ms) | 0.2/0.6/2.5 → 0.2/0.8/3.5 | 5.9/8.2/13.2 → 5.7/8.4/15.4 |
| Work max (ms) / overruns | 29.917/0 → 48.327/1 | 74.702/2 → 130.902/1 |
| Worst 300-tick work P99 bound (ms) | 17.0 → 27.0 | 21.3 → 20.4 |
| Local applied-view P50/P95/P99 bounds (ms) | 1.4/4.1/16.9 → 1.4/5.0/19.7 | 4.3/8.3/12.8 → 4.3/8.2/15.3 |
| Applied views / observed downstream bytes | 76,672/4,536,289 → 76,687/4,762,694 | 76,800/77,163,297 → 76,800/75,989,999 |
| Submitted / applied movement inputs | 76,800/66,971 → 76,800/75,889 | 76,672/76,288 → 76,800/74,484 |
| Checkpoints written/verified | 20/20 → 20/20 | 20/20 → 20/20 |
| Latest/final roster parity / fresh recovered full views | yes/128 → yes/128 | yes/128 → yes/128 |

All four layouts in this repeat saw 128 full initial views, no missing/stale snapshots or host/ingress backpressure; exact same-tick client position coverage 0→15 distributed and 128→128 dense. Combined cumulative child peak RSS 76,992 KiB for both processes, not per-version memory. Both overall P99 values meet 25 ms but the after distributed 300-tick window fails and the after dense replication max was 100.050 ms (one histogram overflow); 57 dense local applied-view delays exceeded 100 ms. Differing input counts, local scheduler timing and system load prevent causal throughput comparison. Separate full-capacity virtual 5% loss/0–250 ms regression again converged 128/128 per layout, virtual accepted-view P99 133.333 ms, zero missing baseline/pressure. No physical network or stable 30 Hz/72-hour acceptance.

### Replication subphase attribution (ADR-138, 2026-11-30)

Linux x86_64 shared host, Rust 1.85.1 release; `paced_profile 600 1024 --fixed-input --oscillating --population-checkpoints --phases`, sequential distributed/clustered layouts, 128 players and 10,000 entities each. Per-tick elapsed sums across observers, not individual-observer percentiles. Bounds in ms, exact maxima; 600 samples each except view latency (76,672/76,790 matched, zero unmatched). Additional opt-in clocks change profiling overhead; no controlled before/after comparison.

| Metric | Distributed P50/P95/P99 | Clustered P50/P95/P99 | Max distributed/clustered (ms) |
|---|---:|---:|---:|
| Tick work | 0.9 / 3.3 / 13.7 | 6.6 / 10.6 / 20.7 | 28.851 / 72.574 |
| Replication | 0.3 / 0.6 / 1.8 | 6.1 / 9.5 / 16.8 | 13.383 / 68.663 |
| Relevance | 0.2 / 0.4 / 1.3 | 3.8 / 5.6 / 7.6 | 11.148 / 17.437 |
| Staging | 0.1 / 0.1 / 0.2 | 1.2 / 1.8 / 6.8 | 0.832 / 43.219 |
| Selection | 0.1 / 0.1 / 0.1 | 0.7 / 1.1 / 2.7 | 0.171 / 4.496 |
| Frame/history | 0.1 / 0.1 / 0.2 | 0.4 / 0.6 / 3.2 | 0.662 / 6.014 |
| Enqueue | 0.1 / 0.1 / 0.1 | 0.1 / 0.1 / 0.2 | 0.164 / 0.305 |
| Replication residual | 0.1 / 0.2 / 0.4 | 0.1 / 0.2 / 0.4 | 0.997 / 2.733 |
| Local tick-start-to-applied-view | 1.4 / 4.2 / 16.2 | 4.3 / 8.5 / 15.6 | 29.643 / 73.085 |

Both complete 300-tick windows per layout meet P99 target; worst window bounds 18.8/20.8 ms. Work ≥25 ms: 1/3; actual overruns: 0/2. Clustered slow tick 214: replication 68.663 ms, of which relevance 16.762, staging 43.219, selection 2.453, frame 3.287, enqueue 0.206 and residual 2.733 ms (rounded separately). Staging includes the fused candidate collection and mandatory admission, not just copying. These elapsed samples do not establish which CPU operation or system scheduling event caused the outlier.

Both layouts: 128 full initial views, 0 missing/stale, 0 host/ingress backpressure; upstream encoded bytes 3,069,952/3,071,840, downstream 4,416,464/75,866,326, elapsed 19,967/20,101 ms. 76,800 offered and submitted each, 62,190/74,115 applied movement inputs. Each layout verified 20/20 checkpoints (6,598,640 bytes) and exact final roster, 128 fresh recovered views; exact same-tick observed client position samples 0/118. Whole child peak RSS 77,084 KiB across both layouts including consumer/worker, not a memory trend. These are local logical bytes and applied-view delays, not wire bandwidth or RTT. Stable sustained tick capacity and physical network acceptance remain open.

Separate virtual impairment regression repeated convergence of 128/128 per layout with virtual accepted-view P99 133.333 ms at 5% periodic loss and 0–250 ms jitter, duplicates/reordering, zero missing baselines and queues overflowing. This is not the combined paced persistence test or a physical network measurement.

### Tick-local relevant-state allocation reuse (ADR-139)

2026-11-30, shared Linux x86_64 host, Rust 1.85.1 release. Preserved exact ADR-138 parent `ee1217c` executable; two separate experiments, each with four alternating before/after, after/before, before/after, after/before `host_profile -- 300 1024` pairs, both layouts at 128/10,000. First candidate recycled one retired-history allocation per adaptive replica. All deterministic signatures matched but median dense P50 and whole-process CPU regressed; discarded rather than retaining extra per-peer memory. Second candidate reuses just one exact-capacity cleared temporary relevant-state allocation per tick query, with no change to staging output allocation. Pointer-identity tests show actual reuse in a dense two-replica query, independent advertised storage, exact signed-zero bits, and no dense-capacity transfer to a sparse/eager observer. The buffer may be released or transferred into a full frame, so no universal allocation-count claim.

Median of four individual unpaced runs per version (not pooled percentiles), µs except process CPU in ms. CPU includes both layouts and consumer codec work; tick measurement excludes consumer encode/decode. The two experiments have independent baselines and should not be compared as controlled equivalents.

| Experiment and metric | Before | After |
|---|---:|---:|
| Rejected retired-history: dense work P50/P95/P99 | 5,984.5 / 9,208 / 24,241 | 6,321 / 9,186.5 / 24,771 |
| Rejected: dense replication P50 | 5,652 | 5,991.5 |
| Rejected: process CPU | 2,271.784 | 2,370.348 |
| Retained tick-query: distributed work P50/P95/P99 | 475 / 649.5 / 895.5 | 407 / 628 / 825 |
| Retained tick-query: dense work P50/P95/P99 | 5,190 / 7,752.5 / 16,484 | 5,287 / 7,213 / 13,259 |
| Retained: dense replication P50/P95/P99 | 4,944 / 7,486 / 14,210 | 5,048.5 / 6,819 / 11,955 |
| Retained: process CPU | 2,036.616 | 1,961.154 |

Rejected CPU pairs (ms): 2,421.003→2,499.712; 2,278.526→2,528.261; 2,265.041→2,240.984; 2,070.665→2,233.691. Retained CPU pairs: 2,106.107→1,916.742; 1,967.124→1,923.057; 1,872.181→1,999.251; 2,113.657→2,075.926. Median retained CPU 3.7% lower but one pair regressed; dense replication P50 2.1% higher; worst dense work before/after 59.408/74.735 ms. No consistent causal speedup. Across all sixteen processes, each layout had identical event/encoded-byte/limit signatures: distributed 39,899 upserts, 0 removals, 2,418,275 downstream bytes; dense 1,521,883 upserts, 98,118 removals, 40,252,819 downstream bytes. Both had 128 full frames, 1,536,000 upstream bytes and zero backpressure. Whole child peak RSS (all eight processes of retained experiment) 8,576 KiB; not per-version RSS or growth evidence.

One sequential exact-parent/retained candidate pair also ran `paced_profile 600 1024 --fixed-input --oscillating --population-checkpoints --phases` in both layouts. All percentile values are histogram upper bounds (ms), maxima exact, and timings include instrumentation and scheduling.

| Metric | Distributed before → after | Clustered before → after |
|---|---:|---:|
| Tick work P50/P95/P99 | 0.9/1.4/3.8 → 0.9/3.8/14.2 | 6.8/10.1/19.1 → 6.0/9.6/14.2 |
| Tick work max | 33.342 → 55.330 | 50.461 → 30.017 |
| Relevance P50/P95/P99 | 0.2/0.3/0.7 → 0.2/0.5/1.3 | 4.2/6.0/8.2 → 3.6/5.0/8.5 |
| Staging P50/P95/P99 | 0.1/0.1/0.2 → 0.1/0.1/0.3 | 0.8/1.7/6.1 → 0.8/1.2/4.5 |
| Staging max | 1.710 → 0.691 | 15.481 → 5.377 |
| Local tick-start-to-applied-view P99 | 5.3 → 17.2 | 14.2 → 11.5 |
| Deadline overruns | 1 → 1 | 2 → 0 |
| Downstream encoded bytes | 4,530,489 → 4,711,889 | 74,983,117 → 72,074,524 |
| Applied movement | 66,751 → 73,879 | 72,895 → 68,311 |
| Checkpoints verified | 20 → 20 | 20 → 20 |

All eight complete 300-tick windows meet P99 target. All four layouts: 128 full initial views, all 128 fresh recovered views and exact final roster, zero missing/stale views and host/ingress backpressure. One closed submission in candidate dense at termination. Actual input application, byte totals and client position coverage (0/128→0/125 exact same-tick matches) differ with wall-clock scheduling; not deterministic parity or causal comparison. Peak child RSS 77,228 KiB across both processes including client consumer/checkpoint worker; whole process CPU 7,606.399→7,580.032 ms; no memory trend. No physical network or sustained 30 Hz/72-hour acceptance.

Final separate virtual impairment profile with 128 players and 10,000 entities per layout (5% periodic loss, jitter 0–250 ms, duplicates/reordering): all 128 converge in both layouts, virtual accepted-view P99 133.333 ms, no missing baseline or pressure. This is not a physical network or combined paced impairment measurement.

### Bounded resident-memory sampling and extended paced persistence (ADR-140)

2026-11-30, shared Linux x86_64 environment (9 available logical processors reported by `nproc`; CPU model unavailable from `lscpu`), Rust 1.85.1 release. `paced_profile 3600 1024 --fixed-input --oscillating --population-checkpoints --phases --memory`, 128 original synthetic players and 10,000 entities in each sequential layout. One second RSS samples on a separate local thread; no retained sample transcript. Both layout runs use the same process, so the clustered layout can inherit allocator state from the distributed one. Timing values below are histogram percentile upper bounds (ms), maxima exact. Process RSS is approximate Linux `VmRSS`, includes synthetic consumer and worker, not a per-server or allocator measurement.

| Metric | Distributed | Clustered |
|---|---:|---:|
| Tick work P50/P95/P99 (ms) | 0.9 / 1.5 / 4.6 | 6.4 / 9.9 / 14.1 |
| Tick work max (ms) | 34.482 | 59.000 |
| Work ≥25 ms / deadline overruns | 3 / 1 | 10 / 5 |
| Complete 300-tick windows meeting P99 target | 12 / 12 | 12 / 12 |
| Worst 300-tick P99 bound (ms) | 18.0 | 19.0 |
| Relevance P50/P95/P99 (ms) | 0.2 / 0.3 / 0.7 | 3.9 / 6.3 / 9.4 |
| Staging P50/P95/P99 (ms) | 0.1 / 0.1 / 0.2 | 0.8 / 1.3 / 3.7 |
| Local tick-start-to-applied-view P50/P95/P99 (ms) | 1.4 / 2.8 / 6.3 | 4.3 / 8.0 / 11.5 |
| Encoded upstream / downstream bytes | 18,429,952 / 28,231,339 | 18,432,000 / 453,790,650 |
| Downstream encoded MiB/s (aggregate, not wire) | 0.224 | 3.600 |
| Checkpoints verified / expected | 120 / 120 | 120 / 120 |
| Valid / unavailable RSS samples | 120 / 0 | 121 / 0 |
| First / last / sampled max RSS (KiB) | 3,376 / 7,984 / 7,984 | 6,824 / 77,916 / 77,916 |
| First window 0 (10 samples), RSS min/max (KiB) | 3,376 / 7,928 | 6,824 / 77,668 |
| Last observed window index / valid samples | 11 / 10 | 12 / 1 |
| Last observed window, RSS min/max (KiB) | 7,972 / 7,984 | 77,916 / 77,916 |

Last valid timestamp 119,047/120,050 ms; elapsed host loop 120,002/120,220 ms. Distributed last observed window spans 110,046–119,047 ms; clustered last observed window contains only one sample, so it cannot establish a stable late-window range. Initial warm-up, retained history and allocator behavior can influence these measurements; RSS numbers alone cannot localize allocations or establish cause. Peak here is sampled maximum, not OS high-water; no claim of leak absence. All 240 checkpoints verified (39,591,840 bytes per layout); final roster exact, 128 fresh recovered views each, same-tick matching client positions 0/128; 460,800 offered/accepted movement inputs each, 446,337/452,578 applied. Applied-view clock coverage 460,672/460,800, zero unmatched, missing or stale, zero host/ingress backpressure. Dense sent 153 complete frames (distributed 128), not assumed a defect; no real link or packet-loss impairment in this paced run. All observed P99 windows meet 25 ms but six deadline overruns remain; 72-hour, isolated-process memory, Windows RSS and physical network acceptance are not reached.

Separate 128/10,000 virtual impairment profile repeated 128/128 client convergence in both layouts with 5% periodic loss, 0–250 ms jitter, duplicates and reordering; accepted-view virtual P99 133.333 ms, zero missing baselines and queue pressure. No combined paced impairment or physical network claim.

### Isolated layout memory and extended paced persistence (ADR-141)

2026-11-30, shared Linux x86_64 environment, Rust 1.85.1 release. Two separate fresh invocations of `paced_profile 3600 1024 --fixed-input --oscillating --population-checkpoints --phases --memory --layout distributed` and `... --layout clustered`, sequential rather than concurrent. Exactly one layout appears in each report. 128 original players and 10,000 entities per invocation. No allocator carryover from the other layout, but RSS includes host, synthetic consumer and worker. Percentile values are histogram upper bounds (ms), maxima exact, RSS approximate sampled KiB.

| Metric | Distributed | Clustered |
|---|---:|---:|
| Work P50/P95/P99 (ms) | 0.8 / 1.3 / 5.8 | 5.9 / 8.0 / 11.7 |
| Work max (ms) | 22.080 | 79.877 |
| Work ≥25 ms / deadline overruns | 0 / 0 | 13 / 12 |
| Complete 300-tick windows meeting P99 target | 12 / 12 | 11 / 12 |
| Worst 300-tick P99 bound (ms) | 11.0 | 35.7 |
| Relevance P50/P95/P99 (ms) | 0.2 / 0.3 / 0.6 | 3.7 / 4.9 / 7.4 |
| Staging P50/P95/P99 (ms) | 0.1 / 0.1 / 0.2 | 0.8 / 1.0 / 2.2 |
| Local tick-start-to-applied-view P50/P95/P99 (ms) | 1.3 / 2.4 / 7.7 | 4.0 / 7.1 / 9.6 |
| Encoded upstream / downstream bytes | 18,432,000 / 27,282,350 | 18,431,664 / 455,463,245 |
| Downstream encoded MiB/s (aggregate, not wire) | 0.217 | 3.605 |
| Valid / unavailable RSS samples | 120 / 0 | 121 / 0 |
| First / last / sampled max RSS (KiB) | 3,268 / 8,036 / 8,044 | 3,304 / 77,260 / 77,260 |
| First observed 10-s window RSS min/max (KiB) | 3,268 / 7,912 | 3,304 / 77,112 |
| Last closed window index / valid samples | 10 / 10 | 11 / 10 |
| Last closed window RSS min/max (KiB) | 8,036 / 8,036 | 77,260 / 77,260 |
| Last observed window index / valid samples | 11 / 10 | 12 / 1 |
| Last observed window RSS min/max (KiB) | 8,036 / 8,036 | 77,260 / 77,260 |
| Checkpoints verified / expected | 120 / 120 | 120 / 120 |

Elapsed 119,967/120,492 ms. Last closed windows span 100,026–109,028 ms and 110,042–119,043 ms; dense last window is still only one sample at 120,044 ms. The two ten-sample closed windows provide late evidence independent of the partial tail, not full coverage or proof of leak absence. Distributed last 20 samples all 8,036 KiB, dense last 11 samples all 77,260 KiB. No per-resource or server-only heap claim. All 240 checkpoints verified, 39,591,840 bytes per layout, exact final roster and 128 fresh recovered views each, same-tick matching client positions 128/107. Both offered 460,800 moves, accepted 460,672/460,800, applied 408,075/458,504. Both 128 full bootstrap frames, all 460,800/460,779 accepted views correlated, zero unmatched/missing/stale/queue pressure. Different wall-clock input application and shared-host scheduling prevent causal timing comparison with ADR-140.

Dense slowest tick 28: 79.877 ms work including 60.879 ms replication (35.137 ms staging, 16.665 ms relevance); clustered ticks 301–600 P99 bound 35.7 ms and five overruns. Wall-clock phase attribution is not CPU or preemption attribution. Overall P99 passes, but one complete dense window misses and 12 deadline overruns remain; stable 30 Hz and 72-hour acceptance do not advance. Linux whole-process RSS measured at one-second intervals only; Windows measurement and physical transport remain open.

Final separate virtual impairment with 128/10,000 per layout again converged 128/128 clients each, 5% periodic loss, 0–250 ms jitter, duplicates/reordering, accepted-view virtual P99 133.333 ms, zero missing baselines and queue pressure. No combined paced impairment or physical network claim.
## Owned-sync virtual impairment evidence (2026-12-01; ADR-145)

Run `cargo run --locked --release -p flare-sim --example owned_impairment_profile -- 128 10000 120 1024`. Two original 128-player/10,000-entity layouts, 197 finite virtual ticks each, same-owner generation renewal halfway through movement and expiry after settling. The 5% periodic loss applies to logical upstream records and atomic downstream triplets, not physical packets. Full cap checks require convergence, generation replacement, expiry, no overflow/pressure and exact record/byte conservation.

| Metric | Distributed | Coincident |
|---|---:|---:|
| Host tick P50 / P95 / P99 (ms) | 0.516 / 0.831 / 0.929 | 4.619 / 5.918 / 8.497 |
| Host tick max (ms) | 1.011 | 8.747 |
| Virtual accepted-view P50 / P95 / P99 (ms) | 0 / 66.667 / 133.333 | 0 / 66.667 / 133.333 |
| Logical downstream offered bytes | 3,888,525 | 32,228,875 |
| Average offered kbit/s per client (virtual) | 37.01 | 306.75 |
| Peak queued downstream bytes per link | 2,080 | 77,646 |
| Converged / expired | 128 / 128 | 128 / 128 |

Combined process high-water RSS 85,940 KiB (Linux child getrusage, sequential layouts); not individual-layout memory or a soak. Report timing is from one shared-host release run, not acceptance on dedicated hardware. The isolated host-only timer surrounds `tick_once`, excluding in-process framing, virtual delivery, client work and setup. See verification for raw counters and limits.

Post-lint-fix repeat: deterministic counters were unchanged; P99 1.032/9.010 ms and max 1.068/41.335 ms distributed/coincident. The dense maximum exceeded the 33.333 ms tick interval. The short unpaced evidence does not establish a sustained deadline guarantee.

## Owned virtual baseline and endpoint recovery (2026-12-01; ADR-146)

Run `cargo run --locked --release -p flare-sim --example owned_impairment_profile -- 128 10000 120 1024 --recovery`. Both 197-tick layouts reset the client cache, renew the generation, suspend all sessions for three ticks and resume on fresh trusted endpoints.

| Metric | Distributed | Coincident |
|---|---:|---:|
| Host tick P50 / P95 / P99 (ms) | 0.482 / 2.197 / 4.469 | 4.620 / 7.921 / 16.726 |
| Host tick max (ms) | 15.428 | 19.362 |
| Virtual accepted-view P99 (ms) | 133.333 | 133.333 |
| Cache / endpoint recovery max (virtual ticks) | 10 / 5 | 10 / 5 |
| Downstream offered logical bytes | 4,101,931 | 55,961,281 |
| Average offered kbit/s per client (virtual) | 39.04 | 532.63 |
| Recovered / resumed / converged / expired | 128 / 128 / 128 / 128 | 128 / 128 / 128 / 128 |

Combined sequential Linux child peak RSS 86,148 KiB; prior run with same deterministic counters observed 192,868 KiB and P99 0.898/7.317 ms. Host tick sample excludes framing, transport, client and suspension/rebind setup work. No real network, sustained memory stability or paced deadline claim. The noticeably larger dense full-frame recovery traffic motivates the next aggregate cap and fair deferral milestone.

## Capped simultaneous owned recovery (2026-12-01; ADR-147)

Run `cargo run --locked --release -p flare-sim --example owned_impairment_profile -- 128 10000 180 1024 --budgeted-recovery`. Both 257-tick layouts use explicit 150,000 aggregate / 102,696 keyframe logical payload limits.

| Metric | Distributed | Coincident |
|---|---:|---:|
| Host tick P50 / P95 / P99 (ms) | 0.494 / 0.678 / 0.848 | 3.076 / 4.137 / 5.072 |
| Host tick max (ms) | 0.908 | 6.526 |
| Virtual accepted-view P99 (ms) | 133.333 | 266.666 |
| Initial/cache/rebind maximum (virtual ticks) | 5 / 11 / 7 | 23 / 33 / 25 |
| Aggregate / keyframe deferrals | 0 / 0 | 11,765 / 2,364 |
| Peak aggregate / keyframe logical bytes/tick | 50,562 / 38,786 | 121,096 / 102,696 |
| Host enqueues per client min / max | 254 / 254 | 141 / 175 |
| Maximum consecutive active deferrals | 0 | 15 |
| Offered downstream logical bytes | 5,428,561 | 22,459,097 |
| Average offered kbit/s/client (virtual) | 39.61 | 163.86 |
| Recovered/resumed/converged/expired | 128 / 128 / 128 / 128 | 128 / 128 / 128 / 128 |

Final combined sequential Linux child peak RSS 83,256 KiB, earlier deterministic repeat P99 1.458/9.806 ms. The same uncapped dense 257-tick scenario had 1,654,912 peak aggregate bytes and 71,388,511 offered downstream bytes versus 121,096 and 22,459,097 capped. Lower enqueues accompany slower recovery. This is separate logical/virtual/unpaced host-only evidence, not a physical wire comparison, real network or sustained deadline claim; see verification for exact counters.

## Paced finite owned recovery (2026-12-01; ADR-148 precursor)

Use the same 128/10,000, 180 moving + 60 settle + 17 expiry fixture and `--paced-budgeted-recovery --layout distributed` or `--layout clustered`. Both two-run isolated samples per layout reproduce the unpaced deterministic counters. Elapsed host timing and whole-loop timing include distinct work; neither is physical wire latency.

| Layout / isolated run | Host P99 (ms) | Whole-loop P99 (ms) | Overruns | Process peak RSS (KiB) |
|---|---:|---:|---:|---:|
| Distributed 1 | 6.579 | 13.529 | 0 | 8,448 |
| Distributed 2 | 7.092 | 17.286 | 1 | 8,448 |
| Coincident 1 | 11.676 | 15.654 | 1 | 82,984 |
| Coincident 2 | 12.694 | 14.684 | 0 | 82,984 |

Initial sequential pair had much higher host P99 16.717/40.497 ms, full-loop P99 40.543/65.040 ms, 3/5 overruns, peak RSS 265,040 KiB combined. Fresh isolates are better but not proof of stability; shared-host variability and measured failures are preserved. Full P50/P95/max and elapsed values in verification. Longer isolated windows/phase attribution and sustained acceptance pending.

### Bounded repeat and deadline-phase observations (2026-12-01)

Append `--repeat 6 --memory` to each layout command and run one fresh process per layout, sequentially. Shared Linux x86_64, 9 logical processors available, CPU model unavailable, Rust 1.85.1 release. Each cycle rebuilds the same original 128/10,000 world and runs 257 paced ticks; all six reports per layout are exactly equal. 1,542 ticks/layout, approximately 51 seconds of repeated work each, not a continuous-world soak. Host measurement includes opt-in phase-clock overhead. Report ranges (ms) are min–max of individual cycle percentiles, not pooled percentiles.

| Layout | Host P99 range | Full-loop P99 range | Overruns / ticks | Sampled RSS max KiB | Virtual accepted-view P99 ms | Logical downstream bytes / cycle |
|---|---:|---:|---:|---:|---:|---:|
| Distributed | 1.556–2.920 | 1.920–7.097 | 0 / 1,542 | 6,612 | 133.333 | 5,428,561 |
| Coincident | 8.086–14.148 | 11.314–16.941 | 2 / 1,542 | 83,612 | 266.666 | 22,459,097 |

Two dense misses occurred at cycle 3 tick 246 and cycle 6 tick 185. Largest observed elapsed contribution: host (29.601/32.355 ms); largest host subphase: replication (18.373/19.127 ms). Excess 7.924/17.592 ms. Pre-host was also substantial (7.420/16.012 ms). Phase timing is wall-clock attribution, not proof of CPU cost or root cause. Full-loop maxima 40.419/50.772 ms for the missed cycles. All cycle host P99 values meet the numerical target locally, but prior samples exceeded it and dense deadline misses persist. No stable 30 Hz, leak-free, 72-hour, external transport or physical bandwidth claim. RSS sampled once per second in a bounded worker and includes allocator/fixture lifecycle; Windows RSS unsupported. Full table and window observations in [verification](verification.md).

### ADR-149 longer isolated repeats and replication tails (2026-12-01)

Same original fixture, now 12 cycles in each isolated process (6,168 total paced ticks), with exact full-capacity unpaced reference equality, unchanged logical caps and no overflow or backpressure. Shared Linux x86_64, Rust 1.85.1 release, 9 logical processors available; timings include profiling. Ranges are extrema of individual cycle percentiles, not pooled percentiles.

| Layout | Host P99 range ms | Loop P99 range ms | Misses / ticks | Sampled RSS maximum KiB | Logical downstream bytes / cycle | Virtual accepted-view P99 ms |
|---|---:|---:|---:|---:|---:|---:|
| Distributed | 1.375–3.892 | 1.797–8.650 | 0 / 3,084 | 6,664 | 5,428,561 | 133.333 |
| Coincident | 7.390–14.209 | 10.519–19.106 | 3 / 3,084 | 83,588 | 22,459,097 | 266.666 |

Dense cycle P99 ranges for relevance/staging/selection/frame/enqueue/residual: 2.044–2.627 / 2.677–4.979 / 1.645–2.639 / 0.527–0.934 / 1.407–2.576 / 0.116–0.696 ms. Independent percentiles are not additive. Worst observed deadline excess 33.225 ms (cycle 11 tick 184, host 45.087 ms, replication 41.100 ms). Cycle 5 tick 62 instead has commands 17.665 ms versus replication 10.776 ms. No single causal hotspot or benefit of a candidate optimization has been established. Keep actual misses in the record and proceed toward bounded retained-world measurements rather than asserting stable P99 or 30 Hz. RSS windows and full per-cycle P50/P95/P99/max evidence in [verification](verification.md).

### ADR-150 twelve-cycle retained-world observations (2026-12-01)

Two isolated, sequential 128/10,000 retained-world processes, 3,084 ticks each, each with a separate exact unpaced reference. One world/peer set per process; all twelve cycles preserve identities, lease/connection generation monotonicity and deterministic report parity, with 1,536 successful client-cycle baseline recoveries, reconnects, convergences and expiries per layout. No overflow or host backpressure; all per-tick caps and per-cycle fairness pass.

| Layout | Host P99 ms | Loop P99 ms | Misses / ticks | Sampled RSS max KiB | Logical downstream bytes | Virtual view P99 ms |
|---|---:|---:|---:|---:|---:|---:|
| Distributed | 3.112 | 4.527 | 0 / 3,084 | 9,188 | 63,386,882 | 133.333 |
| Coincident | 11.315 | 12.247 | 3 / 3,084 | 85,048 | 268,929,398 | 200.000 |

Dense longest deferral streak 15; per-cycle min/max enqueues range from 141 to 184. Worst dense global tick 2026: 7.075 ms deadline excess, 38.038 ms host, inclusive replication 28.122 ms (staging 14.845 ms); all 128 deliveries, 16,512 payload bytes, no keyframe/aggregate deferrals. No causal inference or speculative optimization. Sample vectors grow with bounded tick count; RSS includes setup and retained allocator state. Exact P50/P95/P99/max, per-cycle fairness, RSS windows and prior misses in [verification](verification.md). These are finite shared-host measurements, not sustained timing/72-hour or production-network acceptance.

### ADR-151 fixed-memory 24-cycle retained-world observations (2026-12-01)

Separate original synthetic 128/10,000 processes, 6,168 ticks each, independent exact unpaced report parity including all 24 cycle rows. All 3,072 client-cycle completions per layout, no budget/overflow/backpressure violation in virtual links; 16 fixed global elapsed histograms and first/worst/last complete cycle statistics.

| Layout | Host P99 upper bound ms | Loop P99 upper bound ms | Deadline misses | Loop samples >100 ms | Sampled RSS max KiB | Logical downstream bytes |
|---|---:|---:|---:|---:|---:|---:|
| Distributed | 6.4 | 10.3 | 16 | 1 | 6,912 | 126,592,739 |
| Coincident | 22.8 | 30.9 | 59 | 4 | 84,456 | 537,993,944 |

Dense first/worst cycle host bounds 37.8/33.3 ms fail the numerical target even with 100 µs rounding. Worst excess 74.003/81.947 ms, both with 128 deliveries and zero deferrals. Exact observed maxima and phase counts, window P99 bounds and RSS in [verification](verification.md). No sustained acceptance or causal performance/memory improvement claim. Next: ~1,000 synthetic concurrent clients across eight isolated worlds, followed by larger single-world or mesh capacity gates; distinct from physical network or real game readiness.

