//! Durable conversation context and the Continue revision state machine
//! (BS §82, TA §86; M121).
//!
//! A `Conversation` is a durable product object owning conversational lineage
//! only. It is not a memory, context, task, or project authority: requirements
//! and decisions are *proposal envelopes* until `ConstraintRegistry` admits
//! them, and attachment transmission delegates to `ContextGovernance`.
//!
//! The Continue state machine is exactly:
//!
//! ```text
//! MATCH → CONTINUE
//! MISMATCH + safely reconcilable → RECONCILE/REBASE
//! MISMATCH + unresolved contradiction → USER_REQUIRED
//! ```
//!
//! `conversationRevision` advances only when the resolver commits a new
//! durable conversation state. A `USER_REQUIRED` outcome never advances
//! `expectedProjectRevision` or `conversationRevision` (BS §82.1).

use std::collections::HashMap;

/// The role of one conversation message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum MessageRole {
    /// The user.
    #[default]
    User,
    /// The assistant or a worker acting for it.
    Assistant,
    /// Runtime or system instruction.
    System,
    /// A tool result.
    Tool,
}

impl MessageRole {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "USER",
            Self::Assistant => "ASSISTANT",
            Self::System => "SYSTEM",
            Self::Tool => "TOOL",
        }
    }
}

/// The lifecycle of an attachment (TA §86.2): `ACTIVE → DELETED`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum AttachmentDeletionStatus {
    /// The attachment is available.
    #[default]
    Active,
    /// The attachment is tombstoned.
    Deleted,
}

impl AttachmentDeletionStatus {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "ACTIVE",
            Self::Deleted => "DELETED",
        }
    }
}

/// The admission status of a conversation-local proposal.
///
/// `ADMITTED` is reachable only through a `ConstraintRegistry` admission
/// result; a conversation cannot set it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum ProposalStatus {
    /// Drafted in the conversation.
    #[default]
    Proposed,
    /// Submitted for admission.
    Submitted,
    /// Admitted by `ConstraintRegistry`, with a canonical identity.
    Admitted,
    /// Rejected.
    Rejected,
    /// Withdrawn.
    Withdrawn,
}

impl ProposalStatus {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Proposed => "PROPOSED",
            Self::Submitted => "SUBMITTED",
            Self::Admitted => "ADMITTED",
            Self::Rejected => "REJECTED",
            Self::Withdrawn => "WITHDRAWN",
        }
    }
}

/// The status of a conversation suggestion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum SuggestionStatus {
    /// Offered, not yet answered.
    #[default]
    Proposed,
    /// Accepted by the user.
    Accepted,
    /// Rejected by the user.
    Rejected,
}

impl SuggestionStatus {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Proposed => "PROPOSED",
            Self::Accepted => "ACCEPTED",
            Self::Rejected => "REJECTED",
        }
    }
}

/// One durable message (`ConversationMessage`, TA §86.1).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConversationMessage {
    /// `messageId`.
    pub message_id: String,
    /// `conversationId`.
    pub conversation_id: String,
    /// `sequence`.
    pub sequence: u64,
    /// `role`.
    pub role: MessageRole,
    /// `contentReference` to the durable message body.
    pub content_reference: String,
    /// `attachmentIds`.
    pub attachment_ids: Vec<String>,
    /// `sourceEventId` of the control-plane event that produced the message.
    pub source_event_id: String,
    /// `createdAt`.
    pub created_at: String,
}

/// One durable attachment (`ConversationAttachment`, BS §82).
///
/// `providerTransmissionPolicy` delegates to `ContextGovernance` and
/// `ProviderContextEnvelope.transmissionDecision`; this record creates no
/// second transmission authority.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConversationAttachment {
    /// `attachmentId`.
    pub attachment_id: String,
    /// `contentHash`.
    pub content_hash: String,
    /// `mimeType`.
    pub mime_type: String,
    /// `sizeBytes`.
    pub size_bytes: u64,
    /// `storageOwner`.
    pub storage_owner: String,
    /// `privacyClassification`.
    pub privacy_classification: String,
    /// `deletionStatus`.
    pub deletion_status: AttachmentDeletionStatus,
    /// `projectIsolation` scope.
    pub project_isolation: String,
    /// `providerTransmissionPolicy`, a reference to the governance decision.
    pub provider_transmission_policy: String,
    /// `revisionBinding`.
    pub revision_binding: String,
    /// `createdAt`.
    pub created_at: String,
}

impl ConversationAttachment {
    /// Whether the attachment is still available.
    pub fn is_active(&self) -> bool {
        self.deletion_status == AttachmentDeletionStatus::Active
    }

    /// Tombstone the attachment. `ACTIVE → DELETED` is the only transition.
    pub fn delete(&mut self) -> Result<(), ConversationError> {
        if self.deletion_status == AttachmentDeletionStatus::Deleted {
            return Err(ConversationError::InvalidAttachmentTransition);
        }
        self.deletion_status = AttachmentDeletionStatus::Deleted;
        Ok(())
    }
}

