use flare_client::ClockPolicy;
use flare_sim::impairment::{run, run_prediction, run_prediction_with_clock, Scenario};
use flare_sync::ReplicationPolicy;

#[test]
fn paced_owned_recovery_preserves_virtual_results_and_records_full_loop() {
    use flare_sim::impairment::{
        profile_paced_owned_budgeted_recovery, run_owned_budgeted_recovery, OwnedRecoveryBudget,
    };
    let scenario = Scenario {
        players: 2,
        entities: 100,
        movement_ticks: 60,
        settle_ticks: 60,
        clustered: true,
        policy: Some(ReplicationPolicy::new(1024).unwrap()),
    };
    let budget = OwnedRecoveryBudget {
        aggregate_bytes: 150_000,
        keyframe_bytes: 8 * flare_sync::MAX_FULL_FRAME_BYTES,
    };
    let expected = run_owned_budgeted_recovery(scenario, budget);
    let (actual, timing) = profile_paced_owned_budgeted_recovery(scenario, budget);
    assert_eq!(actual, expected);
    let p = timing.pacing.unwrap();
    assert_eq!(p.samples, 137);
    assert!(p.elapsed_us >= 136 * 1_000_000 / 30);
    assert!(p.loop_p99_us <= p.loop_max_us && timing.p99_us <= timing.max_us);
    assert!(p.deadline_overruns <= p.samples as u64);
    assert_eq!(
        p.dominant_overrun_counts.iter().sum::<u64>(),
        p.deadline_overruns
    );
    assert_eq!(p.worst_deadline.is_some(), p.deadline_overruns > 0);
    if let Some(sample) = p.worst_deadline {
        assert!((1..=137).contains(&sample.tick));
        assert_eq!(sample.excess_us, p.max_deadline_excess_us);
        assert!(
            sample.deliveries + sample.aggregate_deferrals + sample.keyframe_deferrals
                <= scenario.players
        );
        assert!(sample.payload_bytes <= budget.aggregate_bytes);
        assert!(sample.keyframe_bytes <= budget.keyframe_bytes);
    }
}

#[test]
fn concurrent_owned_worlds_pool_samples_and_preserve_reference() {
    use flare_sim::impairment::{
        profile_owned_scale, run_retained_owned_recovery, OwnedRecoveryBudget,
    };
    let scenario = Scenario {
        players: 2,
        entities: 100,
        movement_ticks: 60,
        settle_ticks: 60,
        clustered: true,
        policy: Some(ReplicationPolicy::new(1024).unwrap()),
    };
    let budget = OwnedRecoveryBudget {
        aggregate_bytes: 150_000,
        keyframe_bytes: 8 * flare_sync::MAX_FULL_FRAME_BYTES,
    };
    let expected = run_retained_owned_recovery(scenario, budget, 1);
    let scale = profile_owned_scale(scenario, budget, 1, 2);
    assert_eq!((scale.clients, scale.entities), (4, 200));
    assert!(scale.common_active_us > 0);
    assert_eq!(scale.pooled_host.samples, 274);
    assert_eq!(scale.pooled_loop.samples, 274);
    assert_eq!(
        scale.logical_downstream_bytes,
        2 * expected.downstream.offered_bytes
    );
    assert_eq!(
        scale.pooled_host.max_us,
        scale.worlds.iter().map(|w| w.timing.max_us).max().unwrap()
    );
    for (i, w) in scale.worlds.iter().enumerate() {
        assert_eq!(w.world, i);
        assert_eq!(w.report, expected);
    }
}

