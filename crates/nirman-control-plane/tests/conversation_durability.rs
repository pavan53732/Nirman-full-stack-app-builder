//! Durable conversation persistence (BS §82; TA §86).
//!
//! These tests prove the four things the store must guarantee: a reopened
//! ledger restores an identical aggregate with every canonical field, a
//! continuation is refused when the conversation is not coherent or when a
//! proposal or rebase conflict is unsettled, a continuation commits atomically
//! and is refused when its decision is stale, and a task instruction is bound
//! to a task revision that must still be current.

use nirman_control_plane::{
    ConversationCoherence, ConversationContinuationCommit, ConversationOutcome,
    ConversationProposalKind, ConversationRevisionState, ConversationSnapshot, Ledger, LedgerError,
    TaskInstructionInput, TaskScheduler,
};

fn temp_db(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("nirman-conversation-tests");
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir.join(format!("{name}-{}.db", std::process::id()))
}

/// A canonical `Conversation` aggregate carrying every documented field.
fn aggregate(conversation_revision: u64, expected_project_revision: &str) -> serde_json::Value {
    serde_json::json!({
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
                "sourceEventId": "p:1",
                "createdAt": "2026-01-01T00:00:00Z"
            },
            {
                "messageId": "msg-2",
                "conversationId": "conv-1",
                "sequence": 2,
                "role": "ASSISTANT",
                "contentReference": "content:2",
                "attachmentIds": [],
                "sourceEventId": "p:2",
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

fn snapshot(body: serde_json::Value, expected: Option<u64>) -> ConversationSnapshot {
    ConversationSnapshot {
        project_id: "p".to_owned(),
        body,
        expected_conversation_revision: expected,
    }
}

fn continuation(
    outcome: ConversationOutcome,
    state: ConversationRevisionState,
    before: &str,
    after: &str,
    revision_before: u64,
    revision_after: u64,
    rebase: Option<serde_json::Value>,
) -> ConversationContinuationCommit {
    ConversationContinuationCommit {
        project_id: "p".to_owned(),
        conversation_id: "conv-1".to_owned(),
        outcome,
        revision_state: state,
        expected_project_revision_before: before.to_owned(),
        expected_project_revision_after: after.to_owned(),
        conversation_revision_before: revision_before,
        conversation_revision_after: revision_after,
        rebase_record: rebase,
        reason: "test: resolved from durable state".to_owned(),
        committed_at: 1_000,
    }
}

fn rebase_record(from: &str, to: &str, pending: bool) -> serde_json::Value {
    serde_json::json!({
        "recordId": "rebase-1",
        "conversationId": "conv-1",
        "fromProjectRevision": from,
        "toProjectRevision": to,
        "reason": "non-conflicting intervening changes",
        "affectedTaskIds": ["task-1"],
        "conflictingRequirementIds": [],
        "resolution": if pending { serde_json::Value::Null } else { serde_json::json!("rebased") },
        "createdAt": "2026-01-01T00:11:00Z"
    })
}

// ------------------------------------------------------- reopen durability

#[test]
fn a_reopened_ledger_restores_an_identical_conversation() {
    let path = temp_db("round-trip");
    let _ = std::fs::remove_file(&path);
    let body = aggregate(3, "rev-1");
    {
        let ledger = Ledger::open(&path).expect("open");
        let stored = ledger
            .persist_conversation(&snapshot(body.clone(), None))
            .expect("persist");
        assert_eq!(stored.conversation_id, "conv-1");
        assert_eq!(stored.project_id, "p");
        assert_eq!(stored.project_revision_id, "rev-1");
        assert_eq!(stored.expected_project_revision, "rev-1");
        assert_eq!(stored.conversation_revision, 3);
        assert_eq!(stored.active_goal.as_deref(), Some("ship a notes app"));
        assert_eq!(stored.coherence, ConversationCoherence::Coherent);
        assert_eq!(stored.message_count, 2);
        assert_eq!(stored.body, body);
    }

    let ledger = Ledger::open(&path).expect("reopen");
    let restored = ledger
        .conversation("conv-1")
        .expect("read")
        .expect("survived the restart");
    assert_eq!(
        restored.body, body,
        "every canonical field round-trips through the reopen"
    );
    assert_eq!(restored.conversation_revision, 3);
    assert_eq!(restored.expected_project_revision, "rev-1");

    // The owned records are durable in their own tables too.
    let messages = ledger.conversation_messages("conv-1").expect("messages");
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].message_id, "msg-1");
    assert_eq!(messages[0].role, "USER");
    assert_eq!(messages[0].attachment_ids, ["att-1"]);
    assert_eq!(messages[0].source_event_id, "p:1");
    assert_eq!(messages[1].sequence, 2);

    let proposals = ledger.conversation_proposals("conv-1").expect("proposals");
    assert_eq!(proposals.len(), 2);
    assert_eq!(
        proposals[0].kind,
        ConversationProposalKind::Decision.as_str()
    );
    assert_eq!(proposals[0].canonical_id.as_deref(), Some("cd-1"));
    assert_eq!(
        proposals[1].kind,
        ConversationProposalKind::Requirement.as_str()
    );
    assert_eq!(proposals[1].canonical_id.as_deref(), Some("cr-1"));
    assert!(!proposals[0].is_unsettled());

    let links = ledger.conversation_task_links("conv-1").expect("links");
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].task_id, "task-1");
    assert_eq!(links[0].relationship, "CREATED");
    assert_eq!(
        ledger
            .conversations_for_project("p")
            .expect("project list")
            .len(),
        1
    );
    assert!(ledger.conversation_is_coherent("conv-1").expect("coherent"));

    let events = ledger.events_after("p", 0).expect("events");
    assert_eq!(events[0].event_type, "conversation.persisted");
    assert_eq!(events[0].payload["conversationRevision"], 3);
    assert_eq!(events[0].payload["messageCount"], 2);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_write_may_not_move_the_aggregate_backwards() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    ledger
        .persist_conversation(&snapshot(aggregate(3, "rev-1"), None))
        .expect("persist");

    let error = ledger
        .persist_conversation(&snapshot(aggregate(4, "rev-2"), Some(2)))
        .expect_err("the caller worked from a retired revision");
    assert!(
        matches!(
            error,
            LedgerError::ConversationRevisionConflict {
                expected: Some(2),
                observed: 3,
                ..
            }
        ),
        "{error:?}"
    );

    let error = ledger
        .persist_conversation(&snapshot(aggregate(2, "rev-1"), None))
        .expect_err("an older aggregate never replaces a newer one");
    assert!(
        matches!(error, LedgerError::ConversationRevisionConflict { .. }),
        "{error:?}"
    );
    assert_eq!(
        ledger
            .conversation("conv-1")
            .expect("read")
            .expect("exists")
            .conversation_revision,
        3
    );
}

