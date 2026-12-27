//! The SQLite execution ledger (TA §57.5).
//!
//! The ledger is the authoritative durable record of tasks, transitions,
//! events, checkpoints, and idempotent command results. `rusqlite` is used
//! behind a mutex and called from blocking threads only, which is the isolation
//! TA §57.1 permits for it.

use crate::capacity::WorkerLaunchCapacity;
use crate::continuity::BackgroundContinuityRecord;
use crate::coordination::{DependencyEdge, TaskClaim};
use crate::recovery::{RecoveryAuthority, RecoveryProposal};
use crate::session::{
    SessionReducer, SessionTransitionProposal, TaskTransition, TransitionActor, TransitionFence,
    TransitionProposal,
};
use crate::worker_lease::{
    WorkerAssignmentStatus, WorkerLaunchIntentRecord, WorkerLease, WorkerLeaseReclaim,
    WorkerProcessRecord, WorkerRunRecord, WorkerState,
};
use nirman_domain::attempt::ProviderRequestAttempt;
use nirman_domain::effects::{ExternalEffectRecord, ReconciliationState};
use nirman_domain::ids::EvidenceId;
use nirman_domain::lifecycle::{ProductLifecycleState, TaskExecutionState};
use nirman_domain::provider::{ProviderProfile, UsageRecord};
use nirman_domain::validation::ValidationPlan;
use nirman_evidence::{BuildGateRecord, GateStage, ValidationOutcome};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// The closed `SkillAdmission.decision` vocabulary (`nirman-schemas.md` §2.15).
const ADMISSION_DECISIONS: [&str; 4] = ["ADMITTED", "BLOCKED", "NOT_FOUND", "NOT_INVOCABLE"];
/// The closed `SkillInvocationRecord.outcome` vocabulary (§2.16).
const INVOCATION_OUTCOMES: [&str; 4] = ["COMPLETED", "FAILED", "CANCELLED", "BLOCKED"];
/// The closed platform capability classification (BS §79.4).
const CAPABILITY_STATES: [&str; 4] = ["AVAILABLE", "REPAIRABLE", "USER_REQUIRED", "UNAVAILABLE"];
/// The completed scan phase an `ADMITTED` admission requires (TA §78.2).
const SCAN_COMPLETED: &str = "SCANNED";
/// The admitted trust outcome an `ADMITTED` admission requires (TA §78.2).
const TRUST_ADMITTED: &str = "ADMITTED";

/// One durable skill event appended in the same SQLite transaction as the
/// `skill_admissions` or `skill_invocation_records` row that produced it
/// (TA §19.1, §57.5). A row and its event are never durable apart.
#[derive(Debug, Clone)]
pub struct SkillEvent<'a> {
    /// Durable event type, e.g. `skill.admission.decided`.
    pub event_type: &'a str,
    /// Task the event belongs to.
    pub task_id: Option<&'a str>,
    /// Event payload.
    pub payload: serde_json::Value,
}

/// The checked parts of one `SkillInvocationRecord` (`nirman-schemas.md` §2.16).
struct SkillInvocationParts {
    invocation_id: String,
    admission_id: String,
    skill_id: String,
    skill_version: String,
    session_id: String,
    task_id: String,
    worker_id: String,
    project_revision: String,
    environment_fingerprint: String,
    started_at: String,
    outcome: Option<String>,
    invalidated_by: Option<String>,
    completed_at: Option<String>,
    mutable_signature: String,
}

/// A durable task row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRecord {
    /// Task identity.
    pub task_id: String,
    /// Owning project.
    pub project_id: String,
    /// Current task-execution state.
    pub state: TaskExecutionState,
    /// Monotonic task revision.
    pub revision: u64,
    /// Creation time, epoch seconds.
    pub created_at: u64,
    /// Last update time, epoch seconds.
    pub updated_at: u64,
    /// Reason for the current state.
    pub reason: String,
}

/// A durable session-lifecycle row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRecord {
    /// Session identity.
    pub session_id: String,
    /// Owning project.
    pub project_id: String,
    /// Current session-lifecycle state (build spec §33.2).
    pub state: ProductLifecycleState,
    /// Monotonic session revision.
    pub revision: u64,
    /// Creation time, epoch seconds.
    pub created_at: u64,
    /// Last update time, epoch seconds.
    pub updated_at: u64,
    /// Reason for the current state.
    pub reason: String,
}

/// A durable event row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventRecord {
    /// Project scope.
    pub project_id: String,
    /// Per-project sequence number.
    pub sequence: u64,
    /// Event type.
    pub event_type: String,
    /// Related task, when the event concerns one.
    pub task_id: Option<String>,
    /// Event payload.
    pub payload: serde_json::Value,
    /// Recorded time, epoch seconds.
    pub recorded_at: u64,
}

/// A durable checkpoint row.
///
/// The row carries the identity and the revision binding of the canonical
/// `Checkpoint` record (schema §1.10) beside the task revision the row was taken
/// at, so a reader can tell which source revision a task may be resumed from
/// without loading the record body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointRecord {
    /// Checkpoint identity: the canonical `Checkpoint.id`.
    pub checkpoint_id: String,
    /// Owning task: the canonical `Checkpoint.taskId`.
    pub task_id: String,
    /// Owning project.
    pub project_id: String,
    /// Task revision at checkpoint time.
    pub revision: u64,
    /// Human-readable label.
    pub label: String,
    /// Creation time, epoch seconds.
    pub created_at: u64,
    /// The canonical `Checkpoint.tier` (`FILE` or `TASK`).
    pub tier: String,
    /// The canonical `Checkpoint.validity` (`VALID`, `STALE`, `INVALIDATED`).
    pub validity: String,
    /// The canonical `Checkpoint.retentionClass`.
    pub retention_class: String,
    /// The canonical `Checkpoint.revisionReference`.
    pub revision_reference: Option<String>,
    /// The canonical `Checkpoint.sourceFingerprint`.
    pub source_fingerprint: Option<String>,
    /// The canonical `Checkpoint.knownGood`: true only after a passing validation.
    pub known_good: bool,
    /// The canonical `Checkpoint.workspaceId`.
    pub workspace_id: Option<String>,
    /// The complete canonical record, as one JSON object.
    pub body: serde_json::Value,
}

/// A ledger failure.
#[derive(Debug)]
pub enum LedgerError {
    /// A SQLite failure.
    Sqlite(rusqlite::Error),
    /// The task does not exist.
    TaskNotFound(String),
    /// The transition is not permitted by technical architecture §5.1.
    InvalidTransition {
        /// Current state.
        from: TaskExecutionState,
        /// Requested state.
        to: TaskExecutionState,
    },
    /// The idempotency key was reused with a different request.
    IdempotencyConflict(String),
    /// A checkpoint record is not a canonical Checkpoint (schema §1.10).
    MalformedCheckpoint(String),
    /// A dependency edge would create a cycle.
    DependencyCycle {
        /// Dependent task.
        task_id: String,
        /// Task that must complete first.
        depends_on_task_id: String,
    },
    /// A dependency edge joins tasks of different projects.
    DependencyProjectMismatch {
        /// Dependent task.
        task_id: String,
        /// Task that must complete first.
        depends_on_task_id: String,
    },
    /// A transition actor label is not one of the canonical authority names.
    UnknownTransitionActor(String),
    /// A stored transition row does not carry a canonical state.
    MalformedTransition(String),
    /// The session does not exist.
    SessionNotFound(String),
    /// The session transition is not permitted by build spec §33.2.
    InvalidSessionTransition {
        /// Current state.
        from: ProductLifecycleState,
        /// Requested state.
        to: ProductLifecycleState,
    },
    /// A worker asked to begin execution of a task it holds no claim on.
    ClaimNotHeld {
        /// Task.
        task_id: String,
        /// Worker that asked.
        worker_id: String,
    },
    /// A launch intent omits a field the worker handshake binds.
    MalformedWorkerLaunchIntent(String),
    /// No worker run has that identity.
    WorkerRunNotFound(String),
    /// No worker lease has that identity.
    WorkerLeaseNotFound(String),
    /// The task already has a live worker lease; launching another would
    /// duplicate the worker (TA §27.3).
    WorkerLaunchAlreadyPending {
        /// Task.
        task_id: String,
        /// The live lease.
        lease_id: String,
    },
    /// The attempt is no longer live: it is terminal or already reclaimed.
    WorkerAttemptNotLive {
        /// Worker run.
        worker_run_id: String,
        /// The state that is not live.
        state: WorkerState,
    },
    /// A stale attempt tried to act after a higher lease epoch was minted.
    StaleWorkerLease {
        /// The lease that tried to act.
        lease_id: String,
        /// Its epoch.
        lease_epoch: u64,
        /// The current epoch of the task.
        current_lease_epoch: u64,
    },
    /// A heartbeat arrived at or after the lease expiry.
    ///
    /// The lease is no longer live: expiry is a trigger for liveness
    /// inspection and reclaim (TA §27.4), and renewing it from a late
    /// heartbeat would resurrect an attempt the supervisor must inspect.
    WorkerLeaseExpired {
        /// The expired lease.
        lease_id: String,
        /// The expiry the lease carried.
        expired_at: u64,
        /// The time the heartbeat presented.
        presented_at: u64,
    },
    /// A heartbeat sequence did not advance.
    HeartbeatOutOfOrder {
        /// The lease.
        lease_id: String,
        /// The stored sequence.
        stored: u64,
        /// The presented sequence.
        presented: u64,
    },
    /// A terminal outcome was requested with a state that is not terminal.
    NonTerminalWorkerState(WorkerState),
    /// A reclaimed attempt can never be recorded as completed.
    ReclaimedAttemptCannotComplete(String),
    /// A checkpoint names a project that does not own its task.
    CheckpointProjectMismatch {
        /// Task the checkpoint belongs to.
        task_id: String,
        /// Project the caller named.
        project_id: String,
        /// Project that actually owns the task.
        task_project_id: String,
    },
    /// No checkpoint has that identity.
    CheckpointNotFound(String),
    /// Only a VALID checkpoint can become known-good (TA §18).
    CheckpointNotValid {
        /// Checkpoint.
        checkpoint_id: String,
        /// Its stored validity.
        validity: String,
    },
    /// A checkpoint's restore target no longer resolves (BS §11.5).
    CheckpointRestoreReferenceUnresolved {
        /// Checkpoint.
        checkpoint_id: String,
        /// The restore reference that did not resolve.
        restore_reference: String,
    },
    /// No task-graph node has that identity in the project.
    TaskGraphNodeNotFound {
        /// Project.
        project_id: String,
        /// Node (task) identity.
        task_id: String,
    },
    /// A task-graph node cannot complete without an evidence-bearing output.
    NodeCompletionWithoutEvidence {
        /// Project.
        project_id: String,
        /// Node.
        task_id: String,
    },
    /// A terminal task-graph node cannot move to another status.
    TaskGraphNodeTerminal {
        /// Project.
        project_id: String,
        /// Node.
        task_id: String,
        /// Its terminal status.
        status: String,
    },
    /// A stored graph token is not a member of its closed schema set.
    UnknownGraphToken {
        /// Field the token belongs to.
        field: String,
        /// The offending token.
        token: String,
    },
    /// A recovery attempt names a continuation decision its record does not
    /// justify (SCHEMAS §2.14).
    InvalidContinuationDecision {
        /// The decision token.
        decision: String,
        /// Why it was rejected.
        reason: String,
    },
    /// A runtime tick was replayed with a different decision payload.
    RuntimeTickConflict(String),
    /// A runtime tick carries no idempotency identity.
    InvalidRuntimeTick(String),
    /// A proposal named a task or session revision the ledger no longer holds.
    ///
    /// A stale revision is rejected rather than re-anchored: the proposer
    /// reasoned about state that has already moved (TA §45.1).
    StaleTransitionRevision {
        /// The task or session the proposal named.
        entity_id: String,
        /// The revision the proposer observed.
        expected: u64,
        /// The revision the ledger holds.
        observed: u64,
    },
    /// A proposal carried a lease identity a higher fencing epoch has voided.
    TransitionFenceRejected {
        /// The lease that tried to act.
        lease_id: String,
        /// The epoch the proposer presented.
        lease_epoch: u64,
        /// The epoch that currently fences the task.
        current_lease_epoch: u64,
    },
    /// A completion-class transition carried no evidence reference.
    TransitionWithoutEvidence {
        /// The task.
        task_id: String,
        /// The requested state.
        state: TaskExecutionState,
    },
    /// An evidence reference is empty or blank.
    MalformedEvidenceReference(String),
    /// A worker handshake did not present the digest of its committed launch
    /// record (TA §5.2).
    WorkerHandshakeDigestMismatch {
        /// Worker run the handshake came from.
        worker_run_id: String,
    },
    /// A worker handshake arrived where no handshake is awaited.
    WorkerNotAwaitingHandshake {
        /// Worker run the handshake came from.
        worker_run_id: String,
        /// Its current state.
        state: WorkerState,
    },
    /// A launch intent names a task that cannot host a worker.
    TaskNotRunnableForLaunch {
        /// Task.
        task_id: String,
        /// Its current state.
        state: TaskExecutionState,
    },
    /// The physical capacity envelope refuses another launch.
    CapacityExhausted {
        /// The saturated scope: `global`, `task`, `workspace`, or `provider`.
        scope: &'static str,
        /// The limit that is already reached.
        limit: u64,
    },
    /// A checkpoint claims known-good without bound validation evidence
    /// (BS §11.5).
    CheckpointKnownGoodWithoutEvidence {
        /// Checkpoint.
        checkpoint_id: String,
        /// Why the claim was refused.
        reason: String,
    },
    /// No approval request has that identity.
    ApprovalRequestNotFound(String),
    /// The approval request is no longer pending.
    ApprovalRequestResolved {
        /// Request.
        request_id: String,
        /// Its durable state.
        state: String,
    },
    /// The approval request was answered against another projection revision.
    StaleProjectionRevision {
        /// The revision the caller expected.
        expected: u64,
        /// The revision the ledger holds.
        observed: u64,
    },
    /// The bound context of the approval request changed, so it expired instead
    /// of resolving (BS §26.13).
    ApprovalContextChanged(String),
    /// The approval request's expiry clock elapsed before it was answered.
    ApprovalRequestExpired(String),
    /// The request does not offer the chosen outcome.
    ApprovalChoiceNotOffered {
        /// Request.
        request_id: String,
        /// The offered choice token.
        choice: String,
    },
    /// An approval record is incomplete for the state it claims.
    MalformedApprovalRequest(String),
    /// A task-graph node declares a quorum threshold it cannot use.
    InvalidQuorumCount {
        /// Node.
        task_id: String,
        /// Its join policy.
        join_policy: String,
        /// The declared threshold.
        quorum_count: u32,
        /// The number of dependencies the threshold must fall within.
        dependencies: u32,
    },
    /// No durable conversation has that identity.
    ConversationNotFound(String),
    /// A conversation record does not carry the canonical aggregate.
    MalformedConversation(String),
    /// The conversation's durable lineage does not agree with itself
    /// (BS §82, TA §86.2).
    ConversationIncoherent {
        /// Conversation.
        conversation_id: String,
        /// What disagrees.
        reason: String,
    },
    /// A continuation was attempted while a requirement or decision proposal is
    /// still unsettled (BS §82).
    ConversationUnsettledProposal {
        /// Conversation.
        conversation_id: String,
        /// `requirement` or `decision`.
        kind: String,
        /// The unsettled proposal.
        proposal_id: String,
    },
    /// A pending `USER_REQUIRED` rebase blocks continuation until it is
    /// resolved (BS §82.1).
    ConversationPendingUserResolution {
        /// Conversation.
        conversation_id: String,
        /// The pending rebase record.
        record_id: String,
    },
    /// A continuation decision was resolved against an older conversation
    /// state.
    ConversationStaleDecision {
        /// Conversation.
        conversation_id: String,
    },
    /// A conversation write would move the aggregate to an incompatible
    /// revision.
    ConversationRevisionConflict {
        /// Conversation.
        conversation_id: String,
        /// The revision the caller expected, when it named one.
        expected: Option<u64>,
        /// The revision the ledger holds.
        observed: u64,
    },
    /// A task instruction named a task revision that has moved.
    StaleTaskRevision {
        /// Task.
        task_id: String,
        /// The revision the caller expected.
        expected: u64,
        /// The revision the ledger holds.
        observed: u64,
    },
    /// A `BuildGateRecord` failed validation or had a malformed stored field.
    InvalidBuildGate(String),
    /// A `ValidationPlan` failed validation or had a malformed stored field.
    InvalidValidationPlan(String),
    /// A skill admission or invocation record is malformed, or re-records an
    /// immutable identity (TA §19.1, §57.5).
    InvalidSkillRecord(String),
}

impl std::fmt::Display for LedgerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sqlite(e) => write!(f, "ledger error: {e}"),
            Self::TaskNotFound(id) => write!(f, "task {id} not found"),
            Self::InvalidTransition { from, to } => {
                write!(f, "transition {from} -> {to} is not permitted")
            }
            Self::IdempotencyConflict(key) => {
                write!(
                    f,
                    "idempotency key {key} was reused with a different request"
                )
            }
            Self::MalformedCheckpoint(detail) => {
                write!(f, "malformed checkpoint record: {detail}")
            }
            Self::DependencyCycle {
                task_id,
                depends_on_task_id,
            } => write!(
                f,
                "dependency {task_id} -> {depends_on_task_id} would create a cycle"
            ),
            Self::DependencyProjectMismatch {
                task_id,
                depends_on_task_id,
            } => write!(
                f,
                "dependency {task_id} -> {depends_on_task_id} joins different projects"
            ),
            Self::UnknownTransitionActor(token) => {
                write!(f, "'{token}' is not a canonical transition actor")
            }
            Self::MalformedTransition(detail) => {
                write!(f, "malformed transition row: {detail}")
            }
            Self::SessionNotFound(id) => write!(f, "session {id} not found"),
            Self::InvalidSessionTransition { from, to } => {
                write!(f, "session transition {from} -> {to} is not permitted")
            }
            Self::ClaimNotHeld { task_id, worker_id } => {
                write!(f, "worker {worker_id} holds no claim on task {task_id}")
            }
            Self::MalformedWorkerLaunchIntent(detail) => {
                write!(f, "malformed worker launch intent: {detail}")
            }
            Self::WorkerRunNotFound(id) => write!(f, "worker run {id} not found"),
            Self::WorkerLeaseNotFound(id) => write!(f, "worker lease {id} not found"),
            Self::WorkerLaunchAlreadyPending { task_id, lease_id } => write!(
                f,
                "task {task_id} already has a live worker lease {lease_id}"
            ),
            Self::WorkerAttemptNotLive {
                worker_run_id,
                state,
            } => write!(
                f,
                "worker run {worker_run_id} is not live (state {})",
                state.as_str()
            ),
            Self::StaleWorkerLease {
                lease_id,
                lease_epoch,
                current_lease_epoch,
            } => write!(
                f,
                "lease {lease_id} epoch {lease_epoch} is fenced by epoch {current_lease_epoch}"
            ),
            Self::HeartbeatOutOfOrder {
                lease_id,
                stored,
                presented,
            } => write!(
                f,
                "lease {lease_id} heartbeat {presented} does not advance stored {stored}"
            ),
            Self::WorkerLeaseExpired {
                lease_id,
                expired_at,
                presented_at,
            } => write!(
                f,
                "lease {lease_id} expired at {expired_at}; the heartbeat at {presented_at} cannot renew it"
            ),
            Self::NonTerminalWorkerState(state) => {
                write!(f, "{} is not a terminal worker state", state.as_str())
            }
            Self::ReclaimedAttemptCannotComplete(id) => {
                write!(
                    f,
                    "reclaimed worker run {id} cannot be recorded as completed"
                )
            }
            Self::CheckpointProjectMismatch {
                task_id,
                project_id,
                task_project_id,
            } => write!(
                f,
                "task {task_id} belongs to project {task_project_id}, not {project_id}"
            ),
            Self::CheckpointNotFound(id) => write!(f, "checkpoint {id} not found"),
            Self::CheckpointNotValid {
                checkpoint_id,
                validity,
            } => write!(f, "checkpoint {checkpoint_id} is {validity}, not VALID"),
            Self::CheckpointRestoreReferenceUnresolved {
                checkpoint_id,
                restore_reference,
            } => write!(
                f,
                "checkpoint {checkpoint_id} restore reference {restore_reference} does not resolve"
            ),
            Self::TaskGraphNodeNotFound {
                project_id,
                task_id,
            } => {
                write!(
                    f,
                    "task-graph node {task_id} not found in project {project_id}"
                )
            }
            Self::NodeCompletionWithoutEvidence {
                project_id,
                task_id,
            } => write!(
                f,
                "task-graph node {task_id} in project {project_id} cannot complete without evidence-bearing output"
            ),
            Self::TaskGraphNodeTerminal {
                project_id,
                task_id,
                status,
            } => write!(
                f,
                "task-graph node {task_id} in project {project_id} is terminal ({status})"
            ),
            Self::UnknownGraphToken { field, token } => {
                write!(f, "'{token}' is not a member of the closed set for {field}")
            }
            Self::InvalidContinuationDecision { decision, reason } => {
                write!(f, "continuation decision {decision} is invalid: {reason}")
            }
            Self::RuntimeTickConflict(key) => {
                write!(
                    f,
                    "runtime tick {key} was replayed with a different decision"
                )
            }
            Self::InvalidRuntimeTick(detail) => write!(f, "invalid runtime tick: {detail}"),
            Self::StaleTransitionRevision {
                entity_id,
                expected,
                observed,
            } => write!(
                f,
                "{entity_id} is at revision {observed}, not the proposed revision {expected}"
            ),
            Self::TransitionFenceRejected {
                lease_id,
                lease_epoch,
                current_lease_epoch,
            } => write!(
                f,
                "lease {lease_id} epoch {lease_epoch} is fenced by epoch {current_lease_epoch}"
            ),
            Self::TransitionWithoutEvidence { task_id, state } => write!(
                f,
                "task {task_id} cannot enter {} without an evidence reference",
                state.as_str()
            ),
            Self::MalformedEvidenceReference(detail) => {
                write!(f, "malformed evidence reference: {detail}")
            }
            Self::WorkerHandshakeDigestMismatch { worker_run_id } => write!(
                f,
                "worker run {worker_run_id} did not present the digest of its launch record"
            ),
            Self::WorkerNotAwaitingHandshake {
                worker_run_id,
                state,
            } => write!(
                f,
                "worker run {worker_run_id} is not awaiting a handshake (state {})",
                state.as_str()
            ),
            Self::TaskNotRunnableForLaunch { task_id, state } => write!(
                f,
                "task {task_id} cannot host a worker in state {}",
                state.as_str()
            ),
            Self::CapacityExhausted { scope, limit } => {
                write!(f, "the {scope} launch capacity of {limit} is exhausted")
            }
            Self::CheckpointKnownGoodWithoutEvidence {
                checkpoint_id,
                reason,
            } => write!(
                f,
                "checkpoint {checkpoint_id} cannot be known-good: {reason}"
            ),
            Self::ApprovalRequestNotFound(id) => write!(f, "approval request {id} not found"),
            Self::ApprovalRequestResolved { request_id, state } => {
                write!(f, "approval request {request_id} is already {state}")
            }
            Self::StaleProjectionRevision { expected, observed } => write!(
                f,
                "the approval was answered against revision {expected}, not the current {observed}"
            ),
            Self::ApprovalContextChanged(id) => write!(
                f,
                "approval request {id} expired: its bound context changed"
            ),
            Self::ApprovalRequestExpired(id) => {
                write!(f, "approval request {id} expired on its clock")
            }
            Self::ApprovalChoiceNotOffered { request_id, choice } => write!(
                f,
                "approval request {request_id} does not offer the {choice} outcome"
            ),
            Self::MalformedApprovalRequest(detail) => {
                write!(f, "malformed approval request: {detail}")
            }
            Self::InvalidQuorumCount {
                task_id,
                join_policy,
                quorum_count,
                dependencies,
            } => write!(
                f,
                "task-graph node {task_id} declares {join_policy} with quorum {quorum_count} over {dependencies} dependencies"
            ),
            Self::ConversationNotFound(id) => write!(f, "conversation {id} not found"),
            Self::MalformedConversation(detail) => {
                write!(f, "malformed conversation record: {detail}")
            }
            Self::ConversationIncoherent {
                conversation_id,
                reason,
            } => write!(f, "conversation {conversation_id} is incoherent: {reason}"),
            Self::ConversationUnsettledProposal {
                conversation_id,
                kind,
                proposal_id,
            } => write!(
                f,
                "conversation {conversation_id} has an unsettled {kind} proposal {proposal_id}"
            ),
            Self::ConversationPendingUserResolution {
                conversation_id,
                record_id,
            } => write!(
                f,
                "conversation {conversation_id} waits on user resolution of rebase {record_id}"
            ),
            Self::ConversationStaleDecision { conversation_id } => write!(
                f,
                "the continuation decision for conversation {conversation_id} is stale"
            ),
            Self::ConversationRevisionConflict {
                conversation_id,
                expected,
                observed,
            } => write!(
                f,
                "conversation {conversation_id} is at revision {observed}, not {expected:?}"
            ),
            Self::StaleTaskRevision {
                task_id,
                expected,
                observed,
            } => write!(
                f,
                "task {task_id} is at revision {observed}, not the instruction's {expected}"
            ),
            Self::InvalidBuildGate(reason) => write!(f, "invalid build gate record: {reason}"),
            Self::InvalidValidationPlan(reason) => {
                write!(f, "invalid validation plan: {reason}")
            }
            Self::InvalidSkillRecord(reason) => write!(f, "invalid skill record: {reason}"),
        }
    }
}

impl std::error::Error for LedgerError {}

impl From<rusqlite::Error> for LedgerError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Sqlite(value)
    }
}

/// The checkpoint tier of a checkpoint taken around a task step (schema §1.10).
const CHECKPOINT_TIER_TASK: &str = "TASK";

/// A checkpoint whose revision is still the current revision.
const CHECKPOINT_VALIDITY_VALID: &str = "VALID";

/// A checkpoint taken at a revision that has since moved.
const CHECKPOINT_VALIDITY_STALE: &str = "STALE";

/// The retention class of a checkpoint that has not yet been superseded.
const CHECKPOINT_RETENTION_RECENT: &str = "RECENT";

/// Checkpoints of one task, newest first.
const CHECKPOINT_SELECT: &str = concat!(
    "SELECT checkpoint_id, task_id, project_id, revision, label, created_at, tier, validity, retention_class, revision_reference, source_fingerprint, known_good, workspace_id, body ",
    "FROM checkpoints WHERE task_id = ?1 ORDER BY created_at DESC, checkpoint_id DESC",
);

/// The newest VALID checkpoint of one project.
const CHECKPOINT_SELECT_BY_PROJECT: &str = concat!(
    "SELECT checkpoint_id, task_id, project_id, revision, label, created_at, tier, validity, retention_class, revision_reference, source_fingerprint, known_good, workspace_id, body ",
    "FROM checkpoints WHERE project_id = ?1 AND validity = ?2 ",
    "ORDER BY created_at DESC, checkpoint_id DESC LIMIT 1",
);

/// The SQLite execution ledger.
pub struct Ledger {
    connection: Mutex<Connection>,
}

pub(crate) fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

