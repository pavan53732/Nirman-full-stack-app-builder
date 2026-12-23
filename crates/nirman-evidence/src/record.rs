//! The canonical `EvidenceRecord` (nirman-schemas.md §2.19; TA §23.3) and its
//! capture-time validation.
//!
//! An evidence record is data. It carries no authority by itself: the
//! `EvidenceAuthority` in [`crate::graph::EvidenceGraph`] decides freshness,
//! invalidation, and completion support. A record can never be created
//! without a non-empty observation source event id.

use std::error::Error;
use std::fmt;

use nirman_domain::ids::{ArtifactId, CheckpointId, EvidenceId, PreviewId, TaskId};

use crate::dependency::{EvidenceDependencyId, InvalidationReason};

/// Freshness of an evidence record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EvidenceFreshness {
    /// Bound to the current revision and dependencies.
    Current,
    /// A dependency changed after the record was produced.
    Stale,
    /// Deterministically superseded or invalidated.
    Invalidated,
}

impl fmt::Display for EvidenceFreshness {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Current => "CURRENT",
            Self::Stale => "STALE",
            Self::Invalidated => "INVALIDATED",
        })
    }
}

/// The canonical `type` field of an `EvidenceRecord`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EvidenceType {
    /// A command execution result.
    CommandResult,
    /// A test report.
    TestReport,
    /// A build artifact observation.
    BuildArtifact,
    /// A screenshot or visual observation.
    Screenshot,
    /// A device or emulator result.
    DeviceResult,
    /// A security scan.
    SecurityScan,
    /// A dependency scan.
    DependencyScan,
    /// A review finding.
    ReviewFinding,
    /// A user approval.
    UserApproval,
    /// An environment diagnostic.
    EnvironmentDiagnostic,
}

impl EvidenceType {
    /// Every evidence type, in canonical order.
    ///
    /// The nine ledger kinds of TA §23.3 and M19 are the first nine entries;
    /// `DependencyScan` is the tenth kind TA §23.3 lists beside them.
    pub const ALL: [Self; 10] = [
        Self::CommandResult,
        Self::TestReport,
        Self::BuildArtifact,
        Self::Screenshot,
        Self::DeviceResult,
        Self::SecurityScan,
        Self::DependencyScan,
        Self::ReviewFinding,
        Self::UserApproval,
        Self::EnvironmentDiagnostic,
    ];

    /// The stable lowercase token for this type.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CommandResult => "command-result",
            Self::TestReport => "test-report",
            Self::BuildArtifact => "build-artifact",
            Self::Screenshot => "screenshot",
            Self::DeviceResult => "device-result",
            Self::SecurityScan => "security-scan",
            Self::DependencyScan => "dependency-scan",
            Self::ReviewFinding => "review-finding",
            Self::UserApproval => "user-approval",
            Self::EnvironmentDiagnostic => "environment-diagnostic",
        }
    }

    /// The observation subjects TA §23.3 requires of this evidence type.
    ///
    /// TA §23.3: "`artifactId`, `previewRevisionId`, `deviceIdentity`, and
    /// `toolchainLockId` are null only when the evidence type has no such
    /// subject; a build, install, device, or preview observation without them
    /// is rejected at capture." A build artifact is a build observation and
    /// carries its artifact and toolchain identity, a device result is a
    /// device observation and carries its device identity, and a screenshot
    /// is a preview observation and carries its preview revision. Every other
    /// type has no such subject.
    pub const fn required_subjects(self) -> &'static [EvidenceSubject] {
        match self {
            Self::BuildArtifact => &[EvidenceSubject::Artifact, EvidenceSubject::Toolchain],
            Self::DeviceResult => &[EvidenceSubject::Device],
            Self::Screenshot => &[EvidenceSubject::Preview],
            _ => &[],
        }
    }
}

/// One observation-subject field of the canonical `EvidenceRecord`.
///
/// This is the closed four-field set of TA §23.3: `artifactId`,
/// `previewRevisionId`, `deviceIdentity`, and `toolchainLockId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EvidenceSubject {
    /// Canonical `artifactId`.
    Artifact,
    /// Canonical `previewRevisionId`.
    Preview,
    /// Canonical `deviceIdentity`.
    Device,
    /// Canonical `toolchainLockId`.
    Toolchain,
}

impl EvidenceSubject {
    /// The canonical field name written by nirman-schemas.md §2.19.
    pub const fn field_name(self) -> &'static str {
        match self {
            Self::Artifact => "artifactId",
            Self::Preview => "previewRevisionId",
            Self::Device => "deviceIdentity",
            Self::Toolchain => "toolchainLockId",
        }
    }
}

impl fmt::Display for EvidenceSubject {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.field_name())
    }
}

