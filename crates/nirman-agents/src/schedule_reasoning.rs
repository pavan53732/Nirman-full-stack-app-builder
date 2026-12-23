//! Schedule-trigger reasoning (M15; TA §16.4; BS §27.5).
//!
//! `Schedule` is the canonical schema of `nirman-schemas.md` §2.11, owned by
//! TA §16.4, and `TaskScheduler` (`nirman-control-plane`) is the component
//! that fires it. This module holds the reasoning input only: given a schedule
//! projection and what was observed, it proposes whether a run is due and why.
//! It creates no task, writes no run record, and changes no schedule.
//!
//! It encodes the documented rules:
//!
//! - the six trigger types: "a fixed interval, a local calendar schedule,
//!   project-file change, failed validation, new checkpoint, and user-defined
//!   manual trigger" (BS §27.5);
//! - "The scheduler should calculate the next run transactionally, create a
//!   new task from the goal definition, and prevent duplicate runs after a
//!   control-plane restart" (TA §16.4);
//! - "A scheduled task must inherit the project's permission policy and may
//!   not upgrade its own autonomy" (TA §16.4);
//! - a schedule "must never publish or use personal credentials without
//!   per-run approval" (M15 exit gate).

/// The six trigger types BS §27.5 requires.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScheduleTriggerKind {
    /// A fixed interval.
    FixedInterval,
    /// A local calendar schedule.
    LocalCalendarSchedule,
    /// A project-file change.
    ProjectFileChange,
    /// A failed validation.
    FailedValidation,
    /// A new checkpoint.
    NewCheckpoint,
    /// A user-defined manual trigger.
    UserDefinedManual,
}

impl ScheduleTriggerKind {
    /// Every trigger type, in the order BS §27.5 lists them.
    pub const ALL: [Self; 6] = [
        Self::FixedInterval,
        Self::LocalCalendarSchedule,
        Self::ProjectFileChange,
        Self::FailedValidation,
        Self::NewCheckpoint,
        Self::UserDefinedManual,
    ];

    /// The stable token used by this reasoning input. The persisted
    /// `Schedule.triggerType` value is owned by the schedule record.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FixedInterval => "fixed_interval",
            Self::LocalCalendarSchedule => "local_calendar_schedule",
            Self::ProjectFileChange => "project_file_change",
            Self::FailedValidation => "failed_validation",
            Self::NewCheckpoint => "new_checkpoint",
            Self::UserDefinedManual => "user_defined_manual",
        }
    }
}

/// The part of a `Schedule` record the reasoning reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleInput {
    /// `Schedule.scheduleId`.
    pub schedule_id: String,
    /// `Schedule.enabled`.
    pub enabled: bool,
    /// `Schedule.triggerType`, classified.
    pub trigger_kind: ScheduleTriggerKind,
    /// `Schedule.allowedMode`, as declared.
    pub allowed_mode: String,
    /// The mode ceiling inherited from the project's permission policy.
    pub inherited_mode_ceiling: String,
    /// `Schedule.approvalPolicy`.
    pub approval_policy: String,
    /// Whether the run would use personal credentials.
    pub uses_personal_credentials: bool,
    /// `Schedule.lastRunId`.
    pub last_run_id: Option<String>,
    /// `Schedule.nextRunAt`, as an epoch-millisecond instant.
    pub next_run_at: Option<u64>,
    /// `Schedule.failureCount`.
    pub failure_count: u32,
    /// The failure count at which the schedule is paused, when one is set.
    pub failure_limit: Option<u32>,
}

/// What the environment observed since the last evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleObservation {
    /// The observation instant, in epoch milliseconds.
    pub observed_at: u64,
    /// The identity of the run the scheduler would start now.
    pub pending_run_id: Option<String>,
    /// Whether a project file changed.
    pub project_file_changed: bool,
    /// Whether validation failed.
    pub validation_failed: bool,
    /// Whether a new checkpoint was created.
    pub new_checkpoint: bool,
    /// Whether the user asked for a manual run.
    pub manual_requested: bool,
    /// Whether the run's physical resource requirements are available.
    pub resources_available: bool,
}

/// Why a run was or was not proposed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleDecisionReason {
    /// The schedule is disabled.
    Disabled,
    /// Its trigger condition is not satisfied.
    TriggerNotMatched,
    /// A run with this identity is already recorded.
    DuplicateRunPrevented,
    /// The failure limit was reached.
    FailureLimitReached,
    /// The declared mode exceeds the inherited ceiling.
    AutonomyUpgradeRefused,
    /// Physical resources are unavailable.
    ResourcesUnavailable,
    /// The run is due.
    Ready,
}