impl Ledger {
    /// Open or create a ledger at `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, LedgerError> {
        let connection = Connection::open(path)?;
        Self::from_connection(connection)
    }

    /// Open an in-memory ledger, for tests.
    pub fn open_in_memory() -> Result<Self, LedgerError> {
        Self::from_connection(Connection::open_in_memory()?)
    }

    fn from_connection(connection: Connection) -> Result<Self, LedgerError> {
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        let ledger = Self {
            connection: Mutex::new(connection),
        };
        ledger.migrate()?;
        Ok(ledger)
    }

    fn migrate(&self) -> Result<(), LedgerError> {
        let mut guard = self.connection.lock().expect("ledger mutex");
        // One transaction for the whole migration: a crash cannot leave the
        // schema half-applied with a version already recorded (TA §57.5:
        // durable records use migrations, atomic writes, and schema versions).
        let migration = guard.transaction()?;
        let connection: &Connection = &migration;
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS tasks (
                task_id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                state TEXT NOT NULL,
                revision INTEGER NOT NULL,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                reason TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS tasks_by_project ON tasks(project_id);
            CREATE TABLE IF NOT EXISTS task_transitions (
                transition_id INTEGER PRIMARY KEY AUTOINCREMENT,
                task_id TEXT NOT NULL,
                from_state TEXT,
                to_state TEXT NOT NULL,
                reason TEXT NOT NULL,
                actor TEXT NOT NULL,
                event_sequence INTEGER NOT NULL,
                recorded_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS events (
                project_id TEXT NOT NULL,
                sequence INTEGER NOT NULL,
                event_type TEXT NOT NULL,
                task_id TEXT,
                payload TEXT NOT NULL,
                recorded_at INTEGER NOT NULL,
                PRIMARY KEY (project_id, sequence)
            );
            CREATE TABLE IF NOT EXISTS checkpoints (
                checkpoint_id TEXT PRIMARY KEY,
                task_id TEXT NOT NULL,
                project_id TEXT NOT NULL,
                revision INTEGER NOT NULL,
                label TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                tier TEXT NOT NULL DEFAULT 'TASK',
                validity TEXT NOT NULL DEFAULT 'VALID',
                retention_class TEXT NOT NULL DEFAULT 'RECENT',
                revision_reference TEXT,
                source_fingerprint TEXT,
                known_good INTEGER NOT NULL DEFAULT 0,
                workspace_id TEXT,
                body TEXT NOT NULL DEFAULT '{}'
            );
            CREATE INDEX IF NOT EXISTS checkpoints_by_project
                ON checkpoints(project_id);
            CREATE TABLE IF NOT EXISTS idempotency (
                key TEXT PRIMARY KEY,
                request_fingerprint TEXT NOT NULL,
                response TEXT NOT NULL,
                recorded_at INTEGER NOT NULL
            );
            -- Schema version 2: provider profiles and the durable provider
            -- request, effect, and usage records of M3 (TA §24.4, §24.6, §36.4).
            CREATE TABLE IF NOT EXISTS provider_profiles (
                provider_profile_id TEXT PRIMARY KEY,
                enabled INTEGER NOT NULL,
                body TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS provider_attempts (
                attempt_id TEXT PRIMARY KEY,
                logical_request_id TEXT NOT NULL,
                provider_profile_id TEXT NOT NULL,
                model_id TEXT NOT NULL,
                attempt_state TEXT NOT NULL,
                started_at INTEGER NOT NULL,
                completed_at INTEGER,
                body TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS provider_attempts_by_request
                ON provider_attempts(logical_request_id);
            CREATE TABLE IF NOT EXISTS external_effects (
                effect_id TEXT PRIMARY KEY,
                operation_type TEXT NOT NULL,
                request_state TEXT NOT NULL,
                reconciliation_state TEXT NOT NULL,
                response_reference TEXT,
                body TEXT NOT NULL,
                recorded_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS usage_records (
                usage_id TEXT PRIMARY KEY,
                task_id TEXT NOT NULL,
                worker_id TEXT NOT NULL,
                provider_request_id TEXT,
                resource_class TEXT NOT NULL,
                observed_amount INTEGER,
                attribution_status TEXT NOT NULL,
                body TEXT NOT NULL,
                recorded_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS usage_records_by_task ON usage_records(task_id);
            "#,
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (1, ?1)",
            params![now_epoch() as i64],
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (2, ?1)",
            params![now_epoch() as i64],
        )?;
        // Schema version 3: checkpoints carry the canonical record of schema
        // §1.10, so a checkpoint taken before a mutation names the source
        // revision it was taken at (BS §11.5, §27.6).
        for column in [
            "tier TEXT NOT NULL DEFAULT 'TASK'",
            "validity TEXT NOT NULL DEFAULT 'VALID'",
            "retention_class TEXT NOT NULL DEFAULT 'RECENT'",
            "revision_reference TEXT",
            "source_fingerprint TEXT",
            "known_good INTEGER NOT NULL DEFAULT 0",
            "workspace_id TEXT",
            "body TEXT NOT NULL DEFAULT '{}'",
        ] {
            connection
                .execute_batch(&format!("ALTER TABLE checkpoints ADD COLUMN {column}"))
                .or_else(|error| match error {
                    // A ledger created by this build already has the column.
                    rusqlite::Error::SqliteFailure(_, Some(ref message))
                        if message.contains("duplicate column name") =>
                    {
                        Ok(())
                    }
                    other => Err(other),
                })?;
        }
        connection.execute_batch(
            "CREATE INDEX IF NOT EXISTS checkpoints_by_project ON checkpoints(project_id);",
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (3, ?1)",
            params![now_epoch() as i64],
        )?;
        // Schema version 4: the derived background-continuity projection
        // (BS §77) and the M8 multi-worker coordination store: dependency
        // edges, atomic claims, and per-task lease epochs (TA §6.3, ADR-110).
        // The continuity projection carries no authority over task state.
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS continuity_projections (
                continuity_id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                aggregate_state TEXT NOT NULL,
                state_version INTEGER NOT NULL,
                body TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS continuity_by_task
                ON continuity_projections(project_id, task_id);
            CREATE TABLE IF NOT EXISTS task_dependencies (
                task_id TEXT NOT NULL,
                depends_on_task_id TEXT NOT NULL,
                project_id TEXT NOT NULL,
                PRIMARY KEY (task_id, depends_on_task_id)
            );
            CREATE INDEX IF NOT EXISTS dependencies_by_dependency
                ON task_dependencies(depends_on_task_id);
            CREATE TABLE IF NOT EXISTS task_claims (
                task_id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                worker_id TEXT NOT NULL,
                claim_token TEXT NOT NULL UNIQUE,
                lease_epoch INTEGER NOT NULL,
                claimed_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS claims_by_worker ON task_claims(worker_id);
            CREATE TABLE IF NOT EXISTS task_claim_epochs (
                task_id TEXT PRIMARY KEY,
                next_epoch INTEGER NOT NULL
            );
            "#,
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (4, ?1)",
            params![now_epoch() as i64],
        )?;
        // Schema version 5: the session-lifecycle rows of `LifecycleAuthority`
        // (TA §36.2, §45.1, §57.12). Task and session transitions share one
        // commit path, the `SessionReducer`.
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS sessions (
                session_id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                state TEXT NOT NULL,
                revision INTEGER NOT NULL,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                reason TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS sessions_by_project ON sessions(project_id);
            "#,
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (5, ?1)",
            params![now_epoch() as i64],
        )?;
        // Schema version 6: worker launch intents, leases, and process records
        // (TA §27.3, §27.4; `WorkerLease` SCHEMAS §2.116), and the event stream
        // of an external effect, which is not project-scoped (TA §36.4). The
        // partial unique index is the storage-level guarantee that one task has
        // at most one live lease, so a restart cannot duplicate a worker.
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS worker_runs (
                worker_run_id TEXT PRIMARY KEY,
                lease_id TEXT NOT NULL,
                project_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                node_id TEXT NOT NULL,
                workspace TEXT NOT NULL,
                role TEXT NOT NULL,
                execution_profile TEXT NOT NULL,
                model_profile_id TEXT NOT NULL,
                pipe_name TEXT NOT NULL,
                executable_path TEXT NOT NULL,
                executable_version TEXT NOT NULL,
                attempt_id INTEGER NOT NULL,
                lease_epoch INTEGER NOT NULL,
                worker_state TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                UNIQUE (task_id, attempt_id)
            );
            CREATE INDEX IF NOT EXISTS worker_runs_by_task ON worker_runs(task_id);
            CREATE TABLE IF NOT EXISTS worker_leases (
                lease_id TEXT PRIMARY KEY,
                worker_run_id TEXT NOT NULL,
                project_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                node_id TEXT NOT NULL,
                workspace TEXT NOT NULL,
                process_id INTEGER,
                attempt_id INTEGER NOT NULL,
                lease_epoch INTEGER NOT NULL,
                lease_start INTEGER NOT NULL,
                lease_expiry INTEGER NOT NULL,
                heartbeat_sequence INTEGER NOT NULL,
                resource_snapshot TEXT,
                cancellation_state TEXT,
                assignment_status TEXT NOT NULL,
                reclaimed_by_epoch INTEGER,
                updated_at INTEGER NOT NULL,
                UNIQUE (task_id, attempt_id)
            );
            CREATE UNIQUE INDEX IF NOT EXISTS one_live_lease_per_task
                ON worker_leases(task_id)
                WHERE assignment_status IN ('assigned', 'active');
            CREATE TABLE IF NOT EXISTS worker_lease_epochs (
                task_id TEXT PRIMARY KEY,
                last_epoch INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS worker_processes (
                worker_run_id TEXT NOT NULL,
                attempt_id INTEGER NOT NULL,
                lease_id TEXT NOT NULL,
                lease_epoch INTEGER NOT NULL,
                process_id INTEGER NOT NULL,
                started_at INTEGER NOT NULL,
                ended_at INTEGER,
                outcome TEXT,
                exit_code INTEGER,
                PRIMARY KEY (worker_run_id, attempt_id)
            );
            CREATE TABLE IF NOT EXISTS external_effect_events (
                effect_event_id INTEGER PRIMARY KEY AUTOINCREMENT,
                effect_id TEXT NOT NULL,
                event_type TEXT NOT NULL,
                payload TEXT NOT NULL,
                recorded_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS external_effect_events_by_effect
                ON external_effect_events(effect_id);
            "#,
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (6, ?1)",
            params![now_epoch() as i64],
        )?;
        // Schema version 7 (additive; milestones M16, M18, M25, M34, M123):
        // strategy history (`RecoveryAttempt`, SCHEMAS §2.14), durable
        // task-graph nodes and edges (`TaskNode`, SCHEMAS §1.60), idempotent
        // runtime-tick decisions (TA §7.1), and per-project fair-share state
        // (TA §7.2). No earlier table or column is rewritten.
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS recovery_attempts (
                attempt_id TEXT PRIMARY KEY,
                task_id TEXT NOT NULL,
                failure_fingerprint TEXT NOT NULL,
                strategy_fingerprint TEXT NOT NULL,
                recovery_level INTEGER NOT NULL,
                checkpoint_id TEXT,
                checkpoint_restored INTEGER NOT NULL,
                outcome TEXT NOT NULL,
                continuation_decision TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                body TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS recovery_attempts_by_task
                ON recovery_attempts(task_id, created_at);
            CREATE TABLE IF NOT EXISTS task_graph_nodes (
                project_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                phase_id TEXT NOT NULL,
                kind TEXT NOT NULL,
                status TEXT NOT NULL,
                assigned_worker TEXT,
                failure_fingerprint TEXT,
                attempt_count INTEGER NOT NULL,
                started_at INTEGER,
                completed_at INTEGER,
                updated_at INTEGER NOT NULL,
                body TEXT NOT NULL,
                PRIMARY KEY (project_id, task_id)
            );
            CREATE INDEX IF NOT EXISTS task_graph_nodes_by_phase
                ON task_graph_nodes(project_id, phase_id);
            CREATE INDEX IF NOT EXISTS task_graph_nodes_by_status
                ON task_graph_nodes(project_id, status);
            CREATE TABLE IF NOT EXISTS task_graph_edges (
                project_id TEXT NOT NULL,
                from_task_id TEXT NOT NULL,
                to_task_id TEXT NOT NULL,
                PRIMARY KEY (project_id, from_task_id, to_task_id)
            );
            CREATE INDEX IF NOT EXISTS task_graph_edges_by_dependent
                ON task_graph_edges(project_id, to_task_id);
            CREATE TABLE IF NOT EXISTS runtime_ticks (
                tick_key TEXT PRIMARY KEY,
                project_id TEXT,
                input_watermark INTEGER NOT NULL,
                decision TEXT NOT NULL,
                next_action TEXT NOT NULL,
                recorded_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS project_scheduling_state (
                project_id TEXT PRIMARY KEY,
                weight INTEGER NOT NULL,
                virtual_runtime INTEGER NOT NULL,
                last_selected_at INTEGER,
                updated_at INTEGER NOT NULL
            );
            "#,
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (7, ?1)",
            params![now_epoch() as i64],
        )?;
        // Schema version 8 (additive; milestones M21, M25, M31): the durable
        // launch-capacity reservations a runtime tick commits before it selects
        // work (TA §27.3, BS §26.3) and the durable approval store of BS §26.13
        // — one request row per pending decision and one grant row per
        // affirmative answer. No earlier table or column is rewritten.
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS launch_reservations (
                reservation_id TEXT PRIMARY KEY,
                tick_key TEXT NOT NULL,
                project_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                workspace TEXT NOT NULL,
                provider_slot TEXT,
                reserved_at INTEGER NOT NULL,
                expires_at INTEGER NOT NULL,
                released_at INTEGER
            );
            CREATE UNIQUE INDEX IF NOT EXISTS one_live_reservation_per_task
                ON launch_reservations(task_id) WHERE released_at IS NULL;
            CREATE UNIQUE INDEX IF NOT EXISTS one_live_reservation_per_workspace
                ON launch_reservations(workspace) WHERE released_at IS NULL;
            CREATE INDEX IF NOT EXISTS launch_reservations_by_tick
                ON launch_reservations(tick_key);
            CREATE TABLE IF NOT EXISTS approval_requests (
                request_id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                session_id TEXT,
                workspace_id TEXT NOT NULL,
                task_revision INTEGER NOT NULL,
                policy_revision INTEGER NOT NULL,
                bound_action_hash TEXT NOT NULL,
                bound_action TEXT NOT NULL,
                worker_role TEXT NOT NULL,
                path_or_destination TEXT,
                policy_rule TEXT NOT NULL,
                risk_class TEXT NOT NULL,
                policy_outcome TEXT NOT NULL,
                risk_explanation TEXT NOT NULL,
                requested_data TEXT NOT NULL,
                predicted_side_effect TEXT NOT NULL,
                policy_context_ref TEXT,
                credential_reference TEXT,
                choices TEXT NOT NULL,
                projection_revision INTEGER NOT NULL,
                state TEXT NOT NULL,
                resolved_choice TEXT,
                resolved_scope TEXT,
                resolved_session_id TEXT,
                expiry_reason TEXT,
                expiry_seconds INTEGER NOT NULL,
                created_at INTEGER NOT NULL,
                expires_at INTEGER NOT NULL,
                resolved_at INTEGER,
                body TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS approval_requests_by_project
                ON approval_requests(project_id, state);
            CREATE INDEX IF NOT EXISTS approval_requests_by_task
                ON approval_requests(task_id, created_at);
            CREATE TABLE IF NOT EXISTS approval_grants (
                grant_id TEXT PRIMARY KEY,
                request_id TEXT NOT NULL,
                project_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                workspace_id TEXT NOT NULL,
                bound_action_hash TEXT NOT NULL,
                task_revision INTEGER NOT NULL,
                policy_revision INTEGER NOT NULL,
                scope TEXT NOT NULL,
                session_id TEXT,
                projection_revision INTEGER NOT NULL,
                granted_at INTEGER NOT NULL,
                consumed_at INTEGER,
                body TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS approval_grants_by_request
                ON approval_grants(request_id);
            CREATE INDEX IF NOT EXISTS approval_grants_by_action
                ON approval_grants(task_id, bound_action_hash);
            "#,
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (8, ?1)",
            params![now_epoch() as i64],
        )?;
        // Schema version 9 (additive; milestone M121): the durable conversation
        // store of BS §82 / TA §86. The aggregate and each of its owned records
        // are stored with the typed columns the control plane must reason about
        // — identity, revision binding, message order, proposal settlement, task
        // links, rebase records, and continuation commits — beside the canonical
        // record body, so a reopened ledger restores an identical aggregate.
        // No earlier table or column is rewritten.
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS conversations (
                conversation_id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                project_revision_id TEXT NOT NULL,
                expected_project_revision TEXT NOT NULL,
                conversation_revision INTEGER NOT NULL,
                active_goal TEXT,
                coherence_state TEXT NOT NULL,
                message_count INTEGER NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                body TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS conversations_by_project
                ON conversations(project_id, updated_at);
            CREATE TABLE IF NOT EXISTS conversation_messages (
                conversation_id TEXT NOT NULL,
                message_id TEXT NOT NULL,
                sequence INTEGER NOT NULL,
                role TEXT NOT NULL,
                content_reference TEXT NOT NULL,
                attachment_ids TEXT NOT NULL,
                source_event_id TEXT NOT NULL,
                created_at TEXT NOT NULL,
                body TEXT NOT NULL,
                PRIMARY KEY (conversation_id, message_id)
            );
            CREATE UNIQUE INDEX IF NOT EXISTS conversation_message_sequence
                ON conversation_messages(conversation_id, sequence);
            CREATE TABLE IF NOT EXISTS conversation_proposals (
                conversation_id TEXT NOT NULL,
                proposal_kind TEXT NOT NULL,
                proposal_id TEXT NOT NULL,
                proposal_status TEXT NOT NULL,
                canonical_id TEXT,
                ordinal INTEGER NOT NULL,
                body TEXT NOT NULL,
                PRIMARY KEY (conversation_id, proposal_kind, proposal_id)
            );
            CREATE INDEX IF NOT EXISTS conversation_proposals_by_status
                ON conversation_proposals(conversation_id, proposal_status);
            CREATE TABLE IF NOT EXISTS conversation_task_links (
                conversation_id TEXT NOT NULL,
                link_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                relationship TEXT NOT NULL,
                project_revision TEXT NOT NULL,
                created_at TEXT NOT NULL,
                body TEXT NOT NULL,
                PRIMARY KEY (conversation_id, link_id)
            );
            CREATE INDEX IF NOT EXISTS conversation_task_links_by_task
                ON conversation_task_links(task_id);
            CREATE TABLE IF NOT EXISTS conversation_rebase_records (
                record_id TEXT PRIMARY KEY,
                conversation_id TEXT NOT NULL,
                from_project_revision TEXT NOT NULL,
                to_project_revision TEXT NOT NULL,
                resolution TEXT,
                created_at TEXT NOT NULL,
                body TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS conversation_rebase_records_by_conversation
                ON conversation_rebase_records(conversation_id, created_at);
            CREATE TABLE IF NOT EXISTS conversation_commits (
                conversation_id TEXT NOT NULL,
                commit_ordinal INTEGER NOT NULL,
                conversation_revision INTEGER NOT NULL,
                expected_project_revision TEXT NOT NULL,
                rebase_record_id TEXT,
                task_link_ids TEXT NOT NULL,
                recorded_at INTEGER NOT NULL,
                PRIMARY KEY (conversation_id, commit_ordinal)
            );
            CREATE TABLE IF NOT EXISTS conversation_continuations (
                continuation_id TEXT PRIMARY KEY,
                conversation_id TEXT NOT NULL,
                outcome TEXT NOT NULL,
                revision_state TEXT NOT NULL,
                expected_project_revision_before TEXT NOT NULL,
                expected_project_revision_after TEXT NOT NULL,
                conversation_revision_before INTEGER NOT NULL,
                conversation_revision_after INTEGER NOT NULL,
                rebase_record_id TEXT,
                reason TEXT NOT NULL,
                committed_at INTEGER NOT NULL,
                body TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS conversation_continuations_by_conversation
                ON conversation_continuations(conversation_id, committed_at);
            CREATE TABLE IF NOT EXISTS conversation_instructions (
                instruction_id TEXT PRIMARY KEY,
                conversation_id TEXT NOT NULL,
                project_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                task_revision INTEGER NOT NULL,
                message_id TEXT NOT NULL,
                content_reference TEXT NOT NULL,
                recorded_at INTEGER NOT NULL,
                body TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS conversation_instructions_by_task
                ON conversation_instructions(task_id, recorded_at);
            CREATE UNIQUE INDEX IF NOT EXISTS conversation_instruction_message
                ON conversation_instructions(conversation_id, message_id);
            "#,
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (9, ?1)",
            params![now_epoch() as i64],
        )?;
        // Schema version 10 (additive; milestone M21): the approval request now
        // carries the three card fields it was created with — the policy
        // operation kind, the policy decision's reason, and the authority that
        // owns the decision — so an action-center card renders straight from the
        // durable record instead of re-deriving them for display (BS §76.2).
        // `consequence`, `choices`, and `expires_at` are already stored typed.
        // No earlier table or column is rewritten.
        for column in [
            "operation TEXT NOT NULL DEFAULT ''",
            "policy_reason TEXT NOT NULL DEFAULT ''",
            "owning_authority TEXT NOT NULL DEFAULT ''",
        ] {
            connection
                .execute_batch(&format!(
                    "ALTER TABLE approval_requests ADD COLUMN {column}"
                ))
                .or_else(|error| match error {
                    // A ledger created by this build already has the column.
                    rusqlite::Error::SqliteFailure(_, Some(ref message))
                        if message.contains("duplicate column name") =>
                    {
                        Ok(())
                    }
                    other => Err(other),
                })?;
        }
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (10, ?1)",
            params![now_epoch() as i64],
        )?;
        // Schema version 11: durable terminal sessions and sequenced output.
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS terminal_sessions (
                session_id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                shell TEXT NOT NULL,
                state TEXT NOT NULL,
                process_id INTEGER,
                columns INTEGER NOT NULL,
                rows INTEGER NOT NULL,
                created_at INTEGER NOT NULL,
                closed_at INTEGER,
                body TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS terminal_sessions_by_project
                ON terminal_sessions(project_id, created_at);
            CREATE TABLE IF NOT EXISTS terminal_output (
                session_id TEXT NOT NULL,
                sequence INTEGER NOT NULL,
                stream TEXT NOT NULL,
                text TEXT NOT NULL,
                recorded_at INTEGER NOT NULL,
                PRIMARY KEY (session_id, sequence)
            );
            "#,
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (11, ?1)",
            params![now_epoch() as i64],
        )?;
        // Schema version 12: durable revision-bound BuildGateRecord rows (TA §84.2).
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS build_gate_records (
                gate_id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                stage TEXT NOT NULL,
                platform TEXT NOT NULL,
                environment_id TEXT NOT NULL,
                revision TEXT NOT NULL,
                command_or_operation_ref TEXT NOT NULL,
                evidence_ids TEXT NOT NULL,
                result TEXT NOT NULL,
                recorded_at INTEGER NOT NULL,
                invalidated_at INTEGER,
                invalidation_reason TEXT
            );
            CREATE INDEX IF NOT EXISTS build_gate_records_by_task_revision
                ON build_gate_records(project_id, task_id, revision, stage, recorded_at);
            "#,
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (12, ?1)",
            params![now_epoch() as i64],
        )?;
        // Schema version 13: durable declared ValidationPlan rows (schema §2.49, TA §58.9).
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS validation_plans (
                plan_id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                project_revision TEXT NOT NULL,
                body TEXT NOT NULL,
                recorded_at INTEGER NOT NULL,
                invalidated_at INTEGER,
                invalidation_reason TEXT
            );
            CREATE INDEX IF NOT EXISTS validation_plans_by_task_revision
                ON validation_plans(project_id, task_id, project_revision, recorded_at);
            "#,
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (13, ?1)",
            params![now_epoch() as i64],
        )?;
        // Schema version 14 (additive; milestone M119): the durable skill
        // admission and invocation records of TA §19.1 that TA §57.5 lists
        // among the ledger tables. A `SkillAdmission` (schemas §2.15) is
        // written before any instruction body loads, and a
        // `SkillInvocationRecord` (schemas §2.16) pins the admitted version,
        // worker, project revision, and environment fingerprint for the
        // session. No earlier table or column is rewritten.
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS skill_admissions (
                admission_id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                skill_id TEXT NOT NULL,
                skill_version TEXT NOT NULL,
                session_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                environment_fingerprint TEXT NOT NULL,
                environment_capability_record_id TEXT NOT NULL,
                decision TEXT NOT NULL,
                decision_reason TEXT NOT NULL,
                scan_status TEXT NOT NULL,
                trust_status TEXT NOT NULL,
                policy_decision_id TEXT NOT NULL,
                decided_at TEXT NOT NULL,
                body TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS skill_admissions_by_task
                ON skill_admissions(project_id, task_id, decided_at);
            CREATE TABLE IF NOT EXISTS skill_invocation_records (
                invocation_id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                admission_id TEXT NOT NULL,
                skill_id TEXT NOT NULL,
                skill_version TEXT NOT NULL,
                session_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                worker_id TEXT NOT NULL,
                project_revision TEXT NOT NULL,
                environment_fingerprint TEXT NOT NULL,
                outcome TEXT NOT NULL,
                invalidated_by TEXT NOT NULL,
                started_at TEXT NOT NULL,
                completed_at TEXT NOT NULL,
                body TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS skill_invocation_records_by_task
                ON skill_invocation_records(project_id, task_id, started_at);
            CREATE INDEX IF NOT EXISTS skill_invocation_records_by_admission
                ON skill_invocation_records(admission_id);
            "#,
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (14, ?1)",
            params![now_epoch() as i64],
        )?;
        // Schema version 15: durable continuation triggers and specialist
        // gate handoffs (BS §27.11; TA §76.1, §76.3; milestone M110). A
        // trigger row records that a durable event scheduled the next
        // authorized action, and the handoff row records a specialist's
        // typed recommendation reconciled against one shared contract. Neither
        // row carries authority of its own.
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS continuation_triggers (
                trigger_id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                task_id TEXT,
                trigger_kind TEXT NOT NULL,
                status TEXT NOT NULL,
                source_event_sequence INTEGER NOT NULL,
                project_revision INTEGER NOT NULL,
                scheduled_at INTEGER NOT NULL,
                consumed_at INTEGER,
                event_sequence INTEGER NOT NULL,
                body TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS continuation_triggers_by_project
                ON continuation_triggers(project_id, scheduled_at);
            CREATE INDEX IF NOT EXISTS continuation_triggers_by_task
                ON continuation_triggers(project_id, task_id);
            CREATE TABLE IF NOT EXISTS specialist_handoffs (
                handoff_id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                gate TEXT NOT NULL,
                worker_role TEXT NOT NULL,
                contract_id TEXT NOT NULL,
                project_revision INTEGER NOT NULL,
                recorded_at INTEGER NOT NULL,
                body TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS specialist_handoffs_by_contract
                ON specialist_handoffs(project_id, contract_id, project_revision);
            "#,
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (15, ?1)",
            params![now_epoch() as i64],
        )?;
        // Schema version 16: durable ChangeReportRecord rows and the committed
        // mutation-reporting units they are bound to (schema §1.74, BS §83, TA §87.5).
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS committed_change_units (
                transaction_id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                project_revision_before TEXT NOT NULL,
                project_revision_after TEXT NOT NULL,
                requirement_ids TEXT NOT NULL,
                cause_type TEXT NOT NULL,
                cause_id TEXT NOT NULL,
                changed TEXT NOT NULL,
                files TEXT NOT NULL,
                committed_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS committed_change_units_by_revision
                ON committed_change_units(project_id, project_revision_after, committed_at);
            CREATE TABLE IF NOT EXISTS change_report_records (
                record_id TEXT PRIMARY KEY,
                transaction_id TEXT NOT NULL UNIQUE,
                project_id TEXT NOT NULL,
                project_revision_before TEXT NOT NULL,
                project_revision_after TEXT NOT NULL,
                status TEXT NOT NULL,
                report TEXT,
                failure_diagnostics TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS change_report_records_by_revision
                ON change_report_records(project_id, project_revision_after, transaction_id);
            "#,
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (16, ?1)",
            params![now_epoch() as i64],
        )?;
        migration.commit()?;
        Ok(())
    }

    /// Persist one canonical `SkillAdmission` (`nirman-schemas.md` §2.15, TA §19.1)
    /// as a durable `skill_admissions` row (TA §57.5) together with its durable
    /// `event` in one SQLite transaction.
    ///
    /// `record` is the serialized admission. The decision vocabulary and the
    /// `ADMITTED` invariants are validated before anything is written
    /// (TA §19.1: an `ADMITTED` admission is `SCANNED`, `ADMITTED` trust, with
    /// every required capability resolved `AVAILABLE` or `REPAIRABLE`). An
    /// admission decision is immutable: a second write for the same
    /// `admissionId` is refused as [`LedgerError::InvalidSkillRecord`], so a
    /// skill recorded as `NOT_INVOCABLE` or `BLOCKED` can never be rewritten as
    /// `ADMITTED`. The row and its event commit atomically: a failed event
    /// write leaves neither a row nor an event.
    ///
    /// Returns the sequence of the appended event.
    pub fn record_skill_admission(
        &self,
        project_id: &str,
        record: &serde_json::Value,
        event: &SkillEvent<'_>,
    ) -> Result<u64, LedgerError> {
        let object = Self::validate_skill_admission(record)?;
        let text = |name: &str| {
            object
                .get(name)
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let admission_id = text("admissionId");
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let recorded: Option<String> = transaction
            .query_row(
                "SELECT admission_id FROM skill_admissions WHERE admission_id = ?1",
                params![admission_id],
                |row| row.get(0),
            )
            .optional()?;
        if recorded.is_some() {
            return Err(LedgerError::InvalidSkillRecord(format!(
                "admission `{admission_id}` is already recorded; an admission decision is immutable"
            )));
        }
        let inserted = transaction.execute(
            "INSERT INTO skill_admissions
             (admission_id, project_id, skill_id, skill_version, session_id, task_id,
              environment_fingerprint, environment_capability_record_id, decision,
              decision_reason, scan_status, trust_status, policy_decision_id, decided_at, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                admission_id,
                project_id,
                text("skillId"),
                text("skillVersion"),
                text("sessionId"),
                text("taskId"),
                text("environmentFingerprint"),
                text("environmentCapabilityRecordId"),
                text("decision"),
                text("decisionReason"),
                text("scanStatus"),
                text("trustStatus"),
                text("policyDecisionId"),
                text("decidedAt"),
                record.to_string(),
            ],
        );
        match inserted {
            Ok(_) => {}
            Err(rusqlite::Error::SqliteFailure(error, _))
                if error.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                return Err(LedgerError::InvalidSkillRecord(format!(
                    "admission `{admission_id}` is already recorded; an admission decision is immutable"
                )));
            }
            Err(error) => return Err(error.into()),
        }
        let sequence = Self::append_skill_event(&transaction, project_id, event)?;
        transaction.commit()?;
        Ok(sequence)
    }

    /// The durable `SkillAdmission` records of one task, oldest first.
    pub fn skill_admissions(
        &self,
        project_id: &str,
        task_id: &str,
    ) -> Result<Vec<serde_json::Value>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(
            "SELECT body FROM skill_admissions
             WHERE project_id = ?1 AND task_id = ?2 ORDER BY decided_at, admission_id",
        )?;
        let rows =
            statement.query_map(params![project_id, task_id], |row| row.get::<_, String>(0))?;
        let mut records = Vec::new();
        for body in rows {
            let body = body?;
            records.push(serde_json::from_str(&body).map_err(|error| {
                LedgerError::InvalidSkillRecord(format!("a stored admission is not JSON: {error}"))
            })?);
        }
        Ok(records)
    }

    /// Persist one canonical `SkillInvocationRecord` (`nirman-schemas.md` §2.16,
    /// TA §19.1) as a durable `skill_invocation_records` row (TA §57.5) together
    /// with its durable `event` in one SQLite transaction.
    ///
    /// Before anything is written the referenced admission must be recorded in
    /// this project, be `ADMITTED`, and pin the same `skillId`, `skillVersion`,
    /// `sessionId`, `taskId`, and `environmentFingerprint` (TA §19.1: a skill
    /// with no `ADMITTED` admission for the current environment fingerprint
    /// cannot be invoked).
    ///
    /// The lifecycle is monotonic and idempotent:
    /// - the pinning identity (`admissionId`, `skillId`, `skillVersion`,
    ///   `sessionId`, `taskId`, `workerId`, `projectRevision`,
    ///   `environmentFingerprint`, `startedAt`) is immutable; a resubmission
    ///   that changes any pin is refused;
    /// - an identical resubmission is a no-op that returns `Ok(None)` and
    ///   appends no event;
    /// - a pending invocation may be updated while in flight, completed
    ///   (`outcome` and `completedAt` together), or invalidated, each at most
    ///   once;
    /// - a stale begin never erases a recorded outcome, completion instant, or
    ///   invalidation, an invalidated invocation cannot be completed or
    ///   re-invalidated, and a completed invocation cannot be invalidated or
    ///   change its outcome. Every illegal or conflicting transition is refused
    ///   with [`LedgerError::InvalidSkillRecord`] and leaves the stored row
    ///   untouched.
    ///
    /// Returns `Some(sequence)` when a row was inserted or advanced and its
    /// event appended, `None` for an identical resubmission.
    pub fn record_skill_invocation(
        &self,
        project_id: &str,
        record: &serde_json::Value,
        event: &SkillEvent<'_>,
    ) -> Result<Option<u64>, LedgerError> {
        let incoming = Self::skill_invocation_parts(record)?;
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;

        let admission: Option<(String, String)> = transaction
            .query_row(
                "SELECT project_id, body FROM skill_admissions WHERE admission_id = ?1",
                params![incoming.admission_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((admission_project, admission_body)) = admission else {
            return Err(LedgerError::InvalidSkillRecord(format!(
                "admission `{}` is not recorded; an invocation requires a recorded ADMITTED admission",
                incoming.admission_id
            )));
        };
        if admission_project != project_id {
            return Err(LedgerError::InvalidSkillRecord(format!(
                "admission `{}` belongs to another project",
                incoming.admission_id
            )));
        }
        let admission_json: serde_json::Value =
            serde_json::from_str(&admission_body).map_err(|error| {
                LedgerError::InvalidSkillRecord(format!(
                    "stored admission `{}` is not JSON: {error}",
                    incoming.admission_id
                ))
            })?;
        let admission_object = Self::validate_skill_admission(&admission_json)?;
        let admission_value = |name: &str| {
            admission_object
                .get(name)
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let decision = admission_value("decision");
        if decision != "ADMITTED" {
            return Err(LedgerError::InvalidSkillRecord(format!(
                "admission `{}` is {decision}, not ADMITTED; only an ADMITTED admission may be invoked",
                incoming.admission_id
            )));
        }
        for (name, actual) in [
            ("skillId", incoming.skill_id.as_str()),
            ("skillVersion", incoming.skill_version.as_str()),
            ("sessionId", incoming.session_id.as_str()),
            ("taskId", incoming.task_id.as_str()),
            (
                "environmentFingerprint",
                incoming.environment_fingerprint.as_str(),
            ),
        ] {
            let pinned = admission_value(name);
            if pinned != actual {
                return Err(LedgerError::InvalidSkillRecord(format!(
                    "the invocation field `{name}` (`{actual}`) does not match its admission `{}` (`{pinned}`)",
                    incoming.admission_id
                )));
            }
        }

        let stored: Option<String> = transaction
            .query_row(
                "SELECT body FROM skill_invocation_records WHERE invocation_id = ?1",
                params![incoming.invocation_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(stored_body) = stored else {
            transaction.execute(
                "INSERT INTO skill_invocation_records
                 (invocation_id, project_id, admission_id, skill_id, skill_version, session_id,
                  task_id, worker_id, project_revision, environment_fingerprint, outcome,
                  invalidated_by, started_at, completed_at, body)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                params![
                    incoming.invocation_id,
                    project_id,
                    incoming.admission_id,
                    incoming.skill_id,
                    incoming.skill_version,
                    incoming.session_id,
                    incoming.task_id,
                    incoming.worker_id,
                    incoming.project_revision,
                    incoming.environment_fingerprint,
                    incoming.outcome.clone().unwrap_or_default(),
                    incoming.invalidated_by.clone().unwrap_or_default(),
                    incoming.started_at,
                    incoming.completed_at.clone().unwrap_or_default(),
                    record.to_string(),
                ],
            )?;
            let sequence = Self::append_skill_event(&transaction, project_id, event)?;
            transaction.commit()?;
            return Ok(Some(sequence));
        };

        let stored_project: String = transaction.query_row(
            "SELECT project_id FROM skill_invocation_records WHERE invocation_id = ?1",
            params![incoming.invocation_id],
            |row| row.get(0),
        )?;
        if stored_project != project_id {
            return Err(LedgerError::InvalidSkillRecord(format!(
                "invocation `{}` belongs to another project",
                incoming.invocation_id
            )));
        }
        let existing_json: serde_json::Value =
            serde_json::from_str(&stored_body).map_err(|error| {
                LedgerError::InvalidSkillRecord(format!(
                    "stored invocation `{}` is not JSON: {error}",
                    incoming.invocation_id
                ))
            })?;
        let existing = Self::skill_invocation_parts(&existing_json).map_err(|error| {
            LedgerError::InvalidSkillRecord(format!(
                "stored invocation `{}` is not a valid SkillInvocationRecord: {error}",
                incoming.invocation_id
            ))
        })?;
        for (name, stored_value, incoming_value) in [
            (
                "admissionId",
                existing.admission_id.as_str(),
                incoming.admission_id.as_str(),
            ),
            (
                "skillId",
                existing.skill_id.as_str(),
                incoming.skill_id.as_str(),
            ),
            (
                "skillVersion",
                existing.skill_version.as_str(),
                incoming.skill_version.as_str(),
            ),
            (
                "sessionId",
                existing.session_id.as_str(),
                incoming.session_id.as_str(),
            ),
            (
                "taskId",
                existing.task_id.as_str(),
                incoming.task_id.as_str(),
            ),
            (
                "workerId",
                existing.worker_id.as_str(),
                incoming.worker_id.as_str(),
            ),
            (
                "projectRevision",
                existing.project_revision.as_str(),
                incoming.project_revision.as_str(),
            ),
            (
                "environmentFingerprint",
                existing.environment_fingerprint.as_str(),
                incoming.environment_fingerprint.as_str(),
            ),
            (
                "startedAt",
                existing.started_at.as_str(),
                incoming.started_at.as_str(),
            ),
        ] {
            if stored_value != incoming_value {
                return Err(LedgerError::InvalidSkillRecord(format!(
                    "invocation `{}` is pinned to {name} `{stored_value}`; a resubmission may not change it to `{incoming_value}`",
                    incoming.invocation_id
                )));
            }
        }

        let identical = existing.mutable_signature == incoming.mutable_signature;
        if identical {
            return Ok(None);
        }
        if existing.outcome.is_some() {
            return Err(LedgerError::InvalidSkillRecord(format!(
                "invocation `{}` already has outcome {}; the lifecycle is monotonic and a later write may not change it",
                incoming.invocation_id,
                existing.outcome.as_deref().unwrap_or_default()
            )));
        }
        if existing.invalidated_by.is_some() {
            return Err(LedgerError::InvalidSkillRecord(format!(
                "invocation `{}` is invalidated by `{}`; a later write may not re-invalidate it, clear the invalidation, or record an outcome",
                incoming.invocation_id,
                existing.invalidated_by.as_deref().unwrap_or_default()
            )));
        }
        if incoming.invalidated_by.is_some() && incoming.outcome.is_some() {
            return Err(LedgerError::InvalidSkillRecord(format!(
                "invocation `{}` cannot be completed and invalidated in one write",
                incoming.invocation_id
            )));
        }
        transaction.execute(
            "UPDATE skill_invocation_records
             SET outcome = ?2, invalidated_by = ?3, completed_at = ?4, body = ?5
             WHERE invocation_id = ?1 AND outcome = '' AND invalidated_by = ''",
            params![
                incoming.invocation_id,
                incoming.outcome.clone().unwrap_or_default(),
                incoming.invalidated_by.clone().unwrap_or_default(),
                incoming.completed_at.clone().unwrap_or_default(),
                record.to_string(),
            ],
        )?;
        let sequence = Self::append_skill_event(&transaction, project_id, event)?;
        transaction.commit()?;
        Ok(Some(sequence))
    }

    /// Allocate the next durable admission identity of one project.
    ///
    /// The identity is derived from the `skill_admissions` rows already
    /// committed for the project, so it never repeats across a restart and a
    /// later admission cannot take an identity an immutable admission holds.
    pub fn next_skill_admission_id(&self, project_id: &str) -> Result<String, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection
            .prepare("SELECT admission_id FROM skill_admissions WHERE project_id = ?1")?;
        let rows = statement.query_map(params![project_id], |row| row.get::<_, String>(0))?;
        let mut highest = 0u64;
        for row in rows {
            let id = row?;
            if let Some(number) = id.strip_prefix("admission-")
                && let Ok(number) = number.parse::<u64>()
            {
                highest = highest.max(number);
            }
        }
        Ok(format!("admission-{:06}", highest + 1))
    }

    /// Allocate the next durable invocation identity of one project.
    pub fn next_skill_invocation_id(&self, project_id: &str) -> Result<String, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection
            .prepare("SELECT invocation_id FROM skill_invocation_records WHERE project_id = ?1")?;
        let rows = statement.query_map(params![project_id], |row| row.get::<_, String>(0))?;
        let mut highest = 0u64;
        for row in rows {
            let id = row?;
            if let Some(number) = id.strip_prefix("invocation-")
                && let Ok(number) = number.parse::<u64>()
            {
                highest = highest.max(number);
            }
        }
        Ok(format!("invocation-{:06}", highest + 1))
    }

    /// The durable `SkillInvocationRecord` records of one task, oldest first.
    pub fn skill_invocations(
        &self,
        project_id: &str,
        task_id: &str,
    ) -> Result<Vec<serde_json::Value>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(
            "SELECT body FROM skill_invocation_records
             WHERE project_id = ?1 AND task_id = ?2 ORDER BY started_at, invocation_id",
        )?;
        let rows =
            statement.query_map(params![project_id, task_id], |row| row.get::<_, String>(0))?;
        let mut records = Vec::new();
        for body in rows {
            let body = body?;
            records.push(serde_json::from_str(&body).map_err(|error| {
                LedgerError::InvalidSkillRecord(format!("a stored invocation is not JSON: {error}"))
            })?);
        }
        Ok(records)
    }

    /// Invalidate every still-pending `SkillInvocationRecord` of one task,
    /// naming the bound identity that changed (TA §19.1: an invocation is
    /// invalidated when the environment fingerprint, skill version, or project
    /// revision it was bound to changes).
    ///
    /// The operation is one SQLite transaction. Every selected body is parsed
    /// and validated as a JSON object of the invocation shape before a single
    /// row is updated; a malformed or non-object body fails the whole call with
    /// [`LedgerError::InvalidSkillRecord`] and leaves every row untouched.
    /// Only rows that are still pending (no outcome and no invalidation) are
    /// updated, so a completed or already-invalidated invocation is never
    /// rewritten or invalidated twice. A changed row and its
    /// `skill.invocations.invalidated` event commit atomically. Returns how
    /// many invocations were invalidated.
    pub fn invalidate_skill_invocations(
        &self,
        project_id: &str,
        task_id: &str,
        cause: &str,
    ) -> Result<usize, LedgerError> {
        if cause.trim().is_empty() {
            return Err(LedgerError::InvalidSkillRecord(
                "an invalidation must name its cause".to_owned(),
            ));
        }
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let pending: Vec<(String, String)> = {
            let mut statement = transaction.prepare(
                "SELECT invocation_id, body FROM skill_invocation_records
                 WHERE project_id = ?1 AND task_id = ?2 AND invalidated_by = '' AND outcome = ''",
            )?;
            let rows = statement.query_map(params![project_id, task_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let mut updates: Vec<(String, String)> = Vec::with_capacity(pending.len());
        for (invocation_id, body) in &pending {
            let stored: serde_json::Value = serde_json::from_str(body).map_err(|error| {
                LedgerError::InvalidSkillRecord(format!(
                    "stored invocation `{invocation_id}` is not JSON: {error}"
                ))
            })?;
            let Some(object) = stored.as_object() else {
                return Err(LedgerError::InvalidSkillRecord(format!(
                    "stored invocation `{invocation_id}` is not a JSON object"
                )));
            };
            let parts = Self::skill_invocation_parts(&stored).map_err(|error| {
                LedgerError::InvalidSkillRecord(format!(
                    "stored invocation `{invocation_id}` is not a valid SkillInvocationRecord: {error}"
                ))
            })?;
            if parts.invocation_id != *invocation_id {
                return Err(LedgerError::InvalidSkillRecord(format!(
                    "stored invocation row `{invocation_id}` carries invocationId `{}`",
                    parts.invocation_id
                )));
            }
            if parts.outcome.is_some() || parts.invalidated_by.is_some() {
                return Err(LedgerError::InvalidSkillRecord(format!(
                    "stored invocation `{invocation_id}` is not pending but its row claims it is"
                )));
            }
            let mut written = object.clone();
            written.insert(
                "invalidatedBy".to_owned(),
                serde_json::Value::String(cause.to_owned()),
            );
            updates.push((
                invocation_id.clone(),
                serde_json::Value::Object(written).to_string(),
            ));
        }
        let mut ids: Vec<String> = Vec::with_capacity(updates.len());
        for (invocation_id, body) in &updates {
            let changed = transaction.execute(
                "UPDATE skill_invocation_records SET invalidated_by = ?2, body = ?3
                 WHERE invocation_id = ?1 AND invalidated_by = '' AND outcome = ''",
                params![invocation_id, cause, body],
            )?;
            if changed == 1 {
                ids.push(invocation_id.clone());
            }
        }
        if !ids.is_empty() {
            let payload = serde_json::json!({
                "projectId": project_id,
                "taskId": task_id,
                "cause": cause,
                "invalidatedInvocationIds": ids,
            });
            Self::append_skill_event(
                &transaction,
                project_id,
                &SkillEvent {
                    event_type: "skill.invocations.invalidated",
                    task_id: Some(task_id),
                    payload,
                },
            )?;
        }
        transaction.commit()?;
        Ok(ids.len())
    }

    /// The durable `SkillAdmission` row of one identity, when recorded.
    pub fn skill_admission(
        &self,
        project_id: &str,
        admission_id: &str,
    ) -> Result<Option<serde_json::Value>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let body: Option<String> = connection
            .query_row(
                "SELECT body FROM skill_admissions WHERE project_id = ?1 AND admission_id = ?2",
                params![project_id, admission_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(body) = body else {
            return Ok(None);
        };
        let record = serde_json::from_str(&body).map_err(|error| {
            LedgerError::InvalidSkillRecord(format!(
                "stored admission `{admission_id}` is not JSON: {error}"
            ))
        })?;
        Ok(Some(record))
    }

    /// Validate a serialized `SkillAdmission` (`nirman-schemas.md` §2.15) and
    /// return its object fields.
    ///
    /// The decision is the closed vocabulary of the schema. An `ADMITTED`
    /// admission must pin a version, carry the completed scan (`SCANNED`), the
    /// `ADMITTED` trust outcome, a non-empty reason, and a resolution of every
    /// required capability to `AVAILABLE` or `REPAIRABLE`; nothing weaker can
    /// be recorded as `ADMITTED`.
    fn validate_skill_admission(
        record: &serde_json::Value,
    ) -> Result<&serde_json::Map<String, serde_json::Value>, LedgerError> {
        let Some(object) = record.as_object() else {
            return Err(LedgerError::InvalidSkillRecord(
                "a SkillAdmission must be a JSON object".to_owned(),
            ));
        };
        for name in [
            "admissionId",
            "skillId",
            "sessionId",
            "taskId",
            "decisionReason",
            "decidedAt",
            "environmentFingerprint",
            "environmentCapabilityRecordId",
        ] {
            Self::skill_record_required(object, name, "SkillAdmission")?;
        }
        for name in [
            "skillVersion",
            "scanStatus",
            "trustStatus",
            "policyDecisionId",
        ] {
            Self::skill_record_str(object, name, "SkillAdmission")?;
        }
        let decision = Self::skill_record_str(object, "decision", "SkillAdmission")?;
        if !ADMISSION_DECISIONS.contains(&decision) {
            return Err(LedgerError::InvalidSkillRecord(format!(
                "`{decision}` is not a SkillAdmission decision (ADMITTED, BLOCKED, NOT_FOUND, NOT_INVOCABLE)"
            )));
        }
        let required = object
            .get("requiredCapabilities")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| {
                LedgerError::InvalidSkillRecord(
                    "the SkillAdmission field `requiredCapabilities` is not an array".to_owned(),
                )
            })?;
        let mut required_ids = std::collections::BTreeSet::new();
        for value in required {
            let Some(capability) = value.as_str() else {
                return Err(LedgerError::InvalidSkillRecord(
                    "the SkillAdmission field `requiredCapabilities` holds a non-string item"
                        .to_owned(),
                ));
            };
            required_ids.insert(capability.to_owned());
        }
        let resolution = object
            .get("capabilityResolution")
            .and_then(serde_json::Value::as_object)
            .ok_or_else(|| {
                LedgerError::InvalidSkillRecord(
                    "the SkillAdmission field `capabilityResolution` is not an object".to_owned(),
                )
            })?;
        for (capability, state) in resolution {
            let Some(token) = state.as_str() else {
                return Err(LedgerError::InvalidSkillRecord(format!(
                    "the capability resolution of `{capability}` is not a token"
                )));
            };
            if !CAPABILITY_STATES.contains(&token) {
                return Err(LedgerError::InvalidSkillRecord(format!(
                    "`{token}` is not a capability classification (AVAILABLE, REPAIRABLE, USER_REQUIRED, UNAVAILABLE)"
                )));
            }
            if !required_ids.contains(capability) {
                return Err(LedgerError::InvalidSkillRecord(format!(
                    "capability `{capability}` is resolved but is not required"
                )));
            }
            if decision == "ADMITTED" && !matches!(token, "AVAILABLE" | "REPAIRABLE") {
                return Err(LedgerError::InvalidSkillRecord(format!(
                    "an ADMITTED admission cannot resolve required capability `{capability}` as {token}"
                )));
            }
        }
        for capability in &required_ids {
            if !resolution.contains_key(capability) {
                return Err(LedgerError::InvalidSkillRecord(format!(
                    "required capability `{capability}` has no resolution"
                )));
            }
        }
        if decision == "ADMITTED" {
            let version = Self::skill_record_str(object, "skillVersion", "SkillAdmission")?;
            if version.trim().is_empty() {
                return Err(LedgerError::InvalidSkillRecord(
                    "an ADMITTED admission must pin a non-empty skillVersion".to_owned(),
                ));
            }
            let scan = Self::skill_record_str(object, "scanStatus", "SkillAdmission")?;
            if scan != SCAN_COMPLETED {
                return Err(LedgerError::InvalidSkillRecord(format!(
                    "an ADMITTED admission requires scanStatus {SCAN_COMPLETED}, not `{scan}`"
                )));
            }
            let trust = Self::skill_record_str(object, "trustStatus", "SkillAdmission")?;
            if trust != TRUST_ADMITTED {
                return Err(LedgerError::InvalidSkillRecord(format!(
                    "an ADMITTED admission requires trustStatus {TRUST_ADMITTED}, not `{trust}`"
                )));
            }
        }
        Ok(object)
    }

    /// Validate a serialized `SkillInvocationRecord` (`nirman-schemas.md` §2.16)
    /// into its checked parts.
    fn skill_invocation_parts(
        record: &serde_json::Value,
    ) -> Result<SkillInvocationParts, LedgerError> {
        let Some(object) = record.as_object() else {
            return Err(LedgerError::InvalidSkillRecord(
                "a SkillInvocationRecord must be a JSON object".to_owned(),
            ));
        };
        let required =
            |name: &str| Self::skill_record_required(object, name, "SkillInvocationRecord");
        let optional =
            |name: &str| Self::skill_record_optional(object, name, "SkillInvocationRecord");
        let outcome = optional("outcome")?;
        if let Some(token) = &outcome {
            if !INVOCATION_OUTCOMES.contains(&token.as_str()) {
                return Err(LedgerError::InvalidSkillRecord(format!(
                    "`{token}` is not a SkillInvocationRecord outcome (COMPLETED, FAILED, CANCELLED, BLOCKED)"
                )));
            }
        }
        let invalidated_by = optional("invalidatedBy")?;
        let completed_at = optional("completedAt")?;
        if outcome.is_some() != completed_at.is_some() {
            return Err(LedgerError::InvalidSkillRecord(
                "an outcome and completedAt are recorded together".to_owned(),
            ));
        }
        if outcome.is_some() && invalidated_by.is_some() {
            return Err(LedgerError::InvalidSkillRecord(
                "an invalidated invocation cannot carry an outcome".to_owned(),
            ));
        }
        let output_ref = optional("outputRef")?;
        let array_field = |name: &str| -> Result<serde_json::Value, LedgerError> {
            match object.get(name) {
                None | Some(serde_json::Value::Null) => Ok(serde_json::Value::Array(Vec::new())),
                Some(value @ serde_json::Value::Array(_)) => Ok(value.clone()),
                Some(_) => Err(LedgerError::InvalidSkillRecord(format!(
                    "the SkillInvocationRecord field `{name}` is not an array"
                ))),
            }
        };
        let signature = serde_json::json!({
            "outcome": outcome,
            "invalidatedBy": invalidated_by,
            "completedAt": completed_at,
            "outputRef": output_ref,
            "toolCallIds": array_field("toolCallIds")?,
            "evidenceIds": array_field("evidenceIds")?,
        })
        .to_string();
        Ok(SkillInvocationParts {
            invocation_id: required("invocationId")?.to_owned(),
            admission_id: required("admissionId")?.to_owned(),
            skill_id: required("skillId")?.to_owned(),
            skill_version: required("skillVersion")?.to_owned(),
            session_id: required("sessionId")?.to_owned(),
            task_id: required("taskId")?.to_owned(),
            worker_id: required("workerId")?.to_owned(),
            project_revision: required("projectRevision")?.to_owned(),
            environment_fingerprint: required("environmentFingerprint")?.to_owned(),
            started_at: required("startedAt")?.to_owned(),
            outcome,
            invalidated_by,
            completed_at,
            mutable_signature: signature,
        })
    }

    fn skill_record_required<'a>(
        object: &'a serde_json::Map<String, serde_json::Value>,
        name: &str,
        what: &str,
    ) -> Result<&'a str, LedgerError> {
        let value = Self::skill_record_str(object, name, what)?;
        if value.trim().is_empty() {
            return Err(LedgerError::InvalidSkillRecord(format!(
                "the {what} field `{name}` is empty"
            )));
        }
        Ok(value)
    }

    fn skill_record_str<'a>(
        object: &'a serde_json::Map<String, serde_json::Value>,
        name: &str,
        what: &str,
    ) -> Result<&'a str, LedgerError> {
        match object.get(name) {
            Some(serde_json::Value::String(text)) => Ok(text),
            Some(_) => Err(LedgerError::InvalidSkillRecord(format!(
                "the {what} field `{name}` is not a string"
            ))),
            None => Err(LedgerError::InvalidSkillRecord(format!(
                "the {what} has no `{name}` field"
            ))),
        }
    }

    fn skill_record_optional(
        object: &serde_json::Map<String, serde_json::Value>,
        name: &str,
        what: &str,
    ) -> Result<Option<String>, LedgerError> {
        match object.get(name) {
            None | Some(serde_json::Value::Null) => Ok(None),
            Some(serde_json::Value::String(text)) if text.is_empty() => Ok(None),
            Some(serde_json::Value::String(text)) => Ok(Some(text.clone())),
            Some(_) => Err(LedgerError::InvalidSkillRecord(format!(
                "the {what} field `{name}` is not a string"
            ))),
        }
    }

    /// Append one durable event inside an open skill transaction.
    fn append_skill_event(
        transaction: &rusqlite::Transaction<'_>,
        project_id: &str,
        event: &SkillEvent<'_>,
    ) -> Result<u64, LedgerError> {
        if event.event_type.trim().is_empty() {
            return Err(LedgerError::InvalidSkillRecord(
                "a skill event must name its eventType".to_owned(),
            ));
        }
        let next: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(sequence), 0) + 1 FROM events WHERE project_id = ?1",
            params![project_id],
            |row| row.get(0),
        )?;
        transaction.execute(
            "INSERT INTO events (project_id, sequence, event_type, task_id, payload, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                project_id,
                next,
                event.event_type,
                event.task_id,
                serde_json::to_string(&event.payload).unwrap_or_else(|_| "null".to_owned()),
                now_epoch() as i64,
            ],
        )?;
        Ok(next as u64)
    }

    /// The applied schema version.
    pub fn schema_version(&self) -> Result<u64, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let version: i64 = connection.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?;
        Ok(version as u64)
    }

    /// Create a task in `QUEUED` and record its creation event.
    ///
    /// This is the admission primitive kept for callers that hold no
    /// `SessionReducer`; it admits under `LifecycleAuthority`. A transition
    /// after admission is committed only through
    /// [`SessionReducer::commit_task`].
    pub fn create_task(
        &self,
        project_id: &str,
        task_id: &str,
        reason: &str,
    ) -> Result<TaskRecord, LedgerError> {
        SessionReducer::new(self).admit_task(
            project_id,
            task_id,
            reason,
            TransitionActor::LifecycleAuthority,
        )
    }

    /// Admit a task in `QUEUED`, recording the creating authority.
    pub(crate) fn admit_task(
        &self,
        project_id: &str,
        task_id: &str,
        reason: &str,
        proposed_by: TransitionActor,
    ) -> Result<TaskRecord, LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction()?;
        let now = now_epoch();
        transaction.execute(
            "INSERT INTO tasks (task_id, project_id, state, revision, created_at, updated_at, reason)
             VALUES (?1, ?2, ?3, 1, ?4, ?4, ?5)",
            params![
                task_id,
                project_id,
                TaskExecutionState::Queued.as_str(),
                now as i64,
                reason
            ],
        )?;
        let sequence = next_sequence(&transaction, project_id)?;
        append_event(
            &transaction,
            project_id,
            sequence,
            "task.created",
            Some(task_id),
            &serde_json::json!({
                "state": TaskExecutionState::Queued.as_str(),
                "reason": reason,
                "actor": proposed_by.as_str(),
                "committedBy": TransitionActor::LifecycleAuthority.as_str(),
            }),
            now,
        )?;
        transaction.execute(
            "INSERT INTO task_transitions (task_id, from_state, to_state, reason, actor, event_sequence, recorded_at)
             VALUES (?1, NULL, ?2, ?3, ?4, ?5, ?6)",
            params![
                task_id,
                TaskExecutionState::Queued.as_str(),
                reason,
                proposed_by.as_str(),
                sequence as i64,
                now as i64
            ],
        )?;
        transaction.commit()?;
        Ok(TaskRecord {
            task_id: task_id.to_owned(),
            project_id: project_id.to_owned(),
            state: TaskExecutionState::Queued,
            revision: 1,
            created_at: now,
            updated_at: now,
            reason: reason.to_owned(),
        })
    }

    /// Read one task.
    pub fn task(&self, task_id: &str) -> Result<Option<TaskRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let record = connection
            .query_row(
                "SELECT task_id, project_id, state, revision, created_at, updated_at, reason
                 FROM tasks WHERE task_id = ?1",
                params![task_id],
                row_to_task,
            )
            .optional()?;
        Ok(record)
    }

    /// Every task of a project, oldest first.
    pub fn tasks_for_project(&self, project_id: &str) -> Result<Vec<TaskRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(
            "SELECT task_id, project_id, state, revision, created_at, updated_at, reason
             FROM tasks WHERE project_id = ?1 ORDER BY created_at, task_id",
        )?;
        let rows = statement.query_map(params![project_id], row_to_task)?;
        let mut tasks = Vec::new();
        for row in rows {
            tasks.push(row?);
        }
        Ok(tasks)
    }

    /// Commit a proposed task transition and record its event.
    ///
    /// This is the storage half of [`SessionReducer::commit_task`] and is not
    /// reachable outside the crate: the reducer is the only public committer.
    ///
    /// A proposal is accepted only when the state edge is legal (TA §5.1), the
    /// revision it observed is still current, the lease it presents is not
    /// fenced, and a completion-class transition carries an evidence reference
    /// (TA §45.1). A rejected proposal changes no authoritative state and is
    /// filed as a durable integrity event, so no rejection is silent.
    pub(crate) fn commit_task_transition(
        &self,
        proposal: &TransitionProposal,
    ) -> Result<TaskRecord, LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let mut rejection: Option<TransitionRejection> = None;
        let outcome = {
            let transaction = connection.transaction()?;
            match apply_task_transition(&transaction, proposal, &mut rejection) {
                Ok(record) => {
                    transaction.commit()?;
                    Ok(record)
                }
                Err(error) => {
                    // Dropping the transaction rolls the half-built write back.
                    // The rejection is then filed on its own, so a refused
                    // proposal writes no state but is never lost (TA §45.1).
                    drop(transaction);
                    Err(error)
                }
            }
        };
        if let (Err(_), Some(rejection)) = (&outcome, rejection) {
            let transaction = connection.transaction()?;
            append_event(
                &transaction,
                &rejection.project_id,
                next_sequence(&transaction, &rejection.project_id)?,
                TRANSITION_REJECTED_EVENT,
                Some(&rejection.entity_id),
                &rejection.payload(),
                now_epoch(),
            )?;
            transaction.commit()?;
        }
        outcome
    }

    /// Every committed transition of a task, in commit order.
    ///
    /// A stored actor label that is not canonical is rejected rather than
    /// defaulted.
    pub fn task_transitions(&self, task_id: &str) -> Result<Vec<TaskTransition>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(
            "SELECT transition_id, task_id, from_state, to_state, reason, actor,
                    event_sequence, recorded_at
             FROM task_transitions WHERE task_id = ?1 ORDER BY transition_id",
        )?;
        let rows = statement.query_map(params![task_id], |row| {
            let from: Option<String> = row.get(2)?;
            let to: String = row.get(3)?;
            let actor: String = row.get(5)?;
            Ok((
                row.get::<_, i64>(0)? as u64,
                row.get::<_, String>(1)?,
                from,
                to,
                row.get::<_, String>(4)?,
                actor,
                row.get::<_, i64>(6)? as u64,
                row.get::<_, i64>(7)? as u64,
            ))
        })?;
        let mut transitions = Vec::new();
        for row in rows {
            let (transition_id, task_id, from, to, reason, actor, event_sequence, recorded_at) =
                row?;
            let from = from
                .map(|token| {
                    TaskExecutionState::parse(&token).ok_or_else(|| {
                        LedgerError::MalformedTransition(format!(
                            "transition {transition_id} has unknown from-state '{token}'"
                        ))
                    })
                })
                .transpose()?;
            let to = TaskExecutionState::parse(&to).ok_or_else(|| {
                LedgerError::MalformedTransition(format!(
                    "transition {transition_id} has unknown to-state '{to}'"
                ))
            })?;
            transitions.push(TaskTransition {
                transition_id,
                task_id,
                from,
                to,
                reason,
                actor: TransitionActor::parse(&actor)?,
                event_sequence,
                recorded_at,
            });
        }
        Ok(transitions)
    }

    /// Events of a project after `after_sequence`, in sequence order.
    pub fn events_after(
        &self,
        project_id: &str,
        after_sequence: u64,
    ) -> Result<Vec<EventRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(
            "SELECT project_id, sequence, event_type, task_id, payload, recorded_at
             FROM events WHERE project_id = ?1 AND sequence > ?2 ORDER BY sequence",
        )?;
        let rows = statement.query_map(params![project_id, after_sequence as i64], |row| {
            let payload: String = row.get(4)?;
            Ok(EventRecord {
                project_id: row.get(0)?,
                sequence: row.get::<_, i64>(1)? as u64,
                event_type: row.get(2)?,
                task_id: row.get(3)?,
                // A payload that cannot be read back is corruption. Returning
                // `Null` would present a lost event as an empty one.
                payload: serde_json::from_str(&payload).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        4,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })?,
                recorded_at: row.get::<_, i64>(5)? as u64,
            })
        })?;
        let mut events = Vec::new();
        for row in rows {
            events.push(row?);
        }
        Ok(events)
    }

    /// The current projection revision of a project: its highest event sequence.
    pub fn projection_revision(&self, project_id: &str) -> Result<u64, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let sequence: i64 = connection.query_row(
            "SELECT COALESCE(MAX(sequence), 0) FROM events WHERE project_id = ?1",
            params![project_id],
            |row| row.get(0),
        )?;
        Ok(sequence as u64)
    }

    /// Record a checkpoint for a task.
    pub fn create_checkpoint(
        &self,
        task_id: &str,
        label: &str,
    ) -> Result<CheckpointRecord, LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction()?;
        let (project_id, revision): (String, i64) = transaction
            .query_row(
                "SELECT project_id, revision FROM tasks WHERE task_id = ?1",
                params![task_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| LedgerError::TaskNotFound(task_id.to_owned()))?;
        let now = now_epoch();
        // Checkpoint identities must be unique within a task even when two are
        // created in the same second (a mutation checkpoints before it runs, and
        // a rollback checkpoints again immediately). The durable timestamp keeps
        // its second precision; the identity adds a monotonic process counter.
        static CHECKPOINT_COUNTER: std::sync::atomic::AtomicU64 =
            std::sync::atomic::AtomicU64::new(0);
        let ordinal = CHECKPOINT_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let checkpoint_id = format!("cp-{task_id}-{revision}-{now}-{ordinal}");
        let body = serde_json::json!({
            "id": checkpoint_id,
            "taskId": task_id,
            "projectId": project_id,
            "revision": revision,
            "label": label,
            "tier": CHECKPOINT_TIER_TASK,
            "validity": CHECKPOINT_VALIDITY_VALID,
            "retentionClass": CHECKPOINT_RETENTION_RECENT,
            "knownGood": false,
            "createdAt": now,
        });
        transaction.execute(
            "INSERT INTO checkpoints (checkpoint_id, task_id, project_id, revision, label, created_at,
                                      tier, validity, retention_class, known_good, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10)",
            params![
                checkpoint_id,
                task_id,
                project_id,
                revision,
                label,
                now as i64,
                CHECKPOINT_TIER_TASK,
                CHECKPOINT_VALIDITY_VALID,
                CHECKPOINT_RETENTION_RECENT,
                body.to_string(),
            ],
        )?;
        let sequence = next_sequence(&transaction, &project_id)?;
        append_event(
            &transaction,
            &project_id,
            sequence,
            "checkpoint.created",
            Some(task_id),
            &serde_json::json!({ "checkpointId": checkpoint_id, "label": label }),
            now,
        )?;
        transaction.commit()?;
        Ok(CheckpointRecord {
            checkpoint_id,
            task_id: task_id.to_owned(),
            project_id,
            revision: revision as u64,
            label: label.to_owned(),
            created_at: now,
            tier: CHECKPOINT_TIER_TASK.to_string(),
            validity: CHECKPOINT_VALIDITY_VALID.to_string(),
            retention_class: CHECKPOINT_RETENTION_RECENT.to_string(),
            revision_reference: None,
            source_fingerprint: None,
            known_good: false,
            workspace_id: None,
            body,
        })
    }

    /// Persist a canonical checkpoint record (schema §1.10) for a task before the
    /// mutation it precedes.
    ///
    /// The record is written in one transaction with its event, so a crash cannot
    /// leave a checkpoint the event stream does not know about, or the reverse.
    /// The task revision at write time is recorded beside the record; the record
    /// supplies every other identity.
    pub fn persist_checkpoint(
        &self,
        project_id: &str,
        record: &serde_json::Value,
        task_id: &str,
        label: &str,
    ) -> Result<CheckpointRecord, LedgerError> {
        let checkpoint_id = record
            .get("id")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| LedgerError::MalformedCheckpoint("the record carries no id".into()))?
            .to_string();
        let validity = record
            .get("validity")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(CHECKPOINT_VALIDITY_VALID)
            .to_string();
        let tier = record
            .get("tier")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(CHECKPOINT_TIER_TASK)
            .to_string();
        let retention_class = record
            .get("retentionClass")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(CHECKPOINT_RETENTION_RECENT)
            .to_string();
        let revision_reference = record
            .get("revisionReference")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        let source_fingerprint = record
            .get("sourceFingerprint")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        let workspace_id = record
            .get("workspaceId")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        // Known-good is a claim about validation, so it is granted only when the
        // record names the validation snapshot that produced it and the evidence
        // that passed against this checkpoint's own revision and fingerprint
        // (BS §11.5). A claim that cannot be bound is refused, never downgraded
        // silently: the caller must not believe a checkpoint is restorable when
        // nothing validated it.
        let declared_known_good = record
            .get("knownGood")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        if declared_known_good {
            verify_known_good_binding(
                &checkpoint_id,
                revision_reference.as_deref(),
                source_fingerprint.as_deref(),
                &KnownGoodEvidence {
                    validation_snapshot_id: record
                        .get("validationSnapshotId")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    evidence_ids: evidence_ids_of(record),
                    revision_reference: revision_reference.clone().unwrap_or_default(),
                    source_fingerprint: source_fingerprint.clone(),
                },
            )?;
        }
        let known_good = declared_known_good;

        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction()?;
        // The task row owns the ledger project of a checkpoint. A caller-named
        // project is checked against it, so a checkpoint and its event can
        // never be filed under a project that does not own the task.
        let (task_project_id, revision): (String, i64) = transaction
            .query_row(
                "SELECT project_id, revision FROM tasks WHERE task_id = ?1",
                params![task_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| LedgerError::TaskNotFound(task_id.to_owned()))?;
        if task_project_id != project_id {
            return Err(LedgerError::CheckpointProjectMismatch {
                task_id: task_id.to_owned(),
                project_id: project_id.to_owned(),
                task_project_id,
            });
        }
        let now = now_epoch();
        transaction.execute(
            "INSERT INTO checkpoints (checkpoint_id, task_id, project_id, revision, label, created_at,
                                      tier, validity, retention_class, revision_reference,
                                      source_fingerprint, known_good, workspace_id, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                checkpoint_id,
                task_id,
                project_id,
                revision,
                label,
                now as i64,
                tier,
                validity,
                retention_class,
                revision_reference,
                source_fingerprint,
                i64::from(known_good),
                workspace_id,
                record.to_string(),
            ],
        )?;
        let sequence = next_sequence(&transaction, project_id)?;
        append_event(
            &transaction,
            project_id,
            sequence,
            "checkpoint.created",
            Some(task_id),
            &serde_json::json!({
                "checkpointId": checkpoint_id,
                "label": label,
                "tier": tier,
                "validity": validity,
                "revisionReference": revision_reference,
                "sourceFingerprint": source_fingerprint,
            }),
            now,
        )?;
        transaction.commit()?;
        Ok(CheckpointRecord {
            checkpoint_id,
            task_id: task_id.to_owned(),
            project_id: project_id.to_owned(),
            revision: revision as u64,
            label: label.to_owned(),
            created_at: now,
            tier,
            validity,
            retention_class,
            revision_reference,
            source_fingerprint,
            known_good,
            workspace_id,
            body: record.clone(),
        })
    }
    /// Checkpoints of a task, newest first.
    pub fn checkpoints_for_task(
        &self,
        task_id: &str,
    ) -> Result<Vec<CheckpointRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(CHECKPOINT_SELECT)?;
        let rows = statement.query_map(params![task_id], row_to_checkpoint)?;
        let mut checkpoints = Vec::new();
        for row in rows {
            checkpoints.push(row?);
        }
        Ok(checkpoints)
    }

    /// The active checkpoint of a project: the newest one still VALID.
    pub fn active_checkpoint(
        &self,
        project_id: &str,
    ) -> Result<Option<CheckpointRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let record = connection
            .query_row(
                CHECKPOINT_SELECT_BY_PROJECT,
                params![project_id, CHECKPOINT_VALIDITY_VALID],
                row_to_checkpoint,
            )
            .optional()?;
        Ok(record)
    }

    /// Mark every VALID checkpoint of a project taken at another source revision
    /// as STALE, so a task never resumes from a revision that moved.
    ///
    /// The row and the canonical record body change together in one
    /// transaction, and each invalidation appends an event: one fact, one
    /// durable record, no representation left claiming VALID (TA §45.2).
    pub fn stale_checkpoints_except(
        &self,
        project_id: &str,
        revision_reference: &str,
    ) -> Result<usize, LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction()?;
        let stale: Vec<(String, String, String)> = {
            let mut statement = transaction.prepare(
                "SELECT checkpoint_id, task_id, body FROM checkpoints
                 WHERE project_id = ?1 AND validity = ?2
                   AND (revision_reference IS NULL OR revision_reference <> ?3)
                 ORDER BY checkpoint_id",
            )?;
            let rows = statement.query_map(
                params![project_id, CHECKPOINT_VALIDITY_VALID, revision_reference],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            rows.collect::<Result<_, _>>()?
        };
        let now = now_epoch();
        for (checkpoint_id, task_id, body) in &stale {
            let mut record: serde_json::Value =
                serde_json::from_str(body).map_err(json_decode_error)?;
            if let Some(object) = record.as_object_mut() {
                object.insert(
                    "validity".to_owned(),
                    serde_json::Value::String(CHECKPOINT_VALIDITY_STALE.to_owned()),
                );
            }
            transaction.execute(
                "UPDATE checkpoints SET validity = ?2, body = ?3 WHERE checkpoint_id = ?1",
                params![checkpoint_id, CHECKPOINT_VALIDITY_STALE, record.to_string()],
            )?;
            append_event(
                &transaction,
                project_id,
                next_sequence(&transaction, project_id)?,
                "checkpoint.stale",
                Some(task_id),
                &serde_json::json!({
                    "checkpointId": checkpoint_id,
                    "revisionReference": revision_reference,
                    "validity": CHECKPOINT_VALIDITY_STALE,
                }),
                now,
            )?;
        }
        transaction.commit()?;
        Ok(stale.len())
    }

    /// Return the stored response for an idempotency key.
    ///
    /// A duplicate key with the same request fingerprint returns the prior
    /// response. A duplicate key with a different fingerprint is rejected.
    pub fn lookup_idempotent(
        &self,
        key: &str,
        request_fingerprint: &str,
    ) -> Result<Option<String>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let existing: Option<(String, String)> = connection
            .query_row(
                "SELECT request_fingerprint, response FROM idempotency WHERE key = ?1",
                params![key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        match existing {
            Some((fingerprint, prior)) if fingerprint == request_fingerprint => Ok(Some(prior)),
            Some(_) => Err(LedgerError::IdempotencyConflict(key.to_owned())),
            None => Ok(None),
        }
    }

    /// Store the response for an idempotency key.
    pub fn store_idempotent(
        &self,
        key: &str,
        request_fingerprint: &str,
        response: &str,
    ) -> Result<(), LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Insert-if-absent: a prior outcome is never overwritten. A duplicate
        // key with the same fingerprint is a no-op replay; a different
        // fingerprint is a conflict, checked against the stored row. The
        // insert and the conflict check share one transaction, so a concurrent
        // writer cannot change the row between them.
        let inserted = transaction.execute(
            "INSERT INTO idempotency (key, request_fingerprint, response, recorded_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(key) DO NOTHING",
            params![key, request_fingerprint, response, now_epoch() as i64],
        )?;
        if inserted == 0 {
            let existing: String = transaction.query_row(
                "SELECT request_fingerprint FROM idempotency WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )?;
            if existing != request_fingerprint {
                return Err(LedgerError::IdempotencyConflict(key.to_owned()));
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Rehydrate interrupted tasks after a restart (M2 recovery scanner).
    ///
    /// A task that was `RUNNING` when the supervisor stopped moves to
    /// `RECOVERING`, which is the only automatic-continuation state the task
    /// machine permits from `RUNNING`. Every other non-terminal task is
    /// reported unchanged so the caller can decide its next step.
    ///
    /// `RecoveryAuthority` only proposes; each accepted proposal is committed
    /// by the `SessionReducer`.
    pub fn recover_interrupted(&self) -> Result<Vec<TaskRecord>, LedgerError> {
        let proposals = RecoveryAuthority::new(self).propose_interrupted()?;
        let reducer = SessionReducer::new(self);
        let tasks = proposals
            .into_iter()
            .map(|proposal| match proposal {
                RecoveryProposal::Transition(transition) => reducer.commit_task(&transition),
                RecoveryProposal::Leave(task) => Ok(task),
            })
            .collect::<Result<Vec<_>, _>>()?;
        // An UNKNOWN external outcome is never left unowned across a restart:
        // the scan moves it into RECONCILING, where only inspection can
        // resolve it. It never becomes a success here.
        self.scan_external_effects_for_reconciliation()?;
        Ok(tasks)
    }

    /// Every non-terminal task, in durable order.
    pub(crate) fn non_terminal_tasks(&self) -> Result<Vec<TaskRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(
            "SELECT task_id, project_id, state, revision, created_at, updated_at, reason
             FROM tasks
             WHERE state NOT IN ('COMPLETED', 'ESCALATED', 'CANCEL_REQUESTED')
             ORDER BY created_at, task_id",
        )?;
        let rows = statement.query_map([], row_to_task)?;
        let mut tasks = Vec::new();
        for row in rows {
            tasks.push(row?);
        }
        Ok(tasks)
    }
}

/// The durable event filed when a task-lifecycle proposal is refused
/// (TA §45.1: a rejected event is persisted as an integrity event and changes
/// no authoritative state).
pub(crate) const TRANSITION_REJECTED_EVENT: &str = "task.transition_rejected";

/// The session-side sibling of [`TRANSITION_REJECTED_EVENT`].
pub(crate) const SESSION_TRANSITION_REJECTED_EVENT: &str = "session.transition_rejected";

/// What a refused proposal leaves behind: enough to file the rejection without
/// touching the state the proposal tried to change.
struct TransitionRejection {
    /// `task` or `session`, so the event names the entity class it refused.
    subject: &'static str,
    /// The task or session the proposal named.
    entity_id: String,
    /// The project the entity belongs to, when the row resolved.
    project_id: String,
    /// The state the proposal asked for.
    requested_state: String,
    /// The state the ledger holds, when the row resolved.
    observed_state: Option<String>,
    /// The revision the ledger holds, when the row resolved.
    revision: Option<u64>,
    /// The stable reason code of the refusal.
    code: &'static str,
    /// The revision the proposer claimed, when it named one.
    expected_revision: Option<u64>,
    /// The lease identity the proposer presented, when it presented one.
    lease_id: Option<String>,
    /// The lease epoch the proposer presented, when it presented one.
    lease_epoch: Option<u64>,
    /// Whether the proposal carried an evidence reference.
    evidence_supplied: bool,
}

impl TransitionRejection {
    fn payload(&self) -> serde_json::Value {
        serde_json::json!({
            "subject": self.subject,
            "entityId": self.entity_id,
            "requestedState": self.requested_state,
            "observedState": self.observed_state,
            "observedRevision": self.revision,
            "expectedRevision": self.expected_revision,
            "leaseId": self.lease_id,
            "leaseEpoch": self.lease_epoch,
            "evidenceSupplied": self.evidence_supplied,
            "code": self.code,
            "committedBy": TransitionActor::LifecycleAuthority.as_str(),
        })
    }
}

/// The stable reason code of a refused proposal.
fn rejection_code(error: &LedgerError) -> &'static str {
    match error {
        LedgerError::InvalidTransition { .. } => "INVALID_TRANSITION",
        LedgerError::InvalidSessionTransition { .. } => "INVALID_TRANSITION",
        LedgerError::StaleTransitionRevision { .. } => "STALE_REVISION",
        LedgerError::TransitionFenceRejected { .. } => "FENCED_LEASE",
        LedgerError::TransitionWithoutEvidence { .. } => "EVIDENCE_MISSING",
        LedgerError::MalformedEvidenceReference(_) => "MALFORMED_EVIDENCE",
        LedgerError::TaskNotFound(_) | LedgerError::SessionNotFound(_) => "UNKNOWN_ENTITY",
        _ => "REJECTED",
    }
}

/// A blank evidence reference is not an evidence reference.
fn require_evidence_reference(reference: &str) -> Result<(), LedgerError> {
    if reference.trim().is_empty() {
        return Err(LedgerError::MalformedEvidenceReference(
            "the reference is empty".to_owned(),
        ));
    }
    Ok(())
}

/// Verify the lease identity a proposal presents against the task's durable
/// fencing state (TA §5.2, §27.4).
///
/// A proposal that names no lease presents no fencing claim and is accepted as
/// far as this check is concerned; a proposal that names one must name a live
/// lease of the same task at its current epoch.
fn verify_transition_fence(
    connection: &Connection,
    task_id: &str,
    fence: &TransitionFence,
) -> Result<(), LedgerError> {
    let lease = load_lease(connection, &fence.lease_id)?;
    if lease.task_id != task_id {
        return Err(LedgerError::ClaimNotHeld {
            task_id: task_id.to_owned(),
            worker_id: lease.worker_run_id,
        });
    }
    if lease.lease_epoch != fence.lease_epoch {
        return Err(LedgerError::TransitionFenceRejected {
            lease_id: lease.lease_id,
            lease_epoch: fence.lease_epoch,
            current_lease_epoch: lease.lease_epoch,
        });
    }
    let current = current_lease_epoch(connection, task_id)?;
    if current != lease.lease_epoch || lease.reclaimed_by_epoch.is_some() {
        return Err(LedgerError::TransitionFenceRejected {
            lease_id: lease.lease_id,
            lease_epoch: fence.lease_epoch,
            current_lease_epoch: current.max(lease.reclaimed_by_epoch.unwrap_or(0)),
        });
    }
    Ok(())
}

/// The states a transition may not leave without naming evidence.
///
/// Completion is the one edge whose whole meaning is that validated,
/// evidence-bearing work finished (TA §45.1: the reducer rejects evidence-free
/// promotion).
fn requires_evidence(state: TaskExecutionState) -> bool {
    state == TaskExecutionState::Completed
}

/// Apply one task transition inside an open transaction.
///
/// Every precondition is checked before the first write, so a refusal leaves
/// the caller's transaction untouched and the state unchanged.
fn apply_task_transition(
    connection: &Connection,
    proposal: &TransitionProposal,
    rejection: &mut Option<TransitionRejection>,
) -> Result<TaskRecord, LedgerError> {
    let task_id = proposal.task_id.as_str();
    let next = proposal.next;
    let refuse = |error: LedgerError,
                  project_id: &str,
                  observed: &Option<String>,
                  revision: Option<i64>,
                  rejection: &mut Option<TransitionRejection>| {
        *rejection = Some(TransitionRejection {
            subject: "task",
            entity_id: task_id.to_owned(),
            project_id: project_id.to_owned(),
            requested_state: next.as_str().to_owned(),
            observed_state: observed.clone(),
            revision: revision.map(|value| value as u64),
            code: rejection_code(&error),
            expected_revision: proposal.expected_revision,
            lease_id: proposal.fence.as_ref().map(|fence| fence.lease_id.clone()),
            lease_epoch: proposal.fence.as_ref().map(|fence| fence.lease_epoch),
            evidence_supplied: proposal.evidence_ref.is_some(),
        });
        error
    };

    let row: Option<(String, String, i64, i64)> = connection
        .query_row(
            "SELECT project_id, state, revision, created_at FROM tasks WHERE task_id = ?1",
            params![task_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((project_id, current, stored_revision, created_at)) = row else {
        return Err(LedgerError::TaskNotFound(task_id.to_owned()));
    };
    let observed_state = Some(current.clone());
    let revision = Some(stored_revision);
    let from = TaskExecutionState::parse(&current)
        .ok_or_else(|| LedgerError::TaskNotFound(task_id.to_owned()))?;
    if !from.can_transition_to(next) {
        let error = LedgerError::InvalidTransition { from, to: next };
        return Err(refuse(
            error,
            &project_id,
            &observed_state,
            revision,
            rejection,
        ));
    }
    // A proposal that names the revision it reasoned about is refused when that
    // revision has moved; it is never re-anchored onto the newer state.
    if let Some(expected) = proposal.expected_revision
        && expected != stored_revision as u64
    {
        let error = LedgerError::StaleTransitionRevision {
            entity_id: task_id.to_owned(),
            expected,
            observed: stored_revision as u64,
        };
        return Err(refuse(
            error,
            &project_id,
            &observed_state,
            revision,
            rejection,
        ));
    }
    if let Some(fence) = &proposal.fence
        && let Err(error) = verify_transition_fence(connection, task_id, fence)
    {
        return Err(refuse(
            error,
            &project_id,
            &observed_state,
            revision,
            rejection,
        ));
    }
    let evidence_ref = match &proposal.evidence_ref {
        Some(reference) => {
            if let Err(error) = require_evidence_reference(reference) {
                return Err(refuse(
                    error,
                    &project_id,
                    &observed_state,
                    revision,
                    rejection,
                ));
            }
            Some(reference.trim())
        }
        None if requires_evidence(next) => {
            let error = LedgerError::TransitionWithoutEvidence {
                task_id: task_id.to_owned(),
                state: next,
            };
            return Err(refuse(
                error,
                &project_id,
                &observed_state,
                revision,
                rejection,
            ));
        }
        None => None,
    };

    let now = now_epoch();
    let new_revision = stored_revision + 1;
    connection.execute(
        "UPDATE tasks SET state = ?2, revision = ?3, updated_at = ?4, reason = ?5 WHERE task_id = ?1",
        params![
            task_id,
            next.as_str(),
            new_revision,
            now as i64,
            proposal.reason
        ],
    )?;
    let sequence = next_sequence(connection, &project_id)?;
    append_event(
        connection,
        &project_id,
        sequence,
        "task.state_changed",
        Some(task_id),
        &serde_json::json!({
            "from": from.as_str(),
            "to": next.as_str(),
            "reason": proposal.reason,
            "actor": proposal.proposed_by.as_str(),
            "committedBy": TransitionActor::LifecycleAuthority.as_str(),
            "revision": new_revision,
            "leaseId": proposal.fence.as_ref().map(|fence| fence.lease_id.clone()),
            "leaseEpoch": proposal.fence.as_ref().map(|fence| fence.lease_epoch),
            "evidenceRef": evidence_ref,
        }),
        now,
    )?;
    connection.execute(
        "INSERT INTO task_transitions (task_id, from_state, to_state, reason, actor, event_sequence, recorded_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            task_id,
            from.as_str(),
            next.as_str(),
            proposal.reason,
            proposal.proposed_by.as_str(),
            sequence as i64,
            now as i64
        ],
    )?;
    Ok(TaskRecord {
        task_id: task_id.to_owned(),
        project_id,
        state: next,
        revision: new_revision as u64,
        created_at: created_at as u64,
        updated_at: now,
        reason: proposal.reason.clone(),
    })
}

pub(crate) fn next_sequence(
    connection: &Connection,
    project_id: &str,
) -> Result<u64, rusqlite::Error> {
    let sequence: i64 = connection.query_row(
        "SELECT COALESCE(MAX(sequence), 0) + 1 FROM events WHERE project_id = ?1",
        params![project_id],
        |row| row.get(0),
    )?;
    Ok(sequence as u64)
}
pub(crate) fn append_event(
    connection: &Connection,
    project_id: &str,
    sequence: u64,
    event_type: &str,
    task_id: Option<&str>,
    payload: &serde_json::Value,
    recorded_at: u64,
) -> Result<(), rusqlite::Error> {
    connection.execute(
        "INSERT INTO events (project_id, sequence, event_type, task_id, payload, recorded_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            project_id,
            sequence as i64,
            event_type,
            task_id,
            payload.to_string(),
            recorded_at as i64
        ],
    )?;
    Ok(())
}

fn row_to_task(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaskRecord> {
    let state: String = row.get(2)?;
    // The state set is closed (BS §26.14). An unparseable stored token is
    // corruption and is reported, never defaulted into a runnable state: a
    // default would let restart recovery re-run a task whose real state was
    // lost, and would hide the damage.
    let state = TaskExecutionState::parse(&state).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            2,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown task-execution state '{state}'"),
            )),
        )
    })?;
    Ok(TaskRecord {
        task_id: row.get(0)?,
        project_id: row.get(1)?,
        state,
        revision: row.get::<_, i64>(3)? as u64,
        created_at: row.get::<_, i64>(4)? as u64,
        updated_at: row.get::<_, i64>(5)? as u64,
        reason: row.get(6)?,
    })
}
/// The validation evidence a known-good claim is bound to (BS §11.5).
///
/// A checkpoint becomes `knownGood` only when validation evidence passed
/// against the same `revisionReference` and `sourceFingerprint`, so the caller
/// states which revision and fingerprint its evidence was recorded against and
/// the storage authority refuses the promotion when they are not this
/// checkpoint's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownGoodEvidence {
    /// The validation snapshot whose run produced the evidence.
    pub validation_snapshot_id: String,
    /// The evidence records that passed.
    pub evidence_ids: Vec<String>,
    /// The revision the evidence was recorded against.
    pub revision_reference: String,
    /// The source fingerprint the evidence was recorded against, when the
    /// checkpoint wants to be bound to one.
    pub source_fingerprint: Option<String>,
}

