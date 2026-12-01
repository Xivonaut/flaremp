use flare_server::{
    soak::{
        fixture_movement, Bound, DeadlineClass, DeadlineSummary, Histogram, PhaseTimingSummary,
        DEADLINE_SAMPLE_LIMIT, SLOW_TICK_LIMIT, WORK_WINDOW_TICKS,
    },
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
        replica: flare_sync::ReplicaPhases {
            relevance: Duration::from_millis(1),
            staging: Duration::from_millis(1),
            selection: Duration::from_micros(500),
            frame: Duration::from_micros(500),
            ..Default::default()
        },
        enqueue: Duration::from_micros(500),
    };
    for tick in 1..=20 {
        summary.record(
            TickTiming {
                tick,
                started_at: now,
                work: Duration::from_millis(14 + tick),
                start_lateness: Duration::from_micros(tick),
                deadline_budget: Duration::from_millis(33),
                deadline_excess: if tick >= 19 {
                    Duration::from_micros((tick - 19) * 1000 + tick)
                } else {
                    Duration::ZERO
                },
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
            deadline_budget: Duration::from_millis(35),
            deadline_excess: Duration::ZERO,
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
            deadline_budget: Duration::from_millis(33),
            deadline_excess: Duration::ZERO,
            overrun: false,
        },
        phases,
    );
    assert_eq!(summary.target_misses, 11);
    assert_eq!(summary.overruns, 2);
    assert_eq!(summary.timing.deadlines.excess.count(), 2);
    assert_eq!(summary.timing.deadlines.combined, 1);
    assert_eq!(summary.timing.deadlines.work_over_budget, 1);
    assert_eq!(summary.timing.work.count(), 22);
    assert_eq!(summary.unattributed.count(), 22);
    assert_eq!(
        summary.replication_other.max(),
        Some(Duration::from_micros(500))
    );
    assert_eq!(summary.replication_relevance.count(), 22);
    assert_eq!(
        summary.replication_selection.max(),
        Some(Duration::from_micros(500))
    );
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
    // Six additional fixed histograms; independent of tick/peer count.
    assert!(std::mem::size_of::<PhaseTimingSummary>() < 128 * 1024);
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
    assert_eq!(summary.timing.deadlines.excess.count(), run.overruns);
    for histogram in [
        &summary.timing.work,
        &summary.timing.start_lateness,
        &summary.commands,
        &summary.simulation,
        &summary.spatial_index,
        &summary.replication,
        &summary.replication_relevance,
        &summary.replication_staging,
        &summary.replication_selection,
        &summary.replication_frame,
        &summary.replication_enqueue,
        &summary.replication_other,
        &summary.unattributed,
    ] {
        assert_eq!(histogram.count(), run.ticks);
    }
    assert_eq!(summary.slowest().count(), 3);
    assert_eq!(summary.work_windows.completed, 0);
    assert_eq!(summary.work_windows.partial().unwrap().ticks, 3);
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
    assert_eq!(empty.timing.deadlines.excess.count(), 0);
    assert_eq!(empty.slowest().count(), 0);
    assert_eq!(empty.work_windows.partial(), None);
}

#[test]
fn both_paced_summary_modes_publish_exact_tick_starts() {
    use flare_server::soak::tick_start_clock;
    for phases in [false, true] {
        let mut host = Host::default();
        // Clock keys must be world ticks, not the run's local counter.
        host.tick_once().unwrap();
        let (clock, reader) = tick_start_clock();
        let stop = AtomicBool::new(false);
        let run = if phases {
            host.run_phase_summary_with_view_clock(&stop, 3, clock)
                .unwrap()
                .0
        } else {
            host.run_summary_with_view_clock(&stop, 3, clock).unwrap().0
        };
        let now = Instant::now();
        assert_eq!(run.ticks, 3);
        assert_eq!(reader.latency(1, now), None);
        let first = reader.latency(2, now).unwrap();
        let last = reader.latency(4, now).unwrap();
        assert!(first > last);
        assert_eq!(reader.latency(5, now), None);
    }
    let (clock, reader) = tick_start_clock();
    let stopped = Host::default()
        .run_summary_with_view_clock(&AtomicBool::new(true), 3, clock)
        .unwrap()
        .0;
    assert_eq!(stopped.ticks, 0);
    assert_eq!(reader.latency(1, Instant::now()), None);
}

