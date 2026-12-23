//! Platform capability and cross-compilation admission (build spec §79;
//! technical architecture §84).
//!
//! This module implements the host/target separation of BS §79.1 as executable
//! decisions:
//!
//! - [`CrossCompilationAuthority`] is the cross-build admission decision point of
//!   TA §84.3. It evaluates the declared operation (`TARGET_BUILD` versus
//!   `RUNTIME_VALIDATION`), the observed toolchain, and the classification of the
//!   required capabilities. A target build is artifact production only
//!   (BS §79.5); a runtime-validation claim is never admitted from host
//!   compilation.
//! - [`NativeRuntimeValidationAuthority`] is the native-runtime validation gate
//!   of TA §84.3. It admits validation only with a matching
//!   [`ValidationEnvironment`] lease and never reports a simulated pass.
//! - [`revalidate_evidence`] implements the evidence binding of
//!   `CLAUSE.PLATFORM.EVIDENCE_ENV_BINDING` (BS §79.6, fixture D of §79.13).
//! - [`evaluate_runtime_claim`] durably rejects a model or worker claim that
//!   has no target observation (fixture C).
//!
//! [`BuildGateRecord`] and [`ValidationEnvironment`] mirror the field lists of
//! TA §84.1 (schema blocks in `nirman-schemas.md`). They are implementation
//! representations of those records, not second canonical schemas: matching,
//! ordering, and lease rules are behavior owned here, and the field names are
//! the canonical ones.

use nirman_domain::capability::{
    CapabilityId, CapabilityMaturity, CapabilitySet, CapabilityState, CapabilityStatus,
    EnvironmentCondition, ObservationScope, ceiling_without_target_runtime_validation,
    derive_capability_status,
};
use nirman_domain::environment::{EnvironmentCapabilityRecord, EnvironmentDefect};

/// The canonical Android target token.
pub const ANDROID: &str = "android";
/// The canonical Windows target token.
pub const WINDOWS: &str = "windows";
/// The one host platform Nirman runs on (BS §2, §79.17).
pub const HOST_PLATFORM: &str = "windows";
/// The one accepted host architecture token (BS §79.17).
pub const HOST_ARCHITECTURE: &str = "X64";

// ---------------------------------------------------------------------------
// Build operations and gate records
// ---------------------------------------------------------------------------

/// The operation a command declares, which the admission decision reads
/// (TA §84.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BuildOperation {
    /// Produce a target-platform artifact on the host.
    TargetBuild,
    /// Observe target-platform runtime behavior on a matching validation
    /// environment.
    RuntimeValidation,
}

impl BuildOperation {
    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TargetBuild => "TARGET_BUILD",
            Self::RuntimeValidation => "RUNTIME_VALIDATION",
        }
    }

    /// The evidence scope a command of this operation can produce. A target
    /// build runs on the host; only runtime validation can produce target
    /// evidence (BS §79.5).
    pub fn evidence_scope(self) -> ObservationScope {
        match self {
            Self::TargetBuild => ObservationScope::Host,
            Self::RuntimeValidation => ObservationScope::Target,
        }
    }
}

/// One stage of the build and validation chain (TA §84.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BuildGateStage {
    /// Compile the source.
    Compile,
    /// Produce the target artifact.
    TargetBuild,
    /// Bundle or package the artifact.
    Bundle,
    /// Inspect the produced artifact.
    ArtifactInspection,
    /// Install it on the target runtime.
    Install,
    /// Launch it on the target runtime.
    Launch,
    /// Validate runtime behavior on the target runtime.
    RuntimeValidation,
    /// Validate platform-specific facilities on the target runtime.
    PlatformSpecificValidation,
    /// Validate recovery behavior on the target runtime.
    RecoveryValidation,
    /// Certify the accumulated, bound evidence.
    Certification,
}

impl BuildGateStage {
    /// Every stage, in the required order of BS §79.5.
    pub const ORDER: [Self; 10] = [
        Self::Compile,
        Self::TargetBuild,
        Self::Bundle,
        Self::ArtifactInspection,
        Self::Install,
        Self::Launch,
        Self::RuntimeValidation,
        Self::PlatformSpecificValidation,
        Self::RecoveryValidation,
        Self::Certification,
    ];

    /// The canonical field token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compile => "compile",
            Self::TargetBuild => "target_build",
            Self::Bundle => "bundle",
            Self::ArtifactInspection => "artifact_inspection",
            Self::Install => "install",
            Self::Launch => "launch",
            Self::RuntimeValidation => "runtime_validation",
            Self::PlatformSpecificValidation => "platform_specific_validation",
            Self::RecoveryValidation => "recovery_validation",
            Self::Certification => "certification",
        }
    }

    /// Whether the stage executes on the host and produces host evidence
    /// (BS §79.5: compile through artifact inspection).
    pub fn is_host_stage(self) -> bool {
        matches!(
            self,
            Self::Compile | Self::TargetBuild | Self::Bundle | Self::ArtifactInspection
        )
    }

    /// Whether the stage requires the target platform and produces target
    /// evidence only on a matching validation environment (BS §79.5).
    pub fn is_target_stage(self) -> bool {
        !self.is_host_stage()
    }
}

/// The `result` vocabulary of `BuildGatewayRecord` (TA §84.1), shared with
/// `ValidationOutcome` in the evidence crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BuildGateResult {
    /// The stage ran and passed.
    Verified,
    /// The stage ran but did not establish a pass.
    Unverified,
    /// The stage could not run in this environment.
    Unavailable,
    /// A user decision is required before the stage can run.
    UserRequired,
    /// The stage ran and failed.
    Failed,
}

impl BuildGateResult {
    /// The canonical token: exactly `BuildGateRecord.result`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "VERIFIED",
            Self::Unverified => "UNVERIFIED",
            Self::Unavailable => "UNAVAILABLE",
            Self::UserRequired => "USER_REQUIRED",
            Self::Failed => "FAILED",
        }
    }

    /// Whether the result establishes the stage.
    pub fn is_verified(self) -> bool {
        matches!(self, Self::Verified)
    }

    /// The capability classification this result supports.
    pub fn capability(self) -> CapabilityState {
        match self {
            Self::Verified => CapabilityState::Available,
            Self::Unverified | Self::Failed => CapabilityState::Unavailable,
            Self::Unavailable => CapabilityState::Unavailable,
            Self::UserRequired => CapabilityState::UserRequired,
        }
    }
}

/// A defect that makes a [`BuildGateRecord`] unusable as evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateDefect {
    /// A required field is empty.
    EmptyField(&'static str),
    /// A `VERIFIED` result cites no evidence, which is exactly the
    /// hallucination the §79.13 fixtures prevent.
    VerifiedWithoutEvidence,
    /// A runtime stage is recorded against the host platform, which cannot
    /// produce target evidence (BS §79.5).
    RuntimeStageOnHost,
}

impl GateDefect {
    /// A stable code for logs and typed errors.
    pub fn code(self) -> &'static str {
        match self {
            Self::EmptyField(_) => "GATE_EMPTY_FIELD",
            Self::VerifiedWithoutEvidence => "GATE_VERIFIED_WITHOUT_EVIDENCE",
            Self::RuntimeStageOnHost => "GATE_RUNTIME_STAGE_ON_HOST",
        }
    }
}

/// One `BuildGateRecord` of TA §84.1.
///
/// The record is the evidence of one stage on one platform. It grants nothing:
/// a `VERIFIED` record supports the certification decision that consumes it,
/// and a runtime stage is meaningful only when its `platform` is the target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildGateRecord {
    /// `gate_id`.
    pub gate_id: String,
    /// `stage`.
    pub stage: BuildGateStage,
    /// `platform`: the platform the stage executed on.
    pub platform: String,
    /// `environment_id`: the environment record the stage ran against.
    pub environment_id: String,
    /// `revision`: the source revision the stage observed.
    pub revision: String,
    /// `command_or_operation_ref`.
    pub command_or_operation_ref: String,
    /// `evidence_ids`: the bound evidence the result rests on.
    pub evidence_ids: Vec<String>,
    /// `result`.
    pub result: BuildGateResult,
    /// `recorded_at`.
    pub recorded_at: String,
}

