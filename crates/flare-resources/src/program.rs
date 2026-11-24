//! Bounded data-only authoring format for original local fixed-operation fixtures.
//! No executable modules, callbacks, dynamic imports or arbitrary scripts.
use crate::fixture::{
    FixtureProgram, Instruction, RuntimeError, MAX_PHASE_OPERATIONS, REGISTER_COUNT,
};
use crate::{
    fields, number, read_bounded, take, LoadError, PackageVersion, Plan, ResourceId, SDK_VERSION,
};
use std::fs;
use std::path::Path;

pub const PROGRAM_FORMAT: u32 = 1;
pub const MAX_PROGRAM_BYTES: usize = 8192;

#[derive(Debug)]
pub enum Error {
    Metadata(crate::Error),
    Load(LoadError),
    Runtime(RuntimeError),
    InvalidRoot,
    UnsupportedFormat,
    InvalidInstruction,
    TooManyOperations,
    IdentityMismatch {
        expected: ResourceId,
        actual: ResourceId,
    },
    VersionMismatch {
        resource: ResourceId,
        expected: PackageVersion,
        actual: PackageVersion,
    },
}
impl From<crate::Error> for Error {
    fn from(value: crate::Error) -> Self {
        Self::Metadata(value)
    }
}
impl From<LoadError> for Error {
    fn from(value: LoadError) -> Self {
        Self::Load(value)
    }
}
impl From<RuntimeError> for Error {
    fn from(value: RuntimeError) -> Self {
        Self::Runtime(value)
    }
}

#[derive(Debug)]
pub struct Record {
    id: ResourceId,
    version: PackageVersion,
    program: FixtureProgram,
}
impl Record {
    pub fn id(&self) -> &ResourceId {
        &self.id
    }
    pub fn version(&self) -> PackageVersion {
        self.version
    }
    pub fn into_program(self) -> FixtureProgram {
        self.program
    }
}

fn slot(text: &str) -> Result<u8, Error> {
    let slot = text.parse::<u8>().map_err(|_| Error::InvalidInstruction)?;
    if usize::from(slot) >= REGISTER_COUNT || slot.to_string() != text {
        return Err(Error::InvalidInstruction);
    }
    Ok(slot)
}
fn value(text: &str) -> Result<i64, Error> {
    let value = text.parse::<i64>().map_err(|_| Error::InvalidInstruction)?;
    if value.to_string() != text {
        return Err(Error::InvalidInstruction);
    }
    Ok(value)
}
fn instructions(text: &str) -> Result<Vec<Instruction>, Error> {
    let mut operations = Vec::new();
    if text.is_empty() {
        return Ok(operations);
    }
    for item in text.split(',') {
        if operations.len() == MAX_PHASE_OPERATIONS {
            return Err(Error::TooManyOperations);
        }
        let mut parts = item.split(':');
        let op = parts.next().ok_or(Error::InvalidInstruction)?;
        let slot = slot(parts.next().ok_or(Error::InvalidInstruction)?)?;
        let instruction = match op {
            "set" => Instruction::Set {
                slot,
                value: value(parts.next().ok_or(Error::InvalidInstruction)?)?,
            },
            "add" => Instruction::Add {
                slot,
                value: value(parts.next().ok_or(Error::InvalidInstruction)?)?,
            },
            "read-count" => Instruction::ReadEntityCount { slot },
            "emit" => Instruction::EmitEvent { slot },
            "ui" => Instruction::PublishUi { slot },
            _ => return Err(Error::InvalidInstruction),
        };
        if parts.next().is_some() {
            return Err(Error::InvalidInstruction);
        }
        operations.push(instruction);
    }
    Ok(operations)
}

pub fn parse(text: &str) -> Result<Record, Error> {
    let mut fields = fields(text, MAX_PROGRAM_BYTES)?;
    if number(&mut fields, "format")? != PROGRAM_FORMAT {
        return Err(Error::UnsupportedFormat);
    }
    if number(&mut fields, "sdk")? != SDK_VERSION {
        return Err(crate::Error::UnsupportedSdk.into());
    }
    let id = ResourceId::parse(&take(&mut fields, "id")?)?;
    let version = PackageVersion::parse(&take(&mut fields, "version")?)?;
    let fuel = number(&mut fields, "fuel")? as usize;
    let start = instructions(&take(&mut fields, "start")?)?;
    let tick = instructions(&take(&mut fields, "tick")?)?;
    let stop = instructions(&take(&mut fields, "stop")?)?;
    if let Some((key, _)) = fields.pop_first() {
        return Err(crate::Error::UnknownKey(key).into());
    }
    let program = FixtureProgram::new(fuel, &start, &tick, &stop)?;
    Ok(Record {
        id,
        version,
        program,
    })
}

/// Reads the exact selected set in plan order from a trusted operator directory.
/// The caller still must construct a Supervisor to enforce capabilities/budgets.
pub fn load(plan: &Plan, root: &Path) -> Result<Vec<(ResourceId, FixtureProgram)>, Error> {
    if !fs::symlink_metadata(root).map_err(LoadError::Io)?.is_dir() {
        return Err(Error::InvalidRoot);
    }
    plan.ordered()
        .iter()
        .map(|manifest| {
            let path = root.join(format!("{}.flp", manifest.id().as_str()));
            let record = parse(&read_bounded(&path, MAX_PROGRAM_BYTES)?)?;
            if &record.id != manifest.id() {
                return Err(Error::IdentityMismatch {
                    expected: manifest.id().clone(),
                    actual: record.id,
                });
            }
            if record.version != manifest.version() {
                return Err(Error::VersionMismatch {
                    resource: record.id,
                    expected: manifest.version(),
                    actual: record.version,
                });
            }
            Ok((record.id, record.program))
        })
        .collect()
}
