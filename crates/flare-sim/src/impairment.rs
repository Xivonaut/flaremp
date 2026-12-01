//! Virtual-time frame delivery: no sockets, external addresses, or wall-clock waits.
use flare_client::{
    AdaptiveRemoteScene, ClockPolicy, CorrectionMode, PresentationTime, SmoothedPredictor,
    SmoothingPolicy,
};
use flare_core::{
    AccountId, CharacterId, ConnectionId, EntityId, Input, Vec3, MAX_ENTITIES, MAX_PLAYERS, TICK_HZ,
};
use flare_protocol::{decode_snapshot, encode_client, MAX_FRAME_BYTES};
use flare_server::{Command, FrameError, Host, LocalClient};
use flare_sync::{ApplyStatus, ClientReplica, ClientView, ReplicationPolicy, SpatialIndex};
use std::collections::BTreeMap;
use std::time::Duration;

const MAX_PENDING: usize = 64;
const MAX_DELAY_US: u64 = 250_000;
const DELAYS_US: [u64; 7] = [MAX_DELAY_US, 0, 125_000, 50_000, 200_000, 100_000, 0];

fn time_us(tick: u64) -> u64 {
    tick * 1_000_000 / u64::from(TICK_HZ)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkStats {
    pub offered: u64,
    pub lost: u64,
    pub duplicated: u64,
    pub delivered: u64,
    pub overflow: u64,
    pub peak_pending: usize,
}

impl LinkStats {
    fn merge(&mut self, other: Self) {
        self.offered += other.offered;
        self.lost += other.lost;
        self.duplicated += other.duplicated;
        self.delivered += other.delivered;
        self.overflow += other.overflow;
        self.peak_pending = self.peak_pending.max(other.peak_pending);
    }
}

struct Link {
    phase: u64,
    ordinal: u64,
    pending: BTreeMap<(u64, u64), Vec<u8>>,
    stats: LinkStats,
}

impl Link {
    fn new(phase: u64) -> Self {
        Self {
            phase,
            ordinal: 0,
            pending: BTreeMap::new(),
            stats: LinkStats::default(),
        }
    }

    fn schedule(&mut self, due: u64, bytes: Vec<u8>) {
        if self.pending.len() >= MAX_PENDING {
            self.stats.overflow += 1;
            return;
        }
        self.ordinal += 1;
        self.pending.insert((due, self.ordinal), bytes);
        self.stats.peak_pending = self.stats.peak_pending.max(self.pending.len());
    }

    fn offer(&mut self, now: u64, bytes: Vec<u8>) {
        assert!(bytes.len() <= MAX_FRAME_BYTES);
        self.stats.offered += 1;
        let n = self.stats.offered + self.phase;
        if n % 20 == 0 {
            self.stats.lost += 1;
            return;
        }
        let delay = DELAYS_US[n as usize % DELAYS_US.len()];
        if n % 37 == 0 {
            self.stats.duplicated += 1;
            self.schedule(now + (delay + 1_000).min(MAX_DELAY_US), bytes.clone());
        }
        self.schedule(now + delay, bytes);
    }

    fn take_due(&mut self, now: u64) -> Vec<Vec<u8>> {
        let mut due = Vec::new();
        while self
            .pending
            .first_key_value()
            .is_some_and(|((when, _), _)| *when <= now)
        {
            let (_, bytes) = self.pending.pop_first().expect("nonempty due queue");
            self.stats.delivered += 1;
            due.push(bytes);
        }
        due
    }
}

struct Peer {
    endpoint: LocalClient,
    up: Link,
    down: Link,
    view: ClientView,
    last_resync: Option<u64>,
    latest_tick: Option<u64>,
    own: EntityId,
    prediction: Option<SmoothedPredictor>,
    remote_scene: Option<AdaptiveRemoteScene>,
    last_remote_time: Option<PresentationTime>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scenario {
    pub players: usize,
    pub entities: usize,
    pub movement_ticks: u64,
    pub settle_ticks: u64,
    pub clustered: bool,
    pub policy: Option<ReplicationPolicy>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImpairmentReport {
    pub upstream: LinkStats,
    pub downstream: LinkStats,
    pub applied: u64,
    pub stale: u64,
    pub missing_baseline: u64,
    pub resync_requests: u64,
    pub rejected_commands: u64,
    pub host_backpressure: u64,
    pub ingress_backpressure: u64,
    pub latency_p50_us: u64,
    pub latency_p95_us: u64,
    pub latency_p99_us: u64,
    pub latency_max_us: u64,
    pub freshness_p50_us: u64,
    pub freshness_p95_us: u64,
    pub freshness_p99_us: u64,
    pub freshness_max_us: u64,
    pub no_view_samples: u64,
    pub converged_clients: usize,
    pub predicted_converged_clients: usize,
    pub prediction_corrections: u64,
    pub max_correction_mm: u64,
    pub blended_corrections: u64,
    pub snapped_corrections: u64,
    pub max_visual_jump_mm: u64,
    pub peak_render_residual_mm: u64,
    pub displayed_converged_clients: usize,
    pub peak_pending_inputs: usize,
    pub peak_remote_tracks: usize,
    pub remote_clock_samples: u64,
    pub remote_hold_samples: u64,
    pub remote_latest_samples: u64,
    pub remote_sampled_positions: u64,
    pub remote_peak_delay_ticks: u8,
    pub remote_reanchors: u64,
    pub remote_lag_p50_milliticks: u64,
    pub remote_lag_p95_milliticks: u64,
    pub remote_lag_p99_milliticks: u64,
}

fn position(i: usize, clustered: bool) -> Vec3 {
    let spacing = if clustered { 1.0 } else { 100.0 };
    Vec3::new((i % 100) as f32 * spacing, (i / 100) as f32 * spacing, 0.0)
}

fn percentile(sorted: &[u64], p: usize) -> u64 {
    if sorted.is_empty() {
        0
    } else {
        sorted[(sorted.len() * p).div_ceil(100) - 1]
    }
}

/// Runs a finite, deterministic original local scenario. A single virtual tick is the delivery polling boundary.
pub fn run(scenario: Scenario) -> ImpairmentReport {
    run_inner(scenario, false, ClockPolicy::default())
}

/// Like the impairment fixture, but also predict each input locally. During settle
/// continue sending neutral sequenced commands, so a lost final motion input is superseded.
pub fn run_prediction(scenario: Scenario) -> ImpairmentReport {
    run_prediction_with_clock(scenario, ClockPolicy::default())
}

pub fn run_prediction_with_clock(scenario: Scenario, policy: ClockPolicy) -> ImpairmentReport {
    run_inner(scenario, true, policy)
}

fn run_inner(scenario: Scenario, predict: bool, clock_policy: ClockPolicy) -> ImpairmentReport {
    assert!((1..=MAX_PLAYERS).contains(&scenario.players));
    assert!((scenario.players..=MAX_ENTITIES).contains(&scenario.entities));
    assert!(scenario.movement_ticks <= 3_600 && (60..=600).contains(&scenario.settle_ticks));
    let mut host = scenario
        .policy
        .map_or_else(Host::default, Host::with_replication_policy);
    let mut peers = Vec::with_capacity(scenario.players);
    for i in 0..scenario.players {
        let id = i as u64 + 1;
        let at = if scenario.clustered {
            i
        } else {
            i * scenario.entities / scenario.players
        };
        let endpoint = host
            .admit_fixture(
                AccountId(id),
                ConnectionId(id),
                CharacterId(id),
                0,
                position(at, scenario.clustered),
            )
            .unwrap();
        let own = host.world().session(endpoint.session()).unwrap().entity;
        let prediction = if predict {
            Some(
                SmoothedPredictor::new(
                    host.world().entities()[&own],
                    0,
                    0,
                    SmoothingPolicy::default(),
                )
                .unwrap(),
            )
        } else {
            None
        };
        peers.push(Peer {
            endpoint,
            up: Link::new(id * 3),
            down: Link::new(id * 7),
            view: ClientView::default(),
            last_resync: None,
            latest_tick: None,
            own,
            prediction,
            remote_scene: predict.then(|| AdaptiveRemoteScene::new(own, clock_policy)),
            last_remote_time: None,
        });
    }
    for i in scenario.players..scenario.entities {
        host.spawn_fixture_object(0, position(i, scenario.clustered))
            .unwrap();
    }
    let mut report = ImpairmentReport::default();
    let mut latency = Vec::new();
    let mut freshness = Vec::new();
    let mut remote_lag = Vec::new();
    let end_tick = scenario.movement_ticks + scenario.settle_ticks;
    for tick in 1..=end_tick {
        let now = time_us(tick);
        for peer in &mut peers {
            if let Some(predictor) = &mut peer.prediction {
                predictor.advance_frame(Duration::from_micros(now - time_us(tick - 1)));
            }
            if tick <= scenario.movement_ticks || predict {
                let input = Input {
                    sequence: tick,
                    x: if tick <= scenario.movement_ticks {
                        1.0
                    } else {
                        0.0
                    },
                    y: 0.0,
                };
                if let Some(predictor) = &mut peer.prediction {
                    predictor.predict(input).unwrap();
                    report.peak_pending_inputs =
                        report.peak_pending_inputs.max(predictor.pending_count());
                }
                peer.up
                    .offer(now, encode_client(Command::Input(input)).unwrap());
            }
            for frame in peer.up.take_due(now) {
                match peer.endpoint.try_submit_frame(&frame) {
                    Ok(()) => {}
                    Err(FrameError::Backpressure) => report.ingress_backpressure += 1,
                    Err(error) => panic!("fixture has invalid endpoint: {error:?}"),
                }
            }
        }
        let tick_report = host.tick_once().unwrap();
        report.rejected_commands += tick_report.rejected as u64;
        report.host_backpressure += tick_report.backpressure as u64;
        assert_eq!(tick_report.sent, peers.len());
        for peer in &mut peers {
            peer.down
                .offer(now, peer.endpoint.try_receive_frame().unwrap());
            for frame in peer.down.take_due(now) {
                let snapshot = decode_snapshot(&frame).unwrap();
                if let Some(policy) = scenario.policy {
                    if snapshot.baseline.is_some() {
                        assert!(frame.len() <= policy.delta_bytes());
                    } else {
                        assert!(frame.len() <= flare_sync::MAX_FULL_FRAME_BYTES);
                    }
                }
                match peer.view.apply_status(&snapshot) {
                    ApplyStatus::Applied => {
                        report.applied += 1;
                        latency.push(now - time_us(snapshot.tick));
                        peer.latest_tick = Some(snapshot.tick);
                        if let Some(predictor) = &mut peer.prediction {
                            let own = *peer.view.entity(peer.own).unwrap();
                            let correction = predictor
                                .reconcile(own, snapshot.tick, snapshot.last_input)
                                .unwrap();
                            let mm = (correction.prediction.distance * 1_000.0).round() as u64;
                            if mm > 0 {
                                report.prediction_corrections += 1;
                            }
                            report.max_correction_mm = report.max_correction_mm.max(mm);
                            match correction.mode {
                                CorrectionMode::Unchanged => {}
                                CorrectionMode::Blended => report.blended_corrections += 1,
                                _ => report.snapped_corrections += 1,
                            }
                            report.max_visual_jump_mm = report
                                .max_visual_jump_mm
                                .max((correction.visual_jump * 1_000.0).round() as u64);
                            report.peak_render_residual_mm = report
                                .peak_render_residual_mm
                                .max((predictor.residual_distance() * 1_000.0).round() as u64);
                        }
                        if let Some(scene) = &mut peer.remote_scene {
                            scene.sync(&peer.view, Duration::from_micros(now)).unwrap();
                            report.peak_remote_tracks =
                                report.peak_remote_tracks.max(scene.track_count());
                        }
                        peer.up.offer(
                            now,
                            encode_client(Command::Acknowledge(snapshot.tick)).unwrap(),
                        );
                    }
                    ApplyStatus::Stale => report.stale += 1,
                    ApplyStatus::MissingBaseline => {
                        report.missing_baseline += 1;
                        if peer.last_resync.is_none_or(|last| tick - last >= 8) {
                            report.resync_requests += 1;
                            peer.last_resync = Some(tick);
                            peer.up.offer(now, encode_client(Command::Resync).unwrap());
                        }
                    }
                    ApplyStatus::InvalidSnapshot => panic!("invalid fixture snapshot"),
                }
            }
            if let Some(latest) = peer.latest_tick {
                freshness.push(now - time_us(latest));
                if let Some(scene) = &mut peer.remote_scene {
                    let stamp = scene.advance(Duration::from_micros(now)).unwrap();
                    assert!(
                        stamp.tick() < latest || (stamp.tick() == latest && stamp.subtick() == 0)
                    );
                    if let Some(previous) = peer.last_remote_time {
                        assert!(stamp >= previous);
                        if stamp == previous {
                            report.remote_hold_samples += 1;
                        }
                    }
                    peer.last_remote_time = Some(stamp);
                    report.remote_clock_samples += 1;
                    if stamp.tick() == latest {
                        report.remote_latest_samples += 1;
                    }
                    report.remote_peak_delay_ticks = report
                        .remote_peak_delay_ticks
                        .max(scene.clock().delay_ticks());
                    remote_lag.push(
                        (latest - stamp.tick()) * 1000 - u64::from(stamp.subtick() / 1_000_000),
                    );
                    if let Some(id) = peer
                        .view
                        .entities_sorted()
                        .unwrap()
                        .iter()
                        .map(|entity| entity.id)
                        .find(|id| *id != peer.own)
                    {
                        let position = scene.sample(id).unwrap().expect("visible remote track");
                        assert!([position.x, position.y, position.z]
                            .iter()
                            .all(|v| v.is_finite()));
                        report.remote_sampled_positions += 1;
                    }
                }
            } else {
                report.no_view_samples += 1;
            }
        }
    }
    let index = SpatialIndex::build(host.world());
    for peer in &peers {
        report.upstream.merge(peer.up.stats);
        report.downstream.merge(peer.down.stats);
        let own = peer.own;
        if let Some(predictor) = &peer.prediction {
            if predictor.predicted_position() == host.world().entities()[&own].position {
                report.predicted_converged_clients += 1;
            }
            if predictor.render_position() == host.world().entities()[&own].position {
                report.displayed_converged_clients += 1;
            }
        }
        if let Some(scene) = &peer.remote_scene {
            report.remote_reanchors += scene.clock().reanchors();
        }
        let expected = ClientReplica::default()
            .snapshot(&index, peer.endpoint.session())
            .unwrap();
        // A settled view must include all currently relevant entry-radius entities;
        // previously visible entities may legitimately persist in the hysteresis band.
        if peer.view.entities_sorted().is_some_and(|state| {
            peer.view.entity(own).is_some()
                && expected
                    .upserts
                    .iter()
                    .all(|entity| peer.view.entity(entity.id) == Some(entity))
                && state
                    .iter()
                    .all(|entity| host.world().entities().get(&entity.id) == Some(entity))
        }) {
            report.converged_clients += 1;
        }
    }
    latency.sort_unstable();
    report.latency_p50_us = percentile(&latency, 50);
    report.latency_p95_us = percentile(&latency, 95);
    report.latency_p99_us = percentile(&latency, 99);
    report.latency_max_us = latency.last().copied().unwrap_or(0);
    freshness.sort_unstable();
    report.freshness_p50_us = percentile(&freshness, 50);
    report.freshness_p95_us = percentile(&freshness, 95);
    report.freshness_p99_us = percentile(&freshness, 99);
    report.freshness_max_us = freshness.last().copied().unwrap_or(0);
    remote_lag.sort_unstable();
    report.remote_lag_p50_milliticks = percentile(&remote_lag, 50);
    report.remote_lag_p95_milliticks = percentile(&remote_lag, 95);
    report.remote_lag_p99_milliticks = percentile(&remote_lag, 99);
    host.shutdown();
    report
}
