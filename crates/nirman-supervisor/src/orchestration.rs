//! Command orchestration: the disposition of every registered command kind
//! and the handlers that serve them (build spec §76.1, §76.4; milestones M8,
//! M25, and M115).
//!
//! The registry in `nirman-ipc` is the complete set of admitted command kinds.
//! Every kind must have an explicit disposition here: either a handler that
//! serves it in this build, or a typed reason it cannot be served. A kind with
//! no disposition is a control-plane defect, not an unknown command, so
//! [`disposition`] returning `None` is a bug the registry-coverage test catches.
//!
//! No disposition grants authority. A served handler still passes the
//! connection's project scope, the task scope, and the deterministic authority
//! of the use case before it mutates anything.

use nirman_control_plane::{Ledger, LedgerError, TaskScheduler};
use serde_json::Value;

/// What this build does with one registered command kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandDisposition {
    /// The kind is served by the named handler.
    Served {
        /// The handler identity, for the response's authority reference.
        handler: &'static str,
    },
    /// The kind is registered but this build has no implementation path.
    Unavailable {
        /// A safe, specific reason. Never a secret or a raw diagnostic.
        reason: &'static str,
    },
}

impl CommandDisposition {
    /// Whether the kind is served.
    pub fn is_served(self) -> bool {
        matches!(self, Self::Served { .. })
    }
}

/// The disposition of a registered command kind.
///
/// `None` means the kind is not registered at all; a registered kind always
/// has a disposition.
pub fn disposition(kind: &str) -> Option<CommandDisposition> {
    let served = |handler| Some(CommandDisposition::Served { handler });
    match kind {
        "project.open" => served("ledger.use_case"),
        "task.start" | "task.pause" | "task.resume" | "task.cancel" => served("task_scheduler"),
        "connection.reconnect" => served("event_replay"),
        "workspace.apply_patch" | "validation.run" => served("tool_broker"),
        "artifact.build" => served("artifact_build"),
        "artifact.export" => served("artifact_export"),
        "settings.update_provider" => served("provider_settings"),
        "provider.test" | "provider.execute" => served("provider_runtime"),
        "agent.loop.run" => served("agent_loop"),
        "worker.task.claim" => served("task_scheduler"),
        kind if kind.starts_with("android.") => served("android_workflow"),
        kind if kind.starts_with("terminal.") => served("terminal_supervisor"),
        // `decision.resolve` answers a durable approval request through the
        // approval store of BS §26.13; the store — not this handler — decides
        // whether the answer binds the action.
        "decision.resolve" => served("approval_store"),
        "preview.start" | "preview.stop" => served("preview_coordinator"),
        "preview.promote" => served("preview_promotion_gate"),
        "worker.handoff.submit" | "worker.handoff.acknowledge" | "worker.reconcile" => {
            served("task_scheduler")
        }
        "worker.step" => served("worker_runtime"),
        // `conversation.continue` resolves the durable conversation through
        // `ConversationContinuationResolver` and commits the outcome; the
        // resolver — not this handler — decides CONTINUE, REBASE, or
        // USER_REQUIRED (BS §82.1).
        "conversation.continue" => served("conversation_continuation_resolver"),
        // `task.submit_instruction` records a durable instruction message bound
        // to the task and the task revision the caller observed.
        "task.submit_instruction" => served("task_instruction_store"),
        _ => None,
    }
}

/// A worker-coordination payload that cannot be served.
#[derive(Debug)]
pub enum CoordinationError {
    /// The payload is missing or malformed.
    Invalid {
        /// A stable reason token.
        code: &'static str,
        /// A safe explanation.
        message: String,
    },
    /// The request conflicts with current durable state.
    ///
    /// A stale handoff, a fenced lease, a changed approval context, and an
    /// illegal preview transition are all conflicts: the caller must re-read
    /// the projection rather than retry the same request.
    Conflict {
        /// A stable reason token.
        code: &'static str,
        /// A safe explanation.
        message: String,
    },
    /// The host cannot perform the operation at all right now.
    ///
    /// A missing managed Android emulator session is a capability refusal, not
    /// a caller error and not a success (BS §79.1).
    Capability {
        /// A stable reason token.
        code: &'static str,
        /// A safe explanation.
        message: String,
    },
    /// The ledger rejected the operation.
    Ledger(LedgerError),
}

