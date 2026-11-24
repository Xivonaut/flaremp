use flare_client::entity_stream::*;
use flare_core::{Entity, EntityId, EntityKind, Vec3};
use flare_sync::{ClientView, Snapshot, MAX_VISIBLE};
use std::{
    thread,
    time::{Duration, Instant},
};

fn entity(id: u64, x: f32, dimension: u32) -> Entity {
    Entity {
        id: EntityId(id),
        kind: if id == 1 {
            EntityKind::Player
        } else {
            EntityKind::Object
        },
        dimension,
        position: Vec3::new(x, 0.0, 0.0),
    }
}
fn apply(view: &mut ClientView, tick: u64, dimension: u32, entities: &[Entity]) {
    assert!(view.apply(&Snapshot {
        tick,
        baseline: None,
        last_input: 0,
        upserts: std::iter::once(entity(1, 0.0, dimension))
            .chain(entities.iter().copied())
            .collect(),
        removes: vec![]
    }));
}
fn stream(actions: usize, inflight: usize) -> EntityStream {
    EntityStream::new(
        EntityId(1),
        1,
        StreamPolicy::new(actions, inflight).unwrap(),
    )
    .unwrap()
}
fn load(report: &FrameReport) -> LoadJob {
    report
        .actions
        .iter()
        .find_map(|a| {
            if let StreamAction::Load(job) = a {
                Some(*job)
            } else {
                None
            }
        })
        .unwrap()
}

#[test]
fn invalid_policy_and_view_fail_without_mutation() {
    assert_eq!(StreamPolicy::new(0, 1), Err(StreamError::InvalidPolicy));
    assert_eq!(
        StreamPolicy::new(1, MAX_STREAM_INFLIGHT + 1),
        Err(StreamError::InvalidPolicy)
    );
    assert!(matches!(
        EntityStream::new(EntityId(1), 0, StreamPolicy::default()),
        Err(StreamError::InvalidIdentity)
    ));
    let mut s = stream(4, 2);
    let mut view = ClientView::default();
    assert_eq!(s.sync(&view), Err(StreamError::NoView));
    apply(&mut view, 1, 0, &[entity(2, 1.0, 0)]);
    s.sync(&view).unwrap();
    let job = load(&s.frame());
    let before = s.stats();
    assert_eq!(s.sync(&view), Err(StreamError::StaleView));
    apply(&mut view, 2, 0, &[entity(2, 1.0, 1)]);
    assert_eq!(s.sync(&view), Err(StreamError::InvalidView));
    assert_eq!(s.stats(), before);
    assert_eq!(
        s.complete(Completion::new(job, LoadResult::Prepared)),
        CompletionStatus::Ready
    );
}

#[test]
fn honors_work_and_inflight_limits_with_near_tiebreak_and_fair_age() {
    let mut s = stream(1, 2);
    let mut view = ClientView::default();
    apply(&mut view, 1, 0, &[entity(2, 100.0, 0), entity(3, 2.0, 0)]);
    s.sync(&view).unwrap();
    let near = load(&s.frame());
    assert_eq!(near.ticket().entity(), EntityId(3));
    apply(
        &mut view,
        2,
        0,
        &[entity(2, 100.0, 0), entity(3, 2.0, 0), entity(4, 1.0, 0)],
    );
    s.sync(&view).unwrap();
    let old = load(&s.frame());
    assert_eq!(old.ticket().entity(), EntityId(2));
    let blocked = s.frame();
    assert!(blocked.actions.is_empty() && blocked.slot_backpressure);
    assert_eq!(blocked.stats.inflight, 2);
    assert_eq!(
        s.complete(Completion::new(near, LoadResult::Prepared)),
        CompletionStatus::Ready
    );
    assert!(matches!(
        s.frame().actions.as_slice(),
        [StreamAction::Activate { .. }]
    ));
    assert_eq!(load(&s.frame()).ticket().entity(), EntityId(4));
}

#[test]
fn in_flight_pose_changes_coalesce_and_activation_uses_latest_state() {
    let mut s = stream(6, 4);
    let mut view = ClientView::default();
    apply(&mut view, 1, 0, &[entity(2, 1.0, 0)]);
    s.sync(&view).unwrap();
    let job = load(&s.frame());
    assert_eq!(s.visible_entity(EntityId(2)), None);
    apply(&mut view, 2, 0, &[entity(2, 5.0, 0)]);
    s.sync(&view).unwrap();
    assert!(s.frame().actions.is_empty());
    assert_eq!(
        s.complete(Completion::new(job, LoadResult::Prepared)),
        CompletionStatus::Ready
    );
    assert_eq!(s.visible_entity(EntityId(2)), None);
    let activated = s.frame();
    assert_eq!(
        activated.actions,
        [StreamAction::Activate {
            ticket: job.ticket(),
            entity: entity(2, 5.0, 0)
        }]
    );
    assert_eq!(s.visible_entity(EntityId(2)), Some(entity(2, 5.0, 0)));
    apply(&mut view, 3, 0, &[entity(2, 6.0, 0)]);
    s.sync(&view).unwrap();
    assert!(s.frame().actions.is_empty());
    assert_eq!(s.visible_entity(EntityId(2)), Some(entity(2, 6.0, 0)));
}

