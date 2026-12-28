//! `conversation.continue` and `task.submit_instruction`: the two commands that
//! carry the durable conversation forward (build spec §76.1, §82.1; technical
//! architecture §86.2, §86.5, §86.6).
//!
//! Both handlers read the durable conversation the control plane's
//! `ConversationStore` owns in the SQLite ledger and never reconstruct
//! continuation from a chat transcript (`CLAUSE.CONVERSATION.NO_TRANSCRIPT
//! _RECONSTRUCTION`). The Continue decision itself is not made here: it is
//! computed by `ConversationContinuationResolver`, which `nirman-context` owns
//! (TA §86.2), fed the aggregate rebuilt from the durable record and index
//! rows. This module supplies the resolver's documented decision inputs —
//! `expectedProjectRevision`, `Project.currentRevision`, the intervening-change
//! set, and the aggregate's revision, goal, requirement and decision indexes,
//! attachments, suggestions, and task lineage — and refuses the request before
//! any write when the durable state does not permit a resolution at all:
//!
//! - the conversation is missing, or belongs to another project;
//! - the conversation's durable lineage is not coherent (TA §86.2, §86.3);
//! - a requirement or decision proposal is still `PROPOSED`/`SUBMITTED`, so the
//!   conversation has not converged on what the work is (BS §82);
//! - a `USER_REQUIRED` rebase conflict is still pending, which no Continue path
//!   may cross until the user resolves it (BS §82.1);
//! - the revision base the caller resolved against has moved.
//!
//! What this build cannot yet read is stated rather than invented:
//!
//! - `Project.currentRevision` (TA §86.5: the `projectRevisionAfter` of the
//!   latest committed `ConstructionTransaction`) has no committed-transaction
//!   projection in this tree — `ConstructionTransactionManager` is still
//!   unimplemented (`nirman-control-plane` crate docs). The command therefore
//!   takes the current revision the caller observed from the project projection
//!   (`projectRevision`), and falls back to the conversation's durable
//!   `projectRevisionId` when the caller names none. Whichever revision was used
//!   is written into the immutable continuation record, so a later committed
//!   transaction projection refines the input without changing the record.
//! - The intervening-change classification (TA §86.5) is derived from the
//!   durable project event stream for the transaction identities, and from the
//!   caller's declared conflicting requirement and locked-decision identities
//!   for the conflict flags, because the `ChangeImpactReport` projection those
//!   flags belong to is likewise not committed in this build. An undeclared
//!   conflict is classified by `InterveningChanges::classify` as reconcilable,
//!   and the rebase it produces is recorded durably rather than applied
//!   silently.
//! - Proposal envelopes are not part of the aggregate handed to the resolver:
//!   they never change the revision-consistency verdict, and their settled or
//!   unsettled state is read from the durable proposal rows by the refusal
//!   above and by the store's own commit checks.

use nirman_context::{
    AttachmentDeletionStatus, ContinuationOutcome, Conversation, ConversationAttachment,
    ConversationContinuationResolver, ConversationDecisionIndex, ConversationMessage,
    ConversationRequirementIndex, ConversationSuggestion, ConversationTaskLink, InterveningChanges,
    MessageRole, RevisionConsistency, SuggestionStatus,
};
use nirman_control_plane::{
    ConversationContinuationCommit, ConversationOutcome, ConversationRecord,
    ConversationRevisionState, ConversationSnapshot, Ledger, LedgerError, TaskInstructionInput,
};
use serde_json::{Value, json};
use sha2::Digest;

use crate::orchestration::{
    CoordinationError, now_epoch_millis, now_epoch_seconds, optional_number, optional_text, text,
    text_list,
};

/// The durable event the continuation commit writes (BS §76.1 registry).
pub const CONTINUATION_EVENT: &str = "event.conversation_continue";

/// The durable event a recorded task instruction writes.
pub const INSTRUCTION_EVENT: &str = "event.task_submit_instruction";

/// The project events that represent a committed construction mutation.
///
/// They are the intervening transactions the Continue state machine inspects
/// (BS §82.1); conversation-owned events are deliberately absent, because a
/// conversation commit is not a construction transaction.
const MUTATION_EVENTS: [&str; 6] = [
    "tool.file.written",
    "tool.file.patched",
    "tool.command.executed",
    "tool.rollback",
    "android.workspace.created",
    "android.project.scaffold",
];

