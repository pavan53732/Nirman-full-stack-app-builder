//! The worker-coordination commands: `worker.handoff.submit`,
//! `worker.handoff.acknowledge`, `worker.reconcile`, and `worker.step`
//! (build spec §76.1; technical architecture §5.2, §6.3–§6.5, §27.3–§27.4).
//!
//! Every handler reads the durable worker state the scheduler and the lease
//! manager already committed — the worker run, its lease and fencing epoch, the
//! process record the supervisor wrote when it spawned the attempt, and the
//! task claim — and refuses a request whose identity has moved underneath it.
//! A handoff or a step that names a fenced epoch, a superseded task revision, or
//! an evidence watermark the project has not reached is a stale handoff, and a
//! stale handoff is never re-anchored silently: it is a typed conflict the
//! caller resolves by re-reading the projection.
//!
//! Nothing here launches a process. The transport that hosts a worker lives in
//! [`crate::worker_host`], and a handoff carries its results back over that
//! worker's connection; these handlers own the durable coordination records the
//! transport's messages are checked against.

use nirman_control_plane::{Ledger, WorkerRunRecord, WorkerState};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::orchestration::{
    CoordinationError, now_epoch_seconds, number, optional_number, optional_text, text, text_list,
};

/// The event a submitted handoff commits (BS §76.1 registry).
pub const HANDOFF_SUBMIT_EVENT: &str = "event.worker_handoff_submit";
/// The event a handoff acknowledgement commits.
pub const HANDOFF_ACKNOWLEDGE_EVENT: &str = "event.worker_handoff_acknowledge";
/// The event a reconciliation commits.
pub const WORKER_RECONCILE_EVENT: &str = "event.worker_reconcile";
/// The event one recorded worker step commits.
pub const WORKER_STEP_EVENT: &str = "event.worker_step";

/// The durable worker assignment one worker event reports
/// (`nirman-schemas.md` §1.61 `WorkerAssignment`).
///
/// The assignment's durable record in this build is the worker lease: it holds
/// the `assignmentStatus` of the attempt, its fencing epoch, and its attempt
/// counter, and the run holds the worker, task, role, and model profile. The
/// task-graph revisions of §1.61 have no durable store in this build, so they
/// are absent here rather than defaulted.
fn assignment_projection(
    run: &WorkerRunRecord,
    lease: Option<&nirman_control_plane::WorkerLease>,
) -> Value {
    let mut assignment = json!({
        "assignmentId": run.lease_id.clone(),
        "workerId": run.worker_run_id,
        "taskId": run.task_id,
        "role": run.role,
        "workspaceLease": run.lease_id.clone(),
        "modelProfile": run.model_profile_id,
        "attemptId": run.attempt_id,
        "fencingEpoch": run.lease_epoch,
    });
    if let Some(lease) = lease
        && let Some(fields) = assignment.as_object_mut()
    {
        fields.insert("status".to_owned(), json!(lease.assignment_status.as_str()));
        fields.insert("fencingEpoch".to_owned(), json!(lease.lease_epoch));
        fields.insert(
            "assignmentValidity".to_owned(),
            json!(if lease.reclaimed_by_epoch.is_some() {
                "INVALIDATED"
            } else {
                "CURRENT"
            }),
        );
    }
    assignment
}

/// A worker handoff: the structured result one worker returns for integration
/// (technical architecture §6.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffRecord {
    /// Handoff identity.
    pub handoff_id: String,
    /// Owning project.
    pub project_id: String,
    /// The task the handoff reports on.
    pub task_id: String,
    /// The worker run that produced it.
    pub worker_run_id: String,
    /// The lease the run executed under.
    pub lease_id: String,
    /// The fencing epoch the handoff was produced under.
    pub lease_epoch: u64,
    /// The task revision at submission.
    pub task_revision: u64,
    /// The project event sequence the handoff's evidence reaches.
    pub evidence_watermark: u64,
    /// A concise summary of the work.
    pub summary: String,
    /// The files the worker inspected.
    pub files_inspected: Vec<String>,
    /// The files the worker changed.
    pub files_changed: Vec<String>,
    /// The commands the worker ran.
    pub commands_run: Vec<String>,
    /// The tests the worker completed.
    pub tests_completed: Vec<String>,
    /// The evidence the worker refers to.
    pub evidence_refs: Vec<String>,
    /// The issues the worker could not resolve.
    pub unresolved_issues: Vec<String>,
    /// The assumptions the worker worked under.
    pub assumptions: Vec<String>,
    /// The worker's confidence in its result, from 0 to 1.
    pub confidence: f64,
    /// The next action the worker recommends.
    pub recommended_next_action: String,
    /// Submission time, epoch seconds.
    pub submitted_at: u64,
    /// The integration acknowledgement, once one was recorded.
    pub acknowledgement: Option<HandoffAcknowledgement>,
}

impl HandoffRecord {
    /// Whether `other` re-submits this handoff rather than a different one.
    ///
    /// A re-submission under the same identity must carry the same coordinated
    /// facts; anything else is a reused identity, not idempotency.
    fn restates(&self, other: &Self) -> bool {
        self.worker_run_id == other.worker_run_id
            && self.task_id == other.task_id
            && self.lease_epoch == other.lease_epoch
            && self.task_revision == other.task_revision
            && self.evidence_watermark == other.evidence_watermark
            && self.summary == other.summary
    }
}

/// The integration decision on a handoff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffAcknowledgement {
    /// `ACCEPTED` or `REJECTED`.
    pub decision: String,
    /// The acknowledging worker or orchestrator.
    pub acknowledged_by: String,
    /// The reason, when one was given.
    pub notes: Option<String>,
    /// Acknowledgement time, epoch seconds.
    pub acknowledged_at: u64,
}

