//! `ProgressEvaluator`: the `DECIDE` branch selection of the canonical cycle
//! (BS §80.4.6; TA §58.1, §71.4; ADR-261).
//!
//! The evaluator selects exactly one branch from the closed set
//! `{continue, repair, replan, delegate, branch, terminate}` by the ordered,
//! first-match-wins criteria table of build spec §80.4.6, and records a
//! `CycleDecisionTrace` (SCHEMAS §1.87) for every selection. It is a pure
//! function of its durable inputs: equal inputs select equal branches.
//!
//! It holds no authority. The trace records a selection; it commits no
//! lifecycle state, and `LifecycleAuthority` (the `SessionReducer` of
//! TA §45.1) remains the only committer.

use crate::cycle::{CycleBranch, CycleOutcome};
use crate::recovery::GoalTerminalCondition;

/// `ReflectionRecord.outcome` (SCHEMAS §1.28), criteria input 1 of BS §80.4.6.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReflectionOutcome {
    /// `SUCCESS`.
    Success,
    /// `PARTIAL`.
    Partial,
    /// `FAILURE`.
    Failure,
    /// `UNKNOWN`.
    Unknown,
}

impl ReflectionOutcome {
    /// The canonical token of SCHEMAS §1.28.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "SUCCESS",
            Self::Partial => "PARTIAL",
            Self::Failure => "FAILURE",
            Self::Unknown => "UNKNOWN",
        }
    }
}

/// `ReflectionRecord.planImpact` (SCHEMAS §1.28), criteria input 2 of
/// BS §80.4.6.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlanImpact {
    /// `none`.
    None,
    /// `revise_step`.
    ReviseStep,
    /// `replan`.
    Replan,
    /// `change_strategy`.
    ChangeStrategy,
    /// `escalate`.
    Escalate,
}

impl PlanImpact {
    /// The canonical token of SCHEMAS §1.28.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::ReviseStep => "revise_step",
            Self::Replan => "replan",
            Self::ChangeStrategy => "change_strategy",
            Self::Escalate => "escalate",
        }
    }
}

/// `TrajectoryAssessment.verdict` (SCHEMAS §2.124), criteria input 7 of
/// BS §80.4.6.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrajectoryVerdict {
    /// `TRAJECTORY_ALIGNED`.
    Aligned,
    /// `TRAJECTORY_DRIFTED`.
    Drifted,
}

impl TrajectoryVerdict {
    /// The canonical token of SCHEMAS §2.124.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Aligned => "TRAJECTORY_ALIGNED",
            Self::Drifted => "TRAJECTORY_DRIFTED",
        }
    }
}

/// `TrajectoryAssessment.proposal` (SCHEMAS §2.124), criteria input 7 of
/// BS §80.4.6.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrajectoryProposal {
    /// `CONTINUE`.
    Continue,
    /// `REPLAN`.
    Replan,
    /// `BRANCH_ALTERNATIVE`.
    BranchAlternative,
}

impl TrajectoryProposal {
    /// The canonical token of SCHEMAS §2.124.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Continue => "CONTINUE",
            Self::Replan => "REPLAN",
            Self::BranchAlternative => "BRANCH_ALTERNATIVE",
        }
    }
}

/// `ResourceIntegrityRecord.pressureResponse` (BS §72), criteria input 9 of
/// BS §80.4.6.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PressureResponse {
    /// `NONE`.
    None,
    /// `QUEUED`.
    Queued,
    /// `CONCURRENCY_REDUCED`.
    ConcurrencyReduced,
    /// `RESCHEDULED`.
    Rescheduled,
    /// `CHECKPOINTED`.
    Checkpointed,
    /// `SERIALIZED`.
    Serialized,
    /// `RECLAIMED`.
    Reclaimed,
    /// `RECOVERED`.
    Recovered,
    /// `BLOCKED_NO_SAFE_PATH`.
    BlockedNoSafePath,
}

impl PressureResponse {
    /// The canonical token of BS §72.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::Queued => "QUEUED",
            Self::ConcurrencyReduced => "CONCURRENCY_REDUCED",
            Self::Rescheduled => "RESCHEDULED",
            Self::Checkpointed => "CHECKPOINTED",
            Self::Serialized => "SERIALIZED",
            Self::Reclaimed => "RECLAIMED",
            Self::Recovered => "RECOVERED",
            Self::BlockedNoSafePath => "BLOCKED_NO_SAFE_PATH",
        }
    }
}

