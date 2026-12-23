//! The named lifecycle-hook vocabulary of build spec §27.4 (M14).
//!
//! The hook dispatcher of technical architecture §17 executes configured
//! handlers for these events in a deterministic order and classifies each hook
//! as blocking or non-blocking. This module transcribes the event names of the
//! build spec table only; it holds no dispatch behaviour and grants no hook
//! authority.

token_enum! {
    /// The nine hook categories of the build spec §27.4 table.
    pub enum HookCategory {
        /// `Session` row.
        Session => "SESSION",
        /// `Task` row.
        Task => "TASK",
        /// `Agent loop` row.
        AgentLoop => "AGENT_LOOP",
        /// `Permission` row.
        Permission => "PERMISSION",
        /// `Worker` row.
        Worker => "WORKER",
        /// `Workspace` row.
        Workspace => "WORKSPACE",
        /// `Context` row.
        Context => "CONTEXT",
        /// `Runtime` row.
        Runtime => "RUNTIME",
        /// `Configuration` row.
        Configuration => "CONFIGURATION",
    }
}

token_enum! {
    /// Every named lifecycle hook event of build spec §27.4, in table order.
    pub enum HookEvent {
        /// Session started.
        SessionStarted => "session_started",
        /// Session resumed.
        SessionResumed => "session_resumed",
        /// Session paused.
        SessionPaused => "session_paused",
        /// Session ended.
        SessionEnded => "session_ended",
        /// Task created.
        TaskCreated => "task_created",
        /// Task planned.
        TaskPlanned => "task_planned",
        /// Task started.
        TaskStarted => "task_started",
        /// Task completed.
        TaskCompleted => "task_completed",
        /// Task failed.
        TaskFailed => "task_failed",
        /// Task escalated.
        TaskEscalated => "task_escalated",
        /// Before a reasoning step.
        BeforeReasoning => "before_reasoning",
        /// After a reasoning step.
        AfterReasoning => "after_reasoning",
        /// Before a tool call.
        BeforeTool => "before_tool",
        /// After a tool call.
        AfterTool => "after_tool",
        /// Before validation.
        BeforeValidation => "before_validation",
        /// After validation.
        AfterValidation => "after_validation",
        /// Agent stopped.
        AgentStopped => "agent_stopped",
        /// An approval was requested.
        ApprovalRequested => "approval_requested",
        /// An approval was granted.
        ApprovalGranted => "approval_granted",
        /// An approval was denied.
        ApprovalDenied => "approval_denied",
        /// An approval expired.
        ApprovalExpired => "approval_expired",
        /// Worker created.
        WorkerCreated => "worker_created",
        /// Worker started.
        WorkerStarted => "worker_started",
        /// Worker waiting.
        WorkerWaiting => "worker_waiting",
        /// Worker failed.
        WorkerFailed => "worker_failed",
        /// Worker completed.
        WorkerCompleted => "worker_completed",
        /// Worker requeued.
        WorkerRequeued => "worker_requeued",
        /// Workspace created.
        WorkspaceCreated => "workspace_created",
        /// Checkpoint created.
        CheckpointCreated => "checkpoint_created",
        /// Checkpoint restored.
        CheckpointRestored => "checkpoint_restored",
        /// Merge started.
        MergeStarted => "merge_started",
        /// Merge completed.
        MergeCompleted => "merge_completed",
        /// Merge conflict.
        MergeConflict => "merge_conflict",
        /// Context loaded.
        ContextLoaded => "context_loaded",
        /// Context compacted.
        ContextCompacted => "context_compacted",
        /// Context excluded.
        ContextExcluded => "context_excluded",
        /// Context capacity reached.
        ContextCapacityReached => "context_capacity_reached",
        /// Process started.
        ProcessStarted => "process_started",
        /// Process failed.
        ProcessFailed => "process_failed",
        /// Process terminated.
        ProcessTerminated => "process_terminated",
        /// Quota reached.
        QuotaReached => "quota_reached",
        /// Preview started.
        PreviewStarted => "preview_started",
        /// Preview stale.
        PreviewStale => "preview_stale",
        /// Provider changed.
        ProviderChanged => "provider_changed",
        /// Policy changed.
        PolicyChanged => "policy_changed",
        /// Skill loaded.
        SkillLoaded => "skill_loaded",
        /// External tool connected.
        ExternalToolConnected => "external_tool_connected",
    }
}