/// The non-empty `evidenceIds` of a checkpoint record.
fn evidence_ids_of(record: &serde_json::Value) -> Vec<String> {
    record
        .get("evidenceIds")
        .and_then(serde_json::Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Verify that a known-good claim is bound to the checkpoint it promotes.
fn verify_known_good_binding(
    checkpoint_id: &str,
    stored_revision: Option<&str>,
    stored_fingerprint: Option<&str>,
    evidence: &KnownGoodEvidence,
) -> Result<(), LedgerError> {
    let refuse = |reason: String| LedgerError::CheckpointKnownGoodWithoutEvidence {
        checkpoint_id: checkpoint_id.to_owned(),
        reason,
    };
    if evidence.validation_snapshot_id.trim().is_empty() {
        return Err(refuse("it names no validation snapshot".to_owned()));
    }
    if evidence.evidence_ids.is_empty() {
        return Err(refuse("it names no evidence".to_owned()));
    }
    if let Some(blank) = evidence.evidence_ids.iter().find(|id| id.trim().is_empty()) {
        return Err(refuse(format!("the evidence id '{blank}' is empty")));
    }
    let revision = evidence.revision_reference.trim();
    if revision.is_empty() {
        return Err(refuse("it names no revision reference".to_owned()));
    }
    if stored_revision.map(str::trim) != Some(revision) {
        return Err(refuse(format!(
            "the evidence was recorded against revision {revision}, not this checkpoint's"
        )));
    }
    if evidence.source_fingerprint.as_deref() != stored_fingerprint {
        return Err(refuse(
            "the evidence was recorded against another source fingerprint".to_owned(),
        ));
    }
    Ok(())
}

/// Read one checkpoint row, selected in the order of CHECKPOINT_SELECT.
fn row_to_checkpoint(row: &rusqlite::Row<'_>) -> rusqlite::Result<CheckpointRecord> {
    let body: String = row.get(13)?;
    let body = serde_json::from_str(&body).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(13, rusqlite::types::Type::Text, Box::new(error))
    })?;
    Ok(CheckpointRecord {
        checkpoint_id: row.get(0)?,
        task_id: row.get(1)?,
        project_id: row.get(2)?,
        revision: row.get::<_, i64>(3)? as u64,
        label: row.get(4)?,
        created_at: row.get::<_, i64>(5)? as u64,
        tier: row.get(6)?,
        validity: row.get(7)?,
        retention_class: row.get(8)?,
        revision_reference: row.get(9)?,
        source_fingerprint: row.get(10)?,
        known_good: row.get::<_, i64>(11)? != 0,
        workspace_id: row.get(12)?,
        body,
    })
}
/// The `M2` ledger extension that carries the `M3` provider records.
impl Ledger {
    /// Insert or replace a provider profile.
    pub fn save_provider_profile(&self, profile: &ProviderProfile) -> Result<(), LedgerError> {
        let body = serde_json::to_string(profile).map_err(|error| {
            LedgerError::Sqlite(rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
        })?;
        let connection = self.connection.lock().expect("ledger mutex");
        connection.execute(
            "INSERT INTO provider_profiles (provider_profile_id, enabled, body, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(provider_profile_id) DO UPDATE SET
               enabled = excluded.enabled,
               body = excluded.body,
               updated_at = excluded.updated_at",
            params![
                profile.provider_profile_id,
                i64::from(profile.enabled),
                body,
                now_epoch() as i64
            ],
        )?;
        Ok(())
    }

    /// Read one provider profile.
    pub fn provider_profile(
        &self,
        provider_profile_id: &str,
    ) -> Result<Option<ProviderProfile>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let body: Option<String> = connection
            .query_row(
                "SELECT body FROM provider_profiles WHERE provider_profile_id = ?1",
                params![provider_profile_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(body) = body else {
            return Ok(None);
        };
        let profile = serde_json::from_str(&body).map_err(|error| {
            LedgerError::Sqlite(rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                Box::new(error),
            ))
        })?;
        Ok(Some(profile))
    }

    /// Record one provider attempt, its external effect, and its usage records
    /// in a single durable transaction. A request is never half-recorded.
    pub fn record_provider_request(
        &self,
        attempt: &ProviderRequestAttempt,
        effect: &ExternalEffectRecord,
        usage: &[UsageRecord],
    ) -> Result<(), LedgerError> {
        let attempt_body = serde_json::to_string(attempt).map_err(|error| {
            LedgerError::Sqlite(rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
        })?;
        let effect_body = serde_json::to_string(effect).map_err(|error| {
            LedgerError::Sqlite(rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
        })?;
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction()?;
        let now = now_epoch() as i64;
        transaction.execute(
            "INSERT OR REPLACE INTO provider_attempts
                (attempt_id, logical_request_id, provider_profile_id, model_id,
                 attempt_state, started_at, completed_at, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                attempt.attempt_id,
                attempt.logical_request_id,
                attempt.provider_profile_id,
                attempt.model_id,
                attempt.attempt_state.as_str(),
                attempt.started_at as i64,
                attempt.completed_at.map(|value| value as i64),
                attempt_body
            ],
        )?;
        transaction.execute(
            "INSERT OR REPLACE INTO external_effects
                (effect_id, operation_type, request_state, reconciliation_state,
                 response_reference, body, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                effect.effect_id,
                effect.operation_type,
                effect.request_state.as_str(),
                effect.reconciliation_state.as_str(),
                effect.response_reference,
                effect_body,
                now
            ],
        )?;
        for record in usage {
            let body = serde_json::to_string(record).map_err(|error| {
                LedgerError::Sqlite(rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
            })?;
            transaction.execute(
                "INSERT OR REPLACE INTO usage_records
                    (usage_id, task_id, worker_id, provider_request_id,
                     resource_class, observed_amount, attribution_status, body, recorded_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    record.usage_id,
                    record.task_id,
                    record.worker_id,
                    record.provider_request_id,
                    record.resource_class,
                    record.observed_amount.map(|value| value as i64),
                    record.attribution_status.as_str(),
                    body,
                    now
                ],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Every usage record attributed to a task, oldest first.
    pub fn usage_for_task(&self, task_id: &str) -> Result<Vec<UsageRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(
            "SELECT body FROM usage_records WHERE task_id = ?1 ORDER BY recorded_at, usage_id",
        )?;
        let rows = statement.query_map(params![task_id], |row| row.get::<_, String>(0))?;
        let mut records = Vec::new();
        for row in rows {
            let body = row?;
            let record: UsageRecord = serde_json::from_str(&body).map_err(|error| {
                LedgerError::Sqlite(rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(error),
                ))
            })?;
            records.push(record);
        }
        Ok(records)
    }

    /// Read one provider attempt.
    pub fn provider_attempt(
        &self,
        attempt_id: &str,
    ) -> Result<Option<ProviderRequestAttempt>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let body: Option<String> = connection
            .query_row(
                "SELECT body FROM provider_attempts WHERE attempt_id = ?1",
                params![attempt_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(body) = body else {
            return Ok(None);
        };
        let attempt = serde_json::from_str(&body).map_err(|error| {
            LedgerError::Sqlite(rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                Box::new(error),
            ))
        })?;
        Ok(Some(attempt))
    }

    /// Read one external effect record.
    pub fn external_effect(
        &self,
        effect_id: &str,
    ) -> Result<Option<ExternalEffectRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let body: Option<String> = connection
            .query_row(
                "SELECT body FROM external_effects WHERE effect_id = ?1",
                params![effect_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(body) = body else {
            return Ok(None);
        };
        let effect = serde_json::from_str(&body).map_err(|error| {
            LedgerError::Sqlite(rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                Box::new(error),
            ))
        })?;
        Ok(Some(effect))
    }
}
impl Ledger {
    /// Append one durable event to the project stream and return its sequence.
    pub fn record_event(
        &self,
        project_id: &str,
        event_type: &str,
        task_id: Option<&str>,
        payload: serde_json::Value,
    ) -> Result<u64, LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction()?;
        let next: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(sequence), 0) + 1 FROM events WHERE project_id = ?1",
            params![project_id],
            |row| row.get(0),
        )?;
        transaction.execute(
            "INSERT INTO events (project_id, sequence, event_type, task_id, payload, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                project_id,
                next,
                event_type,
                task_id,
                serde_json::to_string(&payload).unwrap_or_else(|_| "null".to_string()),
                now_epoch() as i64
            ],
        )?;
        transaction.commit()?;
        Ok(next as u64)
    }

    /// Persist one terminal session row.
    pub fn save_terminal_session(
        &self,
        session: &TerminalSessionRecord,
    ) -> Result<(), LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let body = serde_json::to_string(session).unwrap_or_else(|_| "{}".to_string());
        connection.execute(
            "INSERT INTO terminal_sessions
             (session_id, project_id, shell, state, process_id, columns, rows, created_at, closed_at, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(session_id) DO UPDATE SET
               state = excluded.state, process_id = excluded.process_id,
               columns = excluded.columns, rows = excluded.rows,
               closed_at = excluded.closed_at, body = excluded.body",
            params![
                session.session_id,
                session.project_id,
                session.shell,
                session.state,
                session.process_id.map(i64::from),
                i64::from(session.columns),
                i64::from(session.rows),
                session.created_at as i64,
                session.closed_at.map(|value| value as i64),
                body
            ],
        )?;
        Ok(())
    }

    /// Read one terminal session by id.
    pub fn terminal_session(
        &self,
        session_id: &str,
    ) -> Result<Option<TerminalSessionRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(
            "SELECT session_id, project_id, shell, state, process_id, columns, rows,
                    created_at, closed_at, body
             FROM terminal_sessions WHERE session_id = ?1",
        )?;
        let mut rows = statement.query(params![session_id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row_to_terminal_session(row)?))
        } else {
            Ok(None)
        }
    }

    /// List a project's terminal sessions, oldest first.
    pub fn terminal_sessions_for_project(
        &self,
        project_id: &str,
    ) -> Result<Vec<TerminalSessionRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(
            "SELECT session_id, project_id, shell, state, process_id, columns, rows,
                    created_at, closed_at, body
             FROM terminal_sessions WHERE project_id = ?1 ORDER BY created_at, session_id",
        )?;
        let mut rows = statement.query(params![project_id])?;
        let mut sessions = Vec::new();
        while let Some(row) = rows.next()? {
            sessions.push(row_to_terminal_session(row)?);
        }
        Ok(sessions)
    }

    /// Persist one canonical `BuildGateRecord` (`nirman-schemas.md` §2.112, TA §84.2).
    ///
    /// Re-recording an existing `gate_id` refreshes the observation fields but
    /// preserves an existing `invalidated_at`/`invalidation_reason`: a gate that
    /// was invalidated by a dependency change stays invalidated, so a repeated
    /// write can never clear invalidation history (TA §84.2).
    pub fn record_build_gate(
        &self,
        project_id: &str,
        task_id: &str,
        gate: &BuildGateRecord,
    ) -> Result<(), LedgerError> {
        gate.validate()
            .map_err(|defect| LedgerError::InvalidBuildGate(defect.code().to_owned()))?;
        let evidence_ids_json = serde_json::to_string(
            &gate
                .evidence_ids
                .iter()
                .map(EvidenceId::as_str)
                .collect::<Vec<_>>(),
        )
        .map_err(|error| LedgerError::InvalidBuildGate(error.to_string()))?;
        let connection = self.connection.lock().expect("ledger mutex");
        connection.execute(
            "INSERT INTO build_gate_records
             (gate_id, project_id, task_id, stage, platform, environment_id, revision,
              command_or_operation_ref, evidence_ids, result, recorded_at, invalidated_at, invalidation_reason)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, NULL, NULL)
             ON CONFLICT(gate_id) DO UPDATE SET
               project_id = excluded.project_id,
               task_id = excluded.task_id,
               stage = excluded.stage,
               platform = excluded.platform,
               environment_id = excluded.environment_id,
               revision = excluded.revision,
               command_or_operation_ref = excluded.command_or_operation_ref,
               evidence_ids = excluded.evidence_ids,
               result = excluded.result,
               recorded_at = excluded.recorded_at",
            params![
                gate.gate_id,
                project_id,
                task_id,
                gate.stage.as_str(),
                gate.platform,
                gate.environment_id,
                gate.revision,
                gate.command_or_operation_ref,
                evidence_ids_json,
                gate.result.as_str(),
                gate.recorded_at as i64,
            ],
        )?;
        Ok(())
    }

    /// List active (non-invalidated) `BuildGateRecord`s for a task, optionally filtered by revision.
    pub fn list_build_gates(
        &self,
        project_id: &str,
        task_id: &str,
        revision: Option<&str>,
    ) -> Result<Vec<BuildGateRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<(
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            i64,
        )> {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                row.get(7)?,
                row.get(8)?,
            ))
        };
        let raw_rows = if let Some(rev) = revision {
            let mut statement = connection.prepare(
                "SELECT gate_id, stage, platform, environment_id, revision,
                        command_or_operation_ref, evidence_ids, result, recorded_at
                 FROM build_gate_records
                 WHERE project_id = ?1 AND task_id = ?2 AND revision = ?3 AND invalidated_at IS NULL
                 ORDER BY recorded_at ASC, rowid ASC",
            )?;
            let iter = statement.query_map(params![project_id, task_id, rev], map_row)?;
            iter.collect::<Result<Vec<_>, _>>()?
        } else {
            let mut statement = connection.prepare(
                "SELECT gate_id, stage, platform, environment_id, revision,
                        command_or_operation_ref, evidence_ids, result, recorded_at
                 FROM build_gate_records
                 WHERE project_id = ?1 AND task_id = ?2 AND invalidated_at IS NULL
                 ORDER BY recorded_at ASC, rowid ASC",
            )?;
            let iter = statement.query_map(params![project_id, task_id], map_row)?;
            iter.collect::<Result<Vec<_>, _>>()?
        };

        let mut records = Vec::with_capacity(raw_rows.len());
        for (
            gate_id,
            stage_str,
            platform,
            environment_id,
            rev,
            command_or_operation_ref,
            evidence_ids_json,
            result_str,
            recorded_at,
        ) in raw_rows
        {
            let stage = GateStage::parse(&stage_str).ok_or_else(|| {
                LedgerError::InvalidBuildGate(format!("unknown stage '{stage_str}'"))
            })?;
            let result = ValidationOutcome::parse(&result_str).ok_or_else(|| {
                LedgerError::InvalidBuildGate(format!("unknown result '{result_str}'"))
            })?;
            let evidence_strs: Vec<String> = serde_json::from_str(&evidence_ids_json)
                .map_err(|error| LedgerError::InvalidBuildGate(error.to_string()))?;
            let evidence_ids = evidence_strs.into_iter().map(EvidenceId::new).collect();
            records.push(BuildGateRecord {
                gate_id,
                stage,
                platform,
                environment_id,
                revision: rev,
                command_or_operation_ref,
                evidence_ids,
                result,
                recorded_at: recorded_at.max(0) as u64,
            });
        }
        Ok(records)
    }

    /// Invalidate active `BuildGateRecord`s for a task (or a specific revision) when a dependency changes (TA §84.2).
    pub fn invalidate_build_gates(
        &self,
        project_id: &str,
        task_id: &str,
        revision: Option<&str>,
        reason: &str,
    ) -> Result<usize, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let now = now_epoch() as i64;
        let updated = if let Some(rev) = revision {
            connection.execute(
                "UPDATE build_gate_records
                 SET invalidated_at = ?1, invalidation_reason = ?2
                 WHERE project_id = ?3 AND task_id = ?4 AND revision = ?5 AND invalidated_at IS NULL",
                params![now, reason, project_id, task_id, rev],
            )?
        } else {
            connection.execute(
                "UPDATE build_gate_records
                 SET invalidated_at = ?1, invalidation_reason = ?2
                 WHERE project_id = ?3 AND task_id = ?4 AND invalidated_at IS NULL",
                params![now, reason, project_id, task_id],
            )?
        };
        Ok(updated)
    }

    /// Persist one declared `ValidationPlan` (schema §2.49, TA §58.9).
    ///
    /// Recording the same `plan_id` again with identical content is
    /// idempotent; a differing record under an existing `plan_id` is rejected.
    pub fn record_validation_plan(
        &self,
        project_id: &str,
        plan: &ValidationPlan,
    ) -> Result<(), LedgerError> {
        if plan.plan_id.trim().is_empty() {
            return Err(LedgerError::InvalidValidationPlan(
                "plan_id must not be empty".to_owned(),
            ));
        }
        if plan.task_id.trim().is_empty() {
            return Err(LedgerError::InvalidValidationPlan(
                "task_id must not be empty".to_owned(),
            ));
        }
        if plan.project_revision.trim().is_empty() {
            return Err(LedgerError::InvalidValidationPlan(
                "project_revision must not be empty".to_owned(),
            ));
        }
        let body = serde_json::to_string(plan)
            .map_err(|error| LedgerError::InvalidValidationPlan(error.to_string()))?;
        let connection = self.connection.lock().expect("ledger mutex");
        let existing: Option<String> = connection
            .query_row(
                "SELECT body FROM validation_plans WHERE plan_id = ?1 AND project_id = ?2",
                params![plan.plan_id, project_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(existing) = existing {
            if existing == body {
                return Ok(());
            }
            return Err(LedgerError::InvalidValidationPlan(format!(
                "plan {} already exists with different content",
                plan.plan_id
            )));
        }
        connection.execute(
            "INSERT INTO validation_plans
             (plan_id, project_id, task_id, project_revision, body, recorded_at,
              invalidated_at, invalidation_reason)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, NULL)",
            params![
                plan.plan_id,
                project_id,
                plan.task_id,
                plan.project_revision,
                body,
                now_epoch() as i64,
            ],
        )?;
        Ok(())
    }

    /// Load one active (non-invalidated) `ValidationPlan` for a project.
    pub fn validation_plan(
        &self,
        project_id: &str,
        plan_id: &str,
    ) -> Result<Option<ValidationPlan>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let body: Option<String> = connection
            .query_row(
                "SELECT body FROM validation_plans
                 WHERE project_id = ?1 AND plan_id = ?2 AND invalidated_at IS NULL",
                params![project_id, plan_id],
                |row| row.get(0),
            )
            .optional()?;
        body.map(|body| {
            serde_json::from_str(&body)
                .map_err(|error| LedgerError::InvalidValidationPlan(error.to_string()))
        })
        .transpose()
    }

    /// List active `ValidationPlan`s for a task, optionally filtered by revision.
    pub fn list_validation_plans(
        &self,
        project_id: &str,
        task_id: &str,
        revision: Option<&str>,
    ) -> Result<Vec<ValidationPlan>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let bodies: Vec<String> = if let Some(rev) = revision {
            let mut statement = connection.prepare(
                "SELECT body FROM validation_plans
                 WHERE project_id = ?1 AND task_id = ?2 AND project_revision = ?3
                   AND invalidated_at IS NULL
                 ORDER BY recorded_at ASC, rowid ASC",
            )?;
            let rows = statement.query_map(params![project_id, task_id, rev], |row| row.get(0))?;
            rows.collect::<Result<Vec<String>, _>>()?
        } else {
            let mut statement = connection.prepare(
                "SELECT body FROM validation_plans
                 WHERE project_id = ?1 AND task_id = ?2 AND invalidated_at IS NULL
                 ORDER BY recorded_at ASC, rowid ASC",
            )?;
            let rows = statement.query_map(params![project_id, task_id], |row| row.get(0))?;
            rows.collect::<Result<Vec<String>, _>>()?
        };
        bodies
            .into_iter()
            .map(|body| {
                serde_json::from_str(&body)
                    .map_err(|error| LedgerError::InvalidValidationPlan(error.to_string()))
            })
            .collect()
    }

    /// Invalidate active `ValidationPlan`s for a task (or a specific revision)
    /// when a dependency changes (BS §52.10.1, TA §58.9).
    pub fn invalidate_validation_plans(
        &self,
        project_id: &str,
        task_id: &str,
        revision: Option<&str>,
        reason: &str,
    ) -> Result<usize, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let now = now_epoch() as i64;
        let updated = if let Some(rev) = revision {
            connection.execute(
                "UPDATE validation_plans
                 SET invalidated_at = ?1, invalidation_reason = ?2
                 WHERE project_id = ?3 AND task_id = ?4 AND project_revision = ?5
                   AND invalidated_at IS NULL",
                params![now, reason, project_id, task_id, rev],
            )?
        } else {
            connection.execute(
                "UPDATE validation_plans
                 SET invalidated_at = ?1, invalidation_reason = ?2
                 WHERE project_id = ?3 AND task_id = ?4 AND invalidated_at IS NULL",
                params![now, reason, project_id, task_id],
            )?
        };
        Ok(updated)
    }

    /// Append one sequenced output chunk. A duplicate sequence is ignored.
    pub fn append_terminal_output(
        &self,
        session_id: &str,
        sequence: u64,
        stream: &str,
        text: &str,
    ) -> Result<(), LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        connection.execute(
            "INSERT OR IGNORE INTO terminal_output
             (session_id, sequence, stream, text, recorded_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                session_id,
                sequence as i64,
                stream,
                text,
                now_epoch() as i64
            ],
        )?;
        Ok(())
    }

    /// Read terminal output after `after_sequence`, in sequence order.
    pub fn terminal_output_after(
        &self,
        session_id: &str,
        after_sequence: u64,
    ) -> Result<Vec<TerminalOutputRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(
            "SELECT session_id, sequence, stream, text FROM terminal_output
             WHERE session_id = ?1 AND sequence > ?2 ORDER BY sequence",
        )?;
        let mut rows = statement.query(params![session_id, after_sequence as i64])?;
        let mut output = Vec::new();
        while let Some(row) = rows.next()? {
            output.push(TerminalOutputRecord {
                session_id: row.get(0)?,
                sequence: row.get::<_, i64>(1)? as u64,
                stream: row.get(2)?,
                text: row.get(3)?,
            });
        }
        Ok(output)
    }
}