/// The durable inputs the BS §80.4.6 criteria table reads.
///
/// The eleven mandatory inputs of BS §80.4.6 are modelled here as the literal
/// facts the twenty rows test. [`Self::inputs_used`] projects them onto the
/// `CycleDecisionTrace.inputsUsed` field set (SCHEMAS §1.87).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CycleDecisionInputs {
    /// Input 1, `ReflectionRecord.outcome`.
    pub reflection_outcome: ReflectionOutcome,
    /// Input 2, `ReflectionRecord.planImpact`.
    pub reflection_plan_impact: PlanImpact,
    /// Input 3: the `EvidenceFrontier` slice for the active requirement has no
    /// `UNRESOLVED`, `CONTRADICTED`, or `REQUIRED_VALIDATION` item.
    pub evidence_frontier_clear: bool,
    /// Input 3, `inputsUsed.evidenceFrontierHash`: the identity of that slice.
    pub evidence_frontier_hash: String,
    /// Input 4: the `RecoveryAttempt` count for the current failure
    /// fingerprint.
    pub recovery_attempt_count: u32,
    /// Input 4: the configured `recoveryAttemptPolicy` bound for that
    /// fingerprint.
    pub recovery_attempt_policy: u32,
    /// Input 4: the applicable TA §28.1 recovery level, 0 through 9.
    pub recovery_level_applicable: u8,
    /// Input 5: a pending directive requires `halt_surface` or task
    /// cancellation (BS §61).
    pub halt_or_cancel_requested: bool,
    /// Input 5: the pending directive ids.
    pub pending_directive_ids: Vec<String>,
    /// Input 6: the open hypothesis ids.
    pub open_hypothesis_ids: Vec<String>,
    /// Input 6: the untested discriminating test references.
    pub untested_discriminating_test_refs: Vec<String>,
    /// Input 6: a discriminating test is available for the current uncertainty.
    pub discriminating_test_available: bool,
    /// Input 6: an open hypothesis has an untested discriminating test that is
    /// cheaper than the current strategy.
    pub cheaper_untested_test_available: bool,
    /// Input 7, `TrajectoryAssessment.verdict` for the current boundary.
    pub trajectory_verdict: Option<TrajectoryVerdict>,
    /// Input 7, `TrajectoryAssessment.proposal` for the current boundary.
    pub trajectory_proposal: Option<TrajectoryProposal>,
    /// Input 7, `inputsUsed.trajectoryAssessmentRef`.
    pub trajectory_assessment_ref: Option<String>,
    /// Input 7, `inputsUsed.trajectoryTriggerKind`.
    pub trajectory_trigger_kind: Option<String>,
    /// Input 8: the current assignment is marked `INVALIDATED` or
    /// `REVALIDATION_REQUIRED`.
    pub premise_invalidation_requires_replan: bool,
    /// Input 8, `inputsUsed.premiseInvalidationRef`.
    pub premise_invalidation_ref: Option<String>,
    /// Input 9, `ResourceIntegrityRecord.pressureResponse`.
    pub resource_pressure_response: PressureResponse,
    /// Input 9, `ResourceIntegrityRecord.observedPressure`: the recorded
    /// pressure cause that anchors row 2 to BS §27.10 condition 3 "hard
    /// safety or policy limit" or condition 4 "unresponsive or dangerous
    /// process must be stopped". Only
    /// [`GoalTerminalCondition::HardSafetyOrPolicyLimit`] (condition 3) and
    /// [`GoalTerminalCondition::UnresponsiveOrDangerousProcess`] (condition 4)
    /// are row-2 anchors; any other value or `None` records condition 3.
    pub observed_pressure_cause: Option<GoalTerminalCondition>,
    /// Input 10: the unresolved `DecisionNode` for the current cycle, if any.
    pub decision_node_ref: Option<String>,
    /// Input 11: a `DeliberationRecord` (SCHEMAS §1.33) carries a
    /// `selectedStrategy` that resolves the escalation.
    pub deliberation_resolves_escalation: bool,
    /// Whether the cycle already passed through a prior repair or replan
    /// (rows 8 and 9).
    pub passed_through_prior_repair_or_replan: bool,
    /// No independent work remains (BS §27.10 condition 5).
    pub independent_work_remains: bool,
    /// Every remaining requirement carries `BLOCKED` or `USER_REQUIRED`
    /// (BS §27.10 condition 5).
    pub every_remaining_requirement_blocked_or_user_required: bool,
}

impl CycleDecisionInputs {
    /// BS §27.10 condition 5: no independent work remains and every remaining
    /// requirement carries `BLOCKED` or `USER_REQUIRED`.
    pub fn condition_5(&self) -> bool {
        !self.independent_work_remains && self.every_remaining_requirement_blocked_or_user_required
    }

    /// The `CycleDecisionTrace.inputsUsed` projection of these inputs
    /// (SCHEMAS §1.87).
    pub fn inputs_used(&self) -> InputsUsed {
        InputsUsed {
            reflection_outcome: self.reflection_outcome,
            reflection_plan_impact: self.reflection_plan_impact,
            evidence_frontier_hash: self.evidence_frontier_hash.clone(),
            recovery_attempt_count: self.recovery_attempt_count,
            recovery_level_applicable: self.recovery_level_applicable,
            pending_directive_ids: self.pending_directive_ids.clone(),
            open_hypothesis_ids: self.open_hypothesis_ids.clone(),
            untested_discriminating_test_refs: self.untested_discriminating_test_refs.clone(),
            trajectory_assessment_ref: self.trajectory_assessment_ref.clone(),
            trajectory_trigger_kind: self.trajectory_trigger_kind.clone(),
            premise_invalidation_ref: self.premise_invalidation_ref.clone(),
            resource_pressure_response: self.resource_pressure_response.as_str().to_owned(),
            decision_node_ref: self.decision_node_ref.clone(),
            cancel_requested: self.halt_or_cancel_requested,
        }
    }
}

