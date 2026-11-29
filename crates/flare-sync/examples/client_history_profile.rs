//! Deterministic local client reconstruction stress profile; no network or game data.
use flare_core::{Entity, EntityId, EntityKind, Vec3, MAX_PLAYERS};
use flare_sync::{ClientView, Snapshot, MAX_VISIBLE};
use std::{collections::BTreeMap, time::Instant};

fn state(tick: u64) -> BTreeMap<EntityId, Entity> {
    (1..=MAX_VISIBLE as u64)
        .map(|slot| {
            let id = if slot <= 480 {
                slot
            } else {
                1_000 + (tick % 8) * 32 + slot - 481
            };
            let entity = Entity {
                id: EntityId(id),
                kind: if slot <= 16 {
                    EntityKind::Player
                } else {
                    EntityKind::Object
                },
                dimension: 0,
                position: Vec3::new(
                    if slot <= 16 {
                        tick as f32 / 10.0
                    } else {
                        slot as f32
                    },
                    slot as f32 / 10.0,
                    0.0,
                ),
            };
            (entity.id, entity)
        })
        .collect()
}

fn frame(tick: u64, current: &BTreeMap<EntityId, Entity>) -> Snapshot {
    let baseline = if tick == 1 || tick % 90 == 0 {
        None
    } else {
        Some(tick.saturating_sub(if tick > 7 && tick % 7 == 0 { 7 } else { 1 }))
    };
    let base = baseline.map(state).unwrap_or_default();
    Snapshot {
        tick,
        baseline,
        last_input: tick,
        upserts: current
            .values()
            .filter(|e| base.get(&e.id) != Some(*e))
            .copied()
            .collect(),
        removes: base
            .keys()
            .filter(|id| !current.contains_key(id))
            .copied()
            .collect(),
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let ticks = args
        .next()
        .map(|v| v.parse::<u64>().expect("ticks integer"))
        .unwrap_or(300);
    assert!((1..=600).contains(&ticks));
    let mode = args.next();
    assert!(mode.as_deref().is_none_or(|v| v == "map") && args.next().is_none());
    let compatibility = mode.is_some();
    let mut views: Vec<ClientView> = (0..MAX_PLAYERS).map(|_| ClientView::default()).collect();
    let mut samples = Vec::new();
    let mut bytes = 0usize;
    let mut reconstructed = 0usize;
    for tick in 1..=ticks {
        let expected = state(tick);
        let snapshot = frame(tick, &expected);
        bytes += snapshot.encoded_bytes() * views.len();
        let start = Instant::now();
        for view in &mut views {
            assert!(view.apply(&snapshot));
            assert_eq!(view.latest_tick(), Some(tick));
            if compatibility {
                let presented = view.entities().unwrap();
                assert!(presented.values().eq(expected.values()));
                assert_eq!(presented.get(&EntityId(1)), expected.get(&EntityId(1)));
                reconstructed += presented.len();
            } else {
                let presented = view.entities_sorted().unwrap();
                assert!(presented.iter().eq(expected.values()));
                assert_eq!(view.entity(EntityId(1)), expected.get(&EntityId(1)));
                reconstructed += presented.len();
            }
        }
        samples.push(start.elapsed().as_micros());
    }
    samples.sort_unstable();
    let percentile = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1];
    println!("clients={MAX_PLAYERS} entities_per_view={MAX_VISIBLE} ticks={ticks} mode={} verified_views={} reconstructed_records={reconstructed} estimated_encoded_payload_bytes={bytes} batch_p50_us={} batch_p95_us={} batch_p99_us={} batch_max_us={}", if compatibility {"map"} else {"sorted"}, ticks * MAX_PLAYERS as u64, percentile(50), percentile(95), percentile(99), samples[samples.len()-1]);
}
