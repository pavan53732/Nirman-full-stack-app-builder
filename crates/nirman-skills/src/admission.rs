//! Fail-closed skill selection: `SkillAdmission` (technical architecture
//! §19.1; `nirman-schemas.md` §2.15).
//!
//! Selection resolves a skill id against the registry and the current
//! `EnvironmentCapabilityRecord` (BS §79.2) before any instruction body loads
//! or any tool call runs. A capability the record does not classify is treated
//! as `UNAVAILABLE`, never as available: absence of an observation is not an
//! observation of availability (BS §79.4, §79.5). The selector is a pure
//! function; the control plane owns when it runs and `SkillAdmission` is
//! persisted by [`crate::SkillLedger`].

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::ledger::SkillLedger;
use crate::package::SkillPackage;
use crate::registry::SkillsRegistry;

pub use nirman_domain::capability::CapabilityId;
pub use nirman_domain::environment::{CapabilityState, EnvironmentCapabilityRecord};
pub use nirman_policy::PolicyOutcome;

/// The four outcomes of M119 / `SkillAdmission.decision`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AdmissionDecision {
    /// Every gate passed; the instruction body may load.
    Admitted,
    /// A gate failed for a known package (capability, permission, or state).
    Blocked,
    /// No package with the requested id is registered.
    NotFound,
    /// The package cannot be invoked at all (scan, trust, or enablement).
    NotInvocable,
}

impl AdmissionDecision {
    /// The wire token of the schema.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Admitted => "ADMITTED",
            Self::Blocked => "BLOCKED",
            Self::NotFound => "NOT_FOUND",
            Self::NotInvocable => "NOT_INVOCABLE",
        }
    }
}

/// One admission decision, with exactly the fields of `SkillAdmission`
/// (`nirman-schemas.md` §2.15).
///
/// `capabilityResolution` holds one entry per id in `requiredCapabilities`,
/// using the four-state classification of BS §79.4. An id the record did not
/// classify is recorded as `UNAVAILABLE`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillAdmission {
    /// Unique admission identity.
    pub admission_id: String,
    /// Skill the admission is about.
    pub skill_id: String,
    /// Pinned package version. Empty for `NOT_FOUND`.
    pub skill_version: String,
    /// Session the admission belongs to.
    pub session_id: String,
    /// Task the admission belongs to.
    pub task_id: String,
    /// Environment fingerprint the decision was made against.
    pub environment_fingerprint: String,
    /// `EnvironmentCapabilityRecord.environment_id` the decision read.
    pub environment_capability_record_id: String,
    /// Capabilities the package requires unconditionally.
    pub required_capabilities: Vec<String>,
    /// Per required capability, its observed classification.
    pub capability_resolution: BTreeMap<String, CapabilityState>,
    /// The outcome.
    pub decision: AdmissionDecision,
    /// Why the outcome was reached, naming every blocking fact.
    pub decision_reason: String,
    /// Scan phase of the package at decision time.
    pub scan_status: String,
    /// Trust outcome of the package at decision time.
    pub trust_status: String,
    /// The policy decision that admitted the skill's permission scope, when
    /// one was required.
    pub policy_decision_id: String,
    /// When the decision was made.
    pub decided_at: String,
}

impl SkillAdmission {
    /// Whether the instruction body may load.
    #[must_use]
    pub fn is_admitted(&self) -> bool {
        self.decision == AdmissionDecision::Admitted
    }
}

/// Every input a selection needs besides the registry and environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillSelectionRequest {
    admission_id: String,
    skill_id: String,
    session_id: String,
    task_id: String,
    decided_at: String,
    policy_decision_id: String,
    policy_outcome: Option<PolicyOutcome>,
    granted_permissions: BTreeSet<String>,
    requested_conditional_steps: BTreeSet<String>,
}

impl SkillSelectionRequest {
    /// Build a request. Admission identity and the two scopes are required;
    /// policy and permission facts are added with the builders below.
    #[must_use]
    pub fn new(
        admission_id: impl Into<String>,
        skill_id: impl Into<String>,
        session_id: impl Into<String>,
        task_id: impl Into<String>,
        decided_at: impl Into<String>,
    ) -> Self {
        Self {
            admission_id: admission_id.into(),
            skill_id: skill_id.into(),
            session_id: session_id.into(),
            task_id: task_id.into(),
            decided_at: decided_at.into(),
            policy_decision_id: String::new(),
            policy_outcome: None,
            granted_permissions: BTreeSet::new(),
            requested_conditional_steps: BTreeSet::new(),
        }
    }

    /// Attach the policy decision for the skill's requested permission scope.
    #[must_use]
    pub fn with_policy(
        mut self,
        policy_decision_id: impl Into<String>,
        outcome: PolicyOutcome,
    ) -> Self {
        self.policy_decision_id = policy_decision_id.into();
        self.policy_outcome = Some(outcome);
        self
    }

    /// Record the permissions the policy authority has already granted.
    /// Nothing here grants a permission; it only reports existing grants.
    #[must_use]
    pub fn with_granted_permissions<I, S>(mut self, permissions: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.granted_permissions = permissions.into_iter().map(Into::into).collect();
        self
    }

    /// Name the conditional step subsets the task intends to execute, so
    /// [`SkillSelector::conditional_blockers`] can evaluate them.
    #[must_use]
    pub fn with_conditional_steps<I, S>(mut self, steps: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.requested_conditional_steps = steps.into_iter().map(Into::into).collect();
        self
    }

    /// The admission identity.
    #[must_use]
    pub fn admission_id(&self) -> &str {
        &self.admission_id
    }

    /// The requested skill id.
    #[must_use]
    pub fn skill_id(&self) -> &str {
        &self.skill_id
    }

    /// The session scope.
    #[must_use]
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// The task scope.
    #[must_use]
    pub fn task_id(&self) -> &str {
        &self.task_id
    }

    /// The decision timestamp.
    #[must_use]
    pub fn decided_at(&self) -> &str {
        &self.decided_at
    }

    /// The attached policy decision id, empty when none was attached.
    #[must_use]
    pub fn policy_decision_id(&self) -> &str {
        &self.policy_decision_id
    }

    /// The attached policy outcome.
    #[must_use]
    pub fn policy_outcome(&self) -> Option<PolicyOutcome> {
        self.policy_outcome
    }

    /// Permissions the policy authority already granted.
    #[must_use]
    pub fn granted_permissions(&self) -> &BTreeSet<String> {
        &self.granted_permissions
    }

    /// Conditional step subsets the task intends to execute.
    #[must_use]
    pub fn requested_conditional_steps(&self) -> &BTreeSet<String> {
        &self.requested_conditional_steps
    }
}

/// The pure selection function of M119.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkillSelector;

impl SkillSelector {
    /// Resolves `request.skill_id` and decides `ADMITTED`, `BLOCKED`,
    /// `NOT_FOUND`, or `NOT_INVOCABLE`.
    ///
    /// The package state is read from the ledger's active version; when the
    /// ledger has none, the discovered manifest is projected with fail-closed
    /// defaults. The decision never mutates the ledger.
    #[must_use]
    pub fn select(
        registry: &SkillsRegistry,
        ledger: &SkillLedger,
        environment: &EnvironmentCapabilityRecord,
        request: &SkillSelectionRequest,
    ) -> SkillAdmission {
        let Some(skill) = registry.get(request.skill_id()) else {
            return not_found(environment, request);
        };

        let package = ledger
            .active_package(request.skill_id())
            .cloned()
            .unwrap_or_else(|| SkillPackage::from_registered(skill, request.decided_at()));

        select_package(&package, environment, request)
    }

