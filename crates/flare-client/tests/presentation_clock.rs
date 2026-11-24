use flare_client::{
    AdaptiveRemoteScene, ClockError, ClockPolicy, PresentationClock, PresentationTime,
    RemotePresentationError, MAX_CLOCK_DELAY_TICKS, MAX_CLOCK_JITTER_SAMPLES,
};
use flare_core::{Entity, EntityId, EntityKind, Vec3};
use flare_sync::{ClientView, Snapshot};
use std::time::Duration;

fn source_time(tick: u64) -> Duration {
    Duration::from_nanos(tick * 1_000_000_000 / 30)
}
fn units(time: PresentationTime) -> u128 {
    u128::from(time.tick()) * 1_000_000_000 + u128::from(time.subtick())
}
fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

#[test]
fn policy_and_initial_state_are_bounded() {
    assert_eq!(ClockPolicy::new(0, 2), Err(ClockError::InvalidPolicy));
    assert_eq!(ClockPolicy::new(3, 2), Err(ClockError::InvalidPolicy));
    assert_eq!(
        ClockPolicy::new(2, MAX_CLOCK_DELAY_TICKS + 1),
        Err(ClockError::InvalidPolicy)
    );
    let mut clock = PresentationClock::new(ClockPolicy::default());
    assert_eq!(clock.current(), None);
    assert_eq!(clock.advance(ms(0)), Err(ClockError::NoSnapshot));
    let stamp = clock.observe(1, ms(0)).unwrap();
    assert_eq!(stamp.tick(), 0);
    assert_eq!(stamp.fraction(), 0.0);
}

#[test]
fn steady_clock_has_no_quantization_jitter_and_never_rewinds() {
    let mut clock = PresentationClock::new(ClockPolicy::default());
    let mut cursor = clock.observe(1, source_time(1)).unwrap();
    for tick in 2..=100 {
        let next = clock.observe(tick, source_time(tick)).unwrap();
        assert!(next >= cursor);
        assert_eq!(clock.delay_ticks(), 2);
        assert!(units(next).abs_diff(u128::from(tick.saturating_sub(2)) * 1_000_000_000) <= 30);
        assert!(next.fraction() < 1.0);
        cursor = next;
    }
    assert_eq!(clock.jitter_samples(), MAX_CLOCK_JITTER_SAMPLES);
    assert_eq!(clock.reanchors(), 0);
}

#[test]
fn jitter_increases_delay_without_rewind_and_expires_with_clean_arrivals() {
    let mut clock = PresentationClock::new(ClockPolicy::default());
    clock.observe(10, ms(0)).unwrap();
    let before = clock.advance(ms(200)).unwrap();
    let after = clock.observe(11, ms(300)).unwrap();
    assert!(after >= before);
    assert_eq!(clock.delay_ticks(), MAX_CLOCK_DELAY_TICKS);
    let held = clock.advance(ms(310)).unwrap();
    assert_eq!(after, held);
    let mut previous = held;
    for i in 1..=MAX_CLOCK_JITTER_SAMPLES as u64 + 1 {
        let now = ms(300) + source_time(i);
        let stamp = clock.observe(11 + i, now).unwrap();
        assert!(stamp >= previous);
        previous = stamp;
    }
    assert_eq!(clock.delay_ticks(), 2);
    assert_eq!(clock.reanchors(), 0);
}

#[test]
fn outage_holds_latest_and_large_source_gap_forward_reanchors() {
    let mut clock = PresentationClock::new(ClockPolicy::new(2, 2).unwrap());
    clock.observe(10, ms(0)).unwrap();
    let held = clock.advance(ms(10_000)).unwrap();
    assert_eq!(held.tick(), 10);
    assert_eq!(held.fraction(), 0.0);
    assert_eq!(clock.advance(ms(11_000)).unwrap(), held);
    let jumped = clock.observe(400, ms(11_000)).unwrap();
    assert_eq!(jumped.tick(), 398);
    assert_eq!(clock.reanchors(), 1);
    let next = clock.advance(ms(11_010)).unwrap();
    assert!(units(next) - units(jumped) <= 375_000_000); // <=125% nominal 0.3 ticks
}

#[test]
fn invalid_observation_time_and_stale_ticks_are_atomic() {
    let mut clock = PresentationClock::new(ClockPolicy::default());
    clock.observe(10, ms(20)).unwrap();
    let before = clock.advance(ms(30)).unwrap();
    assert_eq!(clock.observe(10, ms(40)), Err(ClockError::StaleTick));
    assert_eq!(clock.observe(11, ms(25)), Err(ClockError::StaleTime));
    assert_eq!(clock.advance(ms(29)), Err(ClockError::StaleTime));
    assert_eq!(clock.current(), Some(before));
    assert_eq!(clock.latest_tick(), Some(10));
    assert_eq!(clock.jitter_samples(), 0);
    // Multiple accepted newer snapshots in one local polling interval are valid.
    clock.observe(11, ms(30)).unwrap();
    clock.observe(12, ms(30)).unwrap();
    assert_eq!(clock.latest_tick(), Some(12));
}

#[test]
fn extreme_tick_and_duration_remain_in_range() {
    let mut clock = PresentationClock::new(ClockPolicy::default());
    clock.observe(u64::MAX - 1, Duration::ZERO).unwrap();
    let before = clock.advance(Duration::from_nanos(33_333_333)).unwrap();
    assert!(before.fraction() < 1.0);
    clock
        .observe(u64::MAX, Duration::from_nanos(33_333_333))
        .unwrap();
    let after = clock.advance(Duration::MAX).unwrap();
    assert_eq!(after.tick(), u64::MAX);
    assert_eq!(after.subtick(), 0);
}

fn entity(id: u64, x: f32) -> Entity {
    Entity {
        id: EntityId(id),
        kind: EntityKind::Player,
        dimension: 0,
        position: Vec3::new(x, 0.0, 0.0),
    }
}
fn snapshot(tick: u64, remote: Option<Entity>) -> Snapshot {
    Snapshot {
        tick,
        baseline: None,
        last_input: 0,
        upserts: std::iter::once(entity(1, 0.0)).chain(remote).collect(),
        removes: vec![],
    }
}

#[test]
fn adaptive_scene_samples_only_accepted_remote_tracks_and_removes_departed() {
    let mut scene = AdaptiveRemoteScene::new(EntityId(1), ClockPolicy::new(2, 2).unwrap());
    let mut view = ClientView::default();
    assert_eq!(
        scene.sample(EntityId(2)),
        Err(RemotePresentationError::Clock(ClockError::NoSnapshot))
    );
    assert!(view.apply(&snapshot(10, Some(entity(2, 10.0)))));
    scene.sync(&view, ms(0)).unwrap();
    assert_eq!(scene.sample(EntityId(1)).unwrap(), None);
    assert!(view.apply(&snapshot(12, Some(entity(2, 12.0)))));
    scene.sync(&view, source_time(2)).unwrap();
    scene.advance(source_time(3)).unwrap();
    let position = scene.sample(EntityId(2)).unwrap().unwrap();
    assert!((position.x - 11.0).abs() < 0.001);
    let before = scene.clock().current();
    assert!(view.apply(&snapshot(13, None)));
    assert_eq!(
        scene.sync(&view, ms(10)),
        Err(RemotePresentationError::Clock(ClockError::StaleTime))
    );
    assert_eq!(scene.clock().current(), before);
    assert_eq!(scene.track_count(), 1);
    scene.sync(&view, source_time(4)).unwrap();
    assert_eq!(scene.track_count(), 0);
    assert_eq!(scene.sample(EntityId(2)).unwrap(), None);
}