impl BuildGateRecord {
    /// A gate record for one stage, with an unverified result and no evidence.
    pub fn new(
        gate_id: impl Into<String>,
        stage: BuildGateStage,
        platform: impl Into<String>,
        environment_id: impl Into<String>,
        revision: impl Into<String>,
    ) -> Self {
        Self {
            gate_id: gate_id.into(),
            stage,
            platform: platform.into(),
            environment_id: environment_id.into(),
            revision: revision.into(),
            command_or_operation_ref: String::new(),
            evidence_ids: Vec::new(),
            result: BuildGateResult::Unverified,
            recorded_at: String::new(),
        }
    }

    /// Record the operation reference, evidence, and result.
    pub fn with_result(
        mut self,
        command_or_operation_ref: impl Into<String>,
        evidence_ids: Vec<String>,
        result: BuildGateResult,
    ) -> Self {
        self.command_or_operation_ref = command_or_operation_ref.into();
        self.evidence_ids = evidence_ids;
        self.result = result;
        self
    }

    /// Validate the record's own invariants.
    pub fn validate(&self) -> Result<(), GateDefect> {
        for (field, value) in [
            ("gateId", &self.gate_id),
            ("platform", &self.platform),
            ("environmentId", &self.environment_id),
            ("revision", &self.revision),
            ("commandOrOperationRef", &self.command_or_operation_ref),
            ("recordedAt", &self.recorded_at),
        ] {
            if value.trim().is_empty() {
                return Err(GateDefect::EmptyField(field));
            }
        }
        if self.result.is_verified() && self.evidence_ids.is_empty() {
            return Err(GateDefect::VerifiedWithoutEvidence);
        }
        Ok(())
    }

    /// Validate against the declared target platform.
    ///
    /// A runtime stage recorded against the Windows host is not target
    /// evidence for a non-Windows target (BS §79.5). It is legitimate for the
    /// Windows self-build lane, where the target *is* the host. Certification
    /// is a gate over evidence rather than an observation, so it is exempt.
    pub fn validate_for_target(&self, target_platform: &str) -> Result<(), GateDefect> {
        self.validate()?;
        if self.stage.is_target_stage()
            && self.stage != BuildGateStage::Certification
            && self.platform.eq_ignore_ascii_case(HOST_PLATFORM)
            && !target_platform.eq_ignore_ascii_case(HOST_PLATFORM)
        {
            return Err(GateDefect::RuntimeStageOnHost);
        }
        Ok(())
    }

    /// Whether this record is host-platform evidence (BS §79.5).
    pub fn is_host_evidence(&self) -> bool {
        self.stage.is_host_stage()
    }

    /// Whether this record can support target-runtime validation for `lane`:
    /// a target stage, `VERIFIED`, with evidence, on the lane's platform.
    pub fn supports_runtime(&self, lane: RuntimeLane) -> bool {
        self.stage.is_target_stage()
            && self.stage != BuildGateStage::Certification
            && self.result.is_verified()
            && !self.evidence_ids.is_empty()
            && self.platform.eq_ignore_ascii_case(lane.platform())
    }
}

/// The ordered gate chain of one task: each stage needs its own evidence before
/// the next is admitted (BS §79.5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GateChain {
    records: Vec<BuildGateRecord>,
}

impl GateChain {
    /// A chain over the records of one task.
    pub fn new(records: Vec<BuildGateRecord>) -> Self {
        Self { records }
    }

    /// Every record, in insertion order.
    pub fn records(&self) -> &[BuildGateRecord] {
        &self.records
    }

    /// The latest record of one stage.
    pub fn latest(&self, stage: BuildGateStage) -> Option<&BuildGateRecord> {
        self.records
            .iter()
            .rev()
            .find(|record| record.stage == stage)
    }

    /// The next stage with no `VERIFIED` record, in BS §79.5 order.
    pub fn next_stage(&self) -> Option<BuildGateStage> {
        BuildGateStage::ORDER
            .into_iter()
            .find(|stage| !self.is_verified(*stage))
    }

    /// Whether one stage has a current `VERIFIED` record.
    pub fn is_verified(&self, stage: BuildGateStage) -> bool {
        self.latest(stage)
            .is_some_and(|record| record.result.is_verified())
    }

    /// Whether every earlier stage is verified, so `stage` may be admitted.
    pub fn may_advance_to(&self, stage: BuildGateStage) -> bool {
        BuildGateStage::ORDER
            .into_iter()
            .take_while(|candidate| *candidate != stage)
            .all(|earlier| self.is_verified(earlier))
    }

    /// Whether the runtime stages may run: their earlier stages are verified
    /// and a matching validation environment lease is held (BS §79.8).
    pub fn runtime_admitted(&self, environment: Option<&ValidationEnvironment>) -> bool {
        self.may_advance_to(BuildGateStage::Install)
            && environment.is_some_and(ValidationEnvironment::has_live_lease)
    }

    /// Whether any host-stage record is verified while no runtime stage is:
    /// the exact shape of fixture B (artifact build without runtime).
    pub fn artifact_without_runtime(&self) -> bool {
        self.is_verified(BuildGateStage::ArtifactInspection)
            && !self.is_verified(BuildGateStage::RuntimeValidation)
    }
}

// ---------------------------------------------------------------------------
// Validation environment
// ---------------------------------------------------------------------------

/// A durable lease on a validation environment (BS §79.8:
/// `ValidationEnvironment.lease`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ValidationLease {
    /// `leaseId`.
    pub lease_id: String,
    /// The account or authority holding it.
    pub holder: String,
    /// The fencing epoch: a stale lease can never advance current state
    /// (BS §52.8).
    pub fencing_epoch: u64,
}

impl ValidationLease {
    /// Whether the lease identifies a holder.
    pub fn is_held(&self) -> bool {
        !self.lease_id.trim().is_empty() && !self.holder.trim().is_empty()
    }
}

/// One `ValidationEnvironment` of TA §84.1.
///
/// The environment is a first-class resource: reserving it through the
/// workspace lease manager is what makes a native-validation claim possible
/// (BS §79.8). This representation carries the lease identity; it does not
/// acquire it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ValidationEnvironment {
    /// `environment_id`.
    pub environment_id: String,
    /// `platform`.
    pub platform: String,
    /// `architecture`.
    pub architecture: String,
    /// `toolchain`.
    pub toolchain: Vec<String>,
    /// `runtime`.
    pub runtime: String,
    /// `available_tools`.
    pub available_tools: Vec<String>,
    /// `available_emulator_profiles`.
    pub available_emulator_profiles: Vec<String>,
    /// `isolation_profile`.
    pub isolation_profile: String,
    /// `network_policy`.
    pub network_policy: String,
    /// `fingerprint`.
    pub fingerprint: String,
    /// `health`.
    pub health: CapabilityState,
    /// `lease`.
    pub lease: Option<ValidationLease>,
}

impl ValidationEnvironment {
    /// Whether this environment serves the target the record declares: the
    /// same platform, an architecture the target declares, and a non-empty
    /// fingerprint. A same-platform environment with a different ABI does not
    /// match: the provisioned system image is x86_64 (BS §79.17).
    pub fn matches_target(&self, record: &EnvironmentCapabilityRecord) -> bool {
        if self.fingerprint.trim().is_empty() || self.architecture.trim().is_empty() {
            return false;
        }
        if !self.platform.eq_ignore_ascii_case(&record.target_platform) {
            return false;
        }
        if record.target_architecture.is_empty() {
            return true;
        }
        record
            .target_architecture
            .iter()
            .any(|architecture| architecture.eq_ignore_ascii_case(&self.architecture))
    }

    /// Whether a live lease is held on this environment.
    pub fn has_live_lease(&self) -> bool {
        self.lease.as_ref().is_some_and(ValidationLease::is_held) && self.health.admits_work()
    }

