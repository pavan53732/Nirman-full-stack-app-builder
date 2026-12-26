//! The canonical `BuildGateRecord` of `nirman-schemas.md` §2.112 (owner
//! TA §84.1) and its ten-stage matrix.
//!
//! A gate record is the durable, revision-bound observation that one stage of
//! the build-gate matrix reached a result. It is what a certification decision
//! consumes (TA §84.2): the record carries the evidence ids the result rests
//! on, so a gate result can never be asserted without a bound observation.
//!
//! `result` reuses [`ValidationOutcome`] rather than defining a second
//! five-value vocabulary. TA §84.1 spells the set as
//! `VERIFIED | UNVERIFIED | UNAVAILABLE | USER_REQUIRED | FAILED` and the
//! validation result uses exactly the same five tokens (TA §84.2 invalidates
//! both under the same revision change), so one type keeps them in step.

use nirman_domain::ids::EvidenceId;

use crate::validation::ValidationOutcome;

/// The ten build-gate stages of TA §84.1, in matrix order.
///
/// The order is the document's own order: a later stage is only meaningful
/// after the earlier ones, and certification is the closure stage.
pub const GATE_STAGES: [&str; 10] = [
    "compile",
    "target_build",
    "bundle",
    "artifact_inspection",
    "install",
    "launch",
    "runtime_validation",
    "platform_specific_validation",
    "recovery_validation",
    "certification",
];

/// One stage of the build-gate matrix.
///
/// A closed set: a stage token outside the ten values of TA §84.1 is not
/// representable, so a record can never name a gate the matrix does not have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GateStage {
    /// Source compilation.
    Compile,
    /// A build for the declared target platform.
    TargetBuild,
    /// Bundling into the deliverable form.
    Bundle,
    /// Inspection of the produced artifact.
    ArtifactInspection,
    /// Installation onto the runtime target.
    Install,
    /// Launch of the installed application.
    Launch,
    /// Validation against the running application.
    RuntimeValidation,
    /// A platform-specific validation the host platform adds.
    PlatformSpecificValidation,
    /// Validation of recovery behaviour.
    RecoveryValidation,
    /// The closure stage: the matrix itself is certified.
    Certification,
}

impl GateStage {
    /// Every stage, in matrix order.
    pub const ALL: [Self; 10] = [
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

    /// The canonical token.
    pub const fn as_str(self) -> &'static str {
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

    /// Parse one canonical token. `None` for anything outside the closed set.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|candidate| candidate.as_str() == token)
    }

    /// Every stage, in the required order of BS §79.5.
    pub const ORDER: [Self; 10] = Self::ALL;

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

    /// The position of this stage in matrix order.
    pub const fn index(self) -> usize {
        match self {
            Self::Compile => 0,
            Self::TargetBuild => 1,
            Self::Bundle => 2,
            Self::ArtifactInspection => 3,
            Self::Install => 4,
            Self::Launch => 5,
            Self::RuntimeValidation => 6,
            Self::PlatformSpecificValidation => 7,
            Self::RecoveryValidation => 8,
            Self::Certification => 9,
        }
    }
}

impl std::fmt::Display for GateStage {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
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

/// One canonical `BuildGateRecord` (`nirman-schemas.md` §2.112).
///
/// The nine fields are exactly the schema's list. `task_id` is tracked beside
/// the record rather than inside it: the schema scopes a gate by `revision`
/// and `environment_id`, and the ledger scopes it to the task that declared it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildGateRecord {
    /// `gate_id`
    pub gate_id: String,
    /// `stage`
    pub stage: GateStage,
    /// `platform`
    pub platform: String,
    /// `environment_id`
    pub environment_id: String,
    /// `revision`
    pub revision: String,
    /// `command_or_operation_ref`
    pub command_or_operation_ref: String,
    /// `evidence_ids`
    pub evidence_ids: Vec<EvidenceId>,
    /// `result`
    pub result: ValidationOutcome,
    /// `recorded_at`, in milliseconds since the Unix epoch.
    pub recorded_at: u64,
}

