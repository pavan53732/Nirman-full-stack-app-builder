//! Truthful goal termination (build spec §27.10; technical architecture
//! §23.7).
//!
//! There are exactly five goal-level terminal conditions and the set is
//! closed. Requirement-level decisions (`BLOCKED`, `USER_REQUIRED`) never end
//! the goal. AI-usage deadlines — elapsed time, tokens, provider requests,
//! money, reasoning passes, autonomous-goal duration — are never termination
//! conditions, and [`TerminationCoordinator`] refuses them.
//!
//! This module produces reports only. It is not a lifecycle authority: it
//! never commits a task or session transition, and it never issues
//! `task.pause`. Its [`GoalLevelTerminalCondition`] numbers match the
//! `goalLevelTerminalConditionRef` the kernel records.

use std::fmt;

/// The five goal-level terminal conditions (build spec §27.10).
///
/// The set is closed: no document may introduce a further stop-condition
/// vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GoalLevelTerminalCondition {
    /// 1. All required completion conditions pass.
    CompletionConditionsPassed,
    /// 2. The user or policy cancels the goal.
    CancelledByUserOrPolicy,
    /// 3. An explicit hard safety or policy limit is reached.
    HardSafetyOrPolicyLimit,
    /// 4. An unresponsive or dangerous process must be stopped.
    UnresponsiveOrDangerousProcess,
    /// 5. Every remaining requirement is `BLOCKED` or `USER_REQUIRED` and no
    ///    independent work remains.
    NoIndependentWorkRemains,
}

impl GoalLevelTerminalCondition {
    /// Every condition, in canonical order.
    pub const ALL: [Self; 5] = [
        Self::CompletionConditionsPassed,
        Self::CancelledByUserOrPolicy,
        Self::HardSafetyOrPolicyLimit,
        Self::UnresponsiveOrDangerousProcess,
        Self::NoIndependentWorkRemains,
    ];

    /// The canonical condition number, 1–5.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::CompletionConditionsPassed => 1,
            Self::CancelledByUserOrPolicy => 2,
            Self::HardSafetyOrPolicyLimit => 3,
            Self::UnresponsiveOrDangerousProcess => 4,
            Self::NoIndependentWorkRemains => 5,
        }
    }

    /// The condition by number, for the kernel's
    /// `goalLevelTerminalConditionRef`.
    #[must_use]
    pub const fn from_number(number: u8) -> Option<Self> {
        match number {
            1 => Some(Self::CompletionConditionsPassed),
            2 => Some(Self::CancelledByUserOrPolicy),
            3 => Some(Self::HardSafetyOrPolicyLimit),
            4 => Some(Self::UnresponsiveOrDangerousProcess),
            5 => Some(Self::NoIndependentWorkRemains),
            _ => None,
        }
    }

    /// The condition as the build spec §27.10 table states it.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::CompletionConditionsPassed => "All required completion conditions pass",
            Self::CancelledByUserOrPolicy => "The user or policy cancels the goal",
            Self::HardSafetyOrPolicyLimit => {
                "An explicit hard safety or policy limit is reached, including a safety policy denial"
            }
            Self::UnresponsiveOrDangerousProcess => {
                "An unresponsive or dangerous process must be stopped to protect the computer"
            }
            Self::NoIndependentWorkRemains => {
                "Every remaining requirement carries BLOCKED or USER_REQUIRED and no independent work remains"
            }
        }
    }
}

impl fmt::Display for GoalLevelTerminalCondition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.number(), self.description())
    }
}

/// A requirement-level decision (build spec §27.10).
///
/// It is recorded on one requirement and never ends the goal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RequirementDecision {
    /// A dependency, environment capability, permission, or external fact is
    /// missing at the current recovery level.
    Blocked,
    /// Recovery level 8 or 9 was reached and the requirement, permission, or
    /// external fact is genuinely missing.
    UserRequired,
}

impl RequirementDecision {
    /// Every decision.
    pub const ALL: [Self; 2] = [Self::Blocked, Self::UserRequired];

    /// The canonical decision token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Blocked => "BLOCKED",
            Self::UserRequired => "USER_REQUIRED",
        }
    }
}

/// One remaining requirement when termination is evaluated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RemainingRequirement {
    /// The recorded decision, if the requirement cannot advance.
    pub decision: Option<RequirementDecision>,
    /// Whether independent work remains on this requirement.
    pub has_independent_work: bool,
}

impl RemainingRequirement {
    /// A requirement with no decision and available work.
    #[must_use]
    pub const fn active() -> Self {
        Self {
            decision: None,
            has_independent_work: true,
        }
    }

