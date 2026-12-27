//! `nirman-kernel` — `AgentExecutionKernel` (TA §58): the canonical cycle
//! state machine of TA §71.4 (ADR-230), its coarse BS §52.2 projection, its
//! deterministic `AgentLoopReducer`, the `ProgressEvaluator` that selects the
//! `DECIDE` branch (BS §80.4.6; ADR-261), the `LoopHeartbeat` liveness stamp
//! (BS §29.4; SCHEMAS §1.78), and the `WorkerRuntime` lease/process
//! orchestration state machine of TA §3.5 and §57.11. Later milestones add
//! `SwarmPlanner`, `DelegationProtocol`, `CapabilityBroker`, `GoalInterpreter`,
//! and `TaskGraphCompiler`.
//!
//! The reducer holds no authority: it proposes cycle transitions and commits
//! nothing. `LifecycleAuthority` (the `SessionReducer` of TA §45.1) remains
//! the only committer.

pub mod cycle;
pub mod heartbeat;
pub mod progress;
pub mod recovery;
pub mod reducer;
pub mod terminal;
pub mod trace;
pub mod worker_runtime;

pub use cycle::{
    Authorization, AuthorizeDecision, CoarseCycleState, CycleBranch, CycleOutcome, CycleSignal,
    CycleStage, CycleState, CycleTransition, MutationProposal, ReducerError, RejectedTransition,
};
pub use heartbeat::LoopHeartbeat;
pub use progress::{
    BLOCKED_TERMINATION, CycleDecision, CycleDecisionInputs, CycleDecisionRequest,
    CycleDecisionTrace, DECISION_PROCEDURE_ID, DECISION_PROCEDURE_VERSION, InputsUsed, PlanImpact,
    PressureResponse, ProgressEvaluator, RECOVERED_AWAITING_NEXT_CYCLE, ReflectionOutcome,
    TrajectoryProposal, TrajectoryVerdict, USER_DECISION_PENDING, USER_REQUIRED_TERMINATION,
};
pub use recovery::{
    AndroidRuntimeSubLadder, AutomaticContinuation, BacktrackingProposal, BranchProposal,
    ContinuationDecision, EscalationDecision, FailureFamily, FailureFingerprint, FingerprintClass,
    FingerprintDigest, GoalTerminalCondition, LevelApplicability, LevelDisposition, LevelSkip,
    LevelSkipReason, OscillationFinding, ProgressMeasurement, RecoveryAttemptProposal,
    RecoveryEvaluation, RecoveryFacts, RecoveryLadder, RecoveryLadderError, RecoveryLevel,
    RecoveryOutcome, RecoveryStep, RepairOscillationDetector, RepairTransaction,
    RequirementDecision, RuntimeRung, StrategyDimension, StrategyFingerprint, SubLadderError,
    SubLadderOutcome, SubLadderSelection,
};
pub use reducer::AgentLoopReducer;
pub use terminal::{
    InteractivePromptClass, InteractivePromptClassification, LongRunningProcessKind,
    ProcessActivityClass, ProcessObservation, PromptClassifier, PromptDecision, PromptObservation,
    PromptPolicyError, SafePromptDeclaration, TerminalPromptPolicy, classify_process_activity,
};
pub use trace::{
    FailureContext, FailureContextInput, FailureContextPackage, MAX_CHANGED_FILES,
    MAX_EVIDENCE_ENTRIES, MAX_EXCERPT_CHARS, MAX_EXCERPT_LINES, MAX_NEXT_ACTION_CONSTRAINTS,
    MAX_PRIOR_STRATEGIES, MAX_VALIDATION_RESULTS, RuntimeTraceAnalyzer, TraceCapture,
    TraceEvidence, TraceSource,
};
pub use worker_runtime::{
    BULK_HIGH_WATER_BYTES, BULK_LOW_WATER_BYTES, CONTROL_LANE_CAPACITY, FakeSpawn, FakeTransport,
    LanePressure, LanePush, LaneQueues, RequeueReason, WorkerExecutableIdentity, WorkerHandshake,
    WorkerLane, WorkerLaunchIntent, WorkerProcessHandle, WorkerRequeue, WorkerRuntime,
    WorkerRuntimeError, WorkerRuntimeEvent, WorkerSpawn, WorkerTransport,
};

/// The canonical stage order of one agent cycle (TA §71.4, ADR-230).
///
/// These are the thirteen fine-grained stages, in the order the canonical
/// machine draws them. Terminal outcomes are not stages and are absent.
pub const CYCLE_STAGES: &[CycleStage] = &CycleStage::ALL;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_stages_constant_is_the_canonical_machine() {
        assert_eq!(CYCLE_STAGES, CycleStage::ALL);
        assert_eq!(CYCLE_STAGES.first(), Some(&CycleStage::Observe));
        assert_eq!(CYCLE_STAGES.last(), Some(&CycleStage::Speculate));
    }
}