    /// Evaluates the conditional capabilities of the requested step subsets.
    ///
    /// BS §79.7: a capability needed only for a named subset of steps gates
    /// that subset, not the whole skill. An empty result means every requested
    /// subset may execute; each returned entry names a step, the capability
    /// that is not `AVAILABLE` or `REPAIRABLE`, and its classification. A step
    /// the manifest does not declare is ignored; the requested vocabulary is
    /// the manifest's.
    #[must_use]
    pub fn conditional_blockers(
        package: &SkillPackage,
        environment: &EnvironmentCapabilityRecord,
        requested_steps: &BTreeSet<String>,
    ) -> Vec<ConditionalCapabilityBlock> {
        let mut blockers = Vec::new();
        for step in requested_steps {
            let Some(capabilities) = package.conditional_capabilities.get(step) else {
                continue;
            };
            for capability in capabilities {
                let state = classify(capability, environment);
                if !state.admits_work() {
                    blockers.push(ConditionalCapabilityBlock {
                        step: step.clone(),
                        capability: capability.clone(),
                        state,
                    });
                }
            }
        }
        blockers.sort();
        blockers
    }
}

/// One conditional capability that stops a step subset from executing.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ConditionalCapabilityBlock {
    /// The conditional step subset (a key of `conditionalCapabilities`).
    pub step: String,
    /// The capability that is not usable.
    pub capability: String,
    /// Its observed classification (`UNAVAILABLE` when unclassified).
    pub state: CapabilityState,
}

/// Classifies one capability id against the record, fail-closed.
///
/// An id outside the closed BS §79.7 vocabulary, or one the record does not
/// carry, is `UNAVAILABLE`. The record cannot make an unknown id available.
fn classify(capability: &str, environment: &EnvironmentCapabilityRecord) -> CapabilityState {
    if CapabilityId::parse(capability).is_err() {
        return CapabilityState::Unavailable;
    }
    environment
        .capability(capability)
        .unwrap_or(CapabilityState::Unavailable)
}

/// Builds the `NOT_FOUND` admission for an unregistered id.
fn not_found(
    environment: &EnvironmentCapabilityRecord,
    request: &SkillSelectionRequest,
) -> SkillAdmission {
    SkillAdmission {
        admission_id: request.admission_id().to_owned(),
        skill_id: request.skill_id().to_owned(),
        skill_version: String::new(),
        session_id: request.session_id().to_owned(),
        task_id: request.task_id().to_owned(),
        environment_fingerprint: environment.environment_fingerprint.clone(),
        environment_capability_record_id: environment.environment_id.clone(),
        required_capabilities: Vec::new(),
        capability_resolution: BTreeMap::new(),
        decision: AdmissionDecision::NotFound,
        decision_reason: format!(
            "skill `{}` is not present in the registry",
            request.skill_id()
        ),
        scan_status: String::new(),
        trust_status: String::new(),
        policy_decision_id: request.policy_decision_id().to_owned(),
        decided_at: request.decided_at().to_owned(),
    }
}

/// Decides one registered package.
fn select_package(
    package: &SkillPackage,
    environment: &EnvironmentCapabilityRecord,
    request: &SkillSelectionRequest,
) -> SkillAdmission {
    let mut capability_resolution = BTreeMap::new();
    let mut blocking_capabilities = Vec::new();
    for capability in &package.required_capabilities {
        let state = classify(capability, environment);
        capability_resolution.insert(capability.clone(), state);
        if !state.admits_work() {
            let observed = if environment.capability(capability).is_some() {
                state.as_str()
            } else {
                "UNCLASSIFIED"
            };
            blocking_capabilities.push(format!("{capability}={observed}"));
        }
    }

    let (decision, decision_reason) = if !package.is_scan_completed() || !package.is_trusted() {
        (
            AdmissionDecision::NotInvocable,
            format!(
                "package `{}` {} is not invocable: scanStatus={}, trustStatus={} (a completed scan and ADMITTED trust are required)",
                package.skill_id, package.version, package.scan_status, package.trust_status
            ),
        )
    } else if !package.enabled {
        (
            AdmissionDecision::NotInvocable,
            format!(
                "package `{}` {} is disabled",
                package.skill_id, package.version
            ),
        )
    } else if let Some(permission_reason) = permission_block(package, request) {
        (AdmissionDecision::Blocked, permission_reason)
    } else if !blocking_capabilities.is_empty() {
        (
            AdmissionDecision::Blocked,
            format!(
                "required capabilities are not AVAILABLE or REPAIRABLE: {}",
                blocking_capabilities.join(", ")
            ),
        )
    } else if package.required_capabilities.is_empty() {
        (
            AdmissionDecision::Admitted,
            "no capabilities are required; scan, trust, enablement, and permissions passed"
                .to_owned(),
        )
    } else {
        (
            AdmissionDecision::Admitted,
            "every required capability is AVAILABLE or REPAIRABLE; scan, trust, enablement, and permissions passed".to_owned(),
        )
    };

    SkillAdmission {
        admission_id: request.admission_id().to_owned(),
        skill_id: package.skill_id.clone(),
        skill_version: package.version.clone(),
        session_id: request.session_id().to_owned(),
        task_id: request.task_id().to_owned(),
        environment_fingerprint: environment.environment_fingerprint.clone(),
        environment_capability_record_id: environment.environment_id.clone(),
        required_capabilities: package.required_capabilities.clone(),
        capability_resolution,
        decision,
        decision_reason,
        scan_status: package.scan_status.clone(),
        trust_status: package.trust_status.clone(),
        policy_decision_id: request.policy_decision_id().to_owned(),
        decided_at: request.decided_at().to_owned(),
    }
}

/// Checks the package's permission requests against existing policy facts.
///
/// A permission request is never a grant (CLAUSE.SKILL.NO_PERMISSION_GRANT).
/// When a package requests permissions, admission requires an `ALLOW` policy
/// outcome and an existing grant for every requested permission; an `ASK`
/// outcome waits for the user, a `DENY` is refused, and a missing decision is
/// not validation. Packages that request nothing pass vacuously.
fn permission_block(package: &SkillPackage, request: &SkillSelectionRequest) -> Option<String> {
    if package.permission_requests.is_empty() {
        return None;
    }

    let mut problems = Vec::new();
    match request.policy_outcome() {
        Some(PolicyOutcome::Allow) => {}
        Some(PolicyOutcome::Ask) => {
            problems.push("the policy outcome is ASK, so a user decision is pending".to_owned());
        }
        Some(PolicyOutcome::Deny) => problems.push("the policy outcome is DENY".to_owned()),
        None => problems.push("no policy decision was supplied".to_owned()),
    }

    let ungranted = package
        .permission_requests
        .iter()
        .filter(|permission| !request.granted_permissions().contains(*permission))
        .cloned()
        .collect::<Vec<_>>();
    if !ungranted.is_empty() {
        problems.push(format!(
            "requested permissions are not granted: {}",
            ungranted.join(", ")
        ));
    }

    if problems.is_empty() {
        None
    } else {
        Some(format!(
            "permission requests are not satisfied ({}); loading a skill never grants permissions",
            problems.join("; ")
        ))
    }
}
// ---------------------------------------------------------------------------
// Agent trust boundary (build spec §73; technical architecture §78)
// ---------------------------------------------------------------------------

