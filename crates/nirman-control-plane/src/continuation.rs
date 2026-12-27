//! Durable continuation triggers and specialist-gate handoff records
//! (build spec §27.11; technical architecture §76.1, §76.3; milestone M110).
//!
//! This module is storage and validation only. It composes the existing
//! `RuntimeLoop`, lifecycle-hook, recovery, dependency-health, and promotion
//! contracts; it creates no second scheduler and no authority. A continuation
//! trigger is a durable fact that a *durable event* scheduled the next
//! authorized action. The validations here are the scheduler's refusals:
//!
//! - a worker report, model statement, or UI message is never a continuation
//!   trigger (TA §76.4: no model, worker, or UI message substitutes for
//!   evidence);
//! - the scheduled actions name the trigger's required gate (BS §27.11);
//! - the continuation carries the current task, goal-facing project revision,
//!   checkpoint, worker run, operation capability, correlation and causation
//!   identifiers, policy decision, attempt history, and evidence references
//!   (TA §76.1);
//! - the scheduler never issues a blind retry: the next action identifies new
//!   evidence, a materially different strategy, a changed worker/model
//!   profile, a restored checkpoint, or a changed environment condition
//!   (TA §76.1);
//! - a repeated identical retry is not a new attempt, and reaching
//!   `recoveryAttemptPolicy` forces a strategy transformation instead of a
//!   blind loop and never terminates the goal (BS §27.11; TA §76.2).

use crate::ledger::{
    Ledger, LedgerError, append_event, json_decode_error, json_encode_error, next_sequence,
};
use crate::strategy_history::{ContinuationDecision, RecoveryOutcome};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::fmt;

/// One of the six continuation triggers of build spec §27.11.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContinuationTrigger {
    /// A workspace file was saved.
    WorkspaceFileSaved,
    /// A build completed and produced an observable artifact.
    BuildCompleted,
    /// A failure was observed and captured.
    FailureObserved,
    /// A dependency of the project changed.
    DependencyChanged,
    /// A local preview promotion or declared APK export was requested.
    PromotionOrExportRequested,
    /// The event stream reconnected after a disconnection.
    StreamReconnected,
}

impl ContinuationTrigger {
    /// Every trigger, in build spec §27.11 table order.
    pub const ALL: [Self; 6] = [
        Self::WorkspaceFileSaved,
        Self::BuildCompleted,
        Self::FailureObserved,
        Self::DependencyChanged,
        Self::PromotionOrExportRequested,
        Self::StreamReconnected,
    ];

    /// The canonical build spec §27.11 trigger token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WorkspaceFileSaved => "workspace_file_saved",
            Self::BuildCompleted => "build_completed",
            Self::FailureObserved => "failure_observed",
            Self::DependencyChanged => "dependency_changed",
            Self::PromotionOrExportRequested => "promotion_or_export_requested",
            Self::StreamReconnected => "stream_reconnected",
        }
    }

    /// Parse a canonical trigger token. Nothing else parses.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|trigger| trigger.as_str() == token)
    }

    /// The required gate of the build spec §27.11 table row.
    pub fn required_gate(self) -> ContinuationGate {
        match self {
            Self::WorkspaceFileSaved => ContinuationGate::ChangedFileScopeAndCurrentRevision,
            Self::BuildCompleted => ContinuationGate::BuildObservationAndArtifactIdentity,
            Self::FailureObserved => ContinuationGate::RecoveryAuthorityAndCheckpointLineage,
            Self::DependencyChanged => ContinuationGate::DependencyHealthServiceAndPolicyDecision,
            Self::PromotionOrExportRequested => {
                ContinuationGate::PreviewPromotionGateArtifactSigningAndExportVerification
            }
            Self::StreamReconnected => ContinuationGate::EventContinuityAndProjectionCursor,
        }
    }

    /// Whether a trigger may be recorded without a task identity.
    ///
    /// Only `stream_reconnected` concerns the project's event stream as a
    /// whole; every other trigger continues a specific task.
    pub fn may_omit_task(self) -> bool {
        matches!(self, Self::StreamReconnected)
    }
}

/// The required gate named by the build spec §27.11 trigger table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContinuationGate {
    /// `changed-file scope and current revision`.
    ChangedFileScopeAndCurrentRevision,
    /// `build observation and artifact identity`.
    BuildObservationAndArtifactIdentity,
    /// `RecoveryAuthority and checkpoint lineage`.
    RecoveryAuthorityAndCheckpointLineage,
    /// `DependencyHealthService and policy decision`.
    DependencyHealthServiceAndPolicyDecision,
    /// `PreviewPromotionGate`, artifact authority, signing authority, and
    /// export verification.
    PreviewPromotionGateArtifactSigningAndExportVerification,
    /// Event continuity and projection cursor.
    EventContinuityAndProjectionCursor,
}

impl ContinuationGate {
    /// Every gate.
    pub const ALL: [Self; 6] = [
        Self::ChangedFileScopeAndCurrentRevision,
        Self::BuildObservationAndArtifactIdentity,
        Self::RecoveryAuthorityAndCheckpointLineage,
        Self::DependencyHealthServiceAndPolicyDecision,
        Self::PreviewPromotionGateArtifactSigningAndExportVerification,
        Self::EventContinuityAndProjectionCursor,
    ];

    /// The canonical gate token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ChangedFileScopeAndCurrentRevision => "changed_file_scope_and_current_revision",
            Self::BuildObservationAndArtifactIdentity => "build_observation_and_artifact_identity",
            Self::RecoveryAuthorityAndCheckpointLineage => {
                "recovery_authority_and_checkpoint_lineage"
            }
            Self::DependencyHealthServiceAndPolicyDecision => {
                "dependency_health_service_and_policy_decision"
            }
            Self::PreviewPromotionGateArtifactSigningAndExportVerification => {
                "preview_promotion_gate_artifact_signing_and_export_verification"
            }
            Self::EventContinuityAndProjectionCursor => "event_continuity_and_projection_cursor",
        }
    }
}

/// What produced the trigger. Only a durable event may continue a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContinuationSource {
    /// A committed durable event of the project event stream.
    DurableEvent,
    /// A worker report or handoff message.
    WorkerReport,
    /// A model statement.
    ModelStatement,
    /// A UI message or click.
    UiMessage,
}

impl ContinuationSource {
    /// Every source.
    pub const ALL: [Self; 4] = [
        Self::DurableEvent,
        Self::WorkerReport,
        Self::ModelStatement,
        Self::UiMessage,
    ];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DurableEvent => "durable_event",
            Self::WorkerReport => "worker_report",
            Self::ModelStatement => "model_statement",
            Self::UiMessage => "ui_message",
        }
    }
}

/// The scope of a `promotion_or_export_requested` trigger (BS §27.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromotionScope {
    /// Local Android preview promotion.
    LocalPreviewPromotion,
    /// Declared APK artifact export.
    DeclaredApkExport,
}

impl PromotionScope {
    /// Every scope.
    pub const ALL: [Self; 2] = [Self::LocalPreviewPromotion, Self::DeclaredApkExport];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LocalPreviewPromotion => "local_preview_promotion",
            Self::DeclaredApkExport => "declared_apk_export",
        }
    }
}

/// What the trigger is about: the data each required gate consumes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ContinuationSubject {
    /// A saved workspace revision, with the changed-file scope the
    /// `changed_file_scope_and_current_revision` gate consumes.
    WorkspaceRevision {
        /// The files the saved revision changed.
        #[serde(rename = "changedFileScope")]
        changed_file_scope: Vec<String>,
    },
    /// A completed build observation, with the artifact identity the
    /// `build_observation_and_artifact_identity` gate consumes.
    BuildObservation {
        /// Identity of the artifact the build produced.
        #[serde(rename = "artifactFingerprint")]
        artifact_fingerprint: String,
        /// The build stage that completed.
        #[serde(rename = "buildStage")]
        build_stage: String,
    },
    /// An observed failure, with the stable fingerprint the
    /// `recovery_authority_and_checkpoint_lineage` gate consumes.
    FailureObservation {
        /// Stable failure fingerprint.
        #[serde(rename = "failureFingerprint")]
        failure_fingerprint: String,
        /// Failure family token (kernel `FailureFamily`).
        #[serde(rename = "failureFamily")]
        failure_family: String,
    },
    /// A dependency change, the input of the
    /// `dependency_health_service_and_policy_decision` gate.
    DependencyChange {
        /// Identity of the changed dependency.
        #[serde(rename = "dependencyId")]
        dependency_id: String,
        /// Dependency type token.
        #[serde(rename = "dependencyType")]
        dependency_type: String,
    },
    /// A promotion or export request.
    PromotionRequest {
        /// Local preview promotion or declared APK export.
        scope: PromotionScope,
        /// The preview revision or declared artifact under test.
        #[serde(rename = "candidateRevision")]
        candidate_revision: String,
    },
    /// A stream reconnection, with the projection cursor the
    /// `event_continuity_and_projection_cursor` gate consumes.
    StreamReconnect {
        /// Last durable event sequence the client consumed.
        #[serde(rename = "lastConsumedSequence")]
        last_consumed_sequence: u64,
        /// Projection cursor the client last displayed.
        #[serde(rename = "projectionCursor")]
        projection_cursor: String,
    },
}

