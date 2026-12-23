//! `decision.resolve`: the authenticated answer to a pending background
//! approval (build spec §76.1, §76.4, §26.13; `nirman-schemas.md` §1.42).
//!
//! The handler owns no approval state and grants nothing. It reads the durable
//! request the approval store recorded, checks that the answer is being given
//! to *that* bound action under *that* projection revision and policy context,
//! sweeps the requests §26.13 has already expired, and hands the answer to the
//! store, which alone commits it. The five answers are the canonical
//! `ApprovalChoice` set: approve once, approve for the session, deny once, deny
//! the task, and pause the task until later.
//!
//! Two refusals are deliberately different:
//!
//! - a caller that answers a bound action it no longer holds, or that presents
//!   a policy context the request was not raised under, is refused as a
//!   conflict and the request is left exactly as it was — a wrong answer must
//!   never expire a live approval;
//! - a request whose *own* durable task revision moved, whose clock ran out, or
//!   whose action fingerprint changed expires durably through the store's
//!   `approval_expired` path (§26.13), because those changes make the question
//!   itself obsolete.

use nirman_control_plane::{
    ApprovalChoice, ApprovalContext, ApprovalRequestRecord, ApprovalResolution, Ledger,
    LedgerError, choice_token, parse_choice,
};
use serde_json::{Value, json};

use crate::orchestration::{
    CoordinationError, now_epoch_seconds, number, optional_number, optional_text, text,
};

/// Serve `decision.resolve` at the current wall clock.
pub fn resolve(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
) -> Result<Value, CoordinationError> {
    resolve_at(ledger, project_id, payload, now_epoch_seconds())
}