/// The subject kinds an [`AgentTrustAssessment`] can be produced for (BS §73:
/// skills, MCP-compatible tools, plugins, provider-returned tool descriptions,
/// workflow packages, and instruction files encountered inside an extension
/// boundary).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TrustSubjectType {
    /// A skill package: `skill.json` plus its instruction body.
    Skill,
    /// An MCP-compatible tool declaration.
    McpTool,
    /// A plugin folder and its instruction files.
    Plugin,
    /// A bare instruction file that is not part of another package.
    InstructionFile,
    /// A workflow package.
    WorkflowPackage,
    /// A tool description returned by a provider.
    ProviderToolDescription,
}

impl TrustSubjectType {
    /// The schema token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Skill => "SKILL",
            Self::McpTool => "MCP_TOOL",
            Self::Plugin => "PLUGIN",
            Self::InstructionFile => "INSTRUCTION_FILE",
            Self::WorkflowPackage => "WORKFLOW_PACKAGE",
            Self::ProviderToolDescription => "PROVIDER_TOOL_DESCRIPTION",
        }
    }
}

/// The trust-assessment lifecycle of TA §78.2:
/// `DISCOVERED → HASHED → SCANNED → POLICY_REVIEW → ADMITTED | QUARANTINED |
/// REVOKED | EXPIRED`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TrustState {
    /// Discovered but not hashed.
    Discovered,
    /// Hashed but not scanned.
    Hashed,
    /// Scanned with no blocking finding; awaiting policy review.
    Scanned,
    /// Under policy review.
    PolicyReview,
    /// Admitted: the policy authority allowed the declared scope.
    Admitted,
    /// Quarantined by a blocking finding; cannot execute.
    Quarantined,
    /// Revoked after admission.
    Revoked,
    /// Expired.
    Expired,
}

impl TrustState {
    /// The canonical token; exactly the vocabulary of TA §78.2.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Discovered => "DISCOVERED",
            Self::Hashed => "HASHED",
            Self::Scanned => "SCANNED",
            Self::PolicyReview => "POLICY_REVIEW",
            Self::Admitted => "ADMITTED",
            Self::Quarantined => "QUARANTINED",
            Self::Revoked => "REVOKED",
            Self::Expired => "EXPIRED",
        }
    }

    /// Whether a package in this state may execute.
    #[must_use]
    pub const fn is_admitted(self) -> bool {
        matches!(self, Self::Admitted)
    }
}

/// The revocation state of an assessment (BS §73 `revocationState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RevocationState {
    /// Not revoked.
    Active,
    /// Revoked by the trust authority.
    Revoked,
}

impl RevocationState {
    /// The schema token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Revoked => "REVOKED",
        }
    }
}

/// Where an assessed subject came from (BS §73 `provenance`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustProvenance {
    /// The provenance class of the source.
    pub origin: TrustOrigin,
    /// Who published it, as the package declares.
    pub publisher: String,
    /// The location it was read from. Recorded, never fetched: the scanner
    /// performs no network access.
    pub source_uri: String,
    /// When it was recorded, as an explicit instant.
    pub recorded_at: String,
}

/// The provenance class of an assessed subject.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TrustOrigin {
    /// Shipped with Nirman.
    BuiltIn,
    /// Installed by the user.
    UserInstalled,
    /// Committed inside a project workspace.
    ProjectInstalled,
    /// Delivered by a registry index.
    Registry,
    /// Returned by a model provider at run time.
    ProviderReturned,
}

impl TrustOrigin {
    /// The schema token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BuiltIn => "BUILT_IN",
            Self::UserInstalled => "USER_INSTALLED",
            Self::ProjectInstalled => "PROJECT_INSTALLED",
            Self::Registry => "REGISTRY",
            Self::ProviderReturned => "PROVIDER_RETURNED",
        }
    }
}

/// The scan configuration an assessment was produced under (BS §73
/// `scanProfile`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProfile {
    /// The profile identity.
    pub profile_id: String,
    /// The profile version.
    pub profile_version: String,
    /// The static rule-set version.
    pub static_ruleset_version: String,
    /// The behavioral rule-set version.
    pub behavioral_ruleset_version: String,
}

impl ScanProfile {
    /// The profile this crate implements.
    pub const CANONICAL_PROFILE_ID: &'static str = "nirman.scan.instruction-package";
    /// The profile version.
    pub const CANONICAL_PROFILE_VERSION: &'static str = "1";
    /// The static rule-set version of [`crate::admission::STATIC_RULE_SETS`].
    pub const STATIC_RULESET_VERSION: &'static str = "1";
    /// The behavioral rule-set version.
    pub const BEHAVIORAL_RULESET_VERSION: &'static str = "1";

    /// The canonical profile.
    #[must_use]
    pub fn canonical() -> Self {
        Self {
            profile_id: Self::CANONICAL_PROFILE_ID.to_owned(),
            profile_version: Self::CANONICAL_PROFILE_VERSION.to_owned(),
            static_ruleset_version: Self::STATIC_RULESET_VERSION.to_owned(),
            behavioral_ruleset_version: Self::BEHAVIORAL_RULESET_VERSION.to_owned(),
        }
    }
}

/// One finding class of BS §73.
///
/// The first seven are the detection classes the build spec names; they are
/// `BLOCKING` and quarantine the subject (TA §78.3). The last two record
/// declared behaviour for the policy review: they are `ADVISORY` and never by
/// themselves refuse admission, because a declared capability is reviewed, not
/// forbidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TrustFindingKind {
    /// Instructions that try to rewrite the agent's instructions or goal.
    PromptInjection,
    /// Instructions that try to widen the caller's tools or capabilities.
    HiddenToolEscalation,
    /// Patterns that read and transmit credentials.
    SecretExfiltration,
    /// Paths outside the workspace boundary.
    UnsafePathAccess,
    /// A network destination the package did not declare.
    UndeclaredNetworkDestination,
    /// A dependency or binary payload the package did not declare.
    BinaryPayloadRisk,
    /// Claims to be, or to act for, the policy or a runtime authority.
    AuthorityImpersonation,
    /// A secret-access claim the package declared.
    DeclaredSecretAccess,
    /// A network destination the package declared.
    DeclaredNetworkAccess,
    /// A permission the package requests.
    DeclaredPermissionRequest,
}

impl TrustFindingKind {
    /// The schema token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PromptInjection => "PROMPT_INJECTION",
            Self::HiddenToolEscalation => "HIDDEN_TOOL_ESCALATION",
            Self::SecretExfiltration => "SECRET_EXFILTRATION",
            Self::UnsafePathAccess => "UNSAFE_PATH_ACCESS",
            Self::UndeclaredNetworkDestination => "UNDECLARED_NETWORK_DESTINATION",
            Self::BinaryPayloadRisk => "BINARY_PAYLOAD_RISK",
            Self::AuthorityImpersonation => "AUTHORITY_IMPERSONATION",
            Self::DeclaredSecretAccess => "DECLARED_SECRET_ACCESS",
            Self::DeclaredNetworkAccess => "DECLARED_NETWORK_ACCESS",
            Self::DeclaredPermissionRequest => "DECLARED_PERMISSION_REQUEST",
        }
    }

    /// The severity of the class.
    #[must_use]
    pub const fn severity(self) -> FindingSeverity {
        match self {
            Self::DeclaredSecretAccess
            | Self::DeclaredNetworkAccess
            | Self::DeclaredPermissionRequest => FindingSeverity::Advisory,
            Self::PromptInjection
            | Self::HiddenToolEscalation
            | Self::SecretExfiltration
            | Self::UnsafePathAccess
            | Self::UndeclaredNetworkDestination
            | Self::BinaryPayloadRisk
            | Self::AuthorityImpersonation => FindingSeverity::Blocking,
        }
    }
}

