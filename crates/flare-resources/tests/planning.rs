use flare_resources::*;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

const CONFIG: &str = include_str!("../../../examples/synthetic-gamemode/server.flare");
const MODE: &str =
    include_str!("../../../examples/synthetic-gamemode/resources/synthetic-demo.flare");
const WORLD: &str =
    include_str!("../../../examples/synthetic-gamemode/resources/fixture-world.flare");
const UI: &str = include_str!("../../../examples/synthetic-gamemode/resources/fixture-ui.flare");

fn manifest(text: &str) -> Manifest {
    parse_manifest(text).unwrap()
}
fn config(text: &str) -> Config {
    parse_config(text).unwrap()
}
fn id(s: &str) -> ResourceId {
    ResourceId::parse(s).unwrap()
}
fn standard() -> [Manifest; 3] {
    [manifest(MODE), manifest(WORLD), manifest(UI)]
}

#[test]
fn deterministic_plan_loads_dependencies_before_gamemode() {
    let first = plan(config(CONFIG), standard()).unwrap();
    let second = plan(
        config(CONFIG),
        [manifest(UI), manifest(WORLD), manifest(MODE)],
    )
    .unwrap();
    assert_eq!(first.ordered(), second.ordered());
    assert_eq!(
        first
            .ordered()
            .iter()
            .map(|m| m.id().as_str())
            .collect::<Vec<_>>(),
        vec!["fixture-world", "fixture-ui", "synthetic-demo"]
    );
    assert_eq!(first.config().gamemode(), &id("synthetic-demo"));
    assert_eq!(first.config().max_players(), 128);
    assert_eq!(
        first.total_budget(),
        Budget {
            cpu_us_per_tick: 2000,
            memory_kib: 16384,
            events_per_tick: 192
        }
    );
}

#[test]
fn maximum_resource_set_remains_bounded_and_gamemode_is_last() {
    let ids: Vec<_> = (0..MAX_RESOURCES - 1).map(|i| format!("r{i:02}")).collect();
    let mut source = format!("format=2\nname=capacity fixture\nmax_players=128\ntick_hz=30\ngamemode=a-demo\nresources={}\ncpu_us_per_tick=1000\nmemory_kib=1000\nevents_per_tick=0\ngrant.a-demo=\npin.a-demo=1.0.0\n", ids.join(","));
    let mut manifests = Vec::new();
    for (i, name) in ids.iter().enumerate() {
        source.push_str(&format!("grant.{name}=\npin.{name}=1.0.0\n"));
        let dependency = i
            .checked_sub(1)
            .map_or(String::new(), |j| format!("{}@1.0.0", ids[j]));
        manifests.push(manifest(&format!("format=2\nsdk=1\nid={name}\nversion=1.0.0\nkind=resource\ndependencies={dependency}\npermissions=\ncpu_us_per_tick=1\nmemory_kib=1\nevents_per_tick=0\n")));
    }
    manifests.push(manifest("format=2\nsdk=1\nid=a-demo\nversion=1.0.0\nkind=gamemode\ndependencies=\npermissions=\ncpu_us_per_tick=1\nmemory_kib=1\nevents_per_tick=0\n"));
    manifests.reverse();
    let planned = plan(config(&source), manifests).unwrap();
    assert_eq!(planned.ordered().len(), MAX_RESOURCES);
    assert_eq!(planned.ordered().last().unwrap().id().as_str(), "a-demo");
    for (item, expected) in planned.ordered().iter().zip(&ids) {
        assert_eq!(item.id().as_str(), expected);
    }
    assert_eq!(planned.total_budget().memory_kib, MAX_RESOURCES as u32);
}

