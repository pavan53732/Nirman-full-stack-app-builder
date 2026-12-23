//! The durable conversation store (build spec §82; technical architecture
//! §86; milestone M121).
//!
//! A `Conversation` is a durable product object: BS §82 requires it to survive
//! UI restart, supervisor restart, context compaction, provider changes, and
//! task handoff, and forbids reconstructing continuation from a chat
//! transcript. This module is its storage authority in the SQLite ledger, the
//! same store the rest of the control plane commits through.
//!
//! What lives here is conversation-owned lineage only: the aggregate, its
//! messages, its requirement and decision *proposal envelopes*, its task
//! lineage, its rebase records, and its continuation commits. Settled
//! requirements and locked decisions remain with `ConstraintRegistry`, semantic
//! memory with `MemoryStore`, assembled context with `ContextOrchestrator`, and
//! execution state with the task lifecycle — this store indexes those records
//! and never duplicates or overrides them (TA §86.4).
//!
//! The dependent crate `nirman-context` owns the canonical aggregate and the
//! `ConversationContinuationResolver`; it depends on this crate, so the
//! resolver is computed there and *committed* here. The split is the one TA
//! §86.2 fixes: the resolver reconstructs state from durable records, and the
//! store commits the related records of one Continue resolution atomically.

use crate::ledger::{
    Ledger, LedgerError, append_event, json_decode_error, json_encode_error, next_sequence,
    now_epoch,
};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

/// Whether a stored aggregate carries a coherent durable identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConversationCoherence {
    /// Every message and proposal agrees with the aggregate.
    Coherent,
    /// The aggregate contradicts itself; continuation is refused until it is
    /// repaired (TA §86.3).
    Incoherent,
}

impl ConversationCoherence {
    /// Every state.
    pub const ALL: [Self; 2] = [Self::Coherent, Self::Incoherent];

    /// The durable token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Coherent => "COHERENT",
            Self::Incoherent => "INCOHERENT",
        }
    }

    /// Parse a durable token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == token)
    }
}

/// The kind of a conversation-local proposal envelope (BS §82).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ConversationProposalKind {
    /// A `ConversationRequirement` proposal.
    Requirement,
    /// A `ConversationDecision` proposal.
    Decision,
}

impl ConversationProposalKind {
    /// Every kind.
    pub const ALL: [Self; 2] = [Self::Requirement, Self::Decision];

    /// The durable token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Requirement => "requirement",
            Self::Decision => "decision",
        }
    }

    /// Parse a durable token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == token)
    }
}

/// The settled form of a proposal status.
///
/// `PROPOSED` and `SUBMITTED` are unsettled: the proposal awaits an admission
/// result from `ConstraintRegistry`, so continuation cannot treat the
/// conversation as settled (BS §82).
pub fn proposal_status_is_settled(status: &str) -> bool {
    matches!(status, "ADMITTED" | "REJECTED" | "WITHDRAWN")
}

/// The continuation outcome of BS §82.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConversationOutcome {
    /// Continue against the current revision.
    Continue,
    /// Reconcile and rebase onto the current revision.
    ReconcileRebase,
    /// Halt for explicit user resolution.
    UserRequired,
}

impl ConversationOutcome {
    /// Every outcome.
    pub const ALL: [Self; 3] = [Self::Continue, Self::ReconcileRebase, Self::UserRequired];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Continue => "CONTINUE",
            Self::ReconcileRebase => "RECONCILE/REBASE",
            Self::UserRequired => "USER_REQUIRED",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|outcome| outcome.as_str() == token)
    }

    /// Whether the outcome lets execution continue.
    pub fn may_continue(self) -> bool {
        matches!(self, Self::Continue | Self::ReconcileRebase)
    }
}

/// The revision consistency the outcome was derived from (BS §82.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConversationRevisionState {
    /// Expected and current revisions agree.
    Match,
    /// They differ and the intervening changes are reconcilable.
    Mismatch,
    /// They differ and the intervening changes conflict with settled state.
    Unresolvable,
}

impl ConversationRevisionState {
    /// Every state.
    pub const ALL: [Self; 3] = [Self::Match, Self::Mismatch, Self::Unresolvable];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Match => "MATCH",
            Self::Mismatch => "MISMATCH",
            Self::Unresolvable => "UNRESOLVABLE",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == token)
    }
}

/// A stored conversation aggregate (canonical `Conversation`, BS §82 §1.69).
///
/// `body` is the complete canonical aggregate, field for field, so a reader
/// restores exactly what was written. The typed fields beside it are the
/// columns the ledger indexes and constrains.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationRecord {
    /// `conversationId`.
    pub conversation_id: String,
    /// `projectId`.
    pub project_id: String,
    /// `projectRevisionId`: the referenced project revision.
    pub project_revision_id: String,
    /// `expectedProjectRevision`: the revision Continue is evaluated against.
    pub expected_project_revision: String,
    /// `conversationRevision`.
    pub conversation_revision: u64,
    /// `activeGoal`, when the conversation carries one.
    pub active_goal: Option<String>,
    /// Whether the aggregate was coherent when it was written.
    pub coherence: ConversationCoherence,
    /// `messages` count, so the record can be validated without its body.
    pub message_count: u64,
    /// `createdAt`.
    pub created_at: String,
    /// `updatedAt`.
    pub updated_at: String,
    /// The complete canonical aggregate.
    pub body: serde_json::Value,
}

/// One stored message (`ConversationMessage`, SCHEMAS §2.82).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationMessageRecord {
    /// `conversationId`.
    pub conversation_id: String,
    /// `messageId`.
    pub message_id: String,
    /// `sequence`.
    pub sequence: u64,
    /// `role`.
    pub role: String,
    /// `contentReference` to the durable message body.
    pub content_reference: String,
    /// `attachmentIds`.
    pub attachment_ids: Vec<String>,
    /// `sourceEventId` of the event that produced the message.
    pub source_event_id: String,
    /// `createdAt`.
    pub created_at: String,
    /// The canonical message record.
    pub body: serde_json::Value,
}

/// One stored proposal envelope (`ConversationRequirement` or
/// `ConversationDecision`, SCHEMAS §1.70/§1.71).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationProposalRecord {
    /// `conversationId`.
    pub conversation_id: String,
    /// Whether the envelope proposes a requirement or a decision.
    pub kind: String,
    /// `proposalId`.
    pub proposal_id: String,
    /// `proposalStatus`.
    pub proposal_status: String,
    /// `canonicalRequirementId` or `canonicalDecisionId`, set only by
    /// `ConstraintRegistry` admission.
    pub canonical_id: Option<String>,
    /// The canonical proposal record.
    pub body: serde_json::Value,
}

impl ConversationProposalRecord {
    /// Whether the proposal still awaits an admission result.
    pub fn is_unsettled(&self) -> bool {
        !proposal_status_is_settled(&self.proposal_status)
    }
}

/// One stored task-lineage link (`ConversationTaskLink`, SCHEMAS §2.83).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationTaskLinkRecord {
    /// `conversationId`.
    pub conversation_id: String,
    /// `linkId`.
    pub link_id: String,
    /// `taskId`.
    pub task_id: String,
    /// `relationship`.
    pub relationship: String,
    /// `projectRevision`.
    pub project_revision: String,
    /// `createdAt`.
    pub created_at: String,
    /// The canonical link record.
    pub body: serde_json::Value,
}

/// One stored rebase record (`ConversationRebaseRecord`, SCHEMAS §2.86).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationRebaseEntry {
    /// `recordId`.
    pub record_id: String,
    /// `conversationId`.
    pub conversation_id: String,
    /// `fromProjectRevision`.
    pub from_project_revision: String,
    /// `toProjectRevision`.
    pub to_project_revision: String,
    /// `resolution`; `None` while a `USER_REQUIRED` conflict is pending.
    pub resolution: Option<String>,
    /// `createdAt`.
    pub created_at: String,
    /// The canonical rebase record.
    pub body: serde_json::Value,
}