#[test]
fn windowed_summary_keeps_exact_threshold_and_excludes_partial_tail() {
    let mut summary = PhaseTimingSummary::default();
    let now = Instant::now();
    for i in 0..(3 * WORK_WINDOW_TICKS + 2) {
        let offset = i % WORK_WINDOW_TICKS;
        let work = match i / WORK_WINDOW_TICKS {
            // Three misses still meet nearest-rank P99 at 300 samples,
            // even though the good samples round up to the target bucket.
            0 if offset < 3 => Duration::from_millis(25),
            0 => Duration::from_nanos(24_999_999),
            1 if offset < 4 => Duration::from_millis(25),
            1 => Duration::from_millis(1),
            2 if offset < 4 => Duration::from_millis(101),
            2 => Duration::from_millis(1),
            _ => Duration::from_millis(123),
        };
        summary.record(
            TickTiming {
                tick: 101 + i,
                started_at: now,
                work,
                start_lateness: Duration::ZERO,
                deadline_budget: Duration::from_millis(33),
                deadline_excess: work.saturating_sub(Duration::from_millis(33)),
                overrun: work > Duration::from_millis(33),
            },
            TickPhases::default(),
        );
    }
    let windows = &summary.work_windows;
    assert_eq!(windows.completed, 3);
    assert_eq!(windows.failed, 2);
    let first = windows.first.unwrap();
    assert_eq!(
        (first.first_tick, first.last_tick, first.ticks),
        (101, 400, 300)
    );
    assert_eq!(first.p99, Bound::AtMost(Duration::from_millis(25)));
    assert!(first.p99_target_met());
    let last = windows.last.unwrap();
    assert_eq!((last.first_tick, last.last_tick), (701, 1000));
    assert_eq!(last.p99, Bound::Above(Duration::from_millis(100)));
    assert_eq!(last.overruns, 4);
    assert!(!last.p99_target_met());
    assert_eq!(windows.worst, Some(last));
    let partial = windows.partial().unwrap();
    assert_eq!(
        (partial.first_tick, partial.last_tick, partial.ticks),
        (1001, 1002, 2)
    );
    assert!(!partial.p99_target_met());
    assert_eq!(summary.target_misses, 13);
    assert_eq!(summary.overruns, 6);
}

#[test]
fn deadline_misses_keep_exact_classes_and_largest_excess_not_largest_work() {
    let mut summary = DeadlineSummary::default();
    let budget = Duration::from_nanos(33_333_334);
    let now = Instant::now();
    let sample = |tick, work: Duration, late: Duration| {
        let excess = (work + late).saturating_sub(budget);
        TickTiming {
            tick,
            started_at: now,
            work,
            start_lateness: late,
            deadline_budget: budget,
            deadline_excess: excess,
            overrun: !excess.is_zero(),
        }
    };
    let ns = Duration::from_nanos;
    summary.record(sample(1, budget, Duration::ZERO));
    assert_eq!(summary.excess.count(), 0);
    assert_eq!(summary.worst().count(), 0);
    summary.record(sample(2, budget + ns(1), Duration::ZERO));
    summary.record(sample(3, ns(1), budget));
    summary.record(sample(4, budget + ns(1), budget));
    summary.record(sample(5, budget, ns(1)));
    assert_eq!(summary.work_over_budget, 1);
    assert_eq!(summary.late_start_exhausted, 1);
    assert_eq!(summary.both, 1);
    assert_eq!(summary.combined, 1);
    assert_eq!(summary.excess.count(), 4);
    let classes: Vec<_> = summary.worst().map(|s| (s.tick, s.class)).collect();
    assert_eq!(
        classes,
        [
            (4, DeadlineClass::Both),
            (2, DeadlineClass::WorkOverBudget),
            (3, DeadlineClass::LateStartExhaustedBudget),
            (5, DeadlineClass::Combined),
        ]
    );
    for tick in (10..=100).rev() {
        summary.record(sample(tick, ns(1), Duration::from_millis(150)));
    }
    assert_eq!(summary.excess.count(), 95);
    assert_eq!(summary.late_start_exhausted, 92);
    assert_eq!(summary.excess.overflow(), 91);
    assert_eq!(summary.worst().count(), DEADLINE_SAMPLE_LIMIT);
    assert_eq!(
        summary.worst().map(|s| s.tick).collect::<Vec<_>>(),
        (10..18).collect::<Vec<_>>()
    );
    assert_eq!(
        summary.excess.max(),
        Some(Duration::from_millis(150) + ns(1) - budget)
    );
}

#[test]
fn oscillating_fixture_movement_reverses_at_sequence_boundaries_without_catch_up() {
    use flare_core::{advance_position, Vec3};
    for (sequence, x) in [
        (1, 1.0),
        (30, 1.0),
        (31, -1.0),
        (60, -1.0),
        (61, 1.0),
        (90, 1.0),
        (91, -1.0),
        (MAX_SOAK_TICKS, -1.0),
    ] {
        let input = fixture_movement(sequence, true);
        assert_eq!((input.sequence, input.x, input.y), (sequence, x, 0.0));
        assert_eq!(fixture_movement(sequence, false).x, 1.0);
    }
    let mut position = Vec3::default();
    for sequence in 1..=600 {
        position = advance_position(position, fixture_movement(sequence, true)).unwrap();
        assert!(position.x.abs() <= 6.001);
    }
    assert!(position.x.abs() < 0.001);
}

#[test]
fn summary_has_one_sample_per_completed_tick_and_matches_run_max() {
    let mut host = Host::default();
    let (run, summary) = host.run_summary(&AtomicBool::new(false), 3).unwrap();
    assert_eq!(run.ticks, 3);
    assert_eq!(summary.work.count(), 3);
    assert_eq!(summary.start_lateness.count(), 3);
    assert_eq!(summary.work.max(), Some(run.max_tick_time));
    assert_eq!(summary.deadlines.excess.count(), run.overruns);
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
    assert_eq!(summary.deadlines.excess.count(), 0);
    assert_eq!(summary.deadlines.worst().count(), 0);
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