impl From<LedgerError> for CoordinationError {
    fn from(error: LedgerError) -> Self {
        Self::Ledger(error)
    }
}

impl CoordinationError {
    /// The stable reason token of this failure.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Invalid { code, .. }
            | Self::Conflict { code, .. }
            | Self::Capability { code, .. } => code,
            Self::Ledger(error) => ledger_code(error),
        }
    }
}

/// The stable token of a ledger failure.
fn ledger_code(error: &LedgerError) -> &'static str {
    match error {
        LedgerError::TaskNotFound(_) => "TASK_NOT_FOUND",
        LedgerError::StaleProjectionRevision { .. } => "STALE_PROJECTION",
        LedgerError::StaleWorkerLease { .. } | LedgerError::WorkerLeaseExpired { .. } => {
            "STALE_LEASE"
        }
        LedgerError::ApprovalRequestNotFound(_) => "UNKNOWN_REQUEST",
        LedgerError::ApprovalRequestResolved { .. } => "ALREADY_RESOLVED",
        LedgerError::ApprovalContextChanged(_) => "CONTEXT_CHANGED",
        LedgerError::ApprovalRequestExpired(_) => "CLOCK_EXPIRED",
        LedgerError::ApprovalChoiceNotOffered { .. } => "CHOICE_NOT_OFFERED",
        LedgerError::ClaimNotHeld { .. } => "CLAIM_NOT_HELD",
        LedgerError::MalformedApprovalRequest(_) => "MALFORMED_APPROVAL",
        LedgerError::WorkerRunNotFound(_) => "UNKNOWN_WORKER_RUN",
        LedgerError::WorkerLeaseNotFound(_) => "UNKNOWN_LEASE",
        LedgerError::WorkerAttemptNotLive { .. } => "WORKER_NOT_LIVE",
        LedgerError::ConversationNotFound(_) => "UNKNOWN_CONVERSATION",
        LedgerError::MalformedConversation(_) => "MALFORMED_CONVERSATION",
        LedgerError::ConversationIncoherent { .. } => "INCOHERENT_CONVERSATION",
        LedgerError::ConversationUnsettledProposal { .. } => "UNSETTLED_PROPOSAL",
        LedgerError::ConversationPendingUserResolution { .. } => "PENDING_USER_RESOLUTION",
        LedgerError::ConversationStaleDecision { .. } => "STALE_DECISION",
        LedgerError::ConversationRevisionConflict { .. } => "CONVERSATION_REVISION_CONFLICT",
        LedgerError::StaleTaskRevision { .. } => "STALE_TASK_REVISION",
        LedgerError::IdempotencyConflict(_) => "IDEMPOTENCY_CONFLICT",
        _ => "LEDGER_REFUSED",
    }
}