impl ConversationRebaseEntry {
    /// Whether the conflict is still pending, which blocks continuation.
    pub fn is_pending(&self) -> bool {
        self.resolution.is_none()
    }
}

/// One committed Continue resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationContinuationRecord {
    /// Continuation identity.
    pub continuation_id: String,
    /// `conversationId`.
    pub conversation_id: String,
    /// The §82.1 outcome token.
    pub outcome: String,
    /// The revision consistency token.
    pub revision_state: String,
    /// `expectedProjectRevision` before the decision.
    pub expected_project_revision_before: String,
    /// `expectedProjectRevision` after the decision.
    pub expected_project_revision_after: String,
    /// `conversationRevision` before the decision.
    pub conversation_revision_before: u64,
    /// `conversationRevision` after the decision.
    pub conversation_revision_after: u64,
    /// The rebase record committed with it, when one was written.
    pub rebase_record_id: Option<String>,
    /// The resolver's explanation.
    pub reason: String,
    /// Commit time, epoch seconds.
    pub committed_at: u64,
    /// The canonical decision record.
    pub body: serde_json::Value,
}

/// One durable commit of conversation state (TA §86.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationCommitRecord {
    /// `conversationId`.
    pub conversation_id: String,
    /// Commit order within the conversation.
    pub commit_ordinal: u64,
    /// `conversationRevision` at the commit.
    pub conversation_revision: u64,
    /// `expectedProjectRevision` at the commit.
    pub expected_project_revision: String,
    /// The rebase record committed with it, if any.
    pub rebase_record_id: Option<String>,
    /// The task-lineage link ids visible at the commit.
    pub task_link_ids: Vec<String>,
    /// Commit time, epoch seconds.
    pub recorded_at: u64,
}

/// A durable instruction bound to a task and its revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationInstructionRecord {
    /// Instruction identity.
    pub instruction_id: String,
    /// `conversationId`.
    pub conversation_id: String,
    /// Owning project.
    pub project_id: String,
    /// The task the instruction was submitted for.
    pub task_id: String,
    /// The task revision the instruction was bound to.
    pub task_revision: u64,
    /// The message that carries the instruction.
    pub message_id: String,
    /// `contentReference` of the message body.
    pub content_reference: String,
    /// Recorded time, epoch seconds.
    pub recorded_at: u64,
    /// The canonical message record.
    pub body: serde_json::Value,
}

/// What a caller asks the store to persist: the canonical aggregate.
#[derive(Debug, Clone, PartialEq)]
pub struct ConversationSnapshot {
    /// Owning project; must agree with the aggregate's `projectId`.
    pub project_id: String,
    /// The complete canonical aggregate.
    pub body: serde_json::Value,
    /// The revision the caller believes it is replacing, for optimistic
    /// concurrency. `None` means "insert or replace unconditionally".
    pub expected_conversation_revision: Option<u64>,
}

/// What a caller asks the store to commit: one Continue resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationContinuationCommit {
    /// Owning project.
    pub project_id: String,
    /// `conversationId`.
    pub conversation_id: String,
    /// The §82.1 outcome the resolver decided.
    pub outcome: ConversationOutcome,
    /// The revision consistency it was derived from.
    pub revision_state: ConversationRevisionState,
    /// `expectedProjectRevision` before the decision.
    pub expected_project_revision_before: String,
    /// `expectedProjectRevision` after the decision.
    pub expected_project_revision_after: String,
    /// `conversationRevision` before the decision.
    pub conversation_revision_before: u64,
    /// `conversationRevision` after the decision.
    pub conversation_revision_after: u64,
    /// The rebase record to persist, as the canonical record.
    pub rebase_record: Option<serde_json::Value>,
    /// The resolver's explanation.
    pub reason: String,
    /// Commit time, epoch seconds.
    pub committed_at: u64,
}

/// What a caller asks the store to record: one task instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskInstructionInput {
    /// Owning project.
    pub project_id: String,
    /// The conversation that carries the instruction.
    pub conversation_id: String,
    /// The task the instruction is submitted for.
    pub task_id: String,
    /// The task revision the caller observed.
    pub task_revision: u64,
    /// `messageId` of the instruction message.
    pub message_id: String,
    /// `contentReference` pointing at the durable instruction body.
    pub content_reference: String,
    /// `role` of the message; a user instruction by default.
    pub role: String,
    /// `createdAt` of the message.
    pub created_at: String,
    /// Recording time, epoch seconds.
    pub now: u64,
}

/// What a stored aggregate reduces to, for the checks the store owns.
struct AggregateIndex {
    conversation_id: String,
    project_id: String,
    project_revision_id: String,
    expected_project_revision: String,
    conversation_revision: u64,
    active_goal: Option<String>,
    created_at: String,
    updated_at: String,
    coherence: ConversationCoherence,
    messages: Vec<ConversationMessageRecord>,
    proposals: Vec<ConversationProposalRecord>,
    task_links: Vec<ConversationTaskLinkRecord>,
}

fn required_str<'a>(
    value: &'a serde_json::Value,
    field: &str,
    incoherent: bool,
) -> Result<&'a str, LedgerError> {
    value
        .get(field)
        .and_then(serde_json::Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| {
            if incoherent {
                LedgerError::ConversationIncoherent {
                    conversation_id: value
                        .get("conversationId")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("<unknown>")
                        .to_owned(),
                    reason: format!("{field} is empty"),
                }
            } else {
                LedgerError::MalformedConversation(format!("{field} is missing or empty"))
            }
        })
}