#[test]
fn maximum_length_pins_and_grants_fit_bounded_configuration() {
    let ids: Vec<_> = (0..MAX_RESOURCES - 1)
        .map(|i| format!("r{:02}{}", i, "a".repeat(45)))
        .collect();
    let mode = format!("m{}", "b".repeat(47));
    let mut source = format!("format=2\nname=capacity\nmax_players=128\ntick_hz=30\ngamemode={mode}\nresources={}\ncpu_us_per_tick=1000\nmemory_kib=1000\nevents_per_tick=0\n", ids.join(","));
    let version = "4294967295.4294967295.4294967295";
    let permissions =
        "world.read,world.command,events.publish,storage.read,storage.write,ui.publish";
    let mut manifests = Vec::new();
    for name in ids.iter().chain(std::iter::once(&mode)) {
        source.push_str(&format!(
            "grant.{name}={permissions}\npin.{name}={version}\n"
        ));
        let kind = if name == &mode {
            "gamemode"
        } else {
            "resource"
        };
        manifests.push(manifest(&format!("format=2\nsdk=1\nid={name}\nversion={version}\nkind={kind}\ndependencies=\npermissions={permissions}\ncpu_us_per_tick=1\nmemory_kib=1\nevents_per_tick=0\n")));
    }
    assert!(source.len() <= MAX_CONFIG_BYTES);
    assert_eq!(
        plan(config(&source), manifests).unwrap().ordered().len(),
        MAX_RESOURCES
    );
}

#[test]
fn exact_enabled_set_rejects_missing_duplicate_and_unexpected_manifests() {
    assert_eq!(
        plan(config(CONFIG), [manifest(MODE), manifest(UI)]).unwrap_err(),
        Error::MissingManifest(id("fixture-world"))
    );
    assert_eq!(
        plan(
            config(CONFIG),
            [manifest(MODE), manifest(WORLD), manifest(WORLD)]
        )
        .unwrap_err(),
        Error::DuplicateManifest(id("fixture-world"))
    );
    let unexpected = WORLD.replace("id=fixture-world", "id=extra");
    assert_eq!(
        plan(
            config(CONFIG),
            [manifest(MODE), manifest(WORLD), manifest(&unexpected)]
        )
        .unwrap_err(),
        Error::UnexpectedManifest(id("extra"))
    );
    let second_mode = UI.replace("kind=resource", "kind=gamemode");
    assert_eq!(
        plan(
            config(CONFIG),
            [manifest(MODE), manifest(WORLD), manifest(&second_mode)]
        )
        .unwrap_err(),
        Error::WrongKind(id("fixture-ui"))
    );
}

#[test]
fn missing_dependencies_and_cycles_fail_closed() {
    let missing = UI.replace(
        "dependencies=fixture-world@1.0.0",
        "dependencies=absent@1.0.0",
    );
    assert_eq!(
        plan(
            config(CONFIG),
            [manifest(MODE), manifest(WORLD), manifest(&missing)]
        )
        .unwrap_err(),
        Error::MissingDependency(id("fixture-ui"), id("absent"))
    );
    let cycle = WORLD.replace("dependencies=", "dependencies=fixture-ui@1.0.0");
    assert_eq!(
        plan(
            config(CONFIG),
            [manifest(MODE), manifest(&cycle), manifest(UI)]
        )
        .unwrap_err(),
        Error::DependencyCycle
    );
    let self_cycle = WORLD.replace("dependencies=", "dependencies=fixture-world@1.0.0");
    assert_eq!(
        plan(
            config(CONFIG),
            [manifest(MODE), manifest(&self_cycle), manifest(UI)]
        )
        .unwrap_err(),
        Error::DependencyCycle
    );
    let wrong_direction = WORLD.replace("dependencies=", "dependencies=synthetic-demo@1.0.0");
    assert_eq!(
        plan(
            config(CONFIG),
            [manifest(MODE), manifest(&wrong_direction), manifest(UI)]
        )
        .unwrap_err(),
        Error::DependencyOnGamemode(id("fixture-world"))
    );
}