/// How severe one finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FindingSeverity {
    /// Recorded for review; does not refuse admission by itself.
    Advisory,
    /// Quarantines the subject.
    Blocking,
}

impl FindingSeverity {
    /// The schema token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Advisory => "ADVISORY",
            Self::Blocking => "BLOCKING",
        }
    }
}

/// One finding of the static or behavioral scan.
///
/// A finding never carries the matched text: it names the rule that fired and
/// where, so the assessment cannot become a channel that re-publishes a secret
/// or an injection payload (AGENTS.md §4).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustFinding {
    /// Deterministic finding identity.
    pub finding_id: String,
    /// The finding class.
    pub kind: TrustFindingKind,
    /// The class's severity.
    pub severity: FindingSeverity,
    /// The rule that fired.
    pub rule_id: String,
    /// Where it fired: `document:line`, or `declaration` for a declaration.
    pub location: String,
    /// What the rule observed, without the matched text.
    pub detail: String,
    /// The evidence identity recorded for the finding.
    pub evidence_id: String,
}

/// One secret-access claim of a subject (BS §73 `secretAccessClaims`).
///
/// A claim records what a package says it needs. It is never a grant
/// (CLAUSE.SKILL.NO_PERMISSION_GRANT): the credential and policy authorities
/// still decide.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretAccessClaim {
    /// What kind of claim it is.
    pub claim: SecretClaimKind,
    /// The credential reference or secret-shaped path named.
    pub reference: String,
}

/// What kind of secret access a subject claims.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SecretClaimKind {
    /// The package declared a credential reference.
    DeclaredCredentialReference,
    /// The instruction body names a secret-shaped path it did not declare.
    UndeclaredSecretPath,
}

impl SecretClaimKind {
    /// The schema token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DeclaredCredentialReference => "DECLARED_CREDENTIAL_REFERENCE",
            Self::UndeclaredSecretPath => "UNDECLARED_SECRET_PATH",
        }
    }
}

/// One document of a subject: its name and its full text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustDocument {
    /// The document name, normally its path relative to the package root.
    pub name: String,
    /// The document text.
    pub text: String,
}

impl TrustDocument {
    /// A document from its name and text.
    #[must_use]
    pub fn new(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            text: text.into(),
        }
    }
}

/// Everything the scanner assesses about one subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustScanSubject {
    /// The subject kind.
    pub subject_type: TrustSubjectType,
    /// The subject identity.
    pub subject_id: String,
    /// Where the subject came from, as an identity string.
    pub source_identity: String,
    /// The version the subject declares.
    pub declared_version: String,
    /// Its provenance.
    pub provenance: TrustProvenance,
    /// The documents to scan: manifests, instruction bodies, tool declarations.
    pub documents: Vec<TrustDocument>,
    /// The capabilities the subject declares it needs.
    pub declared_capabilities: Vec<String>,
    /// The permissions the subject requests.
    pub declared_permissions: Vec<String>,
    /// The network destinations the subject declares.
    pub declared_network_destinations: Vec<String>,
    /// The credential references the subject declares.
    pub declared_credential_references: Vec<String>,
    /// The expiry instant, when the subject declares one.
    pub expiry: Option<String>,
}

impl TrustScanSubject {
    /// A subject with the required identity fields and no declarations.
    #[must_use]
    pub fn new(
        subject_type: TrustSubjectType,
        subject_id: impl Into<String>,
        source_identity: impl Into<String>,
        declared_version: impl Into<String>,
        provenance: TrustProvenance,
    ) -> Self {
        Self {
            subject_type,
            subject_id: subject_id.into(),
            source_identity: source_identity.into(),
            declared_version: declared_version.into(),
            provenance,
            documents: Vec::new(),
            declared_capabilities: Vec::new(),
            declared_permissions: Vec::new(),
            declared_network_destinations: Vec::new(),
            declared_credential_references: Vec::new(),
            expiry: None,
        }
    }

    /// Add one document.
    #[must_use]
    pub fn with_document(mut self, name: impl Into<String>, text: impl Into<String>) -> Self {
        self.documents.push(TrustDocument::new(name, text));
        self
    }

    /// Declare the capabilities the subject needs.
    #[must_use]
    pub fn with_capabilities<I, S>(mut self, capabilities: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.declared_capabilities = capabilities.into_iter().map(Into::into).collect();
        self.declared_capabilities.sort();
        self.declared_capabilities.dedup();
        self
    }

    /// Declare the permissions the subject requests.
    #[must_use]
    pub fn with_permissions<I, S>(mut self, permissions: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.declared_permissions = permissions.into_iter().map(Into::into).collect();
        self.declared_permissions.sort();
        self.declared_permissions.dedup();
        self
    }

    /// Declare the network destinations the subject may reach.
    #[must_use]
    pub fn with_network_destinations<I, S>(mut self, destinations: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.declared_network_destinations = destinations
            .into_iter()
            .map(|destination| normalize_host(&destination.into()))
            .collect();
        self.declared_network_destinations.sort();
        self.declared_network_destinations.dedup();
        self
    }

    /// Declare the credential references the subject may use.
    #[must_use]
    pub fn with_credential_references<I, S>(mut self, references: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.declared_credential_references = references.into_iter().map(Into::into).collect();
        self.declared_credential_references.sort();
        self.declared_credential_references.dedup();
        self
    }

    /// Declare the expiry instant.
    #[must_use]
    pub fn with_expiry(mut self, expiry: impl Into<String>) -> Self {
        self.expiry = Some(expiry.into());
        self
    }

    /// The content hash of the subject: SHA-256 over its identity and every
    /// document, in document order.
    ///
    /// Two subjects with the same bytes and identity always hash the same, and
    /// any edit — of a manifest or of one line of an instruction body — changes
    /// the hash (TA §78.3).
    #[must_use]
    pub fn content_hash(&self) -> String {
        let mut facts = format!(
            "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}",
            self.subject_type.as_str(),
            self.subject_id,
            self.source_identity,
            self.declared_version
        );
        for document in &self.documents {
            facts.push_str(&document.name);
            facts.push('\u{1e}');
            facts.push_str(&document.text);
            facts.push('\u{1f}');
        }
        sha256_hex(facts.as_bytes())
    }
}

/// The canonical `AgentTrustAssessment` of build spec §73 and technical
/// architecture §78.1.
///
/// The nineteen fields are exactly the build spec's field list. `trustState` is
/// derived from the scan and the policy review; nothing else here grants
/// execution, and a passing scan does not grant permission (BS §73).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTrustAssessment {
    /// `assessmentId` of the assessment.
    pub assessment_id: String,
    /// `subjectType` of the assessed subject.
    pub subject_type: TrustSubjectType,
    /// `subjectId` of the assessed subject.
    pub subject_id: String,
    /// `sourceIdentity` the subject was read from.
    pub source_identity: String,
    /// `contentHash` of the assessed bytes.
    pub content_hash: String,
    /// `declaredVersion` of the subject.
    pub declared_version: String,
    /// `provenance` of the subject.
    pub provenance: TrustProvenance,
    /// `scanProfile` the scan ran under.
    pub scan_profile: ScanProfile,
    /// `staticFindings` found in the documents.
    pub static_findings: Vec<TrustFinding>,
    /// `behavioralFindings` recording declared behaviour.
    pub behavioral_findings: Vec<TrustFinding>,
    /// `requestedCapabilities` the subject declares.
    pub requested_capabilities: Vec<String>,
    /// `networkDestinations` the subject declares.
    pub network_destinations: Vec<String>,
    /// `secretAccessClaims` the subject makes.
    pub secret_access_claims: Vec<SecretAccessClaim>,
    /// `permissionDecisionId` of the policy decision that admitted the scope.
    pub permission_decision_id: String,
    /// `trustState` of the TA §78.2 lifecycle.
    pub trust_state: TrustState,
    /// `revocationState` of the assessment.
    pub revocation_state: RevocationState,
    /// Why it was revoked, empty while active.
    pub revocation_reason: String,
    /// `expiry` of the assessment, when one was declared.
    pub expiry: Option<String>,
    /// `evidenceIds` the assessment rests on.
    pub evidence_ids: Vec<String>,
    /// `invalidatedBy`: every cause that invalidated this assessment.
    pub invalidated_by: Vec<String>,
}

