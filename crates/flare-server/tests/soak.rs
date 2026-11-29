use flare_server::{
    soak::{Bound, Histogram, PhaseTimingSummary, SLOW_TICK_LIMIT},
    Host, HostError, TickPhases, TickTiming, MAX_SOAK_TICKS,
};
use std::{
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

#[test]
fn histogram_rounds_up_and_distinguishes_overflow_and_empty() {
    let mut histogram = Histogram::default();
    assert_eq!(histogram.percentile(99), None);
    assert_eq!(histogram.max(), None);
    for ns in [0, 1, 100_000, 100_001, 100_000_000, 100_000_001] {
        histogram.record(Duration::from_nanos(ns));
    }
    assert_eq!(histogram.count(), 6);
    assert_eq!(
        histogram.percentile(50),
        Some(Bound::AtMost(Duration::from_micros(100)))
    );
    assert_eq!(
        histogram.percentile(95),
        Some(Bound::Above(Duration::from_millis(100)))
    );
    assert_eq!(histogram.overflow(), 1);
    assert_eq!(histogram.max(), Some(Duration::from_nanos(100_000_001)));
    assert_eq!(histogram.percentile(0), None);
    assert_eq!(histogram.percentile(101), None);
}

#[test]
fn fixed_histogram_nearest_rank_matches_upper_bound_at_large_count() {
    let mut histogram = Histogram::default();
    for i in 1..=100_000 {
        histogram.record(Duration::from_micros(i));
    }
    assert_eq!(histogram.count(), 100_000);
    assert_eq!(
        histogram.percentile(50),
        Some(Bound::AtMost(Duration::from_millis(50)))
    );
    assert_eq!(
        histogram.percentile(95),
        Some(Bound::AtMost(Duration::from_millis(95)))
    );
    assert_eq!(
        histogram.percentile(99),
        Some(Bound::AtMost(Duration::from_millis(99)))
    );
    assert_eq!(histogram.overflow(), 0);
    assert!(std::mem::size_of::<Histogram>() < 9_000);
}

#[test]
fn phase_summary_keeps_exact_threshold_counts_and_bounded_slowest_samples() {
    let mut summary = PhaseTimingSummary::default();
    let now = Instant::now();
    let phases = TickPhases {
        commands: Duration::from_millis(1),
        simulation: Duration::from_millis(2),
        spatial_index: Duration::from_millis(3),
        replication: Duration::from_millis(4),
    };
    for tick in 1..=20 {
        summary.record(
            TickTiming {
                tick,
                started_at: now,
                work: Duration::from_millis(14 + tick),
                start_lateness: Duration::from_micros(tick),
                overrun: tick >= 19,
            },
            phases,
        );
    }
    // Equal work sorts by earlier tick, independent of arrival; insufficient total time clamps residual.
    summary.record(
        TickTiming {
            tick: 0,
            started_at: now,
            work: Duration::from_millis(34),
            start_lateness: Duration::ZERO,
            overrun: false,
        },
        phases,
    );
    summary.record(
        TickTiming {
            tick: 21,
            started_at: now,
            work: Duration::from_millis(5),
            start_lateness: Duration::ZERO,
            overrun: false,
        },
        phases,
    );
    assert_eq!(summary.target_misses, 11);
    assert_eq!(summary.overruns, 2);
    assert_eq!(summary.timing.work.count(), 22);
    assert_eq!(summary.unattributed.count(), 22);
    assert_eq!(
        summary.unattributed.percentile(1),
        Some(Bound::AtMost(Duration::ZERO))
    );
    assert_eq!(summary.unattributed.max(), Some(Duration::from_millis(24)));
    let worst: Vec<_> = summary.slowest().collect();
    assert_eq!(worst.len(), SLOW_TICK_LIMIT);
    assert_eq!(
        worst.iter().map(|s| s.tick).collect::<Vec<_>>(),
        [0, 20, 19, 18, 17, 16, 15, 14]
    );
    assert_eq!(worst[0].work, Duration::from_millis(34));
    assert_eq!(worst[0].unattributed, Duration::from_millis(24));
    assert_eq!(worst[1].phases, phases);
    assert!(worst[1].overrun);
    assert!(std::mem::size_of::<PhaseTimingSummary>() < 64 * 1024);
}

#[test]
fn phase_summary_paces_real_host_and_obeys_limits() {
    let mut host = Host::default();
    for invalid in [0, MAX_SOAK_TICKS + 1] {
        assert!(matches!(
            host.run_phase_summary(&AtomicBool::new(false), invalid),
            Err(HostError::InvalidProfileLimit)
        ));
    }
    let (run, summary) = host.run_phase_summary(&AtomicBool::new(false), 3).unwrap();
    assert_eq!(run.ticks, 3);
    assert_eq!(summary.timing.work.max(), Some(run.max_tick_time));
    assert_eq!(summary.overruns, run.overruns);
    for histogram in [
        &summary.timing.work,
        &summary.timing.start_lateness,
        &summary.commands,
        &summary.simulation,
        &summary.spatial_index,
        &summary.replication,
        &summary.unattributed,
    ] {
        assert_eq!(histogram.count(), run.ticks);
    }
    assert_eq!(summary.slowest().count(), 3);
    assert_eq!(summary.slowest().next().unwrap().work, run.max_tick_time);
    assert!(matches!(
        host.run_phase_summary(&AtomicBool::new(false), 1),
        Err(HostError::Stopped)
    ));
    let (stopped, empty) = Host::default()
        .run_phase_summary(&AtomicBool::new(true), MAX_SOAK_TICKS)
        .unwrap();
    assert_eq!(stopped.ticks, 0);
    assert_eq!(empty.timing.work.count(), 0);
    assert_eq!(empty.slowest().count(), 0);
}

#[test]
fn summary_has_one_sample_per_completed_tick_and_matches_run_max() {
    let mut host = Host::default();
    let (run, summary) = host.run_summary(&AtomicBool::new(false), 3).unwrap();
    assert_eq!(run.ticks, 3);
    assert_eq!(summary.work.count(), 3);
    assert_eq!(summary.start_lateness.count(), 3);
    assert_eq!(summary.work.max(), Some(run.max_tick_time));
    assert!(matches!(
        host.run_summary(&AtomicBool::new(false), 1),
        Err(HostError::Stopped)
    ));
}

#[test]
fn bounds_and_preexisting_stop_are_enforced() {
    let mut host = Host::default();
    for limit in [0, MAX_SOAK_TICKS + 1] {
        assert!(matches!(
            host.run_summary(&AtomicBool::new(false), limit),
            Err(HostError::InvalidProfileLimit)
        ));
    }
    let (run, summary) = host
        .run_summary(&AtomicBool::new(true), MAX_SOAK_TICKS)
        .unwrap();
    assert_eq!(run.ticks, 0);
    assert_eq!(summary.work.count(), 0);
    assert_eq!(summary.work.percentile(99), None);
}
#[test]
fn fixture_input_clock_has_exact_30hz_boundaries_and_coalesces_missed_slots() {
    use flare_server::soak::{DueInput, FixtureInputClock};
    use std::time::Duration;
    let mut clock = FixtureInputClock::new(6).unwrap();
    assert_eq!(
        clock.poll(Duration::ZERO),
        Some(DueInput {
            sequence: 1,
            coalesced: 0
        })
    );
    assert_eq!(clock.poll(Duration::from_nanos(33_333_333)), None);
    assert_eq!(
        clock.poll(Duration::from_nanos(33_333_334)),
        Some(DueInput {
            sequence: 2,
            coalesced: 0
        })
    );
    assert_eq!(
        clock.poll(Duration::from_millis(100)),
        Some(DueInput {
            sequence: 4,
            coalesced: 1
        })
    );
    assert_eq!(clock.poll(Duration::from_millis(99)), None);
    assert_eq!(clock.remaining(), 2);
    assert_eq!(
        clock.poll(Duration::MAX),
        Some(DueInput {
            sequence: 6,
            coalesced: 1
        })
    );
    assert_eq!(clock.poll(Duration::MAX), None);
    assert_eq!(clock.remaining(), 0);
}

#[test]
fn fixture_input_clock_exact_limit_and_invalid_limits() {
    use flare_server::soak::FixtureInputClock;
    use flare_server::MAX_SOAK_TICKS;
    use std::time::Duration;
    assert!(FixtureInputClock::new(0).is_none());
    assert!(FixtureInputClock::new(MAX_SOAK_TICKS + 1).is_none());
    let mut clock = FixtureInputClock::new(MAX_SOAK_TICKS).unwrap();
    let first = clock.poll(Duration::ZERO).unwrap();
    let final_due = clock.poll(Duration::MAX).unwrap();
    assert_eq!(first.sequence, 1);
    assert_eq!(final_due.sequence, MAX_SOAK_TICKS);
    assert_eq!(final_due.coalesced, MAX_SOAK_TICKS - 2);
    assert_eq!(clock.remaining(), 0);
}