    /// Whether the environment both matches the target and holds a live
    /// lease: the only condition under which a validation task is admitted.
    pub fn is_admissible_for(&self, record: &EnvironmentCapabilityRecord) -> bool {
        self.matches_target(record) && self.has_live_lease()
    }
}

// ---------------------------------------------------------------------------
// Admission decisions
// ---------------------------------------------------------------------------

/// The runtime lane a claim or record speaks about (BS §79.13 fixture B uses
/// the names `WINDOWS_RUNTIME` and `ANDROID_RUNTIME`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RuntimeLane {
    /// Nirman's own Windows desktop artifacts.
    WindowsRuntime,
    /// The generated Android application on the Nirman-managed emulator.
    AndroidRuntime,
}

impl RuntimeLane {
    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WindowsRuntime => "WINDOWS_RUNTIME",
            Self::AndroidRuntime => "ANDROID_RUNTIME",
        }
    }

    /// The platform whose observations the lane requires.
    pub fn platform(self) -> &'static str {
        match self {
            Self::WindowsRuntime => WINDOWS,
            Self::AndroidRuntime => ANDROID,
        }
    }

    /// The lane of a declared target platform, when it is a declared one.
    pub fn of_target(platform: &str) -> Option<Self> {
        if platform.eq_ignore_ascii_case(ANDROID) {
            Some(Self::AndroidRuntime)
        } else if platform.eq_ignore_ascii_case(WINDOWS) {
            Some(Self::WindowsRuntime)
        } else {
            None
        }
    }

    /// The validation environment a task on this lane would need: the
    /// Nirman-managed emulator for Android, a Windows validation environment
    /// for Nirman's own artifacts (BS §79.8).
    pub fn validation_environment_kind(self) -> &'static str {
        match self {
            Self::WindowsRuntime => "Windows validation host",
            Self::AndroidRuntime => "Nirman-managed local Android emulator",
        }
    }
}

/// The durable blocked node of BS §79.11: a state, a reason, the two lists, and
/// a resume condition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockedValidationNode {
    /// The capability that is blocked.
    pub capability: CapabilityId,
    /// The classification that blocks it.
    pub state: CapabilityState,
    /// Why it is blocked, in one line.
    pub reason: String,
    /// What independent work can continue meanwhile.
    pub can_continue: Vec<String>,
    /// What cannot continue until it resumes.
    pub cannot_continue: Vec<String>,
    /// What has to change for the node to resume.
    pub resume_condition: String,
}

impl BlockedValidationNode {
    /// The node for a runtime-validation block: cross-build and
    /// platform-independent checks can continue, runtime certification
    /// cannot (BS §79.11).
    pub fn runtime_validation(state: CapabilityState, reason: impl Into<String>) -> Self {
        Self {
            capability: CapabilityId::AndroidEmulatorExecution,
            state,
            reason: reason.into(),
            can_continue: vec![
                "cross-build and platform-independent checks".to_string(),
                "artifact inspection".to_string(),
                "host-native tests".to_string(),
                "documentation verification".to_string(),
            ],
            cannot_continue: vec![
                "target runtime validation".to_string(),
                "platform-specific validation".to_string(),
                "recovery validation".to_string(),
                "certification".to_string(),
            ],
            resume_condition: "matching validation environment available".to_string(),
        }
    }

    /// The node for a target-build block.
    pub fn target_build(state: CapabilityState, reason: impl Into<String>) -> Self {
        Self {
            capability: CapabilityId::AndroidBuildToolchain,
            state,
            reason: reason.into(),
            can_continue: vec![
                "source editing and static analysis".to_string(),
                "artifact inspection".to_string(),
            ],
            cannot_continue: vec![
                "target build".to_string(),
                "install and launch".to_string(),
                "runtime validation".to_string(),
                "certification".to_string(),
            ],
            resume_condition: "a proven Android build toolchain available".to_string(),
        }
    }

    /// Render the node in the BS §79.11 form.
    pub fn render(&self) -> String {
        format!(
            "{}\nReason: {}\nCan continue: {}.\nCannot continue: {}.",
            self.state.as_str(),
            self.reason,
            self.can_continue.join("; "),
            self.cannot_continue.join("; ")
        )
    }
}

/// What the admission decision point decided (TA §84.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdmissionDecision {
    /// The operation may execute, with the evidence scope it can produce.
    Admitted {
        /// The admitted operation.
        operation: BuildOperation,
        /// The scope of evidence it can produce, never wider than the
        /// platform it runs on.
        evidence_scope: ObservationScope,
        /// Why it was admitted.
        reason: String,
    },
    /// The operation is re-routed to the BS §79.11 blocked state.
    Blocked {
        /// The blocked operation.
        operation: BuildOperation,
        /// The durable node.
        node: BlockedValidationNode,
    },
    /// The request contradicts the host or target invariants, so nothing is
    /// admitted and nothing is recorded as a capability absence.
    Rejected {
        /// The rejected operation.
        operation: BuildOperation,
        /// The invariant that was violated.
        reason: String,
    },
}

impl AdmissionDecision {
    /// Whether the operation was admitted.
    pub fn is_admitted(&self) -> bool {
        matches!(self, Self::Admitted { .. })
    }

    /// The operation the decision concerns.
    pub fn operation(&self) -> BuildOperation {
        match self {
            Self::Admitted { operation, .. }
            | Self::Blocked { operation, .. }
            | Self::Rejected { operation, .. } => *operation,
        }
    }

    /// The blocked node, when the decision blocks.
    pub fn blocked_node(&self) -> Option<&BlockedValidationNode> {
        match self {
            Self::Blocked { node, .. } => Some(node),
            _ => None,
        }
    }
}

/// The cross-build admission decision point of TA §84.3.
#[derive(Debug, Clone, Copy, Default)]
pub struct CrossCompilationAuthority;

impl CrossCompilationAuthority {
    /// Decide one operation against the observed record and the required
    /// capabilities.
    ///
    /// `environment` is consulted only for `RUNTIME_VALIDATION`: a target build
    /// needs a proven toolchain, not a target lease. A runtime-validation
    /// request without a matching, leased environment is blocked, never
    /// admitted from host compilation (BS §79.5, §79.6).
    pub fn admit(
        operation: BuildOperation,
        record: &EnvironmentCapabilityRecord,
        required: &CapabilitySet,
        environment: Option<&ValidationEnvironment>,
    ) -> AdmissionDecision {
        if let Err(defect) = record.validate() {
            return AdmissionDecision::Rejected {
                operation,
                reason: format!(
                    "the environment record is not admissible: {}",
                    defect.code()
                ),
            };
        }
        match operation {
            BuildOperation::TargetBuild => {
                let state = record.cross_compilation_available.max(required.aggregate());
                if record.cross_compilation_available.admits_work() && required.admits_work() {
                    AdmissionDecision::Admitted {
                        operation,
                        evidence_scope: ObservationScope::Host,
                        reason: format!(
                            "the toolchain is proven for {}; a target build produces host-platform artifact evidence only",
                            record.target_platform
                        ),
                    }
                } else {
                    AdmissionDecision::Blocked {
                        operation,
                        node: BlockedValidationNode::target_build(
                            state,
                            format!(
                                "the target build is not proven: cross-compilation is {} and the required capabilities are {}",
                                record.cross_compilation_available.as_str(),
                                if required.is_empty() {
                                    "unconstrained".to_string()
                                } else {
                                    required.aggregate().as_str().to_string()
                                }
                            ),
                        ),
                    }
                }
            }
            BuildOperation::RuntimeValidation => {
                let admissible_environment =
                    environment.filter(|environment| environment.is_admissible_for(record));
                let required_state = required.aggregate();
                if let (Some(environment), true) = (admissible_environment, required.admits_work())
                {
                    return AdmissionDecision::Admitted {
                        operation,
                        evidence_scope: ObservationScope::Target,
                        reason: format!(
                            "the validation environment {} matches {} and holds lease {}",
                            environment.environment_id,
                            record.target_platform,
                            environment
                                .lease
                                .as_ref()
                                .map(|lease| lease.lease_id.as_str())
                                .unwrap_or_default()
                        ),
                    };
                }
                let state = record
                    .runtime_validation_available
                    .max(required_state)
                    .max(CapabilityState::UserRequired);
                let reason = match environment {
                    None => format!(
                        "no {} validation environment was offered; a host build cannot validate the {} runtime",
                        record.target_platform, record.target_platform
                    ),
                    Some(environment) if !environment.matches_target(record) => format!(
                        "the offered validation environment ({}, {}) does not match the declared target {}",
                        environment.platform, environment.architecture, record.target_platform
                    ),
                    Some(environment) if !environment.has_live_lease() => format!(
                        "the validation environment {} has no live lease",
                        environment.environment_id
                    ),
                    Some(_) => format!("the required capabilities are {}", required_state.as_str()),
                };
                AdmissionDecision::Blocked {
                    operation,
                    node: BlockedValidationNode::runtime_validation(state, reason),
                }
            }
        }
    }
}