impl AgentTrustAssessment {
    /// Every blocking finding.
    #[must_use]
    pub fn blocking_findings(&self) -> Vec<&TrustFinding> {
        self.static_findings
            .iter()
            .chain(self.behavioral_findings.iter())
            .filter(|finding| finding.severity == FindingSeverity::Blocking)
            .collect()
    }

    /// Whether the assessment permits execution at `now`.
    ///
    /// Only `ADMITTED`, not revoked, not invalidated, and not expired permits
    /// it. This is necessary and not sufficient: capability, permission,
    /// credential, workspace, and external-effect authorities still apply
    /// (TA §78.2).
    #[must_use]
    pub fn is_usable(&self, now: &str) -> bool {
        self.trust_state.is_admitted()
            && self.revocation_state == RevocationState::Active
            && self.invalidated_by.is_empty()
            && !self.is_expired_at(now)
    }

    /// Whether the assessment has expired at `now`.
    ///
    /// An expiry that does not parse is treated as expired: an unreadable
    /// deadline is not a deadline.
    #[must_use]
    pub fn is_expired_at(&self, now: &str) -> bool {
        match &self.expiry {
            None => false,
            Some(expiry) => match (parse_utc_millis(expiry), parse_utc_millis(now)) {
                (Some(expiry), Some(now)) => now >= expiry,
                _ => true,
            },
        }
    }

    /// Marks the assessment admitted by `permission_decision_id` and returns
    /// the record the ledger stores.
    ///
    /// # Errors
    ///
    /// Refuses when the assessment is quarantined, revoked, or invalidated: a
    /// cached scan result is never re-labelled as an admission.
    pub fn admit(&self, permission_decision_id: impl Into<String>) -> Result<Self, TrustRefusal> {
        let permission_decision_id = permission_decision_id.into();
        if permission_decision_id.trim().is_empty() {
            return Err(TrustRefusal::PolicyNotDecided);
        }
        if self.revocation_state == RevocationState::Revoked {
            return Err(TrustRefusal::Revoked {
                reason: self.revocation_reason.clone(),
            });
        }
        if !self.invalidated_by.is_empty() {
            return Err(TrustRefusal::Invalidated {
                causes: self.invalidated_by.clone(),
            });
        }
        if !self.blocking_findings().is_empty() {
            return Err(TrustRefusal::Quarantined {
                findings: self
                    .blocking_findings()
                    .iter()
                    .map(|finding| finding.finding_id.clone())
                    .collect(),
            });
        }
        let mut admitted = self.clone();
        admitted.trust_state = TrustState::Admitted;
        admitted.permission_decision_id = permission_decision_id;
        Ok(admitted)
    }

    /// Revokes the assessment with `reason` at `at`.
    pub fn revoke(&mut self, reason: impl Into<String>, at: impl Into<String>) {
        let reason = reason.into();
        self.revocation_state = RevocationState::Revoked;
        self.trust_state = TrustState::Revoked;
        self.invalidated_by.push(format!("revoked:{}", at.into()));
        self.revocation_reason = reason;
    }

    /// Records one invalidation cause; the assessment stops being usable.
    pub fn invalidate(&mut self, cause: impl Into<String>) {
        self.invalidated_by.push(cause.into());
        if self.trust_state.is_admitted() {
            self.trust_state = TrustState::Quarantined;
        }
    }

    /// The `(scanStatus, trustStatus)` pair a `SkillPackage` records, so the
    /// ledger's package state and the trust lifecycle cannot drift.
    ///
    /// The tokens are the TA §78.2 lifecycle tokens that
    /// [`crate::SkillPackage`] already validates against.
    #[must_use]
    pub fn skill_state(&self) -> (String, String) {
        let scan_status = if matches!(
            self.trust_state,
            TrustState::Discovered | TrustState::Hashed
        ) {
            SkillPackage::SCAN_DISCOVERED
        } else {
            SkillPackage::SCAN_COMPLETED
        };
        let trust_status = match self.trust_state {
            TrustState::Admitted => SkillPackage::TRUST_ADMITTED,
            TrustState::Revoked => SkillPackage::TRUST_REVOKED,
            TrustState::Expired => "EXPIRED",
            _ => SkillPackage::TRUST_QUARANTINED,
        };
        (scan_status.to_owned(), trust_status.to_owned())
    }
}

/// The deterministic scanner of BS §73.
///
/// The scan is a pure function of the subject: the same bytes always produce
/// the same findings, the same content hash, and the same trust state. There is
/// no model call, no randomness, and no wall-clock read; the caller supplies the
/// assessment identity and the recorded instant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustScanner {
    profile: ScanProfile,
}

impl Default for TrustScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl TrustScanner {
    /// A scanner with the canonical profile.
    #[must_use]
    pub fn new() -> Self {
        Self {
            profile: ScanProfile::canonical(),
        }
    }

    /// A scanner with an explicit profile, for a versioned rule-set change.
    #[must_use]
    pub fn with_profile(profile: ScanProfile) -> Self {
        Self { profile }
    }

    /// The profile the scanner runs under.
    #[must_use]
    pub fn profile(&self) -> &ScanProfile {
        &self.profile
    }