impl fmt::Display for EvidenceType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The canonical `command or source` field.
///
/// The schema names a union without fixing a separator, so it is modelled as
/// a two-variant enum rather than a renamed scalar.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CommandOrSource {
    /// A command whose output was observed.
    Command(String),
    /// A source location or source artifact that was observed.
    Source(String),
}

impl CommandOrSource {
    /// An observed command.
    pub fn command(value: impl Into<String>) -> Self {
        Self::Command(value.into())
    }

    /// An observed source.
    pub fn source(value: impl Into<String>) -> Self {
        Self::Source(value.into())
    }

    /// The observed value.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Command(value) | Self::Source(value) => value,
        }
    }

    /// Whether the observed value is empty or only whitespace.
    pub fn is_empty(&self) -> bool {
        self.as_str().trim().is_empty()
    }
}

impl fmt::Display for CommandOrSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The canonical `result` field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EvidenceResult {
    /// The observation passed its assertion.
    Passed,
    /// The observation failed its assertion.
    Failed,
    /// The observation was inconclusive.
    Inconclusive,
    /// The observation could not be completed.
    Error,
}

impl EvidenceResult {
    /// The stable uppercase token for this result.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "PASSED",
            Self::Failed => "FAILED",
            Self::Inconclusive => "INCONCLUSIVE",
            Self::Error => "ERROR",
        }
    }
}

impl fmt::Display for EvidenceResult {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The canonical `reproducibilityStatus` field.
///
/// The value set is build spec §5.7.2 `ReproducibilityLevel`:
/// `UNKNOWN | INPUTS_RECORDED | REBUILD_MATCHED | BIT_FOR_BIT_VERIFIED |
/// NOT_REPRODUCIBLE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReproducibilityStatus {
    /// Reproducibility has not been assessed.
    Unknown,
    /// Inputs were recorded but no rebuild was compared.
    InputsRecorded,
    /// A rebuild matched the recorded artifact.
    RebuildMatched,
    /// A rebuild matched bit for bit.
    BitForBitVerified,
    /// The observation is known not to be reproducible.
    NotReproducible,
}

impl ReproducibilityStatus {
    /// The canonical `ReproducibilityLevel` token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "UNKNOWN",
            Self::InputsRecorded => "INPUTS_RECORDED",
            Self::RebuildMatched => "REBUILD_MATCHED",
            Self::BitForBitVerified => "BIT_FOR_BIT_VERIFIED",
            Self::NotReproducible => "NOT_REPRODUCIBLE",
        }
    }
}

impl fmt::Display for ReproducibilityStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// How the observation behind an evidence record was produced.
///
/// This is an implementation-detail classification, not a canonical schema
/// name: nirman-schemas.md §2.19 `EvidenceRecord` has no provenance field, so
/// the evidence authority tracks the class beside the immutable record.
///
/// The default is the safe class. Anything that does not explicitly declare a
/// runtime observation is treated as [`EvidenceProvenance::ModelAuthored`]
/// and cannot support completion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum EvidenceProvenance {
    /// The record rests on a runtime observation.
    Observed,
    /// A model or worker asserted the record without an observation.
    #[default]
    ModelAuthored,
}

impl EvidenceProvenance {
    /// The stable lowercase token for this class.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Observed => "observed",
            Self::ModelAuthored => "model-authored",
        }
    }
}

