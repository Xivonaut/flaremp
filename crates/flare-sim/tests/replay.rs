use flare_core::{Input, WorldError};
use flare_sim::replay::{
    Difference, Movement, ReplayError, ReplayTape, Setup, MAX_INPUTS_PER_TICK, MAX_REPLAY_TICKS,
};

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