/// The durable handoff record of one project, by identity.
pub fn handoff(
    ledger: &Ledger,
    project_id: &str,
    handoff_id: &str,
) -> Result<Option<HandoffRecord>, CoordinationError> {
    let mut found: Option<HandoffRecord> = None;
    for event in ledger.events_after(project_id, 0)? {
        if !matches!(
            event.event_type.as_str(),
            HANDOFF_SUBMIT_EVENT | HANDOFF_ACKNOWLEDGE_EVENT
        ) {
            continue;
        }
        let Some(record) = event.payload.get("handoff") else {
            continue;
        };
        let Ok(record) = serde_json::from_value::<HandoffRecord>(record.clone()) else {
            continue;
        };
        if record.project_id == project_id && record.handoff_id == handoff_id {
            found = Some(record);
        }
    }
    Ok(found)
}

/// Serve `worker.handoff.submit`.
pub fn submit_handoff(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
) -> Result<Value, CoordinationError> {
    submit_handoff_at(ledger, project_id, payload, now_epoch_seconds())
}

/// Serve `worker.handoff.submit` at `now` (epoch seconds).
pub fn submit_handoff_at(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
    now: u64,
) -> Result<Value, CoordinationError> {
    let handoff_id = text(payload, "handoffId")?.to_owned();
    let task_id = text(payload, "taskId")?.to_owned();
    let worker_run_id = text(payload, "workerRunId")?.to_owned();
    let lease_epoch = number(payload, "leaseEpoch")?;
    let task_revision = number(payload, "taskRevision")?;
    let evidence_watermark = number(payload, "evidenceWatermark")?;
    let summary = text(payload, "summary")?.to_owned();

    let (run, lease) = current_attempt(ledger, project_id, &task_id, &worker_run_id, lease_epoch)?;
    let durable_revision = ledger
        .task(&task_id)?
        .map(|task| task.revision)
        .ok_or_else(|| CoordinationError::Invalid {
            code: "TASK_NOT_FOUND",
            message: format!("the handoff names task '{task_id}', which does not exist"),
        })?;
    if task_revision != durable_revision {
        return Err(CoordinationError::Conflict {
            code: "STALE_TASK_REVISION",
            message: format!(
                "the handoff reports task revision {task_revision}, but task '{task_id}' is at revision {durable_revision}"
            ),
        });
    }
    let head = ledger.projection_revision(project_id)?;
    if evidence_watermark > head {
        return Err(CoordinationError::Conflict {
            code: "EVIDENCE_WATERMARK_AHEAD",
            message: format!(
                "the handoff cites evidence through sequence {evidence_watermark}, but project '{project_id}' is only at {head}"
            ),
        });
    }

    let candidate = HandoffRecord {
        handoff_id: handoff_id.clone(),
        project_id: project_id.to_owned(),
        task_id,
        worker_run_id,
        lease_id: lease.lease_id.clone(),
        lease_epoch: lease.lease_epoch,
        task_revision,
        evidence_watermark,
        summary,
        files_inspected: text_list(payload, "filesInspected"),
        files_changed: text_list(payload, "filesChanged"),
        commands_run: text_list(payload, "commandsRun"),
        tests_completed: text_list(payload, "testsCompleted"),
        evidence_refs: text_list(payload, "evidenceRefs"),
        unresolved_issues: text_list(payload, "unresolvedIssues"),
        assumptions: text_list(payload, "assumptions"),
        confidence: confidence(payload)?,
        recommended_next_action: optional_text(payload, "recommendedNextAction")
            .unwrap_or("")
            .to_owned(),
        submitted_at: now,
        acknowledgement: None,
    };
    if let Some(existing) = handoff(ledger, project_id, &handoff_id)? {
        if !existing.restates(&candidate) {
            return Err(CoordinationError::Conflict {
                code: "HANDOFF_ID_REUSED",
                message: format!(
                    "handoff '{handoff_id}' was already submitted for another attempt or revision"
                ),
            });
        }
        let replayed = existing.acknowledgement.is_some();
        return Ok(json!({
            "handoff": existing,
            "state": if replayed { "ACKNOWLEDGED" } else { "SUBMITTED" },
            "replayed": true,
            "workerState": run.state.as_str(),
        }));
    }

    let sequence = ledger.record_event(
        project_id,
        HANDOFF_SUBMIT_EVENT,
        Some(&candidate.task_id),
        json!({
            "handoff": candidate,
            "workerAssignment": assignment_projection(&run, Some(&lease)),
            "recordedAt": now,
        }),
    )?;
    Ok(json!({
        "handoff": candidate,
        "workerAssignment": assignment_projection(&run, Some(&lease)),
        "state": "SUBMITTED",
        "replayed": false,
        "eventSequence": sequence,
        "workerState": run.state.as_str(),
    }))
}

/// Serve `worker.handoff.acknowledge`.
pub fn acknowledge_handoff(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
) -> Result<Value, CoordinationError> {
    acknowledge_handoff_at(ledger, project_id, payload, now_epoch_seconds())
}

/// Serve `worker.handoff.acknowledge` at `now` (epoch seconds).
pub fn acknowledge_handoff_at(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
    now: u64,
) -> Result<Value, CoordinationError> {
    let handoff_id = text(payload, "handoffId")?.to_owned();
    let decision = text(payload, "decision")?.to_ascii_uppercase();
    if !matches!(decision.as_str(), "ACCEPTED" | "REJECTED") {
        return Err(CoordinationError::Invalid {
            code: "DECISION_NOT_CANONICAL",
            message: format!("'{decision}' is not ACCEPTED or REJECTED"),
        });
    }
    let mut record =
        handoff(ledger, project_id, &handoff_id)?.ok_or_else(|| CoordinationError::Invalid {
            code: "UNKNOWN_HANDOFF",
            message: format!("no handoff '{handoff_id}' exists in project '{project_id}'"),
        })?;
    if let Some(named) = optional_text(payload, "workerRunId")
        && named != record.worker_run_id
    {
        return Err(CoordinationError::Conflict {
            code: "HANDOFF_WORKER_MISMATCH",
            message: format!(
                "handoff '{handoff_id}' was submitted by worker run '{}', not '{named}'",
                record.worker_run_id
            ),
        });
    }
    if let Some(existing) = &record.acknowledgement {
        if existing.decision != decision {
            return Err(CoordinationError::Conflict {
                code: "HANDOFF_ALREADY_ACKNOWLEDGED",
                message: format!(
                    "handoff '{handoff_id}' was acknowledged as '{}' and its decision is final",
                    existing.decision
                ),
            });
        }
        return Ok(json!({
            "handoff": record,
            "state": "ACKNOWLEDGED",
            "replayed": true,
        }));
    }
    record.acknowledgement = Some(HandoffAcknowledgement {
        decision,
        acknowledged_by: optional_text(payload, "acknowledgedBy")
            .unwrap_or("orchestrator")
            .to_owned(),
        notes: optional_text(payload, "notes").map(str::to_owned),
        acknowledged_at: now,
    });
    let sequence = ledger.record_event(
        project_id,
        HANDOFF_ACKNOWLEDGE_EVENT,
        Some(&record.task_id),
        json!({
            "handoff": record,
            "workerAssignment": acknowledged_assignment(ledger, &record)?,
            "recordedAt": now,
        }),
    )?;
    Ok(json!({
        "handoff": record,
        "state": "ACKNOWLEDGED",
        "replayed": false,
        "eventSequence": sequence,
    }))
}