/// `CycleDecisionTrace.inputsUsed` (SCHEMAS §1.87): the durable inputs the
/// selection was made from, with the schema's canonical field names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputsUsed {
    /// `reflectionOutcome`.
    pub reflection_outcome: ReflectionOutcome,
    /// `reflectionPlanImpact`.
    pub reflection_plan_impact: PlanImpact,
    /// `evidenceFrontierHash`.
    pub evidence_frontier_hash: String,
    /// `recoveryAttemptCount`.
    pub recovery_attempt_count: u32,
    /// `recoveryLevelApplicable`.
    pub recovery_level_applicable: u8,
    /// `pendingDirectiveIds`.
    pub pending_directive_ids: Vec<String>,
    /// `openHypothesisIds`.
    pub open_hypothesis_ids: Vec<String>,
    /// `untestedDiscriminatingTestRefs`.
    pub untested_discriminating_test_refs: Vec<String>,
    /// `trajectoryAssessmentRef`.
    pub trajectory_assessment_ref: Option<String>,
    /// `trajectoryTriggerKind`.
    pub trajectory_trigger_kind: Option<String>,
    /// `premiseInvalidationRef`.
    pub premise_invalidation_ref: Option<String>,
    /// `resourcePressureResponse`.
    pub resource_pressure_response: String,
    /// `decisionNodeRef`.
    pub decision_node_ref: Option<String>,
    /// `cancelRequested`.
    pub cancel_requested: bool,
}

/// `CycleDecisionTrace.cycleTerminationReason` for the unresolved-`DecisionNode`
/// row (SCHEMAS §1.87).
pub const USER_DECISION_PENDING: &str = "USER_DECISION_PENDING";

/// `CycleDecisionTrace.cycleTerminationReason` for the recovered row
/// (SCHEMAS §1.87).
pub const RECOVERED_AWAITING_NEXT_CYCLE: &str = "RECOVERED_AWAITING_NEXT_CYCLE";

/// `CycleDecisionTrace.cycleTerminationReason` for the level-8 row.
///
/// GAP: SCHEMAS §1.87 names a reason only for the unresolved-`DecisionNode`
/// and recovered rows. This reuses the requirement-level decision token
/// BS §27.10 records at TA §28.1 level 8.
pub const USER_REQUIRED_TERMINATION: &str = "USER_REQUIRED";

/// `CycleDecisionTrace.cycleTerminationReason` for the level-9 row.
///
/// GAP: SCHEMAS §1.87 names a reason only for the unresolved-`DecisionNode`
/// and recovered rows. This reuses the requirement-level decision token
/// BS §27.10 records at TA §28.1 level 9.
pub const BLOCKED_TERMINATION: &str = "BLOCKED";

/// `CycleDecisionTrace.decisionProcedureId`.
///
/// GAP: no canonical procedure identity is registered; the owning section is
/// used.
pub const DECISION_PROCEDURE_ID: &str = "BS.80.4.6";

/// `CycleDecisionTrace.decisionProcedureVersion`.
///
/// GAP: no canonical procedure version is registered.
pub const DECISION_PROCEDURE_VERSION: &str = "1";

/// One request to evaluate `DECIDE`: the trace identity plus the durable
/// inputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CycleDecisionRequest {
    /// `CycleDecisionTrace.traceId`.
    pub trace_id: String,
    /// `CycleDecisionTrace.cycleId`.
    pub cycle_id: String,
    /// `CycleDecisionTrace.taskId`.
    pub task_id: String,
    /// `CycleDecisionTrace.sessionId`.
    pub session_id: String,
    /// `CycleDecisionTrace.decidedAtEventId`.
    pub decided_at_event_id: u64,
    /// `CycleDecisionTrace.recordedAt`.
    pub recorded_at: String,
    /// The durable inputs the criteria table reads.
    pub inputs: CycleDecisionInputs,
}

/// The selected branch and the trace that records the selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CycleDecision {
    /// The selected branch.
    pub branch: CycleBranch,
    /// The `CycleDecisionTrace` (SCHEMAS §1.87) of the selection.
    pub trace: CycleDecisionTrace,
}

impl CycleDecision {
    /// The terminal cycle outcome, when the selected branch terminates.
    pub fn outcome(&self) -> Option<CycleOutcome> {
        self.trace.terminal_outcome
    }
}

