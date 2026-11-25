use flare_core::{Input, WorldError};
use flare_sim::replay::{
    Delivery, Difference, Movement, ReplayError, ReplayTape, Setup, MAX_INPUTS_PER_TICK,
    MAX_REPLAY_TICKS,
};
use flare_sync::ApplyStatus;

fn setup() -> Setup {
    Setup {
        players: 2,
        entities: 100,
        clustered: true,
    }
}
fn movement(slot: usize, sequence: u64, x: f32) -> Movement {
    Movement {
        player_slot: slot,
        input: Input {
            sequence,
            x,
            y: 0.0,
        },
    }
}

#[test]
fn deterministic_replay_includes_accepted_and_rejected_ordered_inputs() {
    let mut tape = ReplayTape::new(setup()).unwrap();
    let first = tape
        .record(&[
            movement(0, 1, 1.0),
            movement(0, 2, -1.0),
            movement(0, 1, 1.0),
            movement(1, 1, f32::NAN),
        ])
        .unwrap();
    assert_eq!(
        first.outcomes,
        [
            Ok(()),
            Ok(()),
            Err(WorldError::StaleInput),
            Err(WorldError::InvalidInput)
        ]
    );
    assert!((first.players[0].position.x + 0.2).abs() < 0.001);
    assert_eq!(
        flare_protocol::decode_snapshot(&first.observer_frame)
            .unwrap()
            .baseline,
        None
    );
    let second = tape.record(&[movement(1, 1, 1.0)]).unwrap();
    assert_eq!(
        flare_protocol::decode_snapshot(&second.observer_frame)
            .unwrap()
            .baseline,
        Some(1)
    );
    assert_eq!(tape.verify().unwrap(), None);
    assert_eq!(tape.verify().unwrap(), None);
}

#[test]
fn compare_identifies_first_different_tick_and_cause() {
    let mut a = ReplayTape::new(setup()).unwrap();
    let mut b = ReplayTape::new(setup()).unwrap();
    a.record(&[movement(0, 1, 1.0)]).unwrap();
    b.record(&[movement(0, 1, 1.0)]).unwrap();
    assert_eq!(a.compare(&b), None);
    a.record(&[movement(0, 2, 1.0)]).unwrap();
    assert_eq!(a.compare(&b).unwrap().difference, Difference::Length);
    b.record(&[movement(0, 2, -1.0)]).unwrap();
    let divergence = a.compare(&b).unwrap();
    assert_eq!(divergence.tick, 2);
    assert_eq!(divergence.difference, Difference::PlayerState);
    let different_setup = ReplayTape::new(Setup {
        clustered: false,
        ..setup()
    })
    .unwrap();
    assert_eq!(
        a.compare(&different_setup).unwrap().difference,
        Difference::Setup
    );
}

#[test]
fn limits_reject_before_mutating_and_recording() {
    assert!(matches!(
        ReplayTape::new(Setup {
            players: 0,
            ..setup()
        }),
        Err(ReplayError::InvalidSetup)
    ));
    assert!(matches!(
        ReplayTape::new(Setup {
            players: 3,
            entities: 2,
            clustered: true
        }),
        Err(ReplayError::InvalidSetup)
    ));
    let mut tape = ReplayTape::new(setup()).unwrap();
    assert_eq!(
        tape.record(&[movement(0, 1, 1.0), movement(2, 2, 1.0)]),
        Err(ReplayError::InvalidSlot)
    );
    assert_eq!(
        tape.record(&vec![movement(0, 1, 1.0); MAX_INPUTS_PER_TICK + 1]),
        Err(ReplayError::TooManyInputs)
    );
    assert!(tape.is_empty());
    assert_eq!(
        tape.record(&[movement(0, 1, 1.0)]).unwrap().outcomes,
        [Ok(())]
    );
    for _ in 1..MAX_REPLAY_TICKS {
        tape.record(&[]).unwrap();
    }
    assert_eq!(tape.record(&[]), Err(ReplayError::Full));
    assert_eq!(tape.len(), MAX_REPLAY_TICKS);
    assert_eq!(tape.verify().unwrap(), None);
}

#[test]
fn dropped_snapshot_does_not_advance_view_or_ack_and_next_delta_recovers() {
    let mut tape = ReplayTape::new(setup()).unwrap();
    let initial = tape.record(&[]).unwrap().receipt.clone();
    let dropped = tape
        .record_delivery(&[movement(1, 1, 1.0)], Delivery::DropSnapshot)
        .unwrap();
    assert_eq!(dropped.receipt.status, None);
    assert!(!dropped.receipt.acknowledged);
    assert_eq!(dropped.receipt.latest_tick, initial.latest_tick);
    assert_eq!(dropped.receipt.visible, initial.visible);
    let recovered = tape.record(&[movement(1, 2, 1.0)]).unwrap();
    assert_eq!(
        flare_protocol::decode_snapshot(&recovered.observer_frame)
            .unwrap()
            .baseline,
        Some(1)
    );
    assert_eq!(recovered.receipt.status, Some(ApplyStatus::Applied));
    assert_eq!(recovered.receipt.latest_tick, Some(3));
    assert!(recovered.receipt.acknowledged);
    assert_eq!(tape.verify().unwrap(), None);
}

#[test]
fn acknowledgement_outage_expires_baseline_and_resync_rebuilds_view() {
    let mut tape = ReplayTape::new(setup()).unwrap();
    tape.record(&[]).unwrap();
    for tick in 2..=33 {
        let observed = tape
            .record_delivery(&[], Delivery::DropAcknowledgement)
            .unwrap();
        assert!(!observed.receipt.acknowledged);
        assert_eq!(observed.receipt.status, Some(ApplyStatus::Applied));
        assert_eq!(observed.receipt.latest_tick, Some(tick));
        assert_eq!(
            flare_protocol::decode_snapshot(&observed.observer_frame)
                .unwrap()
                .baseline,
            if tick < 33 { Some(1) } else { None }
        );
    }
    let full = tape.record_delivery(&[], Delivery::Resync).unwrap();
    assert!(full.receipt.acknowledged);
    assert_eq!(
        flare_protocol::decode_snapshot(&full.observer_frame)
            .unwrap()
            .baseline,
        None
    );
    let delta = tape.record(&[]).unwrap();
    assert_eq!(
        flare_protocol::decode_snapshot(&delta.observer_frame)
            .unwrap()
            .baseline,
        Some(34)
    );
    assert_eq!(tape.verify().unwrap(), None);
}

#[test]
fn compare_distinguishes_delivery_outcome_even_when_sent_frame_is_identical() {
    let (mut a, mut b) = (
        ReplayTape::new(setup()).unwrap(),
        ReplayTape::new(setup()).unwrap(),
    );
    a.record(&[]).unwrap();
    b.record(&[]).unwrap();
    let received = a.record(&[]).unwrap();
    let dropped = b.record_delivery(&[], Delivery::DropSnapshot).unwrap();
    assert_eq!(received.observer_frame, dropped.observer_frame);
    let difference = a.compare(&b).unwrap();
    assert_eq!(difference.tick, 2);
    assert_eq!(difference.difference, Difference::ObserverReceipt);
}
