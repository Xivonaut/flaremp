//! Original compiled-in example programs. Metadata selects IDs, never executable paths.
use crate::fixture::{FixtureProgram, Instruction, RuntimeError};
use crate::{Kind, PackageVersion, Plan, ResourceId};

pub const BUILTIN_VERSION: PackageVersion = PackageVersion::new(1, 0, 0);

/// Resolve only the exact configured set from the original example catalogue.
pub fn programs(plan: &Plan) -> Result<Vec<(ResourceId, FixtureProgram)>, RuntimeError> {
    plan.ordered()
        .iter()
        .map(|manifest| {
            let program = match (manifest.id().as_str(), manifest.kind()) {
                ("fixture-world", Kind::Resource) => {
                    FixtureProgram::new(1, &[], &[Instruction::ReadEntityCount { slot: 0 }], &[])
                }
                ("fixture-ui", Kind::Resource) => FixtureProgram::new(
                    2,
                    &[],
                    &[
                        Instruction::Add { slot: 0, value: 1 },
                        Instruction::PublishUi { slot: 0 },
                    ],
                    &[],
                ),
                ("synthetic-demo", Kind::Gamemode) => FixtureProgram::new(
                    2,
                    &[],
                    &[
                        Instruction::ReadEntityCount { slot: 0 },
                        Instruction::EmitEvent { slot: 0 },
                    ],
                    &[],
                ),
                _ => return Err(RuntimeError::MissingProgram(manifest.id().clone())),
            }?;
            if manifest.version() != BUILTIN_VERSION {
                return Err(RuntimeError::UnsupportedPackageVersion(
                    manifest.id().clone(),
                    manifest.version(),
                ));
            }
            Ok((manifest.id().clone(), program))
        })
        .collect()
}