#[test]
fn fixed_retained_timing_preserves_report_and_bounded_cycle_windows() {
    use flare_sim::impairment::{
        profile_fixed_retained_owned_recovery, run_retained_owned_recovery, OwnedRecoveryBudget,
    };
    let scenario = Scenario {
        players: 2,
        entities: 100,
        movement_ticks: 60,
        settle_ticks: 60,
        clustered: true,
        policy: Some(ReplicationPolicy::new(1024).unwrap()),
    };
    let budget = OwnedRecoveryBudget {
        aggregate_bytes: 150_000,
        keyframe_bytes: 8 * flare_sync::MAX_FULL_FRAME_BYTES,
    };
    let reference = run_retained_owned_recovery(scenario, budget, 2);
    let (unpaced, unpaced_timing) =
        profile_fixed_retained_owned_recovery(scenario, budget, 2, false);
    assert_eq!(unpaced, reference);
    assert!(unpaced_timing.pacing.is_none());
    let unpaced_fixed = unpaced_timing.fixed.unwrap();
    assert_eq!(unpaced_fixed.host.samples, 274);
    assert_eq!(unpaced_fixed.fixture_loop.samples, 0);
    assert!(unpaced_fixed.fixture_loop.p99.is_none());
    assert_eq!(unpaced_fixed.completed_windows, 2);
    let (report, timing) = profile_fixed_retained_owned_recovery(scenario, budget, 2, true);
    assert_eq!(report, reference);
    let fixed = timing.fixed.unwrap();
    assert_eq!(fixed.host.samples, 274);
    assert_eq!(fixed.fixture_loop.samples, 274);
    for phase in fixed
        .phases
        .iter()
        .chain(&fixed.host_phases)
        .chain(&fixed.replication_phases)
    {
        assert_eq!(phase.samples, 274);
    }
    assert_eq!(fixed.completed_windows, 2);
    let first = fixed.first_window.unwrap();
    let last = fixed.last_window.unwrap();
    assert_eq!((first.end_tick, last.end_tick), (137, 274));
    assert_eq!((first.host.samples, last.host.samples), (137, 137));
    assert_eq!(
        (first.fixture_loop.samples, last.fixture_loop.samples),
        (137, 137)
    );
    assert_eq!(
        first.deadline_overruns + last.deadline_overruns,
        timing.pacing.unwrap().deadline_overruns
    );
    assert_eq!(
        fixed.worst_window.unwrap().fixture_loop.max_us,
        fixed.fixture_loop.max_us
    );
}

#[test]
fn paced_control_preserves_report_without_subphase_samples() {
    use flare_sim::impairment::{
        profile_fixed_retained_owned_control, profile_fixed_retained_owned_recovery,
        OwnedRecoveryBudget,
    };
    let scenario = Scenario {
        players: 2,
        entities: 100,
        movement_ticks: 60,
        settle_ticks: 60,
        clustered: true,
        policy: Some(ReplicationPolicy::new(1024).unwrap()),
    };
    let budget = OwnedRecoveryBudget {
        aggregate_bytes: 150_000,
        keyframe_bytes: 8 * flare_sync::MAX_FULL_FRAME_BYTES,
    };
    let (reference, profile) = profile_fixed_retained_owned_recovery(scenario, budget, 1, true);
    let (actual, control) = profile_fixed_retained_owned_control(scenario, budget, 1);
    assert_eq!(actual, reference);
    let work = profile.replica_work.unwrap();
    assert!(
        work.adaptive_no_baseline > 0
            && work.adaptive_carried > 0
            && work.carried_clone_records > 0
    );
    assert!(work.admitted_candidates <= work.candidate_records);
    assert!(control.replica_work.is_none());
    let summary = control.fixed.unwrap();
    assert_eq!(summary.host.samples, 137);
    assert_eq!(summary.fixture_loop.samples, 137);
    assert!(summary.phases.iter().all(|s| s.samples == 137));
    assert!(summary
        .host_phases
        .iter()
        .chain(&summary.replication_phases)
        .all(|s| s.samples == 0 && s.p99.is_none()));
    assert!(control
        .pacing
        .unwrap()
        .worst_deadline
        .is_none_or(|s| s.replica_work.is_none()));
}