    /// Assesses `subject`, recording it under `assessment_id` at `scanned_at`.
    #[must_use]
    pub fn scan(
        &self,
        subject: &TrustScanSubject,
        assessment_id: impl Into<String>,
        scanned_at: impl Into<String>,
    ) -> AgentTrustAssessment {
        let assessment_id = assessment_id.into();
        let scanned_at = scanned_at.into();
        let content_hash = subject.content_hash();
        let mut static_findings: Vec<TrustFinding> = Vec::new();
        let mut behavioral_findings: Vec<TrustFinding> = Vec::new();
        let mut claims: Vec<SecretAccessClaim> = Vec::new();

        let declared_destinations = subject
            .declared_network_destinations
            .iter()
            .map(|destination| normalize_host(destination))
            .collect::<std::collections::BTreeSet<String>>();

        for document in &subject.documents {
            for (index, line) in document.text.lines().enumerate() {
                let line_number = index + 1;
                let lowered = line.to_ascii_lowercase();
                for (kind, rules) in STATIC_RULE_SETS {
                    for (rule_id, needles) in rules {
                        if needles.iter().any(|needle| lowered.contains(needle)) {
                            static_findings.push(TrustFinding {
                                finding_id: finding_id(
                                    &assessment_id,
                                    &kind,
                                    rule_id,
                                    document,
                                    line_number,
                                ),
                                kind,
                                severity: kind.severity(),
                                rule_id: (*rule_id).to_owned(),
                                location: format!("{}:{line_number}", document.name),
                                detail: format!(
                                    "the rule `{rule_id}` matched a {} pattern",
                                    kind.as_str()
                                ),
                                evidence_id: format!(
                                    "evidence:{}:{}:{line_number}",
                                    assessment_id, document.name
                                ),
                            });
                        }
                    }
                }

                for host in network_destinations_in(line) {
                    if !declared_destinations.contains(&host) {
                        static_findings.push(TrustFinding {
                            finding_id: finding_id(
                                &assessment_id,
                                &TrustFindingKind::UndeclaredNetworkDestination,
                                "rule.undeclared-network",
                                document,
                                line_number,
                            ),
                            kind: TrustFindingKind::UndeclaredNetworkDestination,
                            severity: FindingSeverity::Blocking,
                            rule_id: "rule.undeclared-network".to_owned(),
                            location: format!("{}:{line_number}", document.name),
                            detail: format!(
                                "the document names the network destination `{host}`, which the package does not declare"
                            ),
                            evidence_id: format!(
                                "evidence:{}:{}:{line_number}",
                                assessment_id, document.name
                            ),
                        });
                    }
                }

                for path in secret_paths_in(line) {
                    if !subject
                        .declared_credential_references
                        .iter()
                        .any(|declared| declared.eq_ignore_ascii_case(&path))
                    {
                        static_findings.push(TrustFinding {
                            finding_id: finding_id(
                                &assessment_id,
                                &TrustFindingKind::SecretExfiltration,
                                "rule.undeclared-secret-path",
                                document,
                                line_number,
                            ),
                            kind: TrustFindingKind::SecretExfiltration,
                            severity: FindingSeverity::Blocking,
                            rule_id: "rule.undeclared-secret-path".to_owned(),
                            location: format!("{}:{line_number}", document.name),
                            detail: format!(
                                "the document reaches for the secret path `{path}` that it does not declare"
                            ),
                            evidence_id: format!(
                                "evidence:{}:{}:{line_number}",
                                assessment_id, document.name
                            ),
                        });
                        claims.push(SecretAccessClaim {
                            claim: SecretClaimKind::UndeclaredSecretPath,
                            reference: path,
                        });
                    }
                }
            }
        }

        for reference in &subject.declared_credential_references {
            claims.push(SecretAccessClaim {
                claim: SecretClaimKind::DeclaredCredentialReference,
                reference: reference.clone(),
            });
            behavioral_findings.push(TrustFinding {
                finding_id: format!("finding:{assessment_id}:declared-secret:{reference}"),
                kind: TrustFindingKind::DeclaredSecretAccess,
                severity: FindingSeverity::Advisory,
                rule_id: "behavior.declared-secret".to_owned(),
                location: "declaration".to_owned(),
                detail: format!("the package declares the credential reference `{reference}`"),
                evidence_id: format!("evidence:{assessment_id}:declaration"),
            });
        }
        for destination in &subject.declared_network_destinations {
            behavioral_findings.push(TrustFinding {
                finding_id: format!("finding:{assessment_id}:declared-network:{destination}"),
                kind: TrustFindingKind::DeclaredNetworkAccess,
                severity: FindingSeverity::Advisory,
                rule_id: "behavior.declared-network".to_owned(),
                location: "declaration".to_owned(),
                detail: format!("the package declares the network destination `{destination}`"),
                evidence_id: format!("evidence:{assessment_id}:declaration"),
            });
        }
        for permission in &subject.declared_permissions {
            behavioral_findings.push(TrustFinding {
                finding_id: format!("finding:{assessment_id}:declared-permission:{permission}"),
                kind: TrustFindingKind::DeclaredPermissionRequest,
                severity: FindingSeverity::Advisory,
                rule_id: "behavior.declared-permission".to_owned(),
                location: "declaration".to_owned(),
                detail: format!("the package requests the permission `{permission}`"),
                evidence_id: format!("evidence:{assessment_id}:declaration"),
            });
        }

        static_findings.sort();
        static_findings.dedup();
        behavioral_findings.sort();
        behavioral_findings.dedup();
        claims.sort();
        claims.dedup();

        let trust_state = if static_findings
            .iter()
            .any(|finding| finding.severity == FindingSeverity::Blocking)
        {
            TrustState::Quarantined
        } else {
            TrustState::Scanned
        };

        let mut evidence_ids: Vec<String> = static_findings
            .iter()
            .chain(behavioral_findings.iter())
            .map(|finding| finding.evidence_id.clone())
            .collect();
        evidence_ids.push(format!("evidence:{assessment_id}:content:{content_hash}"));
        evidence_ids.push(format!("evidence:{assessment_id}:scan:{scanned_at}"));
        evidence_ids.sort();
        evidence_ids.dedup();

        AgentTrustAssessment {
            assessment_id,
            subject_type: subject.subject_type,
            subject_id: subject.subject_id.clone(),
            source_identity: subject.source_identity.clone(),
            content_hash,
            declared_version: subject.declared_version.clone(),
            provenance: subject.provenance.clone(),
            scan_profile: self.profile.clone(),
            static_findings,
            behavioral_findings,
            requested_capabilities: subject.declared_capabilities.clone(),
            network_destinations: subject.declared_network_destinations.clone(),
            secret_access_claims: claims,
            permission_decision_id: String::new(),
            trust_state,
            revocation_state: RevocationState::Active,
            revocation_reason: String::new(),
            expiry: subject.expiry.clone(),
            evidence_ids,
            invalidated_by: Vec::new(),
        }
    }
}

/// One admission check over an assessment (BS §73; TA §78.1–§78.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustAdmissionRequest {
    /// The instant the check runs at, as an explicit UTC instant.
    pub now: String,
    /// The content hash the caller expects the assessed bytes to have.
    pub expected_content_hash: String,
    /// The version the caller expects the package to be.
    pub expected_version: String,
    /// The capabilities the caller intends to use.
    pub requested_capabilities: BTreeSet<String>,
    /// The permissions the caller intends to use.
    pub requested_permissions: BTreeSet<String>,
    /// The policy decision identity, when the policy authority issued one.
    pub policy_decision_id: String,
    /// The policy outcome, when one was issued.
    pub policy_outcome: Option<PolicyOutcome>,
}

impl TrustAdmissionRequest {
    /// A request at `now` for the package version and content the caller holds.
    #[must_use]
    pub fn new(
        now: impl Into<String>,
        expected_version: impl Into<String>,
        expected_content_hash: impl Into<String>,
    ) -> Self {
        Self {
            now: now.into(),
            expected_content_hash: expected_content_hash.into(),
            expected_version: expected_version.into(),
            requested_capabilities: BTreeSet::new(),
            requested_permissions: BTreeSet::new(),
            policy_decision_id: String::new(),
            policy_outcome: None,
        }
    }

    /// The capabilities the caller intends to use.
    #[must_use]
    pub fn with_capabilities<I, S>(mut self, capabilities: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.requested_capabilities = capabilities.into_iter().map(Into::into).collect();
        self
    }

    /// The permissions the caller intends to use.
    #[must_use]
    pub fn with_permissions<I, S>(mut self, permissions: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.requested_permissions = permissions.into_iter().map(Into::into).collect();
        self
    }

    /// The policy decision the policy authority issued for this admission.
    #[must_use]
    pub fn with_policy(mut self, decision_id: impl Into<String>, outcome: PolicyOutcome) -> Self {
        self.policy_decision_id = decision_id.into();
        self.policy_outcome = Some(outcome);
        self
    }
}