/// The durable assignment one handoff record belongs to.
fn acknowledged_assignment(
    ledger: &Ledger,
    record: &HandoffRecord,
) -> Result<Value, CoordinationError> {
    let mut assignment = Value::Null;
    if let Some(run) = ledger.worker_run(&record.worker_run_id)? {
        let lease = ledger.worker_lease(&run.lease_id)?;
        assignment = assignment_projection(&run, lease.as_ref());
    }
    Ok(assignment)
}

/// A divergence between durable worker state and the observed attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReconciliationDivergence {
    /// A stable token naming the divergence.
    pub code: String,
    /// A safe explanation.
    pub message: String,
}

/// Serve `worker.reconcile`.
pub fn reconcile(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
) -> Result<Value, CoordinationError> {
    reconcile_at(ledger, project_id, payload, now_epoch_seconds())
}

/// Serve `worker.reconcile` at `now` (epoch seconds).
pub fn reconcile_at(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
    now: u64,
) -> Result<Value, CoordinationError> {
    let task_id = text(payload, "taskId")?.to_owned();
    let run = match optional_text(payload, "workerRunId") {
        Some(worker_run_id) => ledger
            .worker_run(worker_run_id)?
            .filter(|run| run.project_id == project_id && run.task_id == task_id)
            .ok_or_else(|| CoordinationError::Invalid {
                code: "UNKNOWN_WORKER_RUN",
                message: format!(
                    "worker run '{worker_run_id}' is not an attempt of task '{task_id}' in project '{project_id}'"
                ),
            })?,
        None => ledger
            .worker_runs_for_task(&task_id)?
            .into_iter()
            .next_back()
            .ok_or_else(|| CoordinationError::Conflict {
                code: "NO_WORKER_RUN",
                message: format!("task '{task_id}' has no worker attempt to reconcile"),
            })?,
    };
    if run.project_id != project_id {
        return Err(CoordinationError::Conflict {
            code: "WORKER_PROJECT_MISMATCH",
            message: format!(
                "worker run '{}' belongs to project '{}'",
                run.worker_run_id, run.project_id
            ),
        });
    }

    let mut divergences = Vec::new();
    let lease = ledger.worker_lease(&run.lease_id)?;
    let process = ledger.worker_process(&run.worker_run_id, run.attempt_id)?;
    let claim = ledger.task_claim(&task_id)?;

    match &lease {
        None => divergences.push(divergence(
            "LEASE_MISSING",
            format!("attempt {} records no lease", run.attempt_id),
        )),
        Some(lease) => {
            if lease.reclaimed_by_epoch.is_some() && !run.state.is_terminal() {
                divergences.push(divergence(
                    "LEASE_FENCED_BUT_RUN_LIVE",
                    "the lease was reclaimed, so the attempt is fenced, but the run is still live"
                        .to_owned(),
                ));
            }
            if lease.assignment_status.is_live() && lease.lease_expiry <= now {
                divergences.push(divergence(
                    "LEASE_EXPIRED",
                    format!(
                        "the lease expired at {} and the attempt is reclaimable",
                        lease.lease_expiry
                    ),
                ));
            }
            if lease.assignment_status.is_live() == run.state.is_terminal() {
                divergences.push(divergence(
                    "LEASE_STATUS_DIVERGES",
                    format!(
                        "the lease is {} while the worker run is {}",
                        lease.assignment_status.as_str(),
                        run.state.as_str()
                    ),
                ));
            }
        }
    }
    match &process {
        None if run.state != WorkerState::Created && run.state.can_heartbeat() => {
            divergences.push(divergence(
                "PROCESS_RECORD_MISSING",
                "the worker is live but no process was ever recorded for its attempt".to_owned(),
            ));
        }
        Some(process) if run.state.is_terminal() && process.ended_at.is_none() => {
            divergences.push(divergence(
                "PROCESS_OPEN_FOR_TERMINAL_RUN",
                format!(
                    "the worker run ended but process {} was never closed",
                    process.process_id
                ),
            ));
        }
        _ => {}
    }
    if let Some(observed) = optional_number(payload, "observedProcessId") {
        let observed = u32::try_from(observed).unwrap_or(u32::MAX);
        match &process {
            Some(process) if process.process_id != observed => {
                divergences.push(divergence(
                    "PROCESS_ID_MISMATCH",
                    format!(
                        "the observed process {observed} is not the recorded worker process {}",
                        process.process_id
                    ),
                ));
            }
            None => divergences.push(divergence(
                "PROCESS_NOT_OBSERVED",
                format!("process {observed} was observed but the attempt recorded none"),
            )),
            _ => {}
        }
    }
    if let Some(claim) = &claim
        && claim.worker_id != run.worker_run_id
    {
        divergences.push(divergence(
            "CLAIM_HELD_BY_OTHER",
            format!(
                "task '{task_id}' is claimed by '{}', not '{}'",
                claim.worker_id, run.worker_run_id
            ),
        ));
    }

    let consistent = divergences.is_empty();
    let sequence = ledger.record_event(
        project_id,
        WORKER_RECONCILE_EVENT,
        Some(&task_id),
        json!({
            "taskId": task_id,
            "workerRunId": run.worker_run_id,
            "attemptId": run.attempt_id,
            "leaseEpoch": run.lease_epoch,
            "workerAssignment": assignment_projection(&run, lease.as_ref()),
            "consistent": consistent,
            "divergences": divergences,
            "reconciledAt": now,
        }),
    )?;
    Ok(json!({
        "consistent": consistent,
        "divergences": divergences,
        "eventSequence": sequence,
        "worker": {
            "workerRunId": run.worker_run_id,
            "taskId": run.task_id,
            "attemptId": run.attempt_id,
            "leaseEpoch": run.lease_epoch,
            "state": run.state.as_str(),
            "role": run.role,
            "executionProfile": run.execution_profile,
        },
        "lease": lease.map(|lease| json!({
            "leaseId": lease.lease_id,
            "attemptId": lease.attempt_id,
            "leaseEpoch": lease.lease_epoch,
            "assignmentStatus": lease.assignment_status.as_str(),
            "leaseExpiry": lease.lease_expiry,
            "reclaimedByEpoch": lease.reclaimed_by_epoch,
            "heartbeatSequence": lease.heartbeat_sequence,
        })),
        "process": process.map(|process| json!({
            "processId": process.process_id,
            "startedAt": process.started_at,
            "endedAt": process.ended_at,
            "outcome": process.outcome.map(WorkerState::as_str),
            "exitCode": process.exit_code,
        })),
        "claim": claim.map(|claim| json!({
            "workerId": claim.worker_id,
            "leaseEpoch": claim.lease_epoch,
        })),
    }))
}

