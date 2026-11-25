//! Original synthetic replay evidence, not production recording or network traffic.
use flare_core::{Input, MAX_ENTITIES, MAX_PLAYERS};
use flare_sim::replay::{Movement, ReplayTape, Setup, MAX_REPLAY_TICKS};
use std::time::Instant;

fn main() {
    let ticks = std::env::args()
        .nth(1)
        .map(|v| v.parse::<usize>().unwrap())
        .unwrap_or(MAX_REPLAY_TICKS);
    assert!((1..=MAX_REPLAY_TICKS).contains(&ticks) && std::env::args().nth(2).is_none());
    for clustered in [false, true] {
        let mut tape = ReplayTape::new(Setup {
            players: MAX_PLAYERS,
            entities: MAX_ENTITIES,
            clustered,
        })
        .unwrap();
        let start = Instant::now();
        let mut bytes = 0;
        for tick in 1..=ticks {
            let movements: Vec<_> = (0..MAX_PLAYERS)
                .map(|slot| Movement {
                    player_slot: slot,
                    input: Input {
                        sequence: tick as u64,
                        x: if slot % 2 == 0 { 1.0 } else { -1.0 },
                        y: 0.0,
                    },
                })
                .collect();
            let observed = tape.record(&movements).unwrap();
            assert!(observed.outcomes.iter().all(Result::is_ok));
            bytes += observed.observer_frame.len();
        }
        let record = start.elapsed();
        let replay = Instant::now();
        assert_eq!(tape.verify().unwrap(), None);
        println!("layout={} players={} entities={} ticks={} observer_frame_bytes={} recorded_ms={:.3} replay_ms={:.3} divergence=none; one observer, no wire or live world", if clustered { "clustered" } else { "distributed" }, MAX_PLAYERS, MAX_ENTITIES, ticks, bytes, record.as_secs_f64() * 1000.0, replay.elapsed().as_secs_f64() * 1000.0);
    }
}