/// Serve `conversation.continue`: resolve the durable conversation against the
/// current project revision before any task is created (BS §82.1).
///
/// The outcome is the resolver's, not this handler's. `CONTINUE` and
/// `RECONCILE/REBASE` let execution proceed; `USER_REQUIRED` halts autonomous
/// work and records the conflict as pending until the user resolves it.
pub fn continue_conversation(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
) -> Result<Value, CoordinationError> {
    let conversation_id = text(payload, "conversationId")?;
    let record = load_conversation(ledger, project_id, conversation_id)?;
    if !ledger.conversation_is_coherent(conversation_id)? {
        return Err(CoordinationError::Conflict {
            code: "INCOHERENT_CONVERSATION",
            message: format!(
                "conversation '{conversation_id}' has no coherent durable lineage; its latest \
                 revision, rebase record, and task links disagree and must be repaired before it \
                 can continue"
            ),
        });
    }
    refuse_unsettled(ledger, conversation_id)?;
    if let Some(pending) = ledger.pending_conversation_rebase(conversation_id)? {
        return Err(CoordinationError::Conflict {
            code: "PENDING_USER_RESOLUTION",
            message: format!(
                "rebase {} records a revision conflict the user has not resolved; no Continue \
                 path proceeds until it is resolved",
                pending.record_id
            ),
        });
    }
    check_base(payload, &record)?;

    let aggregate = conversation_aggregate(ledger, &record)?;
    let current_revision = optional_text(payload, "projectRevision")
        .unwrap_or(record.expected_project_revision.as_str())
        .to_owned();
    let intervening = intervening_changes(ledger, project_id, conversation_id, payload)?;
    let record_id = format!("rebase-{conversation_id}-{}", now_epoch_millis());
    let decision = ConversationContinuationResolver::new().resolve(
        &aggregate,
        &current_revision,
        &intervening,
        record_id,
        nirman_artifacts::now_rfc3339(),
    );

    let commit = ConversationContinuationCommit {
        project_id: project_id.to_owned(),
        conversation_id: conversation_id.to_owned(),
        outcome: outcome(decision.outcome),
        revision_state: revision_state(decision.revision_state),
        expected_project_revision_before: decision.expected_project_revision_before.clone(),
        expected_project_revision_after: decision.expected_project_revision_after.clone(),
        conversation_revision_before: decision.conversation_revision_before,
        conversation_revision_after: decision.conversation_revision_after,
        rebase_record: decision.rebase_record.as_ref().map(rebase_record),
        reason: decision.reason.clone(),
        committed_at: now_epoch_seconds(),
    };
    let continuation = ledger.resolve_conversation_continuation(&commit)?;

    // The user's message for this continuation is committed against the
    // continuation's own durable event, so its `sourceEventId` names a record
    // that exists rather than one this handler predicted.
    let message = match optional_text(payload, "instruction") {
        Some(instruction) => Some(append_message(
            ledger,
            project_id,
            conversation_id,
            payload,
            instruction,
            &continuation.continuation_id,
        )?),
        None => None,
    };
    let committed = ledger.conversation(conversation_id)?.ok_or_else(|| {
        CoordinationError::Ledger(LedgerError::ConversationNotFound(
            conversation_id.to_owned(),
        ))
    })?;

    Ok(json!({
        "conversation": {
            "conversationId": committed.conversation_id,
            "projectId": committed.project_id,
            "conversationRevision": committed.conversation_revision,
            "expectedProjectRevision": committed.expected_project_revision,
            "projectRevisionId": committed.project_revision_id,
            "coherence": committed.coherence.as_str(),
        },
        "continuation": continuation,
        "outcome": decision.outcome.as_str(),
        "revisionState": decision.revision_state.as_str(),
        "mayContinue": decision.may_continue(),
        "conversationRevision": committed.conversation_revision,
        "message": message,
    }))
}

/// Serve `task.submit_instruction`: record a durable instruction message bound
/// to a task and its observed task revision (BS §76.1, §82.1).
///
/// The instruction is a conversation message and a durable instruction record;
/// it never advances `conversationRevision`, because only a committed Continue
/// resolution does. A task revision that moved under the caller is refused
/// rather than bound to work the user did not see (the triple revision
/// invariant, BS §82.1).
pub fn submit_instruction(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
) -> Result<Value, CoordinationError> {
    let task_id = text(payload, "taskId")?;
    let instruction = text(payload, "instruction")?;
    let task = ledger
        .task(task_id)?
        .ok_or_else(|| CoordinationError::Conflict {
            code: "UNKNOWN_TASK",
            message: format!("no task '{task_id}' exists in project '{project_id}'"),
        })?;
    if task.project_id != project_id {
        return Err(CoordinationError::Conflict {
            code: "UNKNOWN_TASK",
            message: format!("task '{task_id}' does not belong to project '{project_id}'"),
        });
    }
    if task.state.is_terminal() {
        return Err(CoordinationError::Conflict {
            code: "TASK_NOT_RUNNABLE",
            message: format!(
                "task '{task_id}' is {}; an instruction steers a task that can still run",
                task.state.as_str()
            ),
        });
    }
    let observed_revision = optional_number(payload, "taskRevision").unwrap_or(task.revision);
    if observed_revision != task.revision {
        return Err(CoordinationError::Conflict {
            code: "STALE_TASK_REVISION",
            message: format!(
                "the instruction was submitted against task revision {observed_revision}, but \
                 task '{task_id}' is at revision {}",
                task.revision
            ),
        });
    }

    let conversation_id = conversation_for_task(ledger, project_id, task_id, payload)?;
    let message_id = optional_text(payload, "messageId")
        .map(str::to_owned)
        .unwrap_or_else(|| format!("instruction-{task_id}-{}", now_epoch_millis()));
    let content_reference = content_reference(payload, "instruction", Some(instruction));
    let input = TaskInstructionInput {
        project_id: project_id.to_owned(),
        conversation_id: conversation_id.clone(),
        task_id: task_id.to_owned(),
        task_revision: observed_revision,
        message_id: message_id.clone(),
        content_reference: content_reference.clone(),
        role: optional_text(payload, "role").unwrap_or("USER").to_owned(),
        created_at: optional_text(payload, "createdAt")
            .map(str::to_owned)
            .unwrap_or_else(nirman_artifacts::now_rfc3339),
        now: now_epoch_seconds(),
    };
    let record = ledger.record_task_instruction(&input)?;
    let conversation = ledger.conversation(&conversation_id)?.ok_or_else(|| {
        CoordinationError::Ledger(LedgerError::ConversationNotFound(conversation_id.clone()))
    })?;

    Ok(json!({
        "instruction": record,
        "instructionId": record.instruction_id,
        "conversationId": conversation_id,
        "conversationRevision": conversation.conversation_revision,
        "taskId": task_id,
        "taskRevision": observed_revision,
        "messageId": message_id,
        "contentReference": content_reference,
        "task": {
            "taskId": task.task_id,
            "state": task.state.as_str(),
            "revision": task.revision,
        },
    }))
}