impl ScheduleDecisionReason {
    /// The stable token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::TriggerNotMatched => "trigger_not_matched",
            Self::DuplicateRunPrevented => "duplicate_run_prevented",
            Self::FailureLimitReached => "failure_limit_reached",
            Self::AutonomyUpgradeRefused => "autonomy_upgrade_refused",
            Self::ResourcesUnavailable => "resources_unavailable",
            Self::Ready => "ready",
        }
    }
}

/// The proposal produced by schedule-trigger reasoning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduleDecision {
    /// Whether a run is proposed.
    pub fire: bool,
    /// Why.
    pub reason: ScheduleDecisionReason,
    /// Whether the run needs per-run approval before it may proceed.
    pub requires_approval: bool,
}

impl ScheduleDecision {
    fn refused(reason: ScheduleDecisionReason) -> Self {
        Self {
            fire: false,
            reason,
            requires_approval: false,
        }
    }
}

impl ScheduleInput {
    /// Whether the trigger condition is satisfied by the observation.
    pub fn trigger_matches(&self, observation: &ScheduleObservation) -> bool {
        match self.trigger_kind {
            ScheduleTriggerKind::FixedInterval | ScheduleTriggerKind::LocalCalendarSchedule => self
                .next_run_at
                .is_some_and(|next_run_at| observation.observed_at >= next_run_at),
            ScheduleTriggerKind::ProjectFileChange => observation.project_file_changed,
            ScheduleTriggerKind::FailedValidation => observation.validation_failed,
            ScheduleTriggerKind::NewCheckpoint => observation.new_checkpoint,
            ScheduleTriggerKind::UserDefinedManual => observation.manual_requested,
        }
    }

    /// Whether the approval policy requires per-run approval.
    pub fn approval_policy_requires_per_run(&self) -> bool {
        matches!(
            self.approval_policy.to_ascii_lowercase().as_str(),
            "per_run" | "per-run" | "always"
        )
    }

    /// Whether this run needs per-run approval.
    ///
    /// Personal credentials always need it, whatever the policy says: the
    /// policy can add approval but never remove it for a credential use.
    pub fn requires_approval(&self) -> bool {
        self.uses_personal_credentials || self.approval_policy_requires_per_run()
    }