impl ContinuationSubject {
    /// The subject kind token.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::WorkspaceRevision { .. } => "workspace_revision",
            Self::BuildObservation { .. } => "build_observation",
            Self::FailureObservation { .. } => "failure_observation",
            Self::DependencyChange { .. } => "dependency_change",
            Self::PromotionRequest { .. } => "promotion_request",
            Self::StreamReconnect { .. } => "stream_reconnect",
        }
    }

    /// The trigger this subject belongs to.
    pub fn trigger(&self) -> ContinuationTrigger {
        match self {
            Self::WorkspaceRevision { .. } => ContinuationTrigger::WorkspaceFileSaved,
            Self::BuildObservation { .. } => ContinuationTrigger::BuildCompleted,
            Self::FailureObservation { .. } => ContinuationTrigger::FailureObserved,
            Self::DependencyChange { .. } => ContinuationTrigger::DependencyChanged,
            Self::PromotionRequest { .. } => ContinuationTrigger::PromotionOrExportRequested,
            Self::StreamReconnect { .. } => ContinuationTrigger::StreamReconnected,
        }
    }

    /// The failure fingerprint of a failure observation, when this subject is
    /// one.
    pub fn failure_fingerprint(&self) -> Option<&str> {
        match self {
            Self::FailureObservation {
                failure_fingerprint,
                ..
            } => Some(failure_fingerprint.as_str()),
            _ => None,
        }
    }
}

/// Why the scheduled next action is not a blind retry (TA §76.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ContinuationBasis {
    /// The action is grounded in evidence that did not exist before.
    NewEvidence {
        /// The evidence references, all of which must also appear in the
        /// record's `evidence_refs`.
        #[serde(rename = "evidenceRefs")]
        evidence_refs: Vec<String>,
    },
    /// The action applies a strategy that materially differs from every
    /// unresolved strategy in the attempt history.
    MateriallyDifferentStrategy {
        /// Strategy fingerprint of the new attempt.
        #[serde(rename = "strategyFingerprint")]
        strategy_fingerprint: String,
    },
    /// The action runs under a different worker role or model profile.
    ChangedWorkerProfile {
        /// Worker role of the next action.
        #[serde(rename = "workerRole")]
        worker_role: String,
        /// Model profile of the next action.
        #[serde(rename = "modelProfile")]
        model_profile: String,
    },
    /// The action resumes from a restored checkpoint.
    RestoredCheckpoint {
        /// The restored checkpoint; must equal the record checkpoint.
        #[serde(rename = "checkpointId")]
        checkpoint_id: String,
    },
    /// The action runs under a changed environment condition.
    ChangedEnvironmentCondition {
        /// The environment condition that changed.
        condition: String,
    },
}

impl ContinuationBasis {
    /// The basis kind token.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::NewEvidence { .. } => "new_evidence",
            Self::MateriallyDifferentStrategy { .. } => "materially_different_strategy",
            Self::ChangedWorkerProfile { .. } => "changed_worker_profile",
            Self::RestoredCheckpoint { .. } => "restored_checkpoint",
            Self::ChangedEnvironmentCondition { .. } => "changed_environment_condition",
        }
    }

    /// Every basis kind token.
    pub const ALL_KINDS: [&'static str; 5] = [
        "new_evidence",
        "materially_different_strategy",
        "changed_worker_profile",
        "restored_checkpoint",
        "changed_environment_condition",
    ];
}

/// One prior attempt carried by the continuation (TA §76.1 attempt history).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContinuationAttempt {
    /// Attempt identity (`RecoveryAttempt.attemptId`, SCHEMAS §2.14).
    pub attempt_id: String,
    /// The failure fingerprint the attempt addressed.
    pub failure_fingerprint: String,
    /// The strategy fingerprint the attempt applied.
    pub strategy_fingerprint: String,
    /// Recovery-ladder level, 0 through 9.
    pub recovery_level: u8,
    /// The recorded outcome.
    pub outcome: RecoveryOutcome,
}

/// The project's continuation-relevant check policy.
///
/// Only the `workspace_file_saved` row of build spec §27.11 is policy
/// conditioned: "when enabled by the project policy". The other rows name a
/// fixed set of checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCheckPolicy {
    /// Run the affected formatter.
    pub formatter: bool,
    /// Run the affected lint.
    pub lint: bool,
    /// Run the affected typecheck.
    pub typecheck: bool,
    /// Run the affected focused tests.
    pub focused_tests: bool,
}

impl Default for ProjectCheckPolicy {
    fn default() -> Self {
        Self::all_enabled()
    }
}

impl ProjectCheckPolicy {
    /// Every file-save check enabled.
    pub const fn all_enabled() -> Self {
        Self {
            formatter: true,
            lint: true,
            typecheck: true,
            focused_tests: true,
        }
    }

    /// No file-save check enabled.
    pub const fn none() -> Self {
        Self {
            formatter: false,
            lint: false,
            typecheck: false,
            focused_tests: false,
        }
    }
}

/// One scheduled check of the continuation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledContinuationAction {
    /// Deterministic action identity: `<triggerId>:<check>`.
    pub action_id: String,
    /// The check token.
    pub check: String,
    /// The gate that must clear before the check advances a task.
    pub required_gate: ContinuationGate,
}

/// The requested continuation, validated and scheduled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContinuationRequest {
    /// Owning project.
    pub project_id: String,
    /// The continued task; absent only for `stream_reconnected`.
    pub task_id: Option<String>,
    /// The build spec §27.11 trigger.
    pub trigger: ContinuationTrigger,
    /// The trigger subject and its gate data.
    pub subject: ContinuationSubject,
    /// What produced the trigger; only `durable_event` is accepted.
    pub source: ContinuationSource,
    /// Durable event sequence of the source event, 1-based.
    pub source_event_sequence: u64,
    /// Current project revision when the continuation was scheduled.
    pub project_revision: u64,
    /// Checkpoint the continuation resumes from, when any.
    pub checkpoint_id: Option<String>,
    /// Worker run the continuation follows, when any.
    pub worker_run_id: Option<String>,
    /// Operation capability the next authorized action needs.
    pub operation_capability: String,
    /// Policy decision that authorized the continuation.
    pub policy_decision: String,
    /// Correlation identifier.
    pub correlation_id: String,
    /// Causation identifier: the durable event that caused this trigger.
    pub causation_id: String,
    /// Prior attempts for the failure fingerprint, when any.
    pub attempt_history: Vec<ContinuationAttempt>,
    /// Evidence references the continuation relies on.
    pub evidence_refs: Vec<String>,
    /// Why the next action is not a blind retry.
    pub basis: ContinuationBasis,
    /// The continuation decision; required for `failure_observed` and
    /// refused for every other trigger.
    pub continuation_decision: Option<ContinuationDecision>,
    /// Project check policy; conditions the `workspace_file_saved` checks.
    pub check_policy: ProjectCheckPolicy,
    /// `recoveryAttemptPolicy`: the bound on materially different recovery
    /// attempts per failure fingerprint (BS §27.11; TA §76.2).
    pub recovery_attempt_policy: u32,
}