/// One worker stage with its declared capability and evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerStepRecord {
    /// Step identity, unique within the attempt.
    pub step_id: String,
    /// Owning project.
    pub project_id: String,
    /// The task the step advances.
    pub task_id: String,
    /// The worker run that executed it.
    pub worker_run_id: String,
    /// The attempt the run is on.
    pub attempt_id: u64,
    /// The fencing epoch the step was executed under.
    pub lease_epoch: u64,
    /// The declared capability class.
    pub capability: String,
    /// The stage the worker advanced.
    pub stage: String,
    /// The evidence the step produced or refers to.
    pub evidence_refs: Vec<String>,
    /// The preview revision the step observed, when it observed one.
    pub preview_revision_id: Option<String>,
    /// Recording time, epoch seconds.
    pub recorded_at: u64,
}

/// Serve `worker.step`.
pub fn step(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
) -> Result<Value, CoordinationError> {
    step_at(ledger, project_id, payload, now_epoch_seconds())
}

/// Serve `worker.step` at `now` (epoch seconds).
pub fn step_at(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
    now: u64,
) -> Result<Value, CoordinationError> {
    let task_id = text(payload, "taskId")?.to_owned();
    let worker_run_id = text(payload, "workerRunId")?.to_owned();
    let lease_epoch = number(payload, "leaseEpoch")?;
    let stage = text(payload, "stage")?.to_owned();
    let capability = capability_class(payload)?;
    let (run, lease) = current_attempt(ledger, project_id, &task_id, &worker_run_id, lease_epoch)?;

    let ceiling = capability_ceiling(&run.role).ok_or_else(|| CoordinationError::Conflict {
        code: "UNKNOWN_WORKER_ROLE",
        message: format!(
            "'{}' is not a canonical worker role (technical architecture §6.5)",
            run.role
        ),
    })?;
    if !ceiling.contains(&capability) {
        return Err(CoordinationError::Conflict {
            code: "CAPABILITY_EXCEEDS_CEILING",
            message: format!(
                "role '{}' may declare {}, not {}",
                run.role,
                ceiling
                    .iter()
                    .map(|class| class.as_str())
                    .collect::<Vec<_>>()
                    .join("/"),
                capability.as_str()
            ),
        });
    }
    // The claim is the reservation the step executes under: a step can never
    // advance work the worker does not hold (TA §6.3, §7.1).
    let claim = ledger
        .task_claim(&task_id)?
        .filter(|claim| claim.worker_id == run.worker_run_id)
        .ok_or_else(|| CoordinationError::Conflict {
            code: "CLAIM_NOT_HELD",
            message: format!(
                "worker run '{worker_run_id}' does not hold the claim of task '{task_id}'"
            ),
        })?;
    let evidence_refs = text_list(payload, "evidenceRefs");
    if evidence_refs.is_empty() && capability != Capability::Read {
        return Err(CoordinationError::Invalid {
            code: "MISSING_EVIDENCE",
            message: format!(
                "a {} step must declare the evidence it produced",
                capability.as_str()
            ),
        });
    }
    let step_id = next_step_id(ledger, project_id, &worker_run_id, run.attempt_id)?;
    let record = WorkerStepRecord {
        step_id,
        project_id: project_id.to_owned(),
        task_id: task_id.clone(),
        worker_run_id: worker_run_id.clone(),
        attempt_id: run.attempt_id,
        lease_epoch: claim.lease_epoch.max(run.lease_epoch),
        capability: capability.as_str().to_owned(),
        stage,
        evidence_refs,
        preview_revision_id: optional_text(payload, "previewRevisionId").map(str::to_owned),
        recorded_at: now,
    };
    let sequence = ledger.record_event(
        project_id,
        WORKER_STEP_EVENT,
        Some(&task_id),
        json!({
            "step": record,
            "workerAssignment": assignment_projection(&run, Some(&lease)),
            "recordedAt": now,
        }),
    )?;
    Ok(json!({
        "step": record,
        "eventSequence": sequence,
        "workerState": run.state.as_str(),
    }))
}

/// The step number of this attempt.
fn next_step_id(
    ledger: &Ledger,
    project_id: &str,
    worker_run_id: &str,
    attempt_id: u64,
) -> Result<String, CoordinationError> {
    let recorded = ledger
        .events_after(project_id, 0)?
        .into_iter()
        .filter(|event| event.event_type == WORKER_STEP_EVENT)
        .filter(|event| event.payload["step"]["workerRunId"] == worker_run_id)
        .count();
    Ok(format!(
        "step-{worker_run_id}-{attempt_id}-{}",
        recorded.saturating_add(1)
    ))
}

