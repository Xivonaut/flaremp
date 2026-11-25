use flare_server::{
    soak::{Bound, Histogram},
    Host, HostError, MAX_SOAK_TICKS,
};
use std::{sync::atomic::AtomicBool, time::Duration};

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