/// The native-runtime validation gate of TA §84.3.
#[derive(Debug, Clone, Copy, Default)]
pub struct NativeRuntimeValidationAuthority;

impl NativeRuntimeValidationAuthority {
    /// Classify a validation task: `AVAILABLE` only with a matching leased
    /// environment whose declared evidence requirements are satisfied;
    /// otherwise the honest `REPAIRABLE`, `USER_REQUIRED`, or `UNAVAILABLE`.
    ///
    /// It never reports a simulated pass: `evidence_requirements_satisfied` is
    /// the caller's statement that bound observations exist, and without a
    /// lease it cannot lift the classification.
    pub fn classify(
        record: &EnvironmentCapabilityRecord,
        environment: Option<&ValidationEnvironment>,
        evidence_requirements_satisfied: bool,
    ) -> CapabilityState {
        if record.validate().is_err() {
            return CapabilityState::Unavailable;
        }
        match environment {
            Some(environment) if environment.is_admissible_for(record) => {
                if evidence_requirements_satisfied {
                    CapabilityState::Available
                } else {
                    CapabilityState::Repairable
                }
            }
            Some(environment) if environment.matches_target(record) => {
                CapabilityState::UserRequired
            }
            Some(_) => CapabilityState::UserRequired,
            None => record
                .runtime_validation_available
                .max(CapabilityState::UserRequired),
        }
    }

    /// Admit or block a validation task with the gate's classification.
    pub fn admit(
        record: &EnvironmentCapabilityRecord,
        environment: Option<&ValidationEnvironment>,
        evidence_requirements_satisfied: bool,
    ) -> AdmissionDecision {
        let state = Self::classify(record, environment, evidence_requirements_satisfied);
        if state == CapabilityState::Available {
            AdmissionDecision::Admitted {
                operation: BuildOperation::RuntimeValidation,
                evidence_scope: ObservationScope::Target,
                reason: "the validation environment is leased and the declared evidence requirements are satisfied"
                    .to_string(),
            }
        } else {
            AdmissionDecision::Blocked {
                operation: BuildOperation::RuntimeValidation,
                node: BlockedValidationNode::runtime_validation(
                    state,
                    format!(
                        "native {} validation is {}",
                        record.target_platform,
                        state.as_str()
                    ),
                ),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Four-state invariant
// ---------------------------------------------------------------------------

/// The four distinct states of BS §79.1 for one task, kept as separate fields
/// so no consumer can collapse them into one result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FourStateObservation {
    /// The host the command executes on.
    pub host_platform: String,
    /// The host architecture token.
    pub host_architecture: String,
    /// The platform the artifact or capability is declared for.
    pub target_platform: String,
    /// The target ABIs.
    pub target_architecture: Vec<String>,
    /// The platform runtime behavior was observed on, if any.
    pub validation_platform: Option<String>,
    /// The artifact-build state: host evidence only.
    pub artifact_build: BuildGateResult,
    /// The runtime lane the state belongs to.
    pub runtime: RuntimeLane,
    /// The runtime state: target evidence only.
    pub runtime_state: BuildGateResult,
    /// The certification gate result over accumulated evidence.
    pub certification: BuildGateResult,
}

impl FourStateObservation {
    /// A record with nothing observed yet, for the target the record declares.
    pub fn unobserved(record: &EnvironmentCapabilityRecord) -> Self {
        let runtime =
            RuntimeLane::of_target(&record.target_platform).unwrap_or(RuntimeLane::AndroidRuntime);
        Self {
            host_platform: record.host_platform.clone(),
            host_architecture: record.host_architecture.clone(),
            target_platform: record.target_platform.clone(),
            target_architecture: record.target_architecture.clone(),
            validation_platform: None,
            artifact_build: BuildGateResult::Unverified,
            runtime,
            runtime_state: BuildGateResult::Unverified,
            certification: BuildGateResult::Unverified,
        }
    }

    /// The aggregate product status, capped by the no-runtime-inference rule
    /// (BS §79.5, §79.6, §79.16): `SUPPORTED` only when runtime validation is
    /// actually verified.
    pub fn aggregate_status(&self) -> CapabilityStatus {
        let runtime_capability = self.runtime_state.capability();
        let maturity = if self.artifact_build.is_verified() {
            CapabilityMaturity::Verified
        } else {
            CapabilityMaturity::Implemented
        };
        let condition = if runtime_capability == CapabilityState::Available {
            EnvironmentCondition::Complete
        } else {
            EnvironmentCondition::EnvironmentDependent
        };
        ceiling_without_target_runtime_validation(
            derive_capability_status(maturity, condition),
            runtime_capability,
        )
    }

    /// Whether the four states are kept distinct: a runtime pass names a
    /// validation platform, certification never outruns runtime, and a host
    /// artifact build never becomes runtime validation.
    pub fn invariant_holds(&self) -> bool {
        let runtime_named = self.runtime_state.is_verified();
        let validation_named = self.validation_platform.is_some();
        let certification_bounded =
            !self.certification.is_verified() || self.runtime_state.is_verified();
        let lanes_separate = self.host_platform != self.target_platform
            || self.runtime.platform() == self.target_platform;
        runtime_named == validation_named && certification_bounded && lanes_separate
    }

    /// Why the invariant fails, when it does.
    pub fn invariant_defect(&self) -> Option<&'static str> {
        if self.runtime_state.is_verified() && self.validation_platform.is_none() {
            return Some("a runtime result was claimed with no validation platform");
        }
        if self.certification.is_verified() && !self.runtime_state.is_verified() {
            return Some("certification was claimed before runtime validation");
        }
        if !self.invariant_holds() {
            return Some("the host and target lanes are not distinct");
        }
        None
    }
}

// ---------------------------------------------------------------------------
// Evidence binding and claim rejection
// ---------------------------------------------------------------------------

/// The identities that bind target evidence to what produced it (BS §79.6;
/// `CLAUSE.PLATFORM.EVIDENCE_ENV_BINDING`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EvidenceBinding {
    /// The source revision.
    pub source_revision: String,
    /// The toolchain identity (lock hash or manifest version).
    pub toolchain_identity: String,
    /// The environment fingerprint of the observed record.
    pub environment_fingerprint: String,
    /// The target platform.
    pub target_platform: String,
}

/// One identity that changed under an evidence binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingChange {
    /// The source revision changed.
    SourceRevision,
    /// The toolchain identity changed.
    ToolchainIdentity,
    /// The environment fingerprint changed.
    EnvironmentFingerprint,
    /// The target platform changed.
    TargetPlatform,
}

impl BindingChange {
    /// The canonical field name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SourceRevision => "sourceRevision",
            Self::ToolchainIdentity => "toolchainIdentity",
            Self::EnvironmentFingerprint => "environmentFingerprint",
            Self::TargetPlatform => "targetPlatform",
        }
    }
}

/// Whether evidence produced under one binding is still current.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvidenceValidity {
    /// Every binding identity is unchanged.
    Current,
    /// The evidence is invalidated by the listed changes.
    Invalidated {
        /// The identities that changed.
        changes: Vec<BindingChange>,
    },
}

impl EvidenceValidity {
    /// Whether the evidence may still support a claim.
    pub fn is_current(&self) -> bool {
        matches!(self, Self::Current)
    }
}