/// Serve one registered command kind from its payload.
///
/// The handler is chosen by the kind the registry admitted; a kind this build
/// does not serve is refused rather than silently ignored.
pub fn serve(
    ledger: &Ledger,
    project_id: &str,
    kind: &str,
    payload: &Value,
) -> Result<Value, CoordinationError> {
    match kind {
        "worker.task.claim" => claim_worker_task(ledger, payload),
        "decision.resolve" => crate::decisions::resolve(ledger, project_id, payload),
        "preview.start" => crate::preview_commands::start(ledger, project_id, payload),
        "preview.stop" => crate::preview_commands::stop(ledger, project_id, payload),
        "preview.promote" => crate::preview_commands::promote(ledger, project_id, payload),
        "worker.handoff.submit" => {
            crate::worker_commands::submit_handoff(ledger, project_id, payload)
        }
        "worker.handoff.acknowledge" => {
            crate::worker_commands::acknowledge_handoff(ledger, project_id, payload)
        }
        "worker.reconcile" => crate::worker_commands::reconcile(ledger, project_id, payload),
        "worker.step" => crate::worker_commands::step(ledger, project_id, payload),
        "conversation.continue" => {
            crate::conversation_commands::continue_conversation(ledger, project_id, payload)
        }
        "task.submit_instruction" => {
            crate::conversation_commands::submit_instruction(ledger, project_id, payload)
        }
        other => Err(CoordinationError::Invalid {
            code: "NOT_SERVED",
            message: format!("command '{other}' has no handler in this build"),
        }),
    }
}

/// A non-empty string field of a command payload.
pub(crate) fn text<'a>(payload: &'a Value, name: &str) -> Result<&'a str, CoordinationError> {
    payload
        .get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| CoordinationError::Invalid {
            code: "MISSING_FIELD",
            message: format!("the payload requires a non-empty \"{name}\""),
        })
}

/// An optional string field of a command payload that is non-empty when given.
pub(crate) fn optional_text<'a>(payload: &'a Value, name: &str) -> Option<&'a str> {
    payload
        .get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
}

/// A non-negative integer field of a command payload.
pub(crate) fn number(payload: &Value, name: &str) -> Result<u64, CoordinationError> {
    payload
        .get(name)
        .and_then(Value::as_u64)
        .ok_or_else(|| CoordinationError::Invalid {
            code: "MISSING_FIELD",
            message: format!("the payload requires a non-negative integer \"{name}\""),
        })
}

/// An optional non-negative integer field of a command payload.
pub(crate) fn optional_number(payload: &Value, name: &str) -> Option<u64> {
    payload.get(name).and_then(Value::as_u64)
}

/// The non-empty strings of a list field, in order.
pub(crate) fn text_list(payload: &Value, name: &str) -> Vec<String> {
    payload
        .get(name)
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The current UTC time in whole seconds since the Unix epoch.
pub(crate) fn now_epoch_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

/// The current UTC time in whole milliseconds since the Unix epoch.
pub(crate) fn now_epoch_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default()
}