#[test]
fn grants_are_resource_scoped_and_deny_by_default() {
    let no_grant = CONFIG.replace("grant.fixture-ui=ui.publish\n", "");
    assert_eq!(
        plan(config(&no_grant), standard()).unwrap_err(),
        Error::MissingGrant(id("fixture-ui"))
    );
    let empty = CONFIG.replace("grant.fixture-ui=ui.publish", "grant.fixture-ui=");
    assert_eq!(
        plan(config(&empty), standard()).unwrap_err(),
        Error::PermissionDenied(id("fixture-ui"), Permission::UiPublish)
    );
    let escalation = UI.replace(
        "permissions=ui.publish",
        "permissions=ui.publish,world.command",
    );
    assert_eq!(
        plan(
            config(CONFIG),
            [manifest(MODE), manifest(WORLD), manifest(&escalation)]
        )
        .unwrap_err(),
        Error::PermissionDenied(id("fixture-ui"), Permission::WorldCommand)
    );
    let extra_grant = format!("{CONFIG}\ngrant.absent=world.read");
    assert_eq!(
        parse_config(&extra_grant).unwrap_err(),
        Error::UnexpectedGrant(id("absent"))
    );
}

#[test]
fn budget_and_version_checks_reject_invalid_declarations() {
    let config_small = CONFIG.replace("cpu_us_per_tick=3000", "cpu_us_per_tick=1999");
    assert_eq!(
        plan(config(&config_small), standard()).unwrap_err(),
        Error::BudgetExceeded
    );
    let insufficient_memory = CONFIG.replace("memory_kib=32768", "memory_kib=16383");
    assert_eq!(
        plan(config(&insufficient_memory), standard()).unwrap_err(),
        Error::BudgetExceeded
    );
    let insufficient_events = CONFIG.replace("events_per_tick=256", "events_per_tick=191");
    assert_eq!(
        plan(config(&insufficient_events), standard()).unwrap_err(),
        Error::BudgetExceeded
    );
    assert_eq!(
        parse_manifest(&WORLD.replace("memory_kib=4096", "memory_kib=65537")).unwrap_err(),
        Error::BudgetExceeded
    );
    assert_eq!(
        parse_manifest(&WORLD.replace("sdk=1", "sdk=2")).unwrap_err(),
        Error::UnsupportedSdk
    );
    assert_eq!(
        parse_config(&CONFIG.replace("format=2", "format=1")).unwrap_err(),
        Error::UnsupportedFormat
    );
    assert_eq!(
        parse_config(&CONFIG.replace("max_players=128", "max_players=257")).unwrap_err(),
        Error::InvalidValue("max_players")
    );
    assert_eq!(
        parse_config(&CONFIG.replace("tick_hz=30", "tick_hz=60")).unwrap_err(),
        Error::InvalidValue("tick_hz")
    );
}

#[test]
fn package_versions_are_canonical_bounded_exact_releases() {
    for value in [
        "",
        "1",
        "1.0",
        "1.0.0.0",
        "01.0.0",
        "1.00.0",
        "1.0.00",
        "1..0",
        "v1.0.0",
        "^1.0.0",
        "1.0.*",
        "1.0.0-alpha",
        "1.0.0+build",
        "1.0.4294967296",
        "-1.0.0",
        "１.0.0",
        " 1.0.0",
    ] {
        assert_eq!(
            PackageVersion::parse(value),
            Err(Error::InvalidValue("version")),
            "{value}"
        );
    }
    for value in ["0.0.0", "1.2.3", "4294967295.4294967295.4294967295"] {
        assert_eq!(PackageVersion::parse(value).unwrap().to_string(), value);
    }
    assert!(PackageVersion::parse("1.10.0").unwrap() > PackageVersion::parse("1.2.9").unwrap());
    assert_eq!(
        parse_manifest(&WORLD.replace("version=1.0.0\n", "")).unwrap_err(),
        Error::MissingKey("version")
    );
    assert_eq!(
        parse_manifest(&WORLD.replace("format=2", "format=1")).unwrap_err(),
        Error::UnsupportedFormat
    );
    assert_eq!(
        parse_manifest(&UI.replace("fixture-world@1.0.0", "fixture-world")).unwrap_err(),
        Error::InvalidValue("dependencies")
    );
    assert_eq!(
        parse_manifest(&UI.replace(
            "fixture-world@1.0.0",
            "fixture-world@1.0.0,fixture-world@2.0.0"
        ))
        .unwrap_err(),
        Error::DuplicateListItem
    );
}