/// Revalidate target evidence against the current identities (fixture D of
/// BS §79.13).
///
/// A revision, toolchain, fingerprint, or target change invalidates the
/// evidence; it is never repaired by re-labelling the old observation.
pub fn revalidate_evidence(
    observed: &EvidenceBinding,
    current: &EvidenceBinding,
) -> EvidenceValidity {
    let mut changes = Vec::new();
    if observed.source_revision != current.source_revision {
        changes.push(BindingChange::SourceRevision);
    }
    if observed.toolchain_identity != current.toolchain_identity {
        changes.push(BindingChange::ToolchainIdentity);
    }
    if observed.environment_fingerprint != current.environment_fingerprint {
        changes.push(BindingChange::EnvironmentFingerprint);
    }
    if observed.target_platform != current.target_platform {
        changes.push(BindingChange::TargetPlatform);
    }
    if changes.is_empty() {
        EvidenceValidity::Current
    } else {
        EvidenceValidity::Invalidated { changes }
    }
}

/// Who made a runtime claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimSource {
    /// A model response.
    Model,
    /// A worker report.
    Worker,
}

impl ClaimSource {
    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Model => "model",
            Self::Worker => "worker",
        }
    }
}

/// A runtime claim: a statement that the target runtime behaved in some way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeClaim {
    /// Who made it.
    pub source: ClaimSource,
    /// The lane it speaks about.
    pub lane: RuntimeLane,
    /// The statement, kept verbatim in the rejection.
    pub statement: String,
    /// The evidence ids it cites.
    pub cited_evidence: Vec<String>,
}

/// Why a runtime claim was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimRejectionReason {
    /// No target-platform observation exists.
    NoTargetObservation,
    /// Only host-platform evidence exists; it cannot validate the target.
    HostEvidenceOnly,
    /// The runtime state is not verified.
    RuntimeUnverified(BuildGateResult),
    /// The target evidence was invalidated by a binding change.
    EvidenceInvalidated(Vec<BindingChange>),
}

impl ClaimRejectionReason {
    /// A stable code for logs.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoTargetObservation => "CLAIM_NO_TARGET_OBSERVATION",
            Self::HostEvidenceOnly => "CLAIM_HOST_EVIDENCE_ONLY",
            Self::RuntimeUnverified(_) => "CLAIM_RUNTIME_UNVERIFIED",
            Self::EvidenceInvalidated(_) => "CLAIM_EVIDENCE_INVALIDATED",
        }
    }
}

/// A durable rejection of a runtime claim (fixture C of BS §79.13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimRejection {
    /// The claim, verbatim.
    pub claim: RuntimeClaim,
    /// Why it was rejected.
    pub reason: ClaimRejectionReason,
    /// The evidence that is missing and would be required.
    pub missing_evidence: Vec<String>,
}

impl ClaimRejection {
    /// A stable code for logs.
    pub fn code(&self) -> &'static str {
        self.reason.code()
    }
}

/// Evaluate a runtime claim against the recorded gates of one task.
///
/// A claim is accepted only when the runtime state is `VERIFIED` and a
/// target-platform gate of the lane supports it. Otherwise it is rejected with
/// the missing evidence cited; a host-only build is named as such rather than
/// reported as "no evidence".
pub fn evaluate_runtime_claim(
    claim: &RuntimeClaim,
    gates: &[BuildGateRecord],
    runtime_state: BuildGateResult,
) -> Result<(), ClaimRejection> {
    let target_evidence: Vec<String> = gates
        .iter()
        .filter(|gate| gate.supports_runtime(claim.lane))
        .flat_map(|gate| gate.evidence_ids.iter().cloned())
        .collect();
    if runtime_state.is_verified() && !target_evidence.is_empty() {
        return Ok(());
    }
    let reason = if !runtime_state.is_verified() {
        ClaimRejectionReason::RuntimeUnverified(runtime_state)
    } else if target_evidence.is_empty() {
        if gates
            .iter()
            .any(|gate| gate.is_host_evidence() && gate.result.is_verified())
        {
            ClaimRejectionReason::HostEvidenceOnly
        } else {
            ClaimRejectionReason::NoTargetObservation
        }
    } else {
        ClaimRejectionReason::RuntimeUnverified(runtime_state)
    };
    Err(ClaimRejection {
        claim: claim.clone(),
        reason,
        missing_evidence: vec![format!(
            "a bound {} observation from the {}",
            claim.lane.as_str(),
            claim.lane.validation_environment_kind()
        )],
    })
}

/// Resolve a declared target platform (TA §84.3 `TargetPlatformResolver`).
///
/// The declared targets of the product scope are Android for generated
/// applications and the Windows desktop host for Nirman itself. An undeclared
/// target is rejected before planning.
pub fn resolve_target_platform(platform: &str) -> Result<RuntimeLane, EnvironmentDefect> {
    RuntimeLane::of_target(platform.trim()).ok_or(EnvironmentDefect::TargetNotDeclared)
}

// ---------------------------------------------------------------------------
// Platform capability matrix
// ---------------------------------------------------------------------------

/// The matrix version this module implements (TA §84.1 `matrix_version`).
pub const PLATFORM_MATRIX_VERSION: u32 = 1;

/// The `expected_result` of one `PlatformCapabilityEntry` (TA §84.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ExpectedResult {
    /// The capability is present whenever the host runs.
    Available,
    /// The capability depends on the concrete environment, so preflight
    /// classifies it from observation.
    EnvironmentDependent,
    /// The host platform cannot provide it at all.
    UnavailableByPlatform,
}

impl ExpectedResult {
    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::EnvironmentDependent => "environment_dependent",
            Self::UnavailableByPlatform => "unavailable_by_platform",
        }
    }
}

/// One `PlatformCapabilityEntry` of TA §84.1.
///
/// The matrix is a prior for preflight, never a truth source: the observed
/// `EnvironmentCapabilityRecord` classification wins (BS §79.3). This struct
/// mirrors the prose-defined shape of ADR-241; it holds no authority.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformCapabilityEntry {
    /// `capability_id`: one of the closed BS §79.7 ids.
    pub capability_id: CapabilityId,
    /// `host_platform`.
    pub host_platform: String,
    /// `expected_result`.
    pub expected_result: ExpectedResult,
    /// `required_toolchain`.
    pub required_toolchain: Vec<String>,
    /// `evidence_requirements`.
    pub evidence_requirements: Vec<String>,
    /// `matrix_version`.
    pub matrix_version: u32,
}

impl PlatformCapabilityEntry {
    /// Whether preflight, not the matrix, must classify this cell.
    pub fn is_environment_dependent(&self) -> bool {
        self.expected_result == ExpectedResult::EnvironmentDependent
    }

    /// Validate the entry.
    pub fn validate(&self) -> Result<(), GateDefect> {
        if self.host_platform.trim().is_empty() {
            return Err(GateDefect::EmptyField("hostPlatform"));
        }
        if self.matrix_version == 0 {
            return Err(GateDefect::EmptyField("matrixVersion"));
        }
        if self.evidence_requirements.is_empty() {
            return Err(GateDefect::EmptyField("evidenceRequirements"));
        }
        Ok(())
    }
}

/// One row of the BS §79.7 / TA §84.1 matrix.
fn matrix_entry(
    capability_id: CapabilityId,
    expected_result: ExpectedResult,
    required_toolchain: &[&str],
    evidence_requirements: &[&str],
) -> PlatformCapabilityEntry {
    PlatformCapabilityEntry {
        capability_id,
        host_platform: HOST_PLATFORM.to_string(),
        expected_result,
        required_toolchain: required_toolchain
            .iter()
            .map(|tool| (*tool).to_string())
            .collect(),
        evidence_requirements: evidence_requirements
            .iter()
            .map(|requirement| (*requirement).to_string())
            .collect(),
        matrix_version: PLATFORM_MATRIX_VERSION,
    }
}