impl ContinuationRequest {
    /// Materially different unresolved strategies recorded against
    /// `failure_fingerprint`.
    ///
    /// A repeated identical strategy is not a new attempt, so only distinct
    /// strategy fingerprints count.
    pub fn material_attempts(&self, failure_fingerprint: &str) -> Vec<&str> {
        let mut strategies: Vec<&str> = self
            .attempt_history
            .iter()
            .filter(|attempt| {
                attempt.failure_fingerprint == failure_fingerprint
                    && attempt.outcome.is_unresolved()
            })
            .map(|attempt| attempt.strategy_fingerprint.as_str())
            .collect();
        strategies.sort_unstable();
        strategies.dedup();
        strategies
    }
}

/// The state of a continuation trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ContinuationTriggerStatus {
    /// Scheduled; its next authorized action has not been taken up yet.
    Scheduled,
    /// Taken up by the consuming runtime.
    Consumed,
}

impl ContinuationTriggerStatus {
    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Scheduled => "SCHEDULED",
            Self::Consumed => "CONSUMED",
        }
    }
}

/// The durable continuation trigger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContinuationTriggerRecord {
    /// Deterministic trigger identity; scheduling the same source event for
    /// the same task and trigger is idempotent under it.
    pub trigger_id: String,
    /// The validated request.
    pub request: ContinuationRequest,
    /// The scheduled checks; every one names the required gate.
    pub scheduled_actions: Vec<ScheduledContinuationAction>,
    /// Trigger state.
    pub status: ContinuationTriggerStatus,
    /// When the continuation was scheduled, epoch seconds.
    pub scheduled_at: u64,
    /// When the runtime took the trigger up, epoch seconds.
    pub consumed_at: Option<u64>,
    /// The durable `continuation.trigger_scheduled` event sequence.
    pub event_sequence: u64,
}

impl ContinuationTriggerRecord {
    /// Owning project.
    pub fn project_id(&self) -> &str {
        &self.request.project_id
    }

    /// The continued task, when any.
    pub fn task_id(&self) -> Option<&str> {
        self.request.task_id.as_deref()
    }

    /// The trigger.
    pub fn trigger(&self) -> ContinuationTrigger {
        self.request.trigger
    }

    /// The required gate of the trigger.
    pub fn required_gate(&self) -> ContinuationGate {
        self.request.trigger.required_gate()
    }

    /// The scheduled check tokens, in order.
    pub fn scheduled_checks(&self) -> Vec<&str> {
        self.scheduled_actions
            .iter()
            .map(|action| action.check.as_str())
            .collect()
    }
}

/// A typed refusal of the continuation scheduler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContinuationDefect {
    /// A worker report, model statement, or UI message tried to continue a
    /// task (TA §76.4).
    StatementIsNotADurableEvent {
        /// The refused source.
        source: ContinuationSource,
    },
    /// A required continuation field is empty.
    MissingField {
        /// The field name.
        field: &'static str,
    },
    /// The trigger requires a task identity.
    TaskRequired {
        /// The trigger that needs a task.
        trigger: ContinuationTrigger,
    },
    /// The subject does not belong to the trigger.
    SubjectMismatch {
        /// The trigger.
        trigger: ContinuationTrigger,
        /// The subject kind supplied.
        subject: &'static str,
    },
    /// The subject omits the data its required gate consumes.
    IncompleteSubject {
        /// The missing subject field.
        field: &'static str,
    },
    /// The trigger names no durable source event.
    NoSourceEvent,
    /// The basis proves no non-blind ground for the next action.
    BlindRetry {
        /// Why the basis was empty.
        reason: &'static str,
    },
    /// A `new_evidence` basis names evidence the record does not declare.
    EvidenceReferenceNotDeclared {
        /// The undeclared reference.
        evidence_ref: String,
    },
    /// The "new" strategy fingerprint already failed unresolved: a repeated
    /// identical retry is not a new attempt.
    RepeatedRetryIsNotNewAttempt {
        /// The repeated strategy fingerprint.
        strategy_fingerprint: String,
    },
    /// A `restored_checkpoint` basis names a checkpoint the record does not.
    CheckpointNotDeclared {
        /// The undeclared checkpoint.
        checkpoint_id: String,
    },
    /// `recoveryAttemptPolicy` was zero: an unbounded policy is no policy.
    RecoveryPolicyUnbounded,
    /// The bound on materially different recovery attempts was reached and
    /// the continuation is not a strategy transformation.
    RecoveryAttemptBoundReached {
        /// Materially different unresolved attempts already recorded.
        attempts: usize,
        /// The policy bound.
        policy: u32,
    },
    /// A continuation trigger tried to terminate the goal.
    GoalTerminationIsNotContinuation,
    /// A `failure_observed` trigger carries no continuation decision.
    FailureDecisionRequired,
    /// A trigger other than `failure_observed` carries a continuation
    /// decision.
    UnexpectedContinuationDecision {
        /// The trigger.
        trigger: ContinuationTrigger,
    },
    /// The subject carries no failure fingerprint.
    FailureFingerprintRequired,
}

impl ContinuationDefect {
    /// A stable machine-readable defect code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::StatementIsNotADurableEvent { .. } => "STATEMENT_IS_NOT_A_DURABLE_EVENT",
            Self::MissingField { .. } => "MISSING_CONTINUATION_FIELD",
            Self::TaskRequired { .. } => "TASK_REQUIRED",
            Self::SubjectMismatch { .. } => "SUBJECT_MISMATCH",
            Self::IncompleteSubject { .. } => "INCOMPLETE_SUBJECT",
            Self::NoSourceEvent => "NO_SOURCE_EVENT",
            Self::BlindRetry { .. } => "BLIND_RETRY",
            Self::EvidenceReferenceNotDeclared { .. } => "EVIDENCE_REFERENCE_NOT_DECLARED",
            Self::RepeatedRetryIsNotNewAttempt { .. } => "REPEATED_RETRY_IS_NOT_A_NEW_ATTEMPT",
            Self::CheckpointNotDeclared { .. } => "CHECKPOINT_NOT_DECLARED",
            Self::RecoveryPolicyUnbounded => "RECOVERY_POLICY_UNBOUNDED",
            Self::RecoveryAttemptBoundReached { .. } => "RECOVERY_ATTEMPT_BOUND_REACHED",
            Self::GoalTerminationIsNotContinuation => "GOAL_TERMINATION_IS_NOT_CONTINUATION",
            Self::FailureDecisionRequired => "FAILURE_DECISION_REQUIRED",
            Self::UnexpectedContinuationDecision { .. } => "UNEXPECTED_CONTINUATION_DECISION",
            Self::FailureFingerprintRequired => "FAILURE_FINGERPRINT_REQUIRED",
        }
    }
}

impl fmt::Display for ContinuationDefect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: ", self.code())?;
        match self {
            Self::StatementIsNotADurableEvent { source } => write!(
                formatter,
                "a {} cannot continue a task; only a durable event can",
                source.as_str()
            ),
            Self::MissingField { field } => write!(formatter, "{field} is required"),
            Self::TaskRequired { trigger } => write!(
                formatter,
                "{} continues a task and needs its task identity",
                trigger.as_str()
            ),
            Self::SubjectMismatch { trigger, subject } => write!(
                formatter,
                "a {subject} subject does not belong to {}",
                trigger.as_str()
            ),
            Self::IncompleteSubject { field } => {
                write!(formatter, "the subject omits {field}")
            }
            Self::NoSourceEvent => {
                write!(formatter, "the trigger names no durable source event")
            }
            Self::BlindRetry { reason } => write!(
                formatter,
                "the next action proves no non-blind ground: {reason}"
            ),
            Self::EvidenceReferenceNotDeclared { evidence_ref } => write!(
                formatter,
                "new evidence {evidence_ref} is not among the declared evidence refs"
            ),
            Self::RepeatedRetryIsNotNewAttempt {
                strategy_fingerprint,
            } => write!(
                formatter,
                "strategy {strategy_fingerprint} already failed unresolved; a repeat is not a new attempt"
            ),
            Self::CheckpointNotDeclared { checkpoint_id } => write!(
                formatter,
                "checkpoint {checkpoint_id} is not the record checkpoint"
            ),
            Self::RecoveryPolicyUnbounded => {
                write!(formatter, "recoveryAttemptPolicy must be at least 1")
            }
            Self::RecoveryAttemptBoundReached { attempts, policy } => write!(
                formatter,
                "{attempts} materially different attempts reached the bound of {policy}; the next action must transform the strategy"
            ),
            Self::GoalTerminationIsNotContinuation => {
                write!(
                    formatter,
                    "a continuation trigger never terminates the goal"
                )
            }
            Self::FailureDecisionRequired => {
                write!(
                    formatter,
                    "failure_observed carries a continuation decision"
                )
            }
            Self::UnexpectedContinuationDecision { trigger } => write!(
                formatter,
                "{} is not a failure continuation",
                trigger.as_str()
            ),
            Self::FailureFingerprintRequired => {
                write!(
                    formatter,
                    "a failure observation carries a failure fingerprint"
                )
            }
        }
    }
}