/// A conversation-local requirement proposal (`ConversationRequirement`).
///
/// It is not a settled requirement, even when admitted; after admission all
/// settled reads resolve through `ConstructionRequirement`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConversationRequirement {
    /// `proposalId`.
    pub proposal_id: String,
    /// `proposedStatement`.
    pub proposed_statement: String,
    /// `proposedAcceptanceCriteria`.
    pub proposed_acceptance_criteria: Vec<String>,
    /// `proposalStatus`.
    pub proposal_status: ProposalStatus,
    /// `canonicalRequirementId`, set only by `ConstraintRegistry` admission.
    pub canonical_requirement_id: Option<String>,
    /// `sourceMessageId`.
    pub source_message_id: String,
    /// `sourceEvidenceIds`.
    pub source_evidence_ids: Vec<String>,
    /// `proposedParentRequirementIds`.
    pub proposed_parent_requirement_ids: Vec<String>,
    /// `proposedDerivationKinds`.
    pub proposed_derivation_kinds: Vec<String>,
    /// `proposedBy`.
    pub proposed_by: String,
    /// `submittedAt`.
    pub submitted_at: Option<String>,
    /// `resolvedAt`.
    pub resolved_at: Option<String>,
}

impl ConversationRequirement {
    /// Move `PROPOSED → SUBMITTED`. Only this transition is conversation-owned.
    pub fn submit(&mut self, at: impl Into<String>) -> Result<(), ConversationError> {
        if self.proposal_status != ProposalStatus::Proposed {
            return Err(ConversationError::InvalidProposalTransition);
        }
        self.proposal_status = ProposalStatus::Submitted;
        self.submitted_at = Some(at.into());
        Ok(())
    }

    /// Record a `ConstraintRegistry` admission result.
    ///
    /// Only a submitted proposal can be admitted, and the canonical identity
    /// is required. The conversation never decides admission itself.
    pub fn admit(
        &mut self,
        canonical_requirement_id: impl Into<String>,
        at: impl Into<String>,
    ) -> Result<(), ConversationError> {
        if self.proposal_status != ProposalStatus::Submitted {
            return Err(ConversationError::InvalidProposalTransition);
        }
        self.proposal_status = ProposalStatus::Admitted;
        self.canonical_requirement_id = Some(canonical_requirement_id.into());
        self.resolved_at = Some(at.into());
        Ok(())
    }

    /// Reject the proposal. Rejection creates no canonical identity.
    pub fn reject(&mut self, at: impl Into<String>) -> Result<(), ConversationError> {
        if !matches!(
            self.proposal_status,
            ProposalStatus::Proposed | ProposalStatus::Submitted
        ) {
            return Err(ConversationError::InvalidProposalTransition);
        }
        self.proposal_status = ProposalStatus::Rejected;
        self.canonical_requirement_id = None;
        self.resolved_at = Some(at.into());
        Ok(())
    }

    /// Withdraw the proposal. Withdrawal creates no canonical identity.
    pub fn withdraw(&mut self, at: impl Into<String>) -> Result<(), ConversationError> {
        if !matches!(
            self.proposal_status,
            ProposalStatus::Proposed | ProposalStatus::Submitted
        ) {
            return Err(ConversationError::InvalidProposalTransition);
        }
        self.proposal_status = ProposalStatus::Withdrawn;
        self.canonical_requirement_id = None;
        self.resolved_at = Some(at.into());
        Ok(())
    }
}

/// A conversation-local decision proposal (`ConversationDecision`).
///
/// It is not a locked decision. Only `ConstraintRegistry` may admit it as a
/// canonical `LockedDecision` and populate `canonicalDecisionId`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConversationDecision {
    /// `proposalId`.
    pub proposal_id: String,
    /// `proposedStatement`.
    pub proposed_statement: String,
    /// `proposedRationale`.
    pub proposed_rationale: String,
    /// `proposalStatus`.
    pub proposal_status: ProposalStatus,
    /// `canonicalDecisionId`, set only by `ConstraintRegistry` admission.
    pub canonical_decision_id: Option<String>,
    /// `sourceMessageId`.
    pub source_message_id: String,
    /// `sourceEvidenceIds`.
    pub source_evidence_ids: Vec<String>,
    /// `proposedSupersedesDecisionIds`.
    pub proposed_supersedes_decision_ids: Vec<String>,
    /// `proposedBy`.
    pub proposed_by: String,
    /// `submittedAt`.
    pub submitted_at: Option<String>,
    /// `resolvedAt`.
    pub resolved_at: Option<String>,
}

impl ConversationDecision {
    /// Move `PROPOSED → SUBMITTED`.
    pub fn submit(&mut self, at: impl Into<String>) -> Result<(), ConversationError> {
        if self.proposal_status != ProposalStatus::Proposed {
            return Err(ConversationError::InvalidProposalTransition);
        }
        self.proposal_status = ProposalStatus::Submitted;
        self.submitted_at = Some(at.into());
        Ok(())
    }

    /// Record a `ConstraintRegistry` admission result.
    pub fn admit(
        &mut self,
        canonical_decision_id: impl Into<String>,
        at: impl Into<String>,
    ) -> Result<(), ConversationError> {
        if self.proposal_status != ProposalStatus::Submitted {
            return Err(ConversationError::InvalidProposalTransition);
        }
        self.proposal_status = ProposalStatus::Admitted;
        self.canonical_decision_id = Some(canonical_decision_id.into());
        self.resolved_at = Some(at.into());
        Ok(())
    }

    /// Reject the proposal.
    pub fn reject(&mut self, at: impl Into<String>) -> Result<(), ConversationError> {
        if !matches!(
            self.proposal_status,
            ProposalStatus::Proposed | ProposalStatus::Submitted
        ) {
            return Err(ConversationError::InvalidProposalTransition);
        }
        self.proposal_status = ProposalStatus::Rejected;
        self.canonical_decision_id = None;
        self.resolved_at = Some(at.into());
        Ok(())
    }