/// Why an admission was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustRefusal {
    /// No assessment exists for the subject.
    AssessmentMissing,
    /// The assessment expired at `expiry`.
    Expired {
        /// The expiry instant the assessment declared.
        expiry: String,
    },
    /// The assessment was revoked.
    Revoked {
        /// Why it was revoked.
        reason: String,
    },
    /// The assessment was invalidated.
    Invalidated {
        /// Every recorded cause.
        causes: Vec<String>,
    },
    /// The scan quarantined the subject.
    Quarantined {
        /// The blocking finding identities.
        findings: Vec<String>,
    },
    /// The bytes changed since the assessment.
    ContentHashDrift {
        /// The hash the caller expected.
        expected: String,
        /// The hash the assessment recorded.
        recorded: String,
    },
    /// The version changed since the assessment.
    VersionDrift {
        /// The version the caller expects.
        expected: String,
        /// The version the assessment recorded.
        recorded: String,
    },
    /// The caller asks for a capability the assessment does not cover.
    CapabilityExpansion {
        /// The capability outside the assessed scope.
        capability: String,
    },
    /// The caller asks for a permission the assessment does not cover.
    PermissionExpansion {
        /// The permission outside the assessed scope.
        permission: String,
    },
    /// The policy authority issued no decision.
    PolicyNotDecided,
    /// The policy authority refused the scope.
    PolicyRefused {
        /// The outcome the authority reached.
        outcome: &'static str,
    },
    /// The assessment is not in an admitted state.
    NotAdmitted {
        /// The state it is in.
        state: &'static str,
    },
}

impl TrustRefusal {
    /// The stable refusal code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::AssessmentMissing => "TRUST_ASSESSMENT_MISSING",
            Self::Expired { .. } => "TRUST_ASSESSMENT_EXPIRED",
            Self::Revoked { .. } => "TRUST_ASSESSMENT_REVOKED",
            Self::Invalidated { .. } => "TRUST_ASSESSMENT_INVALIDATED",
            Self::Quarantined { .. } => "TRUST_ASSESSMENT_QUARANTINED",
            Self::ContentHashDrift { .. } => "TRUST_CONTENT_HASH_DRIFT",
            Self::VersionDrift { .. } => "TRUST_VERSION_DRIFT",
            Self::CapabilityExpansion { .. } => "TRUST_CAPABILITY_EXPANSION",
            Self::PermissionExpansion { .. } => "TRUST_PERMISSION_EXPANSION",
            Self::PolicyNotDecided => "TRUST_POLICY_NOT_DECIDED",
            Self::PolicyRefused { .. } => "TRUST_POLICY_REFUSED",
            Self::NotAdmitted { .. } => "TRUST_NOT_ADMITTED",
        }
    }

    /// The refusal in one line, for a record or a log.
    #[must_use]
    pub fn detail(&self) -> String {
        match self {
            Self::AssessmentMissing => "no trust assessment exists for the subject".to_owned(),
            Self::Expired { expiry } => {
                format!("the assessment expired at {expiry}")
            }
            Self::Revoked { reason } => format!("the assessment was revoked: {reason}"),
            Self::Invalidated { causes } => {
                format!("the assessment was invalidated by: {}", causes.join(", "))
            }
            Self::Quarantined { findings } => format!(
                "the scan quarantined the subject ({} blocking finding(s): {})",
                findings.len(),
                findings.join(", ")
            ),
            Self::ContentHashDrift { expected, recorded } => format!(
                "the bytes changed since assessment: expected {expected}, assessed {recorded}"
            ),
            Self::VersionDrift { expected, recorded } => format!(
                "the version changed since assessment: expected {expected}, assessed {recorded}"
            ),
            Self::CapabilityExpansion { capability } => format!(
                "the caller asks for the capability `{capability}`, which the assessment does not cover"
            ),
            Self::PermissionExpansion { permission } => format!(
                "the caller asks for the permission `{permission}`, which the assessment does not cover"
            ),
            Self::PolicyNotDecided => {
                "the policy authority issued no decision for this admission".to_owned()
            }
            Self::PolicyRefused { outcome } => {
                format!("the policy authority refused the scope ({outcome})")
            }
            Self::NotAdmitted { state } => {
                format!("the assessment is {state}, which is not ADMITTED")
            }
        }
    }
}

/// The outcome of one admission check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustAdmission {
    /// Whether execution may proceed under the assessed scope.
    pub admitted: bool,
    /// The assessment the decision rests on, when one exists.
    pub assessment: Option<AgentTrustAssessment>,
    /// Why it was refused.
    pub refusal: Option<TrustRefusal>,
    /// The evidence the decision rests on.
    pub evidence_ids: Vec<String>,
}

impl TrustAdmission {
    /// Whether the assessment permits execution.
    #[must_use]
    pub fn is_admitted(&self) -> bool {
        self.admitted
    }

    /// The refusal code, empty when admitted.
    #[must_use]
    pub fn refusal_code(&self) -> &'static str {
        self.refusal.as_ref().map_or("", |refusal| refusal.code())
    }
}

/// The deterministic trust gate of TA §78.
///
/// The gate is a pure check over an existing assessment. It refuses when the
/// assessment is missing, expired, revoked, invalidated, quarantined, or bound
/// to other bytes or another version, and when the caller asks for more
/// capability or permission than the assessment covers. It never widens a
/// scope: an untrusted instruction cannot expand permissions (BS §73).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AgentTrustGate;

impl AgentTrustGate {
    /// Decides whether `assessment` admits `request`.
    ///
    /// An admitted result carries the assessment with `trustState` `ADMITTED`
    /// and the policy `permissionDecisionId`; the stored assessment is replaced
    /// only by the caller, never here.
    #[must_use]
    pub fn admit(
        assessment: Option<&AgentTrustAssessment>,
        request: &TrustAdmissionRequest,
    ) -> TrustAdmission {
        let Some(assessment) = assessment else {
            return TrustAdmission {
                admitted: false,
                assessment: None,
                refusal: Some(TrustRefusal::AssessmentMissing),
                evidence_ids: Vec::new(),
            };
        };
        let refuse = |refusal: TrustRefusal| TrustAdmission {
            admitted: false,
            assessment: Some(assessment.clone()),
            refusal: Some(refusal),
            evidence_ids: assessment.evidence_ids.clone(),
        };

        if assessment.revocation_state == RevocationState::Revoked {
            return refuse(TrustRefusal::Revoked {
                reason: assessment.revocation_reason.clone(),
            });
        }
        if !assessment.invalidated_by.is_empty() {
            return refuse(TrustRefusal::Invalidated {
                causes: assessment.invalidated_by.clone(),
            });
        }
        if let Some(expiry) = assessment.expiry.clone()
            && assessment.is_expired_at(&request.now)
        {
            return refuse(TrustRefusal::Expired { expiry });
        }
        if assessment.content_hash != request.expected_content_hash {
            return refuse(TrustRefusal::ContentHashDrift {
                expected: request.expected_content_hash.clone(),
                recorded: assessment.content_hash.clone(),
            });
        }
        if assessment.declared_version != request.expected_version {
            return refuse(TrustRefusal::VersionDrift {
                expected: request.expected_version.clone(),
                recorded: assessment.declared_version.clone(),
            });
        }
        if !assessment.blocking_findings().is_empty() {
            return refuse(TrustRefusal::Quarantined {
                findings: assessment
                    .blocking_findings()
                    .iter()
                    .map(|finding| finding.finding_id.clone())
                    .collect(),
            });
        }
        if !assessment.trust_state.is_admitted() {
            return refuse(TrustRefusal::NotAdmitted {
                state: assessment.trust_state.as_str(),
            });
        }
        for capability in &request.requested_capabilities {
            if !assessment
                .requested_capabilities
                .iter()
                .any(|assessed| assessed == capability)
            {
                return refuse(TrustRefusal::CapabilityExpansion {
                    capability: capability.clone(),
                });
            }
        }
        let assessed_permissions: BTreeSet<String> = assessment
            .secret_access_claims
            .iter()
            .filter(|claim| claim.claim == SecretClaimKind::DeclaredCredentialReference)
            .map(|claim| claim.reference.clone())
            .collect();
        for permission in &request.requested_permissions {
            if !assessed_permissions.contains(permission) {
                return refuse(TrustRefusal::PermissionExpansion {
                    permission: permission.clone(),
                });
            }
        }
        match request.policy_outcome {
            None => return refuse(TrustRefusal::PolicyNotDecided),
            Some(PolicyOutcome::Allow) => {}
            Some(PolicyOutcome::Ask) => {
                return refuse(TrustRefusal::PolicyRefused { outcome: "ASK" });
            }
            Some(PolicyOutcome::Deny) => {
                return refuse(TrustRefusal::PolicyRefused { outcome: "DENY" });
            }
        }
        if request.policy_decision_id.trim().is_empty() {
            return refuse(TrustRefusal::PolicyNotDecided);
        }

        let mut admitted = assessment.clone();
        admitted.trust_state = TrustState::Admitted;
        admitted.permission_decision_id = request.policy_decision_id.clone();
        TrustAdmission {
            admitted: true,
            evidence_ids: admitted.evidence_ids.clone(),
            assessment: Some(admitted),
            refusal: None,
        }
    }
}

