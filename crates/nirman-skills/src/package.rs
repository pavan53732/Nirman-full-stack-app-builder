//! The durable `SkillPackage` record (build spec §23.11; `nirman-schemas.md`
//! §1.12; projected at technical architecture §19.1).
//!
//! A manifest ([`crate::SkillManifest`]) carries only the static fields of a
//! package. The ledger-state fields (`scanStatus`, `trustStatus`, `enabled`,
//! `installedAt`, `lastUsedAt`) are written by the registry and the ledger,
//! never by a manifest (BS §79.7).
//!
//! `scanStatus` and `trustStatus` are strings on the canonical record because
//! the document set fixes the field names but not a second value vocabulary.
//! The values this crate writes are the trust-assessment lifecycle tokens of
//! technical architecture §78.2 (`DISCOVERED → HASHED → SCANNED →
//! POLICY_REVIEW → ADMITTED | QUARANTINED | REVOKED | EXPIRED`): `scanStatus`
//! records the scan phase and `trustStatus` the trust outcome. Invocation
//! requires the pair (`SCANNED`, `ADMITTED`); every other pair is
//! non-invocable, including `REVOKED` (M119) and `QUARANTINED` (TA §78.3).

use serde::{Deserialize, Serialize};

use crate::manifest::{SkillManifest, SkillScope};
use crate::registry::RegisteredSkill;

/// One admitted skill: a `SKILL.md` instruction body plus its `skill.json`
/// manifest and the ledger state admission has written for it.
///
/// The nineteen fields are exactly the `SkillPackage` field block of
/// `nirman-schemas.md` §1.12. A package is not a capability and not a worker
/// role; it is a reusable instruction package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillPackage {
    /// Stable skill identity.
    pub skill_id: String,
    /// Human-readable skill name.
    pub name: String,
    /// What the skill does and when it applies.
    pub description: String,
    /// Package version, pinned by admission and invocation.
    pub version: String,
    /// Installation scope.
    pub scope: SkillScope,
    /// Worker roles that may consume the instructions.
    pub compatible_worker_roles: Vec<String>,
    /// Conditions under which the orchestrator may select the skill.
    pub trigger_conditions: Vec<String>,
    /// Tools the instructions may call; still mediated by policy.
    pub required_tools: Vec<String>,
    /// Capability ids needed unconditionally (BS §79.7 vocabulary).
    pub required_capabilities: Vec<String>,
    /// Capabilities needed only for a named subset of steps.
    pub conditional_capabilities: std::collections::BTreeMap<String, Vec<String>>,
    /// Permission requests carried as admission input. A request is never a
    /// grant.
    pub permission_requests: Vec<String>,
    /// Input schema name the instructions expect.
    pub input_schema: Option<String>,
    /// Output schema name the instructions produce.
    pub output_schema: Option<String>,
    /// Manifest-relative path to the instruction body.
    pub source_path: String,
    /// Scan phase of the trust assessment (TA §78.2 token).
    pub scan_status: String,
    /// Trust outcome of the assessment (TA §78.2 token).
    pub trust_status: String,
    /// Whether the package may be selected at all.
    pub enabled: bool,
    /// When this version was first recorded.
    pub installed_at: String,
    /// When this version was last admitted into an invocation.
    pub last_used_at: Option<String>,
}

impl SkillPackage {
    /// The scan phase meaning the scan completed (`SCANNED`, TA §78.2).
    pub const SCAN_COMPLETED: &'static str = "SCANNED";
    /// The pre-scan phase a newly discovered package starts in.
    pub const SCAN_DISCOVERED: &'static str = "DISCOVERED";
    /// The trust outcome that permits invocation (`ADMITTED`, TA §78.2).
    pub const TRUST_ADMITTED: &'static str = "ADMITTED";
    /// The trust outcome that forbids invocation (`QUARANTINED`, TA §78.2).
    pub const TRUST_QUARANTINED: &'static str = "QUARANTINED";
    /// The trust outcome M119 names explicitly (`REVOKED`, TA §78.2).
    pub const TRUST_REVOKED: &'static str = "REVOKED";

    /// Projects a discovered package into its ledger record.
    ///
    /// Built-in packages ship with the product and start `SCANNED`/`ADMITTED`,
    /// which is what makes the shipped platform skills selectable on a clean
    /// install. User and project packages start `DISCOVERED`/`QUARANTINED`:
    /// they are scanned and assessed before activation (TA §78.2), so they are
    /// non-invocable until a completed assessment writes their state.
    #[must_use]
    pub fn from_registered(skill: &RegisteredSkill, at: impl Into<String>) -> Self {
        let manifest = skill.manifest();
        let (scan_status, trust_status) = if manifest.scope == SkillScope::BuiltIn {
            (Self::SCAN_COMPLETED, Self::TRUST_ADMITTED)
        } else {
            (Self::SCAN_DISCOVERED, Self::TRUST_QUARANTINED)
        };
        Self::from_manifest(manifest, scan_status, trust_status, true, at)
    }

    /// Projects a manifest into a package with explicit ledger state.
    #[must_use]
    pub fn from_manifest(
        manifest: &SkillManifest,
        scan_status: impl Into<String>,
        trust_status: impl Into<String>,
        enabled: bool,
        at: impl Into<String>,
    ) -> Self {
        Self {
            skill_id: manifest.skill_id.clone(),
            name: manifest.name.clone(),
            description: manifest.description.clone(),
            version: manifest.version.clone(),
            scope: manifest.scope,
            compatible_worker_roles: manifest.compatible_worker_roles.clone(),
            trigger_conditions: manifest.trigger_conditions.clone(),
            required_tools: manifest.required_tools.clone(),
            required_capabilities: manifest.required_capabilities.clone(),
            conditional_capabilities: manifest.conditional_capabilities.clone(),
            permission_requests: manifest.permission_requests.clone(),
            input_schema: manifest.input_schema.clone(),
            output_schema: manifest.output_schema.clone(),
            source_path: manifest.source_path.clone(),
            scan_status: scan_status.into(),
            trust_status: trust_status.into(),
            enabled,
            installed_at: at.into(),
            last_used_at: None,
        }
    }

    /// Whether the scan phase is the completed scan M119 requires.
    #[must_use]
    pub fn is_scan_completed(&self) -> bool {
        self.scan_status == Self::SCAN_COMPLETED
    }

    /// Whether the trust outcome permits invocation.
    ///
    /// `ADMITTED` is the only permitting outcome; `REVOKED` (M119) and
    /// `QUARANTINED`/`EXPIRED` (TA §78.3) are all refused.
    #[must_use]
    pub fn is_trusted(&self) -> bool {
        self.trust_status == Self::TRUST_ADMITTED
    }

    /// Whether scan, trust, and enablement together permit selection.
    #[must_use]
    pub fn is_invocable(&self) -> bool {
        self.enabled && self.is_scan_completed() && self.is_trusted()
    }

    /// Records one use of this version.
    pub fn mark_used(&mut self, at: impl Into<String>) {
        self.last_used_at = Some(at.into());
    }

    /// Takes the package out of selection without deleting its record.
    pub fn disable(&mut self) {
        self.enabled = false;
    }

    /// Returns a disabled package to selection.
    pub fn enable(&mut self) {
        self.enabled = true;
    }
}