    /// A requirement carrying `decision` with no independent work left.
    #[must_use]
    pub const fn decided(decision: RequirementDecision) -> Self {
        Self {
            decision: Some(decision),
            has_independent_work: false,
        }
    }

    /// A requirement carrying `decision` whose independent work continues.
    #[must_use]
    pub const fn decided_with_independent_work(decision: RequirementDecision) -> Self {
        Self {
            decision: Some(decision),
            has_independent_work: true,
        }
    }

    /// Whether the requirement is decided and has no independent work left.
    #[must_use]
    pub const fn is_exhausted(self) -> bool {
        self.decision.is_some() && !self.has_independent_work
    }
}

/// The user-facing completion classification (build spec §27.10).
///
/// It is a report derived from the terminal state, never a task-execution or
/// session state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    /// Every classification.
    pub const ALL: [Self; 7] = [
        Self::Completed,
        Self::CompletedWithWarnings,
        Self::Blocked,
        Self::Escalated,
        Self::Cancelled,
        Self::Failed,
        Self::PartiallyBlocked,
    ];

    /// The canonical label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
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
}

impl fmt::Display for CompletionClassification {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One admitted goal termination: a condition and its derived report.
///
/// The fields are private because only the build spec §27.10 classification
/// table fixes which classifications a condition may carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GoalTermination {
    condition: GoalLevelTerminalCondition,
    classification: CompletionClassification,
}

impl GoalTermination {
    /// Builds a termination when the classification is permitted for the
    /// condition, and `None` otherwise.
    #[must_use]
    pub const fn new(
        condition: GoalLevelTerminalCondition,
        classification: CompletionClassification,
    ) -> Option<Self> {
        if Self::is_permitted(condition, classification) {
            Some(Self {
                condition,
                classification,
            })
        } else {
            None
        }
    }

    /// Whether build spec §27.10 permits `classification` for `condition`.
    #[must_use]
    pub const fn is_permitted(
        condition: GoalLevelTerminalCondition,
        classification: CompletionClassification,
    ) -> bool {
        match condition {
            GoalLevelTerminalCondition::CompletionConditionsPassed => matches!(
                classification,
                CompletionClassification::Completed
                    | CompletionClassification::CompletedWithWarnings
            ),
            GoalLevelTerminalCondition::CancelledByUserOrPolicy => {
                matches!(classification, CompletionClassification::Cancelled)
            }
            GoalLevelTerminalCondition::HardSafetyOrPolicyLimit => matches!(
                classification,
                CompletionClassification::Escalated | CompletionClassification::Failed
            ),
            GoalLevelTerminalCondition::UnresponsiveOrDangerousProcess => {
                matches!(classification, CompletionClassification::Failed)
            }
            GoalLevelTerminalCondition::NoIndependentWorkRemains => matches!(
                classification,
                CompletionClassification::PartiallyBlocked
                    | CompletionClassification::Blocked
                    | CompletionClassification::Escalated
            ),
        }
    }

    /// Builds a permitted termination. Used internally where the mapping is
    /// fixed and tested.
    const fn classified(
        condition: GoalLevelTerminalCondition,
        classification: CompletionClassification,
    ) -> Self {
        assert!(Self::is_permitted(condition, classification));
        Self {
            condition,
            classification,
        }
    }

    /// The goal-level terminal condition.
    #[must_use]
    pub const fn condition(self) -> GoalLevelTerminalCondition {
        self.condition
    }

    /// The derived completion classification.
    #[must_use]
    pub const fn classification(self) -> CompletionClassification {
        self.classification
    }
}

/// An AI-usage deadline that is never a termination condition (build spec
/// §27.10, §72; ADR-218).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UsageDeadline {
    /// Wall-clock or task duration.
    ElapsedTime,
    /// Token consumption.
    TokenConsumption,
    /// Number of provider requests.
    ProviderRequestCount,
    /// Monetary expenditure.
    MonetaryExpenditure,
    /// Reasoning passes or reasoning tokens.
    ReasoningPasses,
    /// Total autonomous-goal duration.
    AutonomousGoalDuration,
}

impl UsageDeadline {
    /// Every refused deadline.
    pub const ALL: [Self; 6] = [
        Self::ElapsedTime,
        Self::TokenConsumption,
        Self::ProviderRequestCount,
        Self::MonetaryExpenditure,
        Self::ReasoningPasses,
        Self::AutonomousGoalDuration,
    ];