fn array_of<'a>(body: &'a serde_json::Value, field: &str) -> &'a [serde_json::Value] {
    body.get(field)
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn string_list(value: &serde_json::Value, field: &str) -> Vec<String> {
    value
        .get(field)
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Reduce a canonical aggregate to its durable index, validating the shape the
/// store depends on.
///
/// A shape failure is a malformed record; a semantic contradiction inside a
/// well-shaped record is an incoherent conversation, which the store records
/// and refuses to continue (BS §82, TA §86.2). Neither is silently repaired.
fn index_aggregate(body: &serde_json::Value) -> Result<AggregateIndex, LedgerError> {
    if !body.is_object() {
        return Err(LedgerError::MalformedConversation(
            "the record is not a conversation object".to_owned(),
        ));
    }
    let conversation_id = required_str(body, "conversationId", false)?.to_owned();
    let project_id = required_str(body, "projectId", false)?.to_owned();
    let project_revision_id = body
        .get("projectRevisionId")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let expected_project_revision =
        required_str(body, "expectedProjectRevision", false)?.to_owned();
    let conversation_revision = body
        .get("conversationRevision")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| {
            LedgerError::MalformedConversation("conversationRevision is missing".to_owned())
        })?;
    let active_goal = body
        .get("activeGoal")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let created_at = body
        .get("createdAt")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let updated_at = body
        .get("updatedAt")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();

    let mut incoherence: Option<String> = None;
    let note = |reason: String, incoherence: &mut Option<String>| {
        if incoherence.is_none() {
            *incoherence = Some(reason);
        }
    };

    let mut messages = Vec::new();
    let mut seen_messages = std::collections::BTreeSet::new();
    let mut seen_sequences = std::collections::BTreeSet::new();
    for message in array_of(body, "messages") {
        let message_id = required_str(message, "messageId", false)?.to_owned();
        let owner = message
            .get("conversationId")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let sequence = message
            .get("sequence")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| {
                LedgerError::MalformedConversation(format!(
                    "message {message_id} carries no sequence"
                ))
            })?;
        if !seen_messages.insert(message_id.clone()) {
            return Err(LedgerError::MalformedConversation(format!(
                "message {message_id} appears twice"
            )));
        }
        if !seen_sequences.insert(sequence) {
            return Err(LedgerError::MalformedConversation(format!(
                "message sequence {sequence} appears twice"
            )));
        }
        if owner != conversation_id {
            note(
                format!("message {message_id} belongs to conversation {owner}"),
                &mut incoherence,
            );
        }
        messages.push(ConversationMessageRecord {
            conversation_id: conversation_id.clone(),
            message_id,
            sequence,
            role: message
                .get("role")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            content_reference: message
                .get("contentReference")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            attachment_ids: string_list(message, "attachmentIds"),
            source_event_id: message
                .get("sourceEventId")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            created_at: message
                .get("createdAt")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            body: message.clone(),
        });
    }

    let mut proposals = Vec::new();
    for (kind, field, canonical_field) in [
        (
            ConversationProposalKind::Requirement,
            "requirementProposals",
            "canonicalRequirementId",
        ),
        (
            ConversationProposalKind::Decision,
            "decisionProposals",
            "canonicalDecisionId",
        ),
    ] {
        for proposal in array_of(body, field) {
            let proposal_id = required_str(proposal, "proposalId", false)?.to_owned();
            let status = required_str(proposal, "proposalStatus", false)?.to_owned();
            let canonical_id = proposal
                .get(canonical_field)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            if !matches!(
                status.as_str(),
                "PROPOSED" | "SUBMITTED" | "ADMITTED" | "REJECTED" | "WITHDRAWN"
            ) {
                return Err(LedgerError::MalformedConversation(format!(
                    "{kind:?} proposal {proposal_id} has unknown status {status}",
                    kind = kind.as_str()
                )));
            }
            // A canonical identity exists only after admission (BS §82).
            match (status.as_str(), &canonical_id) {
                ("ADMITTED", None) => note(
                    format!(
                        "{} proposal {proposal_id} is admitted without a canonical identity",
                        kind.as_str()
                    ),
                    &mut incoherence,
                ),
                ("ADMITTED", Some(_)) => {}
                (_, Some(_)) => note(
                    format!(
                        "{} proposal {proposal_id} carries a canonical identity without admission",
                        kind.as_str()
                    ),
                    &mut incoherence,
                ),
                (_, None) => {}
            }
            proposals.push(ConversationProposalRecord {
                conversation_id: conversation_id.clone(),
                kind: kind.as_str().to_owned(),
                proposal_id,
                proposal_status: status,
                canonical_id,
                body: proposal.clone(),
            });
        }
    }

    let mut task_links = Vec::new();
    for link in array_of(body, "taskLineage") {
        let link_id = required_str(link, "linkId", false)?.to_owned();
        let owner = link
            .get("conversationId")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if owner != conversation_id {
            note(
                format!("task link {link_id} belongs to conversation {owner}"),
                &mut incoherence,
            );
        }
        task_links.push(ConversationTaskLinkRecord {
            conversation_id: conversation_id.clone(),
            link_id,
            task_id: link
                .get("taskId")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            relationship: link
                .get("relationship")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            project_revision: link
                .get("projectRevision")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            created_at: link
                .get("createdAt")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            body: link.clone(),
        });
    }

    let cohesion = incoherence.is_none();
    Ok(AggregateIndex {
        conversation_id,
        project_id,
        project_revision_id,
        expected_project_revision,
        conversation_revision,
        active_goal,
        created_at,
        updated_at,
        coherence: if cohesion {
            ConversationCoherence::Coherent
        } else {
            ConversationCoherence::Incoherent
        },
        messages,
        proposals,
        task_links,
    })
}

/// The canonical rebase record a continuation provides, validated.
struct RebaseInput {
    record_id: String,
    from_project_revision: String,
    to_project_revision: String,
    resolution: Option<String>,
    created_at: String,
    body: serde_json::Value,
}

fn parse_rebase_record(body: &serde_json::Value) -> Result<RebaseInput, LedgerError> {
    if !body.is_object() {
        return Err(LedgerError::MalformedConversation(
            "the rebase record is not an object".to_owned(),
        ));
    }
    Ok(RebaseInput {
        record_id: required_str(body, "recordId", false)?.to_owned(),
        from_project_revision: required_str(body, "fromProjectRevision", false)?.to_owned(),
        to_project_revision: required_str(body, "toProjectRevision", false)?.to_owned(),
        resolution: body
            .get("resolution")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        created_at: body
            .get("createdAt")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        body: body.clone(),
    })
}

fn row_to_conversation(row: &rusqlite::Row<'_>) -> rusqlite::Result<ConversationRecord> {
    let coherence: String = row.get(6)?;
    let coherence = ConversationCoherence::parse(&coherence).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            6,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown conversation coherence '{coherence}'"),
            )),
        )
    })?;
    let body: String = row.get(10)?;
    Ok(ConversationRecord {
        conversation_id: row.get(0)?,
        project_id: row.get(1)?,
        project_revision_id: row.get(2)?,
        expected_project_revision: row.get(3)?,
        conversation_revision: row.get::<_, i64>(4)? as u64,
        active_goal: row.get(5)?,
        coherence,
        message_count: row.get::<_, i64>(7)? as u64,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
        body: serde_json::from_str(&body).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                10,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
    })
}

fn row_to_message(row: &rusqlite::Row<'_>) -> rusqlite::Result<ConversationMessageRecord> {
    let attachments: String = row.get(5)?;
    let body: String = row.get(8)?;
    Ok(ConversationMessageRecord {
        conversation_id: row.get(0)?,
        message_id: row.get(1)?,
        sequence: row.get::<_, i64>(2)? as u64,
        role: row.get(3)?,
        content_reference: row.get(4)?,
        attachment_ids: serde_json::from_str(&attachments).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                5,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
        source_event_id: row.get(6)?,
        created_at: row.get(7)?,
        body: serde_json::from_str(&body).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                8,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
    })
}

fn row_to_proposal(row: &rusqlite::Row<'_>) -> rusqlite::Result<ConversationProposalRecord> {
    let body: String = row.get(5)?;
    Ok(ConversationProposalRecord {
        conversation_id: row.get(0)?,
        kind: row.get(1)?,
        proposal_id: row.get(2)?,
        proposal_status: row.get(3)?,
        canonical_id: row.get(4)?,
        body: serde_json::from_str(&body).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                5,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
    })
}

fn row_to_task_link(row: &rusqlite::Row<'_>) -> rusqlite::Result<ConversationTaskLinkRecord> {
    let body: String = row.get(6)?;
    Ok(ConversationTaskLinkRecord {
        conversation_id: row.get(0)?,
        link_id: row.get(1)?,
        task_id: row.get(2)?,
        relationship: row.get(3)?,
        project_revision: row.get(4)?,
        created_at: row.get(5)?,
        body: serde_json::from_str(&body).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                6,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
    })
}

fn row_to_rebase(row: &rusqlite::Row<'_>) -> rusqlite::Result<ConversationRebaseEntry> {
    let body: String = row.get(6)?;
    Ok(ConversationRebaseEntry {
        record_id: row.get(0)?,
        conversation_id: row.get(1)?,
        from_project_revision: row.get(2)?,
        to_project_revision: row.get(3)?,
        resolution: row.get(4)?,
        created_at: row.get(5)?,
        body: serde_json::from_str(&body).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                6,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
    })
}