impl BuildGateRecord {
    /// Whether the gate reached `VERIFIED` with at least one bound evidence id.
    ///
    /// This is the only condition under which a stage can contribute to a
    /// `CERTIFIED` decision (TA §84.2: a gate result is only defensible when
    /// bound observations support it).
    pub fn is_verified_with_evidence(&self) -> bool {
        self.result == ValidationOutcome::Verified && !self.evidence_ids.is_empty()
    }

    /// A gate record for one stage, with an unverified result and no evidence.
    pub fn new(
        gate_id: impl Into<String>,
        stage: GateStage,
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
            result: ValidationOutcome::Unverified,
            recorded_at: 0,
        }
    }

    /// Record the operation reference, evidence, and result.
    pub fn with_result(
        mut self,
        command_or_operation_ref: impl Into<String>,
        evidence_ids: Vec<EvidenceId>,
        result: ValidationOutcome,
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
        ] {
            if value.trim().is_empty() {
                return Err(GateDefect::EmptyField(field));
            }
        }
        if self.recorded_at == 0 {
            return Err(GateDefect::EmptyField("recordedAt"));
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
            && self.stage != GateStage::Certification
            && self.platform.eq_ignore_ascii_case("windows")
            && !target_platform.eq_ignore_ascii_case("windows")
        {
            return Err(GateDefect::RuntimeStageOnHost);
        }
        Ok(())
    }

    /// Whether this record is host-platform evidence (BS §79.5).
    pub fn is_host_evidence(&self) -> bool {
        self.stage.is_host_stage()
    }

    /// Whether this record can support target-runtime validation for a lane
    /// whose platform is `platform`: a target stage, `VERIFIED`, with
    /// evidence, on the lane's platform.
    pub fn supports_runtime_on(&self, platform: &str) -> bool {
        self.stage.is_target_stage()
            && self.stage != GateStage::Certification
            && self.result.is_verified()
            && !self.evidence_ids.is_empty()
            && self.platform.eq_ignore_ascii_case(platform)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_matrix_is_the_ten_stages_in_document_order() {
        assert_eq!(GateStage::ALL.len(), 10);
        for (index, stage) in GateStage::ALL.into_iter().enumerate() {
            assert_eq!(stage.index(), index);
            assert_eq!(stage.as_str(), GATE_STAGES[index]);
        }
        assert_eq!(GateStage::ALL[0], GateStage::Compile);
        assert_eq!(GateStage::ALL[9], GateStage::Certification);
    }

    #[test]
    fn every_stage_token_round_trips_and_nothing_else_parses() {
        for stage in GateStage::ALL {
            assert_eq!(GateStage::parse(stage.as_str()), Some(stage));
        }
        for rejected in [
            "",
            "COMPILE",
            "compile ",
            "unit_test",
            "signing",
            "install_launch",
        ] {
            assert_eq!(GateStage::parse(rejected), None, "{rejected:?}");
        }
    }

    #[test]
    fn a_verified_gate_needs_bound_evidence() {
        let mut gate = BuildGateRecord {
            gate_id: "gate-1".to_owned(),
            stage: GateStage::Install,
            platform: "windows".to_owned(),
            environment_id: "env-1".to_owned(),
            revision: "rev-1".to_owned(),
            command_or_operation_ref: "adb install".to_owned(),
            evidence_ids: vec![EvidenceId::new("evidence-1")],
            result: ValidationOutcome::Verified,
            recorded_at: 1_000,
        };
        assert!(gate.is_verified_with_evidence());
        gate.evidence_ids.clear();
        assert!(!gate.is_verified_with_evidence(), "no evidence, no support");
        gate.evidence_ids = vec![EvidenceId::new("evidence-1")];
        gate.result = ValidationOutcome::UserRequired;
        assert!(
            !gate.is_verified_with_evidence(),
            "USER_REQUIRED is not a pass"
        );
    }
}