/// A durable terminal session row (BS §76.1, TA §57.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalSessionRecord {
    /// Session identity.
    pub session_id: String,
    /// Owning project.
    pub project_id: String,
    /// Shell profile name.
    pub shell: String,
    /// `OPEN | CLOSED | FAILED`.
    pub state: String,
    /// Child process id while open.
    pub process_id: Option<u32>,
    /// Terminal columns.
    pub columns: u32,
    /// Terminal rows.
    pub rows: u32,
    /// Creation time, epoch seconds.
    pub created_at: u64,
    /// Close time, epoch seconds.
    pub closed_at: Option<u64>,
}

/// One sequenced terminal output chunk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalOutputRecord {
    /// Session identity.
    pub session_id: String,
    /// Strictly increasing sequence within the session.
    pub sequence: u64,
    /// `STDOUT | STDERR`.
    pub stream: String,
    /// Captured text.
    pub text: String,
}

fn row_to_terminal_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<TerminalSessionRecord> {
    let process_id: Option<i64> = row.get(4)?;
    let closed_at: Option<i64> = row.get(8)?;
    Ok(TerminalSessionRecord {
        session_id: row.get(0)?,
        project_id: row.get(1)?,
        shell: row.get(2)?,
        state: row.get(3)?,
        process_id: process_id.map(|value| value as u32),
        columns: row.get::<_, i64>(5)? as u32,
        rows: row.get::<_, i64>(6)? as u32,
        created_at: row.get::<_, i64>(7)? as u64,
        closed_at: closed_at.map(|value| value as u64),
    })
}

