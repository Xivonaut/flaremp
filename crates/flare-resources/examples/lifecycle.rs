//! Original bounded data-only resource lifecycle, no script or game process.
use flare_resources::fixture::{FixtureView, Supervisor};
use flare_resources::{builtin, load_plan};
use std::path::Path;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/synthetic-gamemode");
    let plan = load_plan(&root.join("server.flare"), &root.join("resources")).unwrap();
    let mut supervisor = Supervisor::new(&plan, builtin::programs(&plan).unwrap()).unwrap();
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