fn row_to_continuation(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<ConversationContinuationRecord> {
    let body: String = row.get(11)?;
    Ok(ConversationContinuationRecord {
        continuation_id: row.get(0)?,
        conversation_id: row.get(1)?,
        outcome: row.get(2)?,
        revision_state: row.get(3)?,
        expected_project_revision_before: row.get(4)?,
        expected_project_revision_after: row.get(5)?,
        conversation_revision_before: row.get::<_, i64>(6)? as u64,
        conversation_revision_after: row.get::<_, i64>(7)? as u64,
        rebase_record_id: row.get(8)?,
        reason: row.get(9)?,
        committed_at: row.get::<_, i64>(10)? as u64,
        body: serde_json::from_str(&body).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                11,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
    })
}

fn row_to_commit(row: &rusqlite::Row<'_>) -> rusqlite::Result<ConversationCommitRecord> {
    let links: String = row.get(5)?;
    Ok(ConversationCommitRecord {
        conversation_id: row.get(0)?,
        commit_ordinal: row.get::<_, i64>(1)? as u64,
        conversation_revision: row.get::<_, i64>(2)? as u64,
        expected_project_revision: row.get(3)?,
        rebase_record_id: row.get(4)?,
        task_link_ids: serde_json::from_str(&links).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                5,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
        recorded_at: row.get::<_, i64>(6)? as u64,
    })
}

fn row_to_instruction(row: &rusqlite::Row<'_>) -> rusqlite::Result<ConversationInstructionRecord> {
    let body: String = row.get(8)?;
    Ok(ConversationInstructionRecord {
        instruction_id: row.get(0)?,
        conversation_id: row.get(1)?,
        project_id: row.get(2)?,
        task_id: row.get(3)?,
        task_revision: row.get::<_, i64>(4)? as u64,
        message_id: row.get(5)?,
        content_reference: row.get(6)?,
        recorded_at: row.get::<_, i64>(7)? as u64,
        body: serde_json::from_str(&body).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                8,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
    })
}

const CONVERSATION_COLUMNS: &str = concat!(
    "conversation_id, project_id, project_revision_id, expected_project_revision, ",
    "conversation_revision, active_goal, coherence_state, message_count, created_at, ",
    "updated_at, body"
);

const MESSAGE_COLUMNS: &str = concat!(
    "conversation_id, message_id, sequence, role, content_reference, attachment_ids, ",
    "source_event_id, created_at, body"
);

const PROPOSAL_COLUMNS: &str =
    "conversation_id, proposal_kind, proposal_id, proposal_status, canonical_id, body";

const TASK_LINK_COLUMNS: &str =
    "conversation_id, link_id, task_id, relationship, project_revision, created_at, body";

const REBASE_COLUMNS: &str = concat!(
    "record_id, conversation_id, from_project_revision, to_project_revision, ",
    "resolution, created_at, body"
);

const CONTINUATION_COLUMNS: &str = concat!(
    "continuation_id, conversation_id, outcome, revision_state, ",
    "expected_project_revision_before, expected_project_revision_after, ",
    "conversation_revision_before, conversation_revision_after, rebase_record_id, ",
    "reason, committed_at, body"
);

const COMMIT_COLUMNS: &str = concat!(
    "conversation_id, commit_ordinal, conversation_revision, expected_project_revision, ",
    "rebase_record_id, task_link_ids, recorded_at"
);

const INSTRUCTION_COLUMNS: &str = concat!(
    "instruction_id, conversation_id, project_id, task_id, task_revision, message_id, ",
    "content_reference, recorded_at, body"
);

impl Ledger {
    /// Persist a conversation aggregate and its owned records (BS §82).
    ///
    /// The aggregate, its messages, its proposal envelopes, and its task links
    /// are replaced together in one immediate transaction, so no reader can
    /// observe a conversation whose index disagrees with its body. The record
    /// carries a coherence verdict: a body whose messages or proposals
    /// contradict the aggregate is stored as `INCOHERENT` and refuses
    /// continuation until it is repaired (TA §86.2, §86.3).
    ///
    /// `expected_conversation_revision` makes the write optimistic: a caller
    /// that names the revision it was working from is refused when the stored
    /// aggregate has moved, and a write may never move the aggregate backwards.
    pub fn persist_conversation(
        &self,
        snapshot: &ConversationSnapshot,
    ) -> Result<ConversationRecord, LedgerError> {
        let index = index_aggregate(&snapshot.body)?;
        if index.project_id != snapshot.project_id {
            return Err(LedgerError::MalformedConversation(format!(
                "the aggregate belongs to project {}, not {}",
                index.project_id, snapshot.project_id
            )));
        }
        let body = snapshot.body.to_string();
        let mut connection = self.lock_connection();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let stored: Option<i64> = transaction
            .query_row(
                "SELECT conversation_revision FROM conversations WHERE conversation_id = ?1",
                params![index.conversation_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(stored) = stored {
            let stored = stored as u64;
            if let Some(expected) = snapshot.expected_conversation_revision
                && expected != stored
            {
                return Err(LedgerError::ConversationRevisionConflict {
                    conversation_id: index.conversation_id.clone(),
                    expected: Some(expected),
                    observed: stored,
                });
            }
            if index.conversation_revision < stored {
                return Err(LedgerError::ConversationRevisionConflict {
                    conversation_id: index.conversation_id.clone(),
                    expected: Some(index.conversation_revision),
                    observed: stored,
                });
            }
        }
        transaction.execute(
            "INSERT INTO conversations
                (conversation_id, project_id, project_revision_id, expected_project_revision,
                 conversation_revision, active_goal, coherence_state, message_count,
                 created_at, updated_at, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(conversation_id) DO UPDATE SET
               project_id = excluded.project_id,
               project_revision_id = excluded.project_revision_id,
               expected_project_revision = excluded.expected_project_revision,
               conversation_revision = excluded.conversation_revision,
               active_goal = excluded.active_goal,
               coherence_state = excluded.coherence_state,
               message_count = excluded.message_count,
               created_at = excluded.created_at,
               updated_at = excluded.updated_at,
               body = excluded.body",
            params![
                index.conversation_id,
                index.project_id,
                index.project_revision_id,
                index.expected_project_revision,
                index.conversation_revision as i64,
                index.active_goal,
                index.coherence.as_str(),
                index.messages.len() as i64,
                index.created_at,
                index.updated_at,
                body
            ],
        )?;
        transaction.execute(
            "DELETE FROM conversation_messages WHERE conversation_id = ?1",
            params![index.conversation_id],
        )?;
        for message in &index.messages {
            transaction.execute(
                "INSERT INTO conversation_messages
                    (conversation_id, message_id, sequence, role, content_reference,
                     attachment_ids, source_event_id, created_at, body)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    message.conversation_id,
                    message.message_id,
                    message.sequence as i64,
                    message.role,
                    message.content_reference,
                    serde_json::to_string(&message.attachment_ids).map_err(json_encode_error)?,
                    message.source_event_id,
                    message.created_at,
                    message.body.to_string()
                ],
            )?;
        }
        transaction.execute(
            "DELETE FROM conversation_proposals WHERE conversation_id = ?1",
            params![index.conversation_id],
        )?;
        for (ordinal, proposal) in index.proposals.iter().enumerate() {
            transaction.execute(
                "INSERT INTO conversation_proposals
                    (conversation_id, proposal_kind, proposal_id, proposal_status,
                     canonical_id, ordinal, body)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    proposal.conversation_id,
                    proposal.kind,
                    proposal.proposal_id,
                    proposal.proposal_status,
                    proposal.canonical_id,
                    ordinal as i64,
                    proposal.body.to_string()
                ],
            )?;
        }
        transaction.execute(
            "DELETE FROM conversation_task_links WHERE conversation_id = ?1",
            params![index.conversation_id],
        )?;
        for link in &index.task_links {
            transaction.execute(
                "INSERT INTO conversation_task_links
                    (conversation_id, link_id, task_id, relationship, project_revision,
                     created_at, body)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    link.conversation_id,
                    link.link_id,
                    link.task_id,
                    link.relationship,
                    link.project_revision,
                    link.created_at,
                    link.body.to_string()
                ],
            )?;
        }
        append_event(
            &transaction,
            &index.project_id,
            next_sequence(&transaction, &index.project_id)?,
            "conversation.persisted",
            None,
            &serde_json::json!({
                "conversationId": index.conversation_id,
                "conversationRevision": index.conversation_revision,
                "expectedProjectRevision": index.expected_project_revision,
                "projectRevisionId": index.project_revision_id,
                "messageCount": index.messages.len(),
                "coherence": index.coherence.as_str(),
            }),
            now_epoch(),
        )?;
        let record = transaction.query_row(
            &format!("SELECT {CONVERSATION_COLUMNS} FROM conversations WHERE conversation_id = ?1"),
            params![index.conversation_id],
            row_to_conversation,
        )?;
        transaction.commit()?;
        Ok(record)
    }

    /// Read one conversation aggregate.
    pub fn conversation(
        &self,
        conversation_id: &str,
    ) -> Result<Option<ConversationRecord>, LedgerError> {
        let connection = self.lock_connection();
        let record = connection
            .query_row(
                &format!(
                    "SELECT {CONVERSATION_COLUMNS} FROM conversations WHERE conversation_id = ?1"
                ),
                params![conversation_id],
                row_to_conversation,
            )
            .optional()?;
        Ok(record)
    }

    /// Every conversation of a project, most recently updated first.
    pub fn conversations_for_project(
        &self,
        project_id: &str,
    ) -> Result<Vec<ConversationRecord>, LedgerError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(&format!(
            "SELECT {CONVERSATION_COLUMNS} FROM conversations
             WHERE project_id = ?1 ORDER BY updated_at DESC, conversation_id DESC"
        ))?;
        let rows = statement.query_map(params![project_id], row_to_conversation)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// The messages of a conversation, in `sequence` order.
    pub fn conversation_messages(
        &self,
        conversation_id: &str,
    ) -> Result<Vec<ConversationMessageRecord>, LedgerError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM conversation_messages
             WHERE conversation_id = ?1 ORDER BY sequence"
        ))?;
        let rows = statement.query_map(params![conversation_id], row_to_message)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Every proposal envelope of a conversation, requirements first.
    pub fn conversation_proposals(
        &self,
        conversation_id: &str,
    ) -> Result<Vec<ConversationProposalRecord>, LedgerError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(&format!(
            "SELECT {PROPOSAL_COLUMNS} FROM conversation_proposals
             WHERE conversation_id = ?1 ORDER BY proposal_kind, ordinal"
        ))?;
        let rows = statement.query_map(params![conversation_id], row_to_proposal)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// The proposal envelopes of one kind.
    pub fn conversation_proposals_of_kind(
        &self,
        conversation_id: &str,
        kind: ConversationProposalKind,
    ) -> Result<Vec<ConversationProposalRecord>, LedgerError> {
        Ok(self
            .conversation_proposals(conversation_id)?
            .into_iter()
            .filter(|proposal| proposal.kind == kind.as_str())
            .collect())
    }

    /// The task-lineage links of a conversation.
    pub fn conversation_task_links(
        &self,
        conversation_id: &str,
    ) -> Result<Vec<ConversationTaskLinkRecord>, LedgerError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(&format!(
            "SELECT {TASK_LINK_COLUMNS} FROM conversation_task_links
             WHERE conversation_id = ?1 ORDER BY created_at, link_id"
        ))?;
        let rows = statement.query_map(params![conversation_id], row_to_task_link)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// The rebase records of a conversation, oldest first.
    pub fn conversation_rebase_records(
        &self,
        conversation_id: &str,
    ) -> Result<Vec<ConversationRebaseEntry>, LedgerError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(&format!(
            "SELECT {REBASE_COLUMNS} FROM conversation_rebase_records
             WHERE conversation_id = ?1 ORDER BY created_at, record_id"
        ))?;
        let rows = statement.query_map(params![conversation_id], row_to_rebase)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// The pending `USER_REQUIRED` rebase of a conversation, if any.
    pub fn pending_conversation_rebase(
        &self,
        conversation_id: &str,
    ) -> Result<Option<ConversationRebaseEntry>, LedgerError> {
        let connection = self.lock_connection();
        let record = connection
            .query_row(
                &format!(
                    "SELECT {REBASE_COLUMNS} FROM conversation_rebase_records
                     WHERE conversation_id = ?1 AND resolution IS NULL
                     ORDER BY created_at, record_id LIMIT 1"
                ),
                params![conversation_id],
                row_to_rebase,
            )
            .optional()?;
        Ok(record)
    }

    /// Record the user's resolution of a pending rebase conflict (BS §82.1).
    ///
    /// The aggregate does not advance here: a later Continue resolution against
    /// the current project revision produces the committed rebase.
    pub fn resolve_conversation_rebase(
        &self,
        record_id: &str,
        resolution: &str,
    ) -> Result<ConversationRebaseEntry, LedgerError> {
        if resolution.trim().is_empty() {
            return Err(LedgerError::MalformedConversation(
                "a rebase resolution needs text".to_owned(),
            ));
        }
        let mut connection = self.lock_connection();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (conversation_id, project_id, body): (String, String, String) = transaction
            .query_row(
                "SELECT r.conversation_id, c.project_id, r.body
                 FROM conversation_rebase_records r
                 JOIN conversations c ON c.conversation_id = r.conversation_id
                 WHERE r.record_id = ?1",
                params![record_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?
            .ok_or_else(|| LedgerError::ConversationNotFound(record_id.to_owned()))?;
        let mut record: serde_json::Value =
            serde_json::from_str(&body).map_err(json_decode_error)?;
        if let Some(object) = record.as_object_mut() {
            object.insert(
                "resolution".to_owned(),
                serde_json::Value::String(resolution.to_owned()),
            );
        }
        let updated = transaction.execute(
            "UPDATE conversation_rebase_records SET resolution = ?2, body = ?3
             WHERE record_id = ?1 AND resolution IS NULL",
            params![record_id, resolution, record.to_string()],
        )?;
        if updated == 0 {
            return Err(LedgerError::ConversationIncoherent {
                conversation_id,
                reason: format!("rebase {record_id} is already resolved"),
            });
        }
        append_event(
            &transaction,
            &project_id,
            next_sequence(&transaction, &project_id)?,
            "conversation.rebase_resolved",
            None,
            &serde_json::json!({
                "recordId": record_id,
                "conversationId": conversation_id,
            }),
            now_epoch(),
        )?;
        let entry = transaction.query_row(
            &format!(
                "SELECT {REBASE_COLUMNS} FROM conversation_rebase_records WHERE record_id = ?1"
            ),
            params![record_id],
            row_to_rebase,
        )?;
        transaction.commit()?;
        Ok(entry)
    }

    /// The committed Continue resolutions of a conversation, oldest first.
    pub fn conversation_continuations(
        &self,
        conversation_id: &str,
    ) -> Result<Vec<ConversationContinuationRecord>, LedgerError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(&format!(
            "SELECT {CONTINUATION_COLUMNS} FROM conversation_continuations
             WHERE conversation_id = ?1 ORDER BY committed_at, continuation_id"
        ))?;
        let rows = statement.query_map(params![conversation_id], row_to_continuation)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// The durable commits of a conversation, in commit order (TA §86.2).
    pub fn conversation_commits(
        &self,
        conversation_id: &str,
    ) -> Result<Vec<ConversationCommitRecord>, LedgerError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(&format!(
            "SELECT {COMMIT_COLUMNS} FROM conversation_commits
             WHERE conversation_id = ?1 ORDER BY commit_ordinal"
        ))?;
        let rows = statement.query_map(params![conversation_id], row_to_commit)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Whether a conversation's durable lineage agrees with itself.
    ///
    /// TA §86.2 requires the latest `conversationRevision`, its rebase record,
    /// and its task links to agree before execution resumes.
    pub fn conversation_is_coherent(&self, conversation_id: &str) -> Result<bool, LedgerError> {
        let Some(record) = self.conversation(conversation_id)? else {
            return Ok(false);
        };
        if record.coherence != ConversationCoherence::Coherent {
            return Ok(false);
        }
        let commits = self.conversation_commits(conversation_id)?;
        let links = self.conversation_task_links(conversation_id)?;
        let rebases = self.conversation_rebase_records(conversation_id)?;
        let Some(latest) = commits.last() else {
            // A conversation that has never been continued is coherent as long
            // as its aggregate is.
            return Ok(true);
        };
        if latest.conversation_revision != record.conversation_revision
            || latest.expected_project_revision != record.expected_project_revision
        {
            return Ok(false);
        }
        let mut previous: Option<u64> = None;
        for commit in &commits {
            if let Some(previous) = previous
                && commit.conversation_revision != previous
                && commit.conversation_revision != previous + 1
            {
                return Ok(false);
            }
            previous = Some(commit.conversation_revision);
            if let Some(record_id) = &commit.rebase_record_id
                && !rebases.iter().any(|rebase| &rebase.record_id == record_id)
            {
                return Ok(false);
            }
            if !commit
                .task_link_ids
                .iter()
                .all(|link_id| links.iter().any(|link| &link.link_id == link_id))
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Resolve one Continue request against the durable conversation and commit
    /// its outcome (BS §82.1; TA §86.2, §86.5).
    ///
    /// The decision itself is computed by `ConversationContinuationResolver` in
    /// `nirman-context`, which owns the canonical aggregate; this method is the
    /// storage authority that loads the durable state, refuses a resolution the
    /// durable state does not permit, and commits the aggregate, the rebase
    /// record, the commit entry, and the continuation record atomically.
    ///
    /// It refuses when the conversation is not coherent, when a requirement or
    /// decision proposal is still unsettled, when a `USER_REQUIRED` rebase is
    /// still pending, and when the decision was resolved against older
    /// revisions. A refusal writes no state and is itself recorded as a durable
    /// `conversation.continuation_refused` event, so no rejection is silent.
    pub fn resolve_conversation_continuation(
        &self,
        commit: &ConversationContinuationCommit,
    ) -> Result<ConversationContinuationRecord, LedgerError> {
        let mut connection = self.lock_connection();
        let mut rejection: Option<(&'static str, String)> = None;
        let outcome = {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            match apply_continuation_commit(&transaction, commit, &mut rejection) {
                Ok(record) => {
                    transaction.commit()?;
                    Ok(record)
                }
                Err(error) => {
                    drop(transaction);
                    Err(error)
                }
            }
        };
        if let (Err(_), Some((code, conversation_id))) = (&outcome, rejection) {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            append_event(
                &transaction,
                &commit.project_id,
                next_sequence(&transaction, &commit.project_id)?,
                "conversation.continuation_refused",
                None,
                &serde_json::json!({
                    "conversationId": conversation_id,
                    "code": code,
                    "requestedOutcome": commit.outcome.as_str(),
                    "expectedProjectRevisionBefore": commit.expected_project_revision_before,
                    "conversationRevisionBefore": commit.conversation_revision_before,
                }),
                commit.committed_at,
            )?;
            transaction.commit()?;
        }
        outcome
    }

    /// Record a durable task instruction bound to a task and its revision.
    ///
    /// The instruction is a conversation message (`ConversationMessage`) whose
    /// `sourceEventId` is the event this call commits, and it is recorded
    /// against the task revision the caller observed. A task revision that has
    /// moved is refused rather than bound to work the user did not see
    /// (BS §82.1 triple revision invariant). The instruction never advances
    /// `conversationRevision`: only a committed Continue resolution does.
    pub fn record_task_instruction(
        &self,
        input: &TaskInstructionInput,
    ) -> Result<ConversationInstructionRecord, LedgerError> {
        if input.message_id.trim().is_empty() {
            return Err(LedgerError::MalformedConversation(
                "an instruction message needs an identity".to_owned(),
            ));
        }
        if input.content_reference.trim().is_empty() {
            return Err(LedgerError::MalformedConversation(
                "an instruction message needs a content reference".to_owned(),
            ));
        }
        let mut connection = self.lock_connection();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (project_id, mut body): (String, String) = transaction
            .query_row(
                "SELECT project_id, body FROM conversations WHERE conversation_id = ?1",
                params![input.conversation_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| LedgerError::ConversationNotFound(input.conversation_id.clone()))?;
        if project_id != input.project_id {
            return Err(LedgerError::ConversationNotFound(
                input.conversation_id.clone(),
            ));
        }
        // The task is the execution authority for its own revision.
        let (task_project, task_state, task_revision): (String, String, i64) = transaction
            .query_row(
                "SELECT project_id, state, revision FROM tasks WHERE task_id = ?1",
                params![input.task_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?
            .ok_or_else(|| LedgerError::TaskNotFound(input.task_id.clone()))?;
        if task_project != input.project_id {
            return Err(LedgerError::TaskNotFound(input.task_id.clone()));
        }
        if task_revision as u64 != input.task_revision {
            return Err(LedgerError::StaleTaskRevision {
                task_id: input.task_id.clone(),
                expected: input.task_revision,
                observed: task_revision as u64,
            });
        }
        let existing: Option<ConversationInstructionRecord> = transaction
            .query_row(
                &format!(
                    "SELECT {INSTRUCTION_COLUMNS} FROM conversation_instructions
                     WHERE conversation_id = ?1 AND message_id = ?2"
                ),
                params![input.conversation_id, input.message_id],
                row_to_instruction,
            )
            .optional()?;
        if let Some(existing) = existing {
            if existing.content_reference == input.content_reference
                && existing.task_id == input.task_id
                && existing.task_revision == input.task_revision
            {
                // The same instruction submitted twice is one instruction.
                return Ok(existing);
            }
            return Err(LedgerError::IdempotencyConflict(input.message_id.clone()));
        }
        let sequence = {
            let mut statement = transaction.prepare(
                "SELECT COALESCE(MAX(sequence), 0) + 1 FROM conversation_messages
                 WHERE conversation_id = ?1",
            )?;
            statement.query_row(params![input.conversation_id], |row| row.get::<_, i64>(0))? as u64
        };
        let sequence_event = next_sequence(&transaction, &input.project_id)?;
        let message = serde_json::json!({
            "messageId": input.message_id,
            "conversationId": input.conversation_id,
            "sequence": sequence,
            "role": input.role,
            "contentReference": input.content_reference,
            "attachmentIds": [],
            "sourceEventId": format!("{}-{}", input.project_id, sequence_event),
            "createdAt": input.created_at,
            "taskId": input.task_id,
            "taskRevision": input.task_revision,
        });
        let mut aggregate: serde_json::Value =
            serde_json::from_str(&body).map_err(json_decode_error)?;
        if let Some(object) = aggregate.as_object_mut() {
            match object
                .entry("messages")
                .or_insert_with(|| serde_json::Value::Array(Vec::new()))
            {
                serde_json::Value::Array(messages) => messages.push(message.clone()),
                _ => {
                    return Err(LedgerError::MalformedConversation(
                        "the aggregate's messages are not a list".to_owned(),
                    ));
                }
            }
            object.insert(
                "updatedAt".to_owned(),
                serde_json::Value::String(input.created_at.clone()),
            );
        }
        body = aggregate.to_string();
        let index = index_aggregate(&aggregate)?;
        transaction.execute(
            "UPDATE conversations
             SET body = ?2, message_count = ?3, updated_at = ?4
             WHERE conversation_id = ?1",
            params![
                input.conversation_id,
                body,
                index.messages.len() as i64,
                input.created_at
            ],
        )?;
        transaction.execute(
            "INSERT INTO conversation_messages
                (conversation_id, message_id, sequence, role, content_reference,
                 attachment_ids, source_event_id, created_at, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                input.conversation_id,
                input.message_id,
                sequence as i64,
                input.role,
                input.content_reference,
                "[]",
                message["sourceEventId"].as_str().unwrap_or_default(),
                input.created_at,
                message.to_string()
            ],
        )?;
        let instruction_id = format!("instruction-{}-{}", input.conversation_id, input.message_id);
        transaction.execute(
            "INSERT INTO conversation_instructions
                (instruction_id, conversation_id, project_id, task_id, task_revision,
                 message_id, content_reference, recorded_at, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                instruction_id,
                input.conversation_id,
                input.project_id,
                input.task_id,
                input.task_revision as i64,
                input.message_id,
                input.content_reference,
                input.now as i64,
                message.to_string()
            ],
        )?;
        append_event(
            &transaction,
            &input.project_id,
            sequence_event,
            "event.task_submit_instruction",
            Some(&input.task_id),
            &serde_json::json!({
                "conversationId": input.conversation_id,
                "taskId": input.task_id,
                "taskRevision": input.task_revision,
                "messageId": input.message_id,
                "sequence": sequence,
                "taskState": task_state,
            }),
            input.now,
        )?;
        let record = transaction.query_row(
            &format!(
                "SELECT {INSTRUCTION_COLUMNS} FROM conversation_instructions
                 WHERE instruction_id = ?1"
            ),
            params![instruction_id],
            row_to_instruction,
        )?;
        transaction.commit()?;
        Ok(record)
    }

    /// Every instruction submitted for a task, oldest first.
    pub fn conversation_instructions_for_task(
        &self,
        task_id: &str,
    ) -> Result<Vec<ConversationInstructionRecord>, LedgerError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(&format!(
            "SELECT {INSTRUCTION_COLUMNS} FROM conversation_instructions
             WHERE task_id = ?1 ORDER BY recorded_at, instruction_id"
        ))?;
        let rows = statement.query_map(params![task_id], row_to_instruction)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
}

/// Apply one Continue commit inside an open immediate transaction.
fn apply_continuation_commit(
    transaction: &rusqlite::Connection,
    commit: &ConversationContinuationCommit,
    rejection: &mut Option<(&'static str, String)>,
) -> Result<ConversationContinuationRecord, LedgerError> {
    let refuse = |code: &'static str,
                  conversation_id: &str,
                  error: LedgerError,
                  rejection: &mut Option<(&'static str, String)>| {
        *rejection = Some((code, conversation_id.to_owned()));
        error
    };
    let record: Option<(String, String, String, i64, String)> = transaction
        .query_row(
            "SELECT project_id, expected_project_revision, project_revision_id,
                    conversation_revision, coherence_state
             FROM conversations WHERE conversation_id = ?1",
            params![commit.conversation_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let Some((project_id, expected_project_revision, _project_revision_id, revision, coherence)) =
        record
    else {
        return Err(refuse(
            "UNKNOWN_CONVERSATION",
            &commit.conversation_id,
            LedgerError::ConversationNotFound(commit.conversation_id.clone()),
            rejection,
        ));
    };
    if project_id != commit.project_id {
        return Err(refuse(
            "UNKNOWN_CONVERSATION",
            &commit.conversation_id,
            LedgerError::ConversationNotFound(commit.conversation_id.clone()),
            rejection,
        ));
    }
    if coherence != ConversationCoherence::Coherent.as_str() {
        return Err(refuse(
            "INCOHERENT_CONVERSATION",
            &commit.conversation_id,
            LedgerError::ConversationIncoherent {
                conversation_id: commit.conversation_id.clone(),
                reason: "the stored aggregate is incoherent".to_owned(),
            },
            rejection,
        ));
    }
    // An unsettled proposal means the conversation has not converged on what
    // the work is, so it cannot continue (BS §82).
    let unsettled: Option<(String, String)> = transaction
        .query_row(
            "SELECT proposal_kind, proposal_id FROM conversation_proposals
             WHERE conversation_id = ?1 AND proposal_status IN ('PROPOSED', 'SUBMITTED')
             ORDER BY proposal_kind, ordinal LIMIT 1",
            params![commit.conversation_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((kind, proposal_id)) = unsettled {
        return Err(refuse(
            "UNSETTLED_PROPOSAL",
            &commit.conversation_id,
            LedgerError::ConversationUnsettledProposal {
                conversation_id: commit.conversation_id.clone(),
                kind,
                proposal_id,
            },
            rejection,
        ));
    }
    // A pending USER_REQUIRED conflict blocks every Continue path (BS §82.1).
    let pending: Option<String> = transaction
        .query_row(
            "SELECT record_id FROM conversation_rebase_records
             WHERE conversation_id = ?1 AND resolution IS NULL
             ORDER BY created_at, record_id LIMIT 1",
            params![commit.conversation_id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(record_id) = pending {
        return Err(refuse(
            "PENDING_USER_RESOLUTION",
            &commit.conversation_id,
            LedgerError::ConversationPendingUserResolution {
                conversation_id: commit.conversation_id.clone(),
                record_id,
            },
            rejection,
        ));
    }
    if commit.conversation_revision_before != revision as u64
        || commit.expected_project_revision_before != expected_project_revision
    {
        return Err(refuse(
            "STALE_DECISION",
            &commit.conversation_id,
            LedgerError::ConversationStaleDecision {
                conversation_id: commit.conversation_id.clone(),
            },
            rejection,
        ));
    }
    let rebase = match &commit.rebase_record {
        Some(body) => Some(parse_rebase_record(body)?),
        None => None,
    };
    let next_expected = match commit.outcome {
        ConversationOutcome::Continue => {
            if rebase.is_some() {
                return Err(refuse(
                    "INCOHERENT_OUTCOME",
                    &commit.conversation_id,
                    LedgerError::ConversationIncoherent {
                        conversation_id: commit.conversation_id.clone(),
                        reason: "a CONTINUE outcome writes no rebase record".to_owned(),
                    },
                    rejection,
                ));
            }
            if commit.expected_project_revision_after != commit.expected_project_revision_before
                || commit.conversation_revision_after != commit.conversation_revision_before
            {
                return Err(refuse(
                    "INCOHERENT_OUTCOME",
                    &commit.conversation_id,
                    LedgerError::ConversationIncoherent {
                        conversation_id: commit.conversation_id.clone(),
                        reason: "a CONTINUE outcome advances no revision".to_owned(),
                    },
                    rejection,
                ));
            }
            commit.expected_project_revision_before.clone()
        }
        ConversationOutcome::ReconcileRebase => {
            let Some(rebase) = &rebase else {
                return Err(refuse(
                    "INCOHERENT_OUTCOME",
                    &commit.conversation_id,
                    LedgerError::ConversationIncoherent {
                        conversation_id: commit.conversation_id.clone(),
                        reason: "a rebase outcome needs its rebase record".to_owned(),
                    },
                    rejection,
                ));
            };
            if rebase.from_project_revision != commit.expected_project_revision_before
                || rebase.to_project_revision != commit.expected_project_revision_after
            {
                return Err(refuse(
                    "INCOHERENT_OUTCOME",
                    &commit.conversation_id,
                    LedgerError::ConversationIncoherent {
                        conversation_id: commit.conversation_id.clone(),
                        reason: "the rebase record does not span the decision's revisions"
                            .to_owned(),
                    },
                    rejection,
                ));
            }
            if commit.conversation_revision_after != commit.conversation_revision_before + 1 {
                return Err(refuse(
                    "INCOHERENT_OUTCOME",
                    &commit.conversation_id,
                    LedgerError::ConversationIncoherent {
                        conversation_id: commit.conversation_id.clone(),
                        reason: "a rebase advances conversationRevision by exactly one".to_owned(),
                    },
                    rejection,
                ));
            }
            commit.expected_project_revision_after.clone()
        }
        ConversationOutcome::UserRequired => {
            let Some(rebase) = &rebase else {
                return Err(refuse(
                    "INCOHERENT_OUTCOME",
                    &commit.conversation_id,
                    LedgerError::ConversationIncoherent {
                        conversation_id: commit.conversation_id.clone(),
                        reason: "a USER_REQUIRED outcome records the conflict".to_owned(),
                    },
                    rejection,
                ));
            };
            if rebase.resolution.is_some() {
                return Err(refuse(
                    "INCOHERENT_OUTCOME",
                    &commit.conversation_id,
                    LedgerError::ConversationIncoherent {
                        conversation_id: commit.conversation_id.clone(),
                        reason: "a USER_REQUIRED conflict is recorded as pending".to_owned(),
                    },
                    rejection,
                ));
            }
            if commit.expected_project_revision_after != commit.expected_project_revision_before
                || commit.conversation_revision_after != commit.conversation_revision_before
            {
                return Err(refuse(
                    "INCOHERENT_OUTCOME",
                    &commit.conversation_id,
                    LedgerError::ConversationIncoherent {
                        conversation_id: commit.conversation_id.clone(),
                        reason: "a USER_REQUIRED outcome advances no revision".to_owned(),
                    },
                    rejection,
                ));
            }
            commit.expected_project_revision_before.clone()
        }
    };
    let mut rebase_record_id = None;
    if let Some(rebase) = &rebase {
        transaction.execute(
            "INSERT INTO conversation_rebase_records
                (record_id, conversation_id, from_project_revision, to_project_revision,
                 resolution, created_at, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                rebase.record_id,
                commit.conversation_id,
                rebase.from_project_revision,
                rebase.to_project_revision,
                rebase.resolution,
                rebase.created_at,
                rebase.body.to_string()
            ],
        )?;
        rebase_record_id = Some(rebase.record_id.clone());
    }
    // The aggregate advances only for a committed rebase (BS §82.1).
    if commit.outcome == ConversationOutcome::ReconcileRebase {
        transaction.execute(
            "UPDATE conversations
             SET expected_project_revision = ?2, project_revision_id = ?3,
                 conversation_revision = ?4
             WHERE conversation_id = ?1",
            params![
                commit.conversation_id,
                next_expected,
                commit.expected_project_revision_after,
                commit.conversation_revision_after as i64
            ],
        )?;
        let body: String = transaction.query_row(
            "SELECT body FROM conversations WHERE conversation_id = ?1",
            params![commit.conversation_id],
            |row| row.get(0),
        )?;
        let mut aggregate: serde_json::Value =
            serde_json::from_str(&body).map_err(json_decode_error)?;
        if let Some(object) = aggregate.as_object_mut() {
            object.insert(
                "expectedProjectRevision".to_owned(),
                serde_json::Value::String(commit.expected_project_revision_after.clone()),
            );
            object.insert(
                "projectRevisionId".to_owned(),
                serde_json::Value::String(commit.expected_project_revision_after.clone()),
            );
            object.insert(
                "conversationRevision".to_owned(),
                serde_json::Value::from(commit.conversation_revision_after),
            );
        }
        transaction.execute(
            "UPDATE conversations SET body = ?2 WHERE conversation_id = ?1",
            params![commit.conversation_id, aggregate.to_string()],
        )?;
        // The commit entry is the durable proof the rebase happened (TA §86.2).
        let link_ids: Vec<String> = {
            let mut statement = transaction.prepare(
                "SELECT link_id FROM conversation_task_links
                 WHERE conversation_id = ?1 ORDER BY link_id",
            )?;
            let rows = statement.query_map(params![commit.conversation_id], |row| {
                row.get::<_, String>(0)
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let ordinal: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(commit_ordinal), 0) + 1 FROM conversation_commits
             WHERE conversation_id = ?1",
            params![commit.conversation_id],
            |row| row.get(0),
        )?;
        transaction.execute(
            "INSERT INTO conversation_commits
                (conversation_id, commit_ordinal, conversation_revision,
                 expected_project_revision, rebase_record_id, task_link_ids, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                commit.conversation_id,
                ordinal,
                commit.conversation_revision_after as i64,
                commit.expected_project_revision_after,
                rebase_record_id,
                serde_json::to_string(&link_ids).map_err(json_encode_error)?,
                commit.committed_at as i64
            ],
        )?;
    }
    // The identity is the conversation's commit ordinal, so two resolutions
    // commit in one second still name distinct records.
    let continuation_ordinal: i64 = transaction.query_row(
        "SELECT COUNT(*) + 1 FROM conversation_continuations WHERE conversation_id = ?1",
        params![commit.conversation_id],
        |row| row.get(0),
    )?;
    let continuation_id = format!(
        "continuation-{}-{continuation_ordinal}",
        commit.conversation_id
    );
    let decision = serde_json::json!({
        "outcome": commit.outcome.as_str(),
        "revisionState": commit.revision_state.as_str(),
        "expectedProjectRevisionBefore": commit.expected_project_revision_before,
        "expectedProjectRevisionAfter": commit.expected_project_revision_after,
        "conversationRevisionBefore": commit.conversation_revision_before,
        "conversationRevisionAfter": commit.conversation_revision_after,
        "rebaseRecord": rebase.as_ref().map(|record| record.body.clone()),
        "reason": commit.reason,
    });
    transaction.execute(
        "INSERT INTO conversation_continuations
            (continuation_id, conversation_id, outcome, revision_state,
             expected_project_revision_before, expected_project_revision_after,
             conversation_revision_before, conversation_revision_after,
             rebase_record_id, reason, committed_at, body)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            continuation_id,
            commit.conversation_id,
            commit.outcome.as_str(),
            commit.revision_state.as_str(),
            commit.expected_project_revision_before,
            commit.expected_project_revision_after,
            commit.conversation_revision_before as i64,
            commit.conversation_revision_after as i64,
            rebase_record_id,
            commit.reason,
            commit.committed_at as i64,
            decision.to_string()
        ],
    )?;
    append_event(
        transaction,
        &commit.project_id,
        next_sequence(transaction, &commit.project_id)?,
        "event.conversation_continue",
        None,
        &serde_json::json!({
            "conversationId": commit.conversation_id,
            "continuationId": continuation_id,
            "outcome": commit.outcome.as_str(),
            "revisionState": commit.revision_state.as_str(),
            "expectedProjectRevisionBefore": commit.expected_project_revision_before,
            "expectedProjectRevisionAfter": commit.expected_project_revision_after,
            "conversationRevisionBefore": commit.conversation_revision_before,
            "conversationRevisionAfter": commit.conversation_revision_after,
            "rebaseRecordId": rebase_record_id,
        }),
        commit.committed_at,
    )?;
    Ok(transaction.query_row(
        &format!(
            "SELECT {CONTINUATION_COLUMNS} FROM conversation_continuations
             WHERE continuation_id = ?1"
        ),
        params![continuation_id],
        row_to_continuation,
    )?)
}