pub(crate) fn json_encode_error(error: serde_json::Error) -> LedgerError {
    LedgerError::Sqlite(rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
}

pub(crate) fn json_decode_error(error: serde_json::Error) -> LedgerError {
    LedgerError::Sqlite(rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        Box::new(error),
    ))
}

/// The derived background-continuity projection (BS §77).
///
/// The projection is stored in the ledger with a monotonic `state_version`, so
/// a late or replayed record can never overwrite a newer one. Writing it emits
/// a `continuity.projected` event; it never changes task state, evidence,
/// preview, artifact, promotion, or completion truth.
impl Ledger {
    /// Persist a continuity projection.
    ///
    /// Returns `false` without writing when a record with the same identity and
    /// an equal or higher `state_version` is already stored.
    pub fn save_continuity_projection(
        &self,
        record: &BackgroundContinuityRecord,
    ) -> Result<bool, LedgerError> {
        let body = serde_json::to_string(record).map_err(json_encode_error)?;
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let stored: Option<i64> = transaction
            .query_row(
                "SELECT state_version FROM continuity_projections WHERE continuity_id = ?1",
                params![record.continuity_id],
                |row| row.get(0),
            )
            .optional()?;
        if stored.is_some_and(|version| version as u64 >= record.state_version) {
            return Ok(false);
        }
        transaction.execute(
            "INSERT INTO continuity_projections
                (continuity_id, project_id, task_id, aggregate_state, state_version, body, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(continuity_id) DO UPDATE SET
               aggregate_state = excluded.aggregate_state,
               state_version = excluded.state_version,
               body = excluded.body,
               updated_at = excluded.updated_at",
            params![
                record.continuity_id,
                record.project_id,
                record.task_id,
                record.aggregate_state.as_str(),
                record.state_version as i64,
                body,
                record.updated_at as i64
            ],
        )?;
        let sequence = next_sequence(&transaction, &record.project_id)?;
        append_event(
            &transaction,
            &record.project_id,
            sequence,
            "continuity.projected",
            Some(&record.task_id),
            &serde_json::json!({
                "continuityId": record.continuity_id,
                "aggregateState": record.aggregate_state.as_str(),
                "stateVersion": record.state_version,
            }),
            record.updated_at,
        )?;
        transaction.commit()?;
        Ok(true)
    }

    /// Read one continuity projection.
    pub fn continuity_projection(
        &self,
        continuity_id: &str,
    ) -> Result<Option<BackgroundContinuityRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let body: Option<String> = connection
            .query_row(
                "SELECT body FROM continuity_projections WHERE continuity_id = ?1",
                params![continuity_id],
                |row| row.get(0),
            )
            .optional()?;
        body.map(|body| serde_json::from_str(&body).map_err(json_decode_error))
            .transpose()
    }

