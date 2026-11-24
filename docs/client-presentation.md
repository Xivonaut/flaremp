# Client presentation and correction smoothing (original fixture)

`flare-client` is an independent synthetic presentation library, not an engine adapter. The server remains the authoritative single writer; the wire protocol contains sequenced input axes and server snapshots, never a client-rendered position. The existing `Predictor` validates input, bounds pending history to 128, applies authoritative snapshots immediately, discards acknowledged inputs and replays the rest. The `RemoteScene` tracks visible remote IDs with up to 32 samples and holds instead of extrapolating past available samples or across long gaps.

## Local render correction

`SmoothedPredictor` owns an ordinary `Predictor` and a bounded display-only offset. It exposes `predicted_position()` for the logical prediction and `render_position()` for presentation. A local input advances the same pure prediction step immediately; presentation follows that motion while retaining its temporary correction offset. No displayed position is fed back into prediction, world state or commands.

Default policy: 120 ms blend duration, 2.0 original position units maximum correction/residual. `SmoothingPolicy::new` accepts an explicit 1–500 ms duration and finite positive distance up to 10 units. These are tuning values for original fixtures, not GTA VI movement constants.

At a valid newer authoritative update, reconcile/replay normally. For a sufficiently small same-dimension correction, compute `offset = previous_render - new_predicted`; the displayed pose stays continuous and linearly decays toward the corrected prediction. `advance_frame(Duration)` uses caller-provided elapsed time, bounded to the configured duration. At completion the offset is exactly cleared. It is partition-independent for the same elapsed duration (not a per-frame multiplicative decay). Repeated corrections rebase from the current display; both raw correction distance and new residual must fit the bound. An unchanged ACK does not restart the timer. A large correction, excessive accumulated residual or dimension change immediately snaps. Rejected/stale/invalid snapshots leave prediction and smoothing unchanged. Display positions are clamped to the original world bounds.

`SmoothedPresentation::from_full_snapshot` constructs a fresh validated client view, predictor and remote scene on reconnect; the old endpoint's prediction history and render offset do not carry over. Complete snapshot required. This is an opt-in local trusted reconnect path, not network authentication or crash recovery.

```sh
cargo run --locked -p flare-client --bin flare-client-fixture
cargo run --locked --release -p flare-sim --example prediction_profile -- 128 10000 1024
```

The headless client example deliberately simulates a coalesced input: logical `x=0.8`, display `x=1.0` at correction, `0.9` after 60 ms, `0.8` after 120 ms. Remote interpolation stays separate. The virtual prediction profile advances display time at the 30 Hz polling boundary, measures the instantaneous displacement specifically caused by accepted reconciliation (not normal input motion or frame-to-frame motion) and final prediction/display convergence. See [performance evidence](performance.md). It does not render frames, measure graphics latency/FPS, test real network transport or establish production motion quality. Large snaps remain deliberate and need visual review after an authorized game interface exists.

## Adaptive remote presentation clock

`AdaptiveRemoteScene` owns a `RemoteScene` and a `PresentationClock`. Call `sync(&accepted_view, arrival)` only after a snapshot is successfully reconstructed; stale, missing-baseline or invalid snapshots are not timing observations. `arrival` is the caller's absolute monotonic elapsed time at accepted application. Multiple newer snapshots may share one polling timestamp. Non-increasing source ticks or earlier caller times are rejected before scene mutation. Reset by constructing a fresh scene and clock from the validated full view after reconnect; do not carry timing history across connections.

`ClockPolicy` supports a minimum and maximum target delay of 1–8 ticks; default 2–8 (about 67–267 ms at 30 Hz). The fixed reference uses 2–2. Each accepted interval compares local arrival time against the source tick gap, rounds the absolute discrepancy to the nearest tick, and caps it at the policy's extra delay allowance. Retain a finite window of 16 intervals. Target delay is the minimum plus the largest recent discrepancy, so jitter can enlarge the buffer and stable arrivals eventually shrink it. Quantization below half a tick does not increase the buffer. This is a deliberately conservative synthetic heuristic, not a clock synchronization/RTT algorithm.

Advance using caller time, not wall-clock reads in the library. The clock uses exact integer subticks (one billion per server tick) to compute a bounded target behind the latest observed tick plus elapsed time. The cursor never moves backwards when delay rises, never exceeds the newest accepted tick, and catches up at at most 125% nominal rate during ordinary advancement. A delay increase may hold the cursor until the desired buffer recovers. A source discontinuity leaving the target more than 32 ticks ahead triggers an explicit forward-only reanchor. This avoids arbitrarily far-behind playback after long gaps; it can skip old display times. A prolonged outage holds at the latest available tick rather than extrapolating. The policy bounds the target delay, not actual elapsed server-to-display latency. Per-entity interpolation still holds across missing/long samples, clears on dimension discontinuity and removes departed entities; unchanged positions do not invent new samples. No own entity is interpolated by this scene.

```sh
cargo run --locked --release -p flare-sim --example prediction_profile -- 128 10000 1024 fixed
cargo run --locked --release -p flare-sim --example prediction_profile -- 128 10000 1024 adaptive
```

Both local profiles use the same virtual link and authoritative simulation. The harness checks cursor monotonicity and upper bound on each poll and samples one visible remote track where available. It reports the count of cursor samples exactly at the newest accepted snapshot (no future global snapshot available for interpolation), unchanged-cursor intervals, target-delay peak, explicit reanchors and the cursor lag relative to that newest snapshot. These are not per-entity underruns, frame freezes, wire latency or visual quality. The adaptive policy trades additional display lag for fewer newest-boundary samples; see [measured comparison](performance.md). No claim of improvement under all network distributions is made.

Next: bounded asynchronous presentation/resource scheduling, client diagnostics and eventual authorized engine bindings. No access to proprietary game assets or internals is required for these fixtures.
