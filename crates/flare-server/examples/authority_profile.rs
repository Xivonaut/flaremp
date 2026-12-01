//! Original local handover timing; not multi-process/network migration.
use flare_core::{AccountId, CharacterId, ConnectionId, Vec3, MAX_ENTITIES, MAX_PLAYERS};
use flare_server::authority::{AuthorityTicket, LocalAuthority};
use flare_server::LocalClient;
use flare_sync::ClientView;
use std::{sync::mpsc::TryRecvError, time::Instant};

fn admit_all(
    owner: &mut LocalAuthority,
    ticket: &AuthorityTicket,
    clustered: bool,
) -> Vec<LocalClient> {
    (1..=MAX_PLAYERS as u64)
        .map(|id| {
            owner
                .admit(
                    ticket,
                    AccountId(id),
                    ConnectionId(id),
                    CharacterId(id),
                    0,
                    if clustered {
                        Vec3::default()
                    } else {
                        Vec3 {
                            x: ((id - 1) % 16) as f32 * 180.0,
                            y: ((id - 1) / 16) as f32 * 360.0,
                            z: 0.0,
                        }
                    },
                )
                .unwrap()
        })
        .collect()
}

fn report(label: &str, mut samples: Vec<u128>) {
    samples.sort_unstable();
    let percentile = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1];
    println!(
        "{label}_p50_us={} {label}_p95_us={} {label}_p99_us={} {label}_max_us={}",
        percentile(50),
        percentile(95),
        percentile(99),
        samples[samples.len() - 1]
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let samples = args
        .next()
        .map_or(20, |v| v.parse::<usize>().expect("sample count"));
    assert!((1..=100).contains(&samples));
    assert!(args.next().is_none());
    for clustered in [false, true] {
        let (mut owner, mut authority) = LocalAuthority::new(1, 1).unwrap();
        for i in 0..MAX_ENTITIES - MAX_PLAYERS {
            let position = if clustered {
                Vec3::default()
            } else {
                Vec3 {
                    x: (i % 100) as f32 * 30.0,
                    y: (i / 100) as f32 * 30.0,
                    z: 0.0,
                }
            };
            owner.spawn_object(&authority, 0, position).unwrap();
        }
        let saved = owner.world(&authority).unwrap().entities().clone();
        let mut clients = admit_all(&mut owner, &authority, clustered);
        owner.tick(&authority).unwrap();
        let mut prepare = Vec::with_capacity(samples);
        let mut commit = Vec::with_capacity(samples);
        let mut rejoin = Vec::with_capacity(samples);
        let mut first_tick = Vec::with_capacity(samples);
        let mut full_bytes = 0usize;
        for sample in 0..samples {
            let start = Instant::now();
            let transfer = owner
                .prepare(&authority, if sample % 2 == 0 { 2 } else { 1 })
                .unwrap();
            prepare.push(start.elapsed().as_micros());
            assert!(clients
                .iter()
                .all(|c| c.try_receive() == Err(TryRecvError::Disconnected)));
            let start = Instant::now();
            authority = owner.commit(&transfer).unwrap();
            commit.push(start.elapsed().as_micros());
            assert_eq!(owner.world(&authority).unwrap().entities(), &saved);
            let start = Instant::now();
            let next = admit_all(&mut owner, &authority, clustered);
            rejoin.push(start.elapsed().as_micros());
            assert!(next
                .iter()
                .zip(&clients)
                .all(|(a, b)| a.session() != b.session()));
            clients = next;
            let start = Instant::now();
            let report = owner.tick(&authority).unwrap();
            first_tick.push(start.elapsed().as_micros());
            assert_eq!(report.sent, MAX_PLAYERS);
            for client in &clients {
                let snapshot = client.try_receive().unwrap();
                assert_eq!(snapshot.baseline, None);
                full_bytes += snapshot.encoded_bytes();
                assert!(ClientView::default().apply(&snapshot));
            }
        }
        println!("layout={} samples={samples} players={MAX_PLAYERS} entities={MAX_ENTITIES} retained_non_players={} full_frames={} full_payload_bytes={full_bytes} final_epoch={}",
            if clustered { "clustered" } else { "distributed" }, saved.len(), samples * MAX_PLAYERS, authority.identity().epoch);
        report("prepare", prepare);
        report("commit", commit);
        report("readmit", rejoin);
        report("first_tick", first_tick);
        owner.close(&authority).unwrap();
    }
}