/// The durable conversation a task's instruction is recorded in.
///
/// A caller that names the conversation has it checked for project scope. A
/// caller that does not is answered from the durable task lineage: the
/// conversation that owns the task is the one its instruction belongs to. When
/// no conversation carries the task, the instruction is refused instead of
/// being attached to a conversation the task never appeared in.
fn conversation_for_task(
    ledger: &Ledger,
    project_id: &str,
    task_id: &str,
    payload: &Value,
) -> Result<String, CoordinationError> {
    if let Some(conversation_id) = optional_text(payload, "conversationId") {
        let record = load_conversation(ledger, project_id, conversation_id)?;
        return Ok(record.conversation_id);
    }
    for record in ledger.conversations_for_project(project_id)? {
        let links = ledger.conversation_task_links(&record.conversation_id)?;
        if links.iter().any(|link| link.task_id == task_id) {
            return Ok(record.conversation_id);
        }
    }
    Err(CoordinationError::Conflict {
        code: "UNKNOWN_CONVERSATION",
        message: format!(
            "no durable conversation carries task '{task_id}'; an instruction is conversation \
             lineage and needs the conversation that owns the task"
        ),
    })
}

/// Load one conversation of the command's project.
fn load_conversation(
    ledger: &Ledger,
    project_id: &str,
    conversation_id: &str,
) -> Result<ConversationRecord, CoordinationError> {
    let Some(record) = ledger.conversation(conversation_id)? else {
        return Err(CoordinationError::Conflict {
            code: "UNKNOWN_CONVERSATION",
            message: format!("no durable conversation '{conversation_id}' has been persisted"),
        });
    };
    if record.project_id != project_id {
        return Err(CoordinationError::Conflict {
            code: "UNKNOWN_CONVERSATION",
            message: format!(
                "conversation '{conversation_id}' does not belong to project '{project_id}'"
            ),
        });
    }
    Ok(record)
}

/// Refuse a continuation while a requirement or decision proposal is unsettled.
///
/// An unsettled proposal means the conversation has not converged on what the
/// work is: it waits on a `ConstraintRegistry` admission result, which the
/// conversation cannot supply for itself (BS §82).
fn refuse_unsettled(ledger: &Ledger, conversation_id: &str) -> Result<(), CoordinationError> {
    for proposal in ledger.conversation_proposals(conversation_id)? {
        if !proposal.is_unsettled() {
            continue;
        }
        let code = if proposal.kind == "requirement" {
            "UNSETTLED_REQUIREMENT"
        } else {
            "UNSETTLED_DECISION"
        };
        return Err(CoordinationError::Conflict {
            code,
            message: format!(
                "{} proposal '{}' is {} and awaits a ConstraintRegistry admission result; the \
                 conversation continues only once it is settled",
                proposal.kind, proposal.proposal_id, proposal.proposal_status
            ),
        });
    }
    Ok(())
}

/// Refuse a resolution against a revision base the conversation has left.
fn check_base(payload: &Value, record: &ConversationRecord) -> Result<(), CoordinationError> {
    if let Some(base) = optional_number(payload, "expectedConversationRevision")
        && base != record.conversation_revision
    {
        return Err(CoordinationError::Conflict {
            code: "STALE_CONVERSATION_REVISION",
            message: format!(
                "the request was resolved against conversationRevision {base}, but conversation \
                 '{}' is at revision {}",
                record.conversation_id, record.conversation_revision
            ),
        });
    }
    if let Some(base) = optional_text(payload, "expectedProjectRevision")
        && base != record.expected_project_revision
    {
        return Err(CoordinationError::Conflict {
            code: "STALE_PROJECT_REVISION",
            message: format!(
                "the request was resolved against expectedProjectRevision '{base}', but \
                 conversation '{}' is bound to '{}'",
                record.conversation_id, record.expected_project_revision
            ),
        });
    }
    Ok(())
}

/// The intervening-change set the Continue state machine inspects (BS §82.1).
///
/// The transaction identities are the durable construction mutations the
/// project recorded since the conversation's last commit; `changeReportIds`
/// are the durable `ChangeReportRecord` obligations committed with those
/// mutations (`ConstructionTransactionManager::commit`); the conflict flags
/// come from the conflicting requirement and locked-decision identities the
/// caller declares, since the `ChangeImpactReport` projection that owns them is
/// not committed in this build.
fn intervening_changes(
    ledger: &Ledger,
    project_id: &str,
    conversation_id: &str,
    payload: &Value,
) -> Result<InterveningChanges, CoordinationError> {
    let since = ledger
        .conversation_commits(conversation_id)?
        .last()
        .map(|commit| commit.recorded_at)
        .unwrap_or_default();
    let mut construction_transaction_ids = Vec::new();
    let mut change_report_ids = Vec::new();
    for event in ledger.events_after(project_id, 0)? {
        if event.recorded_at < since || !MUTATION_EVENTS.contains(&event.event_type.as_str()) {
            continue;
        }
        construction_transaction_ids.push(format!("{project_id}:{}", event.sequence));
        let Some(checkpoint) = event.payload.get("checkpointId").and_then(Value::as_str) else {
            continue;
        };
        let record = ledger
            .change_report_record(&format!("txn-{checkpoint}"))
            .map_err(|error| CoordinationError::Invalid {
                code: "CHANGE_REPORT_LOOKUP_FAILED",
                message: error.to_string(),
            })?;
        if let Some(record) = record
            && !change_report_ids.contains(&record.record_id)
        {
            change_report_ids.push(record.record_id);
        }
    }
    Ok(InterveningChanges {
        construction_transaction_ids,
        change_report_ids,
        conflicts_with_settled_requirements: !text_list(payload, "conflictingRequirementIds")
            .is_empty(),
        modifies_locked_decisions: !text_list(payload, "modifyingDecisionIds").is_empty(),
    })
}

