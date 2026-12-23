//! Goal progress evaluation inputs (M13; TA §16.1–§16.2; BS §27.10).
//!
//! `GoalContract` is the canonical schema of `nirman-schemas.md` §2.10, owned
//! by TA §16.1, and the evaluator that commits a goal verdict is the
//! supervisor's `ProgressEvaluator` (`nirman-kernel`, TA §58.2). This module
//! holds only the worker-side input model: one recorded result per completion
//! condition, the deterministic coarse branch of the TA §16.2 loop, and the
//! user-facing completion classification of BS §27.10. Nothing here decides
//! completion; every value is a proposal the supervisor's evaluator reads.
//!
//! The rules encoded here are the documented ones:
//!
//! - a condition reported `passed` must cite evidence, because the goal
//!   evaluator "must record each condition result and should not rely on a
//!   final model statement" (TA §16.2);
//! - the runtime "must show which completion conditions passed, failed, were
//!   skipped, or remain unverified" (BS §27);
//! - "A task may continue after a worker reports completion if objective
//!   validation is still incomplete" (TA §16.2);
//! - `PARTIALLY_BLOCKED` is a completion-classification report and "is never
//!   presented as completion and never as a pause" (BS §27.10).

use std::fmt;

/// The outcome recorded for one completion condition.
///
/// These are exactly the four states BS §27 requires the runtime to show:
/// which conditions "passed, failed, were skipped, or remain unverified".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CompletionConditionStatus {
    /// The condition was objectively satisfied.
    Passed,
    /// The condition was evaluated and did not hold.
    Failed,
    /// The condition could not be evaluated and was deliberately skipped.
    Skipped,
    /// The condition has not been evaluated yet.
    Unverified,
}

impl CompletionConditionStatus {
    /// Every status, in the order BS §27 names them.
    pub const ALL: [Self; 4] = [Self::Passed, Self::Failed, Self::Skipped, Self::Unverified];

    /// The documented display token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
            Self::Unverified => "unverified",
        }
    }

    /// Whether the condition is objectively satisfied.
    ///
    /// Only `passed` is a satisfaction; a `skipped` or `unverified` condition
    /// is not a pass and can never be presented as one.
    pub fn is_pass(self) -> bool {
        matches!(self, Self::Passed)
    }
}

/// One completion condition and the result recorded for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionConditionResult {
    /// The condition identity.
    pub condition_id: String,
    /// The condition, as the goal contract states it.
    pub condition: String,
    /// Whether the condition is required for completion.
    pub required: bool,
    /// The recorded status.
    pub status: CompletionConditionStatus,
    /// The evidence that supports the status, for a `passed` condition.
    pub evidence_id: Option<String>,
    /// A short explanation, for a non-pass.
    pub detail: Option<String>,
}

impl CompletionConditionResult {
    /// A required condition in the given status.
    pub fn required(
        condition_id: impl Into<String>,
        condition: impl Into<String>,
        status: CompletionConditionStatus,
        evidence_id: Option<String>,
    ) -> Self {
        Self {
            condition_id: condition_id.into(),
            condition: condition.into(),
            required: true,
            status,
            evidence_id,
            detail: None,
        }
    }

    /// Whether the condition passed and cited evidence.
    pub fn is_evidenced_pass(&self) -> bool {
        self.status.is_pass()
            && self
                .evidence_id
                .as_deref()
                .is_some_and(|evidence| !evidence.trim().is_empty())
    }
}

/// Why goal-progress input is inadmissible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoalProgressDefect {
    /// The goal identity is empty.
    EmptyGoalId,
    /// The task identity is empty.
    EmptyTaskId,
    /// A condition identity is empty.
    EmptyConditionId {
        /// The position of the offending condition.
        index: usize,
    },
    /// Two conditions share one identity.
    DuplicateCondition {
        /// The repeated identity.
        condition_id: String,
    },
    /// A condition claims `passed` without citing evidence.
    PassedWithoutEvidence {
        /// The offending condition.
        condition_id: String,
    },
}