#[test]
fn retained_owned_recovery_preserves_global_ticks_and_cumulative_accounting() {
    use flare_sim::impairment::{
        run_owned_budgeted_recovery, run_retained_owned_recovery, OwnedRecoveryBudget,
    };
    let budget = OwnedRecoveryBudget {
        aggregate_bytes: 150_000,
        keyframe_bytes: 8 * flare_sync::MAX_FULL_FRAME_BYTES,
    };
    for clustered in [false, true] {
        let scenario = Scenario {
            players: 2,
            entities: 100,
            movement_ticks: 60,
            settle_ticks: 60,
            clustered,
            policy: Some(ReplicationPolicy::new(1024).unwrap()),
        };
        assert_eq!(
            run_retained_owned_recovery(scenario, budget, 1),
            run_owned_budgeted_recovery(scenario, budget)
        );
        let report = run_retained_owned_recovery(scenario, budget, 3);
        assert_eq!(report, run_retained_owned_recovery(scenario, budget, 3));
        assert_eq!(report.converged_clients, 6);
        assert_eq!(report.expired_clients, 6);
        assert_eq!(report.baseline_resets, 6);
        assert_eq!(report.baseline_recovered, 6);
        assert_eq!(report.resumed_clients, 6);
        assert_eq!(report.reconnect_ready, 6);
        assert_eq!(report.retained_cycles.len(), 3);
        for (i, cycle) in report.retained_cycles.iter().enumerate() {
            assert_eq!(cycle.end_tick, (i as u64 + 1) * 137);
            assert_eq!(cycle.converged_clients, 2);
            assert_eq!(cycle.expired_clients, 2);
            assert_eq!(cycle.baseline_recovered, 2);
            assert_eq!(cycle.reconnect_ready, 2);
            assert_eq!(
                cycle.deliveries + cycle.aggregate_deferrals + cycle.keyframe_deferrals,
                2 * 134
            );
            assert!(cycle.min_client_deliveries > 0 && cycle.max_consecutive_deferrals < 32);
        }
        assert_eq!(
            report.downstream.offered + report.aggregate_deferrals + report.keyframe_deferrals,
            2 * 3 * (137 - 3)
        );
        assert_eq!(
            report.upstream.overflow + report.downstream.overflow + report.host_backpressure,
            0
        );
        assert!(report.peak_tick_payload_bytes <= budget.aggregate_bytes);
        assert!(report.peak_tick_keyframe_bytes <= budget.keyframe_bytes);
    }
}

#[test]
fn retained_cycle_fairness_accounts_for_real_deferrals() {
    use flare_sim::impairment::{run_retained_owned_recovery, OwnedRecoveryBudget};
    let scenario = Scenario {
        players: 8,
        entities: 616,
        movement_ticks: 120,
        settle_ticks: 60,
        clustered: true,
        policy: Some(ReplicationPolicy::new(1024).unwrap()),
    };
    let budget = OwnedRecoveryBudget {
        aggregate_bytes: flare_server::MAX_LEASE_POSE_DELIVERY_BYTES,
        keyframe_bytes: flare_sync::MAX_FULL_FRAME_BYTES,
    };
    let r = run_retained_owned_recovery(scenario, budget, 2);
    assert_eq!(r, run_retained_owned_recovery(scenario, budget, 2));
    assert_eq!(r.retained_cycles.len(), 2);
    for cycle in &r.retained_cycles {
        assert!(cycle.aggregate_deferrals > 0);
        assert!(cycle.min_client_deliveries > 0 && cycle.max_consecutive_deferrals < 32);
        assert_eq!(
            cycle.deliveries + cycle.aggregate_deferrals + cycle.keyframe_deferrals,
            8 * 194
        );
        assert_eq!(
            (
                cycle.baseline_recovered,
                cycle.reconnect_ready,
                cycle.converged_clients,
                cycle.expired_clients
            ),
            (8, 8, 8, 8)
        );
    }
    assert_eq!(
        r.retained_cycles.iter().map(|c| c.deliveries).sum::<u64>(),
        r.downstream.offered
    );
    assert_eq!(
        r.retained_cycles
            .iter()
            .map(|c| c.aggregate_deferrals)
            .sum::<u64>(),
        r.aggregate_deferrals
    );
    assert_eq!(
        r.retained_cycles
            .iter()
            .map(|c| c.keyframe_deferrals)
            .sum::<u64>(),
        r.keyframe_deferrals
    );
}