    /// Every continuity projection of one task, oldest version first.
    pub fn continuity_projections_for_task(
        &self,
        project_id: &str,
        task_id: &str,
    ) -> Result<Vec<BackgroundContinuityRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(
            "SELECT body FROM continuity_projections
             WHERE project_id = ?1 AND task_id = ?2 ORDER BY state_version, continuity_id",
        )?;
        let rows =
            statement.query_map(params![project_id, task_id], |row| row.get::<_, String>(0))?;
        let mut records = Vec::new();
        for row in rows {
            records.push(serde_json::from_str(&row?).map_err(json_decode_error)?);
        }
        Ok(records)
    }
}

/// The M8 multi-worker coordination store (TA §6.3, ADR-110).
impl Ledger {
    /// Record a dependency edge: `task_id` cannot be claimed until
    /// `depends_on_task_id` is `COMPLETED`.
    ///
    /// Both tasks must exist in `project_id`, and the edge must not create a
    /// cycle. Re-recording an existing edge is idempotent.
    pub fn add_task_dependency(
        &self,
        project_id: &str,
        task_id: &str,
        depends_on_task_id: &str,
    ) -> Result<DependencyEdge, LedgerError> {
        if task_id == depends_on_task_id {
            return Err(LedgerError::DependencyCycle {
                task_id: task_id.to_owned(),
                depends_on_task_id: depends_on_task_id.to_owned(),
            });
        }
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for candidate in [task_id, depends_on_task_id] {
            let owner: Option<String> = transaction
                .query_row(
                    "SELECT project_id FROM tasks WHERE task_id = ?1",
                    params![candidate],
                    |row| row.get(0),
                )
                .optional()?;
            match owner {
                None => return Err(LedgerError::TaskNotFound(candidate.to_owned())),
                Some(owner) if owner != project_id => {
                    return Err(LedgerError::DependencyProjectMismatch {
                        task_id: task_id.to_owned(),
                        depends_on_task_id: depends_on_task_id.to_owned(),
                    });
                }
                Some(_) => {}
            }
        }
        // Cycle check: if the dependency already (transitively) depends on the
        // dependent task, the new edge would close a loop.
        let edges: Vec<(String, String)> = {
            let mut statement =
                transaction.prepare("SELECT task_id, depends_on_task_id FROM task_dependencies")?;
            let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<Result<_, _>>()?
        };
        let mut frontier = vec![depends_on_task_id.to_owned()];
        let mut seen = std::collections::BTreeSet::new();
        while let Some(current) = frontier.pop() {
            if current == task_id {
                return Err(LedgerError::DependencyCycle {
                    task_id: task_id.to_owned(),
                    depends_on_task_id: depends_on_task_id.to_owned(),
                });
            }
            if !seen.insert(current.clone()) {
                continue;
            }
            for (from, to) in &edges {
                if *from == current {
                    frontier.push(to.clone());
                }
            }
        }
        let now = now_epoch();
        transaction.execute(
            "INSERT OR IGNORE INTO task_dependencies (task_id, depends_on_task_id, project_id)
             VALUES (?1, ?2, ?3)",
            params![task_id, depends_on_task_id, project_id],
        )?;
        append_event(
            &transaction,
            project_id,
            next_sequence(&transaction, project_id)?,
            "task.dependency_added",
            Some(task_id),
            &serde_json::json!({ "dependsOnTaskId": depends_on_task_id }),
            now,
        )?;
        transaction.commit()?;
        Ok(DependencyEdge {
            project_id: project_id.to_owned(),
            task_id: task_id.to_owned(),
            depends_on_task_id: depends_on_task_id.to_owned(),
        })
    }

    /// Direct dependencies of a task.
    pub fn dependencies_of(&self, task_id: &str) -> Result<Vec<String>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(
            "SELECT depends_on_task_id FROM task_dependencies
             WHERE task_id = ?1 ORDER BY depends_on_task_id",
        )?;
        let rows = statement.query_map(params![task_id], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The ready set of a project: `QUEUED` tasks whose dependencies are all
    /// `COMPLETED` and which no worker currently claims, oldest first.
    pub fn ready_tasks(&self, project_id: &str) -> Result<Vec<String>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(
            "SELECT t.task_id FROM tasks t
             WHERE t.project_id = ?1 AND t.state = ?2
               AND NOT EXISTS (SELECT 1 FROM task_claims c WHERE c.task_id = t.task_id)
               AND NOT EXISTS (
                   SELECT 1 FROM task_dependencies d
                   JOIN tasks dependency ON dependency.task_id = d.depends_on_task_id
                   WHERE d.task_id = t.task_id AND dependency.state <> ?3)
             ORDER BY t.created_at, t.task_id",
        )?;
        let rows = statement.query_map(
            params![
                project_id,
                TaskExecutionState::Queued.as_str(),
                TaskExecutionState::Completed.as_str()
            ],
            |row| row.get::<_, String>(0),
        )?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The current claim on a task, if any.
    pub fn task_claim(&self, task_id: &str) -> Result<Option<TaskClaim>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let claim = connection
            .query_row(
                "SELECT task_id, project_id, worker_id, claim_token, lease_epoch, claimed_at
                 FROM task_claims WHERE task_id = ?1",
                params![task_id],
                row_to_claim,
            )
            .optional()?;
        Ok(claim)
    }

    /// Atomically claim a queued task for `worker_id` at the current time.
    pub fn claim_task(
        &self,
        task_id: &str,
        worker_id: &str,
    ) -> Result<Option<TaskClaim>, LedgerError> {
        self.claim_task_at(task_id, worker_id, now_epoch())
    }

    /// Atomically claim a queued task for `worker_id`.
    ///
    /// The claim is one immediate SQLite transaction: the task must exist and
    /// be `QUEUED`, every dependency must be `COMPLETED`, and no other claim may
    /// hold it. Two concurrent attempts therefore yield exactly one winner; the
    /// loser receives `None` and changes nothing. The task-execution state is
    /// not changed by a claim.
    pub fn claim_task_at(
        &self,
        task_id: &str,
        worker_id: &str,
        claimed_at: u64,
    ) -> Result<Option<TaskClaim>, LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task: Option<(String, String)> = transaction
            .query_row(
                "SELECT project_id, state FROM tasks WHERE task_id = ?1",
                params![task_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((project_id, state)) = task else {
            return Err(LedgerError::TaskNotFound(task_id.to_owned()));
        };
        if state != TaskExecutionState::Queued.as_str() {
            return Ok(None);
        }
        let blocked: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM task_dependencies d
             JOIN tasks dependency ON dependency.task_id = d.depends_on_task_id
             WHERE d.task_id = ?1 AND dependency.state <> ?2",
            params![task_id, TaskExecutionState::Completed.as_str()],
            |row| row.get(0),
        )?;
        if blocked > 0 {
            return Ok(None);
        }
        let already_claimed: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM task_claims WHERE task_id = ?1",
            params![task_id],
            |row| row.get(0),
        )?;
        if already_claimed > 0 {
            return Ok(None);
        }
        let lease_epoch: i64 = transaction
            .query_row(
                "SELECT next_epoch FROM task_claim_epochs WHERE task_id = ?1",
                params![task_id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0)
            + 1;
        transaction.execute(
            "INSERT INTO task_claim_epochs (task_id, next_epoch) VALUES (?1, ?2)
             ON CONFLICT(task_id) DO UPDATE SET next_epoch = excluded.next_epoch",
            params![task_id, lease_epoch],
        )?;
        let claim_token = format!("claim-{task_id}-{claimed_at}-{lease_epoch}");
        transaction.execute(
            "INSERT INTO task_claims
                (task_id, project_id, worker_id, claim_token, lease_epoch, claimed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                task_id,
                project_id,
                worker_id,
                claim_token,
                lease_epoch,
                claimed_at as i64
            ],
        )?;
        append_event(
            &transaction,
            &project_id,
            next_sequence(&transaction, &project_id)?,
            "task.claimed",
            Some(task_id),
            &serde_json::json!({
                "workerId": worker_id,
                "claimToken": claim_token,
                "leaseEpoch": lease_epoch,
            }),
            claimed_at,
        )?;
        transaction.commit()?;
        Ok(Some(TaskClaim {
            task_id: task_id.to_owned(),
            project_id,
            worker_id: worker_id.to_owned(),
            claim_token,
            lease_epoch: lease_epoch as u64,
            claimed_at,
        }))
    }

    /// Release a claim held by `worker_id`.
    ///
    /// Returns `false` when the worker holds no claim on the task.
    pub fn release_task_claim(&self, task_id: &str, worker_id: &str) -> Result<bool, LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let held: Option<(String, String, i64)> = transaction
            .query_row(
                "SELECT project_id, claim_token, lease_epoch FROM task_claims
                 WHERE task_id = ?1 AND worker_id = ?2",
                params![task_id, worker_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let Some((project_id, claim_token, lease_epoch)) = held else {
            return Ok(false);
        };
        transaction.execute(
            "DELETE FROM task_claims WHERE task_id = ?1",
            params![task_id],
        )?;
        append_event(
            &transaction,
            &project_id,
            next_sequence(&transaction, &project_id)?,
            "task.claim_released",
            Some(task_id),
            &serde_json::json!({
                "workerId": worker_id,
                "claimToken": claim_token,
                "leaseEpoch": lease_epoch,
            }),
            now_epoch(),
        )?;
        transaction.commit()?;
        Ok(true)
    }

    /// Reclaim claims older than `stale_before` (epoch seconds), so a crashed
    /// worker cannot permanently block a task.
    ///
    /// Each reclaimed claim records its previous owner in a
    /// `task.claim_reclaimed` event before the claim is removed.
    pub fn reclaim_stale_claims(&self, stale_before: u64) -> Result<Vec<TaskClaim>, LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let stale: Vec<TaskClaim> = {
            let mut statement = transaction.prepare(
                "SELECT task_id, project_id, worker_id, claim_token, lease_epoch, claimed_at
                 FROM task_claims WHERE claimed_at < ?1 ORDER BY claimed_at, task_id",
            )?;
            let rows = statement.query_map(params![stale_before as i64], row_to_claim)?;
            rows.collect::<Result<_, _>>()?
        };
        for claim in &stale {
            transaction.execute(
                "DELETE FROM task_claims WHERE task_id = ?1 AND claim_token = ?2",
                params![claim.task_id, claim.claim_token],
            )?;
            append_event(
                &transaction,
                &claim.project_id,
                next_sequence(&transaction, &claim.project_id)?,
                "task.claim_reclaimed",
                Some(&claim.task_id),
                &serde_json::json!({
                    "previousWorkerId": claim.worker_id,
                    "claimToken": claim.claim_token,
                    "leaseEpoch": claim.lease_epoch,
                }),
                now_epoch(),
            )?;
        }
        transaction.commit()?;
        Ok(stale)
    }
}

/// The session-lifecycle half of the `LifecycleAuthority` commit path
/// (TA §36.2, §45.1).
impl Ledger {
    /// Read one session.
    pub fn session(&self, session_id: &str) -> Result<Option<SessionRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let record = connection
            .query_row(
                "SELECT session_id, project_id, state, revision, created_at, updated_at, reason
                 FROM sessions WHERE session_id = ?1",
                params![session_id],
                row_to_session,
            )
            .optional()?;
        Ok(record)
    }

    /// Admit a session in `CREATED`, recording the creating authority.
    pub(crate) fn admit_session(
        &self,
        project_id: &str,
        session_id: &str,
        reason: &str,
        proposed_by: TransitionActor,
    ) -> Result<SessionRecord, LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction()?;
        let now = now_epoch();
        transaction.execute(
            "INSERT INTO sessions (session_id, project_id, state, revision, created_at, updated_at, reason)
             VALUES (?1, ?2, ?3, 1, ?4, ?4, ?5)",
            params![
                session_id,
                project_id,
                ProductLifecycleState::Created.as_str(),
                now as i64,
                reason
            ],
        )?;
        let sequence = next_sequence(&transaction, project_id)?;
        append_event(
            &transaction,
            project_id,
            sequence,
            "session.created",
            None,
            &serde_json::json!({
                "sessionId": session_id,
                "state": ProductLifecycleState::Created.as_str(),
                "reason": reason,
                "actor": proposed_by.as_str(),
                "committedBy": TransitionActor::LifecycleAuthority.as_str(),
            }),
            now,
        )?;
        transaction.commit()?;
        Ok(SessionRecord {
            session_id: session_id.to_owned(),
            project_id: project_id.to_owned(),
            state: ProductLifecycleState::Created,
            revision: 1,
            created_at: now,
            updated_at: now,
            reason: reason.to_owned(),
        })
    }

    /// Commit a proposed session transition and record its event.
    ///
    /// This is the storage half of [`SessionReducer::commit_session`] and is
    /// not reachable outside the crate. The revision and evidence a proposal
    /// presents are verified here, and a refused proposal is filed as a durable
    /// integrity event without changing the session row (TA §45.1).
    pub(crate) fn commit_session_transition(
        &self,
        proposal: &SessionTransitionProposal,
    ) -> Result<SessionRecord, LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let mut rejection: Option<TransitionRejection> = None;
        let outcome = {
            let transaction = connection.transaction()?;
            match apply_session_transition(&transaction, proposal, &mut rejection) {
                Ok(record) => {
                    transaction.commit()?;
                    Ok(record)
                }
                Err(error) => {
                    drop(transaction);
                    Err(error)
                }
            }
        };
        if let (Err(_), Some(rejection)) = (&outcome, rejection) {
            let transaction = connection.transaction()?;
            append_event(
                &transaction,
                &rejection.project_id,
                next_sequence(&transaction, &rejection.project_id)?,
                SESSION_TRANSITION_REJECTED_EVENT,
                None,
                &rejection.payload(),
                now_epoch(),
            )?;
            transaction.commit()?;
        }
        outcome
    }
}

/// Apply one session transition inside an open transaction.
fn apply_session_transition(
    connection: &Connection,
    proposal: &SessionTransitionProposal,
    rejection: &mut Option<TransitionRejection>,
) -> Result<SessionRecord, LedgerError> {
    let session_id = proposal.session_id.as_str();
    let next = proposal.next;
    let row: Option<(String, String, i64, i64)> = connection
        .query_row(
            "SELECT project_id, state, revision, created_at FROM sessions WHERE session_id = ?1",
            params![session_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((project_id, current, revision, created_at)) = row else {
        return Err(LedgerError::SessionNotFound(session_id.to_owned()));
    };
    let refuse = |error: LedgerError,
                  project_id: &str,
                  observed: &str,
                  revision: i64,
                  rejection: &mut Option<TransitionRejection>| {
        *rejection = Some(TransitionRejection {
            subject: "session",
            entity_id: session_id.to_owned(),
            project_id: project_id.to_owned(),
            requested_state: next.as_str().to_owned(),
            observed_state: Some(observed.to_owned()),
            revision: Some(revision as u64),
            code: rejection_code(&error),
            expected_revision: proposal.expected_revision,
            lease_id: None,
            lease_epoch: None,
            evidence_supplied: proposal.evidence_ref.is_some(),
        });
        error
    };
    let from = parse_product_state(&current).ok_or_else(|| {
        LedgerError::MalformedTransition(format!(
            "session {session_id} has unknown state '{current}'"
        ))
    })?;
    if !from.can_transition_to(next) {
        let error = LedgerError::InvalidSessionTransition { from, to: next };
        return Err(refuse(error, &project_id, &current, revision, rejection));
    }
    if let Some(expected) = proposal.expected_revision
        && expected != revision as u64
    {
        let error = LedgerError::StaleTransitionRevision {
            entity_id: session_id.to_owned(),
            expected,
            observed: revision as u64,
        };
        return Err(refuse(error, &project_id, &current, revision, rejection));
    }
    let evidence_ref = match &proposal.evidence_ref {
        Some(reference) => {
            if let Err(error) = require_evidence_reference(reference) {
                return Err(refuse(error, &project_id, &current, revision, rejection));
            }
            Some(reference.trim())
        }
        None => None,
    };

    let now = now_epoch();
    let new_revision = revision + 1;
    connection.execute(
        "UPDATE sessions SET state = ?2, revision = ?3, updated_at = ?4, reason = ?5
         WHERE session_id = ?1",
        params![
            session_id,
            next.as_str(),
            new_revision,
            now as i64,
            proposal.reason
        ],
    )?;
    let sequence = next_sequence(connection, &project_id)?;
    append_event(
        connection,
        &project_id,
        sequence,
        "session.state_changed",
        None,
        &serde_json::json!({
            "sessionId": session_id,
            "from": from.as_str(),
            "to": next.as_str(),
            "reason": proposal.reason,
            "actor": proposal.proposed_by.as_str(),
            "committedBy": TransitionActor::LifecycleAuthority.as_str(),
            "revision": new_revision,
            "evidenceRef": evidence_ref,
        }),
        now,
    )?;
    Ok(SessionRecord {
        session_id: session_id.to_owned(),
        project_id,
        state: next,
        revision: new_revision as u64,
        created_at: created_at as u64,
        updated_at: now,
        reason: proposal.reason.clone(),
    })
}

fn parse_product_state(token: &str) -> Option<ProductLifecycleState> {
    ProductLifecycleState::ALL
        .into_iter()
        .find(|state| state.as_str() == token)
}

fn row_to_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionRecord> {
    let token: String = row.get(2)?;
    let state = parse_product_state(&token).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            2,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown session state '{token}'"),
            )),
        )
    })?;
    Ok(SessionRecord {
        session_id: row.get(0)?,
        project_id: row.get(1)?,
        state,
        revision: row.get::<_, i64>(3)? as u64,
        created_at: row.get::<_, i64>(4)? as u64,
        updated_at: row.get::<_, i64>(5)? as u64,
        reason: row.get(6)?,
    })
}

fn row_to_claim(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaskClaim> {
    Ok(TaskClaim {
        task_id: row.get(0)?,
        project_id: row.get(1)?,
        worker_id: row.get(2)?,
        claim_token: row.get(3)?,
        lease_epoch: row.get::<_, i64>(4)? as u64,
        claimed_at: row.get::<_, i64>(5)? as u64,
    })
}

/// One durable event of an external effect's own stream.
///
/// An `ExternalEffectRecord` is not project-scoped, so its events live beside
/// the record instead of in a project projection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectEventRecord {
    /// Event identity, monotonic.
    pub effect_event_id: u64,
    /// The effect the event belongs to.
    pub effect_id: String,
    /// Event type.
    pub event_type: String,
    /// Event payload.
    pub payload: serde_json::Value,
    /// Recorded time, epoch seconds.
    pub recorded_at: u64,
}

/// Worker launch, lease, and process records (TA §27.3, §27.4).
impl Ledger {
    /// Persist a worker launch intent and mint its lease, at the current time.
    pub fn persist_worker_launch_intent(
        &self,
        intent: &WorkerLaunchIntentRecord,
    ) -> Result<WorkerLease, LedgerError> {
        self.persist_worker_launch_intent_at(intent, now_epoch())
    }

    /// Persist a worker launch intent and mint its lease, at `now`, under the
    /// documented default capacity envelope (BS §26.3).
    pub fn persist_worker_launch_intent_at(
        &self,
        intent: &WorkerLaunchIntentRecord,
        now: u64,
    ) -> Result<WorkerLease, LedgerError> {
        self.persist_worker_launch_intent_within_capacity(
            intent,
            now,
            &WorkerLaunchCapacity::default(),
        )
    }