impl fmt::Display for GoalProgressDefect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyGoalId => formatter.write_str("the goal identity is empty"),
            Self::EmptyTaskId => formatter.write_str("the task identity is empty"),
            Self::EmptyConditionId { index } => {
                write!(formatter, "condition {index} has an empty identity")
            }
            Self::DuplicateCondition { condition_id } => {
                write!(formatter, "condition `{condition_id}` is recorded twice")
            }
            Self::PassedWithoutEvidence { condition_id } => write!(
                formatter,
                "condition `{condition_id}` is passed without citing evidence"
            ),
        }
    }
}

impl std::error::Error for GoalProgressDefect {}

/// The coarse branch the TA §16.2 goal evaluation loop takes next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalProgressVerdict {
    /// All required completion conditions pass.
    Complete,
    /// A goal-level terminal condition of BS §27.10 applies; the loop does
    /// not continue.
    Stop,
    /// Some condition still fails: plan the next strategy.
    PlanNextStrategy,
    /// Physical resources are unavailable: wait, reschedule, reduce
    /// concurrency, reclaim, checkpoint, or recover.
    AdaptResources,
    /// A hard gate was reached: record the decision on the affected
    /// requirement; independent requirements continue.
    RecordHardGate,
    /// Repeated failure: backtrack or escalate.
    BacktrackOrEscalate,
}

impl GoalProgressVerdict {
    /// The canonical token for a durable record or a log line.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Stop => "stop",
            Self::PlanNextStrategy => "plan_next_strategy",
            Self::AdaptResources => "adapt_resources",
            Self::RecordHardGate => "record_hard_gate",
            Self::BacktrackOrEscalate => "backtrack_or_escalate",
        }
    }
}

/// The user-facing completion classification of BS §27.10.
///
/// `PartiallyBlocked` is a member of this vocabulary and of no other: it is
/// not a task state, a session state, or a kernel cycle outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionClassification {
    /// All required conditions passed.
    Completed,
    /// Required conditions passed but non-blocking issues remain.
    CompletedWithWarnings,
    /// A dependency, environment, permission, or decision is missing.
    Blocked,
    /// Automated strategies were exhausted and user input is required.
    Escalated,
    /// The user or policy stopped the task.
    Cancelled,
    /// The task ended without satisfying the goal and without a recoverable
    /// next step.
    Failed,
    /// Independent work is exhausted while at least one requirement carries
    /// `BLOCKED` or `USER_REQUIRED`.
    PartiallyBlocked,
}

impl CompletionClassification {
    /// The documented token. The two word-named values keep the wording of
    /// BS §27.10; `PARTIALLY_BLOCKED` is the canonical uppercase token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "Completed",
            Self::CompletedWithWarnings => "Completed with warnings",
            Self::Blocked => "Blocked",
            Self::Escalated => "Escalated",
            Self::Cancelled => "Cancelled",
            Self::Failed => "Failed",
            Self::PartiallyBlocked => "PARTIALLY_BLOCKED",
        }
    }

    /// Whether this classification reports the goal as complete.
    pub fn is_completion(self) -> bool {
        matches!(self, Self::Completed | Self::CompletedWithWarnings)
    }
}

/// A goal-level end signal other than ordinary completion (BS §27.10).
///
/// These mirror the five closed goal-level terminal conditions. The ordinary
/// "all required completion conditions pass" condition is represented by
/// [`GoalProgressVerdict::Complete`], not by a signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalEndSignal {
    /// The user or policy cancelled the goal.
    Cancelled,
    /// An explicit hard safety or policy limit was reached.
    HardSafetyOrPolicyLimit,
    /// An unresponsive or dangerous process was stopped to protect the
    /// computer.
    DangerousProcessStopped,
    /// Every remaining requirement carries `BLOCKED` or `USER_REQUIRED` and
    /// no independent work remains.
    AllRemainingRequirementsBlocked,
    /// Automated strategies were exhausted.
    AutomatedStrategiesExhausted,
}