    /// Propose whether to fire.
    ///
    /// Precedence: disabled, failure limit, autonomy ceiling, trigger match,
    /// duplicate-run prevention, resource availability, ready.
    pub fn decide(&self, observation: &ScheduleObservation) -> ScheduleDecision {
        if !self.enabled {
            return ScheduleDecision::refused(ScheduleDecisionReason::Disabled);
        }
        if self
            .failure_limit
            .is_some_and(|limit| self.failure_count >= limit)
        {
            return ScheduleDecision::refused(ScheduleDecisionReason::FailureLimitReached);
        }
        // There is exactly one operating mode (ADR-226). A schedule that
        // declares a different mode is trying to widen its own permission
        // policy, so the reasoning refuses instead of ranking the modes.
        if self.allowed_mode != self.inherited_mode_ceiling {
            return ScheduleDecision::refused(ScheduleDecisionReason::AutonomyUpgradeRefused);
        }
        if !self.trigger_matches(observation) {
            return ScheduleDecision::refused(ScheduleDecisionReason::TriggerNotMatched);
        }
        if let (Some(last), Some(pending)) = (&self.last_run_id, &observation.pending_run_id)
            && last == pending
        {
            return ScheduleDecision::refused(ScheduleDecisionReason::DuplicateRunPrevented);
        }
        if !observation.resources_available {
            return ScheduleDecision::refused(ScheduleDecisionReason::ResourcesUnavailable);
        }
        ScheduleDecision {
            fire: true,
            reason: ScheduleDecisionReason::Ready,
            requires_approval: self.requires_approval(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schedule(kind: ScheduleTriggerKind) -> ScheduleInput {
        ScheduleInput {
            schedule_id: "schedule-1".to_owned(),
            enabled: true,
            trigger_kind: kind,
            allowed_mode: "autonomous-build".to_owned(),
            inherited_mode_ceiling: "autonomous-build".to_owned(),
            approval_policy: "routine".to_owned(),
            uses_personal_credentials: false,
            last_run_id: None,
            next_run_at: Some(1_000),
            failure_count: 0,
            failure_limit: None,
        }
    }

    fn observation() -> ScheduleObservation {
        ScheduleObservation {
            observed_at: 1_000,
            pending_run_id: None,
            project_file_changed: false,
            validation_failed: false,
            new_checkpoint: false,
            manual_requested: false,
            resources_available: true,
        }
    }

    #[test]
    fn all_six_trigger_types_are_represented() {
        assert_eq!(ScheduleTriggerKind::ALL.len(), 6);
        let mut seen = Vec::new();
        for kind in ScheduleTriggerKind::ALL {
            assert!(!seen.contains(&kind.as_str()), "{kind:?}");
            seen.push(kind.as_str());
        }
        assert_eq!(seen.len(), 6);
    }

    #[test]
    fn each_trigger_fires_only_on_its_own_signal() {
        let base = observation();
        assert!(schedule(ScheduleTriggerKind::FixedInterval).trigger_matches(&base));
        assert!(schedule(ScheduleTriggerKind::LocalCalendarSchedule).trigger_matches(&base));
        for kind in [
            ScheduleTriggerKind::ProjectFileChange,
            ScheduleTriggerKind::FailedValidation,
            ScheduleTriggerKind::NewCheckpoint,
            ScheduleTriggerKind::UserDefinedManual,
        ] {
            assert!(!schedule(kind).trigger_matches(&base), "{kind:?}");
        }

        let mut project_changed = base.clone();
        project_changed.project_file_changed = true;
        assert!(schedule(ScheduleTriggerKind::ProjectFileChange).trigger_matches(&project_changed));

        let mut validation_failed = base.clone();
        validation_failed.validation_failed = true;
        assert!(
            schedule(ScheduleTriggerKind::FailedValidation).trigger_matches(&validation_failed)
        );

        let mut checkpoint = base.clone();
        checkpoint.new_checkpoint = true;
        assert!(schedule(ScheduleTriggerKind::NewCheckpoint).trigger_matches(&checkpoint));

        let mut manual = base;
        manual.manual_requested = true;
        assert!(schedule(ScheduleTriggerKind::UserDefinedManual).trigger_matches(&manual));
    }

    #[test]
    fn a_disabled_schedule_never_fires() {
        let mut value = schedule(ScheduleTriggerKind::FixedInterval);
        value.enabled = false;
        let decision = value.decide(&observation());
        assert!(!decision.fire);
        assert_eq!(decision.reason, ScheduleDecisionReason::Disabled);
    }

    #[test]
    fn a_duplicate_run_is_prevented_after_restart() {
        let mut value = schedule(ScheduleTriggerKind::FixedInterval);
        value.last_run_id = Some("run-7".to_owned());
        let mut observation = observation();
        observation.pending_run_id = Some("run-7".to_owned());
        let decision = value.decide(&observation);
        assert!(!decision.fire);
        assert_eq!(
            decision.reason,
            ScheduleDecisionReason::DuplicateRunPrevented
        );

        observation.pending_run_id = Some("run-8".to_owned());
        assert!(value.decide(&observation).fire);
    }

    #[test]
    fn a_schedule_cannot_upgrade_its_own_autonomy() {
        let mut value = schedule(ScheduleTriggerKind::FixedInterval);
        value.allowed_mode = "bypass-permissions".to_owned();
        let decision = value.decide(&observation());
        assert!(!decision.fire);
        assert_eq!(
            decision.reason,
            ScheduleDecisionReason::AutonomyUpgradeRefused
        );
    }

    #[test]
    fn personal_credentials_always_need_per_run_approval() {
        let mut value = schedule(ScheduleTriggerKind::FixedInterval);
        assert!(!value.decide(&observation()).requires_approval);
        value.uses_personal_credentials = true;
        let decision = value.decide(&observation());
        assert!(decision.fire);
        assert!(decision.requires_approval);

        value.approval_policy = "routine".to_owned();
        assert!(value.requires_approval());

        value.uses_personal_credentials = false;
        value.approval_policy = "per_run".to_owned();
        assert!(value.requires_approval());
    }

    #[test]
    fn failure_limit_and_resources_are_checked_before_firing() {
        let mut value = schedule(ScheduleTriggerKind::FixedInterval);
        value.failure_count = 3;
        value.failure_limit = Some(3);
        assert_eq!(
            value.decide(&observation()).reason,
            ScheduleDecisionReason::FailureLimitReached
        );

        let mut value = schedule(ScheduleTriggerKind::FixedInterval);
        value.failure_limit = Some(3);
        let mut observation = observation();
        observation.resources_available = false;
        assert_eq!(
            value.decide(&observation).reason,
            ScheduleDecisionReason::ResourcesUnavailable
        );
    }

    #[test]
    fn an_unmatched_trigger_does_not_fire() {
        let value = schedule(ScheduleTriggerKind::FixedInterval);
        let mut observation = observation();
        observation.observed_at = 999;
        assert_eq!(
            value.decide(&observation).reason,
            ScheduleDecisionReason::TriggerNotMatched
        );
        observation.observed_at = 1_000;
        assert_eq!(
            value.decide(&observation).reason,
            ScheduleDecisionReason::Ready
        );
    }
}