/// A continuation scheduling failure.
#[derive(Debug)]
pub enum ContinuationError {
    /// The ledger refused the write.
    Ledger(LedgerError),
    /// The scheduler refused the request.
    Rejected(ContinuationDefect),
    /// No continuation trigger has that identity.
    NotFound(String),
}

impl From<LedgerError> for ContinuationError {
    fn from(error: LedgerError) -> Self {
        Self::Ledger(error)
    }
}

impl From<rusqlite::Error> for ContinuationError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Ledger(LedgerError::Sqlite(error))
    }
}

impl fmt::Display for ContinuationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ledger(error) => write!(formatter, "{error}"),
            Self::Rejected(defect) => write!(formatter, "{defect}"),
            Self::NotFound(trigger_id) => {
                write!(formatter, "no continuation trigger '{trigger_id}'")
            }
        }
    }
}

impl std::error::Error for ContinuationError {}

fn require_non_empty(value: &str, field: &'static str) -> Result<(), ContinuationDefect> {
    if value.trim().is_empty() {
        return Err(ContinuationDefect::MissingField { field });
    }
    Ok(())
}

/// The deterministic trigger identity of one source event.
pub fn continuation_trigger_id(
    project_id: &str,
    trigger: ContinuationTrigger,
    source_event_sequence: u64,
    task_id: Option<&str>,
) -> String {
    format!(
        "continuation:{project_id}:{}:{source_event_sequence}:{}",
        trigger.as_str(),
        task_id.unwrap_or("project")
    )
}

/// Validate the subject against the trigger and its gate.
fn validate_subject(request: &ContinuationRequest) -> Result<(), ContinuationDefect> {
    let subject = &request.subject;
    if subject.trigger() != request.trigger {
        return Err(ContinuationDefect::SubjectMismatch {
            trigger: request.trigger,
            subject: subject.kind(),
        });
    }
    match subject {
        ContinuationSubject::WorkspaceRevision { changed_file_scope } => {
            if changed_file_scope.is_empty()
                || changed_file_scope.iter().any(|file| file.trim().is_empty())
            {
                return Err(ContinuationDefect::IncompleteSubject {
                    field: "changedFileScope",
                });
            }
        }
        ContinuationSubject::BuildObservation {
            artifact_fingerprint,
            build_stage,
        } => {
            require_non_empty(artifact_fingerprint, "artifactFingerprint").map_err(|_| {
                ContinuationDefect::IncompleteSubject {
                    field: "artifactFingerprint",
                }
            })?;
            require_non_empty(build_stage, "buildStage").map_err(|_| {
                ContinuationDefect::IncompleteSubject {
                    field: "buildStage",
                }
            })?;
        }
        ContinuationSubject::FailureObservation {
            failure_fingerprint,
            failure_family,
        } => {
            if failure_fingerprint.trim().is_empty() {
                return Err(ContinuationDefect::FailureFingerprintRequired);
            }
            if failure_family.trim().is_empty() {
                return Err(ContinuationDefect::IncompleteSubject {
                    field: "failureFamily",
                });
            }
        }
        ContinuationSubject::DependencyChange {
            dependency_id,
            dependency_type,
        } => {
            require_non_empty(dependency_id, "dependencyId").map_err(|_| {
                ContinuationDefect::IncompleteSubject {
                    field: "dependencyId",
                }
            })?;
            require_non_empty(dependency_type, "dependencyType").map_err(|_| {
                ContinuationDefect::IncompleteSubject {
                    field: "dependencyType",
                }
            })?;
        }
        ContinuationSubject::PromotionRequest {
            candidate_revision, ..
        } => {
            require_non_empty(candidate_revision, "candidateRevision").map_err(|_| {
                ContinuationDefect::IncompleteSubject {
                    field: "candidateRevision",
                }
            })?;
        }
        ContinuationSubject::StreamReconnect {
            projection_cursor, ..
        } => {
            require_non_empty(projection_cursor, "projectionCursor").map_err(|_| {
                ContinuationDefect::IncompleteSubject {
                    field: "projectionCursor",
                }
            })?;
        }
    }
    Ok(())
}

/// Validate the non-blind basis of the next action (TA §76.1).
fn validate_basis(request: &ContinuationRequest) -> Result<(), ContinuationDefect> {
    match &request.basis {
        ContinuationBasis::NewEvidence { evidence_refs } => {
            if evidence_refs.is_empty() || evidence_refs.iter().any(|r| r.trim().is_empty()) {
                return Err(ContinuationDefect::BlindRetry {
                    reason: "new evidence names no evidence reference",
                });
            }
            for evidence_ref in evidence_refs {
                if !request.evidence_refs.contains(evidence_ref) {
                    return Err(ContinuationDefect::EvidenceReferenceNotDeclared {
                        evidence_ref: evidence_ref.clone(),
                    });
                }
            }
        }
        ContinuationBasis::MateriallyDifferentStrategy {
            strategy_fingerprint,
        } => {
            if strategy_fingerprint.trim().is_empty() {
                return Err(ContinuationDefect::BlindRetry {
                    reason: "materially different strategy names no fingerprint",
                });
            }
            let repeated = request.attempt_history.iter().any(|attempt| {
                attempt.outcome.is_unresolved()
                    && attempt.strategy_fingerprint == *strategy_fingerprint
            });
            if repeated {
                return Err(ContinuationDefect::RepeatedRetryIsNotNewAttempt {
                    strategy_fingerprint: strategy_fingerprint.clone(),
                });
            }
        }
        ContinuationBasis::ChangedWorkerProfile {
            worker_role,
            model_profile,
        } => {
            if worker_role.trim().is_empty() || model_profile.trim().is_empty() {
                return Err(ContinuationDefect::BlindRetry {
                    reason: "changed worker profile names no role or no model profile",
                });
            }
        }
        ContinuationBasis::RestoredCheckpoint { checkpoint_id } => {
            if checkpoint_id.trim().is_empty() {
                return Err(ContinuationDefect::BlindRetry {
                    reason: "restored checkpoint names no checkpoint",
                });
            }
            if request.checkpoint_id.as_deref() != Some(checkpoint_id.as_str()) {
                return Err(ContinuationDefect::CheckpointNotDeclared {
                    checkpoint_id: checkpoint_id.clone(),
                });
            }
        }
        ContinuationBasis::ChangedEnvironmentCondition { condition } => {
            if condition.trim().is_empty() {
                return Err(ContinuationDefect::BlindRetry {
                    reason: "changed environment condition names no condition",
                });
            }
        }
    }
    Ok(())
}