/// Serve `decision.resolve` at `now` (epoch seconds).
pub fn resolve_at(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
    now: u64,
) -> Result<Value, CoordinationError> {
    let request_id = text(payload, "requestId")?.to_owned();
    let bound_action_hash = text(payload, "boundActionHash")?.to_owned();
    let expected_projection_revision = number(payload, "projectionRevision")?;
    let choice = chosen_choice(payload)?;
    let session_id = optional_text(payload, "sessionId").map(str::to_owned);

    // §26.13 expiry comes first: a pending request whose task state, policy
    // context, or clock ran out is never answerable, and the sweep is what
    // makes that durable.
    let expired = sweep_expired(ledger, project_id, now)?;

    let record = ledger
        .approval_request(&request_id)?
        .filter(|record| record.project_id == project_id)
        .ok_or_else(|| CoordinationError::Invalid {
            code: "UNKNOWN_REQUEST",
            message: format!("no approval request '{request_id}' exists in project '{project_id}'"),
        })?;

    // The answer must name the exact action the card showed. A different
    // fingerprint is a different question, so the pending request is left
    // untouched and the answer is refused as a conflict.
    if record.bound_action_hash != bound_action_hash {
        return Err(CoordinationError::Conflict {
            code: "BOUND_ACTION_CHANGED",
            message: format!(
                "the approval request '{request_id}' is bound to another action than the one answered"
            ),
        });
    }
    if let Some(presented) = optional_text(payload, "policyContextRef")
        && record.policy_context_ref.as_deref() != Some(presented)
    {
        return Err(CoordinationError::Conflict {
            code: "POLICY_CONTEXT_CHANGED",
            message: format!(
                "the approval request '{request_id}' was raised under another policy context"
            ),
        });
    }
    if let Some(presented) = optional_number(payload, "policyRevision")
        && presented != record.policy_revision
    {
        return Err(CoordinationError::Conflict {
            code: "POLICY_REVISION_CHANGED",
            message: format!(
                "the approval request '{request_id}' was raised under policy revision {}, not {presented}",
                record.policy_revision
            ),
        });
    }
    if expected_projection_revision != record.projection_revision {
        // The canonical stale-projection refusal: the caller must resubscribe
        // and re-read the action center before it answers.
        return Err(LedgerError::StaleProjectionRevision {
            expected: expected_projection_revision,
            observed: record.projection_revision,
        }
        .into());
    }
    if choice.scope() == Some(nirman_policy::ApprovalScope::Session) && session_id.is_none() {
        // A session-scoped grant with no session would be an unbounded approval.
        return Err(CoordinationError::Invalid {
            code: "SESSION_REQUIRED",
            message: "approving for the session requires the session identity it is bounded by"
                .to_owned(),
        });
    }
    let current_task_revision = current_task_revision(ledger, &record)?;
    if current_task_revision != record.task_revision {
        // The task moved past the revision the request was raised against. That
        // is §26.13 context expiry, so it is committed as one.
        ledger.expire_approvals(
            project_id,
            now,
            &[(
                record.request_id.clone(),
                ApprovalContext {
                    action_fingerprint: record.bound_action_hash.clone(),
                    task_revision: current_task_revision,
                    policy_revision: record.policy_revision,
                },
            )],
        )?;
        return Err(CoordinationError::Conflict {
            code: "TASK_REVISION_CHANGED",
            message: format!(
                "task '{}' advanced to revision {current_task_revision} after the approval request was raised at revision {}",
                record.task_id, record.task_revision
            ),
        });
    }

    let outcome = ledger.resolve_approval(&ApprovalResolution {
        project_id: project_id.to_owned(),
        request_id: record.request_id.clone(),
        choice,
        session_id,
        expected_projection_revision,
        current_context: record.context(),
        now,
    })?;

    let grant = match &outcome.grant {
        Some(grant) => json!({
            "grantId": grant.grant_id,
            "scope": grant.scope.as_str(),
            "sessionId": grant.session_id,
            "authorizes": grant.authorizes(
                &outcome.request.context(),
                resolution_session(outcome.request.resolved_session_id.as_deref()),
                now,
            ),
            "consumedAt": grant.consumed_at,
        }),
        None => Value::Null,
    };
    let pending = ledger.pending_approvals(project_id, now)?;
    Ok(json!({
        "decision": {
            "requestId": outcome.request.request_id,
            "taskId": outcome.request.task_id,
            "state": outcome.request.state.as_str(),
            "outcome": outcome.outcome.as_str(),
            "scope": outcome.scope.as_str(),
            "choice": choice_token(choice),
            "resolvedAt": outcome.request.resolved_at,
            "expiryReason": outcome.request.expiry_reason,
            "eventSequence": outcome.event_sequence,
            "replayed": outcome.replayed,
        },
        "grant": grant,
        "approval": approval_card(&outcome.request),
        "approvals": pending_cards(&pending),
        "pending": pending
            .iter()
            .map(|record| record.request_id.clone())
            .collect::<Vec<_>>(),
        "expired": expired
            .iter()
            .map(|record| json!({
                "requestId": record.request_id,
                "expiryReason": record.expiry_reason,
            }))
            .collect::<Vec<_>>(),
    }))
}

/// The session a resolved answer was given in, for a grant authorization check.
fn resolution_session(session_id: Option<&str>) -> Option<&str> {
    session_id
}

/// The authority that owns a background approval decision.
///
/// Build spec §26.13 makes the approval store the policy authority's durable
/// record — every request is raised, bound, expired, and answered there — so the
/// owner of a card is a property of the store that holds it, not a value a
/// caller supplies.
const APPROVAL_OWNING_AUTHORITY: &str = "PolicyAuthority";