    /// Withdraw the proposal.
    pub fn withdraw(&mut self, at: impl Into<String>) -> Result<(), ConversationError> {
        if !matches!(
            self.proposal_status,
            ProposalStatus::Proposed | ProposalStatus::Submitted
        ) {
            return Err(ConversationError::InvalidProposalTransition);
        }
        self.proposal_status = ProposalStatus::Withdrawn;
        self.canonical_decision_id = None;
        self.resolved_at = Some(at.into());
        Ok(())
    }
}

/// One conversation suggestion (`ConversationSuggestion`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConversationSuggestion {
    /// `suggestionId`.
    pub suggestion_id: String,
    /// `status`.
    pub status: SuggestionStatus,
    /// `proposedBy`.
    pub proposed_by: String,
    /// `acceptedAt`.
    pub accepted_at: Option<String>,
    /// `rejectedAt`.
    pub rejected_at: Option<String>,
    /// `resultingTaskIds`.
    pub resulting_task_ids: Vec<String>,
}

/// One durable task-lineage link (`ConversationTaskLink`, TA §86.1).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConversationTaskLink {
    /// `linkId`.
    pub link_id: String,
    /// `conversationId`.
    pub conversation_id: String,
    /// `taskId`.
    pub task_id: String,
    /// `relationship`.
    pub relationship: String,
    /// `projectRevision`.
    pub project_revision: String,
    /// `createdAt`.
    pub created_at: String,
}

/// One requirement lineage index (`ConversationRequirementIndex`).
///
/// It references a canonical `ConstraintRegistry` record and carries no
/// second copy of its content.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConversationRequirementIndex {
    /// `requirementId`.
    pub requirement_id: String,
    /// `sourceMessageId`.
    pub source_message_id: String,
    /// `canonicalRequirementId`.
    pub canonical_requirement_id: String,
    /// `status`.
    pub status: String,
}

/// One decision lineage index (`ConversationDecisionIndex`).
///
/// `locked` is read from the canonical `LockedDecision`; the conversation
/// never sets it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConversationDecisionIndex {
    /// `decisionId`.
    pub decision_id: String,
    /// `sourceMessageId`.
    pub source_message_id: String,
    /// `canonicalDecisionId`.
    pub canonical_decision_id: String,
    /// `locked`, read from `ConstraintRegistry`.
    pub locked: bool,
}

/// The resolution state of a rebase record.
///
/// `None` means the conflict is pending, as recorded for a `USER_REQUIRED`
/// outcome; `Some` carries the resolution text once it is resolved.
pub type RebaseResolution = Option<String>;

/// One durable rebase record (`ConversationRebaseRecord`, TA §86.1).
///
/// Written for every `RECONCILE/REBASE` and every `USER_REQUIRED` outcome.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConversationRebaseRecord {
    /// `recordId`.
    pub record_id: String,
    /// `conversationId`.
    pub conversation_id: String,
    /// `fromProjectRevision`.
    pub from_project_revision: String,
    /// `toProjectRevision`.
    pub to_project_revision: String,
    /// `reason`.
    pub reason: String,
    /// `affectedTaskIds`.
    pub affected_task_ids: Vec<String>,
    /// `conflictingRequirementIds`.
    pub conflicting_requirement_ids: Vec<String>,
    /// `resolution`; `None` while pending.
    pub resolution: RebaseResolution,
    /// `createdAt`.
    pub created_at: String,
}

impl ConversationRebaseRecord {
    /// Whether the conflict is still pending.
    pub fn is_pending(&self) -> bool {
        self.resolution.is_none()
    }
}

/// The durable Conversation aggregate (`Conversation`, BS §82).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Conversation {
    /// `conversationId`.
    pub conversation_id: String,
    /// `projectId`.
    pub project_id: String,
    /// `messages`.
    pub messages: Vec<ConversationMessage>,
    /// `attachments`.
    pub attachments: Vec<ConversationAttachment>,
    /// `requirements`, lineage indexes only.
    pub requirements: Vec<ConversationRequirementIndex>,
    /// `requirementProposals`, never canonical requirements.
    pub requirement_proposals: Vec<ConversationRequirement>,
    /// `decisions`, lineage indexes only.
    pub decisions: Vec<ConversationDecisionIndex>,
    /// `decisionProposals`, never canonical locked decisions.
    pub decision_proposals: Vec<ConversationDecision>,
    /// `acceptedSuggestions`.
    pub accepted_suggestions: Vec<ConversationSuggestion>,
    /// `rejectedSuggestions`.
    pub rejected_suggestions: Vec<ConversationSuggestion>,
    /// `activeGoal`.
    pub active_goal: Option<String>,
    /// `projectRevisionId`, the referenced project revision.
    pub project_revision_id: String,
    /// `expectedProjectRevision`, the revision Continue is evaluated against.
    pub expected_project_revision: String,
    /// `conversationRevision`.
    pub conversation_revision: u64,
    /// `taskLineage`.
    pub task_lineage: Vec<ConversationTaskLink>,
    /// `createdAt`.
    pub created_at: String,
    /// `updatedAt`.
    pub updated_at: String,
}

impl Conversation {
    /// A new empty conversation bound to `expected_project_revision`.
    pub fn new(
        conversation_id: impl Into<String>,
        project_id: impl Into<String>,
        expected_project_revision: impl Into<String>,
    ) -> Self {
        let expected = expected_project_revision.into();
        Self {
            conversation_id: conversation_id.into(),
            project_id: project_id.into(),
            project_revision_id: expected.clone(),
            expected_project_revision: expected,
            ..Self::default()
        }
    }

    /// The attachment with `attachment_id`, if present.
    pub fn attachment(&self, attachment_id: &str) -> Option<&ConversationAttachment> {
        self.attachments
            .iter()
            .find(|attachment| attachment.attachment_id == attachment_id)
    }

