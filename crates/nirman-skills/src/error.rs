//! Typed failures raised while discovering and loading skill packages.

use std::fmt;
use std::path::PathBuf;

/// A skill registry failure. Every variant names the offending path so a
/// caller can report a precise, actionable defect.
#[derive(Debug)]
pub enum SkillRegistryError {
    /// A filesystem read or directory walk failed.
    Io {
        /// Path that failed.
        path: PathBuf,
        /// Underlying operating-system error.
        source: std::io::Error,
    },
    /// A `skill.json` file is not valid UTF-8 JSON of the manifest shape.
    MalformedManifest {
        /// Manifest that failed to parse.
        path: PathBuf,
        /// Underlying JSON error.
        source: serde_json::Error,
    },
    /// A manifest declares an empty or whitespace-only `skillId`.
    EmptySkillId {
        /// Manifest with the empty id.
        path: PathBuf,
    },
    /// Two manifests claim the same skill id.
    DuplicateSkillId {
        /// The contested id.
        skill_id: String,
        /// First manifest, in deterministic traversal order.
        first: PathBuf,
        /// Second manifest claiming the same id.
        second: PathBuf,
    },
    /// A manifest is not below a category directory of the skills root.
    ManifestNotInCategory {
        /// Manifest path.
        path: PathBuf,
    },
    /// `sourcePath` is empty or otherwise not a usable relative path.
    InvalidInstructionsPath {
        /// Manifest that declared it.
        manifest_path: PathBuf,
        /// Declared `sourcePath`.
        source_path: String,
    },
    /// `sourcePath` does not resolve to an existing file.
    MissingInstructions {
        /// Manifest that declared it.
        manifest_path: PathBuf,
        /// Declared `sourcePath`.
        source_path: String,
    },
    /// `sourcePath` resolves outside the skills root.
    InstructionsPathEscape {
        /// Manifest that declared it.
        manifest_path: PathBuf,
        /// Declared `sourcePath`.
        source_path: String,
    },
    /// A directory reached during discovery resolves outside the skills root.
    DirectoryPathEscape {
        /// Escaping directory.
        path: PathBuf,
        /// Skills root it must stay inside.
        root: PathBuf,
    },
    /// A manifest names a capability id outside the closed BS §79.7
    /// vocabulary.
    UnknownCapability {
        /// Skill that declared it.
        skill_id: String,
        /// The rejected id.
        capability: String,
    },
    /// An instruction body's `## Output contract` section disagrees with its
    /// manifest's declared schema names (BS §79.7).
    InvalidOutputContract {
        /// Skill whose body failed.
        skill_id: String,
        /// What is wrong, in one line.
        detail: String,
    },
}

impl fmt::Display for SkillRegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => {
                write!(f, "cannot read {}: {source}", path.display())
            }
            Self::MalformedManifest { path, source } => {
                write!(f, "malformed skill manifest {}: {source}", path.display())
            }
            Self::EmptySkillId { path } => {
                write!(
                    f,
                    "skill manifest {} declares an empty skillId",
                    path.display()
                )
            }
            Self::DuplicateSkillId {
                skill_id,
                first,
                second,
            } => write!(
                f,
                "duplicate skill id `{skill_id}` claimed by {} and {}",
                first.display(),
                second.display()
            ),
            Self::ManifestNotInCategory { path } => write!(
                f,
                "skill manifest {} is not inside a category directory",
                path.display()
            ),
            Self::InvalidInstructionsPath {
                manifest_path,
                source_path,
            } => write!(
                f,
                "skill manifest {} declares an invalid instructions path `{source_path}`",
                manifest_path.display()
            ),
            Self::MissingInstructions {
                manifest_path,
                source_path,
            } => write!(
                f,
                "skill manifest {} names instructions `{source_path}` that does not exist",
                manifest_path.display()
            ),
            Self::InstructionsPathEscape {
                manifest_path,
                source_path,
            } => write!(
                f,
                "skill manifest {} names instructions `{source_path}` that escapes the skills root",
                manifest_path.display()
            ),
            Self::DirectoryPathEscape { path, root } => write!(
                f,
                "directory {} escapes the skills root {}",
                path.display(),
                root.display()
            ),
            Self::UnknownCapability {
                skill_id,
                capability,
            } => write!(
                f,
                "skill `{skill_id}` declares capability `{capability}`, which is not in the closed BS §79.7 vocabulary"
            ),
            Self::InvalidOutputContract { skill_id, detail } => write!(
                f,
                "skill `{skill_id}` has an invalid output contract: {detail}"
            ),
        }
    }
}

impl std::error::Error for SkillRegistryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::MalformedManifest { source, .. } => Some(source),
            _ => None,
        }
    }
}