/// The non-sensitive projection of an approval request.
///
/// The policy context reference, the credential reference, and the bound path
/// or destination stay out of the response: §76.2 makes them sensitive, and the
/// card only needs to say that they exist. Everything else is the record's own
/// field, under the canonical card names the Action Center reads: the request
/// and its bound action, the owning authority, the requested action, its
/// consequence, the offered choices, the expiry, and the projection revision
/// the answer must name.
fn approval_card(record: &ApprovalRequestRecord) -> Value {
    json!({
        "id": record.request_id,
        "requestId": record.request_id,
        "taskId": record.task_id,
        "workspaceId": record.workspace_id,
        "boundActionHash": record.bound_action_hash,
        "owningAuthority": APPROVAL_OWNING_AUTHORITY,
        "operation": record.action,
        "action": record.action,
        "workerRole": record.worker_role,
        "policyRule": record.policy_rule,
        "policyReason": record.risk_explanation,
        "riskClass": record.risk_class,
        "policyOutcome": record.policy_outcome,
        "riskExplanation": record.risk_explanation,
        "consequence": record.predicted_side_effect,
        "requestedData": record.requested_data,
        "predictedSideEffect": record.predicted_side_effect,
        "choices": record.choices,
        "state": record.state.as_str(),
        "taskRevision": record.task_revision,
        "policyRevision": record.policy_revision,
        "projectionRevision": record.projection_revision,
        "expiresAt": record.expires_at,
        "expirySeconds": record.expiry_seconds,
        "hasPolicyContext": record.policy_context_ref.is_some(),
        "hasCredential": record.credential_reference.is_some(),
    })
}

/// The cards the Action Center shows: the requests still pending at `now`.
fn pending_cards(pending: &[ApprovalRequestRecord]) -> Vec<Value> {
    pending.iter().map(approval_card).collect()
}

/// Expire every pending request of the project whose context changed or whose
/// clock ran out (build spec §26.13).
fn sweep_expired(
    ledger: &Ledger,
    project_id: &str,
    now: u64,
) -> Result<Vec<ApprovalRequestRecord>, LedgerError> {
    let mut contexts = Vec::new();
    for record in ledger.approval_requests_for_project(project_id)? {
        if !record.state.is_pending() {
            continue;
        }
        let task_revision = ledger
            .task(&record.task_id)?
            .map_or(record.task_revision, |task| task.revision);
        contexts.push((
            record.request_id.clone(),
            ApprovalContext {
                action_fingerprint: record.bound_action_hash.clone(),
                task_revision,
                policy_revision: record.policy_revision,
            },
        ));
    }
    ledger.expire_approvals(project_id, now, &contexts)
}

/// The task revision the request's task is at now.
fn current_task_revision(
    ledger: &Ledger,
    record: &ApprovalRequestRecord,
) -> Result<u64, CoordinationError> {
    match ledger.task(&record.task_id)? {
        Some(task) => Ok(task.revision),
        None => Err(CoordinationError::Conflict {
            code: "TASK_NOT_FOUND",
            message: format!(
                "the approval request '{}' names task '{}', which no longer exists",
                record.request_id, record.task_id
            ),
        }),
    }
}

