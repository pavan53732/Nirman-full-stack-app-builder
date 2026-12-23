//! The static manifest fields of a skill package (`skill.json`).
//!
//! A manifest is the on-disk projection of the `SkillPackage` fields that are
//! static for a package (build spec §79.7). The ledger-state fields of
//! `SkillPackage` are written by admission, never by the manifest.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The installation scope a skill package declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillScope {
    /// A skill shipped with Nirman under `crates/nirman-skills/skills/`.
    BuiltIn,
    /// A skill installed by the user outside a project.
    User,
    /// A skill committed inside a project workspace.
    Project,
}

impl SkillScope {
    /// The canonical lowercase token for this scope.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BuiltIn => "built_in",
            Self::User => "user",
            Self::Project => "project",
        }
    }
}

/// The parsed contents of one `skill.json` manifest.
///
/// Field names are the documented `SkillPackage` manifest fields; no manifest
/// field outside that contract is interpreted. Collections default to empty so
/// a minimal user or project manifest still parses, while `skillId`, `name`,
/// `version`, `scope`, and `sourcePath` are required.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillManifest {
    /// Stable skill identity. Never empty.
    pub skill_id: String,
    /// Human-readable skill name.
    pub name: String,
    /// What the skill does and when it applies.
    #[serde(default)]
    pub description: String,
    /// Manifest version, used for admission pinning.
    pub version: String,
    /// Installation scope of the package.
    pub scope: SkillScope,
    /// Worker roles that may consume this skill's instructions.
    #[serde(default)]
    pub compatible_worker_roles: Vec<String>,
    /// Conditions under which the orchestrator may select this skill.
    #[serde(default)]
    pub trigger_conditions: Vec<String>,
    /// Tools the instructions may call; still mediated by policy.
    #[serde(default)]
    pub required_tools: Vec<String>,
    /// Capability ids the skill needs unconditionally (build spec §79.7).
    #[serde(default)]
    pub required_capabilities: Vec<String>,
    /// Capabilities needed only for a named subset of steps, keyed by that
    /// subset (for example `emulator_steps`).
    #[serde(default)]
    pub conditional_capabilities: BTreeMap<String, Vec<String>>,
    /// Permission requests carried as admission input. A request is never a
    /// grant; built-in skills declare none.
    #[serde(default)]
    pub permission_requests: Vec<String>,
    /// Input schema name the instructions expect.
    #[serde(default)]
    pub input_schema: Option<String>,
    /// Output schema name the instructions produce.
    #[serde(default)]
    pub output_schema: Option<String>,
    /// Manifest-relative path to the instruction body, normally `SKILL.md`.
    pub source_path: String,
}