/// The live attempt a worker command names, with its current lease.
///
/// A run whose lease epoch is not the presented one has been fenced by a later
/// attempt, so the command belongs to a superseded worker and is refused rather
/// than re-anchored (TA §27.3–§27.4; technical architecture §5.2).
fn current_attempt(
    ledger: &Ledger,
    project_id: &str,
    task_id: &str,
    worker_run_id: &str,
    lease_epoch: u64,
) -> Result<(WorkerRunRecord, nirman_control_plane::WorkerLease), CoordinationError> {
    let run = ledger
        .worker_run(worker_run_id)?
        .ok_or_else(|| CoordinationError::Invalid {
            code: "UNKNOWN_WORKER_RUN",
            message: format!("no worker run '{worker_run_id}' exists"),
        })?;
    if run.project_id != project_id || run.task_id != task_id {
        return Err(CoordinationError::Conflict {
            code: "WORKER_PROJECT_MISMATCH",
            message: format!(
                "worker run '{worker_run_id}' is attempt {} of task '{}' in project '{}'",
                run.attempt_id, run.task_id, run.project_id
            ),
        });
    }
    if run.lease_epoch != lease_epoch {
        return Err(CoordinationError::Conflict {
            code: "STALE_LEASE_EPOCH",
            message: format!(
                "the attempt is fenced at epoch {}, not {lease_epoch}",
                run.lease_epoch
            ),
        });
    }
    let lease = ledger
        .worker_lease(&run.lease_id)?
        .ok_or_else(|| CoordinationError::Conflict {
            code: "LEASE_MISSING",
            message: format!("attempt {} records no lease", run.attempt_id),
        })?;
    if !lease.assignment_status.is_live() || run.state.is_terminal() {
        return Err(CoordinationError::Conflict {
            code: "WORKER_NOT_LIVE",
            message: format!(
                "the attempt is {} and its lease is {}",
                run.state.as_str(),
                lease.assignment_status.as_str()
            ),
        });
    }
    if lease.reclaimed_by_epoch.is_some() {
        return Err(CoordinationError::Conflict {
            code: "STALE_LEASE_EPOCH",
            message: "the lease was reclaimed by a later attempt".to_owned(),
        });
    }
    Ok((run, lease))
}

/// The capability class one worker step declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Capability {
    /// Inspection only.
    Read,
    /// Planning or design artifacts.
    Plan,
    /// Workspace mutation the role is assigned.
    Mutate,
    /// Declared test paths and approved commands.
    Test,
    /// Device adapter operations.
    Device,
}

impl Capability {
    /// The token a payload declares.
    fn as_str(self) -> &'static str {
        match self {
            Self::Read => "READ",
            Self::Plan => "PLAN",
            Self::Mutate => "MUTATE",
            Self::Test => "TEST",
            Self::Device => "DEVICE",
        }
    }

    /// Parse a declared capability token.
    fn parse(token: &str) -> Option<Self> {
        match token.to_ascii_uppercase().as_str() {
            "READ" => Some(Self::Read),
            "PLAN" => Some(Self::Plan),
            "MUTATE" => Some(Self::Mutate),
            "TEST" => Some(Self::Test),
            "DEVICE" => Some(Self::Device),
            _ => None,
        }
    }
}

/// The capability class a `worker.step` payload declares.
fn capability_class(payload: &Value) -> Result<Capability, CoordinationError> {
    let token = text(payload, "capability")?;
    Capability::parse(token).ok_or_else(|| CoordinationError::Invalid {
        code: "CAPABILITY_NOT_CANONICAL",
        message: format!("'{token}' is not READ, PLAN, MUTATE, TEST, or DEVICE"),
    })
}

/// The capabilities a canonical worker role may declare (TA §6.5).
///
/// The ceiling is the "Default mutation authority" column of the canonical role
/// table read literally: a read-only or no-direct-mutation role declares only
/// `READ`, a planning or proposal role adds `PLAN`, an assigned-workspace role
/// adds `MUTATE`, the test role adds `TEST`, and the emulator driver adds
/// `DEVICE`. Every role may inspect.
fn capability_ceiling(role: &str) -> Option<&'static [Capability]> {
    const READ_ONLY: &[Capability] = &[Capability::Read];
    const PLANNING: &[Capability] = &[Capability::Read, Capability::Plan];
    const WRITING: &[Capability] = &[Capability::Read, Capability::Mutate];
    const TESTING: &[Capability] = &[Capability::Read, Capability::Test];
    const DEVICE: &[Capability] = &[Capability::Read, Capability::Device];
    match role {
        // "No direct file mutation" and the read-only rows.
        "Primary Orchestrator"
        | "Repository Scout"
        | "Security Worker"
        | "Visual QA Worker"
        | "Performance Worker"
        | "Reconciliation Worker"
        | "Diagnostic Worker"
        | "Critic Worker" => Some(READ_ONLY),
        // "Planning artifacts only", "Design artifacts only", "Proposal only".
        "Requirements Planner" | "Architecture Worker" | "Content Worker" => Some(PLANNING),
        // Assigned workspace, repair, documentation, build, and double rows.
        "UI Worker"
        | "Android Data and Integration Worker"
        | "Debugging Worker"
        | "Documentation Worker"
        | "Release Worker"
        | "Integration Double Worker"
        | "Android Platform Worker"
        | "Backend & Service Engineering Worker" => Some(WRITING),
        // "Test paths and approved commands".
        "Test and QA Worker" => Some(TESTING),
        // "Device adapter operations only".
        "Emulator Driver Worker" => Some(DEVICE),
        _ => None,
    }
}

/// One reconciliation divergence.
fn divergence(code: &str, message: String) -> ReconciliationDivergence {
    ReconciliationDivergence {
        code: code.to_owned(),
        message,
    }
}

