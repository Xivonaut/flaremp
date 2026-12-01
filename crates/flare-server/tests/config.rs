use std::path::PathBuf;
use std::process::Command;

fn example() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/synthetic-gamemode")
}

#[test]
fn check_config_validates_example_without_starting_host() {
    let root = example();
    let output = Command::new(env!("CARGO_BIN_EXE_flare-server"))
        .arg("--check-config")
        .arg(root.join("server.flare"))
        .arg("--resource-dir")
        .arg(root.join("resources"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("plan only; no script execution or host admission"));
    assert!(stdout.contains(
        "resource=fixture-ui kind=Resource version=1.0.0 dependencies=fixture-world@1.0.0"
    ));
    assert!(
        stdout.find("resource=fixture-world").unwrap()
            < stdout.find("resource=fixture-ui").unwrap()
    );
    assert!(
        stdout.find("resource=fixture-ui").unwrap()
            < stdout.find("resource=synthetic-demo").unwrap()
    );
    assert!(!stdout.contains("shutdown=complete"));
}

#[test]
fn check_config_cannot_be_combined_with_host_run_and_bad_manifest_rejects() {
    let root = example();
    let output = Command::new(env!("CARGO_BIN_EXE_flare-server"))
        .args(["--ticks", "1", "--check-config"])
        .arg(root.join("server.flare"))
        .arg("--resource-dir")
        .arg(root.join("resources"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!String::from_utf8(output.stdout)
        .unwrap()
        .contains("shutdown=complete"));
    let output = Command::new(env!("CARGO_BIN_EXE_flare-server"))
        .arg("--check-config")
        .arg(root.join("server.flare"))
        .arg("--resource-dir")
        .arg(&root) // required manifests aren't here
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!String::from_utf8(output.stdout)
        .unwrap()
        .contains("shutdown=complete"));
}

#[test]
fn fixture_config_runs_compiled_in_gamemode_and_rejects_persistence_mix() {
    let root = example();
    let mut command = Command::new(env!("CARGO_BIN_EXE_flare-server"));
    command
        .arg("--fixture-config")
        .arg(root.join("server.flare"))
        .arg("--resource-dir")
        .arg(root.join("resources"))
        .args(["--ticks", "3"]);
    let output = command.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("gamemode=synthetic-demo max_players=128 started=3"));
    assert!(stdout.contains("gamemode_version=1.0.0"));
    assert!(stdout.contains("work_units=15 resource_outputs=6 resource_faults=0 stop_faults=0"));
    assert!(stdout.contains("shutdown=complete"));
    let rejected = command
        .arg("--restore")
        .arg(root.join("unused"))
        .output()
        .unwrap();
    assert!(!rejected.status.success());
    assert!(!String::from_utf8(rejected.stdout)
        .unwrap()
        .contains("started="));
}

#[test]
fn explicit_data_only_sdk_fixture_is_activated_without_executable_loader() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/sdk-fixture");
    let mut command = Command::new(env!("CARGO_BIN_EXE_flare-server"));
    command
        .arg("--fixture-config")
        .arg(root.join("server.flare"))
        .arg("--resource-dir")
        .arg(root.join("resources"))
        .args(["--ticks", "3"]);
    let rejected = command.output().unwrap();
    assert!(!rejected.status.success()); // no implicit data-only code source
    let output = command
        .arg("--program-dir")
        .arg(root.join("programs"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("local data-only fixture gamemode=sdk-demo max_players=8 started=1"));
    assert!(stdout.contains("gamemode_version=0.1.0"));
    assert!(stdout.contains("work_units=12 resource_outputs=6 resource_faults=0 stop_faults=0"));
    assert!(stdout.contains("shutdown=complete"));
    let rejected = Command::new(env!("CARGO_BIN_EXE_flare-server"))
        .arg("--program-dir")
        .arg(root.join("programs"))
        .output()
        .unwrap();
    assert!(!rejected.status.success());
}