    /// Persist a worker launch intent and mint its lease, at `now`, within
    /// `capacity`.
    ///
    /// The intent, the lease, the minted attempt and epoch, and the
    /// `worker.launch_intent_persisted` event are committed in one immediate
    /// transaction before any process is spawned. The transaction enforces the
    /// preconditions of TA §27.3 and BS §26.3 before it writes anything:
    ///
    /// * the task exists and is in a state that admits a worker;
    /// * a task claimed by another worker is refused, so a launch cannot take
    ///   work out of the hands of the worker that holds the claim;
    /// * a task with a live lease is refused rather than given a second worker,
    ///   so a supervisor that restarts between the commit and the spawn cannot
    ///   duplicate a launch (it reads the pending intent instead,
    ///   [`Ledger::pending_worker_launches`]);
    /// * the per-task and global active-worker limits hold.
    pub fn persist_worker_launch_intent_within_capacity(
        &self,
        intent: &WorkerLaunchIntentRecord,
        now: u64,
        capacity: &WorkerLaunchCapacity,
    ) -> Result<WorkerLease, LedgerError> {
        validate_worker_launch_intent(intent)?;
        let resource_snapshot = intent.resource_snapshot.as_ref().map(ToString::to_string);
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task: Option<(String, String)> = transaction
            .query_row(
                "SELECT project_id, state FROM tasks WHERE task_id = ?1",
                params![intent.task_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((project_id, state_token)) = task else {
            return Err(LedgerError::TaskNotFound(intent.task_id.clone()));
        };
        let state = TaskExecutionState::parse(&state_token).ok_or_else(|| {
            LedgerError::MalformedTransition(format!(
                "task {} has unknown state '{state_token}'",
                intent.task_id
            ))
        })?;
        if !admits_worker_launch(state) {
            return Err(LedgerError::TaskNotRunnableForLaunch {
                task_id: intent.task_id.clone(),
                state,
            });
        }
        let claim: Option<String> = transaction
            .query_row(
                "SELECT worker_id FROM task_claims WHERE task_id = ?1",
                params![intent.task_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(holder) = claim
            && holder != intent.worker_run_id
        {
            return Err(LedgerError::ClaimNotHeld {
                task_id: intent.task_id.clone(),
                worker_id: holder,
            });
        }
        let live: Option<String> = transaction
            .query_row(
                "SELECT lease_id FROM worker_leases
                 WHERE task_id = ?1 AND assignment_status IN (?2, ?3)",
                params![
                    intent.task_id,
                    WorkerAssignmentStatus::Assigned.as_str(),
                    WorkerAssignmentStatus::Active.as_str()
                ],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(lease_id) = live {
            return Err(LedgerError::WorkerLaunchAlreadyPending {
                task_id: intent.task_id.clone(),
                lease_id,
            });
        }
        let task_live: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM worker_leases
             WHERE task_id = ?1 AND assignment_status IN (?2, ?3)",
            params![
                intent.task_id,
                WorkerAssignmentStatus::Assigned.as_str(),
                WorkerAssignmentStatus::Active.as_str()
            ],
            |row| row.get(0),
        )?;
        let per_task_limit = capacity.max_workers_per_task.max(1);
        if task_live >= per_task_limit as i64 {
            return Err(LedgerError::CapacityExhausted {
                scope: "task",
                limit: per_task_limit as u64,
            });
        }
        let active_workers: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM worker_leases WHERE assignment_status IN (?1, ?2)",
            params![
                WorkerAssignmentStatus::Assigned.as_str(),
                WorkerAssignmentStatus::Active.as_str()
            ],
            |row| row.get(0),
        )?;
        if active_workers >= capacity.max_active_workers as i64 {
            return Err(LedgerError::CapacityExhausted {
                scope: "global",
                limit: capacity.max_active_workers as u64,
            });
        }
        let attempt_id: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(attempt_id), 0) + 1 FROM worker_leases WHERE task_id = ?1",
            params![intent.task_id],
            |row| row.get(0),
        )?;
        // The epoch table holds the highest epoch ever assigned for the task;
        // every launch takes one more, so epochs are strictly increasing and a
        // reclaim always fences a strictly lower one.
        let lease_epoch: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(last_epoch), 0) + 1 FROM worker_lease_epochs WHERE task_id = ?1",
            params![intent.task_id],
            |row| row.get(0),
        )?;
        transaction.execute(
            "INSERT INTO worker_lease_epochs (task_id, last_epoch) VALUES (?1, ?2)
             ON CONFLICT(task_id) DO UPDATE SET last_epoch = excluded.last_epoch",
            params![intent.task_id, lease_epoch],
        )?;
        let lease_id = format!("lease-{}-{attempt_id}", intent.task_id);
        let lease_expiry = now.saturating_add(intent.lease_duration_seconds);
        transaction.execute(
            "INSERT INTO worker_runs
                (worker_run_id, lease_id, project_id, task_id, node_id, workspace,
                 role, execution_profile, model_profile_id, pipe_name, executable_path,
                 executable_version, attempt_id, lease_epoch, worker_state,
                 created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?16)",
            params![
                intent.worker_run_id,
                lease_id,
                project_id,
                intent.task_id,
                intent.node_id,
                intent.workspace,
                intent.role,
                intent.execution_profile,
                intent.model_profile_id,
                intent.pipe_name,
                intent.executable_path,
                intent.executable_version,
                attempt_id,
                lease_epoch,
                WorkerState::Created.as_str(),
                now as i64
            ],
        )?;
        transaction.execute(
            "INSERT INTO worker_leases
                (lease_id, worker_run_id, project_id, task_id, node_id, workspace,
                 process_id, attempt_id, lease_epoch, lease_start, lease_expiry,
                 heartbeat_sequence, resource_snapshot, cancellation_state,
                 assignment_status, reclaimed_by_epoch, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?8, ?9, ?10, 0, ?11, NULL, ?12, NULL, ?9)",
            params![
                lease_id,
                intent.worker_run_id,
                project_id,
                intent.task_id,
                intent.node_id,
                intent.workspace,
                attempt_id,
                lease_epoch,
                now as i64,
                lease_expiry as i64,
                resource_snapshot,
                WorkerAssignmentStatus::Assigned.as_str()
            ],
        )?;
        append_event(
            &transaction,
            &project_id,
            next_sequence(&transaction, &project_id)?,
            "worker.launch_intent_persisted",
            Some(&intent.task_id),
            &serde_json::json!({
                "workerRunId": intent.worker_run_id,
                "leaseId": lease_id,
                "attemptId": attempt_id,
                "leaseEpoch": lease_epoch,
                "nodeId": intent.node_id,
                "role": intent.role,
                "leaseExpiry": lease_expiry,
            }),
            now,
        )?;
        transaction.commit()?;
        Ok(WorkerLease {
            lease_id,
            worker_run_id: intent.worker_run_id.clone(),
            project_id,
            task_id: intent.task_id.clone(),
            node_id: intent.node_id.clone(),
            workspace: intent.workspace.clone(),
            process_id: None,
            attempt_id: attempt_id as u64,
            lease_epoch: lease_epoch as u64,
            lease_start: now,
            lease_expiry,
            heartbeat_sequence: 0,
            resource_snapshot: intent.resource_snapshot.clone(),
            cancellation_state: None,
            assignment_status: WorkerAssignmentStatus::Assigned,
            reclaimed_by_epoch: None,
            updated_at: now,
        })
    }

    /// Read one worker run.
    pub fn worker_run(&self, worker_run_id: &str) -> Result<Option<WorkerRunRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let record = connection
            .query_row(
                &format!("SELECT {WORKER_RUN_COLUMNS} FROM worker_runs WHERE worker_run_id = ?1"),
                params![worker_run_id],
                row_to_worker_run,
            )
            .optional()?;
        Ok(record)
    }

    /// Every worker run of a task, oldest attempt first.
    pub fn worker_runs_for_task(&self, task_id: &str) -> Result<Vec<WorkerRunRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(&format!(
            "SELECT {WORKER_RUN_COLUMNS} FROM worker_runs WHERE task_id = ?1 ORDER BY attempt_id"
        ))?;
        let rows = statement.query_map(params![task_id], row_to_worker_run)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Read one worker lease.
    pub fn worker_lease(&self, lease_id: &str) -> Result<Option<WorkerLease>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let record = connection
            .query_row(
                &format!("SELECT {WORKER_LEASE_COLUMNS} FROM worker_leases WHERE lease_id = ?1"),
                params![lease_id],
                row_to_worker_lease,
            )
            .optional()?;
        Ok(record)
    }

    /// The live lease of a task, if one exists.
    pub fn active_worker_lease(&self, task_id: &str) -> Result<Option<WorkerLease>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let record = connection
            .query_row(
                &format!(
                    "SELECT {WORKER_LEASE_COLUMNS} FROM worker_leases
                     WHERE task_id = ?1 AND assignment_status IN (?2, ?3)"
                ),
                params![
                    task_id,
                    WorkerAssignmentStatus::Assigned.as_str(),
                    WorkerAssignmentStatus::Active.as_str()
                ],
                row_to_worker_lease,
            )
            .optional()?;
        Ok(record)
    }

    /// Launch intents committed but not yet followed by a spawned process.
    ///
    /// After a restart this is the list a supervisor reconciles before it
    /// launches anything: each entry already has a lease, so no duplicate is
    /// created for it.
    pub fn pending_worker_launches(&self) -> Result<Vec<WorkerRunRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(&format!(
            "SELECT {WORKER_RUN_COLUMNS} FROM worker_runs WHERE worker_state = ?1
             ORDER BY created_at, worker_run_id"
        ))?;
        let rows =
            statement.query_map(params![WorkerState::Created.as_str()], row_to_worker_run)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Record the process identity of a committed launch intent.
    ///
    /// The attempt must still be live and its epoch current. A process can
    /// never be recorded before its intent, and a stale attempt can never
    /// record one after a reclaim.
    pub fn record_worker_process_started(
        &self,
        worker_run_id: &str,
        process_id: u32,
        started_at: u64,
    ) -> Result<WorkerProcessRecord, LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (run, lease) = load_run_and_lease(&transaction, worker_run_id)?;
        require_current_epoch(&transaction, &lease)?;
        if run.state != WorkerState::Created {
            return Err(LedgerError::WorkerAttemptNotLive {
                worker_run_id: worker_run_id.to_owned(),
                state: run.state,
            });
        }
        transaction.execute(
            "INSERT INTO worker_processes
                (worker_run_id, attempt_id, lease_id, lease_epoch, process_id,
                 started_at, ended_at, outcome, exit_code)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, NULL, NULL)",
            params![
                worker_run_id,
                lease.attempt_id as i64,
                lease.lease_id,
                lease.lease_epoch as i64,
                process_id,
                started_at as i64
            ],
        )?;
        transaction.execute(
            "UPDATE worker_runs SET worker_state = ?2, updated_at = ?3 WHERE worker_run_id = ?1",
            params![
                worker_run_id,
                WorkerState::Starting.as_str(),
                started_at as i64
            ],
        )?;
        transaction.execute(
            "UPDATE worker_leases SET process_id = ?2, assignment_status = ?3, updated_at = ?4
             WHERE lease_id = ?1",
            params![
                lease.lease_id,
                process_id,
                WorkerAssignmentStatus::Active.as_str(),
                started_at as i64
            ],
        )?;
        append_event(
            &transaction,
            &lease.project_id,
            next_sequence(&transaction, &lease.project_id)?,
            "worker.process_started",
            Some(&lease.task_id),
            &serde_json::json!({
                "workerRunId": worker_run_id,
                "leaseId": lease.lease_id,
                "attemptId": lease.attempt_id,
                "leaseEpoch": lease.lease_epoch,
                "processId": process_id,
            }),
            started_at,
        )?;
        transaction.commit()?;
        Ok(WorkerProcessRecord {
            worker_run_id: worker_run_id.to_owned(),
            lease_id: lease.lease_id,
            attempt_id: lease.attempt_id,
            lease_epoch: lease.lease_epoch,
            process_id,
            started_at,
            ended_at: None,
            outcome: None,
            exit_code: None,
        })
    }

    /// Persist one heartbeat of a live lease.
    ///
    /// Heartbeats are stored on the lease row, separate from model output, and
    /// their sequence must strictly advance. A heartbeat from a fenced attempt
    /// is refused, and so is one that arrives at or after the lease expiry:
    /// expiry is a trigger for liveness inspection and reclaim (TA §27.4), not
    /// a renewable condition. A heartbeat before expiry renews the lease for
    /// its original duration, so a healthy worker is never fenced merely
    /// because it has been running longer than the minted window. Renewal
    /// changes no epoch and no assignment; it is the same fenced transaction
    /// that records the sequence, so there is no second lease authority.
    pub fn record_worker_heartbeat(
        &self,
        lease_id: &str,
        heartbeat_sequence: u64,
        at: u64,
    ) -> Result<WorkerLease, LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let lease = load_lease(&transaction, lease_id)?;
        require_current_epoch(&transaction, &lease)?;
        let run = load_run(&transaction, &lease.worker_run_id)?;
        if !lease.assignment_status.is_live() || !run.state.can_heartbeat() {
            return Err(LedgerError::WorkerAttemptNotLive {
                worker_run_id: lease.worker_run_id,
                state: run.state,
            });
        }
        if heartbeat_sequence <= lease.heartbeat_sequence {
            return Err(LedgerError::HeartbeatOutOfOrder {
                lease_id: lease_id.to_owned(),
                stored: lease.heartbeat_sequence,
                presented: heartbeat_sequence,
            });
        }
        if at >= lease.lease_expiry {
            return Err(LedgerError::WorkerLeaseExpired {
                lease_id: lease_id.to_owned(),
                expired_at: lease.lease_expiry,
                presented_at: at,
            });
        }
        // The minted window is `lease_expiry - lease_start`; renewal keeps the
        // same window from the heartbeat, and never shortens it.
        let renewed_expiry =
            at.saturating_add(lease.lease_expiry.saturating_sub(lease.lease_start));
        transaction.execute(
            "UPDATE worker_leases SET heartbeat_sequence = ?2, lease_expiry = MAX(lease_expiry, ?4), updated_at = ?3 WHERE lease_id = ?1",
            params![
                lease_id,
                heartbeat_sequence as i64,
                at as i64,
                renewed_expiry as i64
            ],
        )?;
        // A heartbeat renews a lease; it never admits a worker. Activation is
        // the handshake's decision (TA §5.2 `CREATED → STARTING → ACTIVE`:
        // "handshake token digest verified"), so a process that beats without a
        // verified handshake stays `STARTING` and its attempt is still the one
        // liveness inspection must judge.
        transaction.commit()?;
        let mut updated = lease;
        updated.heartbeat_sequence = heartbeat_sequence;
        updated.lease_expiry = updated.lease_expiry.max(renewed_expiry);
        updated.updated_at = at;
        Ok(updated)
    }

    /// Record a verified worker handshake and admit the attempt as `ACTIVE`.
    ///
    /// TA §5.2 admits `STARTING → ACTIVE` on exactly one trigger: the handshake
    /// token digest is verified. The digest is derived from the committed launch
    /// record ([`derive_launch_handshake_digest`]) — the same record the
    /// supervisor reads to mint the one-time token it writes to the worker's
    /// standard input — so the ledger can verify the echo without ever storing
    /// the token itself. Activation additionally requires a live, unexpired
    /// lease and the current fencing epoch, because §33.3 renews a lease only
    /// while heartbeats, progress, and authority checks remain valid.
    ///
    /// A handshake that repeats after activation is idempotent: it records
    /// nothing and returns the lease unchanged.
    pub fn record_worker_handshake_verified(
        &self,
        worker_run_id: &str,
        presented_digest: &str,
        at: u64,
    ) -> Result<WorkerLease, LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (run, lease) = load_run_and_lease(&transaction, worker_run_id)?;
        require_current_epoch(&transaction, &lease)?;
        let expected = derive_launch_handshake_digest(&run);
        if !digest_matches(&expected, presented_digest) {
            return Err(LedgerError::WorkerHandshakeDigestMismatch {
                worker_run_id: worker_run_id.to_owned(),
            });
        }
        if run.state == WorkerState::Active {
            return Ok(lease);
        }
        if run.state != WorkerState::Starting {
            return Err(LedgerError::WorkerNotAwaitingHandshake {
                worker_run_id: worker_run_id.to_owned(),
                state: run.state,
            });
        }
        if !lease.assignment_status.is_live() {
            return Err(LedgerError::WorkerAttemptNotLive {
                worker_run_id: worker_run_id.to_owned(),
                state: run.state,
            });
        }
        if at >= lease.lease_expiry {
            return Err(LedgerError::WorkerLeaseExpired {
                lease_id: lease.lease_id.clone(),
                expired_at: lease.lease_expiry,
                presented_at: at,
            });
        }
        transaction.execute(
            "UPDATE worker_runs SET worker_state = ?2, updated_at = ?3 WHERE worker_run_id = ?1",
            params![worker_run_id, WorkerState::Active.as_str(), at as i64],
        )?;
        append_event(
            &transaction,
            &lease.project_id,
            next_sequence(&transaction, &lease.project_id)?,
            "worker.handshake_verified",
            Some(&lease.task_id),
            &serde_json::json!({
                "workerRunId": worker_run_id,
                "leaseId": lease.lease_id,
                "attemptId": lease.attempt_id,
                "leaseEpoch": lease.lease_epoch,
                "workerState": WorkerState::Active.as_str(),
                "connectionState": "ACTIVE",
            }),
            at,
        )?;
        transaction.commit()?;
        let mut updated = lease;
        updated.updated_at = at;
        Ok(updated)
    }

    /// Record the terminal outcome of a worker attempt.
    ///
    /// The attempt must be live and its epoch current, so a reclaimed attempt
    /// can never overwrite its successor. `COMPLETED` is the only success, and
    /// it is recorded only when the worker itself reports it.
    pub fn record_worker_terminal(
        &self,
        worker_run_id: &str,
        state: WorkerState,
        exit_code: Option<i32>,
        ended_at: u64,
    ) -> Result<WorkerLease, LedgerError> {
        if !state.is_terminal() {
            return Err(LedgerError::NonTerminalWorkerState(state));
        }
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (run, lease) = load_run_and_lease(&transaction, worker_run_id)?;
        require_current_epoch(&transaction, &lease)?;
        if run.state.is_terminal() {
            return Err(LedgerError::WorkerAttemptNotLive {
                worker_run_id: worker_run_id.to_owned(),
                state: run.state,
            });
        }
        let assignment = match state {
            WorkerState::Completed => WorkerAssignmentStatus::Completed,
            WorkerState::Cancelled => WorkerAssignmentStatus::Released,
            _ => WorkerAssignmentStatus::Failed,
        };
        let cancellation_state =
            (state == WorkerState::Cancelled).then(|| WorkerState::Cancelled.as_str().to_owned());
        transaction.execute(
            "UPDATE worker_runs SET worker_state = ?2, updated_at = ?3 WHERE worker_run_id = ?1",
            params![worker_run_id, state.as_str(), ended_at as i64],
        )?;
        transaction.execute(
            "UPDATE worker_leases
             SET assignment_status = ?2, cancellation_state = COALESCE(?3, cancellation_state),
                 updated_at = ?4
             WHERE lease_id = ?1",
            params![
                lease.lease_id,
                assignment.as_str(),
                cancellation_state,
                ended_at as i64
            ],
        )?;
        transaction.execute(
            "UPDATE worker_processes
             SET ended_at = ?3, outcome = ?4, exit_code = ?5
             WHERE worker_run_id = ?1 AND attempt_id = ?2 AND ended_at IS NULL",
            params![
                worker_run_id,
                lease.attempt_id as i64,
                ended_at as i64,
                state.as_str(),
                exit_code
            ],
        )?;
        append_event(
            &transaction,
            &lease.project_id,
            next_sequence(&transaction, &lease.project_id)?,
            "worker.terminated",
            Some(&lease.task_id),
            &serde_json::json!({
                "workerRunId": worker_run_id,
                "leaseId": lease.lease_id,
                "attemptId": lease.attempt_id,
                "leaseEpoch": lease.lease_epoch,
                "workerState": state.as_str(),
                "assignmentStatus": assignment.as_str(),
                "exitCode": exit_code,
            }),
            ended_at,
        )?;
        transaction.commit()?;
        let mut updated = lease;
        updated.assignment_status = assignment;
        updated.cancellation_state = cancellation_state.or(updated.cancellation_state);
        updated.updated_at = ended_at;
        Ok(updated)
    }

    /// Close the process record of a reclaimed attempt after the supervisor
    /// terminated it.
    ///
    /// A reclaimed attempt is fenced, so its own terminal report is refused
    /// ([`Ledger::record_worker_terminal`]). This records the supervisor's
    /// forced termination instead, under the reclaim, and never as a success:
    /// `COMPLETED` is not a permitted outcome for an attempt that was reclaimed.
    pub fn record_reclaimed_process_termination(
        &self,
        worker_run_id: &str,
        outcome: WorkerState,
        exit_code: Option<i32>,
        ended_at: u64,
    ) -> Result<WorkerProcessRecord, LedgerError> {
        if !outcome.is_terminal() {
            return Err(LedgerError::NonTerminalWorkerState(outcome));
        }
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (run, lease) = load_run_and_lease(&transaction, worker_run_id)?;
        if lease.reclaimed_by_epoch.is_none() {
            return Err(LedgerError::WorkerAttemptNotLive {
                worker_run_id: worker_run_id.to_owned(),
                state: run.state,
            });
        }
        if outcome == WorkerState::Completed {
            return Err(LedgerError::ReclaimedAttemptCannotComplete(
                worker_run_id.to_owned(),
            ));
        }
        let closed = transaction.execute(
            "UPDATE worker_processes
             SET ended_at = ?3, outcome = ?4, exit_code = ?5
             WHERE worker_run_id = ?1 AND attempt_id = ?2 AND ended_at IS NULL",
            params![
                worker_run_id,
                lease.attempt_id as i64,
                ended_at as i64,
                outcome.as_str(),
                exit_code
            ],
        )?;
        if closed == 0 {
            return Err(LedgerError::WorkerAttemptNotLive {
                worker_run_id: worker_run_id.to_owned(),
                state: run.state,
            });
        }
        append_event(
            &transaction,
            &lease.project_id,
            next_sequence(&transaction, &lease.project_id)?,
            "worker.reclaimed_process_terminated",
            Some(&lease.task_id),
            &serde_json::json!({
                "workerRunId": worker_run_id,
                "leaseId": lease.lease_id,
                "attemptId": lease.attempt_id,
                "leaseEpoch": lease.lease_epoch,
                "fencedByEpoch": lease.reclaimed_by_epoch,
                "workerState": outcome.as_str(),
                "exitCode": exit_code,
            }),
            ended_at,
        )?;
        let record = transaction.query_row(
            &format!(
                "SELECT {WORKER_PROCESS_COLUMNS} FROM worker_processes
                 WHERE worker_run_id = ?1 AND attempt_id = ?2"
            ),
            params![worker_run_id, lease.attempt_id as i64],
            row_to_worker_process,
        )?;
        transaction.commit()?;
        Ok(record)
    }

    /// Read the process record of one attempt.
    pub fn worker_process(
        &self,
        worker_run_id: &str,
        attempt_id: u64,
    ) -> Result<Option<WorkerProcessRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let record = connection
            .query_row(
                &format!(
                    "SELECT {WORKER_PROCESS_COLUMNS} FROM worker_processes
                     WHERE worker_run_id = ?1 AND attempt_id = ?2"
                ),
                params![worker_run_id, attempt_id as i64],
                row_to_worker_process,
            )
            .optional()?;
        Ok(record)
    }

    /// Reclaim one worker lease that liveness inspection found lost.
    ///
    /// The lease is released, the interrupted attempt is recorded, and a
    /// strictly higher fencing epoch is minted so nothing the old process does
    /// afterwards can be accepted. The task is then free for the requeued
    /// attempt named in the returned record.
    pub fn reclaim_worker_lease(
        &self,
        worker_run_id: &str,
        now: u64,
    ) -> Result<WorkerLeaseReclaim, LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (run, lease) = load_run_and_lease(&transaction, worker_run_id)?;
        if !lease.assignment_status.is_live() || run.state.is_terminal() {
            return Err(LedgerError::WorkerAttemptNotLive {
                worker_run_id: worker_run_id.to_owned(),
                state: run.state,
            });
        }
        let reclaim = reclaim_in(
            &transaction,
            &lease,
            run.state,
            ReclaimCause::ProcessLost,
            "worker lost",
            now,
        )?;
        transaction.commit()?;
        Ok(reclaim)
    }

    /// Reclaim every live lease whose expiry has passed at `now`.
    ///
    /// Each reclaim records an interruption and mints a higher epoch; none
    /// mutates the task lifecycle, which stays with `LifecycleAuthority`.
    pub fn reclaim_expired_worker_leases(
        &self,
        now: u64,
    ) -> Result<Vec<WorkerLeaseReclaim>, LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let expired: Vec<WorkerLease> = {
            let mut statement = transaction.prepare(&format!(
                "SELECT {WORKER_LEASE_COLUMNS} FROM worker_leases
                 WHERE assignment_status IN (?1, ?2) AND lease_expiry <= ?3
                 ORDER BY lease_expiry, task_id"
            ))?;
            let rows = statement.query_map(
                params![
                    WorkerAssignmentStatus::Assigned.as_str(),
                    WorkerAssignmentStatus::Active.as_str(),
                    now as i64
                ],
                row_to_worker_lease,
            )?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let mut reclaims = Vec::new();
        for lease in expired {
            let run = load_run(&transaction, &lease.worker_run_id)?;
            reclaims.push(reclaim_in(
                &transaction,
                &lease,
                run.state,
                ReclaimCause::HeartbeatTimeout,
                "lease expired",
                now,
            )?);
        }
        transaction.commit()?;
        Ok(reclaims)
    }
}

const WORKER_RUN_COLUMNS: &str = concat!(
    "worker_run_id, lease_id, project_id, task_id, node_id, workspace, role, ",
    "execution_profile, model_profile_id, pipe_name, executable_path, ",
    "executable_version, attempt_id, lease_epoch, worker_state, created_at, updated_at"
);

const WORKER_LEASE_COLUMNS: &str = concat!(
    "lease_id, worker_run_id, project_id, task_id, node_id, workspace, process_id, ",
    "attempt_id, lease_epoch, lease_start, lease_expiry, heartbeat_sequence, ",
    "resource_snapshot, cancellation_state, assignment_status, reclaimed_by_epoch, updated_at"
);

const WORKER_PROCESS_COLUMNS: &str = concat!(
    "worker_run_id, lease_id, attempt_id, lease_epoch, process_id, started_at, ",
    "ended_at, outcome, exit_code"
);

/// The handshake digest a launched worker must echo to be admitted (TA §5.2).
///
/// The digest is derived from the durable launch record the supervisor read to
/// mint the one-time token, so verification needs no stored secret: re-deriving
/// the same digest and comparing is exactly what the supervisor does when it
/// writes the token to the worker's standard input. The fields are the ones that
/// identify the attempt, so a handshake for another attempt or another pipe can
/// never verify.
pub fn derive_launch_handshake_digest(run: &WorkerRunRecord) -> String {
    fingerprint(&[
        &run.worker_run_id,
        &run.lease_id,
        &run.task_id,
        &run.node_id,
        &run.pipe_name,
        &run.attempt_id.to_string(),
        &run.lease_epoch.to_string(),
        &run.executable_version,
    ])
}