// ------------------------------------------------------------ refusals

#[test]
fn an_incoherent_aggregate_is_recorded_and_blocks_continuation() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let mut body = aggregate(1, "rev-1");
    // A proposal that claims a canonical identity without admission contradicts
    // the aggregate (BS §82).
    body["decisionProposals"][0]["proposalStatus"] = serde_json::json!("PROPOSED");
    let stored = ledger
        .persist_conversation(&snapshot(body, None))
        .expect("an incoherent aggregate is stored, not silently repaired");
    assert_eq!(stored.coherence, ConversationCoherence::Incoherent);
    assert!(!ledger.conversation_is_coherent("conv-1").expect("coherent"));

    let error = ledger
        .resolve_conversation_continuation(&continuation(
            ConversationOutcome::Continue,
            ConversationRevisionState::Match,
            "rev-1",
            "rev-1",
            1,
            1,
            None,
        ))
        .expect_err("an incoherent conversation cannot continue");
    assert!(
        matches!(error, LedgerError::ConversationIncoherent { .. }),
        "{error:?}"
    );
    let events = ledger.events_after("p", 0).expect("events");
    let refusal = events
        .iter()
        .find(|event| event.event_type == "conversation.continuation_refused")
        .expect("the refusal is durable");
    assert_eq!(refusal.payload["code"], "INCOHERENT_CONVERSATION");
    assert!(
        ledger
            .conversation_continuations("conv-1")
            .expect("continuations")
            .is_empty()
    );
}

