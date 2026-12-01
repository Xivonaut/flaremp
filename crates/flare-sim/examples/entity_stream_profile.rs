//! Original accepted-view presentation lifecycle with bounded virtual worker delay.
use flare_client::entity_stream::{
    Completion, CompletionStatus, EntityStream, LoadJob, LoadResult, StreamAction, StreamPolicy,
    MAX_STREAM_SLOTS,
};
use flare_core::{
    AccountId, CharacterId, ConnectionId, Input, SessionId, Vec3, World, MAX_ENTITIES, MAX_PLAYERS,
};
use flare_sync::{ClientReplica, ClientView, SpatialIndex};
use std::{collections::VecDeque, time::Instant};

struct Peer {
    session: SessionId,
    replica: ClientReplica,
    view: ClientView,
    stream: EntityStream,
    jobs: VecDeque<(u64, LoadJob)>,
}
fn position(i: usize, clustered: bool) -> Vec3 {
    let spacing = if clustered { 1.0 } else { 100.0 };
    Vec3::new((i % 100) as f32 * spacing, (i / 100) as f32 * spacing, 0.0)
}
fn percentile(sorted: &[u128], p: usize) -> u128 {
    sorted[(sorted.len() * p).div_ceil(100) - 1]
}
fn profile(clustered: bool, movement: u64, settle: u64) {
    let mut world = World::default();
    let policy = StreamPolicy::default();
    let mut peers = Vec::with_capacity(MAX_PLAYERS);
    for i in 0..MAX_PLAYERS {
        let id = i as u64 + 1;
        let at = if clustered {
            i
        } else {
            i * MAX_ENTITIES / MAX_PLAYERS
        };
        let session = world
            .join(
                AccountId(id),
                ConnectionId(id),
                CharacterId(id),
                0,
                position(at, clustered),
            )
            .unwrap();
        let own = world.session(session).unwrap().entity;
        peers.push(Peer {
            session,
            replica: ClientReplica::default(),
            view: ClientView::default(),
            stream: EntityStream::new(own, id, policy).unwrap(),
            jobs: VecDeque::new(),
        });
    }
    let mut objects = Vec::with_capacity(MAX_ENTITIES - MAX_PLAYERS);
    for i in MAX_PLAYERS..MAX_ENTITIES {
        objects.push(world.spawn_object(0, position(i, clustered)).unwrap());
    }
    let mut samples = Vec::with_capacity((movement + settle) as usize * MAX_PLAYERS);
    let (
        mut loads,
        mut activated,
        mut retired,
        mut cancels,
        mut stale,
        mut blocked,
        mut max_actions,
        mut max_inflight,
        mut max_slots,
    ) = (
        0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize,
    );
    for tick in 1..=movement + settle {
        if tick <= movement {
            for peer in &peers {
                world
                    .move_input(
                        peer.session,
                        Input {
                            sequence: tick,
                            x: 1.0,
                            y: 0.0,
                        },
                    )
                    .unwrap();
            }
            if tick == 2 || tick == 20 {
                // Replace the first 32 original objects, preserving the total population.
                for object in objects.iter_mut().take(32) {
                    let at = world.entities()[object].position;
                    world.despawn_non_player(*object).unwrap();
                    *object = world.spawn_object(0, at).unwrap();
                }
            }
        }
        world.step();
        let index = SpatialIndex::build(&world);
        for peer in &mut peers {
            let snapshot = peer.replica.snapshot(&index, peer.session).unwrap();
            assert!(peer.view.apply(&snapshot));
            assert!(peer.replica.acknowledge(snapshot.tick));
            let start = Instant::now();
            peer.stream.sync(&peer.view).unwrap();
            while peer.jobs.front().is_some_and(|(due, _)| *due <= tick) {
                let (_, job) = peer.jobs.pop_front().unwrap();
                match peer
                    .stream
                    .complete(Completion::new(job, LoadResult::Prepared))
                {
                    CompletionStatus::Ready => {}
                    CompletionStatus::Stale => stale += 1,
                    status => panic!("unexpected completion: {status:?}"),
                }
            }
            let report = peer.stream.frame();
            samples.push(start.elapsed().as_nanos());
            max_actions = max_actions.max(report.actions.len());
            max_inflight = max_inflight.max(report.stats.inflight);
            max_slots = max_slots.max(report.stats.slots);
            blocked += usize::from(report.slot_backpressure);
            assert!(report.actions.len() <= policy.actions());
            assert!(
                report.stats.inflight <= policy.inflight()
                    && report.stats.slots <= MAX_STREAM_SLOTS
            );
            for action in report.actions {
                match action {
                    StreamAction::Load(job) => {
                        loads += 1;
                        peer.jobs.push_back((tick + 2, job));
                    }
                    StreamAction::Activate { ticket, entity } => {
                        activated += 1;
                        assert_eq!(peer.stream.visible_entity(ticket.entity()), Some(entity));
                    }
                    StreamAction::Retire(ticket) => {
                        retired += 1;
                        assert_eq!(peer.stream.visible_entity(ticket.entity()), None);
                    }
                    StreamAction::Cancel(_) => cancels += 1,
                }
            }
            assert_eq!(peer.jobs.len(), report.stats.inflight);
        }
    }
    let desired: usize = peers.iter().map(|p| p.stream.stats().desired).sum();
    let visible: usize = peers.iter().map(|p| p.stream.stats().visible).sum();
    let converged = peers
        .iter()
        .filter(|p| {
            let s = p.stream.stats();
            s.visible == s.desired
                && s.inflight == 0
                && s.ready == 0
                && s.retiring == 0
                && s.failed == 0
        })
        .count();
    samples.sort_unstable();
    println!("layout={} players={} entities={} ticks={} scheduler_per_client_ns_p50={} p95={} p99={} max={} loads={loads} activated={activated} retired={retired} cancel_notices={cancels} stale_completions={stale} slot_backpressure_samples={blocked} max_actions={max_actions} max_inflight={max_inflight} max_slots={max_slots} visible={visible}/{desired} converged={converged}/{}", if clustered { "clustered" } else { "distributed" }, peers.len(), world.entities().len(), movement+settle, percentile(&samples,50), percentile(&samples,95), percentile(&samples,99), samples.last().unwrap(), peers.len());
    if settle >= 100 {
        assert_eq!(converged, MAX_PLAYERS);
    }
}
fn main() {
    let mut args = std::env::args().skip(1);
    let movement = args.next().map(|s| s.parse::<u64>().unwrap()).unwrap_or(60);
    let settle = args
        .next()
        .map(|s| s.parse::<u64>().unwrap())
        .unwrap_or(100);
    assert!(movement <= 300 && (1..=300).contains(&settle) && args.next().is_none());
    println!("original local scheduler profile: per-client sync/completion/frame work only; 2 virtual tick worker delay, no asset I/O or renderer");
    profile(false, movement, settle);
    profile(true, movement, settle);
}
