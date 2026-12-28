//! `nirman-control-plane` — lifecycle, scheduling, and the execution ledger.
//!
//! What this crate provides today:
//!
//! - [`SessionReducer`] (`LifecycleAuthority`, TA §36.2, §45.1): the only
//!   public committer of task-execution (build spec §26.14) and session
//!   lifecycle (build spec §33.2) transitions, over a closed
//!   [`TransitionActor`] set of canonical authority names.
//! - [`RecoveryAuthority`]: proposes post-restart recovery steps; never commits.
//! - [`TaskScheduler`]: task admission, execution start, pause, resume, cancel,
//!   dependency-aware ready sets, and atomic worker claims.
//! - [`CheckpointManager`]: the durable checkpoint rows and rollback records.
//! - [`ConstructionTransactionManager`]: the only committer of construction
//!   transactions, the atomic mutation-reporting units (TA §45.3, §87.1).
//! - [`Ledger`]: the SQLite execution ledger (TA §57.5) holding tasks, session
//!   rows, transitions, events, checkpoints, idempotent command results,
//!   provider records, the derived continuity projection, dependency edges,
//!   claims, worker launch intents, leases, and process records, and the
//!   external-effect event stream.
//! - [`BackgroundContinuityRecord`]: the derived background-continuity
//!   projection (BS §77).
//!
//! The remaining components the technical architecture assigns to this crate
//! (`WorkerRegistry`, `LeaseManager`,
//! `CheckpointManager`, `ToolBroker`, `TerminalSupervisor`, `UpdateController`,
//! `ResourceIntegrityAuthority`, `ConversationContinuationResolver`) are not
//! implemented here yet.

/// The name of this crate, for structured logging.
pub const CRATE: &str = "nirman-control-plane";

pub mod approval_store;
pub mod capacity;
pub mod change_intelligence;
pub mod checkpoint;
pub mod construction;
pub mod continuation;
pub mod continuity;
pub mod conversation;
pub mod coordination;
pub mod fair_schedule;
pub mod ledger;
pub mod recovery;
pub mod runtime;
pub mod scheduler;
pub mod session;
pub mod specialist_gates;
pub mod strategy_history;
pub mod task_graph;
pub mod worker_lease;

pub use nirman_policy::{ApprovalChoice, ApprovalContext, ApprovalRequest};

pub use approval_store::{
    ApprovalGrantRecord, ApprovalRequestInput, ApprovalRequestRecord, ApprovalRequestState,
    ApprovalResolution, ApprovalResolutionOutcome, DecisionOutcome, DecisionScope, choice_outcome,
    choice_scope, choice_token, parse_choice,
};
pub use capacity::{LaunchReservation, LaunchReservationRequest, WorkerLaunchCapacity};
pub use change_intelligence::{
    CHANGE_REPORT_STATUS_COMPLETE, CHANGE_REPORT_STATUS_INCOMPLETE,
    CHANGE_REPORT_STATUS_UNRESOLVED, ChangeIntelligenceRecoveryJob, ChangeIntelligenceStoreError,
    ChangeRecoveryReason, ChangeReportRecordRow, CommittedChangeUnitRow, default_record_id,
    ledger_timestamp, schedule_change_recovery,
};
pub use checkpoint::{CheckpointManager, FileCheckpoint, TaskCheckpoint};
pub use construction::{ConstructionTransaction, ConstructionTransactionManager};
pub use continuation::{
    ContinuationAttempt, ContinuationBasis, ContinuationDefect, ContinuationError,
    ContinuationGate, ContinuationRequest, ContinuationSource, ContinuationSubject,
    ContinuationTrigger, ContinuationTriggerRecord, ContinuationTriggerStatus, ProjectCheckPolicy,
    PromotionScope, ScheduledContinuationAction, continuation_trigger_id, scheduled_actions,
    scheduled_checks, validate_continuation_request,
};
pub use continuity::{
    AggregateContinuityState, BackgroundContinuityRecord, ContinuityDimensions,
    DeviceAvailabilityState, HostState, LeaseState, ProviderAvailabilityState, ReconciliationState,
    ResumeEligibility, UiConnectionState,
};
pub use conversation::{
    ConversationCoherence, ConversationCommitRecord, ConversationContinuationCommit,
    ConversationContinuationRecord, ConversationInstructionRecord, ConversationMessageRecord,
    ConversationOutcome, ConversationProposalKind, ConversationProposalRecord,
    ConversationRebaseEntry, ConversationRecord, ConversationRevisionState, ConversationSnapshot,
    ConversationTaskLinkRecord, TaskInstructionInput, proposal_status_is_settled,
};
pub use coordination::{DependencyEdge, TaskClaim};
pub use fair_schedule::{
    FairShareConfig, FairShareScheduler, ProjectSchedulingState, ProjectShareState,
};
pub use ledger::{
    CheckpointRecord, EffectEventRecord, EventRecord, KnownGoodEvidence, Ledger, LedgerError,
    ProjectTaskCounts, SessionRecord, SkillEvent, TaskRecord, TerminalOutputRecord,
    TerminalSessionRecord, derive_launch_handshake_digest,
};
pub use recovery::{RecoveryAuthority, RecoveryProposal};
pub use runtime::{
    RuntimeCapacityPolicy, RuntimeLoop, RuntimeRestartOutcome, RuntimeTickDecision,
    RuntimeTickInput,
};
pub use scheduler::TaskScheduler;
pub use session::{
    SessionReducer, SessionTransitionProposal, TaskTransition, TransitionActor, TransitionFence,
    TransitionProposal,
};
pub use specialist_gates::{
    SpecialistGate, SpecialistGateDefect, SpecialistGateError, SpecialistHandoff,
    SpecialistHandoffRecord, SpecialistReconciliation, SpecialistReconciliationRequest,
    validate_specialist_handoff,
};
pub use strategy_history::{
    ContinuationDecision, RecoveryAttempt, RecoveryOutcome, StrategyHistory,
};
pub use task_graph::{
    DependencyFailurePolicy, JoinPolicy, StaleOutcomePolicy, TaskGraphStore, TaskNode,
    TaskNodeKind, TaskNodeStatus, TaskPhase,
};
pub use worker_lease::{
    WorkerAssignmentStatus, WorkerLaunchIntentRecord, WorkerLease, WorkerLeaseReclaim,
    WorkerProcessRecord, WorkerRunRecord, WorkerState,
};