/// The canonical aggregate rebuilt from the durable record and its index rows.
///
/// Nothing here is inferred from a transcript: every field is the stored
/// aggregate's own value or a row the store indexes beside it. Proposal
/// envelopes are the one omission, and they are read from their durable rows by
/// [`refuse_unsettled`] instead.
fn conversation_aggregate(
    ledger: &Ledger,
    record: &ConversationRecord,
) -> Result<Conversation, CoordinationError> {
    let messages = ledger
        .conversation_messages(&record.conversation_id)?
        .into_iter()
        .map(|message| ConversationMessage {
            message_id: message.message_id,
            conversation_id: message.conversation_id,
            sequence: message.sequence,
            role: message_role(&message.role),
            content_reference: message.content_reference,
            attachment_ids: message.attachment_ids,
            source_event_id: message.source_event_id,
            created_at: message.created_at,
        })
        .collect();
    let task_lineage = ledger
        .conversation_task_links(&record.conversation_id)?
        .into_iter()
        .map(|link| ConversationTaskLink {
            link_id: link.link_id,
            conversation_id: link.conversation_id,
            task_id: link.task_id,
            relationship: link.relationship,
            project_revision: link.project_revision,
            created_at: link.created_at,
        })
        .collect();
    Ok(Conversation {
        conversation_id: record.conversation_id.clone(),
        project_id: record.project_id.clone(),
        messages,
        attachments: attachments(&record.body),
        requirements: requirement_indexes(&record.body),
        requirement_proposals: Vec::new(),
        decisions: decision_indexes(&record.body),
        decision_proposals: Vec::new(),
        accepted_suggestions: suggestions(&record.body, "acceptedSuggestions"),
        rejected_suggestions: suggestions(&record.body, "rejectedSuggestions"),
        active_goal: record.active_goal.clone(),
        project_revision_id: record.project_revision_id.clone(),
        expected_project_revision: record.expected_project_revision.clone(),
        conversation_revision: record.conversation_revision,
        task_lineage,
        created_at: record.created_at.clone(),
        updated_at: record.updated_at.clone(),
    })
}

/// Persist one message of a continuation and return it as the aggregate stores
/// it.
fn append_message(
    ledger: &Ledger,
    project_id: &str,
    conversation_id: &str,
    payload: &Value,
    instruction: &str,
    continuation_id: &str,
) -> Result<Value, CoordinationError> {
    let record = load_conversation(ledger, project_id, conversation_id)?;
    let sequence = ledger
        .conversation_messages(conversation_id)?
        .iter()
        .map(|message| message.sequence)
        .max()
        .unwrap_or_default()
        + 1;
    let message_id = optional_text(payload, "messageId")
        .map(str::to_owned)
        .unwrap_or_else(|| format!("message-{conversation_id}-{sequence}"));
    let message = json!({
        "messageId": message_id,
        "conversationId": conversation_id,
        "sequence": sequence,
        "role": optional_text(payload, "role").unwrap_or("USER"),
        "contentReference": content_reference(payload, "instruction", Some(instruction)),
        "attachmentIds": [],
        "sourceEventId": continuation_event_id(ledger, project_id, continuation_id)?,
        "createdAt": optional_text(payload, "createdAt")
            .map(str::to_owned)
            .unwrap_or_else(nirman_artifacts::now_rfc3339),
    });
    let mut body = record.body.clone();
    let created_at = message["createdAt"].as_str().unwrap_or_default().to_owned();
    let Some(object) = body.as_object_mut() else {
        return Err(CoordinationError::Ledger(
            LedgerError::MalformedConversation(
                "the stored aggregate is not a conversation object".to_owned(),
            ),
        ));
    };
    match object
        .entry("messages")
        .or_insert_with(|| Value::Array(Vec::new()))
    {
        Value::Array(messages) => messages.push(message.clone()),
        _ => {
            return Err(CoordinationError::Ledger(
                LedgerError::MalformedConversation(
                    "the stored aggregate's messages are not a list".to_owned(),
                ),
            ));
        }
    }
    object.insert("updatedAt".to_owned(), Value::String(created_at));
    ledger.persist_conversation(&ConversationSnapshot {
        project_id: project_id.to_owned(),
        body,
        expected_conversation_revision: Some(record.conversation_revision),
    })?;
    Ok(message)
}

/// The `sourceEventId` the continuation commit wrote for `continuation_id`.
fn continuation_event_id(
    ledger: &Ledger,
    project_id: &str,
    continuation_id: &str,
) -> Result<String, CoordinationError> {
    for event in ledger.events_after(project_id, 0)? {
        if event.event_type == CONTINUATION_EVENT
            && event.payload.get("continuationId").and_then(Value::as_str) == Some(continuation_id)
        {
            // The same `<project>-<sequence>` identity the store uses for the
            // message a task instruction writes.
            return Ok(format!("{project_id}-{}", event.sequence));
        }
    }
    Err(CoordinationError::Invalid {
        code: "MISSING_CONTINUATION_EVENT",
        message: format!(
            "continuation '{continuation_id}' committed no {CONTINUATION_EVENT} event, so the \
             new message has no durable source event"
        ),
    })
}