impl fmt::Display for EvidenceProvenance {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// One immutable evidence record, field for field with nirman-schemas.md
/// §2.19.
///
/// The first twelve fields describe the observation; the remaining sixteen
/// are the identity and dependency fields of build spec §5.7.4. Corrections
/// create a new record that supersedes this one; a record is never edited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceRecord {
    /// Canonical `evidenceId`.
    pub evidence_id: EvidenceId,
    /// Canonical `taskId`.
    pub task_id: TaskId,
    /// Canonical `nodeId`.
    pub node_id: String,
    /// Canonical `type` (written `r#type` because `type` is a Rust keyword).
    pub r#type: EvidenceType,
    /// Canonical `command or source`.
    pub command_or_source: CommandOrSource,
    /// Canonical `inputsHash`.
    pub inputs_hash: String,
    /// Canonical `outputPath`.
    pub output_path: Option<String>,
    /// Canonical `result`.
    pub result: EvidenceResult,
    /// Canonical `exitCode`.
    pub exit_code: Option<i32>,
    /// Canonical `artifactReferences`.
    pub artifact_references: Vec<String>,
    /// Canonical `capturedAt`, in milliseconds since the Unix epoch.
    pub captured_at: u64,
    /// Canonical `reproducibilityStatus`.
    pub reproducibility_status: ReproducibilityStatus,
    /// Canonical `sourceEventId`: the observation this record rests on.
    pub source_event_id: String,
    /// Canonical `operationId`.
    pub operation_id: String,
    /// Canonical `sessionId`.
    pub session_id: String,
    /// Canonical `projectRevision`.
    pub project_revision: String,
    /// Canonical `checkpointId`.
    pub checkpoint_id: Option<CheckpointId>,
    /// Canonical `artifactId`.
    pub artifact_id: Option<ArtifactId>,
    /// Canonical `previewRevisionId`.
    pub preview_revision_id: Option<PreviewId>,
    /// Canonical `deviceIdentity`.
    pub device_identity: Option<String>,
    /// Canonical `toolchainLockId`.
    pub toolchain_lock_id: Option<String>,
    /// Canonical `environmentIdentityId`.
    pub environment_identity_id: Option<String>,
    /// Canonical `validationPolicyVersion`.
    pub validation_policy_version: String,
    /// Canonical `freshnessInterval`, in milliseconds.
    pub freshness_interval: Option<u64>,
    /// Canonical `dependencyIds`, each resolving an `EvidenceDependency`.
    pub dependency_ids: Vec<EvidenceDependencyId>,
    /// Canonical `supersedes`.
    pub supersedes: Option<EvidenceId>,
    /// Canonical `supersededBy`.
    pub superseded_by: Option<EvidenceId>,
    /// Canonical `invalidationReason`, written only by the evidence authority.
    pub invalidation_reason: Option<InvalidationReason>,
}

/// The mandatory identity fields of BS §5.7.4 and TA §23.3.
///
/// Every evidence node MUST record its source event, operation, session,
/// project revision, validation-policy version, and inputs hash. These are
/// canonical fields of `EvidenceRecord` (nirman-schemas.md §2.19), not
/// annotations kept beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceCaptureContext {
    /// Canonical `sourceEventId`: the observation this record rests on.
    pub source_event_id: String,
    /// Canonical `operationId`.
    pub operation_id: String,
    /// Canonical `sessionId`.
    pub session_id: String,
    /// Canonical `projectRevision`.
    pub project_revision: String,
    /// Canonical `validationPolicyVersion`.
    pub validation_policy_version: String,
    /// Canonical `inputsHash`.
    pub inputs_hash: String,
}

impl EvidenceCaptureContext {
    /// The mandatory identity of one captured observation.
    pub fn new(
        source_event_id: impl Into<String>,
        operation_id: impl Into<String>,
        session_id: impl Into<String>,
        project_revision: impl Into<String>,
        validation_policy_version: impl Into<String>,
        inputs_hash: impl Into<String>,
    ) -> Self {
        Self {
            source_event_id: source_event_id.into(),
            operation_id: operation_id.into(),
            session_id: session_id.into(),
            project_revision: project_revision.into(),
            validation_policy_version: validation_policy_version.into(),
            inputs_hash: inputs_hash.into(),
        }
    }
}

impl EvidenceRecord {
    /// Capture a record from a real observation.
    ///
    /// The observation source event id and every mandatory identity field of
    /// BS §5.7.4 are required and must not be empty: a model or worker claim
    /// without an observation cannot create a record that the evidence
    /// authority will accept as `Current`.
    ///
    /// # Errors
    ///
    /// Returns [`EvidenceCaptureError::EmptyObservationSource`] when the
    /// source event id is empty or whitespace,
    /// [`EvidenceCaptureError::EmptyCommandOrSource`] when the observed
    /// command or source is empty or whitespace, and a distinct
    /// [`EvidenceCaptureError`] variant for each empty mandatory identity
    /// field.
    pub fn from_observation(
        evidence_id: EvidenceId,
        task_id: TaskId,
        node_id: impl Into<String>,
        evidence_type: EvidenceType,
        command_or_source: CommandOrSource,
        result: EvidenceResult,
        context: EvidenceCaptureContext,
    ) -> Result<Self, EvidenceCaptureError> {
        let record = Self {
            evidence_id,
            task_id,
            node_id: node_id.into(),
            r#type: evidence_type,
            command_or_source,
            inputs_hash: context.inputs_hash,
            output_path: None,
            result,
            exit_code: None,
            artifact_references: Vec::new(),
            captured_at: 0,
            reproducibility_status: ReproducibilityStatus::Unknown,
            source_event_id: context.source_event_id,
            operation_id: context.operation_id,
            session_id: context.session_id,
            project_revision: context.project_revision,
            checkpoint_id: None,
            artifact_id: None,
            preview_revision_id: None,
            device_identity: None,
            toolchain_lock_id: None,
            environment_identity_id: None,
            validation_policy_version: context.validation_policy_version,
            freshness_interval: None,
            dependency_ids: Vec::new(),
            supersedes: None,
            superseded_by: None,
            invalidation_reason: None,
        };
        record.validate()?;
        Ok(record)
    }

