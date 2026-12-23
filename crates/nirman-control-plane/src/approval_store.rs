//! The durable approval store (build spec §26.13, §11.4; technical architecture
//! §16.2.1, §23.6, §45.1).
//!
//! Build spec §26.13 requires that an approval raised while a task runs in the
//! background survive minimization, restart, and reconnection, and that the
//! user's answer reach exactly the action that raised it. That needs durable
//! state, so this module stores the request and the grant the policy crate
//! models in `nirman_policy::approval` — the same [`ApprovalIdentity`],
//! [`ApprovalChoice`], [`ApprovalScope`], [`ApprovalExpiryClock`],
//! [`ApprovalEventKind`], bound-action fingerprint, and policy context — and
//! never a second approval vocabulary.
//!
//! The store owns no authority. It records what the policy authority asked and
//! what the user answered, binds every answer to the request's exact context,
//! and refuses to re-bind an answer onto state that has moved. A pending request
//! expires in exactly the two ways §26.13 permits — context change or the
//! per-project clock — and both emit `approval_expired`. Nothing here executes
//! the approved action: the worker asks again through the tool gateway.

use crate::ledger::{Ledger, LedgerError, append_event, json_encode_error, next_sequence};
use nirman_policy::{
    ApprovalChoice, ApprovalContext, ApprovalEventKind, ApprovalExpiryReason, ApprovalRequest,
    ApprovalScope,
};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

/// The durable state of one approval request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApprovalRequestState {
    /// Raised and waiting for an answer.
    Pending,
    /// Answered with a granting choice.
    Granted,
    /// Answered with a denying choice.
    Denied,
    /// Deferred by the user, who may answer later.
    Paused,
    /// Expired by context change or by the clock; never answerable again.
    Expired,
}

impl ApprovalRequestState {
    /// Every state.
    pub const ALL: [Self; 5] = [
        Self::Pending,
        Self::Granted,
        Self::Denied,
        Self::Paused,
        Self::Expired,
    ];

    /// The durable token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Granted => "GRANTED",
            Self::Denied => "DENIED",
            Self::Paused => "PAUSED",
            Self::Expired => "EXPIRED",
        }
    }

    /// Parse a durable token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == token)
    }

    /// Whether the request still awaits an answer.
    pub fn is_pending(self) -> bool {
        self == Self::Pending
    }
}

/// The closed outcome set of `decision.resolve` (BS §76.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DecisionOutcome {
    /// The action may proceed.
    Allow,
    /// The question stays open.
    Ask,
    /// The action is refused.
    Deny,
}

impl DecisionOutcome {
    /// The outcome token the command surface accepts.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "ALLOW",
            Self::Ask => "ASK",
            Self::Deny => "DENY",
        }
    }
}

/// The §26.13 scope qualifier of a resolved answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DecisionScope {
    /// This exact bound action, once.
    Once,
    /// Matching bound actions for the rest of one session.
    Session,
    /// The whole task is denied.
    DenyTask,
    /// The task is paused until later.
    Pause,
}

impl DecisionScope {
    /// The scope qualifier token the command surface accepts.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Once => "ONCE",
            Self::Session => "SESSION",
            Self::DenyTask => "DENY_TASK",
            Self::Pause => "PAUSE",
        }
    }
}

/// The `decision.resolve` outcome a choice expresses (BS §26.13).
pub fn choice_outcome(choice: ApprovalChoice) -> DecisionOutcome {
    match choice {
        ApprovalChoice::ApproveOnce | ApprovalChoice::ApproveForSession => DecisionOutcome::Allow,
        ApprovalChoice::DenyOnce | ApprovalChoice::DenyTask => DecisionOutcome::Deny,
        ApprovalChoice::PauseUntilLater => DecisionOutcome::Ask,
    }
}

/// The `decision.resolve` scope qualifier a choice expresses.
pub fn choice_scope(choice: ApprovalChoice) -> DecisionScope {
    match choice {
        ApprovalChoice::ApproveOnce => DecisionScope::Once,
        ApprovalChoice::ApproveForSession => DecisionScope::Session,
        ApprovalChoice::DenyOnce => DecisionScope::Once,
        ApprovalChoice::DenyTask => DecisionScope::DenyTask,
        ApprovalChoice::PauseUntilLater => DecisionScope::Pause,
    }
}

/// The durable token of an approval choice.
pub fn choice_token(choice: ApprovalChoice) -> &'static str {
    match choice {
        ApprovalChoice::ApproveOnce => "APPROVE_ONCE",
        ApprovalChoice::ApproveForSession => "APPROVE_FOR_SESSION",
        ApprovalChoice::DenyOnce => "DENY_ONCE",
        ApprovalChoice::DenyTask => "DENY_TASK",
        ApprovalChoice::PauseUntilLater => "PAUSE_UNTIL_LATER",
    }
}

/// Parse a durable choice token.
pub fn parse_choice(token: &str) -> Option<ApprovalChoice> {
    ApprovalChoice::ALL
        .into_iter()
        .find(|choice| choice_token(*choice) == token)
}

