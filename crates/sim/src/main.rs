//! Deterministic in-process example; it does not exercise a network transport.

use flaremp_core::{Input, Vec3, World, TICK_HZ};

fn main() -> Result<(), flaremp_core::Error> {
    let mut world = World::default();
    let a = world.connect(1, Vec3::default(), 0)?;
    let b = world.connect(
        2,
        Vec3 {
            x: 10.0,
            y: 0.0,
            z: 0.0,
        },
        0,
    )?;
    for seq in 1..=u64::from(TICK_HZ) {
        for (session, direction) in [(a, 1.0), (b, -1.0)] {
            world.submit(
                session,
                Input {
                    seq,
                    direction: Vec3 {
                        x: direction,
                        y: 0.0,
                        z: 0.0,
                    },
                },
            )?;
        }
        world.step()?;
    }
    println!("FLAREMP: two logical clients after one simulated second");
    println!("Observer A: {:#?}", world.snapshot(a)?);
    println!("Observer B: {:#?}", world.snapshot(b)?);
    Ok(())
}