/// `CycleDecisionTrace` (SCHEMAS §1.87): the record of one `DECIDE` selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CycleDecisionTrace {
    /// `traceId`.
    pub trace_id: String,
    /// `cycleId`.
    pub cycle_id: String,
    /// `taskId`.
    pub task_id: String,
    /// `sessionId`.
    pub session_id: String,
    /// `decidedAtEventId`.
    pub decided_at_event_id: u64,
    /// `inputsUsed`.
    pub inputs_used: InputsUsed,
    /// `orderedCriteriaEvaluated`: the criterion numbers tested, in order,
    /// before the match.
    pub ordered_criteria_evaluated: Vec<u8>,
    /// `firstMatchingCriterion`: the row that matched.
    pub first_matching_criterion: u8,
    /// `selectedBranch`; [`CycleBranch::as_str`] gives the schema token.
    pub selected_branch: CycleBranch,
    /// `terminalOutcome`: populated only when the branch is `terminate`.
    pub terminal_outcome: Option<CycleOutcome>,
    /// `terminatesGoal`.
    pub terminates_goal: bool,
    /// `goalLevelTerminalConditionRef`: a BS §27.10 condition number 1–5,
    /// required when [`Self::terminates_goal`] is true.
    pub goal_level_terminal_condition_ref: Option<u8>,
    /// `cycleTerminationReason`, required when [`Self::terminates_goal`] is
    /// false.
    pub cycle_termination_reason: Option<String>,
    /// `decisionProcedureId`.
    pub decision_procedure_id: String,
    /// `decisionProcedureVersion`.
    pub decision_procedure_version: String,
    /// `recordedAt`.
    pub recorded_at: String,
}

impl CycleDecisionTrace {
    /// Whether the terminal obligations of BS §80.4.6 and SCHEMAS §1.87 hold:
    /// a terminal selection names exactly one of a BS §27.10 goal-level
    /// condition (when the goal ends) or a cycle-scoped reason (when only the
    /// cycle ends), and a non-terminal selection names neither.
    pub fn terminal_anchoring_is_valid(&self) -> bool {
        let branch_outcome = match self.selected_branch {
            CycleBranch::Terminate(outcome) => Some(outcome),
            _ => None,
        };
        if branch_outcome.is_none() {
            return self.terminal_outcome.is_none()
                && !self.terminates_goal
                && self.goal_level_terminal_condition_ref.is_none()
                && self.cycle_termination_reason.is_none();
        }
        let exactly_one_anchor = self.goal_level_terminal_condition_ref.is_some()
            != self.cycle_termination_reason.is_some();
        exactly_one_anchor
            && self.terminal_outcome == branch_outcome
            && self.terminates_goal == self.goal_level_terminal_condition_ref.is_some()
            && self
                .goal_level_terminal_condition_ref
                .is_none_or(|condition| (1..=5).contains(&condition))
    }
}

/// One row's selection before it is stamped into a trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Selection {
    criterion: u8,
    branch: CycleBranch,
    terminal_outcome: Option<CycleOutcome>,
    terminates_goal: bool,
    goal_level_terminal_condition_ref: Option<u8>,
    cycle_termination_reason: Option<&'static str>,
}

impl Selection {
    fn non_terminal(criterion: u8, branch: CycleBranch) -> Self {
        Self {
            criterion,
            branch,
            terminal_outcome: None,
            terminates_goal: false,
            goal_level_terminal_condition_ref: None,
            cycle_termination_reason: None,
        }
    }

    fn terminal(
        criterion: u8,
        outcome: CycleOutcome,
        terminates_goal: bool,
        goal_level_terminal_condition_ref: Option<u8>,
        cycle_termination_reason: Option<&'static str>,
    ) -> Self {
        debug_assert!(
            goal_level_terminal_condition_ref.is_some() != cycle_termination_reason.is_some(),
            "a terminal row names exactly one anchor"
        );
        debug_assert_eq!(
            terminates_goal,
            goal_level_terminal_condition_ref.is_some(),
            "terminatesGoal follows the goal-level anchor"
        );
        Self {
            criterion,
            branch: CycleBranch::Terminate(outcome),
            terminal_outcome: Some(outcome),
            terminates_goal,
            goal_level_terminal_condition_ref,
            cycle_termination_reason,
        }
    }
}

/// The `EVALUATE_PROGRESS` stage's branch selector (TA §58.1, §58.2).
///
/// It implements the criteria table of BS §80.4.6 exactly: rows are evaluated
/// top to bottom and the first row whose condition holds selects the branch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProgressEvaluator;

impl ProgressEvaluator {
    /// A stateless evaluator.
    pub const fn new() -> Self {
        Self
    }

    /// Select the `DECIDE` branch and record its `CycleDecisionTrace`.
    pub fn decide(&self, request: &CycleDecisionRequest) -> CycleDecision {
        let selection = select(&request.inputs);
        let trace = CycleDecisionTrace {
            trace_id: request.trace_id.clone(),
            cycle_id: request.cycle_id.clone(),
            task_id: request.task_id.clone(),
            session_id: request.session_id.clone(),
            decided_at_event_id: request.decided_at_event_id,
            inputs_used: request.inputs.inputs_used(),
            ordered_criteria_evaluated: (1..selection.criterion).collect(),
            first_matching_criterion: selection.criterion,
            selected_branch: selection.branch,
            terminal_outcome: selection.terminal_outcome,
            terminates_goal: selection.terminates_goal,
            goal_level_terminal_condition_ref: selection.goal_level_terminal_condition_ref,
            cycle_termination_reason: selection.cycle_termination_reason.map(str::to_owned),
            decision_procedure_id: DECISION_PROCEDURE_ID.to_owned(),
            decision_procedure_version: DECISION_PROCEDURE_VERSION.to_owned(),
            recorded_at: request.recorded_at.clone(),
        };
        CycleDecision {
            branch: selection.branch,
            trace,
        }
    }
}