#[test]
fn an_unsettled_proposal_refuses_continuation() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let mut body = aggregate(1, "rev-1");
    body["requirementProposals"][0]["proposalStatus"] = serde_json::json!("SUBMITTED");
    body["requirementProposals"][0]["canonicalRequirementId"] = serde_json::Value::Null;
    ledger
        .persist_conversation(&snapshot(body, None))
        .expect("persist");

    let error = ledger
        .resolve_conversation_continuation(&continuation(
            ConversationOutcome::Continue,
            ConversationRevisionState::Match,
            "rev-1",
            "rev-1",
            1,
            1,
            None,
        ))
        .expect_err("a submitted requirement is not settled");
    assert!(
        matches!(
            error,
            LedgerError::ConversationUnsettledProposal {
                ref kind,
                ref proposal_id,
                ..
            } if kind == "requirement" && proposal_id == "prop-req-1"
        ),
        "{error:?}"
    );
    let events = ledger.events_after("p", 0).expect("events");
    let refusal = events
        .iter()
        .find(|event| event.event_type == "conversation.continuation_refused")
        .expect("refusal event");
    assert_eq!(refusal.payload["code"], "UNSETTLED_PROPOSAL");
}

#[test]
fn a_pending_user_resolution_blocks_continuation_until_it_is_resolved() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    ledger
        .persist_conversation(&snapshot(aggregate(1, "rev-1"), None))
        .expect("persist");

    // A conflicting mismatch halts for the user and records the pending rebase.
    let halted = ledger
        .resolve_conversation_continuation(&continuation(
            ConversationOutcome::UserRequired,
            ConversationRevisionState::Unresolvable,
            "rev-1",
            "rev-1",
            1,
            1,
            Some(rebase_record("rev-1", "rev-2", true)),
        ))
        .expect("USER_REQUIRED is committed");
    assert_eq!(halted.outcome, "USER_REQUIRED");
    let pending = ledger
        .pending_conversation_rebase("conv-1")
        .expect("pending")
        .expect("a pending conflict");
    assert_eq!(pending.record_id, "rebase-1");
    assert!(pending.is_pending());
    // The aggregate did not advance (BS §82.1).
    assert_eq!(
        ledger
            .conversation("conv-1")
            .expect("read")
            .expect("exists")
            .expected_project_revision,
        "rev-1"
    );

    let error = ledger
        .resolve_conversation_continuation(&continuation(
            ConversationOutcome::ReconcileRebase,
            ConversationRevisionState::Mismatch,
            "rev-1",
            "rev-2",
            1,
            2,
            Some(serde_json::json!({
                "recordId": "rebase-2",
                "conversationId": "conv-1",
                "fromProjectRevision": "rev-1",
                "toProjectRevision": "rev-2",
                "reason": "retry",
                "affectedTaskIds": [],
                "conflictingRequirementIds": [],
                "resolution": "rebased",
                "createdAt": "2026-01-01T00:12:00Z"
            })),
        ))
        .expect_err("a pending conflict blocks every Continue path");
    assert!(
        matches!(
            error,
            LedgerError::ConversationPendingUserResolution { ref record_id, .. }
                if record_id == "rebase-1"
        ),
        "{error:?}"
    );

    // The user's answer clears the block; the next Continue may then rebase.
    let resolved = ledger
        .resolve_conversation_rebase("rebase-1", "keep the new theming engine")
        .expect("resolve");
    assert!(!resolved.is_pending());
    assert!(
        ledger
            .pending_conversation_rebase("conv-1")
            .expect("pending")
            .is_none()
    );
    let rebased = ledger
        .resolve_conversation_continuation(&continuation(
            ConversationOutcome::ReconcileRebase,
            ConversationRevisionState::Mismatch,
            "rev-1",
            "rev-2",
            1,
            2,
            Some(serde_json::json!({
                "recordId": "rebase-2",
                "conversationId": "conv-1",
                "fromProjectRevision": "rev-1",
                "toProjectRevision": "rev-2",
                "reason": "reconciled after resolution",
                "affectedTaskIds": [],
                "conflictingRequirementIds": [],
                "resolution": "rebased",
                "createdAt": "2026-01-01T00:13:00Z"
            })),
        ))
        .expect("a resolved conversation rebases");
    assert_eq!(rebased.outcome, "RECONCILE/REBASE");
    assert!(!rebased.reason.is_empty());
}

