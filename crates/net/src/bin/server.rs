use std::env;
use std::io::{self, Write};
use std::net::SocketAddr;
use std::sync::atomic::AtomicBool;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let address: SocketAddr = args
        .next()
        .unwrap_or_else(|| "127.0.0.1:7777".into())
        .parse()?;
    let max_ticks = args.next().map(|value| value.parse::<u64>()).transpose()?;
    if args.next().is_some() {
        return Err("usage: flaremp-server [loopback-address:port] [max-ticks]".into());
    }
    let mut server = flaremp_net::Server::bind(address)?;
    println!("FLAREMP_LISTENING {}", server.local_addr()?);
    io::stdout().flush()?;
    server.run(&AtomicBool::new(false), max_ticks)?;
    Ok(())
}