/// A durable approval request.
///
/// The record is the approval card (TA §23.6) plus its durable lifecycle. The
/// sensitive fields — the policy context reference, the credential reference,
/// and the bound path or destination — are stored so the card can be shown
/// again after a restart, and never copied into an event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalRequestRecord {
    /// Request identity.
    pub request_id: String,
    /// Owning project.
    pub project_id: String,
    /// The task the request belongs to.
    pub task_id: String,
    /// The session that bounds a session-scoped grant, when the request names
    /// one.
    pub session_id: Option<String>,
    /// The workspace the bound action runs in.
    pub workspace_id: String,
    /// The task revision at issuance.
    pub task_revision: u64,
    /// The policy revision at issuance.
    pub policy_revision: u64,
    /// The fingerprint of the exact bound action.
    pub bound_action_hash: String,
    /// The bound action, as the approval card renders it.
    pub action: String,
    /// The requesting worker's canonical role label.
    pub worker_role: String,
    /// The path or network destination the action touches.
    pub path_or_destination: Option<String>,
    /// The policy rule that produced the decision.
    pub policy_rule: String,
    /// The policy operation kind the decision covered
    /// (`ReadFile`, `WriteFile`, `ExecuteCommand`, `NetworkRequest`), as the
    /// action card names it.
    pub operation: String,
    /// Why the policy decision selected its outcome.
    pub policy_reason: String,
    /// The authority that owns the decision the card asks for.
    pub owning_authority: String,
    /// The risk class assigned by the classifier.
    pub risk_class: String,
    /// The policy outcome that generated the request.
    pub policy_outcome: String,
    /// Why the action carries that risk.
    pub risk_explanation: String,
    /// The data the action would read or send.
    pub requested_data: Vec<String>,
    /// The side effect the action would have if approved.
    pub predicted_side_effect: String,
    /// The policy context reference the bound action carries.
    pub policy_context_ref: Option<String>,
    /// The credential the bound action would use.
    pub credential_reference: Option<String>,
    /// The choices the request offers.
    pub choices: Vec<String>,
    /// The projection revision the request was raised against.
    pub projection_revision: u64,
    /// Current durable state.
    pub state: ApprovalRequestState,
    /// The answer recorded, when one was recorded.
    pub resolved_choice: Option<String>,
    /// The scope qualifier of the recorded answer.
    pub resolved_scope: Option<String>,
    /// The session a session grant is bounded by.
    pub resolved_session_id: Option<String>,
    /// Why the request expired, when it expired.
    pub expiry_reason: Option<String>,
    /// The approval-expiry clock in force, in seconds.
    pub expiry_seconds: u64,
    /// Issuance time, epoch seconds.
    pub created_at: u64,
    /// Clock expiry, epoch seconds.
    pub expires_at: u64,
    /// Resolution time, epoch seconds.
    pub resolved_at: Option<u64>,
}

impl ApprovalRequestRecord {
    /// What approving the bound action would do, as the card names it.
    ///
    /// The value is the durable predicted side effect the policy crate
    /// computed; it is exposed under the card's own name rather than
    /// recomputed.
    pub fn consequence(&self) -> &str {
        &self.predicted_side_effect
    }

    /// The policy context of the request, for a context-expiry check.
    pub fn context(&self) -> ApprovalContext {
        ApprovalContext {
            action_fingerprint: self.bound_action_hash.clone(),
            task_revision: self.task_revision,
            policy_revision: self.policy_revision,
        }
    }

    /// Whether the request offers `choice`.
    pub fn offers(&self, choice: ApprovalChoice) -> bool {
        self.choices
            .iter()
            .any(|token| token == choice_token(choice))
    }

    /// Whether the clock has expired at `now`.
    pub fn clock_expired_at(&self, now: u64) -> bool {
        now >= self.expires_at
    }
}

/// A recorded grant of one bound action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalGrantRecord {
    /// Grant identity.
    pub grant_id: String,
    /// The request that produced it.
    pub request_id: String,
    /// Owning project.
    pub project_id: String,
    /// The task the bound action belongs to.
    pub task_id: String,
    /// The workspace the bound action runs in.
    pub workspace_id: String,
    /// The fingerprint of the exact bound action.
    pub bound_action_hash: String,
    /// The task revision the grant was issued against.
    pub task_revision: u64,
    /// The policy revision the grant was issued against.
    pub policy_revision: u64,
    /// Whether the grant covers one action or the session.
    pub scope: ApprovalScope,
    /// The session that bounds a session-scoped grant.
    pub session_id: Option<String>,
    /// The projection revision the grant was issued against.
    pub projection_revision: u64,
    /// Grant time, epoch seconds.
    pub granted_at: u64,
    /// When a one-shot grant was spent.
    pub consumed_at: Option<u64>,
}

impl ApprovalGrantRecord {
    /// Whether the grant still authorizes `context` in `session_id` at `now`.
    ///
    /// The context must match exactly, so a grant issued before a task or
    /// policy revision change authorizes nothing afterwards; a session grant
    /// also ends with its session, and a one-shot grant ends when it is spent.
    pub fn authorizes(
        &self,
        context: &ApprovalContext,
        session_id: Option<&str>,
        now: u64,
    ) -> bool {
        if &self.context() != context || now < self.granted_at {
            return false;
        }
        match self.scope {
            ApprovalScope::Once => self.consumed_at.is_none(),
            ApprovalScope::Session => {
                self.session_id.is_some() && self.session_id.as_deref() == session_id
            }
        }
    }

    /// The context the grant was issued against.
    pub fn context(&self) -> ApprovalContext {
        ApprovalContext {
            action_fingerprint: self.bound_action_hash.clone(),
            task_revision: self.task_revision,
            policy_revision: self.policy_revision,
        }
    }
}