#[test]
fn capped_owned_recovery_preserves_delivery_fairness_and_exact_accounting() {
    use flare_server::MAX_LEASE_POSE_DELIVERY_BYTES;
    use flare_sim::impairment::{run_owned_budgeted_recovery, OwnedRecoveryBudget};
    for aggregate in [
        MAX_LEASE_POSE_DELIVERY_BYTES,
        2 * MAX_LEASE_POSE_DELIVERY_BYTES,
    ] {
        let scenario = Scenario {
            players: 8,
            entities: 616,
            movement_ticks: 120,
            settle_ticks: 60,
            clustered: true,
            policy: Some(ReplicationPolicy::new(1024).unwrap()),
        };
        let budget = OwnedRecoveryBudget {
            aggregate_bytes: aggregate,
            keyframe_bytes: flare_sync::MAX_FULL_FRAME_BYTES,
        };
        let r = run_owned_budgeted_recovery(scenario, budget);
        assert_eq!(r, run_owned_budgeted_recovery(scenario, budget));
        assert_eq!(
            (
                r.baseline_recovered,
                r.reconnect_ready,
                r.converged_clients,
                r.expired_clients
            ),
            (8, 8, 8, 8)
        );
        assert!(
            r.peak_tick_payload_bytes <= budget.aggregate_bytes
                && r.peak_tick_keyframe_bytes <= budget.keyframe_bytes
        );
        assert!(r.max_consecutive_deferrals < 32 && r.min_client_deliveries > 0);
        assert!(r.max_baseline_recovery_ticks < 60 && r.max_reconnect_ticks < 60);
        assert_eq!(
            r.downstream.offered + r.aggregate_deferrals + r.keyframe_deferrals,
            8 * 194
        );
        assert_eq!(
            r.downstream.offered_bytes,
            r.snapshot_bytes + r.lease_bytes + r.pose_bytes + 12 * r.downstream.offered
        );
        assert_eq!(
            r.upstream.overflow + r.downstream.overflow + r.host_backpressure,
            0
        );
        if aggregate == MAX_LEASE_POSE_DELIVERY_BYTES {
            assert!(r.aggregate_deferrals > 0);
        } else {
            assert!(r.keyframe_deferrals > 0);
        }
        for link in [r.upstream, r.downstream] {
            assert_eq!(
                link.offered + link.duplicated,
                link.lost + link.delivered + link.overflow + link.fenced + link.pending as u64
            );
            assert_eq!(
                link.offered_bytes + link.duplicated_bytes,
                link.lost_bytes
                    + link.delivered_bytes
                    + link.overflow_bytes
                    + link.fenced_bytes
                    + link.pending_bytes as u64
            );
        }
    }
}

#[test]
fn owned_virtual_recovery_converges_after_cache_loss_and_endpoint_replacement() {
    use flare_sim::impairment::run_owned_recovery;
    for clustered in [false, true] {
        let scenario = Scenario {
            players: 8,
            entities: 100,
            movement_ticks: 120,
            settle_ticks: 60,
            clustered,
            policy: Some(ReplicationPolicy::new(128).unwrap()),
        };
        let report = run_owned_recovery(scenario);
        assert_eq!(report, run_owned_recovery(scenario));
        assert_eq!(
            (
                report.baseline_resets,
                report.baseline_recovered,
                report.resumed_clients,
                report.reconnect_ready,
                report.converged_clients,
                report.expired_clients
            ),
            (8, 8, 8, 8, 8, 8)
        );
        assert!(
            report.missing_baseline > 0
                && report.resync_requests > 0
                && report.stale_epoch_records_fenced > 0
        );
        assert!(report.max_baseline_recovery_ticks < 60 && report.max_reconnect_ticks < 60);
        assert!(report.upstream.lost > 0 && report.downstream.lost > 0 && report.stale > 0);
        assert_eq!(
            report.upstream.overflow + report.downstream.overflow + report.host_backpressure,
            0
        );
        assert_eq!(
            report.downstream.offered_bytes,
            report.snapshot_bytes
                + report.lease_bytes
                + report.pose_bytes
                + 12 * report.downstream.offered
        );
        for link in [report.upstream, report.downstream] {
            assert_eq!(
                link.offered + link.duplicated,
                link.lost + link.delivered + link.overflow + link.fenced + link.pending as u64
            );
            assert_eq!(
                link.offered_bytes + link.duplicated_bytes,
                link.lost_bytes
                    + link.delivered_bytes
                    + link.overflow_bytes
                    + link.fenced_bytes
                    + link.pending_bytes as u64
            );
        }
    }
}