/// Validate a continuation request against build spec §27.11 and technical
/// architecture §76.1 and §76.2.
pub fn validate_continuation_request(
    request: &ContinuationRequest,
) -> Result<(), ContinuationDefect> {
    if request.source != ContinuationSource::DurableEvent {
        return Err(ContinuationDefect::StatementIsNotADurableEvent {
            source: request.source,
        });
    }
    require_non_empty(&request.project_id, "projectId")?;
    require_non_empty(&request.operation_capability, "operationCapability")?;
    require_non_empty(&request.policy_decision, "policyDecision")?;
    require_non_empty(&request.correlation_id, "correlationId")?;
    require_non_empty(&request.causation_id, "causationId")?;
    if request.project_revision == 0 {
        return Err(ContinuationDefect::MissingField {
            field: "projectRevision",
        });
    }
    if request.source_event_sequence == 0 {
        return Err(ContinuationDefect::NoSourceEvent);
    }
    match &request.task_id {
        Some(task_id) => require_non_empty(task_id, "taskId")?,
        None if !request.trigger.may_omit_task() => {
            return Err(ContinuationDefect::TaskRequired {
                trigger: request.trigger,
            });
        }
        None => {}
    }
    validate_subject(request)?;
    validate_basis(request)?;
    if request.recovery_attempt_policy == 0 {
        return Err(ContinuationDefect::RecoveryPolicyUnbounded);
    }
    match request.trigger {
        ContinuationTrigger::FailureObserved => {
            let failure_fingerprint = request
                .subject
                .failure_fingerprint()
                .ok_or(ContinuationDefect::FailureFingerprintRequired)?;
            let Some(decision) = request.continuation_decision else {
                return Err(ContinuationDefect::FailureDecisionRequired);
            };
            if decision == ContinuationDecision::Terminate {
                return Err(ContinuationDefect::GoalTerminationIsNotContinuation);
            }
            let attempts = request.material_attempts(failure_fingerprint).len();
            if attempts >= request.recovery_attempt_policy as usize
                && !matches!(
                    decision,
                    ContinuationDecision::Backtrack
                        | ContinuationDecision::Delegate
                        | ContinuationDecision::Branch
                        | ContinuationDecision::Escalate
                )
            {
                return Err(ContinuationDefect::RecoveryAttemptBoundReached {
                    attempts,
                    policy: request.recovery_attempt_policy,
                });
            }
        }
        trigger => {
            if request.continuation_decision.is_some() {
                return Err(ContinuationDefect::UnexpectedContinuationDecision { trigger });
            }
        }
    }
    Ok(())
}

/// The checks the trigger schedules, in canonical order (BS §27.11).
pub fn scheduled_checks(request: &ContinuationRequest) -> Vec<&'static str> {
    match request.trigger {
        ContinuationTrigger::WorkspaceFileSaved => {
            let mut checks = Vec::new();
            if request.check_policy.formatter {
                checks.push("formatter");
            }
            if request.check_policy.lint {
                checks.push("lint");
            }
            if request.check_policy.typecheck {
                checks.push("typecheck");
            }
            if request.check_policy.focused_tests {
                checks.push("focused_tests");
            }
            checks
        }
        ContinuationTrigger::BuildCompleted => vec![
            "artifact_inspection",
            "affected_checks",
            "regression_checks",
            "runtime_prerequisites",
        ],
        ContinuationTrigger::FailureObserved => match request.continuation_decision {
            // At or past the recovery-attempt bound, or whenever the planner
            // chose a transformation, the scheduled action transforms the
            // strategy instead of repeating a repair attempt.
            Some(decision)
                if matches!(
                    decision,
                    ContinuationDecision::Backtrack
                        | ContinuationDecision::Delegate
                        | ContinuationDecision::Branch
                        | ContinuationDecision::Escalate
                ) =>
            {
                vec!["strategy_transformation"]
            }
            _ => vec![
                "diagnostic_output_capture",
                "stack_trace_reference_capture",
                "stable_failure_fingerprint",
                "failure_context_package",
                "diagnosis_or_repair",
            ],
        },
        ContinuationTrigger::DependencyChanged => vec![
            "compatibility_check",
            "vulnerability_check",
            "license_check",
            "provenance_check",
            "size_check",
            "duplicate_class_check",
        ],
        ContinuationTrigger::PromotionOrExportRequested => vec![
            "health_checks",
            "artifact_inspection",
            "required_validation",
            "signing_certificate_checks",
            "post_copy_verification",
        ],
        ContinuationTrigger::StreamReconnected => {
            vec!["replay_missing_events", "rebuild_projections"]
        }
    }
}

/// The scheduled actions of a validated request.
pub fn scheduled_actions(
    trigger_id: &str,
    request: &ContinuationRequest,
) -> Vec<ScheduledContinuationAction> {
    let gate = request.trigger.required_gate();
    scheduled_checks(request)
        .into_iter()
        .map(|check| ScheduledContinuationAction {
            action_id: format!("{trigger_id}:{check}"),
            check: check.to_owned(),
            required_gate: gate,
        })
        .collect()
}

fn decode_trigger(body: &str) -> Result<ContinuationTriggerRecord, ContinuationError> {
    serde_json::from_str(body).map_err(|error| ContinuationError::Ledger(json_decode_error(error)))
}