    /// Re-check the capture invariants after fields were set.
    ///
    /// # Errors
    ///
    /// Returns a distinct [`EvidenceCaptureError`] for each empty or
    /// whitespace-only mandatory field: the observation source, the observed
    /// command or source, the inputs hash, operation id, session id, project
    /// revision, and validation policy version.
    pub fn validate(&self) -> Result<(), EvidenceCaptureError> {
        if self.source_event_id.trim().is_empty() {
            return Err(EvidenceCaptureError::EmptyObservationSource);
        }
        if self.command_or_source.is_empty() {
            return Err(EvidenceCaptureError::EmptyCommandOrSource);
        }
        if self.inputs_hash.trim().is_empty() {
            return Err(EvidenceCaptureError::EmptyInputsHash);
        }
        if self.operation_id.trim().is_empty() {
            return Err(EvidenceCaptureError::EmptyOperationId);
        }
        if self.session_id.trim().is_empty() {
            return Err(EvidenceCaptureError::EmptySessionId);
        }
        if self.project_revision.trim().is_empty() {
            return Err(EvidenceCaptureError::EmptyProjectRevision);
        }
        if self.validation_policy_version.trim().is_empty() {
            return Err(EvidenceCaptureError::EmptyValidationPolicyVersion);
        }
        Ok(())
    }

    /// The observation subjects TA §23.3 requires of this record's type but
    /// that the record does not carry.
    ///
    /// A subject field is missing when it is `None` or an empty string. The
    /// evidence authority rejects a subject-bearing observation with a
    /// non-empty result at admission.
    pub fn missing_subjects(&self) -> Vec<EvidenceSubject> {
        self.r#type
            .required_subjects()
            .iter()
            .copied()
            .filter(|subject| match subject {
                EvidenceSubject::Artifact => self.artifact_id.is_none(),
                EvidenceSubject::Preview => self.preview_revision_id.is_none(),
                EvidenceSubject::Device => self
                    .device_identity
                    .as_deref()
                    .is_none_or(|identity| identity.trim().is_empty()),
                EvidenceSubject::Toolchain => self
                    .toolchain_lock_id
                    .as_deref()
                    .is_none_or(|identity| identity.trim().is_empty()),
            })
            .collect()
    }

    /// Whether a newer record has superseded this one.
    pub fn is_superseded(&self) -> bool {
        self.superseded_by.is_some()
    }

    /// The instant the declared freshness interval expires, in milliseconds
    /// since the Unix epoch.
    ///
    /// `None` when the record declares no `freshnessInterval`; a record
    /// without an interval never expires by time.
    pub fn expires_at_ms(&self) -> Option<u64> {
        self.freshness_interval
            .map(|interval| self.captured_at.saturating_add(interval))
    }

    /// Whether the declared freshness interval has elapsed at `now_ms`.
    ///
    /// The valid window is `[captured_at, captured_at + freshness_interval)`,
    /// so the record is expired exactly at its expiry instant. Evaluation is
    /// pure: the caller supplies `now_ms`, the record never reads a clock.
    pub fn is_expired_at(&self, now_ms: u64) -> bool {
        self.expires_at_ms()
            .is_some_and(|expires_at| now_ms >= expires_at)
    }
}

/// Rejection of a record that lacks a real observation or a mandatory
/// identity field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceCaptureError {
    /// The observation source event id was empty.
    EmptyObservationSource,
    /// The observed command or source was empty.
    EmptyCommandOrSource,
    /// The inputs hash was empty.
    EmptyInputsHash,
    /// The operation id was empty.
    EmptyOperationId,
    /// The session id was empty.
    EmptySessionId,
    /// The project revision was empty.
    EmptyProjectRevision,
    /// The validation policy version was empty.
    EmptyValidationPolicyVersion,
}

impl fmt::Display for EvidenceCaptureError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::EmptyObservationSource => {
                "an evidence record requires a non-empty observation source event id"
            }
            Self::EmptyCommandOrSource => {
                "an evidence record requires a non-empty command or source"
            }
            Self::EmptyInputsHash => "an evidence record requires a non-empty inputs hash",
            Self::EmptyOperationId => "an evidence record requires a non-empty operation id",
            Self::EmptySessionId => "an evidence record requires a non-empty session id",
            Self::EmptyProjectRevision => {
                "an evidence record requires a non-empty project revision"
            }
            Self::EmptyValidationPolicyVersion => {
                "an evidence record requires a non-empty validation policy version"
            }
        })
    }
}

impl Error for EvidenceCaptureError {}
