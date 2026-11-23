use std::env;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use flaremp_core::{Input, Vec3};
use flaremp_net::Client;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let address: SocketAddr = args
        .next()
        .unwrap_or_else(|| "127.0.0.1:7777".into())
        .parse()?;
    let ticks = args
        .next()
        .map(|value| value.parse::<u64>())
        .transpose()?
        .unwrap_or(90);
    if args.next().is_some() || ticks == 0 || ticks > 18_000 {
        return Err("usage: flaremp-client [loopback-address:port] [ticks: 1..18000]".into());
    }
    let mut client = Client::connect(address)?;
    let entity = client.entity();
    let direction = Vec3 {
        x: if entity.get() % 2 == 1 { 1.0 } else { -1.0 },
        y: 0.0,
        z: 0.0,
    };
    let mut max_visible = 0;
    for seq in 1..=ticks {
        client.send_input(Input { seq, direction })?;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if Instant::now() >= deadline {
                return Err("server did not acknowledge input within five seconds".into());
            }
            let snapshot = client.receive_snapshot_until(deadline)?;
            max_visible = max_visible.max(snapshot.entities.len());
            if snapshot.last_processed_input >= seq {
                if seq == ticks {
                    let position = snapshot
                        .entities
                        .iter()
                        .find(|value| value.id == entity)
                        .ok_or("snapshot omitted local player")?
                        .position;
                    println!(
                        "FLAREMP_CLIENT entity={} tick={} ack={} visible={} max_visible={} x={:.3}",
                        entity.get(),
                        snapshot.tick,
                        snapshot.last_processed_input,
                        snapshot.entities.len(),
                        max_visible,
                        position.x
                    );
                }
                break;
            }
        }
    }
    client.disconnect()?;
    Ok(())
}
