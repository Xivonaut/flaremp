//! Original bounded data-only resource lifecycle, no script or game process.
use flare_resources::fixture::{FixtureProgram, FixtureView, Instruction, Supervisor};
use flare_resources::{load_plan, ResourceId};
use std::path::Path;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/synthetic-gamemode");
    let plan = load_plan(&root.join("server.flare"), &root.join("resources")).unwrap();
    let id = |value| ResourceId::parse(value).unwrap();
    let world =
        FixtureProgram::new(1, &[], &[Instruction::ReadEntityCount { slot: 0 }], &[]).unwrap();
    let ui = FixtureProgram::new(
        2,
        &[],
        &[
            Instruction::Add { slot: 0, value: 1 },
            Instruction::PublishUi { slot: 0 },
        ],
        &[],
    )
    .unwrap();
    let mode = FixtureProgram::new(
        2,
        &[],
        &[
            Instruction::ReadEntityCount { slot: 0 },
            Instruction::EmitEvent { slot: 0 },
        ],
        &[],
    )
    .unwrap();
    let mut supervisor = Supervisor::new(
        &plan,
        [
            (id("fixture-world"), world),
            (id("fixture-ui"), ui),
            (id("synthetic-demo"), mode),
        ],
    )
    .ok()
    .unwrap();
    let view = FixtureView::new(100).unwrap();
    println!(
        "original fixture only: {:?}",
        supervisor.start(view).unwrap()
    );
    for tick in 1..=3 {
        let report = supervisor.tick(tick, view).unwrap();
        println!("tick={tick} outputs={:?}", report.outputs);
    }
    println!("shutdown={:?}", supervisor.stop(view).unwrap().outcomes);
}
