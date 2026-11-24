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