impl HookEvent {
    /// The build spec §27.4 category this event belongs to.
    pub fn category(self) -> HookCategory {
        use HookEvent::*;
        match self {
            SessionStarted | SessionResumed | SessionPaused | SessionEnded => HookCategory::Session,
            TaskCreated | TaskPlanned | TaskStarted | TaskCompleted | TaskFailed
            | TaskEscalated => HookCategory::Task,
            BeforeReasoning | AfterReasoning | BeforeTool | AfterTool | BeforeValidation
            | AfterValidation | AgentStopped => HookCategory::AgentLoop,
            ApprovalRequested | ApprovalGranted | ApprovalDenied | ApprovalExpired => {
                HookCategory::Permission
            }
            WorkerCreated | WorkerStarted | WorkerWaiting | WorkerFailed | WorkerCompleted
            | WorkerRequeued => HookCategory::Worker,
            WorkspaceCreated | CheckpointCreated | CheckpointRestored | MergeStarted
            | MergeCompleted | MergeConflict => HookCategory::Workspace,
            ContextLoaded | ContextCompacted | ContextExcluded | ContextCapacityReached => {
                HookCategory::Context
            }
            ProcessStarted | ProcessFailed | ProcessTerminated | QuotaReached | PreviewStarted
            | PreviewStale => HookCategory::Runtime,
            ProviderChanged | PolicyChanged | SkillLoaded | ExternalToolConnected => {
                HookCategory::Configuration
            }
        }
    }

    /// Every event of one category, in table order.
    pub fn in_category(category: HookCategory) -> impl Iterator<Item = Self> {
        Self::ALL
            .iter()
            .copied()
            .filter(move |event| event.category() == category)
    }
}

impl HookCategory {
    /// The number of events the build spec §27.4 table lists for this category.
    pub fn event_count(self) -> usize {
        HookEvent::in_category(self).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_has_forty_seven_events_across_nine_categories() {
        assert_eq!(HookEvent::ALL.len(), 47);
        assert_eq!(HookCategory::ALL.len(), 9);
        let total: usize = HookCategory::ALL
            .iter()
            .copied()
            .map(HookCategory::event_count)
            .sum();
        assert_eq!(total, HookEvent::ALL.len());
    }

    #[test]
    fn every_event_round_trips_through_its_token() {
        for event in HookEvent::ALL {
            assert_eq!(HookEvent::parse(event.as_str()), Some(*event));
        }
        assert_eq!(
            HookEvent::parse("session_started"),
            Some(HookEvent::SessionStarted)
        );
        assert_eq!(HookEvent::parse("SESSION_STARTED"), None);
    }

    #[test]
    fn serde_uses_the_document_tokens() {
        let json = serde_json::to_string(&HookEvent::CheckpointRestored).unwrap();
        assert_eq!(json, "\"checkpoint_restored\"");
        let parsed: HookEvent = serde_json::from_str("\"checkpoint_restored\"").unwrap();
        assert_eq!(parsed, HookEvent::CheckpointRestored);
    }

    #[test]
    fn categories_match_the_table_rows() {
        assert_eq!(
            HookEvent::ApprovalExpired.category(),
            HookCategory::Permission
        );
        assert_eq!(HookEvent::MergeConflict.category(), HookCategory::Workspace);
        assert_eq!(
            HookEvent::ExternalToolConnected.category(),
            HookCategory::Configuration
        );
    }
}