    /// The message with `message_id`, if present.
    pub fn message(&self, message_id: &str) -> Option<&ConversationMessage> {
        self.messages
            .iter()
            .find(|message| message.message_id == message_id)
    }

    /// Settled requirements referenced by lineage index.
    pub fn settled_requirement_ids(&self) -> Vec<&str> {
        self.requirements
            .iter()
            .map(|index| index.canonical_requirement_id.as_str())
            .collect()
    }

    /// Locked decisions referenced by lineage index.
    pub fn locked_decision_ids(&self) -> Vec<&str> {
        self.decisions
            .iter()
            .filter(|index| index.locked)
            .map(|index| index.canonical_decision_id.as_str())
            .collect()
    }

    /// Whether the conversation carries a coherent durable identity.
    pub fn is_coherent(&self) -> bool {
        !self.conversation_id.trim().is_empty()
            && !self.project_id.trim().is_empty()
            && !self.expected_project_revision.trim().is_empty()
            && self
                .messages
                .iter()
                .all(|message| message.conversation_id == self.conversation_id)
            && self
                .requirement_proposals
                .iter()
                .all(|proposal| match proposal.proposal_status {
                    ProposalStatus::Admitted => proposal.canonical_requirement_id.is_some(),
                    _ => proposal.canonical_requirement_id.is_none(),
                })
            && self
                .decision_proposals
                .iter()
                .all(|proposal| match proposal.proposal_status {
                    ProposalStatus::Admitted => proposal.canonical_decision_id.is_some(),
                    _ => proposal.canonical_decision_id.is_none(),
                })
    }

    /// Apply a committed continuation decision to this aggregate.
    ///
    /// Only a `RECONCILE/REBASE` outcome advances `expectedProjectRevision`
    /// and `conversationRevision`. `USER_REQUIRED` never advances either.
    pub fn apply_continuation(
        &mut self,
        decision: &ContinuationDecision,
    ) -> Result<(), ConversationError> {
        if decision.conversation_revision_before != self.conversation_revision
            || decision.expected_project_revision_before != self.expected_project_revision
        {
            return Err(ConversationError::StaleDecision);
        }
        match decision.outcome {
            ContinuationOutcome::Continue => {}
            ContinuationOutcome::ReconcileRebase => {
                let record = decision
                    .rebase_record
                    .as_ref()
                    .ok_or(ConversationError::IncoherentState)?;
                if record.from_project_revision != self.expected_project_revision
                    || record.to_project_revision != decision.expected_project_revision_after
                {
                    return Err(ConversationError::IncoherentState);
                }
                self.expected_project_revision = decision.expected_project_revision_after.clone();
                self.project_revision_id = decision.expected_project_revision_after.clone();
                self.conversation_revision = decision.conversation_revision_after;
            }
            ContinuationOutcome::UserRequired => {
                if decision.expected_project_revision_after != self.expected_project_revision
                    || decision.conversation_revision_after != self.conversation_revision
                {
                    return Err(ConversationError::IncoherentState);
                }
            }
        }
        if !self.is_coherent() {
            return Err(ConversationError::IncoherentState);
        }
        Ok(())
    }
}

/// The revision consistency of BS §82.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum RevisionConsistency {
    /// `expectedProjectRevision == Project.currentRevision`.
    #[default]
    Match,
    /// Revisions differ and the intervening changes are safely reconcilable.
    Mismatch,
    /// Revisions differ and the intervening changes conflict with settled
    /// requirements or locked decisions.
    Unresolvable,
}

impl RevisionConsistency {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Match => "MATCH",
            Self::Mismatch => "MISMATCH",
            Self::Unresolvable => "UNRESOLVABLE",
        }
    }
}

/// The Continue outcome of BS §82.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum ContinuationOutcome {
    /// Continue against the current revision.
    #[default]
    Continue,
    /// Reconcile and rebase onto the current revision.
    ReconcileRebase,
    /// Halt for explicit user resolution.
    UserRequired,
}

impl ContinuationOutcome {
    /// The canonical token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Continue => "CONTINUE",
            Self::ReconcileRebase => "RECONCILE/REBASE",
            Self::UserRequired => "USER_REQUIRED",
        }
    }
}

/// The intervening changes between the expected and the current revision.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InterveningChanges {
    /// Intervening `ConstructionTransaction` ids.
    pub construction_transaction_ids: Vec<String>,
    /// Intervening `ChangeImpactReport` ids.
    pub change_report_ids: Vec<String>,
    /// Whether a change conflicts with a settled conversation requirement.
    pub conflicts_with_settled_requirements: bool,
    /// Whether a change modifies a user-locked decision.
    pub modifies_locked_decisions: bool,
}

impl InterveningChanges {
    /// Classify the revision consistency.
    pub fn classify(&self, expected: &str, current: &str) -> RevisionConsistency {
        if expected == current {
            RevisionConsistency::Match
        } else if self.conflicts_with_settled_requirements || self.modifies_locked_decisions {
            RevisionConsistency::Unresolvable
        } else {
            RevisionConsistency::Mismatch
        }
    }
}

/// The decision produced by one Continue resolution.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContinuationDecision {
    /// The outcome.
    pub outcome: ContinuationOutcome,
    /// The revision consistency it was derived from.
    pub revision_state: RevisionConsistency,
    /// `expectedProjectRevision` before the decision.
    pub expected_project_revision_before: String,
    /// `expectedProjectRevision` after a committed rebase.
    pub expected_project_revision_after: String,
    /// `conversationRevision` before the decision.
    pub conversation_revision_before: u64,
    /// `conversationRevision` after a committed rebase.
    pub conversation_revision_after: u64,
    /// The rebase record to persist, for `RECONCILE/REBASE` and
    /// `USER_REQUIRED`.
    pub rebase_record: Option<ConversationRebaseRecord>,
    /// A human-readable explanation.
    pub reason: String,
}