#[test]
fn operator_pins_are_required_exact_and_cannot_select_extra_resources() {
    let old = PackageVersion::new(1, 0, 0);
    let newer = PackageVersion::new(1, 1, 0);
    let missing = CONFIG.replace("pin.fixture-ui=1.0.0\n", "");
    assert_eq!(
        plan(config(&missing), standard()).unwrap_err(),
        Error::MissingPin(id("fixture-ui"))
    );
    assert_eq!(
        parse_config(&format!("{CONFIG}\npin.unselected=1.0.0")).unwrap_err(),
        Error::UnexpectedPin(id("unselected"))
    );
    assert!(matches!(
        parse_config(&format!("{CONFIG}\npin.fixture-ui=1.0.0")),
        Err(Error::DuplicateKey(_))
    ));
    let changed = UI.replace("version=1.0.0", "version=1.1.0");
    assert_eq!(
        plan(
            config(CONFIG),
            [manifest(WORLD), manifest(&changed), manifest(MODE)]
        )
        .unwrap_err(),
        Error::VersionMismatch {
            resource: id("fixture-ui"),
            expected: old,
            actual: newer
        }
    );
    let pinned = plan(config(CONFIG), standard()).unwrap();
    assert_eq!(pinned.config().pins().len(), 3);
    assert_eq!(pinned.ordered()[0].version(), old);
    assert_eq!(
        pinned.ordered()[1].dependencies()[&id("fixture-world")],
        old
    );
}

#[test]
fn dependency_pin_conflicts_even_when_operator_pin_matches_manifest() {
    let old = PackageVersion::new(1, 0, 0);
    let newer = PackageVersion::new(1, 1, 0);
    let pinned = CONFIG.replace("pin.fixture-world=1.0.0", "pin.fixture-world=1.1.0");
    let world = WORLD.replace("version=1.0.0", "version=1.1.0");
    assert_eq!(
        plan(
            config(&pinned),
            [manifest(&world), manifest(UI), manifest(MODE)]
        )
        .unwrap_err(),
        Error::DependencyVersionMismatch {
            resource: id("fixture-ui"),
            dependency: id("fixture-world"),
            expected: old,
            actual: newer
        }
    );
    let ui = UI.replace("fixture-world@1.0.0", "fixture-world@1.1.0");
    let mode = MODE.replace("fixture-world@1.0.0", "fixture-world@1.1.0");
    let first = plan(
        config(&pinned),
        [manifest(&world), manifest(&ui), manifest(&mode)],
    )
    .unwrap();
    let second = plan(
        config(&pinned),
        [manifest(&mode), manifest(&ui), manifest(&world)],
    )
    .unwrap();
    assert_eq!(first.ordered(), second.ordered());
    assert_eq!(first.ordered()[0].version(), newer);
    assert!(
        matches!(builtin::programs(&first), Err(fixture::RuntimeError::UnsupportedPackageVersion(name, version)) if name == id("fixture-world") && version == newer)
    );
}