#[test]
fn a_stale_continuation_decision_is_refused() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    ledger
        .persist_conversation(&snapshot(aggregate(3, "rev-1"), None))
        .expect("persist");

    let mut stale = continuation(
        ConversationOutcome::ReconcileRebase,
        ConversationRevisionState::Mismatch,
        "rev-1",
        "rev-2",
        2,
        3,
        Some(rebase_record("rev-1", "rev-2", false)),
    );
    let error = ledger
        .resolve_conversation_continuation(&stale)
        .expect_err("the decision reasoned about revision 2");
    assert!(
        matches!(error, LedgerError::ConversationStaleDecision { .. }),
        "{error:?}"
    );
    assert!(
        ledger
            .conversation_rebase_records("conv-1")
            .expect("rebases")
            .is_empty()
    );

    stale.conversation_revision_before = 3;
    stale.conversation_revision_after = 4;
    let committed = ledger
        .resolve_conversation_continuation(&stale)
        .expect("the current decision commits");
    assert_eq!(committed.conversation_revision_before, 3);
    assert_eq!(committed.conversation_revision_after, 4);

    // Replaying the same decision is now stale, not a second rebase.
    let error = ledger
        .resolve_conversation_continuation(&stale)
        .expect_err("a replayed decision is stale");
    assert!(
        matches!(error, LedgerError::ConversationStaleDecision { .. }),
        "{error:?}"
    );
    assert_eq!(
        ledger
            .conversation_rebase_records("conv-1")
            .expect("rebases")
            .len(),
        1
    );
}

// ------------------------------------------------- continuation commits

