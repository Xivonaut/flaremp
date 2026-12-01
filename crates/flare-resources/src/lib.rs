//! Declarative local resource planning. No script execution, dynamic loading or networking.
pub mod builtin;
pub mod fixture;
pub mod program;
use flare_core::{PlayerCapacity, TICK_HZ};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

pub const SDK_VERSION: u32 = 1;
pub const MAX_RESOURCES: usize = 64;
pub const MAX_DEPENDENCIES: usize = 16;
pub const METADATA_FORMAT: u32 = 2;
pub const MAX_CONFIG_BYTES: usize = 24_576;
pub const MAX_MANIFEST_BYTES: usize = 8_192;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ResourceId(String);

impl ResourceId {
    pub fn parse(value: &str) -> Result<Self, Error> {
        let bytes = value.as_bytes();
        // IDs are portable filenames, never paths. Reserved Windows device names
        // are rejected even though this loader only reads metadata files.
        let reserved = matches!(value, "con" | "prn" | "aux" | "nul")
            || (value.len() == 4
                && (value.starts_with("com") || value.starts_with("lpt"))
                && bytes[3].is_ascii_digit());
        if !(1..=48).contains(&bytes.len())
            || reserved
            || !bytes[0].is_ascii_lowercase()
            || !bytes
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
        {
            return Err(Error::InvalidId(value.into()));
        }
        Ok(Self(value.into()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Canonical stable numeric package release. Not a range or a content identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PackageVersion {
    major: u32,
    minor: u32,
    patch: u32,
}

impl PackageVersion {
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    pub fn parse(value: &str) -> Result<Self, Error> {
        fn component(value: Option<&str>) -> Result<u32, Error> {
            let value = value.ok_or(Error::InvalidValue("version"))?;
            if value.is_empty()
                || value.len() > 10
                || (value.len() > 1 && value.starts_with('0'))
                || !value.bytes().all(|b| b.is_ascii_digit())
            {
                return Err(Error::InvalidValue("version"));
            }
            value.parse().map_err(|_| Error::InvalidValue("version"))
        }
        let mut parts = value.split('.');
        let version = Self::new(
            component(parts.next())?,
            component(parts.next())?,
            component(parts.next())?,
        );
        if parts.next().is_some() {
            return Err(Error::InvalidValue("version"));
        }
        Ok(version)
    }
}

impl fmt::Display for PackageVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Permission {
    WorldRead,
    WorldCommand,
    EventsPublish,
    StorageRead,
    StorageWrite,
    UiPublish,
}

impl Permission {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WorldRead => "world.read",
            Self::WorldCommand => "world.command",
            Self::EventsPublish => "events.publish",
            Self::StorageRead => "storage.read",
            Self::StorageWrite => "storage.write",
            Self::UiPublish => "ui.publish",
        }
    }

    fn parse(value: &str) -> Result<Self, Error> {
        match value {
            "world.read" => Ok(Self::WorldRead),
            "world.command" => Ok(Self::WorldCommand),
            "events.publish" => Ok(Self::EventsPublish),
            "storage.read" => Ok(Self::StorageRead),
            "storage.write" => Ok(Self::StorageWrite),
            "ui.publish" => Ok(Self::UiPublish),
            _ => Err(Error::UnknownPermission(value.into())),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Budget {
    pub cpu_us_per_tick: u32,
    pub memory_kib: u32,
    pub events_per_tick: u32,
}

pub const MAX_TOTAL_BUDGET: Budget = Budget {
    cpu_us_per_tick: 10_000,
    memory_kib: 262_144,
    events_per_tick: 4_096,
};
pub const MAX_RESOURCE_BUDGET: Budget = Budget {
    cpu_us_per_tick: 5_000,
    memory_kib: 65_536,
    events_per_tick: 1_024,
};

impl Budget {
    fn fits(self, ceiling: Self) -> bool {
        self.cpu_us_per_tick <= ceiling.cpu_us_per_tick
            && self.memory_kib <= ceiling.memory_kib
            && self.events_per_tick <= ceiling.events_per_tick
    }
    fn add(self, other: Self) -> Option<Self> {
        Some(Self {
            cpu_us_per_tick: self.cpu_us_per_tick.checked_add(other.cpu_us_per_tick)?,
            memory_kib: self.memory_kib.checked_add(other.memory_kib)?,
            events_per_tick: self.events_per_tick.checked_add(other.events_per_tick)?,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Gamemode,
    Resource,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    id: ResourceId,
    version: PackageVersion,
    kind: Kind,
    dependencies: BTreeMap<ResourceId, PackageVersion>,
    permissions: BTreeSet<Permission>,
    budget: Budget,
}

impl Manifest {
    pub fn id(&self) -> &ResourceId {
        &self.id
    }
    pub fn version(&self) -> PackageVersion {
        self.version
    }
    pub fn kind(&self) -> Kind {
        self.kind
    }
    pub fn permissions(&self) -> &BTreeSet<Permission> {
        &self.permissions
    }
    pub fn budget(&self) -> Budget {
        self.budget
    }
    pub fn dependencies(&self) -> &BTreeMap<ResourceId, PackageVersion> {
        &self.dependencies
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    name: String,
    max_players: PlayerCapacity,
    gamemode: ResourceId,
    resources: BTreeSet<ResourceId>,
    grants: BTreeMap<ResourceId, BTreeSet<Permission>>,
    pins: BTreeMap<ResourceId, PackageVersion>,
    budget: Budget,
}

impl Config {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn max_players(&self) -> usize {
        self.max_players.get()
    }
    pub fn player_capacity(&self) -> PlayerCapacity {
        self.max_players
    }
    pub fn gamemode(&self) -> &ResourceId {
        &self.gamemode
    }
    pub fn budget(&self) -> Budget {
        self.budget
    }
    pub fn pins(&self) -> &BTreeMap<ResourceId, PackageVersion> {
        &self.pins
    }
    fn selected(&self) -> BTreeSet<ResourceId> {
        let mut selected = self.resources.clone();
        selected.insert(self.gamemode.clone());
        selected
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    TooLarge,
    InvalidLine(usize),
    DuplicateKey(String),
    UnknownKey(String),
    MissingKey(&'static str),
    InvalidValue(&'static str),
    InvalidId(String),
    UnknownPermission(String),
    DuplicateListItem,
    Capacity,
    UnsupportedFormat,
    UnsupportedSdk,
    DuplicateManifest(ResourceId),
    UnexpectedManifest(ResourceId),
    MissingManifest(ResourceId),
    WrongKind(ResourceId),
    MissingGrant(ResourceId),
    UnexpectedGrant(ResourceId),
    MissingPin(ResourceId),
    UnexpectedPin(ResourceId),
    VersionMismatch {
        resource: ResourceId,
        expected: PackageVersion,
        actual: PackageVersion,
    },
    DependencyVersionMismatch {
        resource: ResourceId,
        dependency: ResourceId,
        expected: PackageVersion,
        actual: PackageVersion,
    },
    PermissionDenied(ResourceId, Permission),
    BudgetExceeded,
    MissingDependency(ResourceId, ResourceId),
    DependencyOnGamemode(ResourceId),
    DependencyCycle,
    ManifestIdMismatch(ResourceId, ResourceId),
}

type Fields = BTreeMap<String, String>;

// Intentionally a restricted data-only key/value format, not an ad hoc TOML parser.
fn fields(text: &str, limit: usize) -> Result<Fields, Error> {
    if text.len() > limit {
        return Err(Error::TooLarge);
    }
    let mut result = Fields::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once('=').ok_or(Error::InvalidLine(i + 1))?;
        let key = key.trim();
        let value = value.trim();
        if key.is_empty()
            || !key.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'.' | b'-')
            })
            || value.chars().any(char::is_control)
        {
            return Err(Error::InvalidLine(i + 1));
        }
        if result.insert(key.into(), value.into()).is_some() {
            return Err(Error::DuplicateKey(key.into()));
        }
    }
    Ok(result)
}

fn take(fields: &mut Fields, key: &'static str) -> Result<String, Error> {
    fields.remove(key).ok_or(Error::MissingKey(key))
}

fn number(fields: &mut Fields, key: &'static str) -> Result<u32, Error> {
    let value = take(fields, key)?;
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::InvalidValue(key));
    }
    value.parse().map_err(|_| Error::InvalidValue(key))
}

fn format(fields: &mut Fields) -> Result<(), Error> {
    if number(fields, "format")? != METADATA_FORMAT {
        return Err(Error::UnsupportedFormat);
    }
    Ok(())
}

fn dependencies(value: &str) -> Result<BTreeMap<ResourceId, PackageVersion>, Error> {
    let mut result = BTreeMap::new();
    if value.is_empty() {
        return Ok(result);
    }
    for item in value.split(',') {
        if result.len() >= MAX_DEPENDENCIES {
            return Err(Error::Capacity);
        }
        let (id, version) = item
            .trim()
            .split_once('@')
            .ok_or(Error::InvalidValue("dependencies"))?;
        let id = ResourceId::parse(id)?;
        let version = PackageVersion::parse(version)?;
        if result.insert(id, version).is_some() {
            return Err(Error::DuplicateListItem);
        }
    }
    Ok(result)
}

fn list<T: Ord>(
    value: &str,
    limit: usize,
    parse: impl Fn(&str) -> Result<T, Error>,
) -> Result<BTreeSet<T>, Error> {
    let mut values = BTreeSet::new();
    if value.is_empty() {
        return Ok(values);
    }
    for item in value.split(',') {
        if values.len() >= limit {
            return Err(Error::Capacity);
        }
        if !values.insert(parse(item.trim())?) {
            return Err(Error::DuplicateListItem);
        }
    }
    Ok(values)
}

fn budget(fields: &mut Fields, max: Budget) -> Result<Budget, Error> {
    let budget = Budget {
        cpu_us_per_tick: number(fields, "cpu_us_per_tick")?,
        memory_kib: number(fields, "memory_kib")?,
        events_per_tick: number(fields, "events_per_tick")?,
    };
    if budget.cpu_us_per_tick == 0 || budget.memory_kib == 0 || !budget.fits(max) {
        return Err(Error::BudgetExceeded);
    }
    Ok(budget)
}

pub fn parse_manifest(text: &str) -> Result<Manifest, Error> {
    let mut fields = fields(text, MAX_MANIFEST_BYTES)?;
    format(&mut fields)?;
    if number(&mut fields, "sdk")? != SDK_VERSION {
        return Err(Error::UnsupportedSdk);
    }
    let id = ResourceId::parse(&take(&mut fields, "id")?)?;
    let version = PackageVersion::parse(&take(&mut fields, "version")?)?;
    let kind = match take(&mut fields, "kind")?.as_str() {
        "gamemode" => Kind::Gamemode,
        "resource" => Kind::Resource,
        _ => return Err(Error::InvalidValue("kind")),
    };
    let dependencies = dependencies(&take(&mut fields, "dependencies")?)?;
    let permissions = list(&take(&mut fields, "permissions")?, 6, Permission::parse)?;
    let budget = budget(&mut fields, MAX_RESOURCE_BUDGET)?;
    if let Some((key, _)) = fields.pop_first() {
        return Err(Error::UnknownKey(key));
    }
    Ok(Manifest {
        id,
        version,
        kind,
        dependencies,
        permissions,
        budget,
    })
}

pub fn parse_config(text: &str) -> Result<Config, Error> {
    let mut fields = fields(text, MAX_CONFIG_BYTES)?;
    format(&mut fields)?;
    let name = take(&mut fields, "name")?;
    if name.is_empty() || name.len() > 80 {
        return Err(Error::InvalidValue("name"));
    }
    let max_players = PlayerCapacity::new(number(&mut fields, "max_players")? as usize)
        .map_err(|_| Error::InvalidValue("max_players"))?;
    if number(&mut fields, "tick_hz")? != TICK_HZ {
        return Err(Error::InvalidValue("tick_hz"));
    }
    let gamemode = ResourceId::parse(&take(&mut fields, "gamemode")?)?;
    let resources = list(
        &take(&mut fields, "resources")?,
        MAX_RESOURCES - 1,
        ResourceId::parse,
    )?;
    if resources.contains(&gamemode) {
        return Err(Error::DuplicateListItem);
    }
    let budget = budget(&mut fields, MAX_TOTAL_BUDGET)?;
    let mut grants = BTreeMap::new();
    let mut pins = BTreeMap::new();
    for (key, value) in fields {
        if let Some(id) = key.strip_prefix("grant.") {
            let id = ResourceId::parse(id)?;
            if id != gamemode && !resources.contains(&id) {
                return Err(Error::UnexpectedGrant(id));
            }
            grants.insert(id, list(&value, 6, Permission::parse)?);
        } else if let Some(id) = key.strip_prefix("pin.") {
            let id = ResourceId::parse(id)?;
            if id != gamemode && !resources.contains(&id) {
                return Err(Error::UnexpectedPin(id));
            }
            pins.insert(id, PackageVersion::parse(&value)?);
        } else {
            return Err(Error::UnknownKey(key));
        }
    }
    Ok(Config {
        name,
        max_players,
        gamemode,
        resources,
        grants,
        pins,
        budget,
    })
}

#[derive(Debug)]
pub struct Plan {
    config: Config,
    ordered: Vec<Manifest>,
    total_budget: Budget,
}

impl Plan {
    pub fn config(&self) -> &Config {
        &self.config
    }
    pub fn ordered(&self) -> &[Manifest] {
        &self.ordered
    }
    pub fn total_budget(&self) -> Budget {
        self.total_budget
    }
}

/// Exact enabled set, explicit per-resource grants and deterministic dependency order.
/// A successful plan does not authorize arbitrary script execution.
pub fn plan(config: Config, manifests: impl IntoIterator<Item = Manifest>) -> Result<Plan, Error> {
    let selected = config.selected();
    let mut by_id = BTreeMap::new();
    let mut total = Budget::default();
    for manifest in manifests {
        let id = manifest.id.clone();
        if !selected.contains(&id) {
            return Err(Error::UnexpectedManifest(id));
        }
        if by_id.contains_key(&id) {
            return Err(Error::DuplicateManifest(id));
        }
        if (id == config.gamemode) != (manifest.kind == Kind::Gamemode) {
            return Err(Error::WrongKind(id));
        }
        let expected = *config
            .pins
            .get(&id)
            .ok_or_else(|| Error::MissingPin(id.clone()))?;
        if manifest.version != expected {
            return Err(Error::VersionMismatch {
                resource: id,
                expected,
                actual: manifest.version,
            });
        }
        let permissions = config
            .grants
            .get(&id)
            .ok_or_else(|| Error::MissingGrant(id.clone()))?;
        if let Some(permission) = manifest.permissions.difference(permissions).next() {
            return Err(Error::PermissionDenied(id, *permission));
        }
        for (dependency, expected) in &manifest.dependencies {
            if !selected.contains(dependency) {
                return Err(Error::MissingDependency(id, dependency.clone()));
            }
            let actual = *config
                .pins
                .get(dependency)
                .ok_or_else(|| Error::MissingPin(dependency.clone()))?;
            if actual != *expected {
                return Err(Error::DependencyVersionMismatch {
                    resource: id,
                    dependency: dependency.clone(),
                    expected: *expected,
                    actual,
                });
            }
        }
        if manifest.kind == Kind::Resource && manifest.dependencies.contains_key(&config.gamemode) {
            return Err(Error::DependencyOnGamemode(id));
        }
        total = total.add(manifest.budget).ok_or(Error::BudgetExceeded)?;
        if !total.fits(config.budget) {
            return Err(Error::BudgetExceeded);
        }
        by_id.insert(id, manifest);
    }
    if let Some(id) = selected.iter().find(|id| !by_id.contains_key(*id)) {
        return Err(Error::MissingManifest(id.clone()));
    }
    // A finite Kahn-style pass; choose lexicographically first ready ID.
    let mut emitted = BTreeSet::new();
    let mut ordered = Vec::with_capacity(by_id.len());
    while !by_id.is_empty() {
        let ready = by_id
            .iter()
            .find(|(_, manifest)| {
                (manifest.kind == Kind::Resource || by_id.len() == 1)
                    && manifest.dependencies.keys().all(|id| emitted.contains(id))
            })
            .map(|(id, _)| id.clone())
            .ok_or(Error::DependencyCycle)?;
        let manifest = by_id.remove(&ready).expect("selected ready resource");
        emitted.insert(ready);
        ordered.push(manifest);
    }
    Ok(Plan {
        config,
        ordered,
        total_budget: total,
    })
}

#[derive(Debug)]
pub enum LoadError {
    Io(io::Error),
    Parse(Error),
}
impl From<io::Error> for LoadError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}
impl From<Error> for LoadError {
    fn from(value: Error) -> Self {
        Self::Parse(value)
    }
}

fn read_bounded(path: &Path, limit: usize) -> Result<String, LoadError> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular non-symlink metadata file",
        )
        .into());
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(Error::TooLarge.into());
    }
    String::from_utf8(bytes).map_err(|_| Error::InvalidValue("utf8").into())
}

/// Read exactly the explicitly selected metadata files in a trusted local root.
/// No directory scanning, executable paths, network access or script loading.
pub fn load_plan(config_file: &Path, resource_root: &Path) -> Result<Plan, LoadError> {
    if !fs::symlink_metadata(resource_root)?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a trusted non-symlink resource directory",
        )
        .into());
    }
    let config = parse_config(&read_bounded(config_file, MAX_CONFIG_BYTES)?)?;
    let mut manifests = Vec::new();
    for id in config.selected() {
        let path = resource_root.join(format!("{}.flare", id.as_str()));
        let manifest = parse_manifest(&read_bounded(&path, MAX_MANIFEST_BYTES)?)?;
        if manifest.id != id {
            return Err(Error::ManifestIdMismatch(id, manifest.id).into());
        }
        manifests.push(manifest);
    }
    Ok(plan(config, manifests)?)
}