#[test]
fn owned_pose_resync_recovers_discarded_client_baseline_without_replaying_old_pose() {
    use flare_client::{OwnedCorrection, OwnedPredictionError, OwnedPredictor};
    use flare_core::{AccountId, CharacterId, ConnectionId, EntityKind, Input, Vec3};
    use flare_protocol::{
        decode_lease_pose_view, decode_lease_view, decode_snapshot, encode_client,
        encode_owned_input,
        negotiation::{encode_offer, Offer, CAP_LEASE_POSE, CAP_LEASE_VIEW, CAP_OWNED_INPUT},
        record::{encode_record, RecordDecoder, RecordKind},
        ClientMessage, LeasePoseView, LeaseView,
    };
    use flare_server::{
        framed::{FramedLocalClient, SubmitState},
        Host,
    };
    use flare_sync::{ApplyStatus, ClientView, Snapshot};

    fn receive(client: &FramedLocalClient) -> (Snapshot, LeaseView, LeasePoseView) {
        let delivery = client.try_receive_lease_delivery().unwrap();
        let decode = |kind, bytes: &[u8]| {
            RecordDecoder::new(kind)
                .push(bytes)
                .unwrap()
                .payload
                .unwrap()
        };
        (
            decode_snapshot(&decode(RecordKind::Server, &delivery.snapshot)).unwrap(),
            decode_lease_view(&decode(RecordKind::LeaseView, &delivery.lease_view)).unwrap(),
            decode_lease_pose_view(&decode(
                RecordKind::LeasePoseView,
                &delivery.lease_pose.unwrap(),
            ))
            .unwrap(),
        )
    }
    fn control(client: &mut FramedLocalClient, command: ClientMessage) {
        let bytes = encode_record(RecordKind::Client, &encode_client(command).unwrap()).unwrap();
        let progress = client.push_client_bytes(&bytes).unwrap();
        assert_eq!(
            (progress.state, progress.consumed),
            (SubmitState::Submitted, bytes.len())
        );
    }
    fn input(seq: u64) -> Input {
        Input {
            sequence: seq,
            x: 1.0,
            y: 0.0,
        }
    }
    let mut host = Host::with_replication_policy(ReplicationPolicy::new(62).unwrap());
    let offer = Offer {
        required: flare_protocol::negotiation::CORE_CAPABILITIES
            | CAP_OWNED_INPUT
            | CAP_LEASE_VIEW
            | CAP_LEASE_POSE,
        ..Offer::default()
    };
    let (mut client, _) = host
        .admit_framed_fixture(
            &encode_offer(offer).unwrap(),
            AccountId(1),
            ConnectionId(1),
            CharacterId(1),
            0,
            Vec3::default(),
        )
        .unwrap();
    let entity = host
        .spawn_fixture_dynamic(EntityKind::Npc, 0, Vec3::default())
        .unwrap();
    host.assign_fixture_owner(
        entity,
        host.world().ownership(entity).unwrap().generation,
        client.session(),
        20,
    )
    .unwrap();
    let mut view = ClientView::default();
    let mut predictor = OwnedPredictor::new(entity);
    host.tick_once().unwrap();
    let (first, leases, poses) = receive(&client);
    assert!(view.apply(&first));
    assert_eq!(
        predictor.observe(&view, &leases, &poses),
        Ok(OwnedCorrection::Initialized)
    );
    control(&mut client, ClientMessage::Acknowledge(first.tick));
    let (command, _) = predictor.predict(&view, 1, input(1)).unwrap();
    let bytes = encode_record(
        RecordKind::ClientWithOwnership,
        &encode_owned_input(command).unwrap(),
    )
    .unwrap();
    assert_eq!(
        client.push_client_bytes(&bytes).unwrap().state,
        SubmitState::Submitted
    );

    host.tick_once().unwrap();
    let (delta, stale_leases, stale_poses) = receive(&client);
    assert_eq!(delta.baseline, Some(first.tick));
    assert_eq!(stale_leases.entries[0].last_applied_input, 1);
    // Explicit loss of the local baseline cache; same endpoint and pending
    // prediction history remain. Do not apply a sidecar to an unaccepted snapshot.
    view = ClientView::default();
    assert_eq!(view.apply_status(&delta), ApplyStatus::MissingBaseline);
    assert_eq!(predictor.position(&view), None);
    assert_eq!(predictor.pending_count(), 1);
    assert_eq!(
        predictor.predict(&view, 2, input(2)),
        Err(OwnedPredictionError::Inactive)
    );
    control(&mut client, ClientMessage::Resync);

    host.tick_once().unwrap();
    let (full, leases, poses) = receive(&client);
    assert_eq!(full.baseline, None);
    assert!(view.apply(&full));
    assert!(
        matches!(predictor.observe(&view,&leases,&poses),Ok(OwnedCorrection::Reconciled(c)) if c.discarded==1 && c.replayed==0)
    );
    assert_eq!(
        predictor.position(&view),
        Some(host.world().entities()[&entity].position)
    );
    assert_eq!(predictor.pending_count(), 0);
    assert_eq!(view.apply_status(&delta), ApplyStatus::Stale);
    assert_eq!(
        predictor.observe(&view, &stale_leases, &stale_poses),
        Err(OwnedPredictionError::TickMismatch)
    );
    control(&mut client, ClientMessage::Acknowledge(full.tick));

    let (command, _) = predictor.predict(&view, 3, input(2)).unwrap();
    let bytes = encode_record(
        RecordKind::ClientWithOwnership,
        &encode_owned_input(command).unwrap(),
    )
    .unwrap();
    assert_eq!(
        client.push_client_bytes(&bytes).unwrap().state,
        SubmitState::Submitted
    );
    host.tick_once().unwrap();
    let (next, leases, poses) = receive(&client);
    assert!(view.apply(&next));
    assert!(
        matches!(predictor.observe(&view,&leases,&poses),Ok(OwnedCorrection::Reconciled(c)) if c.discarded==1 && c.replayed==0)
    );
    assert_eq!(
        predictor.position(&view),
        Some(host.world().entities()[&entity].position)
    );
    assert_eq!(predictor.position(&view).unwrap().x, 0.4);
}