impl GoalEndSignal {
    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::HardSafetyOrPolicyLimit => "hard_safety_or_policy_limit",
            Self::DangerousProcessStopped => "dangerous_process_stopped",
            Self::AllRemainingRequirementsBlocked => "all_remaining_requirements_blocked",
            Self::AutomatedStrategiesExhausted => "automated_strategies_exhausted",
        }
    }
}

/// The worker-side input to one goal-progress evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalProgressInput {
    /// `GoalContract.goalId`.
    pub goal_id: String,
    /// `GoalContract.taskId`.
    pub task_id: String,
    /// The plan revision the results were produced against, when known.
    pub plan_revision: Option<String>,
    /// One result per completion condition.
    pub conditions: Vec<CompletionConditionResult>,
    /// Whether physical resources needed by the next action are available
    /// (BS §72). AI-usage telemetry is never carried here.
    pub physical_resource_available: bool,
    /// Whether the cycle reached a hard policy or safety gate.
    pub hard_gate_reached: bool,
    /// Whether the last materially equivalent attempts failed.
    pub repeated_failure: bool,
    /// Whether a worker has reported its own completion. It is a claim, not
    /// a completion result.
    pub worker_reported_completion: bool,
    /// A goal-level end signal, when one applies.
    pub end_signal: Option<GoalEndSignal>,
}

impl GoalProgressInput {
    /// Validate the recorded results.
    pub fn validate(&self) -> Result<(), GoalProgressDefect> {
        if self.goal_id.trim().is_empty() {
            return Err(GoalProgressDefect::EmptyGoalId);
        }
        if self.task_id.trim().is_empty() {
            return Err(GoalProgressDefect::EmptyTaskId);
        }
        let mut seen: Vec<&str> = Vec::with_capacity(self.conditions.len());
        for (index, condition) in self.conditions.iter().enumerate() {
            if condition.condition_id.trim().is_empty() {
                return Err(GoalProgressDefect::EmptyConditionId { index });
            }
            if seen.contains(&condition.condition_id.as_str()) {
                return Err(GoalProgressDefect::DuplicateCondition {
                    condition_id: condition.condition_id.clone(),
                });
            }
            seen.push(&condition.condition_id);
            if condition.status.is_pass() && !condition.is_evidenced_pass() {
                return Err(GoalProgressDefect::PassedWithoutEvidence {
                    condition_id: condition.condition_id.clone(),
                });
            }
        }
        Ok(())
    }

    /// Whether every required condition passed with evidence.
    pub fn all_required_conditions_pass(&self) -> bool {
        self.conditions
            .iter()
            .filter(|condition| condition.required)
            .all(CompletionConditionResult::is_evidenced_pass)
    }

    /// Whether any non-required condition is not a pass, so a completion would
    /// carry warnings.
    pub fn has_non_blocking_issues(&self) -> bool {
        self.conditions
            .iter()
            .any(|condition| !condition.required && !condition.status.is_pass())
    }

    /// The next coarse branch of the TA §16.2 loop.
    ///
    /// Precedence: a goal-level terminal condition first (the five conditions
    /// of BS §27.10 are the only ways a goal ends), then the order TA §16.2
    /// lists the loop branches: completion, physical resources, a hard gate,
    /// repeated failure, ordinary planning. A worker's own completion claim
    /// never short-circuits a missing objective validation.
    pub fn verdict(&self) -> GoalProgressVerdict {
        if self.end_signal.is_some() {
            return GoalProgressVerdict::Stop;
        }
        if self.all_required_conditions_pass() {
            return GoalProgressVerdict::Complete;
        }
        if !self.physical_resource_available {
            return GoalProgressVerdict::AdaptResources;
        }
        if self.hard_gate_reached {
            return GoalProgressVerdict::RecordHardGate;
        }
        if self.repeated_failure {
            return GoalProgressVerdict::BacktrackOrEscalate;
        }
        GoalProgressVerdict::PlanNextStrategy
    }

    /// Whether the loop must keep working even though a worker claimed
    /// completion: "A task may continue after a worker reports completion if
    /// objective validation is still incomplete" (TA §16.2).
    pub fn continues_after_worker_completion(&self) -> bool {
        self.worker_reported_completion && !self.all_required_conditions_pass()
    }