#[test]
fn cancel_does_not_free_slot_until_completion_and_reentry_fences_old_generation() {
    let mut s = stream(4, 1);
    let mut view = ClientView::default();
    apply(&mut view, 1, 0, &[entity(2, 1.0, 0)]);
    s.sync(&view).unwrap();
    let old = load(&s.frame());
    apply(&mut view, 2, 0, &[]);
    s.sync(&view).unwrap();
    assert_eq!(s.frame().actions, [StreamAction::Cancel(old.ticket())]);
    assert_eq!(s.stats().inflight, 1);
    apply(&mut view, 3, 0, &[entity(2, 3.0, 0)]);
    s.sync(&view).unwrap();
    assert!(s.frame().actions.is_empty());
    assert_eq!(
        s.complete(Completion::new(old, LoadResult::Prepared)),
        CompletionStatus::Stale
    );
    let new = load(&s.frame());
    assert_ne!(new.ticket(), old.ticket());
    assert_eq!(
        s.complete(Completion::new(old, LoadResult::Prepared)),
        CompletionStatus::Unknown
    );
    assert_eq!(
        s.complete(Completion::new(new, LoadResult::Prepared)),
        CompletionStatus::Ready
    );
    s.frame();
    assert_eq!(s.visible_entity(EntityId(2)), Some(entity(2, 3.0, 0)));
}

#[test]
fn dimension_kind_and_leaving_hide_immediately_and_retire_with_budget() {
    let mut s = stream(1, 2);
    let mut view = ClientView::default();
    apply(&mut view, 1, 0, &[entity(2, 1.0, 0)]);
    s.sync(&view).unwrap();
    let old = load(&s.frame());
    s.complete(Completion::new(old, LoadResult::Prepared));
    s.frame();
    apply(&mut view, 2, 1, &[entity(2, 1.0, 1)]);
    s.sync(&view).unwrap();
    assert_eq!(s.visible_entity(EntityId(2)), None);
    assert_eq!(s.stats().retiring, 1);
    assert_eq!(s.frame().actions, [StreamAction::Retire(old.ticket())]);
    let job = load(&s.frame());
    assert_ne!(job.ticket(), old.ticket());
    s.complete(Completion::new(job, LoadResult::Prepared));
    let mut changed = entity(2, 1.0, 1);
    changed.kind = EntityKind::Vehicle;
    apply(&mut view, 3, 1, &[changed]);
    s.sync(&view).unwrap();
    // Ready marker discarded before activation; reload uses the new static kind.
    assert_eq!(s.stats().ready, 0);
    let next = load(&s.frame());
    assert_eq!(next.kind(), EntityKind::Vehicle);
    s.complete(Completion::new(next, LoadResult::Prepared));
    s.frame();
    apply(&mut view, 4, 1, &[]);
    s.sync(&view).unwrap();
    assert_eq!(s.visible_entity(EntityId(2)), None);
}

#[test]
fn failed_job_does_not_retry_automatically_and_foreign_epoch_cannot_complete() {
    let mut view = ClientView::default();
    apply(&mut view, 1, 0, &[entity(2, 1.0, 0)]);
    let mut old = stream(2, 2);
    old.sync(&view).unwrap();
    let job = load(&old.frame());
    let mut new = EntityStream::new(EntityId(1), 2, StreamPolicy::default()).unwrap();
    new.sync(&view).unwrap();
    let new_job = load(&new.frame());
    assert_eq!(
        new.complete(Completion::new(job, LoadResult::Prepared)),
        CompletionStatus::Unknown
    );
    assert_eq!(
        new.complete(Completion::new(new_job, LoadResult::Failed)),
        CompletionStatus::Failed
    );
    assert_eq!(new.stats().failed, 1);
    apply(&mut view, 2, 0, &[entity(2, 2.0, 0)]);
    new.sync(&view).unwrap();
    assert!(new.frame().actions.is_empty());
    apply(&mut view, 3, 0, &[]);
    new.sync(&view).unwrap();
    apply(&mut view, 4, 0, &[entity(2, 2.0, 0)]);
    new.sync(&view).unwrap();
    assert_ne!(load(&new.frame()).ticket(), new_job.ticket());
}