/// The content reference of a message body.
///
/// A caller that names one has it used verbatim; otherwise the reference is
/// content-addressed over the text the caller submitted, so two different
/// instructions never share a reference.
fn content_reference(payload: &Value, prefix: &str, body: Option<&str>) -> String {
    if let Some(reference) = optional_text(payload, "contentReference") {
        return reference.to_owned();
    }
    let digest = sha2::Sha256::digest(body.unwrap_or_default().as_bytes());
    let mut hash = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hash, "{byte:02x}");
    }
    format!("{prefix}:sha256:{hash}")
}

/// The resolver outcome in the store's vocabulary.
fn outcome(outcome: ContinuationOutcome) -> ConversationOutcome {
    match outcome {
        ContinuationOutcome::Continue => ConversationOutcome::Continue,
        ContinuationOutcome::ReconcileRebase => ConversationOutcome::ReconcileRebase,
        ContinuationOutcome::UserRequired => ConversationOutcome::UserRequired,
    }
}

/// The resolver's revision consistency in the store's vocabulary.
fn revision_state(state: RevisionConsistency) -> ConversationRevisionState {
    match state {
        RevisionConsistency::Match => ConversationRevisionState::Match,
        RevisionConsistency::Mismatch => ConversationRevisionState::Mismatch,
        RevisionConsistency::Unresolvable => ConversationRevisionState::Unresolvable,
    }
}

/// The canonical `ConversationRebaseRecord` as the store persists it.
fn rebase_record(record: &nirman_context::ConversationRebaseRecord) -> Value {
    json!({
        "recordId": record.record_id,
        "conversationId": record.conversation_id,
        "fromProjectRevision": record.from_project_revision,
        "toProjectRevision": record.to_project_revision,
        "reason": record.reason,
        "affectedTaskIds": record.affected_task_ids,
        "conflictingRequirementIds": record.conflicting_requirement_ids,
        "resolution": record.resolution,
        "createdAt": record.created_at,
    })
}

/// The message role of a durable role token.
fn message_role(token: &str) -> MessageRole {
    match token {
        "ASSISTANT" => MessageRole::Assistant,
        "SYSTEM" => MessageRole::System,
        "TOOL" => MessageRole::Tool,
        _ => MessageRole::User,
    }
}

fn body_array<'a>(body: &'a Value, field: &str) -> &'a [Value] {
    body.get(field)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn body_text<'a>(value: &'a Value, field: &str) -> &'a str {
    value.get(field).and_then(Value::as_str).unwrap_or_default()
}

fn body_optional_text(value: &Value, field: &str) -> Option<String> {
    value.get(field).and_then(Value::as_str).map(str::to_owned)
}