/// What a caller asks the store to raise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRequestInput {
    /// Owning project.
    pub project_id: String,
    /// The policy crate's request record, unchanged.
    pub request: ApprovalRequest,
    /// The policy operation kind the decision covered, as
    /// `OperationKind::as_str` names it (the card's `operation`).
    pub operation: String,
    /// The policy decision's reason (the card's `policyReason`), copied from the
    /// decision the request was raised from.
    pub policy_reason: String,
    /// The authority that owns the decision (the card's `owningAuthority`).
    pub owning_authority: String,
    /// The session a session-scoped grant would be bounded by.
    pub session_id: Option<String>,
    /// The policy context reference the bound action carries (sensitive: never
    /// copied into an event).
    pub policy_context_ref: Option<String>,
    /// The credential the bound action would use (sensitive: never copied into
    /// an event).
    pub credential_reference: Option<String>,
    /// The projection revision the request is raised against.
    pub projection_revision: u64,
    /// The approval-expiry clock in force for this project (BS §80.3).
    pub expiry_seconds: u64,
    /// Issuance time, epoch seconds.
    pub created_at: u64,
}

/// What a caller asks the store to resolve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalResolution {
    /// Owning project.
    pub project_id: String,
    /// The request being answered.
    pub request_id: String,
    /// The answer.
    pub choice: ApprovalChoice,
    /// The session the answer is given in, for a session-scoped grant.
    pub session_id: Option<String>,
    /// The projection revision the caller observed.
    pub expected_projection_revision: u64,
    /// The context the caller observed when it answered.
    pub current_context: ApprovalContext,
    /// Answer time, epoch seconds.
    pub now: u64,
}

/// The committed result of one resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalResolutionOutcome {
    /// The request after the answer.
    pub request: ApprovalRequestRecord,
    /// The grant the answer produced, when it granted.
    pub grant: Option<ApprovalGrantRecord>,
    /// The closed outcome the answer expresses.
    pub outcome: DecisionOutcome,
    /// The scope qualifier of the answer.
    pub scope: DecisionScope,
    /// The event sequence of the answer.
    pub event_sequence: u64,
    /// Whether the answer replayed a prior identical answer.
    pub replayed: bool,
}

const APPROVAL_REQUEST_COLUMNS: &str = concat!(
    "request_id, project_id, task_id, session_id, workspace_id, task_revision, ",
    "policy_revision, bound_action_hash, bound_action, worker_role, ",
    "path_or_destination, policy_rule, risk_class, policy_outcome, ",
    "risk_explanation, requested_data, predicted_side_effect, policy_context_ref, ",
    "credential_reference, choices, projection_revision, state, resolved_choice, ",
    "resolved_scope, resolved_session_id, expiry_reason, expiry_seconds, ",
    "created_at, expires_at, resolved_at, operation, policy_reason, owning_authority"
);

const APPROVAL_GRANT_COLUMNS: &str = concat!(
    "grant_id, request_id, project_id, task_id, workspace_id, bound_action_hash, ",
    "task_revision, policy_revision, scope, session_id, projection_revision, ",
    "granted_at, consumed_at"
);

fn row_to_approval_request(row: &rusqlite::Row<'_>) -> rusqlite::Result<ApprovalRequestRecord> {
    let state: String = row.get(21)?;
    let state = ApprovalRequestState::parse(&state).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            21,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown approval state '{state}'"),
            )),
        )
    })?;
    Ok(ApprovalRequestRecord {
        request_id: row.get(0)?,
        project_id: row.get(1)?,
        task_id: row.get(2)?,
        session_id: row.get(3)?,
        workspace_id: row.get(4)?,
        task_revision: row.get::<_, i64>(5)? as u64,
        policy_revision: row.get::<_, i64>(6)? as u64,
        bound_action_hash: row.get(7)?,
        action: row.get(8)?,
        worker_role: row.get(9)?,
        path_or_destination: row.get(10)?,
        policy_rule: row.get(11)?,
        risk_class: row.get(12)?,
        policy_outcome: row.get(13)?,
        risk_explanation: row.get(14)?,
        requested_data: json_list(row, 15)?,
        predicted_side_effect: row.get(16)?,
        policy_context_ref: row.get(17)?,
        credential_reference: row.get(18)?,
        choices: json_list(row, 19)?,
        projection_revision: row.get::<_, i64>(20)? as u64,
        state,
        resolved_choice: row.get(22)?,
        resolved_scope: row.get(23)?,
        resolved_session_id: row.get(24)?,
        expiry_reason: row.get(25)?,
        expiry_seconds: row.get::<_, i64>(26)? as u64,
        created_at: row.get::<_, i64>(27)? as u64,
        expires_at: row.get::<_, i64>(28)? as u64,
        resolved_at: row.get::<_, Option<i64>>(29)?.map(|value| value as u64),
        operation: row.get(30)?,
        policy_reason: row.get(31)?,
        owning_authority: row.get(32)?,
    })
}

fn row_to_approval_grant(row: &rusqlite::Row<'_>) -> rusqlite::Result<ApprovalGrantRecord> {
    let scope: String = row.get(8)?;
    let scope = match scope.as_str() {
        "once" => ApprovalScope::Once,
        "session" => ApprovalScope::Session,
        other => {
            return Err(rusqlite::Error::FromSqlConversionFailure(
                8,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("unknown approval scope '{other}'"),
                )),
            ));
        }
    };
    Ok(ApprovalGrantRecord {
        grant_id: row.get(0)?,
        request_id: row.get(1)?,
        project_id: row.get(2)?,
        task_id: row.get(3)?,
        workspace_id: row.get(4)?,
        bound_action_hash: row.get(5)?,
        task_revision: row.get::<_, i64>(6)? as u64,
        policy_revision: row.get::<_, i64>(7)? as u64,
        scope,
        session_id: row.get(9)?,
        projection_revision: row.get::<_, i64>(10)? as u64,
        granted_at: row.get::<_, i64>(11)? as u64,
        consumed_at: row.get::<_, Option<i64>>(12)?.map(|value| value as u64),
    })
}