#[test]
fn a_rebase_commits_the_aggregate_record_commit_and_decision_together() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    ledger
        .persist_conversation(&snapshot(aggregate(1, "rev-1"), None))
        .expect("persist");

    let committed = ledger
        .resolve_conversation_continuation(&continuation(
            ConversationOutcome::ReconcileRebase,
            ConversationRevisionState::Mismatch,
            "rev-1",
            "rev-2",
            1,
            2,
            Some(rebase_record("rev-1", "rev-2", false)),
        ))
        .expect("rebase commits");
    assert_eq!(committed.outcome, "RECONCILE/REBASE");
    assert_eq!(committed.revision_state, "MISMATCH");
    assert_eq!(committed.expected_project_revision_after, "rev-2");
    assert_eq!(committed.rebase_record_id.as_deref(), Some("rebase-1"));

    let stored = ledger
        .conversation("conv-1")
        .expect("read")
        .expect("exists");
    assert_eq!(stored.expected_project_revision, "rev-2");
    assert_eq!(stored.project_revision_id, "rev-2");
    assert_eq!(stored.conversation_revision, 2);
    assert_eq!(stored.body["conversationRevision"], 2);
    assert_eq!(stored.body["expectedProjectRevision"], "rev-2");

    let rebases = ledger
        .conversation_rebase_records("conv-1")
        .expect("rebases");
    assert_eq!(rebases.len(), 1);
    assert_eq!(rebases[0].from_project_revision, "rev-1");
    assert_eq!(rebases[0].to_project_revision, "rev-2");
    assert_eq!(
        rebases[0].resolution.as_deref(),
        Some("rebased"),
        "the store persists the resolver's own rebase record"
    );

    let commits = ledger.conversation_commits("conv-1").expect("commits");
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].conversation_revision, 2);
    assert_eq!(commits[0].expected_project_revision, "rev-2");
    assert_eq!(commits[0].rebase_record_id.as_deref(), Some("rebase-1"));
    assert_eq!(commits[0].task_link_ids, ["link-1"]);
    assert!(ledger.conversation_is_coherent("conv-1").expect("coherent"));

    let continuations = ledger
        .conversation_continuations("conv-1")
        .expect("continuations");
    assert_eq!(continuations.len(), 1);
    assert_eq!(continuations[0].outcome, "RECONCILE/REBASE");

    let events = ledger.events_after("p", 0).expect("events");
    let continuation_event = events
        .iter()
        .find(|event| event.event_type == "event.conversation_continue")
        .expect("conversation_continue event");
    assert_eq!(continuation_event.payload["outcome"], "RECONCILE/REBASE");
    assert_eq!(continuation_event.payload["conversationRevisionAfter"], 2);
    assert_eq!(continuation_event.payload["rebaseRecordId"], "rebase-1");
}

#[test]
fn a_continue_outcome_advances_nothing_and_an_inconsistent_one_is_refused() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    ledger
        .persist_conversation(&snapshot(aggregate(1, "rev-1"), None))
        .expect("persist");

    // A CONTINUE outcome writes no rebase record and advances no revision.
    let continued = ledger
        .resolve_conversation_continuation(&continuation(
            ConversationOutcome::Continue,
            ConversationRevisionState::Match,
            "rev-1",
            "rev-1",
            1,
            1,
            None,
        ))
        .expect("continue commits");
    assert_eq!(continued.outcome, "CONTINUE");
    assert!(continued.rebase_record_id.is_none());
    assert_eq!(
        ledger
            .conversation("conv-1")
            .expect("read")
            .expect("exists")
            .conversation_revision,
        1
    );
    assert!(
        ledger
            .conversation_rebase_records("conv-1")
            .expect("rebases")
            .is_empty()
    );
    assert!(
        ledger
            .conversation_commits("conv-1")
            .expect("commits")
            .is_empty()
    );

    // A CONTINUE that claims to advance the revision contradicts §82.1.
    let error = ledger
        .resolve_conversation_continuation(&continuation(
            ConversationOutcome::Continue,
            ConversationRevisionState::Match,
            "rev-1",
            "rev-2",
            1,
            2,
            None,
        ))
        .expect_err("CONTINUE advances nothing");
    assert!(
        matches!(error, LedgerError::ConversationIncoherent { .. }),
        "{error:?}"
    );
}

// ------------------------------------------------------- task instructions

fn instruction(revision: u64, message: &str) -> TaskInstructionInput {
    TaskInstructionInput {
        project_id: "p".to_owned(),
        conversation_id: "conv-1".to_owned(),
        task_id: "task-1".to_owned(),
        task_revision: revision,
        message_id: message.to_owned(),
        content_reference: format!("content:{message}"),
        role: "USER".to_owned(),
        created_at: "2026-01-02T00:00:00Z".to_owned(),
        now: 2_000,
    }
}

fn task_at_revision(ledger: &Ledger) -> u64 {
    TaskScheduler::new(ledger)
        .start("p", "task-1", "ship a notes app")
        .expect("task");
    ledger
        .task("task-1")
        .expect("read")
        .expect("exists")
        .revision
}

