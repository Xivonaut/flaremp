//! Original synthetic replay evidence, not production recording or network traffic.
use flare_core::{Input, MAX_ENTITIES, MAX_PLAYERS};
use flare_sim::replay::{Delivery, Movement, ReplayTape, Setup, MAX_REPLAY_TICKS};
use flare_sync::ApplyStatus;
use std::time::Instant;

fn main() {
    let ticks = std::env::args()
        .nth(1)
        .map(|v| v.parse::<usize>().unwrap())
        .unwrap_or(MAX_REPLAY_TICKS);
    let mode = std::env::args().nth(2);
    assert!(
        (1..=MAX_REPLAY_TICKS).contains(&ticks)
            && mode.as_deref().is_none_or(|v| v == "outage")
            && std::env::args().nth(3).is_none()
    );
    for clustered in [false, true] {
        let mut tape = ReplayTape::new(Setup {
            players: MAX_PLAYERS,
            entities: MAX_ENTITIES,
            clustered,
        })
        .unwrap();
        let start = Instant::now();
        let mut bytes = 0;
        let (mut drops, mut withheld, mut resyncs) = (0, 0, 0);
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
            let delivery = if mode.is_none() {
                Delivery::Immediate
            } else if tick == 90 {
                resyncs += 1;
                Delivery::Resync
            } else if tick % 20 == 0 {
                drops += 1;
                Delivery::DropSnapshot
            } else if (35..=70).contains(&tick) {
                withheld += 1;
                Delivery::DropAcknowledgement
            } else {
                Delivery::Immediate
            };
            let observed = tape.record_delivery(&movements, delivery).unwrap();
            assert!(observed.outcomes.iter().all(Result::is_ok));
            if delivery == Delivery::DropSnapshot {
                assert_eq!(observed.receipt.status, None);
                assert_eq!(observed.receipt.latest_tick, Some(tick as u64 - 1));
            } else {
                assert_eq!(observed.receipt.status, Some(ApplyStatus::Applied));
                assert_eq!(observed.receipt.latest_tick, Some(tick as u64));
            }
            assert_eq!(
                observed.receipt.acknowledged,
                matches!(delivery, Delivery::Immediate | Delivery::Resync)
            );
            bytes += observed.observer_frame.len();
        }
        let record = start.elapsed();
        let replay = Instant::now();
        assert_eq!(tape.verify().unwrap(), None);
        println!("layout={} players={} entities={} ticks={} observer_frame_bytes={} dropped_snapshots={} withheld_acks={} resyncs={} recorded_ms={:.3} replay_ms={:.3} divergence=none; one observer, no wire or live world", if clustered { "clustered" } else { "distributed" }, MAX_PLAYERS, MAX_ENTITIES, ticks, bytes, drops, withheld, resyncs, record.as_secs_f64() * 1000.0, replay.elapsed().as_secs_f64() * 1000.0);
    }
}