/// A JSON array of strings stored in one column.
fn json_list(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<Vec<String>> {
    let body: String = row.get(index)?;
    serde_json::from_str(&body).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}

impl Ledger {
    /// Raise a durable approval request (BS §26.13).
    ///
    /// The request is written with its `approval_requested` event in one
    /// transaction. Raising the same request identity again with the same bound
    /// action is an idempotent replay that returns the stored record; reusing
    /// the identity for a different action is a conflict, never a silent
    /// replacement.
    pub fn request_approval(
        &self,
        input: &ApprovalRequestInput,
    ) -> Result<ApprovalRequestRecord, LedgerError> {
        let request = &input.request;
        if request.request_id.trim().is_empty() {
            return Err(LedgerError::MalformedApprovalRequest(
                "the request has no identity".to_owned(),
            ));
        }
        if request.task_id.trim().is_empty() {
            return Err(LedgerError::MalformedApprovalRequest(
                "the request names no task".to_owned(),
            ));
        }
        if request.binding.fingerprint().trim().is_empty() {
            return Err(LedgerError::MalformedApprovalRequest(
                "the request binds no action".to_owned(),
            ));
        }
        if input.expiry_seconds == 0 {
            return Err(LedgerError::MalformedApprovalRequest(
                "the approval-expiry clock must be positive".to_owned(),
            ));
        }
        if input.operation.trim().is_empty() {
            return Err(LedgerError::MalformedApprovalRequest(
                "the request names no policy operation".to_owned(),
            ));
        }
        if input.policy_reason.trim().is_empty() {
            return Err(LedgerError::MalformedApprovalRequest(
                "the request carries no policy reason".to_owned(),
            ));
        }
        if input.owning_authority.trim().is_empty() {
            return Err(LedgerError::MalformedApprovalRequest(
                "the request names no owning authority".to_owned(),
            ));
        }
        if request.choices.is_empty() {
            return Err(LedgerError::MalformedApprovalRequest(
                "the request offers no choice".to_owned(),
            ));
        }
        let bound_action_hash = request.binding.fingerprint();
        let choices: Vec<String> = request
            .choices
            .iter()
            .map(|choice| choice_token(*choice).to_owned())
            .collect();
        let requested_data =
            serde_json::to_string(&request.requested_data).map_err(json_encode_error)?;
        let choices_json = serde_json::to_string(&choices).map_err(json_encode_error)?;
        let expires_at = input.created_at.saturating_add(input.expiry_seconds);
        let mut connection = self.lock_connection();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<ApprovalRequestRecord> = transaction
            .query_row(
                &format!(
                    "SELECT {APPROVAL_REQUEST_COLUMNS} FROM approval_requests WHERE request_id = ?1"
                ),
                params![request.request_id],
                row_to_approval_request,
            )
            .optional()?;
        if let Some(existing) = existing {
            if existing.bound_action_hash == bound_action_hash {
                return Ok(existing);
            }
            return Err(LedgerError::IdempotencyConflict(request.request_id.clone()));
        }
        transaction.execute(
            "INSERT INTO approval_requests
                (request_id, project_id, task_id, session_id, workspace_id, task_revision,
                 policy_revision, bound_action_hash, bound_action, worker_role,
                 path_or_destination, policy_rule, risk_class, policy_outcome,
                 risk_explanation, requested_data, predicted_side_effect,
                 policy_context_ref, credential_reference, choices,
                 projection_revision, state, resolved_choice, resolved_scope,
                 resolved_session_id, expiry_reason, expiry_seconds, created_at,
                 expires_at, resolved_at, body, operation, policy_reason,
                 owning_authority)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                     ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, NULL, NULL, NULL, NULL,
                     ?23, ?24, ?25, NULL, ?26, ?27, ?28, ?29)",
            params![
                request.request_id,
                input.project_id,
                request.task_id,
                input.session_id,
                request.binding.workspace_id,
                request.task_revision as i64,
                request.policy_revision as i64,
                request.binding.fingerprint(),
                request.binding.action,
                request.binding.worker_role,
                request.binding.path_or_destination,
                request.binding.policy_rule,
                request.risk_class.as_str(),
                request.policy_outcome.as_str(),
                request.risk_explanation,
                requested_data,
                request.predicted_side_effect,
                input.policy_context_ref,
                input.credential_reference,
                choices_json,
                input.projection_revision as i64,
                ApprovalRequestState::Pending.as_str(),
                input.expiry_seconds as i64,
                input.created_at as i64,
                expires_at as i64,
                serde_json::json!({
                    "requestId": request.request_id,
                    "taskId": request.task_id,
                    "workspaceId": request.binding.workspace_id,
                    "taskRevision": request.task_revision,
                    "policyRevision": request.policy_revision,
                    "boundActionHash": request.binding.fingerprint(),
                    "policyRule": request.binding.policy_rule,
                    "operation": input.operation,
                    "policyReason": input.policy_reason,
                    "owningAuthority": input.owning_authority,
                    "riskClass": request.risk_class.as_str(),
                    "policyOutcome": request.policy_outcome.as_str(),
                    "consequence": request.predicted_side_effect,
                    "choices": choices,
                    "expiresAt": expires_at,
                })
                .to_string(),
                input.operation,
                input.policy_reason,
                input.owning_authority,
            ],
        )?;
        // The request event is emitted from the durable row, so the payload the
        // action center renders and the record it resolves are the same facts.
        let record = transaction.query_row(
            &format!(
                "SELECT {APPROVAL_REQUEST_COLUMNS} FROM approval_requests WHERE request_id = ?1"
            ),
            params![request.request_id],
            row_to_approval_request,
        )?;
        let sequence = next_sequence(&transaction, &input.project_id)?;
        append_event(
            &transaction,
            &input.project_id,
            sequence,
            ApprovalEventKind::Requested.as_str(),
            Some(&record.task_id),
            &approval_event_payload(&ApprovalEventSubject::of(
                &record,
                ApprovalRequestState::Pending,
                None,
            )),
            input.created_at,
        )?;
        transaction.commit()?;
        Ok(record)
    }

    /// Read one approval request.
    pub fn approval_request(
        &self,
        request_id: &str,
    ) -> Result<Option<ApprovalRequestRecord>, LedgerError> {
        let connection = self.lock_connection();
        let record = connection
            .query_row(
                &format!(
                    "SELECT {APPROVAL_REQUEST_COLUMNS} FROM approval_requests WHERE request_id = ?1"
                ),
                params![request_id],
                row_to_approval_request,
            )
            .optional()?;
        Ok(record)
    }

    /// Every approval request of a project, newest first.
    pub fn approval_requests_for_project(
        &self,
        project_id: &str,
    ) -> Result<Vec<ApprovalRequestRecord>, LedgerError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(&format!(
            "SELECT {APPROVAL_REQUEST_COLUMNS} FROM approval_requests
             WHERE project_id = ?1 ORDER BY created_at DESC, request_id DESC"
        ))?;
        let rows = statement.query_map(params![project_id], row_to_approval_request)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Every approval request of a task, newest first.
    pub fn approval_requests_for_task(
        &self,
        task_id: &str,
    ) -> Result<Vec<ApprovalRequestRecord>, LedgerError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(&format!(
            "SELECT {APPROVAL_REQUEST_COLUMNS} FROM approval_requests
             WHERE task_id = ?1 ORDER BY created_at DESC, request_id DESC"
        ))?;
        let rows = statement.query_map(params![task_id], row_to_approval_request)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// The approval requests still open at `now`: pending and unexpired.
    ///
    /// This is what the action center shows after a restart or a reconnect, and
    /// it never includes a request whose clock has already run out.
    pub fn pending_approvals(
        &self,
        project_id: &str,
        now: u64,
    ) -> Result<Vec<ApprovalRequestRecord>, LedgerError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(&format!(
            "SELECT {APPROVAL_REQUEST_COLUMNS} FROM approval_requests
             WHERE project_id = ?1 AND state = ?2 AND expires_at > ?3
             ORDER BY created_at, request_id"
        ))?;
        let rows = statement.query_map(
            params![
                project_id,
                ApprovalRequestState::Pending.as_str(),
                now as i64
            ],
            row_to_approval_request,
        )?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Resolve one approval request with the user's answer (BS §26.13, §76.4).
    ///
    /// The answer is accepted only for a pending request, against the
    /// projection revision the caller observed, and only while the bound
    /// context is unchanged and the clock has not run out. A refusal is
    /// durable: it is filed as a `decision_resolve` event with `accepted` false
    /// and the reason code, and it changes no request state except where
    /// §26.13 makes the request expire — a changed context or an elapsed clock
    /// moves it to `EXPIRED` and emits `approval_expired`.
    pub fn resolve_approval(
        &self,
        resolution: &ApprovalResolution,
    ) -> Result<ApprovalResolutionOutcome, LedgerError> {
        let mut connection = self.lock_connection();
        let mut rejection: Option<(&'static str, String)> = None;
        let outcome = {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            match apply_approval_resolution(&transaction, resolution) {
                ResolutionStep::Committed(outcome) => {
                    transaction.commit()?;
                    Ok(*outcome)
                }
                ResolutionStep::Expired(error, code) => {
                    // §26.13 makes the request expire, so the expiry is a
                    // committed fact even though the answer was refused: it is
                    // never left pending after its context or clock ran out.
                    rejection = Some((code, resolution.request_id.clone()));
                    transaction.commit()?;
                    Err(error)
                }
                ResolutionStep::Refused(error, code) => {
                    drop(transaction);
                    rejection = Some((code, resolution.request_id.clone()));
                    Err(error)
                }
            }
        };
        if let (Err(_), Some((code, request_id))) = (&outcome, rejection) {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let sequence = next_sequence(&transaction, &resolution.project_id)?;
            append_event(
                &transaction,
                &resolution.project_id,
                sequence,
                DECISION_RESOLVE_EVENT,
                None,
                &serde_json::json!({
                    "requestId": request_id,
                    "accepted": false,
                    "reasonCode": code,
                    "outcome": choice_outcome(resolution.choice).as_str(),
                    "scope": choice_scope(resolution.choice).as_str(),
                    "expectedProjectionRevision": resolution.expected_projection_revision,
                }),
                resolution.now,
            )?;
            transaction.commit()?;
        }
        outcome
    }

    /// Expire every pending approval request of a project whose bound context
    /// changed or whose clock ran out at `now`.
    ///
    /// The caller supplies the contexts it observed, keyed by request identity;
    /// a request whose current context disagrees with its stored context
    /// expires by context, and every request past its clock expires by the
    /// clock. Both emit `approval_expired` and are never answerable afterwards
    /// (BS §26.13).
    pub fn expire_approvals(
        &self,
        project_id: &str,
        now: u64,
        current_contexts: &[(String, ApprovalContext)],
    ) -> Result<Vec<ApprovalRequestRecord>, LedgerError> {
        let mut connection = self.lock_connection();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let pending: Vec<ApprovalRequestRecord> = {
            let mut statement = transaction.prepare(&format!(
                "SELECT {APPROVAL_REQUEST_COLUMNS} FROM approval_requests
                 WHERE project_id = ?1 AND state = ?2 ORDER BY created_at, request_id"
            ))?;
            let rows = statement.query_map(
                params![project_id, ApprovalRequestState::Pending.as_str()],
                row_to_approval_request,
            )?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let mut expired = Vec::new();
        for record in pending {
            let reason = current_contexts
                .iter()
                .find(|(request_id, _)| request_id == &record.request_id)
                .map(|(_, context)| context != &record.context())
                .filter(|changed| *changed)
                .map(|_| ApprovalExpiryReason::ContextExpiry)
                .or_else(|| {
                    record
                        .clock_expired_at(now)
                        .then_some(ApprovalExpiryReason::ClockExpiry)
                });
            let Some(reason) = reason else {
                continue;
            };
            expired.push(expire_in(&transaction, &record, reason, now)?);
        }
        transaction.commit()?;
        Ok(expired)
    }

    /// The grants recorded for one approval request.
    pub fn approval_grants(
        &self,
        request_id: &str,
    ) -> Result<Vec<ApprovalGrantRecord>, LedgerError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(&format!(
            "SELECT {APPROVAL_GRANT_COLUMNS} FROM approval_grants
             WHERE request_id = ?1 ORDER BY granted_at, grant_id"
        ))?;
        let rows = statement.query_map(params![request_id], row_to_approval_grant)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Read one grant.
    pub fn approval_grant(
        &self,
        grant_id: &str,
    ) -> Result<Option<ApprovalGrantRecord>, LedgerError> {
        let connection = self.lock_connection();
        let record = connection
            .query_row(
                &format!(
                    "SELECT {APPROVAL_GRANT_COLUMNS} FROM approval_grants WHERE grant_id = ?1"
                ),
                params![grant_id],
                row_to_approval_grant,
            )
            .optional()?;
        Ok(record)
    }

    /// Whether a recorded grant authorizes the bound action of `request` in
    /// `session_id` at `now` (BS §26.13).
    ///
    /// The match is exact: same bound-action fingerprint, same task revision,
    /// same policy revision. A session grant additionally requires the same
    /// session, and a one-shot grant is spent once.
    pub fn approval_authorizes(
        &self,
        request: &ApprovalRequest,
        session_id: Option<&str>,
        now: u64,
    ) -> Result<bool, LedgerError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(&format!(
            "SELECT {APPROVAL_GRANT_COLUMNS} FROM approval_grants
             WHERE task_id = ?1 AND bound_action_hash = ?2 AND task_revision = ?3
               AND policy_revision = ?4 ORDER BY granted_at DESC, grant_id DESC"
        ))?;
        let rows = statement.query_map(
            params![
                request.task_id,
                request.binding.fingerprint(),
                request.task_revision as i64,
                request.policy_revision as i64
            ],
            row_to_approval_grant,
        )?;
        let context = request.context();
        for row in rows {
            let grant = row?;
            if grant.authorizes(&context, session_id, now) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Spend a one-shot grant.
    ///
    /// Returns `false` when the grant was already spent. A session grant is
    /// never spent: it ends with its session.
    pub fn consume_approval_grant(&self, grant_id: &str, now: u64) -> Result<bool, LedgerError> {
        let mut connection = self.lock_connection();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let consumed = transaction.execute(
            "UPDATE approval_grants SET consumed_at = ?2
             WHERE grant_id = ?1 AND scope = ?3 AND consumed_at IS NULL",
            params![grant_id, now as i64, ApprovalScope::Once.as_str()],
        )?;
        transaction.commit()?;
        Ok(consumed > 0)
    }
}

/// The event a `decision.resolve` attempt files (BS §76.4 registry).
const DECISION_RESOLVE_EVENT: &str = "event.decision_resolve";

/// What an approval lifecycle event names.
///
/// Every value comes from the durable request record or from the policy
/// decision the request was raised from; nothing here is derived for display.
struct ApprovalEventSubject<'a> {
    request_id: &'a str,
    task_id: &'a str,
    bound_action_hash: &'a str,
    policy_rule: &'a str,
    operation: &'a str,
    policy_reason: &'a str,
    owning_authority: &'a str,
    risk_class: &'a str,
    consequence: &'a str,
    choices: &'a [String],
    projection_revision: u64,
    state: ApprovalRequestState,
    expires_at: u64,
    expiry_reason: Option<ApprovalExpiryReason>,
}

impl<'a> ApprovalEventSubject<'a> {
    /// The subject of one lifecycle event of `record`.
    fn of(
        record: &'a ApprovalRequestRecord,
        state: ApprovalRequestState,
        expiry_reason: Option<ApprovalExpiryReason>,
    ) -> Self {
        Self {
            request_id: &record.request_id,
            task_id: &record.task_id,
            bound_action_hash: &record.bound_action_hash,
            policy_rule: &record.policy_rule,
            operation: &record.operation,
            policy_reason: &record.policy_reason,
            owning_authority: &record.owning_authority,
            risk_class: &record.risk_class,
            consequence: record.consequence(),
            choices: &record.choices,
            projection_revision: record.projection_revision,
            state,
            expires_at: record.expires_at,
            expiry_reason,
        }
    }
}

/// The payload of an approval lifecycle event.
///
/// It carries identities, the bound-action fingerprint, the policy rule and
/// reason, the operation kind, the owning authority, the risk class, the
/// consequence and the offered choices, the durable clock deadline, and the
/// outcome tokens — never the action's path, destination, policy context
/// reference, or credential reference, which are the sensitive fields of the
/// `decision.resolve` registry row (BS §76.2).
fn approval_event_payload(subject: &ApprovalEventSubject<'_>) -> serde_json::Value {
    serde_json::json!({
        "requestId": subject.request_id,
        "taskId": subject.task_id,
        "boundActionHash": subject.bound_action_hash,
        "policyRule": subject.policy_rule,
        "operation": subject.operation,
        "policyReason": subject.policy_reason,
        "owningAuthority": subject.owning_authority,
        "riskClass": subject.risk_class,
        "consequence": subject.consequence,
        "choices": subject.choices,
        "state": subject.state.as_str(),
        "projectionRevision": subject.projection_revision,
        "expiresAt": subject.expires_at,
        "expiryReason": subject.expiry_reason.map(ApprovalExpiryReason::as_str),
    })
}

/// Move a pending request to `EXPIRED` inside an open transaction.
fn expire_in(
    transaction: &rusqlite::Connection,
    record: &ApprovalRequestRecord,
    reason: ApprovalExpiryReason,
    now: u64,
) -> Result<ApprovalRequestRecord, LedgerError> {
    transaction.execute(
        "UPDATE approval_requests SET state = ?2, expiry_reason = ?3, resolved_at = ?4
         WHERE request_id = ?1 AND state = ?5",
        params![
            record.request_id,
            ApprovalRequestState::Expired.as_str(),
            reason.as_str(),
            now as i64,
            ApprovalRequestState::Pending.as_str()
        ],
    )?;
    append_event(
        transaction,
        &record.project_id,
        next_sequence(transaction, &record.project_id)?,
        ApprovalEventKind::Expired.as_str(),
        Some(&record.task_id),
        &approval_event_payload(&ApprovalEventSubject::of(
            record,
            ApprovalRequestState::Expired,
            Some(reason),
        )),
        now,
    )?;
    let mut expired = record.clone();
    expired.state = ApprovalRequestState::Expired;
    expired.expiry_reason = Some(reason.as_str().to_owned());
    expired.resolved_at = Some(now);
    Ok(expired)
}

/// What applying one resolution inside an open transaction produced.
enum ResolutionStep {
    /// The answer was recorded; the transaction must commit.
    Committed(Box<ApprovalResolutionOutcome>),
    /// The request expired, which is written already, and the answer is
    /// refused: the transaction must still commit the expiry.
    Expired(LedgerError, &'static str),
    /// The answer is refused and nothing was written.
    Refused(LedgerError, &'static str),
}

/// Apply one resolution inside an open transaction.
fn apply_approval_resolution(
    transaction: &rusqlite::Connection,
    resolution: &ApprovalResolution,
) -> ResolutionStep {
    match apply_approval_resolution_step(transaction, resolution) {
        Ok(step) => step,
        // A database failure leaves the transaction to be rolled back, so the
        // request stays exactly as it was.
        Err(error) => ResolutionStep::Refused(error, "INTERNAL"),
    }
}

/// The fallible half of [`apply_approval_resolution`].
fn apply_approval_resolution_step(
    transaction: &rusqlite::Connection,
    resolution: &ApprovalResolution,
) -> Result<ResolutionStep, LedgerError> {
    let record: Option<ApprovalRequestRecord> = transaction
        .query_row(
            &format!(
                "SELECT {APPROVAL_REQUEST_COLUMNS} FROM approval_requests WHERE request_id = ?1"
            ),
            params![resolution.request_id],
            row_to_approval_request,
        )
        .optional()?;
    let Some(record) = record else {
        return Ok(ResolutionStep::Refused(
            LedgerError::ApprovalRequestNotFound(resolution.request_id.clone()),
            "UNKNOWN_REQUEST",
        ));
    };
    if record.project_id != resolution.project_id {
        return Ok(ResolutionStep::Refused(
            LedgerError::ApprovalRequestNotFound(resolution.request_id.clone()),
            "UNKNOWN_REQUEST",
        ));
    }
    if !record.state.is_pending() {
        // An identical replay of the recorded answer is not a second answer.
        if record.resolved_choice.as_deref() == Some(choice_token(resolution.choice))
            && record.resolved_session_id.as_deref() == resolution.session_id.as_deref()
        {
            let grant: Option<ApprovalGrantRecord> = transaction
                .query_row(
                    &format!(
                        "SELECT {APPROVAL_GRANT_COLUMNS} FROM approval_grants WHERE request_id = ?1"
                    ),
                    params![resolution.request_id],
                    row_to_approval_grant,
                )
                .optional()?;
            return Ok(ResolutionStep::Committed(Box::new(
                ApprovalResolutionOutcome {
                    request: record,
                    grant,
                    outcome: choice_outcome(resolution.choice),
                    scope: choice_scope(resolution.choice),
                    event_sequence: 0,
                    replayed: true,
                },
            )));
        }
        return Ok(ResolutionStep::Refused(
            LedgerError::ApprovalRequestResolved {
                request_id: resolution.request_id.clone(),
                state: record.state.as_str().to_owned(),
            },
            "ALREADY_RESOLVED",
        ));
    }
    if resolution.expected_projection_revision != record.projection_revision {
        return Ok(ResolutionStep::Refused(
            LedgerError::StaleProjectionRevision {
                expected: resolution.expected_projection_revision,
                observed: record.projection_revision,
            },
            "STALE_PROJECTION",
        ));
    }
    // Context expiry wins over the clock: either way the request is expired and
    // must never be reused (BS §26.13).
    if resolution.current_context != record.context() {
        expire_in(
            transaction,
            &record,
            ApprovalExpiryReason::ContextExpiry,
            resolution.now,
        )?;
        return Ok(ResolutionStep::Expired(
            LedgerError::ApprovalContextChanged(resolution.request_id.clone()),
            "CONTEXT_CHANGED",
        ));
    }
    if record.clock_expired_at(resolution.now) {
        expire_in(
            transaction,
            &record,
            ApprovalExpiryReason::ClockExpiry,
            resolution.now,
        )?;
        return Ok(ResolutionStep::Expired(
            LedgerError::ApprovalRequestExpired(resolution.request_id.clone()),
            "CLOCK_EXPIRED",
        ));
    }
    if !record.offers(resolution.choice) {
        return Ok(ResolutionStep::Refused(
            LedgerError::ApprovalChoiceNotOffered {
                request_id: resolution.request_id.clone(),
                choice: choice_token(resolution.choice).to_owned(),
            },
            "CHOICE_NOT_OFFERED",
        ));
    }
    let scope = choice_scope(resolution.choice);
    let outcome = choice_outcome(resolution.choice);
    let state = match outcome {
        DecisionOutcome::Allow => ApprovalRequestState::Granted,
        DecisionOutcome::Deny => ApprovalRequestState::Denied,
        DecisionOutcome::Ask => ApprovalRequestState::Paused,
    };
    let mut grant = None;
    if let Some(grant_scope) = resolution.choice.scope() {
        // A session-scoped grant without a session would be an unbounded
        // approval, so it is refused exactly as the policy model refuses it.
        let session_id = match resolution.session_id.as_deref() {
            Some(session_id) => session_id,
            None if grant_scope == ApprovalScope::Session => {
                return Ok(ResolutionStep::Refused(
                    LedgerError::MalformedApprovalRequest(
                        "a session-scoped grant needs a session identity".to_owned(),
                    ),
                    "SESSION_REQUIRED",
                ));
            }
            None => "",
        };
        let grant_id = format!("grant-{}-{}", resolution.request_id, state.as_str());
        transaction.execute(
            "INSERT INTO approval_grants
                (grant_id, request_id, project_id, task_id, workspace_id,
                 bound_action_hash, task_revision, policy_revision, scope,
                 session_id, projection_revision, granted_at, consumed_at, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, NULL, ?13)",
            params![
                grant_id,
                record.request_id,
                record.project_id,
                record.task_id,
                record.workspace_id,
                record.bound_action_hash,
                record.task_revision as i64,
                record.policy_revision as i64,
                grant_scope.as_str(),
                session_id,
                record.projection_revision as i64,
                resolution.now as i64,
                serde_json::json!({
                    "grantId": grant_id,
                    "requestId": record.request_id,
                    "scope": grant_scope.as_str(),
                    "sessionId": session_id,
                })
                .to_string(),
            ],
        )?;
        grant = Some(ApprovalGrantRecord {
            grant_id,
            request_id: record.request_id.clone(),
            project_id: record.project_id.clone(),
            task_id: record.task_id.clone(),
            workspace_id: record.workspace_id.clone(),
            bound_action_hash: record.bound_action_hash.clone(),
            task_revision: record.task_revision,
            policy_revision: record.policy_revision,
            scope: grant_scope,
            session_id: Some(session_id.to_owned()),
            projection_revision: record.projection_revision,
            granted_at: resolution.now,
            consumed_at: None,
        });
    }
    transaction.execute(
        "UPDATE approval_requests
         SET state = ?2, resolved_choice = ?3, resolved_scope = ?4,
             resolved_session_id = ?5, resolved_at = ?6
         WHERE request_id = ?1 AND state = ?7",
        params![
            record.request_id,
            state.as_str(),
            choice_token(resolution.choice),
            scope.as_str(),
            resolution.session_id,
            resolution.now as i64,
            ApprovalRequestState::Pending.as_str()
        ],
    )?;
    if outcome != DecisionOutcome::Ask {
        let event_kind = match outcome {
            DecisionOutcome::Allow => ApprovalEventKind::Granted,
            _ => ApprovalEventKind::Denied,
        };
        append_event(
            transaction,
            &record.project_id,
            next_sequence(transaction, &record.project_id)?,
            event_kind.as_str(),
            Some(&record.task_id),
            &approval_event_payload(&ApprovalEventSubject::of(&record, state, None)),
            resolution.now,
        )?;
    }
    // Deferring is neither a grant nor a denial, so no permission event is
    // invented for it; the decision event below records the deferral.
    let decision_sequence = next_sequence(transaction, &record.project_id)?;
    append_event(
        transaction,
        &record.project_id,
        decision_sequence,
        DECISION_RESOLVE_EVENT,
        Some(&record.task_id),
        &serde_json::json!({
            "requestId": record.request_id,
            "accepted": true,
            "outcome": outcome.as_str(),
            "scope": scope.as_str(),
            "choice": choice_token(resolution.choice),
            "state": state.as_str(),
            "projectionRevision": record.projection_revision,
            "grantId": grant.as_ref().map(|grant| grant.grant_id.clone()),
            "sessionId": resolution.session_id,
        }),
        resolution.now,
    )?;
    let mut resolved = record;
    resolved.state = state;
    resolved.resolved_choice = Some(choice_token(resolution.choice).to_owned());
    resolved.resolved_scope = Some(scope.as_str().to_owned());
    resolved.resolved_session_id = resolution.session_id.clone();
    resolved.resolved_at = Some(resolution.now);
    Ok(ResolutionStep::Committed(Box::new(
        ApprovalResolutionOutcome {
            request: resolved,
            grant,
            outcome,
            scope,
            event_sequence: decision_sequence,
            replayed: false,
        },
    )))
}