#[test]
fn parse_limits_and_portable_identifiers_reject_ambiguous_metadata() {
    for value in [
        "",
        "../outside",
        "a/b",
        "a\\b",
        "A",
        "a.txt",
        "con",
        "com1",
        "lpt9",
        "a:thing",
        " abc",
    ] {
        assert!(matches!(ResourceId::parse(value), Err(Error::InvalidId(_))));
    }
    assert!(ResourceId::parse("fixture-123").is_ok());
    assert!(matches!(
        parse_config(&format!("{CONFIG}\nname=duplicate")),
        Err(Error::DuplicateKey(_))
    ));
    assert!(matches!(
        parse_manifest(&format!("{WORLD}\nentrypoint=anything")),
        Err(Error::UnknownKey(_))
    ));
    assert!(matches!(
        parse_manifest(&WORLD.replace("permissions=world.read", "permissions=process.start")),
        Err(Error::UnknownPermission(_))
    ));
    assert_eq!(
        parse_manifest(&WORLD.replace(
            "permissions=world.read",
            "permissions=world.read,world.read"
        ))
        .unwrap_err(),
        Error::DuplicateListItem
    );
    assert_eq!(
        parse_config(&"x".repeat(MAX_CONFIG_BYTES + 1)).unwrap_err(),
        Error::TooLarge
    );
    assert_eq!(
        parse_manifest(&"x".repeat(MAX_MANIFEST_BYTES + 1)).unwrap_err(),
        Error::TooLarge
    );
    let too_many = (0..MAX_RESOURCES)
        .map(|i| format!("r{i}"))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(
        parse_config(&CONFIG.replace(
            "resources=fixture-world,fixture-ui",
            &format!("resources={too_many}")
        ))
        .unwrap_err(),
        Error::Capacity
    );
    let too_many = (0..MAX_DEPENDENCIES + 1)
        .map(|i| format!("r{i}@1.0.0"))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(
        parse_manifest(&WORLD.replace("dependencies=", &format!("dependencies={too_many}")))
            .unwrap_err(),
        Error::Capacity
    );
}

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "flare-resource-plan-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        for file in [
            "server.flare",
            "synthetic-demo.flare",
            "fixture-world.flare",
            "fixture-ui.flare",
            "unused.flare",
        ] {
            let _ = fs::remove_file(self.0.join(file));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

#[test]
fn loader_reads_only_selected_regular_metadata_and_checks_identity() {
    let dir = TempDir::new();
    let config = dir.0.join("server.flare");
    let world = dir.0.join("fixture-world.flare");
    fs::write(&config, CONFIG).unwrap();
    fs::write(dir.0.join("synthetic-demo.flare"), MODE).unwrap();
    fs::write(&world, WORLD).unwrap();
    fs::write(dir.0.join("fixture-ui.flare"), UI).unwrap();
    fs::write(dir.0.join("unused.flare"), "not parsed").unwrap();
    assert_eq!(load_plan(&config, &dir.0).unwrap().ordered().len(), 3);
    fs::write(&world, WORLD.replace("version=1.0.0", "version=1.0.1")).unwrap();
    assert!(matches!(
        load_plan(&config, &dir.0),
        Err(LoadError::Parse(Error::VersionMismatch { .. }))
    ));
    fs::write(&world, WORLD.replace("id=fixture-world", "id=wrong")).unwrap();
    assert!(matches!(
        load_plan(&config, &dir.0),
        Err(LoadError::Parse(Error::ManifestIdMismatch(_, _)))
    ));
    fs::write(&world, vec![0; MAX_MANIFEST_BYTES + 1]).unwrap();
    assert!(matches!(
        load_plan(&config, &dir.0),
        Err(LoadError::Parse(Error::TooLarge))
    ));
    fs::write(&world, [0xff]).unwrap();
    assert!(matches!(
        load_plan(&config, &dir.0),
        Err(LoadError::Parse(Error::InvalidValue("utf8")))
    ));
    #[cfg(unix)]
    {
        fs::remove_file(&world).unwrap();
        std::os::unix::fs::symlink(dir.0.join("unused.flare"), &world).unwrap();
        assert!(matches!(load_plan(&config, &dir.0), Err(LoadError::Io(_))));
    }
}