impl ContinuationDecision {
    /// Whether the decision may execute a Continue path.
    pub fn may_continue(&self) -> bool {
        matches!(
            self.outcome,
            ContinuationOutcome::Continue | ContinuationOutcome::ReconcileRebase
        )
    }
}

/// Resolves Continue against durable conversation and project state
/// (TA §86.2; the `ConversationResolver` of BS §82.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ConversationContinuationResolver;

impl ConversationContinuationResolver {
    /// A resolver.
    pub const fn new() -> Self {
        Self
    }

    /// Resolve one Continue request.
    ///
    /// `current_project_revision` is the authoritative
    /// `Project.currentRevision`. `record_id` and `created_at` identify the
    /// `ConversationRebaseRecord` when one is produced.
    pub fn resolve(
        &self,
        conversation: &Conversation,
        current_project_revision: &str,
        intervening: &InterveningChanges,
        record_id: impl Into<String>,
        created_at: impl Into<String>,
    ) -> ContinuationDecision {
        let expected = conversation.expected_project_revision.clone();
        let revision_state = intervening.classify(&expected, current_project_revision);
        let affected_task_ids: Vec<String> = conversation
            .task_lineage
            .iter()
            .map(|link| link.task_id.clone())
            .collect();
        let conflicting_requirement_ids: Vec<String> =
            if revision_state == RevisionConsistency::Unresolvable {
                conversation
                    .settled_requirement_ids()
                    .into_iter()
                    .map(str::to_string)
                    .collect()
            } else {
                Vec::new()
            };
        let make_record =
            |from: &str, reason: &str, resolution: RebaseResolution| -> ConversationRebaseRecord {
                ConversationRebaseRecord {
                    record_id: record_id.into(),
                    conversation_id: conversation.conversation_id.clone(),
                    from_project_revision: from.to_string(),
                    to_project_revision: current_project_revision.to_string(),
                    reason: reason.to_string(),
                    affected_task_ids: affected_task_ids.clone(),
                    conflicting_requirement_ids: conflicting_requirement_ids.clone(),
                    resolution,
                    created_at: created_at.into(),
                }
            };
        match revision_state {
            RevisionConsistency::Match => ContinuationDecision {
                outcome: ContinuationOutcome::Continue,
                revision_state,
                expected_project_revision_before: expected.clone(),
                expected_project_revision_after: expected,
                conversation_revision_before: conversation.conversation_revision,
                conversation_revision_after: conversation.conversation_revision,
                rebase_record: None,
                reason: "conversation and project revisions match".to_string(),
            },
            RevisionConsistency::Mismatch => ContinuationDecision {
                outcome: ContinuationOutcome::ReconcileRebase,
                revision_state,
                expected_project_revision_before: expected.clone(),
                expected_project_revision_after: current_project_revision.to_string(),
                conversation_revision_before: conversation.conversation_revision,
                conversation_revision_after: conversation.conversation_revision + 1,
                rebase_record: Some(make_record(
                    &expected,
                    "non-conflicting intervening changes",
                    Some("rebased to the current project revision".to_string()),
                )),
                reason: format!(
                    "revisions differ and {} intervening transactions are reconcilable",
                    intervening.construction_transaction_ids.len()
                ),
            },
            RevisionConsistency::Unresolvable => ContinuationDecision {
                outcome: ContinuationOutcome::UserRequired,
                revision_state,
                expected_project_revision_before: expected.clone(),
                expected_project_revision_after: expected.clone(),
                conversation_revision_before: conversation.conversation_revision,
                conversation_revision_after: conversation.conversation_revision,
                rebase_record: Some(make_record(
                    &expected,
                    "intervening changes conflict with settled requirements or locked decisions",
                    None,
                )),
                reason: "unresolved contradiction requires user resolution".to_string(),
            },
        }
    }
}

/// Why a conversation operation was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ConversationError {
    /// The decision was resolved against an older conversation state.
    #[default]
    StaleDecision,
    /// The aggregate or decision is internally inconsistent.
    IncoherentState,
    /// A proposal transition is not permitted.
    InvalidProposalTransition,
    /// An attachment transition is not permitted.
    InvalidAttachmentTransition,
    /// The conversation is unknown to the store.
    UnknownConversation,
    /// A pending `USER_REQUIRED` rebase blocks continuation.
    PendingUserResolution,
    /// A stored commit does not agree with its rebase record or task links.
    CommitHistoryIncoherent,
}

impl ConversationError {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StaleDecision => "STALE_DECISION",
            Self::IncoherentState => "INCOHERENT_STATE",
            Self::InvalidProposalTransition => "INVALID_PROPOSAL_TRANSITION",
            Self::InvalidAttachmentTransition => "INVALID_ATTACHMENT_TRANSITION",
            Self::UnknownConversation => "UNKNOWN_CONVERSATION",
            Self::PendingUserResolution => "PENDING_USER_RESOLUTION",
            Self::CommitHistoryIncoherent => "COMMIT_HISTORY_INCOHERENT",
        }
    }
}

impl std::fmt::Display for ConversationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::error::Error for ConversationError {}