    /// What the deadline measures.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::ElapsedTime => "elapsed time",
            Self::TokenConsumption => "token consumption",
            Self::ProviderRequestCount => "provider request count",
            Self::MonetaryExpenditure => "monetary expenditure",
            Self::ReasoningPasses => "reasoning passes or reasoning tokens",
            Self::AutonomousGoalDuration => "autonomous-goal duration",
        }
    }
}

/// A proposed reason to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StopProposal {
    /// A goal-level terminal condition with its report.
    GoalCondition(GoalTermination),
    /// An AI-usage deadline.
    UsageDeadline(UsageDeadline),
}

impl StopProposal {
    /// A proposal anchored to a goal-level terminal condition.
    #[must_use]
    pub const fn goal(termination: GoalTermination) -> Self {
        Self::GoalCondition(termination)
    }

    /// A proposal to stop on an AI-usage deadline.
    #[must_use]
    pub const fn usage(deadline: UsageDeadline) -> Self {
        Self::UsageDeadline(deadline)
    }
}

/// The admission result of a stop proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StopAdmission {
    /// The stop is one of the five goal-level terminal conditions.
    Admitted(GoalTermination),
    /// The stop is an AI-usage deadline and is refused.
    RefusedUsageDeadline(UsageDeadline),
}

impl StopAdmission {
    /// Whether the stop was admitted.
    #[must_use]
    pub const fn is_admitted(self) -> bool {
        matches!(self, Self::Admitted(_))
    }

    /// The admitted termination, if any.
    #[must_use]
    pub const fn termination(self) -> Option<GoalTermination> {
        match self {
            Self::Admitted(termination) => Some(termination),
            Self::RefusedUsageDeadline(_) => None,
        }
    }
}

/// The observed state the termination coordinator evaluates.
///
/// It deliberately has no time, token, request, cost, or pass field: an
/// observation cannot express a usage deadline, so evaluation cannot end a
/// goal because of one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GoalObservation {
    /// Every required completion condition passed.
    pub completion_conditions_passed: bool,
    /// Non-blocking warnings remain.
    pub warnings_remaining: bool,
    /// The user or policy requested cancellation.
    pub cancel_requested: bool,
    /// An explicit hard safety or policy limit was reached.
    pub hard_safety_or_policy_limit_reached: bool,
    /// An unresponsive or dangerous process must be stopped.
    pub dangerous_process_must_be_stopped: bool,
    /// The requirements that remain.
    pub remaining_requirements: Vec<RemainingRequirement>,
}

impl GoalObservation {
    /// An observation with nothing reached and no remaining requirements.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            completion_conditions_passed: false,
            warnings_remaining: false,
            cancel_requested: false,
            hard_safety_or_policy_limit_reached: false,
            dangerous_process_must_be_stopped: false,
            remaining_requirements: Vec::new(),
        }
    }

    /// Whether every remaining requirement is decided with no independent
    /// work left, and at least one requirement remains.
    #[must_use]
    pub fn all_remaining_exhausted(&self) -> bool {
        !self.remaining_requirements.is_empty()
            && self
                .remaining_requirements
                .iter()
                .all(|requirement| requirement.is_exhausted())
    }
}

/// The coordinator's verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TerminationVerdict {
    /// No goal-level terminal condition holds; the goal continues.
    Continue,
    /// One of the five goal-level terminal conditions holds.
    Terminate(GoalTermination),
}

impl TerminationVerdict {
    /// Whether the goal continues.
    #[must_use]
    pub const fn should_continue(self) -> bool {
        matches!(self, Self::Continue)
    }

    /// The termination, if the goal ends.
    #[must_use]
    pub const fn termination(self) -> Option<GoalTermination> {
        match self {
            Self::Continue => None,
            Self::Terminate(termination) => Some(termination),
        }
    }
}

/// The policy-side termination coordinator of technical architecture §23.7.
///
/// It evaluates reports only. It does not commit lifecycle transitions, and it
/// never issues `task.pause`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TerminationCoordinator;

impl TerminationCoordinator {
    /// Creates the coordinator.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Admits a stop proposal only when it is a goal-level terminal
    /// condition.
    #[must_use]
    pub const fn admit(&self, proposal: StopProposal) -> StopAdmission {
        match proposal {
            StopProposal::GoalCondition(termination) => StopAdmission::Admitted(termination),
            StopProposal::UsageDeadline(deadline) => StopAdmission::RefusedUsageDeadline(deadline),
        }
    }