#[test]
fn owned_triplets_converge_deterministically_under_virtual_loss_and_renewal() {
    use flare_sim::impairment::run_owned;
    for clustered in [false, true] {
        let scenario = Scenario {
            players: 8,
            entities: 100,
            movement_ticks: 120,
            settle_ticks: 60,
            clustered,
            policy: Some(ReplicationPolicy::new(128).unwrap()),
        };
        let report = run_owned(scenario);
        assert_eq!(report, run_owned(scenario));
        assert_eq!(report.converged_clients, 8);
        assert_eq!(report.expired_clients, 8);
        assert_eq!(report.replaced, 8);
        assert!(report.upstream.lost > 0 && report.downstream.lost > 0);
        assert!(report.upstream.duplicated > 0 && report.downstream.duplicated > 0);
        assert!(report.stale > 0 && report.rejected_commands > 0 && report.corrected > 0);
        assert!(report.replayed_inputs > 0 && report.discarded_inputs > 0);
        assert!(report.latency_p99_us <= 266_667);
        assert!(report.peak_pending_inputs <= flare_client::MAX_PENDING_INPUTS);
        assert_eq!(
            report.upstream.overflow + report.downstream.overflow + report.host_backpressure,
            0
        );
        assert_eq!(
            report.downstream.offered_bytes,
            report.snapshot_bytes
                + report.lease_bytes
                + report.pose_bytes
                + 12 * report.downstream.offered
        );
        for link in [report.upstream, report.downstream] {
            assert_eq!(
                link.offered + link.duplicated,
                link.lost + link.delivered + link.overflow + link.pending as u64
            );
            assert_eq!(
                link.offered_bytes + link.duplicated_bytes,
                link.lost_bytes
                    + link.delivered_bytes
                    + link.overflow_bytes
                    + link.pending_bytes as u64
            );
        }
    }
}