#[test]
fn a_task_instruction_is_durable_and_bound_to_its_task_revision() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    ledger
        .persist_conversation(&snapshot(aggregate(1, "rev-1"), None))
        .expect("persist");
    let revision = task_at_revision(&ledger);
    assert_eq!(revision, 4);

    // A stale revision is refused: the instruction may not bind to work the
    // user did not see (BS §82.1).
    let error = ledger
        .record_task_instruction(&instruction(revision - 1, "msg-instr"))
        .expect_err("a moved task revision is refused");
    assert!(
        matches!(
            error,
            LedgerError::StaleTaskRevision {
                expected: 3,
                observed: 4,
                ..
            }
        ),
        "{error:?}"
    );
    assert!(
        ledger
            .conversation_instructions_for_task("task-1")
            .expect("instructions")
            .is_empty()
    );

    let recorded = ledger
        .record_task_instruction(&instruction(revision, "msg-instr"))
        .expect("the current revision accepts the instruction");
    assert_eq!(recorded.task_id, "task-1");
    assert_eq!(recorded.task_revision, 4);
    assert_eq!(recorded.message_id, "msg-instr");
    assert_eq!(recorded.body["role"], "USER");
    assert_eq!(
        recorded.body["sequence"], 3,
        "appended after the two messages"
    );

    // The message is part of the aggregate and of the message index.
    let stored = ledger
        .conversation("conv-1")
        .expect("read")
        .expect("exists");
    assert_eq!(stored.message_count, 3);
    assert_eq!(
        stored.conversation_revision, 1,
        "only the resolver advances it"
    );
    assert_eq!(stored.body["messages"][2]["messageId"], "msg-instr");
    let messages = ledger.conversation_messages("conv-1").expect("messages");
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[2].sequence, 3);

    // The event carries identities only, never the instruction content.
    let events = ledger.events_after("p", 0).expect("events");
    let submitted = events
        .iter()
        .find(|event| event.event_type == "event.task_submit_instruction")
        .expect("task_submit_instruction event");
    assert_eq!(submitted.payload["taskId"], "task-1");
    assert_eq!(submitted.payload["taskRevision"], 4);
    assert_eq!(submitted.payload["messageId"], "msg-instr");
    let payload = submitted.payload.to_string();
    assert!(!payload.contains("content:msg-instr"));

    // The same instruction twice is one instruction; a conflicting reuse of the
    // identity is refused.
    let replay = ledger
        .record_task_instruction(&instruction(revision, "msg-instr"))
        .expect("idempotent replay");
    assert_eq!(replay, recorded);
    let mut conflicting = instruction(revision, "msg-instr");
    conflicting.content_reference = "content:other".to_owned();
    let error = ledger
        .record_task_instruction(&conflicting)
        .expect_err("one identity, one instruction");
    assert!(
        matches!(error, LedgerError::IdempotencyConflict(_)),
        "{error:?}"
    );

    assert_eq!(
        ledger
            .conversation_instructions_for_task("task-1")
            .expect("instructions")
            .len(),
        1
    );
}

#[test]
fn an_instruction_for_an_unknown_task_or_conversation_is_refused() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    ledger
        .persist_conversation(&snapshot(aggregate(1, "rev-1"), None))
        .expect("persist");
    let revision = task_at_revision(&ledger);

    let mut unknown_task = instruction(revision, "msg-x");
    unknown_task.task_id = "task-missing".to_owned();
    let error = ledger
        .record_task_instruction(&unknown_task)
        .expect_err("an unknown task is refused");
    assert!(matches!(error, LedgerError::TaskNotFound(_)), "{error:?}");

    let mut unknown_conversation = instruction(revision, "msg-y");
    unknown_conversation.conversation_id = "conv-missing".to_owned();
    let error = ledger
        .record_task_instruction(&unknown_conversation)
        .expect_err("an unknown conversation is refused");
    assert!(
        matches!(error, LedgerError::ConversationNotFound(_)),
        "{error:?}"
    );
}