#[test]
fn full_visible_churn_cannot_grow_outstanding_jobs_without_acknowledgements() {
    let mut s = stream(32, 16);
    let mut view = ClientView::default();
    let mut jobs = Vec::new();
    for tick in 1..=100 {
        let entities: Vec<_> = (0..MAX_VISIBLE - 1)
            .map(|i| entity(2 + tick * 1000 + i as u64, i as f32, 0))
            .collect();
        apply(&mut view, tick, 0, &entities);
        s.sync(&view).unwrap();
        let report = s.frame();
        assert!(report.actions.len() <= 32);
        assert!(report.stats.slots <= MAX_STREAM_SLOTS && report.stats.inflight <= 16);
        jobs.extend(report.actions.iter().filter_map(|a| {
            if let StreamAction::Load(job) = a {
                Some(*job)
            } else {
                None
            }
        }));
    }
    assert_eq!(jobs.len(), 16);
    for job in jobs {
        assert_eq!(
            s.complete(Completion::new(job, LoadResult::Cancelled)),
            CompletionStatus::Stale
        );
    }
    assert_eq!(s.stats().inflight, 0);
    assert_eq!(s.frame().stats.inflight, 16);
}

#[test]
fn full_resident_replacement_hides_old_set_and_bounds_combined_slots() {
    let mut s = stream(32, 16);
    let mut view = ClientView::default();
    let original: Vec<_> = (0..MAX_VISIBLE - 1)
        .map(|i| entity(i as u64 + 2, i as f32, 0))
        .collect();
    apply(&mut view, 1, 0, &original);
    s.sync(&view).unwrap();
    for _ in 0..100 {
        let report = s.frame();
        assert!(report.stats.slots <= MAX_STREAM_SLOTS);
        for action in report.actions {
            if let StreamAction::Load(job) = action {
                assert_eq!(
                    s.complete(Completion::new(job, LoadResult::Prepared)),
                    CompletionStatus::Ready
                );
            }
        }
        if s.stats().visible == MAX_VISIBLE - 1 {
            break;
        }
    }
    assert_eq!(s.stats().visible, MAX_VISIBLE - 1);
    let replacement: Vec<_> = (0..MAX_VISIBLE - 1)
        .map(|i| entity(i as u64 + 2000, i as f32, 0))
        .collect();
    apply(&mut view, 2, 0, &replacement);
    s.sync(&view).unwrap();
    assert_eq!(s.stats().visible, 0);
    assert_eq!(s.stats().retiring, MAX_VISIBLE - 1);
    for e in original {
        assert_eq!(s.visible_entity(e.id), None);
    }
    for _ in 0..100 {
        let report = s.frame();
        assert!(report.actions.len() <= 32 && report.stats.slots <= MAX_STREAM_SLOTS);
        for action in report.actions {
            if let StreamAction::Load(job) = action {
                s.complete(Completion::new(job, LoadResult::Prepared));
            }
        }
        if s.stats().visible == MAX_VISIBLE - 1 {
            break;
        }
    }
    assert_eq!(s.stats().visible, MAX_VISIBLE - 1);
    assert_eq!(s.stats().retiring, 0);
}

#[test]
fn local_worker_prepares_off_thread_and_shutdown_does_not_wait_on_full_results() {
    let worker = FixtureLoadWorker::new(2).unwrap();
    let mut s = stream(4, 2);
    let mut view = ClientView::default();
    apply(&mut view, 1, 0, &[entity(2, 1.0, 0), entity(3, 2.0, 0)]);
    s.sync(&view).unwrap();
    for action in s.frame().actions {
        if let StreamAction::Load(job) = action {
            worker.try_submit(job).unwrap();
        }
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    while s.stats().inflight > 0 && Instant::now() < deadline {
        if let Ok(result) = worker.try_receive() {
            assert_eq!(s.complete(result), CompletionStatus::Ready);
        } else {
            thread::yield_now();
        }
    }
    assert_eq!(s.stats().ready, 2);
    assert_eq!(s.frame().stats.visible, 2);
    // Pure worker has no external I/O; dropping channels releases both waits.
    let idle = FixtureLoadWorker::new(1).unwrap();
    let mut another = stream(4, 2);
    another.sync(&view).unwrap();
    use std::sync::mpsc::TrySendError;
    for action in another.frame().actions {
        if let StreamAction::Load(mut job) = action {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                match idle.try_submit(job) {
                    Ok(()) => break,
                    Err(TrySendError::Full(returned)) if Instant::now() < deadline => {
                        job = returned;
                        thread::yield_now();
                    }
                    other => panic!("fixture worker submit failed: {other:?}"),
                }
            }
        }
    }
    drop(idle);
}