    /// Evaluates the five conditions in their canonical order.
    ///
    /// A `BLOCKED` or `USER_REQUIRED` requirement never ends the goal while
    /// any independent work remains.
    #[must_use]
    pub fn evaluate(&self, observation: &GoalObservation) -> TerminationVerdict {
        if observation.completion_conditions_passed {
            let classification = if observation.warnings_remaining {
                CompletionClassification::CompletedWithWarnings
            } else {
                CompletionClassification::Completed
            };
            return TerminationVerdict::Terminate(GoalTermination::classified(
                GoalLevelTerminalCondition::CompletionConditionsPassed,
                classification,
            ));
        }
        if observation.cancel_requested {
            return TerminationVerdict::Terminate(GoalTermination::classified(
                GoalLevelTerminalCondition::CancelledByUserOrPolicy,
                CompletionClassification::Cancelled,
            ));
        }
        if observation.hard_safety_or_policy_limit_reached {
            return TerminationVerdict::Terminate(GoalTermination::classified(
                GoalLevelTerminalCondition::HardSafetyOrPolicyLimit,
                CompletionClassification::Escalated,
            ));
        }
        if observation.dangerous_process_must_be_stopped {
            return TerminationVerdict::Terminate(GoalTermination::classified(
                GoalLevelTerminalCondition::UnresponsiveOrDangerousProcess,
                CompletionClassification::Failed,
            ));
        }
        if observation.all_remaining_exhausted() {
            return TerminationVerdict::Terminate(GoalTermination::classified(
                GoalLevelTerminalCondition::NoIndependentWorkRemains,
                CompletionClassification::PartiallyBlocked,
            ));
        }
        TerminationVerdict::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CompletionClassification, GoalLevelTerminalCondition, GoalObservation, GoalTermination,
        RemainingRequirement, RequirementDecision, StopAdmission, StopProposal,
        TerminationCoordinator, TerminationVerdict, UsageDeadline,
    };

    #[test]
    fn exactly_five_conditions_numbered_in_order() {
        assert_eq!(GoalLevelTerminalCondition::ALL.len(), 5);
        for (index, condition) in GoalLevelTerminalCondition::ALL.iter().enumerate() {
            assert_eq!(condition.number(), u8::try_from(index + 1).unwrap());
            assert_eq!(
                GoalLevelTerminalCondition::from_number(condition.number()),
                Some(*condition)
            );
        }
        assert_eq!(GoalLevelTerminalCondition::from_number(0), None);
        assert_eq!(GoalLevelTerminalCondition::from_number(6), None);
    }

    #[test]
    fn the_classification_vocabulary_includes_partially_blocked() {
        assert_eq!(CompletionClassification::ALL.len(), 7);
        let labels: Vec<&str> = CompletionClassification::ALL
            .iter()
            .map(|classification| classification.as_str())
            .collect();
        assert!(labels.contains(&"PARTIALLY_BLOCKED"));
        assert!(labels.contains(&"Completed with warnings"));
    }

    #[test]
    fn only_the_tabled_classifications_are_permitted() {
        assert!(
            GoalTermination::new(
                GoalLevelTerminalCondition::CompletionConditionsPassed,
                CompletionClassification::Completed
            )
            .is_some()
        );
        assert!(
            GoalTermination::new(
                GoalLevelTerminalCondition::CompletionConditionsPassed,
                CompletionClassification::Failed
            )
            .is_none()
        );
        assert!(
            GoalTermination::new(
                GoalLevelTerminalCondition::CancelledByUserOrPolicy,
                CompletionClassification::Cancelled
            )
            .is_some()
        );
        assert!(
            GoalTermination::new(
                GoalLevelTerminalCondition::HardSafetyOrPolicyLimit,
                CompletionClassification::Escalated
            )
            .is_some()
        );
        assert!(
            GoalTermination::new(
                GoalLevelTerminalCondition::HardSafetyOrPolicyLimit,
                CompletionClassification::Failed
            )
            .is_some()
        );
        assert!(
            GoalTermination::new(
                GoalLevelTerminalCondition::UnresponsiveOrDangerousProcess,
                CompletionClassification::Failed
            )
            .is_some()
        );
        assert!(
            GoalTermination::new(
                GoalLevelTerminalCondition::NoIndependentWorkRemains,
                CompletionClassification::PartiallyBlocked
            )
            .is_some()
        );
    }

    #[test]
    fn every_usage_deadline_is_refused() {
        let coordinator = TerminationCoordinator::new();
        for deadline in UsageDeadline::ALL {
            let admission = coordinator.admit(StopProposal::usage(deadline));
            assert_eq!(admission, StopAdmission::RefusedUsageDeadline(deadline));
            assert!(!admission.is_admitted());
            assert_eq!(admission.termination(), None);
        }
    }

