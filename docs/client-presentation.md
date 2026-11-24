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

Next: bounded asynchronous presentation/resource scheduling, adaptive remote presentation clock/delay, client diagnostics and eventual authorized engine bindings. No access to proprietary game assets or internals is required for these fixtures.