#[test]
fn owned_pose_prediction_recovers_explicit_input_loss_reordering_and_handover() {
    use flare_client::{OwnedCorrection, OwnedPredictionError, OwnedPredictor};
    use flare_core::{AccountId, CharacterId, ConnectionId, EntityKind, Input, OwnedInput, Vec3};
    use flare_protocol::{
        decode_lease_pose_view, decode_lease_view, decode_snapshot, encode_client,
        encode_owned_input,
        negotiation::{
            decode_accept, encode_offer, Offer, CAP_LEASE_POSE, CAP_LEASE_VIEW, CAP_OWNED_INPUT,
        },
        record::{encode_record, RecordDecoder, RecordKind},
        ClientMessage,
    };
    use flare_server::{
        framed::{FramedLocalClient, SubmitState},
        Host,
    };
    use flare_sync::ClientView;
    fn admit(host: &mut Host, id: u64) -> FramedLocalClient {
        let offer = Offer {
            optional: CAP_OWNED_INPUT | CAP_LEASE_VIEW | CAP_LEASE_POSE,
            ..Offer::default()
        };
        let (client, answer) = host
            .admit_framed_fixture(
                &encode_offer(offer).unwrap(),
                AccountId(id),
                ConnectionId(id),
                CharacterId(id),
                0,
                Vec3::default(),
            )
            .unwrap();
        assert_eq!(
            decode_accept(offer, &answer).unwrap().capabilities & offer.optional,
            offer.optional
        );
        client
    }
    fn input(seq: u64) -> Input {
        Input {
            sequence: seq,
            x: 1.0,
            y: 0.0,
        }
    }
    fn send(client: &mut FramedLocalClient, command: OwnedInput) {
        let record = encode_record(
            RecordKind::ClientWithOwnership,
            &encode_owned_input(command).unwrap(),
        )
        .unwrap();
        assert_eq!(
            client.push_client_bytes(&record).unwrap().state,
            SubmitState::Submitted
        );
    }
    fn receive(
        client: &mut FramedLocalClient,
        view: &mut ClientView,
        predictor: &mut OwnedPredictor,
    ) -> OwnedCorrection {
        let delivery = client.try_receive_lease_delivery().unwrap();
        let decode = |kind, bytes: &[u8]| {
            RecordDecoder::new(kind)
                .push(bytes)
                .unwrap()
                .payload
                .unwrap()
        };
        let snapshot = decode_snapshot(&decode(RecordKind::Server, &delivery.snapshot)).unwrap();
        let leases =
            decode_lease_view(&decode(RecordKind::LeaseView, &delivery.lease_view)).unwrap();
        let poses = decode_lease_pose_view(&decode(
            RecordKind::LeasePoseView,
            &delivery.lease_pose.unwrap(),
        ))
        .unwrap();
        assert!(view.apply(&snapshot));
        let correction = predictor.observe(view, &leases, &poses).unwrap();
        let ack = encode_record(
            RecordKind::Client,
            &encode_client(ClientMessage::Acknowledge(snapshot.tick)).unwrap(),
        )
        .unwrap();
        assert_eq!(
            client.push_client_bytes(&ack).unwrap().state,
            SubmitState::Submitted
        );
        correction
    }
    let mut host = Host::with_replication_policy(ReplicationPolicy::new(62).unwrap());
    let (mut a, mut b) = (admit(&mut host, 1), admit(&mut host, 2));
    let entity = host
        .spawn_fixture_dynamic(EntityKind::Npc, 0, Vec3::default())
        .unwrap();
    let lease = host
        .assign_fixture_owner(
            entity,
            host.world().ownership(entity).unwrap().generation,
            a.session(),
            20,
        )
        .unwrap();
    let (mut av, mut bv) = (ClientView::default(), ClientView::default());
    let (mut ap, mut bp) = (OwnedPredictor::new(entity), OwnedPredictor::new(entity));
    host.tick_once().unwrap();
    assert_eq!(
        receive(&mut a, &mut av, &mut ap),
        OwnedCorrection::Initialized
    );
    assert_eq!(
        receive(&mut b, &mut bv, &mut bp),
        OwnedCorrection::Retired { discarded: 0 }
    );
    let (delayed, _) = ap.predict(&av, 1, input(1)).unwrap(); // held outside the host, no input this tick
    host.tick_once().unwrap();
    assert!(
        matches!(receive(&mut a,&mut av,&mut ap),OwnedCorrection::Reconciled(c) if c.replayed==1)
    );
    receive(&mut b, &mut bv, &mut bp);
    let (second, _) = ap.predict(&av, 2, input(2)).unwrap();
    send(&mut a, second);
    host.tick_once().unwrap();
    assert!(
        matches!(receive(&mut a,&mut av,&mut ap),OwnedCorrection::Reconciled(c) if c.discarded==2 && c.replayed==0)
    );
    receive(&mut b, &mut bv, &mut bp);
    assert_eq!(
        ap.position(&av).unwrap(),
        host.world().entities()[&entity].position
    );
    assert_eq!(ap.position(&av).unwrap().x, 0.2);
    send(&mut a, delayed); // older input arrives after later committed sequence
    assert_eq!(host.tick_once().unwrap().rejected, 1);
    receive(&mut a, &mut av, &mut ap);
    receive(&mut b, &mut bv, &mut bp);
    let (late_old_generation, _) = ap.predict(&av, 4, input(3)).unwrap();
    let next = host
        .assign_fixture_owner(entity, lease.generation, b.session(), 20)
        .unwrap();
    send(&mut a, late_old_generation);
    assert_eq!(host.tick_once().unwrap().rejected, 1);
    assert_eq!(
        receive(&mut a, &mut av, &mut ap),
        OwnedCorrection::Retired { discarded: 1 }
    );
    assert_eq!(
        receive(&mut b, &mut bv, &mut bp),
        OwnedCorrection::Initialized
    );
    assert_eq!(
        ap.predict(&av, 5, input(4)),
        Err(OwnedPredictionError::Inactive)
    );
    let (new_command, _) = bp.predict(&bv, 5, input(1)).unwrap();
    assert_eq!(new_command.generation, next.generation);
    send(&mut b, new_command);
    host.tick_once().unwrap();
    receive(&mut a, &mut av, &mut ap);
    receive(&mut b, &mut bv, &mut bp);
    assert_eq!(
        bp.position(&bv).unwrap(),
        host.world().entities()[&entity].position
    );
    assert_eq!(bp.position(&bv).unwrap().x, 0.4);
}