/// Deterministic FNV-1a fingerprint. No hash seed, so the value is stable across
/// processes and runs.
fn fingerprint(parts: &[&str]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Constant-time-insensitive comparison of two handshake digests.
///
/// The digest is not a secret and carries no authority of its own — it only
/// binds a handshake to its launch record — so a plain comparison is correct
/// here; it never becomes a credential check.
fn digest_matches(expected: &str, presented: &str) -> bool {
    !presented.trim().is_empty() && expected == presented.trim()
}

/// The task-execution states that admit a worker launch.
///
/// A worker may be launched for work that is queued, being planned, ready,
/// running (a replacement attempt), recovering, or retryable after a classified
/// failure. A task waiting for an approval or for a resource, paused,
/// validating, reconciling, cancelled, or finished is never given a new worker:
/// each of those states either forbids execution outright or must be left by
/// its own transition first (BS §26.14, TA §5.1).
fn admits_worker_launch(state: TaskExecutionState) -> bool {
    matches!(
        state,
        TaskExecutionState::Queued
            | TaskExecutionState::Planning
            | TaskExecutionState::Ready
            | TaskExecutionState::Running
            | TaskExecutionState::Recovering
            | TaskExecutionState::FailedRetryable
    )
}

fn validate_worker_launch_intent(intent: &WorkerLaunchIntentRecord) -> Result<(), LedgerError> {
    for (field, value) in [
        ("workerRunId", &intent.worker_run_id),
        ("taskId", &intent.task_id),
        ("nodeId", &intent.node_id),
        ("workspace", &intent.workspace),
        ("role", &intent.role),
        ("executionProfile", &intent.execution_profile),
        ("modelProfileId", &intent.model_profile_id),
        ("pipeName", &intent.pipe_name),
        ("executablePath", &intent.executable_path),
        ("executableVersion", &intent.executable_version),
    ] {
        if value.trim().is_empty() {
            return Err(LedgerError::MalformedWorkerLaunchIntent(format!(
                "{field} is empty"
            )));
        }
    }
    if intent.lease_duration_seconds == 0 {
        return Err(LedgerError::MalformedWorkerLaunchIntent(
            "leaseDurationSeconds must be positive".to_owned(),
        ));
    }
    Ok(())
}

fn current_lease_epoch(connection: &Connection, task_id: &str) -> rusqlite::Result<u64> {
    let epoch: Option<i64> = connection
        .query_row(
            "SELECT last_epoch FROM worker_lease_epochs WHERE task_id = ?1",
            params![task_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(epoch.unwrap_or(0) as u64)
}

fn require_current_epoch(connection: &Connection, lease: &WorkerLease) -> Result<(), LedgerError> {
    let assigned = current_lease_epoch(connection, &lease.task_id)?;
    // A reclaimed lease is fenced even before its successor is minted.
    let current = assigned.max(lease.reclaimed_by_epoch.unwrap_or(0));
    if current != lease.lease_epoch || lease.reclaimed_by_epoch.is_some() {
        return Err(LedgerError::StaleWorkerLease {
            lease_id: lease.lease_id.clone(),
            lease_epoch: lease.lease_epoch,
            current_lease_epoch: current,
        });
    }
    Ok(())
}

fn load_run(connection: &Connection, worker_run_id: &str) -> Result<WorkerRunRecord, LedgerError> {
    connection
        .query_row(
            &format!("SELECT {WORKER_RUN_COLUMNS} FROM worker_runs WHERE worker_run_id = ?1"),
            params![worker_run_id],
            row_to_worker_run,
        )
        .optional()?
        .ok_or_else(|| LedgerError::WorkerRunNotFound(worker_run_id.to_owned()))
}

fn load_lease(connection: &Connection, lease_id: &str) -> Result<WorkerLease, LedgerError> {
    connection
        .query_row(
            &format!("SELECT {WORKER_LEASE_COLUMNS} FROM worker_leases WHERE lease_id = ?1"),
            params![lease_id],
            row_to_worker_lease,
        )
        .optional()?
        .ok_or_else(|| LedgerError::WorkerLeaseNotFound(lease_id.to_owned()))
}

fn load_run_and_lease(
    connection: &Connection,
    worker_run_id: &str,
) -> Result<(WorkerRunRecord, WorkerLease), LedgerError> {
    let run = load_run(connection, worker_run_id)?;
    let lease = load_lease(connection, &run.lease_id)?;
    Ok((run, lease))
}

/// Why a lease is being reclaimed, which fixes the interruption state the
/// attempt is recorded in (TA §5.2, §27.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReclaimCause {
    /// The heartbeat went stale past the lease's expiry. §5.2 records a missed
    /// heartbeat as `TIMED_OUT`, a recoverable interruption: the process is
    /// terminated and the work is requeued, and no failure is asserted about it.
    HeartbeatTimeout,
    /// Liveness inspection found the process gone. §5.2 records a crash as
    /// `FAILED`.
    ProcessLost,
}

impl ReclaimCause {
    /// The worker state the interrupted attempt is recorded in.
    fn interruption_state(self) -> WorkerState {
        match self {
            Self::HeartbeatTimeout => WorkerState::TimedOut,
            Self::ProcessLost => WorkerState::Failed,
        }
    }

    /// The disposition §27.4 chooses for the reclaimed work.
    fn disposition(self) -> &'static str {
        // Both causes requeue: a reclaim mints the next attempt identity, and
        // §27.4 requires the interruption to be recorded before any resume,
        // requeue, recovery, or escalation decision is taken downstream.
        "REQUEUE"
    }
}

/// Fence and release one lease inside an open immediate transaction.
fn reclaim_in(
    transaction: &Connection,
    lease: &WorkerLease,
    interrupted_state: WorkerState,
    cause: ReclaimCause,
    reason: &str,
    now: u64,
) -> Result<WorkerLeaseReclaim, LedgerError> {
    let interruption = cause.interruption_state();
    let current = current_lease_epoch(transaction, &lease.task_id)?;
    let fenced = current.max(lease.lease_epoch) + 1;
    let released = transaction.execute(
        "UPDATE worker_leases
         SET assignment_status = ?2, reclaimed_by_epoch = ?3, updated_at = ?4
         WHERE lease_id = ?1 AND assignment_status IN (?5, ?6)",
        params![
            lease.lease_id,
            WorkerAssignmentStatus::Released.as_str(),
            fenced as i64,
            now as i64,
            WorkerAssignmentStatus::Assigned.as_str(),
            WorkerAssignmentStatus::Active.as_str()
        ],
    )?;
    if released == 0 {
        return Err(LedgerError::WorkerAttemptNotLive {
            worker_run_id: lease.worker_run_id.clone(),
            state: interrupted_state,
        });
    }
    // The interruption is recorded as the state the cause names — `TIMED_OUT`
    // for a missed heartbeat, `FAILED` for a lost process — and never as
    // `COMPLETED`. A terminal attempt keeps the state it already reached.
    transaction.execute(
        "UPDATE worker_runs SET worker_state = ?2, updated_at = ?3
         WHERE worker_run_id = ?1 AND worker_state NOT IN (?4, ?5, ?6, ?7)",
        params![
            lease.worker_run_id,
            interruption.as_str(),
            now as i64,
            WorkerState::Completed.as_str(),
            WorkerState::Failed.as_str(),
            WorkerState::TimedOut.as_str(),
            WorkerState::Cancelled.as_str()
        ],
    )?;
    let next_attempt_id: i64 = transaction.query_row(
        "SELECT COALESCE(MAX(attempt_id), 0) + 1 FROM worker_leases WHERE task_id = ?1",
        params![lease.task_id],
        |row| row.get(0),
    )?;
    append_event(
        transaction,
        &lease.project_id,
        next_sequence(transaction, &lease.project_id)?,
        "worker.lease_reclaimed",
        Some(&lease.task_id),
        &serde_json::json!({
            "workerRunId": lease.worker_run_id,
            "leaseId": lease.lease_id,
            "attemptId": lease.attempt_id,
            "previousLeaseEpoch": lease.lease_epoch,
            "fencedLeaseEpoch": fenced,
            "nextAttemptId": next_attempt_id,
            "processId": lease.process_id,
            "interruptedState": interrupted_state.as_str(),
            "recordedState": interruption.as_str(),
            "disposition": cause.disposition(),
            "reason": reason,
        }),
        now,
    )?;
    Ok(WorkerLeaseReclaim {
        lease: lease.clone(),
        interrupted_state,
        next_attempt_id: next_attempt_id as u64,
        fenced_lease_epoch: fenced,
    })
}

fn row_to_worker_run(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorkerRunRecord> {
    Ok(WorkerRunRecord {
        worker_run_id: row.get(0)?,
        lease_id: row.get(1)?,
        project_id: row.get(2)?,
        task_id: row.get(3)?,
        node_id: row.get(4)?,
        workspace: row.get(5)?,
        role: row.get(6)?,
        execution_profile: row.get(7)?,
        model_profile_id: row.get(8)?,
        pipe_name: row.get(9)?,
        executable_path: row.get(10)?,
        executable_version: row.get(11)?,
        attempt_id: row.get::<_, i64>(12)? as u64,
        lease_epoch: row.get::<_, i64>(13)? as u64,
        state: parse_worker_state(row, 14)?,
        created_at: row.get::<_, i64>(15)? as u64,
        updated_at: row.get::<_, i64>(16)? as u64,
    })
}

fn row_to_worker_lease(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorkerLease> {
    let snapshot: Option<String> = row.get(12)?;
    let assignment: String = row.get(14)?;
    Ok(WorkerLease {
        lease_id: row.get(0)?,
        worker_run_id: row.get(1)?,
        project_id: row.get(2)?,
        task_id: row.get(3)?,
        node_id: row.get(4)?,
        workspace: row.get(5)?,
        process_id: row.get::<_, Option<i64>>(6)?.map(|value| value as u32),
        attempt_id: row.get::<_, i64>(7)? as u64,
        lease_epoch: row.get::<_, i64>(8)? as u64,
        lease_start: row.get::<_, i64>(9)? as u64,
        lease_expiry: row.get::<_, i64>(10)? as u64,
        heartbeat_sequence: row.get::<_, i64>(11)? as u64,
        resource_snapshot: snapshot.and_then(|value| serde_json::from_str(&value).ok()),
        cancellation_state: row.get(13)?,
        assignment_status: WorkerAssignmentStatus::parse(&assignment).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                14,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("unknown worker assignment status '{assignment}'"),
                )),
            )
        })?,
        reclaimed_by_epoch: row.get::<_, Option<i64>>(15)?.map(|value| value as u64),
        updated_at: row.get::<_, i64>(16)? as u64,
    })
}

fn row_to_worker_process(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorkerProcessRecord> {
    let outcome: Option<String> = row.get(7)?;
    let outcome = match outcome {
        Some(token) => Some(WorkerState::parse(&token).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                7,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("unknown worker state '{token}'"),
                )),
            )
        })?),
        None => None,
    };
    Ok(WorkerProcessRecord {
        worker_run_id: row.get(0)?,
        lease_id: row.get(1)?,
        attempt_id: row.get::<_, i64>(2)? as u64,
        lease_epoch: row.get::<_, i64>(3)? as u64,
        process_id: row.get::<_, i64>(4)? as u32,
        started_at: row.get::<_, i64>(5)? as u64,
        ended_at: row.get::<_, Option<i64>>(6)?.map(|value| value as u64),
        outcome,
        exit_code: row.get::<_, Option<i64>>(8)?.map(|value| value as i32),
    })
}

fn parse_worker_state(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<WorkerState> {
    let token: String = row.get(index)?;
    WorkerState::parse(&token).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown worker state '{token}'"),
            )),
        )
    })
}

/// External-effect reconciliation (TA §36.4).
impl Ledger {
    /// Move every `UNKNOWN` external effect into `RECONCILING`.
    ///
    /// An unknown outcome is never retried and never becomes a success: this
    /// scan writes only `RECONCILING`, records a durable event per effect, and
    /// leaves the outcome to the inspection that the `ExternalEffectCoordinator`
    /// owns. Effects already moved are not selected again.
    pub fn scan_external_effects_for_reconciliation(
        &self,
    ) -> Result<Vec<ExternalEffectRecord>, LedgerError> {
        let mut connection = self.connection.lock().expect("ledger mutex");
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let unknown: Vec<(String, String)> = {
            let mut statement = transaction.prepare(
                "SELECT effect_id, body FROM external_effects
                 WHERE reconciliation_state = ?1 ORDER BY recorded_at, effect_id",
            )?;
            let rows = statement
                .query_map(params![ReconciliationState::Unknown.as_str()], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })?;
            rows.collect::<Result<_, _>>()?
        };
        let now = now_epoch();
        let mut moved = Vec::new();
        for (effect_id, body) in unknown {
            let mut record: ExternalEffectRecord =
                serde_json::from_str(&body).map_err(json_decode_error)?;
            if record.reconciliation_state != ReconciliationState::Unknown {
                continue;
            }
            let prior = record.reconciliation_state;
            record.reconciliation_state = ReconciliationState::Reconciling;
            let updated = transaction.execute(
                "UPDATE external_effects SET reconciliation_state = ?2, body = ?3
                 WHERE effect_id = ?1 AND reconciliation_state = ?4",
                params![
                    effect_id,
                    record.reconciliation_state.as_str(),
                    serde_json::to_string(&record).map_err(json_encode_error)?,
                    prior.as_str()
                ],
            )?;
            if updated == 0 {
                continue;
            }
            transaction.execute(
                "INSERT INTO external_effect_events (effect_id, event_type, payload, recorded_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    effect_id,
                    "external_effect.reconciliation_started",
                    serde_json::json!({
                        "effectId": record.effect_id,
                        "operationType": record.operation_type,
                        "requestState": record.request_state.as_str(),
                        "fromReconciliationState": prior.as_str(),
                        "toReconciliationState": record.reconciliation_state.as_str(),
                    })
                    .to_string(),
                    now as i64
                ],
            )?;
            moved.push(record);
        }
        transaction.commit()?;
        Ok(moved)
    }

    /// The durable events of one external effect, oldest first.
    pub fn external_effect_events(
        &self,
        effect_id: &str,
    ) -> Result<Vec<EffectEventRecord>, LedgerError> {
        let connection = self.connection.lock().expect("ledger mutex");
        let mut statement = connection.prepare(
            "SELECT effect_event_id, effect_id, event_type, payload, recorded_at
             FROM external_effect_events WHERE effect_id = ?1 ORDER BY effect_event_id",
        )?;
        let rows = statement.query_map(params![effect_id], |row| {
            let payload: String = row.get(3)?;
            Ok(EffectEventRecord {
                effect_event_id: row.get::<_, i64>(0)? as u64,
                effect_id: row.get(1)?,
                event_type: row.get(2)?,
                payload: serde_json::from_str(&payload).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        3,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })?,
                recorded_at: row.get::<_, i64>(4)? as u64,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
}

/// Shared primitives and the M16/M25/M34 queries (TA §7, §18).
impl Ledger {
    /// Lock the ledger connection for a caller that owns a transaction.
    ///
    /// Every write still passes through one SQLite connection, so a module that
    /// needs a multi-statement transaction takes this guard and commits inside
    /// it rather than opening a second connection.
    pub(crate) fn lock_connection(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.connection.lock().expect("ledger mutex")
    }

    /// The newest checkpoint of a task that is both `knownGood` and `VALID`
    /// (TA §18). It is selected by durability, never by recency alone.
    pub fn last_known_good_checkpoint(
        &self,
        task_id: &str,
    ) -> Result<Option<CheckpointRecord>, LedgerError> {
        let connection = self.lock_connection();
        let record = connection
            .query_row(
                "SELECT checkpoint_id, task_id, project_id, revision, label, created_at, tier, validity, retention_class, revision_reference, source_fingerprint, known_good, workspace_id, body
                 FROM checkpoints
                 WHERE task_id = ?1 AND known_good = 1 AND validity = ?2
                 ORDER BY created_at DESC, checkpoint_id DESC LIMIT 1",
                params![task_id, CHECKPOINT_VALIDITY_VALID],
                row_to_checkpoint,
            )
            .optional()?;
        Ok(record)
    }

    /// Promote a VALID checkpoint to `knownGood` after its validation passed.
    ///
    /// The row, the canonical record body, and the event change together. A
    /// checkpoint that is not VALID cannot become known-good: restoring it
    /// would resume from a revision that has already moved. Nor can one become
    /// known-good on unbound evidence: the evidence the caller names must have
    /// passed against this checkpoint's own `revisionReference` and
    /// `sourceFingerprint`, or the promotion is refused (BS §11.5).
    pub fn mark_checkpoint_known_good(
        &self,
        checkpoint_id: &str,
        evidence: &KnownGoodEvidence,
    ) -> Result<CheckpointRecord, LedgerError> {
        let mut connection = self.lock_connection();
        let transaction = connection.transaction()?;
        let (task_id, project_id, validity, revision_reference, source_fingerprint, body): (
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            String,
        ) = transaction
            .query_row(
                "SELECT task_id, project_id, validity, revision_reference, source_fingerprint, body
                 FROM checkpoints WHERE checkpoint_id = ?1",
                params![checkpoint_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| LedgerError::CheckpointNotFound(checkpoint_id.to_owned()))?;
        if validity != CHECKPOINT_VALIDITY_VALID {
            return Err(LedgerError::CheckpointNotValid {
                checkpoint_id: checkpoint_id.to_owned(),
                validity,
            });
        }
        verify_known_good_binding(
            checkpoint_id,
            revision_reference.as_deref(),
            source_fingerprint.as_deref(),
            evidence,
        )?;
        let mut record: serde_json::Value =
            serde_json::from_str(&body).map_err(json_decode_error)?;
        if let Some(object) = record.as_object_mut() {
            object.insert("knownGood".to_owned(), serde_json::Value::Bool(true));
            object.insert(
                "validationSnapshotId".to_owned(),
                serde_json::Value::String(evidence.validation_snapshot_id.clone()),
            );
            object.insert(
                "evidenceIds".to_owned(),
                serde_json::Value::Array(
                    evidence
                        .evidence_ids
                        .iter()
                        .map(|id| serde_json::Value::String(id.clone()))
                        .collect(),
                ),
            );
            object.insert(
                "retentionClass".to_owned(),
                serde_json::Value::String("LAST_KNOWN_GOOD".to_owned()),
            );
        }
        transaction.execute(
            "UPDATE checkpoints SET known_good = 1, retention_class = ?2, body = ?3
             WHERE checkpoint_id = ?1",
            params![checkpoint_id, "LAST_KNOWN_GOOD", record.to_string()],
        )?;
        append_event(
            &transaction,
            &project_id,
            next_sequence(&transaction, &project_id)?,
            "checkpoint.known_good",
            Some(&task_id),
            &serde_json::json!({
                "checkpointId": checkpoint_id,
                "validationSnapshotId": evidence.validation_snapshot_id,
                "evidenceIds": evidence.evidence_ids,
                "revisionReference": revision_reference,
                "sourceFingerprint": source_fingerprint,
            }),
            now_epoch(),
        )?;
        transaction.commit()?;
        drop(connection);
        self.checkpoints_for_task(&task_id)?
            .into_iter()
            .find(|checkpoint| checkpoint.checkpoint_id == checkpoint_id)
            .ok_or_else(|| LedgerError::CheckpointNotFound(checkpoint_id.to_owned()))
    }

    /// Invalidate every VALID checkpoint of a task newer than `checkpoint_id`.
    ///
    /// Called after a backtrack to a known-good checkpoint: the newer
    /// checkpoints describe an abandoned lineage and the preview built from
    /// them is no longer current. Each invalidation updates the row and the
    /// canonical record body and appends a `checkpoint.invalidated` event
    /// carrying the preview-invalidation fact.
    pub fn invalidate_checkpoints_after(
        &self,
        task_id: &str,
        checkpoint_id: &str,
    ) -> Result<usize, LedgerError> {
        let mut connection = self.lock_connection();
        let transaction = connection.transaction()?;
        let (anchor_created_at, project_id): (i64, String) = transaction
            .query_row(
                "SELECT created_at, project_id FROM checkpoints WHERE checkpoint_id = ?1 AND task_id = ?2",
                params![checkpoint_id, task_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| LedgerError::CheckpointNotFound(checkpoint_id.to_owned()))?;
        let stale: Vec<(String, String)> = {
            let mut statement = transaction.prepare(
                "SELECT checkpoint_id, body FROM checkpoints
                 WHERE task_id = ?1 AND validity = ?2
                   AND (created_at > ?3 OR (created_at = ?3 AND checkpoint_id > ?4))
                 ORDER BY created_at, checkpoint_id",
            )?;
            let rows = statement.query_map(
                params![
                    task_id,
                    CHECKPOINT_VALIDITY_VALID,
                    anchor_created_at,
                    checkpoint_id
                ],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            rows.collect::<Result<_, _>>()?
        };
        let now = now_epoch();
        for (invalidated_id, body) in &stale {
            let mut record: serde_json::Value =
                serde_json::from_str(body).map_err(json_decode_error)?;
            let preview_revision = record
                .get("previewRevisionId")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            if let Some(object) = record.as_object_mut() {
                object.insert(
                    "validity".to_owned(),
                    serde_json::Value::String("INVALIDATED".to_owned()),
                );
            }
            transaction.execute(
                "UPDATE checkpoints SET validity = 'INVALIDATED', body = ?2 WHERE checkpoint_id = ?1",
                params![invalidated_id, record.to_string()],
            )?;
            append_event(
                &transaction,
                &project_id,
                next_sequence(&transaction, &project_id)?,
                "checkpoint.invalidated",
                Some(task_id),
                &serde_json::json!({
                    "checkpointId": invalidated_id,
                    "restoredCheckpointId": checkpoint_id,
                    "previewInvalidated": true,
                    "previewRevisionId": preview_revision,
                }),
                now,
            )?;
        }
        transaction.commit()?;
        Ok(stale.len())
    }

    /// Every project that owns at least one task, in deterministic order.
    pub fn projects_with_tasks(&self) -> Result<Vec<String>, LedgerError> {
        let connection = self.lock_connection();
        let mut statement =
            connection.prepare("SELECT DISTINCT project_id FROM tasks ORDER BY project_id")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Queued and running task counts per project, for cross-project accounting
    /// (TA §7.2). Ordered by project id.
    pub fn project_task_counts(&self) -> Result<Vec<ProjectTaskCounts>, LedgerError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(
            "SELECT project_id,
                    SUM(CASE WHEN state = ?1 THEN 1 ELSE 0 END),
                    SUM(CASE WHEN state = ?2 THEN 1 ELSE 0 END),
                    SUM(CASE WHEN state = ?3 THEN 1 ELSE 0 END),
                    MIN(CASE WHEN state = ?1 THEN created_at END)
             FROM tasks GROUP BY project_id ORDER BY project_id",
        )?;
        let rows = statement.query_map(
            params![
                TaskExecutionState::Queued.as_str(),
                TaskExecutionState::Running.as_str(),
                TaskExecutionState::Paused.as_str()
            ],
            |row| {
                Ok(ProjectTaskCounts {
                    project_id: row.get(0)?,
                    queued: row.get::<_, i64>(1)? as u64,
                    running: row.get::<_, i64>(2)? as u64,
                    paused: row.get::<_, i64>(3)? as u64,
                    oldest_queued_at: row.get::<_, Option<i64>>(4)?.map(|value| value as u64),
                })
            },
        )?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Live worker leases per project (TA §27.3), ordered by project id.
    pub fn live_worker_leases_by_project(&self) -> Result<Vec<(String, u64)>, LedgerError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(
            "SELECT project_id, COUNT(*) FROM worker_leases
             WHERE assignment_status IN (?1, ?2)
             GROUP BY project_id ORDER BY project_id",
        )?;
        let rows = statement.query_map(
            params![
                WorkerAssignmentStatus::Assigned.as_str(),
                WorkerAssignmentStatus::Active.as_str()
            ],
            |row| Ok((row.get(0)?, row.get::<_, i64>(1)? as u64)),
        )?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Whether a task still has a live worker lease.
    ///
    /// A runtime tick uses this so an already-admitted attempt is never
    /// selected again (TA §7.1).
    pub fn task_has_live_worker_lease(&self, task_id: &str) -> Result<bool, LedgerError> {
        let connection = self.lock_connection();
        let count: i64 = connection.query_row(
            "SELECT COUNT(*) FROM worker_leases
             WHERE task_id = ?1 AND assignment_status IN (?2, ?3)",
            params![
                task_id,
                WorkerAssignmentStatus::Assigned.as_str(),
                WorkerAssignmentStatus::Active.as_str()
            ],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }
}

/// Per-project queued/running/paused counts (TA §7.2 accounting).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTaskCounts {
    /// Project.
    pub project_id: String,
    /// Tasks in `QUEUED`.
    pub queued: u64,
    /// Tasks in `RUNNING`.
    pub running: u64,
    /// Tasks in `PAUSED`.
    pub paused: u64,
    /// Creation time of the oldest queued task, epoch seconds.
    pub oldest_queued_at: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_actor_outside_the_canonical_set_is_rejected_on_read() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        {
            let connection = ledger.connection.lock().expect("ledger mutex");
            connection
                .execute(
                    "INSERT INTO task_transitions
                        (task_id, from_state, to_state, reason, actor, event_sequence, recorded_at)
                     VALUES ('t', 'QUEUED', 'PLANNING', 'bogus', 'SomeModel', 99, 0)",
                    [],
                )
                .expect("insert");
        }
        let error = ledger.task_transitions("t").expect_err("unknown actor");
        assert!(
            matches!(error, LedgerError::UnknownTransitionActor(ref token) if token == "SomeModel"),
            "{error:?}"
        );
    }

    #[test]
    fn a_corrupt_task_state_is_rejected_rather_than_treated_as_queued() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        {
            let connection = ledger.connection.lock().expect("ledger mutex");
            connection
                .execute(
                    "UPDATE tasks SET state = 'NOT_A_STATE' WHERE task_id = 't'",
                    [],
                )
                .expect("corrupt the row");
        }
        let error = ledger.task("t").expect_err("an unknown state is an error");
        assert!(error.to_string().contains("NOT_A_STATE"), "{error}");
        // Recovery must not see the corrupt task as non-terminal work it can
        // re-run; it must fail instead.
        let error = ledger
            .non_terminal_tasks()
            .expect_err("an unknown state is an error");
        assert!(error.to_string().contains("NOT_A_STATE"), "{error}");
    }

    #[test]
    fn a_checkpoint_cannot_be_filed_under_a_project_that_does_not_own_the_task() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        let record = serde_json::json!({ "id": "cp-1", "projectId": "p", "taskId": "t" });
        let error = ledger
            .persist_checkpoint("other", &record, "t", "misfiled")
            .expect_err("a foreign project is refused");
        assert!(
            matches!(
                error,
                LedgerError::CheckpointProjectMismatch {
                    ref task_id,
                    ref project_id,
                    ref task_project_id
                } if task_id == "t" && project_id == "other" && task_project_id == "p"
            ),
            "{error:?}"
        );
        assert!(
            ledger.checkpoints_for_task("t").expect("rows").is_empty(),
            "nothing is written for a refused checkpoint"
        );
    }

    #[test]
    fn a_malformed_event_payload_is_rejected_on_read() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        {
            let connection = ledger.connection.lock().expect("ledger mutex");
            connection
                .execute(
                    "INSERT INTO events
                        (project_id, sequence, event_type, task_id, payload, recorded_at)
                     VALUES ('p', 1, 'corrupt', NULL, 'not json', 0)",
                    [],
                )
                .expect("insert");
        }
        let error = ledger
            .events_after("p", 0)
            .expect_err("a corrupt payload is not an empty one");
        assert!(matches!(error, LedgerError::Sqlite(_)), "{error:?}");
    }

    #[test]
    fn stale_checkpoint_marking_updates_the_row_the_record_and_the_event_stream() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        for (id, revision) in [("cp-1", "r-1"), ("cp-2", "r-2")] {
            ledger
                .persist_checkpoint(
                    "p",
                    &serde_json::json!({
                        "id": id,
                        "validity": "VALID",
                        "revisionReference": revision,
                    }),
                    "t",
                    "checkpoint",
                )
                .expect("checkpoint");
        }
        assert_eq!(
            ledger
                .stale_checkpoints_except("p", "r-2")
                .expect("stale marking"),
            1
        );
        let rows = ledger.checkpoints_for_task("t").expect("rows");
        let stale = rows
            .iter()
            .find(|row| row.checkpoint_id == "cp-1")
            .expect("cp-1");
        assert_eq!(stale.validity, "STALE");
        assert_eq!(
            stale.body["validity"], "STALE",
            "the canonical record agrees with the row"
        );
        let current = rows
            .iter()
            .find(|row| row.checkpoint_id == "cp-2")
            .expect("cp-2");
        assert_eq!(current.validity, "VALID");
        let stale_events: Vec<_> = ledger
            .events_after("p", 0)
            .expect("events")
            .into_iter()
            .filter(|event| event.event_type == "checkpoint.stale")
            .collect();
        assert_eq!(stale_events.len(), 1);
        assert_eq!(stale_events[0].payload["checkpointId"], "cp-1");
    }

    #[test]
    fn build_gate_records_persist_across_reopen_and_invalidate_on_dependency_change() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let db_path = std::env::temp_dir().join(format!(
            "nirman-build-gate-ledger-{}-{unique}.db",
            std::process::id()
        ));
        let gate = BuildGateRecord {
            gate_id: "gate-compile-1".to_owned(),
            stage: GateStage::Compile,
            platform: "windows".to_owned(),
            environment_id: "host-windows-x86_64".to_owned(),
            revision: "task-revision-1".to_owned(),
            command_or_operation_ref: "gradlew compileDebugKotlin".to_owned(),
            evidence_ids: vec![EvidenceId::new("evidence-t-1")],
            result: ValidationOutcome::Verified,
            recorded_at: 1_700_000_000_000,
        };

        {
            let ledger = Ledger::open(&db_path).expect("open ledger");
            ledger
                .create_task("proj-1", "task-1", "build")
                .expect("task");
            ledger
                .record_build_gate("proj-1", "task-1", &gate)
                .expect("record gate");
        }

        let reopened = Ledger::open(&db_path).expect("reopen ledger");
        let loaded = reopened
            .list_build_gates("proj-1", "task-1", Some("task-revision-1"))
            .expect("list gates");
        assert_eq!(loaded, vec![gate.clone()]);

        let invalidated = reopened
            .invalidate_build_gates("proj-1", "task-1", None, "source workspace mutated")
            .expect("invalidate gates");
        assert_eq!(invalidated, 1);
        let after = reopened
            .list_build_gates("proj-1", "task-1", Some("task-revision-1"))
            .expect("list after invalidation");
        assert!(after.is_empty());

        let _ = std::fs::remove_file(&db_path);
    }
}
