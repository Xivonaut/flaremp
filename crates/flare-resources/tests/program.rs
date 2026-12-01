use flare_resources::fixture::{FixtureView, RuntimeError, Supervisor};
use flare_resources::{
    load_plan, program, Error as MetadataError, PackageVersion, Permission, ResourceId,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const EXAMPLE: &str = include_str!("../../../examples/sdk-fixture/programs/sdk-demo.flp");
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/sdk-fixture")
}
fn id() -> ResourceId {
    ResourceId::parse("sdk-demo").unwrap()
}

#[test]
fn sdk_record_preserves_identity_and_runs_with_bounded_synthetic_view() {
    let root = root();
    let plan = load_plan(&root.join("server.flare"), &root.join("resources")).unwrap();
    let record = program::parse(EXAMPLE).unwrap();
    assert_eq!(record.id(), &id());
    assert_eq!(record.version(), PackageVersion::new(0, 1, 0));
    let programs = program::load(&plan, &root.join("programs")).unwrap();
    let mut supervisor = Supervisor::new(&plan, programs).unwrap();
    let view = FixtureView::new(37).unwrap();
    supervisor.start(view).unwrap();
    for tick in 1..=3 {
        let report = supervisor.tick(tick, view).unwrap();
        assert_eq!(report.outcomes[0].work_units, 4);
        assert_eq!(
            report.outputs.iter().map(|o| o.value).collect::<Vec<_>>(),
            [37, tick as i64]
        );
    }
    supervisor.stop(view).unwrap();
}

#[test]
fn rejects_malformed_opcode_operands_and_noncanonical_numbers() {
    for bad in [
        "read-count",
        "read-count:16",
        "read-count:-1",
        "read-count:01",
        "read-count:0:1",
        "set:0",
        "set:0:+1",
        "set:0:-0",
        "set:0:01",
        "set:0:9223372036854775808",
        "set:0:-9223372036854775809",
        "add:0:1:2",
        "emit:0,",
        "unknown:0",
        "set:0:1, emit:0",
    ] {
        let text = EXAMPLE.replace(
            "tick=read-count:0,emit:0,add:1:1,ui:1",
            &format!("tick={bad}"),
        );
        assert!(
            matches!(
                program::parse(&text),
                Err(program::Error::InvalidInstruction)
            ),
            "{bad}"
        );
    }
    let limits = EXAMPLE.replace(
        "tick=read-count:0,emit:0,add:1:1,ui:1",
        "tick=set:15:-9223372036854775808,add:0:9223372036854775807",
    );
    assert!(program::parse(&limits).is_ok());
}

#[test]
fn metadata_and_operation_limits_are_independent() {
    assert!(matches!(
        program::parse(&EXAMPLE.replace("format=1", "format=2")),
        Err(program::Error::UnsupportedFormat)
    ));
    assert!(matches!(
        program::parse(&EXAMPLE.replace("sdk=1", "sdk=2")),
        Err(program::Error::Metadata(MetadataError::UnsupportedSdk))
    ));
    assert!(matches!(
        program::parse(&EXAMPLE.replace("fuel=4", "fuel=0")),
        Err(program::Error::Runtime(RuntimeError::InvalidProgram))
    ));
    assert!(matches!(
        program::parse(&EXAMPLE.replace("fuel=4", "fuel=65")),
        Err(program::Error::Runtime(RuntimeError::InvalidProgram))
    ));
    assert!(matches!(
        program::parse(&format!("{EXAMPLE}\nentrypoint=script.js")),
        Err(program::Error::Metadata(MetadataError::UnknownKey(_)))
    ));
    assert!(matches!(
        program::parse(&format!("{EXAMPLE}\nstop=")),
        Err(program::Error::Metadata(MetadataError::DuplicateKey(_)))
    ));
    assert!(matches!(
        program::parse(&"x".repeat(program::MAX_PROGRAM_BYTES + 1)),
        Err(program::Error::Metadata(MetadataError::TooLarge))
    ));
    let max = ["add:15:-9223372036854775808"; 64].join(",");
    let text = format!("format=1\nsdk=1\nid=sdk-demo\nversion=0.1.0\nfuel=64\nstart={max}\ntick={max}\nstop={max}\n");
    assert!(text.len() <= program::MAX_PROGRAM_BYTES);
    assert!(program::parse(&text).is_ok());
    let too_many = ["emit:0"; 65].join(",");
    assert!(matches!(
        program::parse(&EXAMPLE.replace("stop=", &format!("stop={too_many}"))),
        Err(program::Error::TooManyOperations)
    ));
}

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "flare-program-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("sdk-demo.flp"));
        let _ = fs::remove_file(self.0.join("unused.flp"));
        let _ = fs::remove_dir(&self.0);
    }
}

#[test]
fn loader_uses_exact_selected_files_and_rejects_wrong_id_version_or_path_type() {
    let root = root();
    let plan = load_plan(&root.join("server.flare"), &root.join("resources")).unwrap();
    let dir = TempDir::new();
    let path = dir.0.join("sdk-demo.flp");
    assert!(program::load(&plan, &dir.0).is_err());
    fs::write(&path, EXAMPLE).unwrap();
    fs::write(dir.0.join("unused.flp"), "not valid").unwrap();
    assert_eq!(program::load(&plan, &dir.0).unwrap().len(), 1);
    fs::write(&path, EXAMPLE.replace("id=sdk-demo", "id=unknown")).unwrap();
    assert!(matches!(
        program::load(&plan, &dir.0),
        Err(program::Error::IdentityMismatch { .. })
    ));
    fs::write(&path, EXAMPLE.replace("version=0.1.0", "version=0.1.1")).unwrap();
    assert!(matches!(
        program::load(&plan, &dir.0),
        Err(program::Error::VersionMismatch { .. })
    ));
    fs::write(&path, [0xff]).unwrap();
    assert!(matches!(
        program::load(&plan, &dir.0),
        Err(program::Error::Load(_))
    ));
    fs::write(&path, vec![0; program::MAX_PROGRAM_BYTES + 1]).unwrap();
    assert!(matches!(
        program::load(&plan, &dir.0),
        Err(program::Error::Load(_))
    ));
    assert!(matches!(
        program::load(&plan, &path),
        Err(program::Error::InvalidRoot)
    ));
    #[cfg(unix)]
    {
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(dir.0.join("unused.flp"), &path).unwrap();
        assert!(matches!(
            program::load(&plan, &dir.0),
            Err(program::Error::Load(_))
        ));
    }
}

#[test]
fn parsed_program_does_not_grant_capabilities() {
    use flare_resources::{parse_config, parse_manifest, plan};
    let config = include_str!("../../../examples/sdk-fixture/server.flare");
    let manifest = include_str!("../../../examples/sdk-fixture/resources/sdk-demo.flare").replace(
        "world.read,events.publish,ui.publish",
        "world.read,events.publish",
    );
    let plan = plan(
        parse_config(config).unwrap(),
        [parse_manifest(&manifest).unwrap()],
    )
    .unwrap();
    let programs = program::load(&plan, &root().join("programs")).unwrap();
    assert!(
        matches!(Supervisor::new(&plan, programs), Err(RuntimeError::PermissionDenied(resource, Permission::UiPublish)) if resource == id())
    );
}