    /// The user-facing classification this input supports.
    ///
    /// A goal-level end signal takes precedence over condition results,
    /// because it is one of the five closed terminal conditions of BS §27.10.
    pub fn classification(&self) -> CompletionClassification {
        match self.end_signal {
            Some(GoalEndSignal::Cancelled) => CompletionClassification::Cancelled,
            Some(GoalEndSignal::HardSafetyOrPolicyLimit) => CompletionClassification::Escalated,
            Some(GoalEndSignal::DangerousProcessStopped) => CompletionClassification::Failed,
            Some(GoalEndSignal::AllRemainingRequirementsBlocked) => {
                CompletionClassification::PartiallyBlocked
            }
            Some(GoalEndSignal::AutomatedStrategiesExhausted) => {
                CompletionClassification::Escalated
            }
            None if self.all_required_conditions_pass() => {
                if self.has_non_blocking_issues() {
                    CompletionClassification::CompletedWithWarnings
                } else {
                    CompletionClassification::Completed
                }
            }
            None => CompletionClassification::Blocked,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn condition(
        id: &str,
        required: bool,
        status: CompletionConditionStatus,
        evidence: Option<&str>,
    ) -> CompletionConditionResult {
        CompletionConditionResult {
            condition_id: id.to_owned(),
            condition: format!("condition {id}"),
            required,
            status,
            evidence_id: evidence.map(str::to_owned),
            detail: None,
        }
    }

    fn input(conditions: Vec<CompletionConditionResult>) -> GoalProgressInput {
        GoalProgressInput {
            goal_id: "goal-1".to_owned(),
            task_id: "task-1".to_owned(),
            plan_revision: Some("plan-1".to_owned()),
            conditions,
            physical_resource_available: true,
            hard_gate_reached: false,
            repeated_failure: false,
            worker_reported_completion: false,
            end_signal: None,
        }
    }

    #[test]
    fn a_passed_condition_without_evidence_is_inadmissible() {
        let value = input(vec![condition(
            "c-1",
            true,
            CompletionConditionStatus::Passed,
            None,
        )]);
        assert_eq!(
            value.validate(),
            Err(GoalProgressDefect::PassedWithoutEvidence {
                condition_id: "c-1".to_owned()
            })
        );
    }

    #[test]
    fn identities_are_required_and_unique() {
        let mut value = input(vec![condition(
            "c-1",
            true,
            CompletionConditionStatus::Unverified,
            None,
        )]);
        value.goal_id.clear();
        assert_eq!(value.validate(), Err(GoalProgressDefect::EmptyGoalId));

        let mut value = input(vec![condition(
            "c-1",
            true,
            CompletionConditionStatus::Unverified,
            None,
        )]);
        value.conditions.push(condition(
            "c-1",
            false,
            CompletionConditionStatus::Unverified,
            None,
        ));
        assert_eq!(
            value.validate(),
            Err(GoalProgressDefect::DuplicateCondition {
                condition_id: "c-1".to_owned()
            })
        );
    }

    #[test]
    fn all_required_passes_complete_the_goal() {
        let value = input(vec![
            condition("c-1", true, CompletionConditionStatus::Passed, Some("ev-1")),
            condition("c-2", true, CompletionConditionStatus::Passed, Some("ev-2")),
        ]);
        assert_eq!(value.validate(), Ok(()));
        assert_eq!(value.verdict(), GoalProgressVerdict::Complete);
        assert_eq!(value.classification(), CompletionClassification::Completed);
    }

    #[test]
    fn a_skipped_or_unverified_condition_is_not_a_pass() {
        for status in [
            CompletionConditionStatus::Skipped,
            CompletionConditionStatus::Unverified,
        ] {
            let value = input(vec![
                condition("c-1", true, CompletionConditionStatus::Passed, Some("ev-1")),
                condition("c-2", true, status, None),
            ]);
            assert_eq!(value.validate(), Ok(()));
            assert!(!value.all_required_conditions_pass());
            assert_eq!(value.verdict(), GoalProgressVerdict::PlanNextStrategy);
        }
    }

    #[test]
    fn optional_non_passes_produce_a_warning_classification() {
        let value = input(vec![
            condition("c-1", true, CompletionConditionStatus::Passed, Some("ev-1")),
            condition("c-2", false, CompletionConditionStatus::Unverified, None),
        ]);
        assert!(value.all_required_conditions_pass());
        assert_eq!(
            value.classification(),
            CompletionClassification::CompletedWithWarnings
        );
    }

    #[test]
    fn resources_come_before_a_hard_gate() {
        let mut value = input(vec![condition(
            "c-1",
            true,
            CompletionConditionStatus::Failed,
            None,
        )]);
        value.physical_resource_available = false;
        value.hard_gate_reached = true;
        value.repeated_failure = true;
        assert_eq!(value.verdict(), GoalProgressVerdict::AdaptResources);

        value.physical_resource_available = true;
        assert_eq!(value.verdict(), GoalProgressVerdict::RecordHardGate);

        value.hard_gate_reached = false;
        assert_eq!(value.verdict(), GoalProgressVerdict::BacktrackOrEscalate);
    }

    #[test]
    fn a_worker_completion_claim_does_not_end_an_unvalidated_task() {
        let mut value = input(vec![condition(
            "c-1",
            true,
            CompletionConditionStatus::Unverified,
            None,
        )]);
        value.worker_reported_completion = true;
        assert!(value.continues_after_worker_completion());
        assert_eq!(value.verdict(), GoalProgressVerdict::PlanNextStrategy);

        value.conditions[0] =
            condition("c-1", true, CompletionConditionStatus::Passed, Some("ev-1"));
        assert!(!value.continues_after_worker_completion());
        assert_eq!(value.verdict(), GoalProgressVerdict::Complete);
    }

    #[test]
    fn end_signals_map_to_the_five_terminal_conditions() {
        let cases = [
            (
                GoalEndSignal::Cancelled,
                CompletionClassification::Cancelled,
            ),
            (
                GoalEndSignal::HardSafetyOrPolicyLimit,
                CompletionClassification::Escalated,
            ),
            (
                GoalEndSignal::DangerousProcessStopped,
                CompletionClassification::Failed,
            ),
            (
                GoalEndSignal::AllRemainingRequirementsBlocked,
                CompletionClassification::PartiallyBlocked,
            ),
            (
                GoalEndSignal::AutomatedStrategiesExhausted,
                CompletionClassification::Escalated,
            ),
        ];
        for (signal, expected) in cases {
            let mut value = input(vec![condition(
                "c-1",
                true,
                CompletionConditionStatus::Failed,
                None,
            )]);
            value.end_signal = Some(signal);
            assert_eq!(value.classification(), expected, "{signal:?}");
            assert_eq!(value.verdict(), GoalProgressVerdict::Stop);
        }
    }

    #[test]
    fn a_terminal_condition_stops_even_when_every_condition_passed() {
        let mut value = input(vec![condition(
            "c-1",
            true,
            CompletionConditionStatus::Passed,
            Some("ev-1"),
        )]);
        value.end_signal = Some(GoalEndSignal::Cancelled);
        assert_eq!(value.verdict(), GoalProgressVerdict::Stop);
        assert_eq!(value.classification(), CompletionClassification::Cancelled);
    }

    #[test]
    fn partially_blocked_is_not_a_completion() {
        assert!(!CompletionClassification::PartiallyBlocked.is_completion());
        assert_eq!(
            CompletionClassification::PartiallyBlocked.as_str(),
            "PARTIALLY_BLOCKED"
        );
        assert!(CompletionClassification::Completed.is_completion());
        assert!(CompletionClassification::CompletedWithWarnings.is_completion());
    }

    #[test]
    fn status_tokens_are_the_documented_ones() {
        let tokens: Vec<&str> = CompletionConditionStatus::ALL
            .iter()
            .map(|status| status.as_str())
            .collect();
        assert_eq!(tokens, ["passed", "failed", "skipped", "unverified"]);
    }
}