    #[test]
    fn a_goal_condition_is_admitted() {
        let termination = GoalTermination::new(
            GoalLevelTerminalCondition::CompletionConditionsPassed,
            CompletionClassification::Completed,
        )
        .unwrap();
        let admission = TerminationCoordinator::new().admit(StopProposal::goal(termination));
        assert_eq!(admission, StopAdmission::Admitted(termination));
        assert!(admission.is_admitted());
    }

    #[test]
    fn nothing_reached_continues() {
        let verdict = TerminationCoordinator::new().evaluate(&GoalObservation::new());
        assert_eq!(verdict, TerminationVerdict::Continue);
        assert!(verdict.should_continue());
        assert_eq!(verdict.termination(), None);
    }

    #[test]
    fn completion_classifies_with_and_without_warnings() {
        let coordinator = TerminationCoordinator::new();
        let clean = GoalObservation {
            completion_conditions_passed: true,
            ..GoalObservation::new()
        };
        assert_eq!(
            coordinator
                .evaluate(&clean)
                .termination()
                .map(GoalTermination::classification),
            Some(CompletionClassification::Completed)
        );
        let warned = GoalObservation {
            warnings_remaining: true,
            ..clean
        };
        assert_eq!(
            coordinator
                .evaluate(&warned)
                .termination()
                .map(GoalTermination::classification),
            Some(CompletionClassification::CompletedWithWarnings)
        );
    }

    #[test]
    fn cancellation_and_hard_limits_terminate() {
        let coordinator = TerminationCoordinator::new();
        let cancelled = GoalObservation {
            cancel_requested: true,
            ..GoalObservation::new()
        };
        assert_eq!(
            coordinator
                .evaluate(&cancelled)
                .termination()
                .map(GoalTermination::classification),
            Some(CompletionClassification::Cancelled)
        );

        let hard_limit = GoalObservation {
            hard_safety_or_policy_limit_reached: true,
            ..GoalObservation::new()
        };
        assert_eq!(
            coordinator
                .evaluate(&hard_limit)
                .termination()
                .map(|t| t.condition()),
            Some(GoalLevelTerminalCondition::HardSafetyOrPolicyLimit)
        );

        let dangerous = GoalObservation {
            dangerous_process_must_be_stopped: true,
            ..GoalObservation::new()
        };
        assert_eq!(
            coordinator
                .evaluate(&dangerous)
                .termination()
                .map(GoalTermination::classification),
            Some(CompletionClassification::Failed)
        );
    }

    #[test]
    fn a_blocked_requirement_never_idles_the_goal() {
        let observation = GoalObservation {
            remaining_requirements: vec![
                RemainingRequirement::decided(RequirementDecision::UserRequired),
                RemainingRequirement::active(),
            ],
            ..GoalObservation::new()
        };
        assert_eq!(
            TerminationCoordinator::new().evaluate(&observation),
            TerminationVerdict::Continue
        );
    }

    #[test]
    fn a_decided_requirement_with_independent_work_continues() {
        let observation = GoalObservation {
            remaining_requirements: vec![RemainingRequirement::decided_with_independent_work(
                RequirementDecision::Blocked,
            )],
            ..GoalObservation::new()
        };
        assert_eq!(
            TerminationCoordinator::new().evaluate(&observation),
            TerminationVerdict::Continue
        );
    }

    #[test]
    fn every_remaining_exhausted_reports_partially_blocked() {
        let observation = GoalObservation {
            remaining_requirements: vec![
                RemainingRequirement::decided(RequirementDecision::Blocked),
                RemainingRequirement::decided(RequirementDecision::UserRequired),
            ],
            ..GoalObservation::new()
        };
        let verdict = TerminationCoordinator::new().evaluate(&observation);
        let termination = verdict.termination().expect("condition 5");
        assert_eq!(
            termination.condition(),
            GoalLevelTerminalCondition::NoIndependentWorkRemains
        );
        assert_eq!(
            termination.classification(),
            CompletionClassification::PartiallyBlocked
        );
    }

    #[test]
    fn an_empty_requirement_set_is_not_condition_five() {
        let observation = GoalObservation::new();
        assert!(!observation.all_remaining_exhausted());
        assert_eq!(
            TerminationCoordinator::new().evaluate(&observation),
            TerminationVerdict::Continue
        );
    }

    #[test]
    fn requirement_decision_tokens_are_canonical() {
        assert_eq!(RequirementDecision::Blocked.as_str(), "BLOCKED");
        assert_eq!(RequirementDecision::UserRequired.as_str(), "USER_REQUIRED");
    }
}