fn body_list(value: &Value, field: &str) -> Vec<String> {
    body_array(value, field)
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn attachments(body: &Value) -> Vec<ConversationAttachment> {
    body_array(body, "attachments")
        .iter()
        .map(|attachment| ConversationAttachment {
            attachment_id: body_text(attachment, "attachmentId").to_owned(),
            content_hash: body_text(attachment, "contentHash").to_owned(),
            mime_type: body_text(attachment, "mimeType").to_owned(),
            size_bytes: attachment
                .get("sizeBytes")
                .and_then(Value::as_u64)
                .unwrap_or_default(),
            storage_owner: body_text(attachment, "storageOwner").to_owned(),
            privacy_classification: body_text(attachment, "privacyClassification").to_owned(),
            deletion_status: if body_text(attachment, "deletionStatus") == "DELETED" {
                AttachmentDeletionStatus::Deleted
            } else {
                AttachmentDeletionStatus::Active
            },
            project_isolation: body_text(attachment, "projectIsolation").to_owned(),
            provider_transmission_policy: body_text(attachment, "providerTransmissionPolicy")
                .to_owned(),
            revision_binding: body_text(attachment, "revisionBinding").to_owned(),
            created_at: body_text(attachment, "createdAt").to_owned(),
        })
        .collect()
}

fn requirement_indexes(body: &Value) -> Vec<ConversationRequirementIndex> {
    body_array(body, "requirements")
        .iter()
        .map(|index| ConversationRequirementIndex {
            requirement_id: body_text(index, "requirementId").to_owned(),
            source_message_id: body_text(index, "sourceMessageId").to_owned(),
            canonical_requirement_id: body_text(index, "canonicalRequirementId").to_owned(),
            status: body_text(index, "status").to_owned(),
        })
        .collect()
}

fn decision_indexes(body: &Value) -> Vec<ConversationDecisionIndex> {
    body_array(body, "decisions")
        .iter()
        .map(|index| ConversationDecisionIndex {
            decision_id: body_text(index, "decisionId").to_owned(),
            source_message_id: body_text(index, "sourceMessageId").to_owned(),
            canonical_decision_id: body_text(index, "canonicalDecisionId").to_owned(),
            locked: index
                .get("locked")
                .and_then(Value::as_bool)
                .unwrap_or_default(),
        })
        .collect()
}

fn suggestions(body: &Value, field: &str) -> Vec<ConversationSuggestion> {
    body_array(body, field)
        .iter()
        .map(|suggestion| ConversationSuggestion {
            suggestion_id: body_text(suggestion, "suggestionId").to_owned(),
            status: match body_text(suggestion, "status") {
                "ACCEPTED" => SuggestionStatus::Accepted,
                "REJECTED" => SuggestionStatus::Rejected,
                _ => SuggestionStatus::Proposed,
            },
            proposed_by: body_text(suggestion, "proposedBy").to_owned(),
            accepted_at: body_optional_text(suggestion, "acceptedAt"),
            rejected_at: body_optional_text(suggestion, "rejectedAt"),
            resulting_task_ids: body_list(suggestion, "resultingTaskIds"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_control_plane::{ConversationSnapshot, TaskScheduler};

    fn ledger_path(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join("nirman-supervisor-conversation-tests");
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join(format!("{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    /// A canonical `Conversation` aggregate carrying every documented field.
    fn aggregate(conversation_revision: u64, expected_project_revision: &str) -> Value {
        json!({
            "conversationId": "conv-1",
            "projectId": "p",
            "messages": [
                {
                    "messageId": "msg-1",
                    "conversationId": "conv-1",
                    "sequence": 1,
                    "role": "USER",
                    "contentReference": "content:1",
                    "attachmentIds": ["att-1"],
                    "sourceEventId": "p-1",
                    "createdAt": "2026-01-01T00:00:00Z"
                },
                {
                    "messageId": "msg-2",
                    "conversationId": "conv-1",
                    "sequence": 2,
                    "role": "ASSISTANT",
                    "contentReference": "content:2",
                    "attachmentIds": [],
                    "sourceEventId": "p-2",
                    "createdAt": "2026-01-01T00:01:00Z"
                }
            ],
            "attachments": [
                {
                    "attachmentId": "att-1",
                    "contentHash": "sha256:aaa",
                    "mimeType": "image/png",
                    "sizeBytes": 2048,
                    "storageOwner": "project",
                    "privacyClassification": "PROJECT_INTERNAL",
                    "deletionStatus": "ACTIVE",
                    "projectIsolation": "p",
                    "providerTransmissionPolicy": "governance:decision-1",
                    "revisionBinding": "rev-1",
                    "createdAt": "2026-01-01T00:00:00Z"
                }
            ],
            "requirements": [
                {
                    "requirementId": "req-1",
                    "sourceMessageId": "msg-1",
                    "canonicalRequirementId": "cr-1",
                    "status": "ADMITTED"
                }
            ],
            "requirementProposals": [
                {
                    "proposalId": "prop-req-1",
                    "proposedStatement": "support dark mode",
                    "proposedAcceptanceCriteria": ["theme switch persists"],
                    "proposalStatus": "ADMITTED",
                    "canonicalRequirementId": "cr-1",
                    "sourceMessageId": "msg-1",
                    "sourceEvidenceIds": ["ev-1"],
                    "proposedParentRequirementIds": [],
                    "proposedDerivationKinds": ["USER_REQUEST"],
                    "proposedBy": "Conversation",
                    "submittedAt": "2026-01-01T00:02:00Z",
                    "resolvedAt": "2026-01-01T00:03:00Z"
                }
            ],
            "decisions": [
                {
                    "decisionId": "dec-1",
                    "sourceMessageId": "msg-2",
                    "canonicalDecisionId": "cd-1",
                    "locked": true
                }
            ],
            "decisionProposals": [
                {
                    "proposalId": "prop-dec-1",
                    "proposedStatement": "use Compose",
                    "proposedRationale": "the user asked for native declarative UI",
                    "proposalStatus": "ADMITTED",
                    "canonicalDecisionId": "cd-1",
                    "sourceMessageId": "msg-2",
                    "sourceEvidenceIds": [],
                    "proposedSupersedesDecisionIds": [],
                    "proposedBy": "Conversation",
                    "submittedAt": "2026-01-01T00:04:00Z",
                    "resolvedAt": "2026-01-01T00:05:00Z"
                }
            ],
            "acceptedSuggestions": [
                {
                    "suggestionId": "sug-1",
                    "status": "ACCEPTED",
                    "proposedBy": "Assistant",
                    "acceptedAt": "2026-01-01T00:06:00Z",
                    "rejectedAt": null,
                    "resultingTaskIds": ["task-1"]
                }
            ],
            "rejectedSuggestions": [
                {
                    "suggestionId": "sug-2",
                    "status": "REJECTED",
                    "proposedBy": "Assistant",
                    "acceptedAt": null,
                    "rejectedAt": "2026-01-01T00:07:00Z",
                    "resultingTaskIds": []
                }
            ],
            "activeGoal": "ship a notes app",
            "projectRevisionId": expected_project_revision,
            "expectedProjectRevision": expected_project_revision,
            "conversationRevision": conversation_revision,
            "taskLineage": [
                {
                    "linkId": "link-1",
                    "conversationId": "conv-1",
                    "taskId": "task-1",
                    "relationship": "CREATED",
                    "projectRevision": expected_project_revision,
                    "createdAt": "2026-01-01T00:08:00Z"
                }
            ],
            "createdAt": "2026-01-01T00:00:00Z",
            "updatedAt": "2026-01-01T00:10:00Z"
        })
    }

    fn persist(ledger: &Ledger, body: Value) {
        ledger
            .persist_conversation(&ConversationSnapshot {
                project_id: "p".to_owned(),
                body,
                expected_conversation_revision: None,
            })
            .expect("persisted");
    }

    fn store(ledger: &Ledger) {
        persist(ledger, aggregate(3, "rev-1"));
    }

    // -------------------------------------------------------- continue success

    #[test]
    fn a_matching_conversation_continues_and_commits_one_record() {
        let path = ledger_path("continue-success");
        {
            let ledger = Ledger::open(&path).expect("ledger");
            store(&ledger);
            let result = continue_conversation(
                &ledger,
                "p",
                &json!({ "conversationId": "conv-1", "instruction": "add a deadline field" }),
            )
            .expect("continue");

            assert_eq!(result["outcome"], "CONTINUE");
            assert_eq!(result["revisionState"], "MATCH");
            assert_eq!(result["mayContinue"], true);
            assert_eq!(result["conversationRevision"], 3);
            assert_eq!(result["conversation"]["conversationRevision"], 3);
            assert_eq!(result["conversation"]["expectedProjectRevision"], "rev-1");
            assert_eq!(result["continuation"]["outcome"], "CONTINUE");
            assert_eq!(result["continuation"]["conversationRevisionAfter"], 3);
            assert_eq!(result["continuation"]["rebaseRecordId"], Value::Null);
            // The user's message is durable lineage of the continuation.
            assert_eq!(result["message"]["sequence"], 3);
            assert_eq!(result["message"]["role"], "USER");
            assert!(
                result["message"]["sourceEventId"]
                    .as_str()
                    .expect("source event")
                    .starts_with("p-"),
                "the message names the continuation event"
            );
        }

        // Reopening the ledger shows the committed continuation, the canonical
        // event, and the new message.
        let ledger = Ledger::open(&path).expect("reopen");
        let continuations = ledger
            .conversation_continuations("conv-1")
            .expect("continuations");
        assert_eq!(continuations.len(), 1);
        assert_eq!(continuations[0].outcome, "CONTINUE");
        assert_eq!(continuations[0].conversation_revision_after, 3);
        let events: Vec<String> = ledger
            .events_after("p", 0)
            .expect("events")
            .into_iter()
            .map(|event| event.event_type)
            .collect();
        assert!(events.contains(&CONTINUATION_EVENT.to_owned()));
        let messages = ledger.conversation_messages("conv-1").expect("messages");
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[2].sequence, 3);
        assert!(ledger.conversation_is_coherent("conv-1").expect("coherent"));
    }

    #[test]
    fn a_mismatched_revision_rebases_and_advances_both_revisions() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        store(&ledger);
        let result = continue_conversation(
            &ledger,
            "p",
            &json!({ "conversationId": "conv-1", "projectRevision": "rev-2" }),
        )
        .expect("continue");
        assert_eq!(result["outcome"], "RECONCILE/REBASE");
        assert_eq!(result["revisionState"], "MISMATCH");
        assert_eq!(result["mayContinue"], true);
        assert_eq!(result["conversationRevision"], 4);
        assert_eq!(result["conversation"]["expectedProjectRevision"], "rev-2");
        assert!(
            result["continuation"]["rebaseRecordId"]
                .as_str()
                .expect("rebase record")
                .starts_with("rebase-conv-1-"),
            "the rebase record is durable identity"
        );
        let commits = ledger.conversation_commits("conv-1").expect("commits");
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].conversation_revision, 4);
        assert_eq!(commits[0].expected_project_revision, "rev-2");
        assert!(ledger.conversation_is_coherent("conv-1").expect("coherent"));
    }

    #[test]
    fn a_declared_conflict_halts_for_user_resolution() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        store(&ledger);
        let result = continue_conversation(
            &ledger,
            "p",
            &json!({
                "conversationId": "conv-1",
                "projectRevision": "rev-2",
                "conflictingRequirementIds": ["cr-1"],
            }),
        )
        .expect("continue");
        assert_eq!(result["outcome"], "USER_REQUIRED");
        assert_eq!(result["revisionState"], "UNRESOLVABLE");
        assert_eq!(result["mayContinue"], false);
        assert_eq!(result["conversationRevision"], 3, "nothing advanced");
        assert_eq!(result["conversation"]["expectedProjectRevision"], "rev-1");
        let pending = ledger
            .pending_conversation_rebase("conv-1")
            .expect("pending")
            .expect("a conflict is recorded as pending");
        assert_eq!(pending.resolution, None);

        // A second Continue cannot cross the pending conflict.
        let refused = continue_conversation(&ledger, "p", &json!({ "conversationId": "conv-1" }))
            .expect_err("refused");
        assert_eq!(refused.code(), "PENDING_USER_RESOLUTION");
    }

    // ------------------------------------------------------------ refusals

    #[test]
    fn a_missing_conversation_is_refused() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        let refused = continue_conversation(&ledger, "p", &json!({ "conversationId": "conv-1" }))
            .expect_err("refused");
        assert_eq!(refused.code(), "UNKNOWN_CONVERSATION");
        assert!(
            ledger
                .conversation_continuations("conv-1")
                .expect("none")
                .is_empty()
        );
    }

    #[test]
    fn a_conversation_of_another_project_is_refused() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        store(&ledger);
        let refused =
            continue_conversation(&ledger, "other", &json!({ "conversationId": "conv-1" }))
                .expect_err("refused");
        assert_eq!(refused.code(), "UNKNOWN_CONVERSATION");
    }

    #[test]
    fn an_incoherent_conversation_is_refused() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        let mut body = aggregate(3, "rev-1");
        // A message that belongs to another conversation is an incoherent
        // aggregate, and the store records it as such (TA §86.2).
        body["messages"][1]["conversationId"] = json!("conv-other");
        persist(&ledger, body);
        assert_eq!(
            ledger
                .conversation("conv-1")
                .expect("read")
                .expect("present")
                .coherence,
            nirman_control_plane::ConversationCoherence::Incoherent
        );
        let refused = continue_conversation(&ledger, "p", &json!({ "conversationId": "conv-1" }))
            .expect_err("refused");
        assert_eq!(refused.code(), "INCOHERENT_CONVERSATION");
    }

    #[test]
    fn an_unsettled_requirement_blocks_continuation() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        let mut body = aggregate(3, "rev-1");
        body["requirementProposals"][0]["proposalStatus"] = json!("PROPOSED");
        body["requirementProposals"][0]["canonicalRequirementId"] = Value::Null;
        persist(&ledger, body);
        let refused = continue_conversation(&ledger, "p", &json!({ "conversationId": "conv-1" }))
            .expect_err("refused");
        assert_eq!(refused.code(), "UNSETTLED_REQUIREMENT");
        assert!(
            ledger
                .conversation_continuations("conv-1")
                .expect("none")
                .is_empty()
        );
    }

    #[test]
    fn an_unsettled_decision_blocks_continuation() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        let mut body = aggregate(3, "rev-1");
        body["decisionProposals"][0]["proposalStatus"] = json!("SUBMITTED");
        body["decisionProposals"][0]["canonicalDecisionId"] = Value::Null;
        persist(&ledger, body);
        let refused = continue_conversation(&ledger, "p", &json!({ "conversationId": "conv-1" }))
            .expect_err("refused");
        assert_eq!(refused.code(), "UNSETTLED_DECISION");
    }

    #[test]
    fn a_stale_revision_base_is_refused() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        store(&ledger);
        let refused = continue_conversation(
            &ledger,
            "p",
            &json!({ "conversationId": "conv-1", "expectedConversationRevision": 2 }),
        )
        .expect_err("stale conversation revision");
        assert_eq!(refused.code(), "STALE_CONVERSATION_REVISION");

        let refused = continue_conversation(
            &ledger,
            "p",
            &json!({ "conversationId": "conv-1", "expectedProjectRevision": "rev-0" }),
        )
        .expect_err("stale project revision");
        assert_eq!(refused.code(), "STALE_PROJECT_REVISION");
        assert!(
            ledger
                .conversation_continuations("conv-1")
                .expect("none")
                .is_empty(),
            "a refused base writes no continuation"
        );
    }

    // ---------------------------------------------------- task instruction

    fn task_with_conversation(ledger: &Ledger) {
        TaskScheduler::new(ledger)
            .start("p", "task-1", "build a notes app")
            .expect("task");
        store(ledger);
    }

    #[test]
    fn an_instruction_is_bound_to_the_task_and_survives_a_reopen() {
        let path = ledger_path("instruction");
        {
            let ledger = Ledger::open(&path).expect("ledger");
            task_with_conversation(&ledger);
            let task_revision = ledger
                .task("task-1")
                .expect("task")
                .expect("present")
                .revision;
            let result = submit_instruction(
                &ledger,
                "p",
                &json!({
                    "taskId": "task-1",
                    "instruction": "use a Material theme",
                    "messageId": "instruction-1",
                }),
            )
            .expect("instruction");
            assert_eq!(result["taskId"], "task-1");
            assert_eq!(result["taskRevision"], task_revision);
            assert_eq!(result["messageId"], "instruction-1");
            assert_eq!(result["conversationId"], "conv-1");
            assert_eq!(
                result["conversationRevision"], 3,
                "an instruction advances nothing"
            );
            assert_eq!(result["instruction"]["taskId"], "task-1");
            assert_eq!(result["instruction"]["taskRevision"], task_revision);
            assert!(
                result["contentReference"]
                    .as_str()
                    .expect("reference")
                    .starts_with("instruction:sha256:"),
                "the reference is content-addressed"
            );
        }

        let ledger = Ledger::open(&path).expect("reopen");
        let instructions = ledger
            .conversation_instructions_for_task("task-1")
            .expect("instructions");
        assert_eq!(instructions.len(), 1);
        assert_eq!(instructions[0].message_id, "instruction-1");
        assert_eq!(instructions[0].conversation_id, "conv-1");
        let messages = ledger.conversation_messages("conv-1").expect("messages");
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[2].role, "USER");
        let events: Vec<String> = ledger
            .events_after("p", 0)
            .expect("events")
            .into_iter()
            .map(|event| event.event_type)
            .collect();
        assert!(events.contains(&INSTRUCTION_EVENT.to_owned()));
    }

    #[test]
    fn an_instruction_against_a_moved_task_revision_is_refused() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        task_with_conversation(&ledger);
        let refused = submit_instruction(
            &ledger,
            "p",
            &json!({ "taskId": "task-1", "instruction": "steer", "taskRevision": 99 }),
        )
        .expect_err("stale task revision");
        assert_eq!(refused.code(), "STALE_TASK_REVISION");
        assert!(
            ledger
                .conversation_instructions_for_task("task-1")
                .expect("none")
                .is_empty(),
            "a refused instruction writes nothing"
        );
    }

    #[test]
    fn an_instruction_for_an_unknown_task_is_refused() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        store(&ledger);
        let refused = submit_instruction(
            &ledger,
            "p",
            &json!({ "taskId": "missing", "instruction": "steer" }),
        )
        .expect_err("unknown task");
        assert_eq!(refused.code(), "UNKNOWN_TASK");
    }

    #[test]
    fn an_instruction_for_a_finished_task_is_refused() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        task_with_conversation(&ledger);
        let scheduler = TaskScheduler::new(&ledger);
        scheduler.cancel("task-1").expect("cancel");
        let refused = submit_instruction(
            &ledger,
            "p",
            &json!({ "taskId": "task-1", "instruction": "steer" }),
        )
        .expect_err("terminal task");
        assert_eq!(refused.code(), "TASK_NOT_RUNNABLE");
    }

    #[test]
    fn an_instruction_without_a_conversation_for_the_task_is_refused() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        TaskScheduler::new(&ledger)
            .start("p", "task-9", "unrelated work")
            .expect("task");
        store(&ledger);
        let refused = submit_instruction(
            &ledger,
            "p",
            &json!({ "taskId": "task-9", "instruction": "steer" }),
        )
        .expect_err("no conversation carries the task");
        assert_eq!(refused.code(), "UNKNOWN_CONVERSATION");
    }

    #[test]
    fn an_instruction_needs_its_text() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        task_with_conversation(&ledger);
        let refused = submit_instruction(&ledger, "p", &json!({ "taskId": "task-1" }))
            .expect_err("missing instruction");
        assert_eq!(refused.code(), "MISSING_FIELD");
    }
}