/// One durable commit of conversation state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationCommit {
    /// The conversation revision after the commit.
    pub conversation_revision: u64,
    /// The expected project revision after the commit.
    pub expected_project_revision: String,
    /// The rebase record committed with it, if any.
    pub rebase_record_id: Option<String>,
    /// The task-lineage link ids visible at the commit.
    pub task_link_ids: Vec<String>,
    /// The aggregate at the commit.
    pub snapshot: Conversation,
}

/// A durable conversation store boundary (M121).
///
/// This in-memory implementation is the boundary used by tests and callers
/// that do not own the SQLite ledger; the runtime's durable implementation
/// lives with the control plane. It commits a Continue resolution atomically:
/// the aggregate, its rebase record, and its commit entry either all change
/// or none do.
#[derive(Debug, Clone, Default)]
pub struct InMemoryConversationStore {
    conversations: HashMap<String, Conversation>,
    rebase_records: Vec<ConversationRebaseRecord>,
    commits: HashMap<String, Vec<ConversationCommit>>,
}

impl InMemoryConversationStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert or replace a conversation, recording its initial commit.
    pub fn insert(&mut self, conversation: Conversation) {
        let commit = ConversationCommit {
            conversation_revision: conversation.conversation_revision,
            expected_project_revision: conversation.expected_project_revision.clone(),
            rebase_record_id: None,
            task_link_ids: conversation
                .task_lineage
                .iter()
                .map(|link| link.link_id.clone())
                .collect(),
            snapshot: conversation.clone(),
        };
        self.commits
            .entry(conversation.conversation_id.clone())
            .or_default()
            .push(commit);
        self.conversations
            .insert(conversation.conversation_id.clone(), conversation);
    }

    /// Read a conversation.
    pub fn get(&self, conversation_id: &str) -> Option<&Conversation> {
        self.conversations.get(conversation_id)
    }

    /// Every rebase record held for `conversation_id`, in commit order.
    pub fn rebase_records(&self, conversation_id: &str) -> Vec<&ConversationRebaseRecord> {
        self.rebase_records
            .iter()
            .filter(|record| record.conversation_id == conversation_id)
            .collect()
    }

    /// The pending `USER_REQUIRED` rebase record for `conversation_id`.
    pub fn pending_rebase(&self, conversation_id: &str) -> Option<&ConversationRebaseRecord> {
        self.rebase_records
            .iter()
            .find(|record| record.is_pending() && record.conversation_id == conversation_id)
    }

    /// Record the user's resolution of the pending rebase conflict.
    ///
    /// The aggregate is not advanced here: a later Continue resolution against
    /// the current project revision produces the committed rebase.
    pub fn resolve_pending_rebase(
        &mut self,
        record_id: &str,
        resolution: impl Into<String>,
    ) -> Result<(), ConversationError> {
        let record = self
            .rebase_records
            .iter_mut()
            .find(|record| record.record_id == record_id)
            .ok_or(ConversationError::UnknownConversation)?;
        if !record.is_pending() {
            return Err(ConversationError::IncoherentState);
        }
        record.resolution = Some(resolution.into());
        Ok(())
    }

    /// Commit one Continue decision atomically.
    ///
    /// The aggregate and the rebase record change together. A `USER_REQUIRED`
    /// record is persisted while the aggregate revision stays fixed.
    pub fn commit_continuation(
        &mut self,
        decision: &ContinuationDecision,
    ) -> Result<(), ConversationError> {
        let conversation_id = decision
            .rebase_record
            .as_ref()
            .map(|record| record.conversation_id.clone())
            .ok_or(ConversationError::IncoherentState)?;
        let mut conversation = self
            .conversations
            .get(&conversation_id)
            .cloned()
            .ok_or(ConversationError::UnknownConversation)?;
        if self
            .rebase_records
            .iter()
            .any(|record| record.is_pending() && record.conversation_id == conversation_id)
        {
            return Err(ConversationError::PendingUserResolution);
        }
        conversation.apply_continuation(decision)?;
        let record = decision.rebase_record.clone();
        let next_commit = match &record {
            Some(record) if decision.outcome == ContinuationOutcome::ReconcileRebase => {
                Some(ConversationCommit {
                    conversation_revision: conversation.conversation_revision,
                    expected_project_revision: conversation.expected_project_revision.clone(),
                    rebase_record_id: Some(record.record_id.clone()),
                    task_link_ids: conversation
                        .task_lineage
                        .iter()
                        .map(|link| link.link_id.clone())
                        .collect(),
                    snapshot: conversation.clone(),
                })
            }
            _ => None,
        };
        if let Some(record) = record {
            self.rebase_records.push(record);
        }
        if let Some(commit) = next_commit {
            self.commits
                .entry(conversation_id.clone())
                .or_default()
                .push(commit);
        }
        self.conversations.insert(conversation_id, conversation);
        Ok(())
    }

    /// Whether the stored commit history of `conversation_id` agrees with the
    /// aggregate, its rebase records, and its task links.
    pub fn is_coherent(&self, conversation_id: &str) -> bool {
        let Some(conversation) = self.conversations.get(conversation_id) else {
            return false;
        };
        let Some(commits) = self.commits.get(conversation_id) else {
            return false;
        };
        let Some(latest) = commits.last() else {
            return false;
        };
        if latest.conversation_revision != conversation.conversation_revision
            || latest.expected_project_revision != conversation.expected_project_revision
        {
            return false;
        }
        let mut previous_revision: Option<u64> = None;
        for commit in commits {
            if let Some(previous) = previous_revision
                && commit.conversation_revision != previous
                && commit.conversation_revision != previous + 1
            {
                return false;
            }
            previous_revision = Some(commit.conversation_revision);
            if let Some(record_id) = &commit.rebase_record_id
                && !self
                    .rebase_records
                    .iter()
                    .any(|record| &record.record_id == record_id)
            {
                return false;
            }
            if !commit.task_link_ids.iter().all(|link_id| {
                conversation
                    .task_lineage
                    .iter()
                    .any(|link| &link.link_id == link_id)
            }) {
                return false;
            }
        }
        true
    }

    /// Roll `conversation_id` back to its last coherent commit.
    ///
    /// A partially committed Continue resolution is invalid (TA §86.2); the
    /// aggregate is restored to the latest commit whose revision, rebase
    /// record, and task links agree.
    pub fn recover(&mut self, conversation_id: &str) -> Result<(), ConversationError> {
        if self.is_coherent(conversation_id) {
            return Ok(());
        }
        let commits = self
            .commits
            .get(conversation_id)
            .cloned()
            .ok_or(ConversationError::UnknownConversation)?;
        let coherent = commits
            .iter()
            .rev()
            .find(|commit| {
                commit.rebase_record_id.as_ref().is_none_or(|record_id| {
                    self.rebase_records
                        .iter()
                        .any(|record| &record.record_id == record_id)
                })
            })
            .ok_or(ConversationError::CommitHistoryIncoherent)?;
        self.conversations
            .insert(conversation_id.to_string(), coherent.snapshot.clone());
        let keep = commits
            .iter()
            .position(|commit| commit == coherent)
            .map(|index| index + 1)
            .unwrap_or(1);
        if let Some(stored) = self.commits.get_mut(conversation_id) {
            stored.truncate(keep);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conversation() -> Conversation {
        Conversation::new("conv1", "proj1", "rev1")
    }

    fn intervening(conflict: bool) -> InterveningChanges {
        InterveningChanges {
            construction_transaction_ids: vec!["tx1".into()],
            change_report_ids: vec!["cr1".into()],
            conflicts_with_settled_requirements: conflict,
            modifies_locked_decisions: false,
        }
    }

    #[test]
    fn matching_revision_continues_without_advancing_revision() {
        let conversation = conversation();
        let decision = ConversationContinuationResolver::new().resolve(
            &conversation,
            "rev1",
            &InterveningChanges::default(),
            "rec1",
            "t0",
        );
        assert_eq!(decision.outcome, ContinuationOutcome::Continue);
        assert_eq!(decision.revision_state, RevisionConsistency::Match);
        assert!(decision.rebase_record.is_none());
        assert_eq!(decision.conversation_revision_after, 0);
    }

    #[test]
    fn reconcilable_mismatch_rebases_and_advances_revision() {
        let conversation = conversation();
        let decision = ConversationContinuationResolver::new().resolve(
            &conversation,
            "rev2",
            &intervening(false),
            "rec1",
            "t0",
        );
        assert_eq!(decision.outcome, ContinuationOutcome::ReconcileRebase);
        assert_eq!(decision.expected_project_revision_after, "rev2");
        assert_eq!(decision.conversation_revision_after, 1);
        let record = decision.rebase_record.clone().unwrap();
        assert_eq!(record.from_project_revision, "rev1");
        assert_eq!(record.to_project_revision, "rev2");
        assert!(!record.is_pending());
    }

    #[test]
    fn conflicting_mismatch_requires_user_and_advances_nothing() {
        let conversation = conversation();
        let decision = ConversationContinuationResolver::new().resolve(
            &conversation,
            "rev2",
            &intervening(true),
            "rec1",
            "t0",
        );
        assert_eq!(decision.outcome, ContinuationOutcome::UserRequired);
        assert_eq!(decision.revision_state, RevisionConsistency::Unresolvable);
        assert_eq!(decision.expected_project_revision_after, "rev1");
        assert_eq!(decision.conversation_revision_after, 0);
        assert!(decision.rebase_record.as_ref().unwrap().is_pending());
        assert!(!decision.may_continue());
    }

    #[test]
    fn applying_a_rebase_advances_both_revisions() {
        let mut conversation = conversation();
        let decision = ConversationContinuationResolver::new().resolve(
            &conversation,
            "rev2",
            &intervening(false),
            "rec1",
            "t0",
        );
        conversation.apply_continuation(&decision).unwrap();
        assert_eq!(conversation.expected_project_revision, "rev2");
        assert_eq!(conversation.project_revision_id, "rev2");
        assert_eq!(conversation.conversation_revision, 1);
    }

    #[test]
    fn applying_user_required_changes_nothing() {
        let mut conversation = conversation();
        let decision = ConversationContinuationResolver::new().resolve(
            &conversation,
            "rev2",
            &intervening(true),
            "rec1",
            "t0",
        );
        conversation.apply_continuation(&decision).unwrap();
        assert_eq!(conversation.expected_project_revision, "rev1");
        assert_eq!(conversation.conversation_revision, 0);
    }

    #[test]
    fn a_stale_decision_is_refused() {
        let mut conversation = conversation();
        let first = ConversationContinuationResolver::new().resolve(
            &conversation,
            "rev2",
            &intervening(false),
            "rec1",
            "t0",
        );
        conversation.apply_continuation(&first).unwrap();
        assert_eq!(
            conversation.apply_continuation(&first).unwrap_err(),
            ConversationError::StaleDecision
        );
    }

    #[test]
    fn store_commits_a_rebase_atomically_and_stays_coherent() {
        let mut store = InMemoryConversationStore::new();
        store.insert(conversation());
        let decision = ConversationContinuationResolver::new().resolve(
            store.get("conv1").unwrap(),
            "rev2",
            &intervening(false),
            "rec1",
            "t0",
        );
        store.commit_continuation(&decision).unwrap();
        let stored = store.get("conv1").unwrap();
        assert_eq!(stored.conversation_revision, 1);
        assert_eq!(stored.expected_project_revision, "rev2");
        assert_eq!(store.rebase_records("conv1").len(), 1);
        assert!(store.is_coherent("conv1"));
    }

    #[test]
    fn user_required_record_blocks_further_commits_until_resolved() {
        let mut store = InMemoryConversationStore::new();
        store.insert(conversation());
        let blocked = ConversationContinuationResolver::new().resolve(
            store.get("conv1").unwrap(),
            "rev2",
            &intervening(true),
            "rec1",
            "t0",
        );
        store.commit_continuation(&blocked).unwrap();
        assert_eq!(
            store.get("conv1").unwrap().expected_project_revision,
            "rev1"
        );
        let next = ConversationContinuationResolver::new().resolve(
            store.get("conv1").unwrap(),
            "rev2",
            &intervening(false),
            "rec2",
            "t1",
        );
        assert_eq!(
            store.commit_continuation(&next).unwrap_err(),
            ConversationError::PendingUserResolution
        );
        assert_eq!(store.get("conv1").unwrap().conversation_revision, 0);
    }

    #[test]
    fn a_failed_commit_leaves_no_partial_record() {
        let mut store = InMemoryConversationStore::new();
        store.insert(conversation());
        let mut decision = ConversationContinuationResolver::new().resolve(
            store.get("conv1").unwrap(),
            "rev2",
            &intervening(false),
            "rec1",
            "t0",
        );
        // Corrupt the decision's revision identity: the commit is refused.
        decision.conversation_revision_before = 99;
        assert_eq!(
            store.commit_continuation(&decision).unwrap_err(),
            ConversationError::StaleDecision
        );
        assert!(store.rebase_records("conv1").is_empty());
        assert_eq!(store.get("conv1").unwrap().conversation_revision, 0);
        assert_eq!(
            store.get("conv1").unwrap().expected_project_revision,
            "rev1"
        );
    }

    #[test]
    fn recover_rolls_back_to_the_last_coherent_commit() {
        let mut store = InMemoryConversationStore::new();
        store.insert(conversation());
        let decision = ConversationContinuationResolver::new().resolve(
            store.get("conv1").unwrap(),
            "rev2",
            &intervening(false),
            "rec1",
            "t0",
        );
        store.commit_continuation(&decision).unwrap();
        // Simulate a partial write: the aggregate moved but the commit did not.
        let mut partial = store.get("conv1").unwrap().clone();
        partial.expected_project_revision = "rev3".into();
        partial.conversation_revision = 2;
        store.conversations.insert("conv1".into(), partial);
        assert!(!store.is_coherent("conv1"));
        store.recover("conv1").unwrap();
        assert!(store.is_coherent("conv1"));
        assert_eq!(store.get("conv1").unwrap().conversation_revision, 1);
        assert_eq!(
            store.get("conv1").unwrap().expected_project_revision,
            "rev2"
        );
    }

    #[test]
    fn proposals_are_never_canonical_without_registry_admission() {
        let mut requirement = ConversationRequirement {
            proposal_id: "p1".into(),
            proposed_statement: "support dark mode".into(),
            ..ConversationRequirement::default()
        };
        assert!(requirement.canonical_requirement_id.is_none());
        assert_eq!(
            requirement.admit("req1", "t0").unwrap_err(),
            ConversationError::InvalidProposalTransition,
            "a proposal cannot be admitted before submission"
        );
        requirement.submit("t0").unwrap();
        requirement.admit("req1", "t1").unwrap();
        assert_eq!(
            requirement.canonical_requirement_id.as_deref(),
            Some("req1")
        );
        let mut decision = ConversationDecision {
            proposal_id: "d1".into(),
            ..ConversationDecision::default()
        };
        decision.submit("t0").unwrap();
        decision.admit("dec1", "t1").unwrap();
        assert_eq!(decision.canonical_decision_id.as_deref(), Some("dec1"));
    }

    #[test]
    fn rejected_proposals_create_no_canonical_identity() {
        let mut requirement = ConversationRequirement {
            proposal_id: "p1".into(),
            canonical_requirement_id: Some("stale".into()),
            ..ConversationRequirement::default()
        };
        requirement.reject("t0").unwrap();
        assert!(requirement.canonical_requirement_id.is_none());
        assert_eq!(requirement.proposal_status, ProposalStatus::Rejected);
    }

    #[test]
    fn attachment_lifecycle_is_active_then_deleted() {
        let mut attachment = ConversationAttachment::default();
        assert!(attachment.is_active());
        attachment.delete().unwrap();
        assert_eq!(
            attachment.deletion_status,
            AttachmentDeletionStatus::Deleted
        );
        assert_eq!(
            attachment.delete().unwrap_err(),
            ConversationError::InvalidAttachmentTransition
        );
    }

    #[test]
    fn conversation_coherence_rejects_a_canonical_id_without_admission() {
        let conversation = Conversation {
            conversation_id: "c".into(),
            project_id: "p".into(),
            expected_project_revision: "r".into(),
            requirement_proposals: vec![ConversationRequirement {
                proposal_id: "p1".into(),
                proposal_status: ProposalStatus::Proposed,
                canonical_requirement_id: Some("invented".into()),
                ..ConversationRequirement::default()
            }],
            ..Conversation::default()
        };
        assert!(!conversation.is_coherent());
    }
}