/// The canonical answer a `decision.resolve` payload carries.
///
/// The payload names the choice directly (`APPROVE_ONCE`,
/// `APPROVE_FOR_SESSION`, `DENY_ONCE`, `DENY_TASK`, `PAUSE_UNTIL_LATER`) or the
/// §76.4 outcome token with its §26.13 scope qualifier. Both spellings resolve
/// to the same closed five-choice set; nothing else is accepted.
fn chosen_choice(payload: &Value) -> Result<ApprovalChoice, CoordinationError> {
    if let Some(token) = optional_text(payload, "choice") {
        return parse_choice(token).ok_or_else(|| CoordinationError::Invalid {
            code: "CHOICE_NOT_CANONICAL",
            message: format!("'{token}' is not one of the five canonical approval choices"),
        });
    }
    let outcome = optional_text(payload, "outcome").map(str::to_ascii_uppercase);
    let scope = optional_text(payload, "scope").map(str::to_ascii_uppercase);
    match (outcome.as_deref(), scope.as_deref()) {
        (Some("ALLOW"), Some("ONCE")) => Ok(ApprovalChoice::ApproveOnce),
        (Some("ALLOW"), Some("SESSION")) => Ok(ApprovalChoice::ApproveForSession),
        (Some("DENY"), Some("ONCE")) => Ok(ApprovalChoice::DenyOnce),
        (Some("DENY"), Some("DENY_TASK")) => Ok(ApprovalChoice::DenyTask),
        (Some("ASK"), Some("PAUSE")) => Ok(ApprovalChoice::PauseUntilLater),
        (Some(outcome), Some(scope)) => Err(CoordinationError::Invalid {
            code: "CHOICE_NOT_CANONICAL",
            message: format!("outcome '{outcome}' with scope '{scope}' is not an approval answer"),
        }),
        _ => Err(CoordinationError::Invalid {
            code: "MISSING_FIELD",
            message: "the payload requires a \"choice\" or an \"outcome\" with its \"scope\""
                .to_owned(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_control_plane::{ApprovalRequestInput, TaskScheduler};
    use nirman_policy::{ApprovalBinding, ApprovalChoice, PolicyOutcome, RiskClass};
    use serde_json::json;

    const PROJECT: &str = "project-a";

    fn ledger() -> Ledger {
        Ledger::open_in_memory().expect("ledger")
    }

    /// A ledger with one running task and one pending approval request.
    fn fixture(choices: &[ApprovalChoice]) -> (Ledger, String) {
        let ledger = ledger();
        TaskScheduler::new(&ledger)
            .start(PROJECT, "task-1", "build a notes app")
            .expect("task");
        let task_revision = ledger
            .task("task-1")
            .expect("task")
            .expect("present")
            .revision;
        let request = nirman_policy::ApprovalRequest {
            request_id: "approval-1".to_owned(),
            task_id: "task-1".to_owned(),
            binding: ApprovalBinding {
                action: "write src/main/kotlin/Main.kt".to_owned(),
                worker_role: "Android Data and Integration Worker".to_owned(),
                workspace_id: "workspace-1".to_owned(),
                path_or_destination: Some("src/main/kotlin/Main.kt".to_owned()),
                policy_rule: "protected-path".to_owned(),
            },
            task_revision,
            policy_revision: 7,
            risk_class: RiskClass::HARD_GATED,
            risk_explanation: "the action writes a protected path".to_owned(),
            requested_data: vec!["src/main/kotlin/Main.kt".to_owned()],
            predicted_side_effect: "the file is replaced".to_owned(),
            choices: choices.to_vec(),
            policy_outcome: PolicyOutcome::Ask,
        };
        let record = ledger
            .request_approval(&ApprovalRequestInput {
                project_id: PROJECT.to_owned(),
                request,
                operation: "WriteFile".to_owned(),
                policy_reason: "the action writes a protected path".to_owned(),
                owning_authority: "PolicyAuthority".to_owned(),
                session_id: Some("session-1".to_owned()),
                policy_context_ref: Some("policy-context-1".to_owned()),
                credential_reference: None,
                projection_revision: 3,
                expiry_seconds: 3_600,
                created_at: 1_000,
            })
            .expect("request");
        let hash = record.bound_action_hash.clone();
        (ledger, hash)
    }

    fn all_choices() -> Vec<ApprovalChoice> {
        ApprovalChoice::ALL.to_vec()
    }

    fn answer(hash: &str, choice: &str) -> Value {
        json!({
            "requestId": "approval-1",
            "choice": choice,
            "boundActionHash": hash,
            "projectionRevision": 3,
            "sessionId": "session-1",
        })
    }

    #[test]
    fn approving_once_grants_the_bound_action_once() {
        let (ledger, hash) = fixture(&all_choices());
        let response =
            resolve_at(&ledger, PROJECT, &answer(&hash, "APPROVE_ONCE"), 1_010).expect("resolved");
        assert_eq!(response["decision"]["state"], "GRANTED");
        assert_eq!(response["decision"]["outcome"], "ALLOW");
        assert_eq!(response["decision"]["scope"], "ONCE");
        assert_eq!(response["grant"]["scope"], "once");
        assert_eq!(response["grant"]["authorizes"], true);
        // The card is returned without its sensitive context reference.
        assert_eq!(response["approval"]["hasPolicyContext"], true);
        assert!(response["approval"].get("policyContextRef").is_none());

        // The grant now authorizes the bound action exactly once.
        let grant_id = response["grant"]["grantId"].as_str().expect("grant");
        assert!(
            ledger
                .consume_approval_grant(grant_id, 1_011)
                .expect("consumed")
        );
        assert!(
            !ledger
                .consume_approval_grant(grant_id, 1_012)
                .expect("second consumption"),
            "a one-shot grant is spent once"
        );
    }

    #[test]
    fn approving_for_the_session_is_bounded_by_the_session() {
        let (ledger, hash) = fixture(&all_choices());
        let response = resolve_at(
            &ledger,
            PROJECT,
            &answer(&hash, "APPROVE_FOR_SESSION"),
            1_010,
        )
        .expect("resolved");
        assert_eq!(response["decision"]["state"], "GRANTED");
        assert_eq!(response["decision"]["scope"], "SESSION");
        assert_eq!(response["grant"]["sessionId"], "session-1");
        assert_eq!(response["grant"]["authorizes"], true);
        assert_eq!(
            ledger
                .approval_grants("approval-1")
                .expect("grants")
                .first()
                .expect("grant")
                .session_id
                .as_deref(),
            Some("session-1")
        );
    }

    #[test]
    fn a_session_grant_without_a_session_is_refused() {
        let (ledger, hash) = fixture(&all_choices());
        let mut payload = answer(&hash, "APPROVE_FOR_SESSION");
        payload["sessionId"] = Value::Null;
        let error = resolve_at(&ledger, PROJECT, &payload, 1_010).expect_err("refused");
        assert_eq!(error.code(), "SESSION_REQUIRED");
        assert_eq!(
            ledger
                .approval_request("approval-1")
                .expect("record")
                .expect("present")
                .state
                .as_str(),
            "PENDING",
            "a refused answer leaves the request open"
        );
    }

    #[test]
    fn denying_and_pausing_record_their_own_states() {
        let (ledger, hash) = fixture(&all_choices());
        let denied =
            resolve_at(&ledger, PROJECT, &answer(&hash, "DENY_ONCE"), 1_010).expect("denied");
        assert_eq!(denied["decision"]["state"], "DENIED");
        assert_eq!(denied["decision"]["outcome"], "DENY");
        assert_eq!(denied["grant"], Value::Null);

        let (ledger, hash) = fixture(&all_choices());
        let paused = resolve_at(&ledger, PROJECT, &answer(&hash, "PAUSE_UNTIL_LATER"), 1_010)
            .expect("paused");
        assert_eq!(paused["decision"]["state"], "PAUSED");
        assert_eq!(paused["decision"]["outcome"], "ASK");
        assert_eq!(paused["decision"]["scope"], "PAUSE");
        assert_eq!(paused["grant"], Value::Null);
    }

    #[test]
    fn the_outcome_and_scope_spelling_answers_the_same_way() {
        let (ledger, hash) = fixture(&all_choices());
        let payload = json!({
            "requestId": "approval-1",
            "outcome": "ALLOW",
            "scope": "ONCE",
            "boundActionHash": hash,
            "projectionRevision": 3,
        });
        let response = resolve_at(&ledger, PROJECT, &payload, 1_010).expect("resolved");
        assert_eq!(response["decision"]["choice"], "APPROVE_ONCE");
        assert_eq!(response["decision"]["state"], "GRANTED");

        let (ledger, hash) = fixture(&all_choices());
        let payload = json!({
            "requestId": "approval-1",
            "outcome": "ALLOW",
            "scope": "SIDEWAYS",
            "boundActionHash": hash,
            "projectionRevision": 3,
        });
        let error = resolve_at(&ledger, PROJECT, &payload, 1_010).expect_err("refused");
        assert_eq!(error.code(), "CHOICE_NOT_CANONICAL");
    }

    #[test]
    fn a_changed_bound_action_or_policy_context_is_a_conflict() {
        let (ledger, _hash) = fixture(&all_choices());
        let error = resolve_at(
            &ledger,
            PROJECT,
            &answer("another-action-hash", "APPROVE_ONCE"),
            1_010,
        )
        .expect_err("refused");
        assert_eq!(error.code(), "BOUND_ACTION_CHANGED");

        let (ledger, hash) = fixture(&all_choices());
        let mut payload = answer(&hash, "APPROVE_ONCE");
        payload["policyContextRef"] = json!("policy-context-2");
        let error = resolve_at(&ledger, PROJECT, &payload, 1_010).expect_err("refused");
        assert_eq!(error.code(), "POLICY_CONTEXT_CHANGED");
        assert_eq!(
            ledger
                .approval_request("approval-1")
                .expect("record")
                .expect("present")
                .state
                .as_str(),
            "PENDING",
            "a conflict never expires the live request"
        );

        let mut payload = answer(&hash, "APPROVE_ONCE");
        payload["policyRevision"] = json!(8);
        let error = resolve_at(&ledger, PROJECT, &payload, 1_010).expect_err("refused");
        assert_eq!(error.code(), "POLICY_REVISION_CHANGED");
    }

    #[test]
    fn a_stale_projection_revision_is_refused_without_touching_the_request() {
        let (ledger, hash) = fixture(&all_choices());
        let mut payload = answer(&hash, "APPROVE_ONCE");
        payload["projectionRevision"] = json!(2);
        let error = resolve_at(&ledger, PROJECT, &payload, 1_010).expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Ledger(LedgerError::StaleProjectionRevision {
                expected: 2,
                observed: 3
            })
        ));
        assert_eq!(
            ledger
                .approval_request("approval-1")
                .expect("record")
                .expect("present")
                .state
                .as_str(),
            "PENDING"
        );
    }

    #[test]
    fn an_elapsed_clock_expires_the_request_durably() {
        let (ledger, hash) = fixture(&all_choices());
        // The fixture's clock runs out at 1_000 + 3_600.
        let error = resolve_at(&ledger, PROJECT, &answer(&hash, "APPROVE_ONCE"), 4_600)
            .expect_err("refused");
        assert_eq!(error.code(), "ALREADY_RESOLVED");
        let record = ledger
            .approval_request("approval-1")
            .expect("record")
            .expect("present");
        assert_eq!(record.state.as_str(), "EXPIRED");
        assert_eq!(record.expiry_reason.as_deref(), Some("clock_expiry"));
        // Exactly one durable expiry event was written.
        let expiries = ledger
            .events_after(PROJECT, 0)
            .expect("events")
            .into_iter()
            .filter(|event| event.payload["requestId"] == "approval-1")
            .filter(|event| event.payload["expiryReason"].as_str() == Some("clock_expiry"))
            .count();
        assert_eq!(expiries, 1);
    }

    #[test]
    fn a_task_that_moved_past_the_request_revision_expires_it() {
        let (ledger, hash) = fixture(&all_choices());
        TaskScheduler::new(&ledger)
            .pause("task-1")
            .expect("the task advances a revision");
        let error = resolve_at(&ledger, PROJECT, &answer(&hash, "APPROVE_ONCE"), 1_010)
            .expect_err("refused");
        assert_eq!(error.code(), "TASK_REVISION_CHANGED");
        let record = ledger
            .approval_request("approval-1")
            .expect("record")
            .expect("present");
        assert_eq!(record.state.as_str(), "EXPIRED");
        assert_eq!(record.expiry_reason.as_deref(), Some("context_expiry"));
    }

    #[test]
    fn an_already_answered_request_reports_the_prior_answer() {
        let (ledger, hash) = fixture(&all_choices());
        let first =
            resolve_at(&ledger, PROJECT, &answer(&hash, "APPROVE_ONCE"), 1_010).expect("resolved");
        assert_eq!(first["decision"]["replayed"], false);
        let second =
            resolve_at(&ledger, PROJECT, &answer(&hash, "APPROVE_ONCE"), 1_011).expect("replayed");
        assert_eq!(second["decision"]["replayed"], true);
        assert_eq!(second["decision"]["state"], "GRANTED");

        // A different answer to the same request is refused, never applied.
        let error =
            resolve_at(&ledger, PROJECT, &answer(&hash, "DENY_TASK"), 1_012).expect_err("refused");
        assert_eq!(error.code(), "ALREADY_RESOLVED");
    }

    #[test]
    fn a_choice_the_request_does_not_offer_is_refused() {
        let (ledger, hash) = fixture(&[ApprovalChoice::ApproveOnce, ApprovalChoice::DenyOnce]);
        let error =
            resolve_at(&ledger, PROJECT, &answer(&hash, "DENY_TASK"), 1_010).expect_err("refused");
        assert_eq!(error.code(), "CHOICE_NOT_OFFERED");

        let (ledger, hash) = fixture(&all_choices());
        let error =
            resolve_at(&ledger, PROJECT, &answer(&hash, "MAYBE"), 1_010).expect_err("refused");
        assert_eq!(error.code(), "CHOICE_NOT_CANONICAL");

        let error = resolve_at(&ledger, PROJECT, &json!({}), 1_010).expect_err("refused");
        assert_eq!(error.code(), "MISSING_FIELD");
    }

    #[test]
    fn an_unknown_or_foreign_request_is_refused() {
        let (ledger, hash) = fixture(&all_choices());
        let mut payload = answer(&hash, "APPROVE_ONCE");
        payload["requestId"] = json!("approval-missing");
        let error = resolve_at(&ledger, PROJECT, &payload, 1_010).expect_err("refused");
        assert_eq!(error.code(), "UNKNOWN_REQUEST");

        // The same request answered through another project scope is invisible.
        let error = resolve_at(&ledger, "project-b", &answer(&hash, "APPROVE_ONCE"), 1_010)
            .expect_err("refused");
        assert_eq!(error.code(), "UNKNOWN_REQUEST");
    }

    #[test]
    fn the_answer_survives_a_reopened_ledger() {
        let path = std::env::temp_dir().join(format!(
            "nirman-approval-durability-{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let hash = {
            let (ledger, hash) = fixture_on(&path);
            resolve_at(&ledger, PROJECT, &answer(&hash, "APPROVE_ONCE"), 1_010).expect("resolved");
            hash
        };
        // A reopen is a restart: the store must hold the committed answer and
        // the grant that answer produced.
        let ledger = Ledger::open(&path).expect("reopen");
        let record = ledger
            .approval_request("approval-1")
            .expect("record")
            .expect("present");
        assert_eq!(record.state.as_str(), "GRANTED");
        assert_eq!(record.resolved_choice.as_deref(), Some("APPROVE_ONCE"));
        let grants = ledger.approval_grants("approval-1").expect("grants");
        assert_eq!(grants.len(), 1);
        assert_eq!(grants[0].bound_action_hash, hash);
        assert!(
            ledger
                .pending_approvals(PROJECT, 1_010)
                .expect("pending")
                .is_empty()
        );
        let _ = std::fs::remove_file(&path);
    }

    /// A file-backed ledger with the same pending request as [`fixture`].
    fn fixture_on(path: &std::path::Path) -> (Ledger, String) {
        let ledger = Ledger::open(path).expect("ledger");
        TaskScheduler::new(&ledger)
            .start(PROJECT, "task-1", "build a notes app")
            .expect("task");
        let task_revision = ledger
            .task("task-1")
            .expect("task")
            .expect("present")
            .revision;
        let record = ledger
            .request_approval(&ApprovalRequestInput {
                project_id: PROJECT.to_owned(),
                request: nirman_policy::ApprovalRequest {
                    request_id: "approval-1".to_owned(),
                    task_id: "task-1".to_owned(),
                    binding: ApprovalBinding {
                        action: "write src/main/kotlin/Main.kt".to_owned(),
                        worker_role: "Android Data and Integration Worker".to_owned(),
                        workspace_id: "workspace-1".to_owned(),
                        path_or_destination: Some("src/main/kotlin/Main.kt".to_owned()),
                        policy_rule: "protected-path".to_owned(),
                    },
                    task_revision,
                    policy_revision: 7,
                    risk_class: RiskClass::HARD_GATED,
                    risk_explanation: "the action writes a protected path".to_owned(),
                    requested_data: vec!["src/main/kotlin/Main.kt".to_owned()],
                    predicted_side_effect: "the file is replaced".to_owned(),
                    choices: ApprovalChoice::ALL.to_vec(),
                    policy_outcome: PolicyOutcome::Ask,
                },
                operation: "WriteFile".to_owned(),
                policy_reason: "protected-path writes require approval".to_owned(),
                owning_authority: "PolicyAuthority".to_owned(),
                session_id: Some("session-1".to_owned()),
                policy_context_ref: Some("policy-context-1".to_owned()),
                credential_reference: None,
                projection_revision: 3,
                expiry_seconds: 3_600,
                created_at: 1_000,
            })
            .expect("request");
        (ledger, record.bound_action_hash)
    }

    #[test]
    fn the_card_carries_the_binding_the_answer_must_name() {
        let (ledger, hash) = fixture(&all_choices());
        let response =
            resolve_at(&ledger, PROJECT, &answer(&hash, "DENY_ONCE"), 1_010).expect("resolved");
        let card = &response["approval"];
        // The card and the answer are bound to one action: the request identity,
        // the action fingerprint, and the projection revision the caller must
        // present again.
        assert_eq!(card["id"], "approval-1");
        assert_eq!(card["requestId"], "approval-1");
        assert_eq!(card["boundActionHash"], hash);
        assert_eq!(card["owningAuthority"], "PolicyAuthority");
        assert_eq!(card["operation"], "write src/main/kotlin/Main.kt");
        assert_eq!(card["consequence"], "the file is replaced");
        assert_eq!(card["policyReason"], "the action writes a protected path");
        assert!(card["expiresAt"].as_u64().is_some_and(|at| at > 1_010));
        assert_eq!(card["projectionRevision"].as_u64(), Some(3));
        // The choices are the record's offered set, and no certificate or
        // credential reference leaks into a card.
        assert!(
            card["choices"]
                .as_array()
                .is_some_and(|set| !set.is_empty())
        );
        assert!(card.get("credentialReference").is_none());
        assert_eq!(card["hasCredential"], false);
    }

    #[test]
    fn the_pending_projection_lists_the_cards_still_waiting() {
        let (ledger, hash) = fixture(&all_choices());
        let request_id = "approval-2";
        let task_revision = ledger
            .task("task-1")
            .expect("task")
            .expect("present")
            .revision;
        ledger
            .request_approval(&nirman_control_plane::ApprovalRequestInput {
                project_id: PROJECT.to_owned(),
                request: nirman_policy::ApprovalRequest {
                    request_id: request_id.to_owned(),
                    task_id: "task-1".to_owned(),
                    binding: nirman_policy::ApprovalBinding {
                        action: "delete the build directory".to_owned(),
                        worker_role: "Release Worker".to_owned(),
                        workspace_id: "workspace-1".to_owned(),
                        path_or_destination: Some("build".to_owned()),
                        policy_rule: "destructive-command".to_owned(),
                    },
                    task_revision,
                    policy_revision: 7,
                    risk_class: RiskClass::HARD_GATED,
                    risk_explanation: "the action removes built outputs".to_owned(),
                    requested_data: vec!["build".to_owned()],
                    predicted_side_effect: "the build directory is removed".to_owned(),
                    choices: all_choices(),
                    policy_outcome: PolicyOutcome::Ask,
                },
                operation: "WriteFile".to_owned(),
                policy_reason: "the action writes a protected path".to_owned(),
                owning_authority: "PolicyAuthority".to_owned(),
                session_id: Some("session-1".to_owned()),
                policy_context_ref: None,
                credential_reference: None,
                projection_revision: 3,
                expiry_seconds: 600,
                created_at: 1_000,
            })
            .expect("second request");

        let response =
            resolve_at(&ledger, PROJECT, &answer(&hash, "DENY_ONCE"), 1_010).expect("resolved");
        // The answered request left the pending set; the other one is still
        // projected as a card with its own binding.
        assert_eq!(response["pending"], json!([request_id]));
        let cards = response["approvals"].as_array().expect("cards");
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0]["requestId"], request_id);
        assert_eq!(cards[0]["operation"], "delete the build directory");
        assert_eq!(cards[0]["owningAuthority"], "PolicyAuthority");
        assert!(
            cards[0]["boundActionHash"]
                .as_str()
                .is_some_and(|hash| !hash.is_empty())
        );
    }
}