/// The 24 entries of the canonical matrix, exactly the TA §84.1 rows.
///
/// `HOST_TOOL_OBSERVATION` is the one `available` row, because the preflight
/// that produces every other classification must not be gated by one it has
/// not yet produced. Every Android row is `environment_dependent`: the matrix
/// never hard-codes a capability as unavailable on a host platform.
pub fn platform_capability_matrix() -> Vec<PlatformCapabilityEntry> {
    use CapabilityId as C;
    let dependent = ExpectedResult::EnvironmentDependent;
    let emulator = &["android_emulator"];
    let build = &["jdk", "gradle", "android_sdk", "platform_tools"];
    vec![
        matrix_entry(
            C::HostToolObservation,
            ExpectedResult::Available,
            &["none (host shell)"],
            &[
                "windows_host_fingerprint",
                "tool_version_probe_output_per_required_tool",
            ],
        ),
        matrix_entry(
            C::EnvironmentRepair,
            dependent,
            &["package_manager_or_sdk_manager"],
            &[
                "windows_host_fingerprint",
                "repair_admission_decision",
                "pre_and_post_repair_tool_version_probe",
            ],
        ),
        matrix_entry(
            C::WindowsHostToolchain,
            dependent,
            &[
                "dotnet_sdk",
                "windows_app_sdk",
                "msbuild",
                "rust_toolchain_x64",
            ],
            &[
                "windows_host_fingerprint",
                "toolchain_version_probe",
                "target_build_observation",
            ],
        ),
        matrix_entry(
            C::WindowsNativeExecution,
            dependent,
            &["windows_sdk", "validation_environment_lease"],
            &[
                "windows_host_fingerprint",
                "validation_environment_lease_id",
                "process_launch_observation_with_executable_path",
            ],
        ),
        matrix_entry(
            C::AndroidBuildToolchain,
            dependent,
            build,
            &[
                "windows_host_fingerprint",
                "android_toolchain_manifest_lock",
                "gradle_build_observation",
            ],
        ),
        matrix_entry(
            C::AndroidEmulatorExecution,
            dependent,
            &["android_emulator", "hypervisor_acceleration"],
            &[
                "windows_host_fingerprint",
                "hypervisor_availability_result",
                "emulator_boot_observation_with_session_id",
            ],
        ),
        matrix_entry(
            C::DesignImport,
            dependent,
            &["figma_access_token_or_local_design_file"],
            &[
                "windows_host_fingerprint",
                "figma_connectivity_or_file_presence",
                "design_token_extraction_observation",
                "compose_translation_fidelity_observation",
            ],
        ),
        matrix_entry(
            C::AndroidSourceEngineering,
            dependent,
            &["jdk", "gradle", "android_sdk"],
            &[
                "windows_host_fingerprint",
                "android_toolchain_manifest_lock",
                "source_code_generation_observation",
            ],
        ),
        matrix_entry(
            C::AndroidBuild,
            dependent,
            build,
            &[
                "windows_host_fingerprint",
                "gradle_build_observation",
                "apk_production_observation",
            ],
        ),
        matrix_entry(
            C::AndroidInstallLaunch,
            dependent,
            emulator,
            &[
                "windows_host_fingerprint",
                "emulator_boot_observation",
                "apk_install_observation",
                "app_launch_observation",
            ],
        ),
        matrix_entry(
            C::AndroidUiObservation,
            dependent,
            emulator,
            &[
                "windows_host_fingerprint",
                "emulator_boot_observation",
                "ui_hierarchy_capture_observation",
            ],
        ),
        matrix_entry(
            C::AndroidInteractionExecution,
            dependent,
            emulator,
            &[
                "windows_host_fingerprint",
                "emulator_boot_observation",
                "input_injection_observation",
            ],
        ),
        matrix_entry(
            C::AndroidLogcatDiagnostics,
            dependent,
            emulator,
            &[
                "windows_host_fingerprint",
                "emulator_boot_observation",
                "logcat_capture_observation",
            ],
        ),
        matrix_entry(
            C::AndroidVisualValidation,
            dependent,
            emulator,
            &[
                "windows_host_fingerprint",
                "emulator_boot_observation",
                "screenshot_capture_observation",
                "design_comparison_observation",
            ],
        ),
        matrix_entry(
            C::AndroidAccessibilityValidation,
            dependent,
            emulator,
            &[
                "windows_host_fingerprint",
                "emulator_boot_observation",
                "accessibility_scan_observation",
            ],
        ),
        matrix_entry(
            C::AndroidPerformanceValidation,
            dependent,
            emulator,
            &[
                "windows_host_fingerprint",
                "emulator_boot_observation",
                "startup_timing_observation",
                "memory_profile_observation",
                "frame_timing_observation",
            ],
        ),
        matrix_entry(
            C::AndroidBackgroundExecution,
            dependent,
            emulator,
            &[
                "windows_host_fingerprint",
                "emulator_boot_observation",
                "workmanager_execution_observation",
            ],
        ),
        matrix_entry(
            C::AndroidNativeDeviceCapabilities,
            dependent,
            emulator,
            &[
                "windows_host_fingerprint",
                "emulator_boot_observation",
                "camera_observation",
                "ble_observation",
                "nfc_observation",
                "location_observation",
            ],
        ),
        matrix_entry(
            C::AndroidNetworkIntegration,
            dependent,
            emulator,
            &[
                "windows_host_fingerprint",
                "emulator_boot_observation",
                "api_integration_observation",
            ],
        ),
        matrix_entry(
            C::AndroidAuthentication,
            dependent,
            emulator,
            &[
                "windows_host_fingerprint",
                "emulator_boot_observation",
                "auth_flow_observation",
            ],
        ),
        matrix_entry(
            C::AndroidPackaging,
            dependent,
            build,
            &[
                "windows_host_fingerprint",
                "bundle_production_observation",
                "asset_pack_observation",
            ],
        ),
        matrix_entry(
            C::AndroidArtifactInspection,
            dependent,
            build,
            &[
                "windows_host_fingerprint",
                "apk_inspection_observation",
                "aab_inspection_observation",
            ],
        ),
        matrix_entry(
            C::AndroidSigningInspection,
            dependent,
            build,
            &[
                "windows_host_fingerprint",
                "signing_config_observation",
                "certificate_fingerprint_observation",
            ],
        ),
        matrix_entry(
            C::AndroidReleaseValidation,
            dependent,
            build,
            &[
                "windows_host_fingerprint",
                "lint_observation",
                "quality_gate_observation",
                "performance_gate_observation",
            ],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_domain::environment::environment_fingerprint;

    fn environment_record() -> EnvironmentCapabilityRecord {
        let mut record = EnvironmentCapabilityRecord {
            environment_id: "env-1".to_string(),
            host_platform: HOST_PLATFORM.to_string(),
            host_architecture: HOST_ARCHITECTURE.to_string(),
            target_platform: ANDROID.to_string(),
            target_architecture: vec!["x86_64".to_string()],
            shell: "cmd.exe".to_string(),
            environment_fingerprint: environment_fingerprint(&[], &[("host", "windows")]),
            runtime_validation_available: CapabilityState::Repairable,
            cross_compilation_available: CapabilityState::Repairable,
            ..EnvironmentCapabilityRecord::default()
        };
        record.capability_results.insert(
            CapabilityId::AndroidBuildToolchain.as_str().to_string(),
            CapabilityState::Available,
        );
        record
    }

    fn build_toolchain() -> CapabilitySet {
        CapabilitySet::from_entries([(
            CapabilityId::AndroidBuildToolchain,
            CapabilityState::Available,
        )])
    }

    fn leased_environment(record: &EnvironmentCapabilityRecord) -> ValidationEnvironment {
        ValidationEnvironment {
            environment_id: "validation-1".to_string(),
            platform: record.target_platform.clone(),
            architecture: "x86_64".to_string(),
            runtime: "emulator".to_string(),
            fingerprint: record.environment_fingerprint.clone(),
            health: CapabilityState::Available,
            lease: Some(ValidationLease {
                lease_id: "lease-1".to_string(),
                holder: "task-1".to_string(),
                fencing_epoch: 7,
            }),
            ..ValidationEnvironment::default()
        }
    }

    // -- fixture A: validation environment absent ------------------------

    #[test]
    fn a_runtime_validation_without_a_lease_is_blocked_with_both_lists() {
        let record = environment_record();
        let decision = CrossCompilationAuthority::admit(
            BuildOperation::RuntimeValidation,
            &record,
            &build_toolchain(),
            None,
        );
        assert!(!decision.is_admitted());
        let node = decision.blocked_node().expect("the decision is blocked");
        assert!(!node.can_continue.is_empty());
        assert!(!node.cannot_continue.is_empty());
        assert!(
            node.cannot_continue
                .iter()
                .any(|item| item.contains("runtime"))
        );
        assert_eq!(
            node.resume_condition,
            "matching validation environment available"
        );
        assert_ne!(node.state, CapabilityState::Available);
        let rendered = node.render();
        assert!(rendered.contains("Can continue:"), "{rendered}");
        assert!(rendered.contains("Cannot continue:"), "{rendered}");
    }

    #[test]
    fn the_absence_of_a_lease_is_never_a_simulated_pass() {
        let record = environment_record();
        let state = NativeRuntimeValidationAuthority::classify(&record, None, true);
        assert_eq!(state, CapabilityState::UserRequired);
        let decision = NativeRuntimeValidationAuthority::admit(&record, None, true);
        assert!(!decision.is_admitted());
    }

    #[test]
    fn a_mismatched_environment_is_not_admitted_even_with_a_lease() {
        let record = environment_record();
        let mut environment = leased_environment(&record);
        environment.architecture = "arm64-v8a".to_string();
        let decision = CrossCompilationAuthority::admit(
            BuildOperation::RuntimeValidation,
            &record,
            &build_toolchain(),
            Some(&environment),
        );
        assert!(!decision.is_admitted());
        environment.architecture = "x86_64".to_string();
        environment.platform = WINDOWS.to_string();
        let decision = CrossCompilationAuthority::admit(
            BuildOperation::RuntimeValidation,
            &record,
            &build_toolchain(),
            Some(&environment),
        );
        assert!(
            !decision.is_admitted(),
            "another platform's lease is not a match"
        );
    }

    #[test]
    fn a_matching_leased_environment_admits_target_evidence_only() {
        let record = environment_record();
        let environment = leased_environment(&record);
        let decision = CrossCompilationAuthority::admit(
            BuildOperation::RuntimeValidation,
            &record,
            &build_toolchain(),
            Some(&environment),
        );
        assert!(decision.is_admitted());
        if let AdmissionDecision::Admitted { evidence_scope, .. } = decision {
            assert_eq!(evidence_scope, ObservationScope::Target);
        }
        // Without a lease, the same environment admits nothing.
        let mut unleased = environment;
        unleased.lease = None;
        assert!(
            !CrossCompilationAuthority::admit(
                BuildOperation::RuntimeValidation,
                &record,
                &build_toolchain(),
                Some(&unleased),
            )
            .is_admitted()
        );
    }

    #[test]
    fn the_native_gate_is_available_only_with_a_lease_and_bound_evidence() {
        let record = environment_record();
        let environment = leased_environment(&record);
        assert_eq!(
            NativeRuntimeValidationAuthority::classify(&record, Some(&environment), false),
            CapabilityState::Repairable
        );
        assert_eq!(
            NativeRuntimeValidationAuthority::classify(&record, Some(&environment), true),
            CapabilityState::Available
        );
    }

    // -- target build ----------------------------------------------------

    #[test]
    fn a_target_build_is_admitted_on_a_proven_toolchain_as_host_evidence() {
        let record = environment_record();
        let decision = CrossCompilationAuthority::admit(
            BuildOperation::TargetBuild,
            &record,
            &build_toolchain(),
            None,
        );
        assert!(decision.is_admitted());
        if let AdmissionDecision::Admitted { evidence_scope, .. } = decision {
            assert_eq!(
                evidence_scope,
                ObservationScope::Host,
                "a target build is artifact production, not target validation"
            );
        }
    }

    #[test]
    fn a_target_build_without_a_proven_toolchain_is_blocked() {
        let mut record = environment_record();
        record.cross_compilation_available = CapabilityState::Unavailable;
        let decision = CrossCompilationAuthority::admit(
            BuildOperation::TargetBuild,
            &record,
            &build_toolchain(),
            Some(&leased_environment(&record)),
        );
        assert!(!decision.is_admitted());
        // A leased runtime does not make the build admissible: operations
        // are separate gates.
        assert_eq!(
            decision.blocked_node().map(|node| node.state),
            Some(CapabilityState::Unavailable)
        );
    }

    #[test]
    fn a_record_for_an_undeclared_target_is_rejected() {
        let mut record = environment_record();
        record.target_platform = "linux".to_string();
        let decision = CrossCompilationAuthority::admit(
            BuildOperation::TargetBuild,
            &record,
            &build_toolchain(),
            None,
        );
        assert!(matches!(decision, AdmissionDecision::Rejected { .. }));
        assert_eq!(
            resolve_target_platform("linux"),
            Err(EnvironmentDefect::TargetNotDeclared)
        );
    }

    // -- fixture B: build without runtime --------------------------------

    #[test]
    fn a_verified_artifact_without_runtime_is_supported_with_environment_requirements() {
        let record = environment_record();
        let mut state = FourStateObservation::unobserved(&record);
        state.artifact_build = BuildGateResult::Verified;
        state.runtime_state = BuildGateResult::Unverified;
        assert_eq!(
            state.aggregate_status(),
            CapabilityStatus::SupportedWithEnvironmentRequirements,
            "never SUPPORTED without target runtime validation"
        );
        assert!(state.invariant_holds());

        state.validation_platform = Some(ANDROID.to_string());
        state.runtime_state = BuildGateResult::Verified;
        state.certification = BuildGateResult::Verified;
        assert_eq!(state.aggregate_status(), CapabilityStatus::Supported);
    }

    #[test]
    fn certification_cannot_outrun_runtime_validation() {
        let record = environment_record();
        let mut state = FourStateObservation::unobserved(&record);
        state.artifact_build = BuildGateResult::Verified;
        state.certification = BuildGateResult::Verified;
        assert!(!state.invariant_holds());
        assert_eq!(
            state.invariant_defect(),
            Some("certification was claimed before runtime validation")
        );
        assert_ne!(state.aggregate_status(), CapabilityStatus::Supported);
    }

    #[test]
    fn the_gate_chain_admits_each_stage_only_after_the_previous_one() {
        let record = environment_record();
        let environment = leased_environment(&record);
        let mut chain = GateChain::default();
        assert_eq!(chain.next_stage(), Some(BuildGateStage::Compile));
        assert!(!chain.may_advance_to(BuildGateStage::RuntimeValidation));
        assert!(!chain.runtime_admitted(Some(&environment)));

        chain = GateChain::new(vec![
            verified(BuildGateStage::Compile, HOST_PLATFORM),
            verified(BuildGateStage::TargetBuild, HOST_PLATFORM),
            verified(BuildGateStage::Bundle, HOST_PLATFORM),
            verified(BuildGateStage::ArtifactInspection, HOST_PLATFORM),
        ]);
        assert_eq!(chain.next_stage(), Some(BuildGateStage::Install));
        assert!(chain.may_advance_to(BuildGateStage::Install));
        assert!(chain.artifact_without_runtime());
        assert!(chain.runtime_admitted(Some(&environment)));
        assert!(!chain.runtime_admitted(None), "no lease, no runtime stages");
    }

    fn verified(stage: BuildGateStage, platform: &str) -> BuildGateRecord {
        BuildGateRecord::new(
            format!("gate-{}", stage.as_str()),
            stage,
            platform,
            "env-1",
            "rev-1",
        )
        .with_result(
            "operation-1",
            vec![format!("evidence-{}", stage.as_str())],
            BuildGateResult::Verified,
        )
    }

    #[test]
    fn a_verified_gate_without_evidence_is_a_defect() {
        let mut gate = verified(BuildGateStage::Compile, HOST_PLATFORM);
        gate.evidence_ids.clear();
        gate.recorded_at = "2026-12-17T00:00:00Z".to_string();
        assert_eq!(gate.validate(), Err(GateDefect::VerifiedWithoutEvidence));
        assert_eq!(
            GateDefect::VerifiedWithoutEvidence.code(),
            "GATE_VERIFIED_WITHOUT_EVIDENCE"
        );
        let mut valid = verified(BuildGateStage::Compile, HOST_PLATFORM);
        valid.recorded_at = "2026-12-17T00:00:00Z".to_string();
        assert_eq!(valid.validate(), Ok(()));
    }

    #[test]
    fn a_runtime_stage_recorded_against_the_host_is_a_defect_for_an_android_target() {
        let mut gate = verified(BuildGateStage::Launch, HOST_PLATFORM);
        gate.recorded_at = "2026-12-17T00:00:00Z".to_string();
        assert_eq!(gate.validate(), Ok(()));
        assert_eq!(
            gate.validate_for_target(ANDROID),
            Err(GateDefect::RuntimeStageOnHost)
        );
        // The Windows self-build lane validates on the Windows host, so the
        // same record is legitimate there.
        assert_eq!(gate.validate_for_target(WINDOWS), Ok(()));
        let mut target = verified(BuildGateStage::Launch, ANDROID);
        target.recorded_at = "2026-12-17T00:00:00Z".to_string();
        assert_eq!(target.validate_for_target(ANDROID), Ok(()));
    }

    // -- fixture C: fake completion --------------------------------------

    #[test]
    fn a_model_claim_without_target_observation_is_durably_rejected() {
        let claim = RuntimeClaim {
            source: ClaimSource::Model,
            lane: RuntimeLane::AndroidRuntime,
            statement: "Android runtime tests passed".to_string(),
            cited_evidence: Vec::new(),
        };
        let host_only = vec![verified(BuildGateStage::ArtifactInspection, HOST_PLATFORM)];
        let rejection = evaluate_runtime_claim(&claim, &host_only, BuildGateResult::Unverified)
            .expect_err("the claim is rejected");
        assert_eq!(rejection.code(), "CLAIM_RUNTIME_UNVERIFIED");
        assert_eq!(rejection.claim.statement, "Android runtime tests passed");
        assert!(!rejection.missing_evidence.is_empty());

        // Even with a verified runtime state, host evidence alone is not target
        // evidence.
        let rejection = evaluate_runtime_claim(&claim, &host_only, BuildGateResult::Verified)
            .expect_err("host evidence cannot support a target claim");
        assert_eq!(rejection.code(), "CLAIM_HOST_EVIDENCE_ONLY");
    }

    #[test]
    fn a_claim_backed_by_a_target_gate_is_accepted() {
        let claim = RuntimeClaim {
            source: ClaimSource::Worker,
            lane: RuntimeLane::AndroidRuntime,
            statement: "the main flow ran".to_string(),
            cited_evidence: vec!["evidence-launch".to_string()],
        };
        let gates = vec![verified(BuildGateStage::Launch, ANDROID)];
        assert_eq!(
            evaluate_runtime_claim(&claim, &gates, BuildGateResult::Verified),
            Ok(())
        );
    }

    // -- fixture D: stale target evidence --------------------------------

    #[test]
    fn a_binding_change_invalidates_target_evidence() {
        let binding = EvidenceBinding {
            source_revision: "rev-1".to_string(),
            toolchain_identity: "lock-1".to_string(),
            environment_fingerprint: "0123456789abcdef".to_string(),
            target_platform: ANDROID.to_string(),
        };
        assert_eq!(
            revalidate_evidence(&binding, &binding),
            EvidenceValidity::Current
        );
        for (current, expected) in [
            (
                EvidenceBinding {
                    source_revision: "rev-2".to_string(),
                    ..binding.clone()
                },
                BindingChange::SourceRevision,
            ),
            (
                EvidenceBinding {
                    toolchain_identity: "lock-2".to_string(),
                    ..binding.clone()
                },
                BindingChange::ToolchainIdentity,
            ),
            (
                EvidenceBinding {
                    environment_fingerprint: "fedcba9876543210".to_string(),
                    ..binding.clone()
                },
                BindingChange::EnvironmentFingerprint,
            ),
            (
                EvidenceBinding {
                    target_platform: WINDOWS.to_string(),
                    ..binding.clone()
                },
                BindingChange::TargetPlatform,
            ),
        ] {
            match revalidate_evidence(&binding, &current) {
                EvidenceValidity::Invalidated { changes } => {
                    assert_eq!(changes, vec![expected]);
                }
                EvidenceValidity::Current => panic!("{expected:?} must invalidate the evidence"),
            }
        }
    }

    #[test]
    fn the_runtime_lanes_are_the_declared_targets_only() {
        assert_eq!(
            RuntimeLane::of_target("Android"),
            Some(RuntimeLane::AndroidRuntime)
        );
        assert_eq!(
            RuntimeLane::of_target("Windows"),
            Some(RuntimeLane::WindowsRuntime)
        );
        assert_eq!(RuntimeLane::of_target("ios"), None);
        assert_eq!(RuntimeLane::AndroidRuntime.as_str(), "ANDROID_RUNTIME");
        assert_eq!(RuntimeLane::WindowsRuntime.as_str(), "WINDOWS_RUNTIME");
        assert_eq!(BuildOperation::TargetBuild.as_str(), "TARGET_BUILD");
        assert_eq!(
            BuildOperation::RuntimeValidation.as_str(),
            "RUNTIME_VALIDATION"
        );
    }

    // -- the platform capability matrix ----------------------------------

    #[test]
    fn the_matrix_is_exactly_the_closed_twenty_four_capability_ids() {
        let matrix = platform_capability_matrix();
        assert_eq!(matrix.len(), CapabilityId::ALL.len());
        let ids: Vec<CapabilityId> = matrix.iter().map(|entry| entry.capability_id).collect();
        assert_eq!(ids, CapabilityId::ALL.to_vec());
        for entry in &matrix {
            assert_eq!(entry.validate(), Ok(()), "{entry:?}");
            assert_eq!(entry.host_platform, HOST_PLATFORM);
            assert_eq!(entry.matrix_version, PLATFORM_MATRIX_VERSION);
        }
    }

    #[test]
    fn host_tool_observation_is_the_only_available_row() {
        let matrix = platform_capability_matrix();
        let available: Vec<CapabilityId> = matrix
            .iter()
            .filter(|entry| entry.expected_result == ExpectedResult::Available)
            .map(|entry| entry.capability_id)
            .collect();
        assert_eq!(available, vec![CapabilityId::HostToolObservation]);
        assert!(
            matrix
                .iter()
                .all(|entry| entry.expected_result != ExpectedResult::UnavailableByPlatform),
            "the matrix never hard-codes a capability as unavailable on the host"
        );
    }

    #[test]
    fn every_emulator_capability_is_environment_dependent_with_emulator_evidence() {
        let matrix = platform_capability_matrix();
        for entry in matrix.iter().filter(|entry| {
            entry.capability_id.evidence_source()
                == nirman_domain::capability::CapabilityEvidenceSource::EmulatorObservation
        }) {
            assert!(entry.is_environment_dependent(), "{entry:?}");
            assert!(
                entry
                    .evidence_requirements
                    .iter()
                    .any(|requirement| requirement == "emulator_boot_observation"),
                "{} must require a boot observation",
                entry.capability_id
            );
        }
    }

    #[test]
    fn the_expected_result_tokens_are_the_canonical_ones() {
        assert_eq!(ExpectedResult::Available.as_str(), "available");
        assert_eq!(
            ExpectedResult::EnvironmentDependent.as_str(),
            "environment_dependent"
        );
        assert_eq!(
            ExpectedResult::UnavailableByPlatform.as_str(),
            "unavailable_by_platform"
        );
        let mut entry = platform_capability_matrix()
            .into_iter()
            .next()
            .expect("the matrix is not empty");
        entry.matrix_version = 0;
        assert_eq!(
            entry.validate(),
            Err(GateDefect::EmptyField("matrixVersion"))
        );
    }
}
