//! Platform build skill declarations (build spec §79.7).
//!
//! Every platform skill is a `SkillPackage` that declares its capabilities in
//! the closed §79.7 vocabulary. This module projects those manifest
//! declarations into typed form, validates that every declared id is canonical,
//! and groups the Android lane. It also checks the §79.7 instruction-body rule
//! that the `## Output contract` section opens with an `Emits` line naming the
//! manifest's `outputSchema` and `inputSchema`.
//!
//! [`PlatformSkillDeclaration`] is a local projection of an existing
//! `SkillPackage` manifest; it is not a new schema, capability, or authority.

use std::collections::BTreeMap;

use nirman_domain::capability::CapabilityId;
use serde::{Deserialize, Serialize};

use crate::error::SkillRegistryError;
use crate::registry::{RegisteredSkill, SkillsRegistry};

/// One skill's platform declaration, parsed from its manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformSkillDeclaration {
    /// Skill identity.
    pub skill_id: String,
    /// Declared manifest version.
    pub version: String,
    /// Unconditionally required capabilities.
    pub required_capabilities: Vec<CapabilityId>,
    /// Capabilities gated by a named subset of steps.
    pub conditional_capabilities: BTreeMap<String, Vec<CapabilityId>>,
    /// Conditions under which the orchestrator may select the skill.
    pub trigger_conditions: Vec<String>,
    /// Whether the package requests no permission. Built-in packages must be
    /// neutral (CLAUSE.SKILL.NO_PERMISSION_GRANT; BS §79.7).
    pub permission_neutral: bool,
}

impl PlatformSkillDeclaration {
    /// Whether this declaration needs any capability of the Android lane.
    #[must_use]
    pub fn touches_android(&self) -> bool {
        self.required_capabilities
            .iter()
            .chain(self.conditional_capabilities.values().flatten())
            .any(|capability| is_android_capability(*capability))
    }

    /// The declared capability ids, unconditional first.
    #[must_use]
    pub fn capability_ids(&self) -> Vec<CapabilityId> {
        let mut ids = self.required_capabilities.clone();
        for capabilities in self.conditional_capabilities.values() {
            ids.extend(capabilities.iter().copied());
        }
        ids
    }
}

/// Whether a capability belongs to the Android lane: its canonical §79.7 token
/// begins with the `ANDROID_` family prefix.
#[must_use]
pub fn is_android_capability(capability: CapabilityId) -> bool {
    capability.as_str().starts_with("ANDROID_")
}

impl SkillsRegistry {
    /// Parses every indexed skill's declared capabilities into typed form, in
    /// ascending skill-id order.
    ///
    /// # Errors
    ///
    /// Returns [`SkillRegistryError::UnknownCapability`] when a manifest names
    /// an id outside the closed BS §79.7 vocabulary.
    pub fn platform_declarations(
        &self,
    ) -> Result<Vec<PlatformSkillDeclaration>, SkillRegistryError> {
        self.skills().map(declaration_for).collect()
    }

    /// The declarations that touch at least one Android capability.
    ///
    /// # Errors
    ///
    /// Returns [`SkillRegistryError::UnknownCapability`] when a manifest names
    /// an id outside the closed BS §79.7 vocabulary.
    pub fn android_platform_declarations(
        &self,
    ) -> Result<Vec<PlatformSkillDeclaration>, SkillRegistryError> {
        Ok(self
            .platform_declarations()?
            .into_iter()
            .filter(PlatformSkillDeclaration::touches_android)
            .collect())
    }
}

impl RegisteredSkill {
    /// Checks the BS §79.7 instruction-body rule: the `## Output contract`
    /// section opens with one `Emits` line naming the manifest's
    /// `outputSchema` and the `inputSchema` it is emitted from.
    ///
    /// # Errors
    ///
    /// Returns [`SkillRegistryError::InvalidOutputContract`] when the section
    /// is missing, the first non-empty line is not an `Emits` line, or a
    /// declared schema name is absent from that line. Returns
    /// [`SkillRegistryError::Io`] when the body cannot be read.
    pub fn validate_output_contract(&self) -> Result<(), SkillRegistryError> {
        let instructions = self.read_instructions()?;
        let mut lines = instructions.as_str().lines();
        if !lines.any(|line| line.trim() == "## Output contract") {
            return Err(SkillRegistryError::InvalidOutputContract {
                skill_id: self.skill_id().to_owned(),
                detail: "the instruction body has no `## Output contract` section".to_owned(),
            });
        }
        let emits = lines
            .find(|line| !line.trim().is_empty())
            .unwrap_or_default()
            .trim();
        let Some(rest) = emits.strip_prefix("Emits") else {
            return Err(SkillRegistryError::InvalidOutputContract {
                skill_id: self.skill_id().to_owned(),
                detail: format!(
                    "the first non-empty line of `## Output contract` is not an `Emits` line: `{emits}`"
                ),
            });
        };

        let manifest = self.manifest();
        let Some(output_schema) = manifest.output_schema.as_deref() else {
            return Err(SkillRegistryError::InvalidOutputContract {
                skill_id: self.skill_id().to_owned(),
                detail: "the manifest declares no outputSchema".to_owned(),
            });
        };
        if !rest.contains(output_schema) {
            return Err(SkillRegistryError::InvalidOutputContract {
                skill_id: self.skill_id().to_owned(),
                detail: format!("the `Emits` line does not name outputSchema `{output_schema}`"),
            });
        }
        let Some(input_schema) = manifest.input_schema.as_deref() else {
            return Err(SkillRegistryError::InvalidOutputContract {
                skill_id: self.skill_id().to_owned(),
                detail: "the manifest declares no inputSchema".to_owned(),
            });
        };
        if !rest.contains(input_schema) {
            return Err(SkillRegistryError::InvalidOutputContract {
                skill_id: self.skill_id().to_owned(),
                detail: format!("the `Emits` line does not name inputSchema `{input_schema}`"),
            });
        }
        Ok(())
    }
}

/// Parses one registered skill's capability declaration.
fn declaration_for(
    skill: &RegisteredSkill,
) -> Result<PlatformSkillDeclaration, SkillRegistryError> {
    let manifest = skill.manifest();
    let mut required = Vec::with_capacity(manifest.required_capabilities.len());
    for capability in &manifest.required_capabilities {
        required.push(parse_capability(skill, capability)?);
    }
    let mut conditional = BTreeMap::new();
    for (step, capabilities) in &manifest.conditional_capabilities {
        let mut parsed = Vec::with_capacity(capabilities.len());
        for capability in capabilities {
            parsed.push(parse_capability(skill, capability)?);
        }
        conditional.insert(step.clone(), parsed);
    }
    Ok(PlatformSkillDeclaration {
        skill_id: skill.skill_id().to_owned(),
        version: manifest.version.clone(),
        required_capabilities: required,
        conditional_capabilities: conditional,
        trigger_conditions: manifest.trigger_conditions.clone(),
        permission_neutral: manifest.permission_requests.is_empty(),
    })
}

/// Parses one capability id, naming the skill in the error.
fn parse_capability(
    skill: &RegisteredSkill,
    capability: &str,
) -> Result<CapabilityId, SkillRegistryError> {
    CapabilityId::parse(capability).map_err(|_| SkillRegistryError::UnknownCapability {
        skill_id: skill.skill_id().to_owned(),
        capability: capability.to_owned(),
    })
}