/// The ordered, first-match-wins table of BS §80.4.6.
///
/// Each `if` is one numbered row, in normative order. The row number is the
/// only thing that decides `orderedCriteriaEvaluated`:
/// [`ProgressEvaluator::decide`] records `1..row` because evaluation is
/// strictly sequential and short-circuits at the match.
fn select(input: &CycleDecisionInputs) -> Selection {
    let condition_5 = input.condition_5();

    // 1. A pending directive requires halt_surface or task cancellation.
    if input.halt_or_cancel_requested {
        // BS §27.10 condition 2: the user or policy cancels the goal. The
        // cycle's disposition is BLOCKED with cancelRequested recorded; the
        // Cancelled classification and the cancellation itself belong to
        // LifecycleAuthority (note on row 1).
        return Selection::terminal(1, CycleOutcome::Blocked, true, Some(2), None);
    }
    // 2. ResourceIntegrityRecord.pressureResponse == BLOCKED_NO_SAFE_PATH.
    //    Anchored to BS §27.10 condition 3 or 4 per the specific pressure
    //    cause recorded in observedPressure.
    if input.resource_pressure_response == PressureResponse::BlockedNoSafePath {
        let condition = match input.observed_pressure_cause {
            Some(GoalTerminalCondition::UnresponsiveOrDangerousProcess) => 4,
            _ => 3,
        };
        return Selection::terminal(2, CycleOutcome::SafelyFailed, true, Some(condition), None);
    }
    // 3. An unresolved DecisionNode exists for the current cycle.
    if input.decision_node_ref.is_some() {
        return Selection::terminal(
            3,
            CycleOutcome::Waiting,
            false,
            None,
            Some(USER_DECISION_PENDING),
        );
    }
    // 4. planImpact == escalate and no deliberation resolves the escalation.
    if input.reflection_plan_impact == PlanImpact::Escalate
        && !input.deliberation_resolves_escalation
    {
        // GAP: the goal-level condition for an unresolved escalation is not
        // fixed; ADR-261 says ESCALATED may anchor on condition 3, 4, or 5.
        return Selection::terminal(4, CycleOutcome::Escalated, true, Some(3), None);
    }
    // 5. Premise invalidation marks the assignment INVALIDATED or
    //    REVALIDATION_REQUIRED.
    if input.premise_invalidation_requires_replan {
        return Selection::non_terminal(5, CycleBranch::Replan);
    }
    // 6. TRAJECTORY_DRIFTED with proposal BRANCH_ALTERNATIVE.
    if input.trajectory_verdict == Some(TrajectoryVerdict::Drifted)
        && input.trajectory_proposal == Some(TrajectoryProposal::BranchAlternative)
    {
        return Selection::non_terminal(6, CycleBranch::Branch);
    }
    // 7. TRAJECTORY_DRIFTED with proposal REPLAN.
    if input.trajectory_verdict == Some(TrajectoryVerdict::Drifted)
        && input.trajectory_proposal == Some(TrajectoryProposal::Replan)
    {
        return Selection::non_terminal(7, CycleBranch::Replan);
    }
    // 8. SUCCESS, frontier clear, no prior repair or replan.
    if input.reflection_outcome == ReflectionOutcome::Success
        && input.evidence_frontier_clear
        && !input.passed_through_prior_repair_or_replan
    {
        return Selection::terminal(8, CycleOutcome::Completed, true, Some(1), None);
    }
    // 9. SUCCESS, frontier clear, after a prior repair or replan.
    if input.reflection_outcome == ReflectionOutcome::Success
        && input.evidence_frontier_clear
        && input.passed_through_prior_repair_or_replan
    {
        return Selection::terminal(
            9,
            CycleOutcome::Recovered,
            false,
            None,
            Some(RECOVERED_AWAITING_NEXT_CYCLE),
        );
    }
    // 10. PARTIAL with planImpact none or revise_step.
    if input.reflection_outcome == ReflectionOutcome::Partial
        && matches!(
            input.reflection_plan_impact,
            PlanImpact::None | PlanImpact::ReviseStep
        )
    {
        return Selection::non_terminal(10, CycleBranch::Repair);
    }
    // 11. PARTIAL with planImpact replan or change_strategy.
    if input.reflection_outcome == ReflectionOutcome::Partial
        && matches!(
            input.reflection_plan_impact,
            PlanImpact::Replan | PlanImpact::ChangeStrategy
        )
    {
        return Selection::non_terminal(11, CycleBranch::Replan);
    }
    // 12. UNKNOWN with a discriminating test available.
    if input.reflection_outcome == ReflectionOutcome::Unknown && input.discriminating_test_available
    {
        return Selection::non_terminal(12, CycleBranch::Repair);
    }
    // 13. An open hypothesis has a cheaper untested discriminating test.
    if input.cheaper_untested_test_available {
        return Selection::non_terminal(13, CycleBranch::Repair);
    }
    // 14. FAILURE, attempts below policy, level 0-3.
    if input.reflection_outcome == ReflectionOutcome::Failure
        && input.recovery_attempt_count < input.recovery_attempt_policy
        && input.recovery_level_applicable <= 3
    {
        return Selection::non_terminal(14, CycleBranch::Repair);
    }
    // 15. FAILURE with level 4-7.
    if input.reflection_outcome == ReflectionOutcome::Failure
        && (4..=7).contains(&input.recovery_level_applicable)
    {
        return Selection::non_terminal(15, CycleBranch::Replan);
    }
    // 16. FAILURE, level 8, condition 5 does not hold.
    if input.reflection_outcome == ReflectionOutcome::Failure
        && input.recovery_level_applicable == 8
        && !condition_5
    {
        return Selection::terminal(
            16,
            CycleOutcome::Escalated,
            false,
            None,
            Some(USER_REQUIRED_TERMINATION),
        );
    }
    // 17. FAILURE, level 9, condition 5 does not hold.
    if input.reflection_outcome == ReflectionOutcome::Failure
        && input.recovery_level_applicable == 9
        && !condition_5
    {
        return Selection::terminal(
            17,
            CycleOutcome::SafelyFailed,
            false,
            None,
            Some(BLOCKED_TERMINATION),
        );
    }
    // 18. escalate with applicable level 6.
    if input.reflection_plan_impact == PlanImpact::Escalate && input.recovery_level_applicable == 6
    {
        return Selection::non_terminal(18, CycleBranch::Delegate);
    }
    // 19. BS §27.10 condition 5.
    if condition_5 {
        return Selection::terminal(19, CycleOutcome::Blocked, true, Some(5), None);
    }
    // 20. Otherwise.
    Selection::non_terminal(20, CycleBranch::Continue)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn baseline() -> CycleDecisionInputs {
        CycleDecisionInputs {
            reflection_outcome: ReflectionOutcome::Success,
            reflection_plan_impact: PlanImpact::None,
            evidence_frontier_clear: false,
            evidence_frontier_hash: "frontier-hash".to_owned(),
            recovery_attempt_count: 0,
            recovery_attempt_policy: 3,
            recovery_level_applicable: 0,
            halt_or_cancel_requested: false,
            pending_directive_ids: Vec::new(),
            open_hypothesis_ids: Vec::new(),
            untested_discriminating_test_refs: Vec::new(),
            discriminating_test_available: false,
            cheaper_untested_test_available: false,
            trajectory_verdict: None,
            trajectory_proposal: None,
            trajectory_assessment_ref: None,
            trajectory_trigger_kind: None,
            premise_invalidation_requires_replan: false,
            premise_invalidation_ref: None,
            resource_pressure_response: PressureResponse::None,
            observed_pressure_cause: None,
            decision_node_ref: None,
            deliberation_resolves_escalation: false,
            passed_through_prior_repair_or_replan: false,
            independent_work_remains: true,
            every_remaining_requirement_blocked_or_user_required: false,
        }
    }

    fn request(inputs: CycleDecisionInputs) -> CycleDecisionRequest {
        CycleDecisionRequest {
            trace_id: "trace-1".to_owned(),
            cycle_id: "cycle-1".to_owned(),
            task_id: "task-1".to_owned(),
            session_id: "session-1".to_owned(),
            decided_at_event_id: 7,
            recorded_at: "2026-12-16T00:00:00Z".to_owned(),
            inputs,
        }
    }

    fn decide(inputs: CycleDecisionInputs) -> CycleDecision {
        ProgressEvaluator::new().decide(&request(inputs))
    }

    fn row_fixture(row: u8) -> CycleDecisionInputs {
        let mut input = baseline();
        match row {
            1 => input.halt_or_cancel_requested = true,
            2 => {
                input.resource_pressure_response = PressureResponse::BlockedNoSafePath;
                input.observed_pressure_cause =
                    Some(GoalTerminalCondition::HardSafetyOrPolicyLimit);
            }
            3 => input.decision_node_ref = Some("decision-1".to_owned()),
            4 => input.reflection_plan_impact = PlanImpact::Escalate,
            5 => input.premise_invalidation_requires_replan = true,
            6 => {
                input.trajectory_verdict = Some(TrajectoryVerdict::Drifted);
                input.trajectory_proposal = Some(TrajectoryProposal::BranchAlternative);
            }
            7 => {
                input.trajectory_verdict = Some(TrajectoryVerdict::Drifted);
                input.trajectory_proposal = Some(TrajectoryProposal::Replan);
            }
            8 => input.evidence_frontier_clear = true,
            9 => {
                input.evidence_frontier_clear = true;
                input.passed_through_prior_repair_or_replan = true;
            }
            10 => input.reflection_outcome = ReflectionOutcome::Partial,
            11 => {
                input.reflection_outcome = ReflectionOutcome::Partial;
                input.reflection_plan_impact = PlanImpact::Replan;
            }
            12 => {
                input.reflection_outcome = ReflectionOutcome::Unknown;
                input.discriminating_test_available = true;
            }
            13 => input.cheaper_untested_test_available = true,
            14 => {
                input.reflection_outcome = ReflectionOutcome::Failure;
                input.recovery_level_applicable = 2;
            }
            15 => {
                input.reflection_outcome = ReflectionOutcome::Failure;
                input.recovery_level_applicable = 5;
            }
            16 => {
                input.reflection_outcome = ReflectionOutcome::Failure;
                input.recovery_level_applicable = 8;
            }
            17 => {
                input.reflection_outcome = ReflectionOutcome::Failure;
                input.recovery_level_applicable = 9;
            }
            18 => {
                input.reflection_plan_impact = PlanImpact::Escalate;
                input.deliberation_resolves_escalation = true;
                input.recovery_level_applicable = 6;
            }
            19 => {
                input.independent_work_remains = false;
                input.every_remaining_requirement_blocked_or_user_required = true;
            }
            20 => {}
            other => panic!("no fixture for row {other}"),
        }
        input
    }

    #[test]
    fn every_criterion_selects_its_row_in_order() {
        for row in 1..=20u8 {
            let decision = decide(row_fixture(row));
            assert_eq!(
                decision.trace.first_matching_criterion, row,
                "fixture for row {row} matched another row"
            );
            assert_eq!(
                decision.trace.ordered_criteria_evaluated,
                (1..row).collect::<Vec<u8>>(),
                "row {row} must name the rows tested before it"
            );
            assert!(
                decision.trace.terminal_anchoring_is_valid(),
                "row {row} violates a terminal obligation: {:?}",
                decision.trace
            );
        }
    }

    #[test]
    fn criteria_select_the_documented_branches() {
        use CycleOutcome as O;
        let expected: &[(u8, CycleBranch)] = &[
            (1, CycleBranch::Terminate(O::Blocked)),
            (2, CycleBranch::Terminate(O::SafelyFailed)),
            (3, CycleBranch::Terminate(O::Waiting)),
            (4, CycleBranch::Terminate(O::Escalated)),
            (5, CycleBranch::Replan),
            (6, CycleBranch::Branch),
            (7, CycleBranch::Replan),
            (8, CycleBranch::Terminate(O::Completed)),
            (9, CycleBranch::Terminate(O::Recovered)),
            (10, CycleBranch::Repair),
            (11, CycleBranch::Replan),
            (12, CycleBranch::Repair),
            (13, CycleBranch::Repair),
            (14, CycleBranch::Repair),
            (15, CycleBranch::Replan),
            (16, CycleBranch::Terminate(O::Escalated)),
            (17, CycleBranch::Terminate(O::SafelyFailed)),
            (18, CycleBranch::Delegate),
            (19, CycleBranch::Terminate(O::Blocked)),
            (20, CycleBranch::Continue),
        ];
        assert_eq!(expected.len(), 20);
        for &(row, branch) in expected {
            assert_eq!(decide(row_fixture(row)).branch, branch, "row {row}");
        }
    }

    #[test]
    fn every_branch_and_terminal_outcome_is_reachable() {
        let mut branches = Vec::new();
        let mut outcomes = Vec::new();
        for row in 1..=20u8 {
            let decision = decide(row_fixture(row));
            if !branches.contains(&decision.branch) {
                branches.push(decision.branch);
            }
            if let Some(outcome) = decision.trace.terminal_outcome
                && !outcomes.contains(&outcome)
            {
                outcomes.push(outcome);
            }
        }
        for branch in [
            CycleBranch::Continue,
            CycleBranch::Repair,
            CycleBranch::Replan,
            CycleBranch::Delegate,
            CycleBranch::Branch,
        ] {
            assert!(branches.contains(&branch), "{branch} is unreachable");
        }
        for outcome in CycleOutcome::ALL {
            assert!(outcomes.contains(&outcome), "{outcome} is unreachable");
        }
    }

    #[test]
    fn first_match_wins_and_later_rows_are_not_consulted() {
        // Rows 1, 2, 3, and 19 all hold; row 1 is normative first.
        let mut input = row_fixture(1);
        input.resource_pressure_response = PressureResponse::BlockedNoSafePath;
        input.decision_node_ref = Some("decision-1".to_owned());
        input.independent_work_remains = false;
        input.every_remaining_requirement_blocked_or_user_required = true;
        let trace = decide(input).trace;
        assert_eq!(trace.first_matching_criterion, 1);
        assert!(trace.ordered_criteria_evaluated.is_empty());
        assert_eq!(
            trace.selected_branch,
            CycleBranch::Terminate(CycleOutcome::Blocked)
        );
    }

    #[test]
    fn selection_is_deterministic_for_equal_inputs() {
        for row in 1..=20u8 {
            let input = row_fixture(row);
            assert_eq!(decide(input.clone()), decide(input), "row {row}");
        }
    }

    #[test]
    fn trace_records_the_canonical_fields() {
        let mut input = row_fixture(3);
        input.pending_directive_ids = vec!["directive-1".to_owned()];
        input.open_hypothesis_ids = vec!["hypothesis-1".to_owned()];
        input.untested_discriminating_test_refs = vec!["test-1".to_owned()];
        input.premise_invalidation_ref = Some("invalidation-1".to_owned());
        input.trajectory_assessment_ref = Some("assessment-1".to_owned());
        input.trajectory_trigger_kind = Some("STRATEGY_CHANGE".to_owned());
        let trace = decide(input).trace;

        assert_eq!(trace.trace_id, "trace-1");
        assert_eq!(trace.cycle_id, "cycle-1");
        assert_eq!(trace.task_id, "task-1");
        assert_eq!(trace.session_id, "session-1");
        assert_eq!(trace.decided_at_event_id, 7);
        assert_eq!(trace.recorded_at, "2026-12-16T00:00:00Z");
        assert_eq!(
            trace.inputs_used.reflection_outcome,
            ReflectionOutcome::Success
        );
        assert_eq!(trace.inputs_used.reflection_plan_impact, PlanImpact::None);
        assert_eq!(trace.inputs_used.evidence_frontier_hash, "frontier-hash");
        assert_eq!(
            trace.inputs_used.pending_directive_ids,
            vec!["directive-1".to_owned()]
        );
        assert_eq!(
            trace.inputs_used.open_hypothesis_ids,
            vec!["hypothesis-1".to_owned()]
        );
        assert_eq!(
            trace.inputs_used.untested_discriminating_test_refs,
            vec!["test-1".to_owned()]
        );
        assert_eq!(
            trace.inputs_used.trajectory_assessment_ref.as_deref(),
            Some("assessment-1")
        );
        assert_eq!(
            trace.inputs_used.trajectory_trigger_kind.as_deref(),
            Some("STRATEGY_CHANGE")
        );
        assert_eq!(
            trace.inputs_used.premise_invalidation_ref.as_deref(),
            Some("invalidation-1")
        );
        assert_eq!(trace.inputs_used.resource_pressure_response, "NONE");
        assert_eq!(
            trace.inputs_used.decision_node_ref.as_deref(),
            Some("decision-1")
        );
        assert!(!trace.inputs_used.cancel_requested);

        assert_eq!(trace.selected_branch.as_str(), "terminate");
        assert_eq!(trace.terminal_outcome, Some(CycleOutcome::Waiting));
        assert!(!trace.terminates_goal);
        assert_eq!(trace.goal_level_terminal_condition_ref, None);
        assert_eq!(
            trace.cycle_termination_reason.as_deref(),
            Some(USER_DECISION_PENDING)
        );
        assert_eq!(trace.decision_procedure_id, DECISION_PROCEDURE_ID);
        assert_eq!(trace.decision_procedure_version, DECISION_PROCEDURE_VERSION);
        assert_eq!(trace.first_matching_criterion, 3);
        assert_eq!(trace.ordered_criteria_evaluated, vec![1, 2]);
    }

    #[test]
    fn row_two_anchor_distinguishes_condition_three_from_condition_four() {
        let mut hard_limit = row_fixture(2);
        hard_limit.observed_pressure_cause = Some(GoalTerminalCondition::HardSafetyOrPolicyLimit);
        let hard_decision = decide(hard_limit);
        assert_eq!(hard_decision.trace.first_matching_criterion, 2);
        assert_eq!(
            hard_decision.trace.selected_branch,
            CycleBranch::Terminate(CycleOutcome::SafelyFailed)
        );
        assert_eq!(
            hard_decision.trace.goal_level_terminal_condition_ref,
            Some(3)
        );

        let mut dangerous_process = row_fixture(2);
        dangerous_process.observed_pressure_cause =
            Some(GoalTerminalCondition::UnresponsiveOrDangerousProcess);
        let dangerous_decision = decide(dangerous_process);
        assert_eq!(dangerous_decision.trace.first_matching_criterion, 2);
        assert_eq!(
            dangerous_decision.trace.selected_branch,
            CycleBranch::Terminate(CycleOutcome::SafelyFailed)
        );
        assert_eq!(
            dangerous_decision.trace.goal_level_terminal_condition_ref,
            Some(4)
        );
        assert_ne!(
            hard_decision.trace.goal_level_terminal_condition_ref,
            dangerous_decision.trace.goal_level_terminal_condition_ref
        );
    }

    #[test]
    fn goal_level_anchors_are_the_bs_27_10_conditions() {
        let anchored: Vec<(u8, u8)> = (1..=20u8)
            .filter_map(|row| {
                let trace = decide(row_fixture(row)).trace;
                trace
                    .goal_level_terminal_condition_ref
                    .map(|condition| (row, condition))
            })
            .collect();
        assert_eq!(anchored, vec![(1, 2), (2, 3), (4, 3), (8, 1), (19, 5)]);
        // Row 2 anchors condition 4 when observedPressure names the
        // unresponsive-or-dangerous-process cause.
        let mut dangerous = row_fixture(2);
        dangerous.observed_pressure_cause =
            Some(GoalTerminalCondition::UnresponsiveOrDangerousProcess);
        assert_eq!(
            decide(dangerous).trace.goal_level_terminal_condition_ref,
            Some(4)
        );
    }

    #[test]
    fn cycle_scoped_reasons_are_recorded_for_rows_3_9_16_17() {
        let scoped: Vec<u8> = (1..=20u8)
            .filter(|&row| {
                decide(row_fixture(row))
                    .trace
                    .cycle_termination_reason
                    .is_some()
            })
            .collect();
        assert_eq!(scoped, vec![3, 9, 16, 17]);
    }
}