/// Serve `worker.task.claim`: claim a queued task for one worker.
///
/// The claim is the scheduler's atomic reservation (TA §7.1): exactly one
/// caller wins a queued task, and a loser receives `claimed: false` rather than
/// a second claim. The task-execution state is unchanged by a claim.
pub fn claim_worker_task(ledger: &Ledger, payload: &Value) -> Result<Value, CoordinationError> {
    let task_id = text(payload, "taskId")?;
    let worker_id = text(payload, "workerId")?;
    let claim = TaskScheduler::new(ledger).claim(task_id, worker_id)?;
    Ok(serde_json::json!({
        "claimed": claim.is_some(),
        "claim": claim,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_ipc::COMMAND_REGISTRY;
    use serde_json::json;

    #[test]
    fn every_registered_command_has_exactly_one_disposition() {
        for spec in COMMAND_REGISTRY {
            let disposition = disposition(spec.kind)
                .unwrap_or_else(|| panic!("'{}' has no disposition", spec.kind));
            // The disposition never claims a different authority than the
            // registry row; it only says whether this build serves the kind.
            let _ = disposition.is_served();
            assert!(
                disposition.is_served(),
                "{} must be served: every registered kind has a handler in this build",
                spec.kind
            );
        }
        // An unregistered kind is not silently given a disposition.
        assert_eq!(disposition("adb.install"), None);
        assert_eq!(disposition("not.a.command"), None);
    }

    #[test]
    fn every_registered_kind_is_served() {
        let served = COMMAND_REGISTRY
            .iter()
            .filter(|spec| disposition(spec.kind).expect("registered").is_served())
            .count();
        assert_eq!(served, 35, "all thirty-five registered kinds are served");
        assert_eq!(COMMAND_REGISTRY.len(), 35);
    }

    #[test]
    fn the_served_set_matches_the_implemented_paths() {
        for kind in [
            "project.open",
            "task.start",
            "task.pause",
            "task.resume",
            "task.cancel",
            "connection.reconnect",
            "workspace.apply_patch",
            "validation.run",
            "artifact.build",
            "artifact.export",
            "settings.update_provider",
            "provider.test",
            "provider.execute",
            "agent.loop.run",
            "worker.task.claim",
            "android.construction.create",
            "android.toolchain.preflight",
            "android.requirements.evaluate",
            "android.synthesis.build",
            "android.project.scaffold",
            "decision.resolve",
            "preview.start",
            "preview.stop",
            "preview.promote",
            "worker.handoff.submit",
            "worker.handoff.acknowledge",
            "worker.reconcile",
            "worker.step",
            "conversation.continue",
            "task.submit_instruction",
        ] {
            assert!(
                disposition(kind).expect("registered").is_served(),
                "{kind} is served"
            );
        }
    }

    #[test]
    fn every_served_command_reaches_a_handler() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        for spec in COMMAND_REGISTRY {
            let Some(CommandDisposition::Served { handler }) = disposition(spec.kind) else {
                continue;
            };
            assert!(!handler.is_empty(), "{} names a handler", spec.kind);
            if !matches!(
                spec.kind,
                "worker.task.claim"
                    | "decision.resolve"
                    | "preview.start"
                    | "preview.stop"
                    | "preview.promote"
                    | "worker.handoff.submit"
                    | "worker.handoff.acknowledge"
                    | "worker.reconcile"
                    | "worker.step"
                    | "conversation.continue"
                    | "task.submit_instruction"
            ) {
                continue;
            }
            // An empty payload reaches the handler and is refused there, not
            // reported as an unserved command.
            match serve(&ledger, "project-a", spec.kind, &json!({})) {
                Ok(_) => panic!("{} served an empty payload", spec.kind),
                Err(error) => {
                    assert_ne!(error.code(), "NOT_SERVED", "{} has no handler", spec.kind)
                }
            }
        }
    }

    #[test]
    fn a_queued_task_is_claimed_once() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger
            .create_task("project-a", "task-1", "goal")
            .expect("task");
        let first = claim_worker_task(&ledger, &json!({ "taskId": "task-1", "workerId": "w-1" }))
            .expect("claim");
        assert_eq!(first["claimed"], true);
        assert_eq!(first["claim"]["workerId"], "w-1");
        assert_eq!(first["claim"]["projectId"], "project-a");
        assert!(first["claim"]["leaseEpoch"].as_u64().expect("epoch") > 0);

        let second = claim_worker_task(&ledger, &json!({ "taskId": "task-1", "workerId": "w-2" }))
            .expect("claim");
        assert_eq!(second["claimed"], false, "exactly one worker wins");
        assert_eq!(second["claim"], Value::Null);
        // The claim did not change the task's execution state.
        assert_eq!(
            ledger.task("task-1").expect("task").expect("present").state,
            nirman_domain::lifecycle::TaskExecutionState::Queued
        );
    }

    #[test]
    fn a_claim_without_identities_is_refused() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        assert!(matches!(
            claim_worker_task(&ledger, &json!({ "taskId": "task-1" })),
            Err(CoordinationError::Invalid {
                code: "MISSING_FIELD",
                ..
            })
        ));
        assert!(matches!(
            claim_worker_task(&ledger, &json!({ "taskId": "  ", "workerId": "w" })),
            Err(CoordinationError::Invalid { .. })
        ));
        assert!(matches!(
            claim_worker_task(&ledger, &json!({ "taskId": "missing", "workerId": "w" })),
            Err(CoordinationError::Ledger(LedgerError::TaskNotFound(_)))
        ));
    }
}
