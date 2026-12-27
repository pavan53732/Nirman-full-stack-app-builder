//! `nirman-skills` — the skill registry for the built-in skill packages under
//! `skills/` (build spec §23.11, §79.7; TA §19.1) plus the crate boundary for
//! `SkillPackage`, `SkillAdmission`, and `SkillInvocationRecord` persistence.
//!
//! # Registry
//!
//! [`SkillsRegistry::discover`] walks a skills root and indexes every
//! `skill.json` manifest it finds below it. The documented layout is
//! `<root>/<category>/<skill>/skill.json` next to the skill's `SKILL.md`
//! instruction body, but discovery is tolerant of arbitrary depth below the
//! root: any directory that contains a `skill.json` file is a skill package,
//! and its category is the first path segment below the root.
//!
//! The registry is deterministic: skills are indexed by id and by category in
//! lexicographic order, independent of filesystem enumeration order.
//!
//! # Ledger and selection
//!
//! [`SkillLedger`] persists the registry index, every package version, the
//! active version per skill, and every admission and invocation record as one
//! deterministic JSON document. A rescan rebuilds the index from disk while
//! preserving the ledger state it already holds, so a rollback, a disable, or a
//! recorded use survives restart.
//!
//! [`SkillSelector::select`] decides [`SkillAdmission`] against the current
//! `EnvironmentCapabilityRecord`: a required capability that is not classified
//! `AVAILABLE` or `REPAIRABLE` blocks admission, and an unclassified capability
//! is treated as `UNAVAILABLE`, never inferred available. A package that is not
//! scanned, not trusted, disabled, or whose permission requests are not
//! satisfied is never admitted.
//!
//! [`SkillInvocationRecord`] pins the admitted version, links mediated tool
//! calls and evidence, and records `invalidatedBy` when the environment
//! fingerprint, skill version, or project revision it was bound to changes.
//!
//! # Instructions are untrusted data
//!
//! A `SKILL.md` body is instruction text authored outside the compiled
//! program. The registry never executes it. [`RegisteredSkill::read_instructions`]
//! returns it wrapped in [`UntrustedInstructions`] so a caller cannot mistake
//! it for trusted configuration: it is data for a worker's model context, and
//! it can never grant a permission, change policy, or become an authority
//! (AGENTS.md §5). Loading a skill adds instructions and schemas only; every
//! tool call it suggests still passes through the policy engine.
//!
//! # Manifest fields
//!
//! [`SkillManifest`] mirrors the static `SkillPackage` manifest fields of
//! build spec §79.7: `skillId`, `name`, `description`, `version`, `scope`,
//! `compatibleWorkerRoles`, `triggerConditions`, `requiredTools`,
//! `requiredCapabilities`, `conditionalCapabilities`, `permissionRequests`,
//! `inputSchema`, `outputSchema`, and `sourcePath`. Ledger state
//! (`scanStatus`, `trustStatus`, `enabled`, `installedAt`, `lastUsedAt`) is
//! written by the registry's admission path, never by a manifest.
//!
//! # Platform declarations
//!
//! [`SkillsRegistry::platform_declarations`] parses each manifest's capability
//! declaration in the closed BS §79.7 vocabulary, and
//! [`SkillsRegistry::android_platform_declarations`] groups the Android lane.
//! [`RegisteredSkill::validate_output_contract`] checks the §79.7 rule that the
//! `## Output contract` section opens with an `Emits` line naming the
//! manifest's schema names.

#![forbid(unsafe_code)]

mod admission;
mod error;
mod invocation;
mod ledger;
mod manifest;
mod package;
mod platform;
mod registry;

pub use admission::{
    AdmissionDecision, AgentTrustAssessment, AgentTrustGate, CapabilityId, CapabilityState,
    ConditionalCapabilityBlock, EnvironmentCapabilityRecord, FindingSeverity, PolicyOutcome,
    RevocationState, ScanProfile, SecretAccessClaim, SecretClaimKind, SkillAdmission,
    SkillSelectionRequest, SkillSelector, TrustAdmission, TrustAdmissionRequest, TrustDocument,
    TrustFinding, TrustFindingKind, TrustOrigin, TrustProvenance, TrustRefusal, TrustScanSubject,
    TrustScanner, TrustState, TrustSubjectType,
};
pub use error::SkillRegistryError;
pub use invocation::{
    InvocationOutcome, SkillInvocationError, SkillInvocationRecord, SkillToolCall,
};
pub use ledger::{
    InstallOutcome, LEDGER_SCHEMA_VERSION, RescanReport, SkillIndexEntry, SkillLedger,
    SkillLedgerError, SkillVersions, compare_versions,
};
pub use manifest::{SkillManifest, SkillScope};
pub use package::SkillPackage;
pub use platform::{PlatformSkillDeclaration, is_android_capability};
pub use registry::{RegisteredSkill, SkillsRegistry, UntrustedInstructions};

/// Directory, relative to this crate, that holds the built-in skill manifests.
pub const MANIFEST_ROOT: &str = "skills";