/// The worker's declared confidence, from 0 to 1.
fn confidence(payload: &Value) -> Result<f64, CoordinationError> {
    let value = payload
        .get("confidence")
        .and_then(Value::as_f64)
        .ok_or_else(|| CoordinationError::Invalid {
            code: "MISSING_FIELD",
            message: "the payload requires a numeric \"confidence\" from 0 to 1".to_owned(),
        })?;
    if !(0.0..=1.0).contains(&value) {
        return Err(CoordinationError::Invalid {
            code: "CONFIDENCE_OUT_OF_RANGE",
            message: format!("confidence {value} is outside 0..=1"),
        });
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_control_plane::{TaskScheduler, WorkerLaunchIntentRecord};

    const PROJECT: &str = "project-a";
    const TASK: &str = "task-1";
    const RUN: &str = "run-1";

    /// A queued task claimed by `run-1` with a committed launch intent.
    fn attempt(ledger: &Ledger, role: &str) -> nirman_control_plane::WorkerLease {
        ledger.create_task(PROJECT, TASK, "goal").expect("task");
        TaskScheduler::new(ledger)
            .claim(TASK, RUN)
            .expect("claim")
            .expect("claimed");
        ledger
            .persist_worker_launch_intent(&WorkerLaunchIntentRecord {
                worker_run_id: RUN.to_owned(),
                task_id: TASK.to_owned(),
                node_id: "node-1".to_owned(),
                workspace: "C:/workspace".to_owned(),
                role: role.to_owned(),
                execution_profile: "AUTONOMOUS_BUILD".to_owned(),
                model_profile_id: "profile-1".to_owned(),
                pipe_name: r"\\.\pipe\nirman-worker-run-1".to_owned(),
                executable_path: r"C:\Nirman\NirmanWorker.exe".to_owned(),
                executable_version: "1.0.0".to_owned(),
                lease_duration_seconds: 600,
                resource_snapshot: None,
            })
            .expect("launch intent")
    }

    fn fixture(role: &str) -> (Ledger, nirman_control_plane::WorkerLease) {
        let ledger = Ledger::open_in_memory().expect("ledger");
        let lease = attempt(&ledger, role);
        (ledger, lease)
    }

    fn task_revision(ledger: &Ledger) -> u64 {
        ledger.task(TASK).expect("task").expect("present").revision
    }

    fn handoff_payload(ledger: &Ledger, lease: &nirman_control_plane::WorkerLease) -> Value {
        json!({
            "handoffId": "handoff-1",
            "taskId": TASK,
            "workerRunId": RUN,
            "leaseEpoch": lease.lease_epoch,
            "taskRevision": task_revision(ledger),
            "evidenceWatermark": 1,
            "summary": "added the notes list screen",
            "filesInspected": ["app/src/main/kotlin/MainActivity.kt"],
            "filesChanged": ["app/src/main/kotlin/NotesList.kt"],
            "commandsRun": ["./gradlew assembleDebug"],
            "testsCompleted": ["NotesListTest"],
            "evidenceRefs": ["evidence-1"],
            "unresolvedIssues": [],
            "assumptions": ["the notes store is local"],
            "confidence": 0.8,
            "recommendedNextAction": "run the emulator scenario suite",
        })
    }

    #[test]
    fn a_handoff_is_accepted_once_and_replayed_not_reused() {
        let (ledger, lease) = fixture("UI Worker");
        let payload = handoff_payload(&ledger, &lease);
        let submitted = submit_handoff_at(&ledger, PROJECT, &payload, 1_100).expect("submitted");
        assert_eq!(submitted["state"], "SUBMITTED");
        assert_eq!(submitted["replayed"], false);
        assert_eq!(submitted["handoff"]["leaseId"], lease.lease_id);
        assert_eq!(
            submitted["handoff"]["summary"],
            "added the notes list screen"
        );

        let replayed = submit_handoff_at(&ledger, PROJECT, &payload, 1_101).expect("replayed");
        assert_eq!(replayed["replayed"], true);

        let mut different = payload;
        different["summary"] = json!("something else entirely");
        let error = submit_handoff_at(&ledger, PROJECT, &different, 1_102).expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Conflict {
                code: "HANDOFF_ID_REUSED",
                ..
            }
        ));
    }

    #[test]
    fn a_stale_handoff_is_refused() {
        let (ledger, lease) = fixture("UI Worker");

        let mut fenced = handoff_payload(&ledger, &lease);
        fenced["leaseEpoch"] = json!(lease.lease_epoch + 7);
        let error = submit_handoff_at(&ledger, PROJECT, &fenced, 1_100).expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Conflict {
                code: "STALE_LEASE_EPOCH",
                ..
            }
        ));

        let mut stale_revision = handoff_payload(&ledger, &lease);
        stale_revision["taskRevision"] = json!(task_revision(&ledger) + 1);
        let error =
            submit_handoff_at(&ledger, PROJECT, &stale_revision, 1_100).expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Conflict {
                code: "STALE_TASK_REVISION",
                ..
            }
        ));

        let mut ahead = handoff_payload(&ledger, &lease);
        ahead["evidenceWatermark"] =
            json!(ledger.projection_revision(PROJECT).expect("revision") + 5);
        let error = submit_handoff_at(&ledger, PROJECT, &ahead, 1_100).expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Conflict {
                code: "EVIDENCE_WATERMARK_AHEAD",
                ..
            }
        ));

        // Nothing was committed by any refused handoff.
        assert!(
            handoff(&ledger, PROJECT, "handoff-1")
                .expect("handoff")
                .is_none()
        );

        // A run from another project cannot submit against this task.
        let mut foreign = handoff_payload(&ledger, &lease);
        foreign["workerRunId"] = json!("run-unknown");
        let error = submit_handoff_at(&ledger, PROJECT, &foreign, 1_100).expect_err("refused");
        assert_eq!(error.code(), "UNKNOWN_WORKER_RUN");
    }

    #[test]
    fn an_acknowledgement_is_final() {
        let (ledger, lease) = fixture("UI Worker");
        submit_handoff_at(&ledger, PROJECT, &handoff_payload(&ledger, &lease), 1_100)
            .expect("submitted");

        let accepted = acknowledge_handoff_at(
            &ledger,
            PROJECT,
            &json!({
                "handoffId": "handoff-1",
                "decision": "ACCEPTED",
                "notes": "integrated",
            }),
            1_110,
        )
        .expect("acknowledged");
        assert_eq!(accepted["state"], "ACKNOWLEDGED");
        assert_eq!(
            accepted["handoff"]["acknowledgement"]["decision"],
            "ACCEPTED"
        );
        assert_eq!(
            accepted["handoff"]["acknowledgement"]["notes"],
            "integrated"
        );

        let replayed = acknowledge_handoff_at(
            &ledger,
            PROJECT,
            &json!({ "handoffId": "handoff-1", "decision": "ACCEPTED" }),
            1_111,
        )
        .expect("replayed");
        assert_eq!(replayed["replayed"], true);

        let error = acknowledge_handoff_at(
            &ledger,
            PROJECT,
            &json!({ "handoffId": "handoff-1", "decision": "REJECTED" }),
            1_112,
        )
        .expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Conflict {
                code: "HANDOFF_ALREADY_ACKNOWLEDGED",
                ..
            }
        ));

        let error = acknowledge_handoff_at(
            &ledger,
            PROJECT,
            &json!({ "handoffId": "handoff-missing", "decision": "ACCEPTED" }),
            1_113,
        )
        .expect_err("refused");
        assert_eq!(error.code(), "UNKNOWN_HANDOFF");

        let error = acknowledge_handoff_at(
            &ledger,
            PROJECT,
            &json!({ "handoffId": "handoff-1", "decision": "PERHAPS" }),
            1_114,
        )
        .expect_err("refused");
        assert_eq!(error.code(), "DECISION_NOT_CANONICAL");

        // A resubmitted handoff reports that it was already acknowledged.
        let resubmitted =
            submit_handoff_at(&ledger, PROJECT, &handoff_payload(&ledger, &lease), 1_115)
                .expect("replayed");
        assert_eq!(resubmitted["state"], "ACKNOWLEDGED");
    }

    #[test]
    fn reconcile_compares_durable_state_with_the_observed_process_and_records_it() {
        let (ledger, lease) = fixture("UI Worker");
        let consistent = reconcile_at(
            &ledger,
            PROJECT,
            &json!({ "taskId": TASK }),
            lease.lease_start + 1,
        )
        .expect("reconciled");
        assert_eq!(consistent["consistent"], true);
        assert_eq!(consistent["divergences"], json!([]));
        assert_eq!(consistent["worker"]["workerRunId"], RUN);
        assert_eq!(consistent["worker"]["state"], "CREATED");

        // The reconciliation is a durable record, not a transient answer.
        let events = ledger.events_after(PROJECT, 0).expect("events");
        assert!(
            events
                .iter()
                .any(|event| event.event_type == WORKER_RECONCILE_EVENT)
        );

        // A process the supervisor never recorded is a divergence.
        ledger
            .record_worker_process_started(RUN, 4_242, lease.lease_start + 2)
            .expect("process started");
        let mismatch = reconcile_at(
            &ledger,
            PROJECT,
            &json!({ "taskId": TASK, "observedProcessId": 9_999 }),
            lease.lease_start + 3,
        )
        .expect("reconciled");
        assert_eq!(mismatch["consistent"], false);
        assert_eq!(mismatch["process"]["processId"], 4_242);
        assert!(
            mismatch["divergences"]
                .as_array()
                .expect("divergences")
                .iter()
                .any(|divergence| divergence["code"] == "PROCESS_ID_MISMATCH")
        );

        // An expired lease that is still recorded live is reclaimable.
        let expired = reconcile_at(
            &ledger,
            PROJECT,
            &json!({ "taskId": TASK }),
            lease.lease_expiry + 1,
        )
        .expect("reconciled");
        assert!(
            expired["divergences"]
                .as_array()
                .expect("divergences")
                .iter()
                .any(|divergence| divergence["code"] == "LEASE_EXPIRED")
        );

        // A task with no attempt at all has nothing to reconcile.
        ledger.create_task(PROJECT, "task-2", "goal").expect("task");
        let error = reconcile_at(
            &ledger,
            PROJECT,
            &json!({ "taskId": "task-2" }),
            lease.lease_start,
        )
        .expect_err("refused");
        assert_eq!(error.code(), "NO_WORKER_RUN");
    }

    #[test]
    fn a_step_is_bounded_by_the_claim_and_the_role_ceiling() {
        let (ledger, lease) = fixture("UI Worker");
        let step_payload = |capability: &str| {
            json!({
                "taskId": TASK,
                "workerRunId": RUN,
                "leaseEpoch": lease.lease_epoch,
                "stage": "IMPLEMENT",
                "capability": capability,
                "evidenceRefs": ["evidence-1"],
            })
        };

        let recorded = step_at(&ledger, PROJECT, &step_payload("MUTATE"), 1_100).expect("step");
        assert_eq!(recorded["step"]["capability"], "MUTATE");
        assert_eq!(recorded["step"]["stepId"], "step-run-1-1-1");
        assert_eq!(recorded["step"]["leaseEpoch"], lease.lease_epoch);

        let second = step_at(&ledger, PROJECT, &step_payload("READ"), 1_101).expect("step");
        assert_eq!(second["step"]["stepId"], "step-run-1-1-2");

        let error =
            step_at(&ledger, PROJECT, &step_payload("WIZARDRY"), 1_102).expect_err("refused");
        assert_eq!(error.code(), "CAPABILITY_NOT_CANONICAL");

        let mut stale = step_payload("READ");
        stale["leaseEpoch"] = json!(lease.lease_epoch + 3);
        let error = step_at(&ledger, PROJECT, &stale, 1_103).expect_err("refused");
        assert_eq!(error.code(), "STALE_LEASE_EPOCH");

        // A mutating step must declare the evidence it produced.
        let mut unevidenced = step_payload("MUTATE");
        unevidenced["evidenceRefs"] = json!([]);
        let error = step_at(&ledger, PROJECT, &unevidenced, 1_104).expect_err("refused");
        assert_eq!(error.code(), "MISSING_EVIDENCE");

        // A released claim is no longer a step's authority.
        TaskScheduler::new(&ledger)
            .release(TASK, RUN)
            .expect("released");
        let error = step_at(&ledger, PROJECT, &step_payload("READ"), 1_105).expect_err("refused");
        assert_eq!(error.code(), "CLAIM_NOT_HELD");
    }

    #[test]
    fn a_read_only_role_cannot_declare_a_mutating_step() {
        let (ledger, lease) = fixture("Repository Scout");
        let payload = json!({
            "taskId": TASK,
            "workerRunId": RUN,
            "leaseEpoch": lease.lease_epoch,
            "stage": "INSPECT",
            "capability": "MUTATE",
            "evidenceRefs": ["evidence-1"],
        });
        let error = step_at(&ledger, PROJECT, &payload, 1_100).expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Conflict {
                code: "CAPABILITY_EXCEEDS_CEILING",
                ..
            }
        ));

        let read = json!({
            "taskId": TASK,
            "workerRunId": RUN,
            "leaseEpoch": lease.lease_epoch,
            "stage": "INSPECT",
            "capability": "READ",
            "evidenceRefs": [],
        });
        let recorded = step_at(&ledger, PROJECT, &read, 1_101).expect("step");
        assert_eq!(recorded["step"]["capability"], "READ");
    }

    #[test]
    fn the_coordination_records_survive_a_reopened_ledger() {
        let path = std::env::temp_dir().join(format!(
            "nirman-worker-coordination-{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        {
            let ledger = Ledger::open(&path).expect("ledger");
            let lease = attempt(&ledger, "UI Worker");
            submit_handoff_at(&ledger, PROJECT, &handoff_payload(&ledger, &lease), 1_100)
                .expect("submitted");
            acknowledge_handoff_at(
                &ledger,
                PROJECT,
                &json!({ "handoffId": "handoff-1", "decision": "ACCEPTED" }),
                1_110,
            )
            .expect("acknowledged");
            step_at(
                &ledger,
                PROJECT,
                &json!({
                    "taskId": TASK,
                    "workerRunId": RUN,
                    "leaseEpoch": lease.lease_epoch,
                    "stage": "IMPLEMENT",
                    "capability": "MUTATE",
                    "evidenceRefs": ["evidence-1"],
                }),
                1_120,
            )
            .expect("step");
        }

        let ledger = Ledger::open(&path).expect("reopen");
        let record = handoff(&ledger, PROJECT, "handoff-1")
            .expect("handoff")
            .expect("present");
        assert_eq!(
            record.acknowledgement.expect("acknowledgement").decision,
            "ACCEPTED"
        );
        let steps = ledger
            .events_after(PROJECT, 0)
            .expect("events")
            .into_iter()
            .filter(|event| event.event_type == WORKER_STEP_EVENT)
            .count();
        assert_eq!(steps, 1);
        let _ = std::fs::remove_file(&path);
    }

    /// The payload of the newest event of one type.
    fn last_event(ledger: &Ledger, event_type: &str) -> Value {
        ledger
            .events_after(PROJECT, 0)
            .expect("events")
            .into_iter()
            .rfind(|event| event.event_type == event_type)
            .map(|event| event.payload)
            .expect("a committed event")
    }

    #[test]
    fn every_worker_event_reports_the_durable_assignment_it_moved() {
        let (ledger, lease) = fixture("UI Worker");
        submit_handoff_at(&ledger, PROJECT, &handoff_payload(&ledger, &lease), 1_100)
            .expect("submitted");
        acknowledge_handoff_at(
            &ledger,
            PROJECT,
            &json!({ "handoffId": "handoff-1", "decision": "ACCEPTED" }),
            1_110,
        )
        .expect("acknowledged");
        step_at(
            &ledger,
            PROJECT,
            &json!({
                "taskId": TASK,
                "workerRunId": RUN,
                "leaseEpoch": lease.lease_epoch,
                "stage": "IMPLEMENT",
                "capability": "MUTATE",
                "evidenceRefs": ["evidence-1"],
            }),
            1_120,
        )
        .expect("step");
        reconcile_at(
            &ledger,
            PROJECT,
            &json!({ "taskId": TASK, "workerRunId": RUN }),
            1_130,
        )
        .expect("reconcile");

        for event_type in [
            HANDOFF_SUBMIT_EVENT,
            HANDOFF_ACKNOWLEDGE_EVENT,
            WORKER_STEP_EVENT,
            WORKER_RECONCILE_EVENT,
        ] {
            let assignment = &last_event(&ledger, event_type)["workerAssignment"];
            assert_eq!(assignment["assignmentId"], lease.lease_id, "{event_type}");
            assert_eq!(assignment["workspaceLease"], lease.lease_id, "{event_type}");
            assert_eq!(assignment["workerId"], RUN, "{event_type}");
            assert_eq!(assignment["taskId"], TASK, "{event_type}");
            assert_eq!(assignment["role"], "UI Worker", "{event_type}");
            assert_eq!(assignment["modelProfile"], "profile-1", "{event_type}");
            assert_eq!(assignment["attemptId"], 1, "{event_type}");
            assert_eq!(
                assignment["fencingEpoch"], lease.lease_epoch,
                "{event_type}"
            );
            assert_eq!(assignment["status"], "assigned", "{event_type}");
            assert_eq!(assignment["assignmentValidity"], "CURRENT", "{event_type}");
        }

        // The projection is durable: a reopened ledger replays the same values.
        let submit = last_event(&ledger, HANDOFF_SUBMIT_EVENT);
        let reopen_path = std::env::temp_dir().join(format!(
            "nirman-worker-assignment-{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&reopen_path);
        {
            let copy = Ledger::open(&reopen_path).expect("ledger");
            let lease = attempt(&copy, "UI Worker");
            submit_handoff_at(&copy, PROJECT, &handoff_payload(&copy, &lease), 1_100)
                .expect("submitted");
        }
        let copy = Ledger::open(&reopen_path).expect("reopen");
        assert_eq!(
            last_event(&copy, HANDOFF_SUBMIT_EVENT)["workerAssignment"],
            submit["workerAssignment"]
        );
        let _ = std::fs::remove_file(&reopen_path);
    }
}