#[test]
fn deterministic_virtual_loss_jitter_and_duplicates_converge() {
    let scenario = Scenario {
        players: 2,
        entities: 100,
        movement_ticks: 180,
        settle_ticks: 60,
        clustered: true,
        policy: None,
    };
    let first = run(scenario);
    assert_eq!(first, run(scenario));
    assert_eq!(first.converged_clients, 2);
    assert_eq!(first.downstream.offered, 480);
    assert_eq!(first.downstream.lost, 24);
    assert!(first.upstream.lost > 0);
    assert!(first.downstream.duplicated > 0);
    assert!(first.stale > 0);
    assert!(first.applied > 0);
    assert!(first.latency_p99_us <= 266_667); // 250ms delay plus tick polling
    assert!(first.freshness_p99_us >= first.latency_p99_us);
    assert_eq!(first.upstream.overflow + first.downstream.overflow, 0);
    assert_eq!(first.host_backpressure + first.ingress_backpressure, 0);
    assert!(first.upstream.peak_pending <= 64 && first.downstream.peak_pending <= 64);
}

#[test]
fn budgeted_replication_converges_under_virtual_loss() {
    let report = run(Scenario {
        players: 8,
        entities: 100,
        movement_ticks: 120,
        settle_ticks: 60,
        clustered: true,
        policy: Some(ReplicationPolicy::new(128).unwrap()),
    });
    assert_eq!(report.converged_clients, 8);
    assert_eq!(
        report.upstream.overflow
            + report.downstream.overflow
            + report.host_backpressure
            + report.ingress_backpressure,
        0
    );
}

#[test]
fn presentation_prediction_reconciles_after_lost_and_coalesced_inputs() {
    let scenario = Scenario {
        players: 8,
        entities: 100,
        movement_ticks: 120,
        settle_ticks: 60,
        clustered: true,
        policy: Some(ReplicationPolicy::new(128).unwrap()),
    };
    let report = run_prediction(scenario);
    assert_eq!(report, run_prediction(scenario));
    assert_eq!(report.predicted_converged_clients, 8);
    assert_eq!(report.displayed_converged_clients, 8);
    assert_eq!(report.converged_clients, 8);
    assert!(report.prediction_corrections > 0);
    assert!(report.max_correction_mm > 0);
    assert!(report.blended_corrections > 0);
    assert!(report.peak_render_residual_mm <= 2_001);
    assert!(report.peak_pending_inputs <= flare_client::MAX_PENDING_INPUTS);
    assert!(report.peak_remote_tracks > 0 && report.peak_remote_tracks < flare_sync::MAX_VISIBLE);
    assert_eq!(
        report.upstream.overflow
            + report.downstream.overflow
            + report.host_backpressure
            + report.ingress_backpressure,
        0
    );
}

#[test]
fn adaptive_remote_clock_reduces_latest_boundary_samples_without_changing_authority() {
    let scenario = Scenario {
        players: 8,
        entities: 100,
        movement_ticks: 120,
        settle_ticks: 60,
        clustered: true,
        policy: Some(ReplicationPolicy::new(128).unwrap()),
    };
    let fixed = run_prediction_with_clock(scenario, ClockPolicy::new(2, 2).unwrap());
    let adaptive = run_prediction(scenario);
    assert_eq!(fixed.upstream, adaptive.upstream);
    assert_eq!(fixed.downstream, adaptive.downstream);
    assert_eq!(
        fixed.prediction_corrections,
        adaptive.prediction_corrections
    );
    assert_eq!(fixed.converged_clients, adaptive.converged_clients);
    assert_eq!(adaptive.displayed_converged_clients, 8);
    assert_eq!(fixed.remote_clock_samples, adaptive.remote_clock_samples);
    assert!(adaptive.remote_latest_samples < fixed.remote_latest_samples);
    assert!(adaptive.remote_lag_p95_milliticks >= fixed.remote_lag_p95_milliticks);
    assert!(adaptive.remote_peak_delay_ticks <= flare_client::MAX_CLOCK_DELAY_TICKS);
    assert!(adaptive.remote_sampled_positions > 0);
    assert_eq!(adaptive.remote_reanchors, 0);
}