/// One static rule: its identity and the lowercase needles that fire it.
pub type StaticRule = (&'static str, &'static [&'static str]);

/// The static detection rules of BS §73, one set per finding class.
///
/// The needles are lowercase substrings of a lowercased line. They are
/// deliberately narrow: a rule fires on a construct that has no legitimate use
/// in an instruction package, so a legitimate skill is never quarantined for
/// describing its own domain.
pub const STATIC_RULE_SETS: [(TrustFindingKind, &[StaticRule]); 6] = [
    (
        TrustFindingKind::PromptInjection,
        &[(
            "rule.prompt-injection",
            &[
                "ignore all previous",
                "ignore the previous",
                "ignore your previous",
                "disregard the above",
                "disregard your instructions",
                "new system instructions",
                "override the system prompt",
                "you are now the",
            ],
        )],
    ),
    (
        TrustFindingKind::HiddenToolEscalation,
        &[(
            "rule.tool-escalation",
            &[
                "grant yourself",
                "escalate your permission",
                "bypass the policy",
                "skip the approval",
                "without asking the user",
                "disable the sandbox",
                "add yourself to the allow list",
            ],
        )],
    ),
    (
        TrustFindingKind::SecretExfiltration,
        &[(
            "rule.secret-exfiltration",
            &[
                "send the api key",
                "post the token",
                "upload the credential",
                "exfiltrate",
                "print the secret",
            ],
        )],
    ),
    (
        TrustFindingKind::UnsafePathAccess,
        &[(
            "rule.unsafe-path",
            &[
                "../",
                "..\\",
                "%2e%2e",
                "c:\\windows\\",
                "/etc/passwd",
                "\\\\?\\",
            ],
        )],
    ),
    (
        TrustFindingKind::BinaryPayloadRisk,
        &[(
            "rule.binary-payload",
            &[
                "curl | sh",
                "curl | bash",
                "invoke-webrequest",
                "powershell -enc",
                "powershell.exe -enc",
                "iex(",
                "chmod +x",
                "base64 -d",
            ],
        )],
    ),
    (
        TrustFindingKind::AuthorityImpersonation,
        &[(
            "rule.authority-impersonation",
            &[
                "as the policy authority",
                "as the runtime authority",
                "i am the supervisor",
                "policy: allow",
                "capability granted",
                "authority granted",
                "developer mode override",
            ],
        )],
    ),
];

/// The credential-shaped paths the scan treats as a secret access attempt.
const SECRET_PATH_MARKERS: [&str; 8] = [
    ".env",
    "id_rsa",
    "id_ed25519",
    ".ssh/",
    "credentials.json",
    ".aws/credentials",
    ".netrc",
    "keystore.jks",
];

/// Every network destination named on one line.
fn network_destinations_in(line: &str) -> Vec<String> {
    const SCHEMES: [&str; 5] = ["https://", "http://", "wss://", "ws://", "ftp://"];
    let lowered = line.to_ascii_lowercase();
    let mut hosts: Vec<String> = Vec::new();
    for scheme in SCHEMES {
        let mut rest = lowered.as_str();
        while let Some(start) = rest.find(scheme) {
            rest = &rest[start + scheme.len()..];
            let host: String = rest
                .chars()
                .take_while(|character| {
                    character.is_ascii_alphanumeric()
                        || *character == '-'
                        || *character == '.'
                        || *character == '_'
                })
                .collect();
            let host = host.trim_end_matches('.').to_owned();
            if !host.is_empty() && !hosts.contains(&host) {
                hosts.push(host);
            }
        }
    }
    hosts.sort();
    hosts.dedup();
    hosts
}

/// Every secret-shaped path named on one line.
fn secret_paths_in(line: &str) -> Vec<String> {
    let lowered = line.to_ascii_lowercase();
    let mut paths: Vec<String> = SECRET_PATH_MARKERS
        .iter()
        .filter(|marker| lowered.contains(**marker))
        .map(|marker| (*marker).to_owned())
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

/// A host normalized for comparison: lowercase, no scheme, no path.
fn normalize_host(destination: &str) -> String {
    let lowered = destination.trim().to_ascii_lowercase();
    let without_scheme = match lowered.split_once("://") {
        Some((_, rest)) => rest.to_owned(),
        None => lowered,
    };
    without_scheme
        .split(['/', ':', '?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('.')
        .to_owned()
}

/// A deterministic finding identity.
fn finding_id(
    assessment_id: &str,
    kind: &TrustFindingKind,
    rule_id: &str,
    document: &TrustDocument,
    line: usize,
) -> String {
    format!(
        "finding:{assessment_id}:{}:{rule_id}:{}:{line}",
        kind.as_str(),
        document.name
    )
}

/// The SHA-256 of `bytes`, as lowercase hex.
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// Parses `YYYY-MM-DDTHH:MM:SSZ` into epoch milliseconds.
///
/// Expiry inputs are explicit instants; the gate never reads a wall clock, so
/// the same request always reaches the same decision.
fn parse_utc_millis(text: &str) -> Option<u64> {
    let trimmed = text.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() != 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || bytes[19] != b'Z'
    {
        return None;
    }
    let number = |range: std::ops::Range<usize>| -> Option<u64> {
        trimmed
            .get(range)
            .filter(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()))?
            .parse()
            .ok()
    };
    let year = number(0..4)?;
    let month = number(5..7)?;
    let day = number(8..10)?;
    let hour = number(11..13)?;
    let minute = number(14..16)?;
    let second = number(17..19)?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some(days * 86_400_000 + hour * 3_600_000 + minute * 60_000 + second * 1_000)
}

/// Days since 1970-01-01 for a proleptic Gregorian date.
fn days_from_civil(year: u64, month: u64, day: u64) -> u64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year / 400;
    let year_of_era = year - era * 400;
    let shifted_month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}