impl Ledger {
    /// Validate and durably schedule a continuation trigger.
    ///
    /// Scheduling is idempotent under `trigger_id`: repeating the same request
    /// returns the stored record, and a different request under the same
    /// identity is an [`LedgerError::IdempotencyConflict`]. The call records
    /// the durable `continuation.trigger_scheduled` event in the same
    /// transaction, so the continuation is replayable from the event stream.
    pub fn schedule_continuation(
        &self,
        request: &ContinuationRequest,
        now: u64,
    ) -> Result<ContinuationTriggerRecord, ContinuationError> {
        validate_continuation_request(request).map_err(ContinuationError::Rejected)?;
        let trigger_id = continuation_trigger_id(
            &request.project_id,
            request.trigger,
            request.source_event_sequence,
            request.task_id.as_deref(),
        );
        let mut connection = self.lock_connection();
        let transaction = connection.transaction()?;
        let existing: Option<String> = transaction
            .query_row(
                "SELECT body FROM continuation_triggers WHERE trigger_id = ?1",
                params![trigger_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(existing) = existing {
            let record = decode_trigger(&existing)?;
            if record.request == *request {
                return Ok(record);
            }
            return Err(ContinuationError::Ledger(LedgerError::IdempotencyConflict(
                trigger_id,
            )));
        }
        let actions = scheduled_actions(&trigger_id, request);
        let event_sequence = next_sequence(&transaction, &request.project_id)?;
        let record = ContinuationTriggerRecord {
            trigger_id: trigger_id.clone(),
            request: request.clone(),
            scheduled_actions: actions,
            status: ContinuationTriggerStatus::Scheduled,
            scheduled_at: now,
            consumed_at: None,
            event_sequence,
        };
        let body = serde_json::to_string(&record).map_err(json_encode_error)?;
        transaction.execute(
            "INSERT INTO continuation_triggers
                (trigger_id, project_id, task_id, trigger_kind, status, source_event_sequence,
                 project_revision, scheduled_at, consumed_at, event_sequence, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9, ?10)",
            params![
                trigger_id,
                request.project_id,
                request.task_id,
                request.trigger.as_str(),
                record.status.as_str(),
                request.source_event_sequence as i64,
                request.project_revision as i64,
                now as i64,
                event_sequence as i64,
                body,
            ],
        )?;
        let scheduled: Vec<&str> = record.scheduled_checks();
        append_event(
            &transaction,
            &request.project_id,
            event_sequence,
            "continuation.trigger_scheduled",
            request.task_id.as_deref(),
            &serde_json::json!({
                "triggerId": record.trigger_id,
                "trigger": request.trigger.as_str(),
                "subjectKind": request.subject.kind(),
                "requiredGate": request.trigger.required_gate().as_str(),
                "scheduledChecks": scheduled,
                "correlationId": request.correlation_id,
                "causationId": request.causation_id,
                "projectRevision": request.project_revision,
                "checkpointId": request.checkpoint_id,
                "workerRunId": request.worker_run_id,
                "operationCapability": request.operation_capability,
                "policyDecision": request.policy_decision,
                "attemptCount": request.attempt_history.len(),
                "evidenceRefs": request.evidence_refs,
                "basisKind": request.basis.kind(),
                "continuationDecision": request.continuation_decision.map(ContinuationDecision::as_str),
                "sourceEventSequence": request.source_event_sequence,
            }),
            now,
        )?;
        transaction.commit()?;
        Ok(record)
    }

    /// The continuation trigger with `trigger_id`, when it exists.
    pub fn continuation_trigger(
        &self,
        trigger_id: &str,
    ) -> Result<Option<ContinuationTriggerRecord>, ContinuationError> {
        let connection = self.lock_connection();
        let body: Option<String> = connection
            .query_row(
                "SELECT body FROM continuation_triggers WHERE trigger_id = ?1",
                params![trigger_id],
                |row| row.get(0),
            )
            .optional()?;
        match body {
            Some(body) => Ok(Some(decode_trigger(&body)?)),
            None => Ok(None),
        }
    }

    /// Every continuation trigger of a project, oldest first.
    pub fn continuation_triggers_for_project(
        &self,
        project_id: &str,
    ) -> Result<Vec<ContinuationTriggerRecord>, ContinuationError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(
            "SELECT body FROM continuation_triggers WHERE project_id = ?1
             ORDER BY scheduled_at, trigger_id",
        )?;
        let rows = statement.query_map(params![project_id], |row| row.get::<_, String>(0))?;
        let mut records = Vec::new();
        for row in rows {
            records.push(decode_trigger(&row?)?);
        }
        Ok(records)
    }

    /// The continuation triggers of a project whose next action is still
    /// scheduled.
    pub fn scheduled_continuations(
        &self,
        project_id: &str,
    ) -> Result<Vec<ContinuationTriggerRecord>, ContinuationError> {
        Ok(self
            .continuation_triggers_for_project(project_id)?
            .into_iter()
            .filter(|record| record.status == ContinuationTriggerStatus::Scheduled)
            .collect())
    }

    /// Mark a scheduled continuation as taken up.
    ///
    /// Consuming an already consumed trigger returns the record unchanged and
    /// records no second event.
    pub fn consume_continuation(
        &self,
        trigger_id: &str,
        now: u64,
    ) -> Result<ContinuationTriggerRecord, ContinuationError> {
        let mut connection = self.lock_connection();
        let transaction = connection.transaction()?;
        let body: Option<String> = transaction
            .query_row(
                "SELECT body FROM continuation_triggers WHERE trigger_id = ?1",
                params![trigger_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(body) = body else {
            return Err(ContinuationError::NotFound(trigger_id.to_owned()));
        };
        let mut record = decode_trigger(&body)?;
        if record.status == ContinuationTriggerStatus::Consumed {
            return Ok(record);
        }
        record.status = ContinuationTriggerStatus::Consumed;
        record.consumed_at = Some(now);
        let updated = serde_json::to_string(&record).map_err(json_encode_error)?;
        transaction.execute(
            "UPDATE continuation_triggers SET status = ?1, consumed_at = ?2, body = ?3
             WHERE trigger_id = ?4",
            params![
                record.status.as_str(),
                now as i64,
                updated,
                record.trigger_id
            ],
        )?;
        let sequence = next_sequence(&transaction, record.project_id())?;
        let checks: Vec<&str> = record.scheduled_checks();
        append_event(
            &transaction,
            record.project_id(),
            sequence,
            "continuation.trigger_consumed",
            record.task_id(),
            &serde_json::json!({
                "triggerId": record.trigger_id,
                "trigger": record.trigger().as_str(),
                "consumedAt": now,
                "scheduledChecks": checks,
                "correlationId": record.request.correlation_id,
                "causationId": record.request.causation_id,
            }),
            now,
        )?;
        transaction.commit()?;
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::LedgerError;

    fn ledger() -> Ledger {
        Ledger::open_in_memory().expect("in-memory ledger")
    }

    fn request(trigger: ContinuationTrigger, subject: ContinuationSubject) -> ContinuationRequest {
        ContinuationRequest {
            project_id: "p1".to_owned(),
            task_id: Some("t1".to_owned()),
            trigger,
            subject,
            source: ContinuationSource::DurableEvent,
            source_event_sequence: 7,
            project_revision: 12,
            checkpoint_id: Some("cp1".to_owned()),
            worker_run_id: Some("wr1".to_owned()),
            operation_capability: "CAP.WORKSPACE.CHECK".to_owned(),
            policy_decision: "ALLOW".to_owned(),
            correlation_id: "corr-1".to_owned(),
            causation_id: "event:7".to_owned(),
            attempt_history: Vec::new(),
            evidence_refs: vec!["ev-1".to_owned()],
            basis: ContinuationBasis::NewEvidence {
                evidence_refs: vec!["ev-1".to_owned()],
            },
            continuation_decision: None,
            check_policy: ProjectCheckPolicy::all_enabled(),
            recovery_attempt_policy: 3,
        }
    }

    fn file_save() -> ContinuationRequest {
        request(
            ContinuationTrigger::WorkspaceFileSaved,
            ContinuationSubject::WorkspaceRevision {
                changed_file_scope: vec!["app/src/main/java/MainActivity.kt".to_owned()],
            },
        )
    }

    fn failure(decision: ContinuationDecision) -> ContinuationRequest {
        let mut request = request(
            ContinuationTrigger::FailureObserved,
            ContinuationSubject::FailureObservation {
                failure_fingerprint: "fp-compile-1".to_owned(),
                failure_family: "BUILD".to_owned(),
            },
        );
        request.continuation_decision = Some(decision);
        request
    }

    fn attempt(id: &str, strategy: &str, outcome: RecoveryOutcome) -> ContinuationAttempt {
        ContinuationAttempt {
            attempt_id: id.to_owned(),
            failure_fingerprint: "fp-compile-1".to_owned(),
            strategy_fingerprint: strategy.to_owned(),
            recovery_level: 2,
            outcome,
        }
    }

    #[test]
    fn the_trigger_vocabulary_is_the_six_build_spec_tokens() {
        let mut tokens: Vec<&str> = ContinuationTrigger::ALL
            .into_iter()
            .map(ContinuationTrigger::as_str)
            .collect();
        tokens.sort_unstable();
        assert_eq!(
            tokens,
            vec![
                "build_completed",
                "dependency_changed",
                "failure_observed",
                "promotion_or_export_requested",
                "stream_reconnected",
                "workspace_file_saved",
            ]
        );
        for trigger in ContinuationTrigger::ALL {
            assert_eq!(ContinuationTrigger::parse(trigger.as_str()), Some(trigger));
        }
        assert_eq!(ContinuationTrigger::parse("file_saved"), None);
    }

    #[test]
    fn every_trigger_names_its_required_gate() {
        assert_eq!(
            ContinuationTrigger::WorkspaceFileSaved.required_gate(),
            ContinuationGate::ChangedFileScopeAndCurrentRevision
        );
        assert_eq!(
            ContinuationTrigger::BuildCompleted.required_gate(),
            ContinuationGate::BuildObservationAndArtifactIdentity
        );
        assert_eq!(
            ContinuationTrigger::FailureObserved.required_gate(),
            ContinuationGate::RecoveryAuthorityAndCheckpointLineage
        );
        assert_eq!(
            ContinuationTrigger::DependencyChanged.required_gate(),
            ContinuationGate::DependencyHealthServiceAndPolicyDecision
        );
        assert_eq!(
            ContinuationTrigger::PromotionOrExportRequested.required_gate(),
            ContinuationGate::PreviewPromotionGateArtifactSigningAndExportVerification
        );
        assert_eq!(
            ContinuationTrigger::StreamReconnected.required_gate(),
            ContinuationGate::EventContinuityAndProjectionCursor
        );
    }

    #[test]
    fn a_saved_file_schedules_the_policy_enabled_checks() {
        let ledger = ledger();
        let record = ledger
            .schedule_continuation(&file_save(), 100)
            .expect("schedules");
        assert_eq!(
            record.scheduled_checks(),
            vec!["formatter", "lint", "typecheck", "focused_tests"]
        );
        for action in &record.scheduled_actions {
            assert_eq!(
                action.required_gate,
                ContinuationGate::ChangedFileScopeAndCurrentRevision
            );
            assert_eq!(
                action.action_id,
                format!("{}:{}", record.trigger_id, action.check)
            );
        }
        let mut policy = ProjectCheckPolicy::none();
        policy.lint = true;
        let mut request = file_save();
        request.check_policy = policy;
        request.source_event_sequence = 8;
        let narrow = ledger
            .schedule_continuation(&request, 101)
            .expect("schedules");
        assert_eq!(narrow.scheduled_checks(), vec!["lint"]);
    }

    #[test]
    fn the_trigger_is_durable_replayable_and_idempotent() {
        let ledger = ledger();
        let first = ledger
            .schedule_continuation(&file_save(), 100)
            .expect("schedules");
        let replay = ledger
            .schedule_continuation(&file_save(), 200)
            .expect("idempotent");
        assert_eq!(first, replay);
        assert_eq!(
            ledger
                .continuation_trigger(&first.trigger_id)
                .expect("read")
                .expect("present"),
            first
        );
        let events = ledger.events_after("p1", 0).expect("events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "continuation.trigger_scheduled");
        assert_eq!(events[0].sequence, first.event_sequence);
        let payload = &events[0].payload;
        assert_eq!(payload["triggerId"], first.trigger_id.as_str());
        assert_eq!(payload["trigger"], "workspace_file_saved");
        assert_eq!(
            payload["requiredGate"],
            "changed_file_scope_and_current_revision"
        );
        assert_eq!(payload["correlationId"], "corr-1");
        assert_eq!(payload["causationId"], "event:7");
        assert_eq!(payload["projectRevision"], 12);
        let mut changed = file_save();
        changed.source_event_sequence = 7;
        changed.worker_run_id = Some("wr-other".to_owned());
        let conflict = ledger.schedule_continuation(&changed, 300);
        assert!(matches!(
            conflict,
            Err(ContinuationError::Ledger(LedgerError::IdempotencyConflict(
                _
            )))
        ));
    }

    #[test]
    fn consuming_a_continuation_is_durable_and_idempotent() {
        let ledger = ledger();
        let record = ledger
            .schedule_continuation(&file_save(), 100)
            .expect("schedules");
        assert_eq!(ledger.scheduled_continuations("p1").expect("list").len(), 1);
        let consumed = ledger
            .consume_continuation(&record.trigger_id, 150)
            .expect("consumes");
        assert_eq!(consumed.status, ContinuationTriggerStatus::Consumed);
        assert_eq!(consumed.consumed_at, Some(150));
        assert!(
            ledger
                .scheduled_continuations("p1")
                .expect("list")
                .is_empty()
        );
        let again = ledger
            .consume_continuation(&record.trigger_id, 200)
            .expect("idempotent");
        assert_eq!(again, consumed);
        let events = ledger.events_after("p1", 0).expect("events");
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "continuation.trigger_consumed")
                .count(),
            1
        );
        assert!(matches!(
            ledger.consume_continuation("continuation:missing", 200),
            Err(ContinuationError::NotFound(_))
        ));
    }

    #[test]
    fn a_report_statement_or_ui_message_never_continues_a_task() {
        for source in [
            ContinuationSource::WorkerReport,
            ContinuationSource::ModelStatement,
            ContinuationSource::UiMessage,
        ] {
            let mut request = file_save();
            request.source = source;
            let refused = ledger()
                .schedule_continuation(&request, 100)
                .expect_err("refused");
            match refused {
                ContinuationError::Rejected(defect) => {
                    assert_eq!(
                        defect,
                        ContinuationDefect::StatementIsNotADurableEvent { source }
                    );
                    assert_eq!(defect.code(), "STATEMENT_IS_NOT_A_DURABLE_EVENT");
                }
                other => panic!("unexpected {other:?}"),
            }
            assert!(
                ledger()
                    .continuation_triggers_for_project("p1")
                    .expect("list")
                    .is_empty()
            );
        }
    }

    #[test]
    fn a_trigger_without_its_source_event_or_task_is_refused() {
        let ledger = ledger();
        let mut request = file_save();
        request.source_event_sequence = 0;
        assert!(matches!(
            ledger.schedule_continuation(&request, 100),
            Err(ContinuationError::Rejected(
                ContinuationDefect::NoSourceEvent
            ))
        ));
        let mut request = file_save();
        request.task_id = None;
        assert!(matches!(
            ledger.schedule_continuation(&request, 100),
            Err(ContinuationError::Rejected(
                ContinuationDefect::TaskRequired { .. }
            ))
        ));
        let mut request = request_with_trigger(ContinuationTrigger::StreamReconnected);
        request.task_id = None;
        let record = ledger
            .schedule_continuation(&request, 100)
            .expect("schedules");
        assert_eq!(record.task_id(), None);
        assert_eq!(
            record.scheduled_checks(),
            vec!["replay_missing_events", "rebuild_projections"]
        );
    }

    fn request_with_trigger(trigger: ContinuationTrigger) -> ContinuationRequest {
        let subject = match trigger {
            ContinuationTrigger::WorkspaceFileSaved => ContinuationSubject::WorkspaceRevision {
                changed_file_scope: vec!["Main.kt".to_owned()],
            },
            ContinuationTrigger::BuildCompleted => ContinuationSubject::BuildObservation {
                artifact_fingerprint: "sha256:abc".to_owned(),
                build_stage: "ASSEMBLE".to_owned(),
            },
            ContinuationTrigger::FailureObserved => ContinuationSubject::FailureObservation {
                failure_fingerprint: "fp-1".to_owned(),
                failure_family: "BUILD".to_owned(),
            },
            ContinuationTrigger::DependencyChanged => ContinuationSubject::DependencyChange {
                dependency_id: "androidx.room:room-runtime".to_owned(),
                dependency_type: "library".to_owned(),
            },
            ContinuationTrigger::PromotionOrExportRequested => {
                ContinuationSubject::PromotionRequest {
                    scope: PromotionScope::LocalPreviewPromotion,
                    candidate_revision: "preview-14".to_owned(),
                }
            }
            ContinuationTrigger::StreamReconnected => ContinuationSubject::StreamReconnect {
                last_consumed_sequence: 6,
                projection_cursor: "projection:p1:6".to_owned(),
            },
        };
        request(trigger, subject)
    }

    #[test]
    fn every_trigger_schedules_its_canonical_checks() {
        let ledger = ledger();
        for trigger in ContinuationTrigger::ALL {
            let mut request = request_with_trigger(trigger);
            request.source_event_sequence = trigger as u64 + 1;
            if trigger == ContinuationTrigger::FailureObserved {
                request.continuation_decision = Some(ContinuationDecision::Continue);
            }
            let record = ledger
                .schedule_continuation(&request, 100)
                .unwrap_or_else(|error| panic!("{trigger:?}: {error}"));
            assert!(!record.scheduled_actions.is_empty(), "{trigger:?}");
            for action in &record.scheduled_actions {
                assert_eq!(action.required_gate, trigger.required_gate());
            }
        }
        assert_eq!(
            scheduled_checks(&request_with_trigger(ContinuationTrigger::BuildCompleted)),
            vec![
                "artifact_inspection",
                "affected_checks",
                "regression_checks",
                "runtime_prerequisites"
            ]
        );
        assert_eq!(
            scheduled_checks(&request_with_trigger(
                ContinuationTrigger::DependencyChanged
            )),
            vec![
                "compatibility_check",
                "vulnerability_check",
                "license_check",
                "provenance_check",
                "size_check",
                "duplicate_class_check"
            ]
        );
        assert_eq!(
            scheduled_checks(&request_with_trigger(
                ContinuationTrigger::PromotionOrExportRequested
            )),
            vec![
                "health_checks",
                "artifact_inspection",
                "required_validation",
                "signing_certificate_checks",
                "post_copy_verification"
            ]
        );
    }

    #[test]
    fn a_promotion_export_request_records_its_scope() {
        let ledger = ledger();
        let mut request = request_with_trigger(ContinuationTrigger::PromotionOrExportRequested);
        request.subject = ContinuationSubject::PromotionRequest {
            scope: PromotionScope::DeclaredApkExport,
            candidate_revision: "artifact-31".to_owned(),
        };
        let record = ledger
            .schedule_continuation(&request, 100)
            .expect("schedules");
        match &record.request.subject {
            ContinuationSubject::PromotionRequest { scope, .. } => {
                assert_eq!(*scope, PromotionScope::DeclaredApkExport)
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(record.scheduled_checks()[0], "health_checks");
    }

    #[test]
    fn a_subject_that_does_not_belong_to_its_trigger_is_refused() {
        let mut request = file_save();
        request.subject = ContinuationSubject::BuildObservation {
            artifact_fingerprint: "sha256:abc".to_owned(),
            build_stage: "ASSEMBLE".to_owned(),
        };
        assert!(matches!(
            ledger().schedule_continuation(&request, 100),
            Err(ContinuationError::Rejected(
                ContinuationDefect::SubjectMismatch { .. }
            ))
        ));
    }

    #[test]
    fn a_file_save_without_a_changed_file_scope_is_refused() {
        let mut request = file_save();
        request.subject = ContinuationSubject::WorkspaceRevision {
            changed_file_scope: Vec::new(),
        };
        assert!(matches!(
            ledger().schedule_continuation(&request, 100),
            Err(ContinuationError::Rejected(
                ContinuationDefect::IncompleteSubject {
                    field: "changedFileScope"
                }
            ))
        ));
    }

    #[test]
    fn the_next_action_must_name_its_non_blind_basis() {
        let ledger = ledger();
        let mut request = file_save();
        request.basis = ContinuationBasis::NewEvidence {
            evidence_refs: Vec::new(),
        };
        assert!(matches!(
            ledger.schedule_continuation(&request, 100),
            Err(ContinuationError::Rejected(
                ContinuationDefect::BlindRetry { .. }
            ))
        ));
        let mut request = file_save();
        request.basis = ContinuationBasis::NewEvidence {
            evidence_refs: vec!["ev-unknown".to_owned()],
        };
        assert!(matches!(
            ledger.schedule_continuation(&request, 100),
            Err(ContinuationError::Rejected(
                ContinuationDefect::EvidenceReferenceNotDeclared { .. }
            ))
        ));
    }

    #[test]
    fn every_basis_kind_is_recorded_on_the_durable_event() {
        let ledger = ledger();
        let bases = vec![
            (
                ContinuationBasis::NewEvidence {
                    evidence_refs: vec!["ev-1".to_owned()],
                },
                "new_evidence",
            ),
            (
                ContinuationBasis::MateriallyDifferentStrategy {
                    strategy_fingerprint: "strategy-b".to_owned(),
                },
                "materially_different_strategy",
            ),
            (
                ContinuationBasis::ChangedWorkerProfile {
                    worker_role: "Debugging Worker".to_owned(),
                    model_profile: "profile-2".to_owned(),
                },
                "changed_worker_profile",
            ),
            (
                ContinuationBasis::RestoredCheckpoint {
                    checkpoint_id: "cp1".to_owned(),
                },
                "restored_checkpoint",
            ),
            (
                ContinuationBasis::ChangedEnvironmentCondition {
                    condition: "ANDROID_SDK_AVAILABLE".to_owned(),
                },
                "changed_environment_condition",
            ),
        ];
        assert_eq!(
            bases.iter().map(|(_, kind)| *kind).collect::<Vec<_>>(),
            ContinuationBasis::ALL_KINDS.to_vec()
        );
        for (index, (basis, kind)) in bases.into_iter().enumerate() {
            let mut request = file_save();
            request.source_event_sequence = 10 + index as u64;
            request.basis = basis;
            let record = ledger
                .schedule_continuation(&request, 100)
                .unwrap_or_else(|error| panic!("{kind}: {error}"));
            let events = ledger
                .events_after("p1", record.event_sequence - 1)
                .expect("events");
            assert_eq!(events[0].payload["basisKind"], kind);
        }
    }

    #[test]
    fn a_restored_checkpoint_must_be_the_record_checkpoint() {
        let mut request = file_save();
        request.basis = ContinuationBasis::RestoredCheckpoint {
            checkpoint_id: "cp-other".to_owned(),
        };
        assert!(matches!(
            ledger().schedule_continuation(&request, 100),
            Err(ContinuationError::Rejected(
                ContinuationDefect::CheckpointNotDeclared { .. }
            ))
        ));
    }

    #[test]
    fn a_repeated_identical_retry_is_not_a_new_attempt() {
        let mut request = failure(ContinuationDecision::Continue);
        request.attempt_history = vec![attempt("a1", "strategy-a", RecoveryOutcome::Failure)];
        request.basis = ContinuationBasis::MateriallyDifferentStrategy {
            strategy_fingerprint: "strategy-a".to_owned(),
        };
        assert!(matches!(
            ledger().schedule_continuation(&request, 100),
            Err(ContinuationError::Rejected(
                ContinuationDefect::RepeatedRetryIsNotNewAttempt { .. }
            ))
        ));
        let mut request = failure(ContinuationDecision::Continue);
        request.attempt_history = vec![attempt("a1", "strategy-a", RecoveryOutcome::Failure)];
        request.basis = ContinuationBasis::MateriallyDifferentStrategy {
            strategy_fingerprint: "strategy-b".to_owned(),
        };
        request.evidence_refs = vec!["ev-2".to_owned()];
        request.basis = ContinuationBasis::NewEvidence {
            evidence_refs: vec!["ev-2".to_owned()],
        };
        let record = ledger()
            .schedule_continuation(&request, 100)
            .expect("a new strategy with new evidence is a new attempt");
        assert_eq!(
            record.scheduled_checks(),
            vec![
                "diagnostic_output_capture",
                "stack_trace_reference_capture",
                "stable_failure_fingerprint",
                "failure_context_package",
                "diagnosis_or_repair"
            ]
        );
    }

    #[test]
    fn the_recovery_attempt_bound_forces_a_strategy_transformation() {
        let ledger = ledger();
        let mut request = failure(ContinuationDecision::Continue);
        request.recovery_attempt_policy = 2;
        request.attempt_history = vec![
            attempt("a1", "strategy-a", RecoveryOutcome::Failure),
            attempt("a2", "strategy-b", RecoveryOutcome::Failure),
            attempt("a3", "strategy-b", RecoveryOutcome::Failure),
        ];
        assert_eq!(request.material_attempts("fp-compile-1").len(), 2);
        let refused = ledger
            .schedule_continuation(&request, 100)
            .expect_err("bound");
        match refused {
            ContinuationError::Rejected(ContinuationDefect::RecoveryAttemptBoundReached {
                attempts,
                policy,
            }) => {
                assert_eq!(attempts, 2);
                assert_eq!(policy, 2);
            }
            other => panic!("unexpected {other:?}"),
        }
        for (offset, decision) in [
            ContinuationDecision::Backtrack,
            ContinuationDecision::Delegate,
            ContinuationDecision::Branch,
            ContinuationDecision::Escalate,
        ]
        .into_iter()
        .enumerate()
        {
            let mut transform = request.clone();
            transform.continuation_decision = Some(decision);
            // One source event authorizes one trigger identity; a transformed
            // attempt is a distinct continuation and so names its own source
            // event sequence.
            transform.source_event_sequence = request.source_event_sequence + offset as u64;
            transform.basis = ContinuationBasis::ChangedWorkerProfile {
                worker_role: "Debugging Worker".to_owned(),
                model_profile: "profile-2".to_owned(),
            };
            let record = ledger
                .schedule_continuation(&transform, 100 + offset as u64)
                .unwrap_or_else(|error| panic!("{decision:?}: {error}"));
            assert_eq!(record.scheduled_checks(), vec!["strategy_transformation"]);
        }
    }

    #[test]
    fn a_continuation_never_terminates_the_goal() {
        let mut request = failure(ContinuationDecision::Terminate);
        assert!(matches!(
            ledger().schedule_continuation(&request, 100),
            Err(ContinuationError::Rejected(
                ContinuationDefect::GoalTerminationIsNotContinuation
            ))
        ));
        request.continuation_decision = None;
        assert!(matches!(
            ledger().schedule_continuation(&request, 100),
            Err(ContinuationError::Rejected(
                ContinuationDefect::FailureDecisionRequired
            ))
        ));
    }

    #[test]
    fn a_non_failure_trigger_carries_no_failure_decision() {
        let mut request = file_save();
        request.continuation_decision = Some(ContinuationDecision::Continue);
        assert!(matches!(
            ledger().schedule_continuation(&request, 100),
            Err(ContinuationError::Rejected(
                ContinuationDefect::UnexpectedContinuationDecision { .. }
            ))
        ));
    }

    #[test]
    fn an_unbounded_recovery_policy_is_refused() {
        let mut request = failure(ContinuationDecision::Continue);
        request.recovery_attempt_policy = 0;
        assert!(matches!(
            ledger().schedule_continuation(&request, 100),
            Err(ContinuationError::Rejected(
                ContinuationDefect::RecoveryPolicyUnbounded
            ))
        ));
    }

    #[test]
    fn the_continuation_survives_ledger_reopen() {
        let path = std::env::temp_dir().join(format!(
            "nirman-m110-continuation-{}.sqlite",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let record = {
            let ledger = Ledger::open(&path).expect("open");
            ledger
                .schedule_continuation(&file_save(), 100)
                .expect("schedules")
        };
        {
            let reopened = Ledger::open(&path).expect("reopen");
            let stored = reopened
                .continuation_trigger(&record.trigger_id)
                .expect("read")
                .expect("present");
            assert_eq!(stored, record);
            let triggers = reopened
                .continuation_triggers_for_project("p1")
                .expect("list");
            assert_eq!(triggers, vec![record.clone()]);
            assert_eq!(reopened.schema_version().expect("version"), 14);
        }
        let _ = std::fs::remove_file(&path);
    }
}
