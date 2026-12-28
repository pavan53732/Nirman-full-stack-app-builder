//! The single-worker agent cycle behind `agent.loop.run`
//! (TA §3.5, §57.11; milestone M5 work item 10).
//!
//! One command hosts one worker attempt: it spawns `NirmanWorker.exe` through
//! [`WorkerHostTransport`], admits the `HELLO`/`WELCOME` handshake, delivers
//! one `CYCLE_INPUT`, and then serves worker messages until the worker ends,
//! the user cancels, or the worker goes stale — process-liveness conditions
//! only, never a consumption budget (ADR-218).
//! `MODEL_CALL` is fulfilled through the provider runtime the supervisor
//! already owns, `PROPOSAL` is authorized by the policy engine and executed by
//! the [`ToolBroker`], and a `CAPABILITY_QUERY` is answered from the tool
//! capabilities this build actually serves. The worker is always terminated
//! and every step is recorded as a durable event.
//!
//! The loop holds no authority of its own: it proposes nothing and promotes
//! nothing. A proposal becomes a workspace mutation only through the
//! broker's policy check, and a model response is never treated as an
//! authorized action.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nirman_control_plane::{Ledger, LedgerError};
use nirman_domain::provider::ProviderFailure;
use nirman_ipc::{UICommandEnvelope, WorkerRole};
use nirman_kernel::{
    RequeueReason, WorkerExecutableIdentity, WorkerLaunchIntent, WorkerRequeue, WorkerRuntime,
    WorkerRuntimeError, WorkerSpawn, WorkerTransport,
};
use nirman_policy::{PolicyEngine, PolicyOutcome, PolicyRequest, SandboxProfile};
use nirman_provider::credential::OsCredentialStore;
use nirman_provider::{ExecutionOutcome, ModelRequest, ProviderError, ProviderRuntime};
use nirman_supervisor::worker_host::{WorkerHostTransport, worker_executable_path};
use nirman_worker_ipc::{
    SupervisorMessage, SupervisorToWorkerKind, WorkerLimits, WorkerMessage, WorkerToSupervisorKind,
};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::tools::{ToolBroker, ToolError, default_snapshot_root};

/// The time allowed for the worker to present `HELLO`.
///
/// This is a process-liveness bound, not an execution budget: a worker that
/// never handshakes is a dead process, and ADR-218 forbids stopping valid work
/// for consumption rather than liveness.
pub const HANDSHAKE_DEADLINE: Duration = Duration::from_secs(15);

/// How long the loop sleeps between empty receives.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The most provider attempts one model call makes before it escalates.
///
/// This is an attempt bound, not a token, time, or monetary budget: a valid
/// task is never stopped for consuming resources (ADR-218), only a call that
/// keeps failing is escalated after a fixed number of materially different
/// attempts.
pub const MAX_PROVIDER_ATTEMPTS: u32 = 3;

/// The first retry delay after a retryable provider failure.
const PROVIDER_BACKOFF_BASE_MS: u64 = 250;

/// The longest delay a provider retry may wait, however large `retry-after`
/// or the exponential backoff asks for.
const PROVIDER_BACKOFF_MAX_MS: u64 = 10_000;

/// The capabilities the tool broker can actually serve this build.
const SUPPORTED_CAPABILITIES: [&str; 9] = [
    "read_file",
    "inspect_directory",
    "list_directory",
    "search",
    "write_file",
    "edit_file",
    "patch_file",
    "checkpoint",
    "run_command",
];

/// A typed agent-loop failure.
#[derive(Debug)]
pub enum AgentLoopError {
    /// The command payload is malformed or names something absent.
    Invalid {
        /// The stable code for logs and typed errors.
        code: &'static str,
        /// A safe message that names no secret.
        message: String,
    },
    /// The worker runtime or its transport failed.
    Worker {
        /// The operation that failed.
        operation: &'static str,
        /// The runtime's reason.
        message: String,
    },
    /// The ledger rejected an operation.
    Ledger(LedgerError),
    /// A brokered tool failed or was denied.
    Tool(ToolError),
}

impl std::fmt::Display for AgentLoopError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid { code, message } => write!(formatter, "{code}: {message}"),
            Self::Worker { operation, message } => {
                write!(formatter, "worker {operation} failed: {message}")
            }
            Self::Ledger(error) => write!(formatter, "{error}"),
            Self::Tool(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for AgentLoopError {}

impl From<LedgerError> for AgentLoopError {
    fn from(value: LedgerError) -> Self {
        Self::Ledger(value)
    }
}

impl From<ToolError> for AgentLoopError {
    fn from(value: ToolError) -> Self {
        Self::Tool(value)
    }
}

impl From<WorkerRuntimeError> for AgentLoopError {
    fn from(value: WorkerRuntimeError) -> Self {
        Self::Worker {
            operation: "runtime",
            message: value.to_string(),
        }
    }
}

fn invalid(code: &'static str, message: impl Into<String>) -> AgentLoopError {
    AgentLoopError::Invalid {
        code,
        message: message.into(),
    }
}

fn payload_error(error: nirman_worker_ipc::WorkerIpcError) -> AgentLoopError {
    invalid("MESSAGE_ENCODING_FAILED", error.to_string())
}

/// Epoch milliseconds.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default()
}

/// Run one bounded worker cycle for `agent.loop.run`.
pub async fn execute(
    ledger: &Ledger,
    provider: &ProviderRuntime<OsCredentialStore>,
    envelope: &UICommandEnvelope,
    cancel: &CancellationToken,
) -> Result<Value, AgentLoopError> {
    let payload = &envelope.payload;
    let task_id = required_str(payload, "taskId")?;
    let goal = required_str(payload, "goal")?;
    let workspace = PathBuf::from(required_str(payload, "workspaceRoot")?);
    if !workspace.is_dir() {
        return Err(invalid(
            "WORKSPACE_NOT_FOUND",
            "the workspace root is not an existing directory",
        ));
    }
    let provider_profile_id = payload
        .get("providerProfileId")
        .and_then(Value::as_str)
        .map(str::to_owned);

    let task = ledger
        .task(task_id)?
        .ok_or_else(|| invalid("TASK_NOT_FOUND", "the named task does not exist"))?;
    if task.project_id != envelope.project_scope {
        return Err(invalid(
            "PROJECT_SCOPE_MISMATCH",
            "the task does not belong to the command's project scope",
        ));
    }

    let executable = worker_executable_path()
        .map_err(|error| invalid("WORKER_EXECUTABLE_UNAVAILABLE", error.to_string()))?;
    if !executable.is_file() {
        return Err(invalid(
            "WORKER_EXECUTABLE_UNAVAILABLE",
            format!(
                "NirmanWorker.exe is not present beside the supervisor at {}",
                executable.display()
            ),
        ));
    }

    let role = launch_role(payload)?;
    let unique = format!("{}-{}", std::process::id(), now_ms());
    let intent = WorkerLaunchIntent {
        worker_run_id: format!("worker-{task_id}-{unique}"),
        lease_id: format!("lease-{task_id}-{unique}"),
        attempt_id: "attempt-1".to_owned(),
        role: role.as_str().to_owned(),
        execution_profile: SandboxProfile::AUTONOMOUS_DEFAULT.as_str().to_owned(),
        model_profile_id: provider_profile_id
            .clone()
            .unwrap_or_else(|| "none".to_owned()),
        limits: WorkerLimits::default(),
        pipe_name: format!("nirman-worker-{unique}"),
        executable: WorkerExecutableIdentity::new(
            executable.to_string_lossy(),
            env!("CARGO_PKG_VERSION"),
        ),
    };
    let cycle_id = format!("cycle-{unique}-1");
    let input_revision = format!("task-revision-{}", task.revision);
    let project = envelope.project_scope.clone();

    let broker = ToolBroker::new(ledger, &workspace, default_snapshot_root())?;
    let cycle = Cycle {
        ledger,
        provider,
        broker,
        project: &project,
        task_id,
        goal,
        worker_run_id: &intent.worker_run_id,
        cycle_id: &cycle_id,
        input_revision: &input_revision,
        provider_profile_id: provider_profile_id.as_deref(),
        cancel: cancel.clone(),
    };

    // The worker pipe carries the two-ACE DACL of TA §57.11: the user plus the
    // per-lease AppContainer SID derived from the lease this attempt holds.
    let container_sid =
        nirman_supervisor::win32_pipe::derive_worker_container_sid(&intent.lease_id);
    let mut runtime = WorkerRuntime::new(
        WorkerHostTransport::new().with_worker_container_sid(Some(container_sid)),
    );
    launch_worker(ledger, &project, task_id, &mut runtime, &intent, now_ms())?;

    // Handshake and cycle share one error path, so a worker that never
    // handshakes is still terminated and recorded.
    let outcome = async {
        let hello = await_hello(&mut runtime).await?;
        let handshake = runtime.handshake(&hello, now_ms())?;
        cycle.record(
            "worker.handshake",
            json!({
                "workerRunId": handshake.worker_run_id,
                "leaseId": handshake.lease_id,
                "attemptId": handshake.attempt_id,
                "handshakeVersion": handshake.handshake_version,
                "admittedAtMs": handshake.admitted_at_ms,
            }),
        )?;
        cycle.run(&mut runtime).await
    }
    .await;
    let (stop_reason, steps, requeue) = match outcome {
        Ok(outcome) => (outcome.stop_reason, outcome.steps, outcome.requeue),
        Err(error) => {
            let reason = format!("AGENT_LOOP_ERROR:{}", error_code(&error));
            let exit_code = end_worker(&mut runtime, &reason, now_ms());
            // The original error is the one that is reported; a ledger failure
            // while recording the termination must not mask it.
            let _ = cycle.record(
                "worker.terminated",
                json!({
                    "workerRunId": intent.worker_run_id,
                    "leaseId": intent.lease_id,
                    "attemptId": intent.attempt_id,
                    "classification": "FAILED",
                    "stopReason": reason,
                    "exitCode": exit_code,
                    "error": error.to_string(),
                }),
            );
            drop(runtime);
            return Err(error);
        }
    };
    let exit_code = end_worker(&mut runtime, &stop_reason, now_ms());
    cycle.record(
        "worker.terminated",
        json!({
            "workerRunId": intent.worker_run_id,
            "leaseId": intent.lease_id,
            "attemptId": intent.attempt_id,
            "classification": "TERMINAL",
            "stopReason": stop_reason,
            "exitCode": exit_code,
            "stepCount": steps.len(),
        }),
    )?;
    let requeue_json = requeue
        .as_ref()
        .map(|requeue| requeue_payload(requeue, exit_code.or(requeue.exit_code)));
    if let Some(payload) = &requeue_json {
        cycle.record("worker.requeued", payload.clone())?;
    }
    drop(runtime);

    Ok(json!({
        "taskId": task_id,
        "workerRunId": intent.worker_run_id,
        "leaseId": intent.lease_id,
        "attemptId": intent.attempt_id,
        "cycleId": cycle_id,
        "stepCount": steps.len(),
        "steps": steps,
        "stopReason": stop_reason,
        "exitCode": exit_code,
        "requeue": requeue_json,
    }))
}

/// The canonical role this cycle launches the worker as.
///
/// An absent role is the primary orchestrator; a named role must be one of the
/// twenty-one canonical roles, and it is the role the launch intent carries, so
/// a caller's request is not silently discarded.
fn launch_role(payload: &Value) -> Result<WorkerRole, AgentLoopError> {
    crate::requested_worker_role(payload)
        .map(|role| role.unwrap_or(WorkerRole::PrimaryOrchestrator))
        .map_err(|message| invalid("INVALID_ROLE", message))
}

/// The stable code of an agent-loop error, for a stop reason.
fn error_code(error: &AgentLoopError) -> &'static str {
    match error {
        AgentLoopError::Invalid { code, .. } => code,
        AgentLoopError::Worker { .. } => "WORKER_FAILURE",
        AgentLoopError::Ledger(_) => "LEDGER_FAILURE",
        AgentLoopError::Tool(ToolError::Denied { code, .. })
        | AgentLoopError::Tool(ToolError::Invalid { code, .. }) => code,
        AgentLoopError::Tool(ToolError::Ledger(_)) => "LEDGER_FAILURE",
        AgentLoopError::Tool(ToolError::Io(_)) => "TOOL_IO_FAILURE",
    }
}

/// Record one durable task event.
fn record_task_event(
    ledger: &Ledger,
    project: &str,
    task_id: &str,
    event_type: &str,
    payload: Value,
) -> Result<(), AgentLoopError> {
    ledger.record_event(project, event_type, Some(task_id), payload)?;
    Ok(())
}

/// The stable code of a worker-runtime failure.
fn worker_error_code(error: &WorkerRuntimeError) -> &'static str {
    match error {
        WorkerRuntimeError::Transport { .. } => "WORKER_TRANSPORT_FAILURE",
        WorkerRuntimeError::InvalidLaunchIntent { .. }
        | WorkerRuntimeError::InvalidLaunchToken { .. }
        | WorkerRuntimeError::LaunchNonceUnavailable { .. } => "WORKER_LAUNCH_INTENT_INVALID",
        WorkerRuntimeError::HandshakeFieldMismatch { .. }
        | WorkerRuntimeError::HandshakeAlreadyConsumed { .. } => "WORKER_HANDSHAKE_REJECTED",
        WorkerRuntimeError::DuplicateSpawn { .. } => "WORKER_DUPLICATE_SPAWN",
        WorkerRuntimeError::NoConnection | WorkerRuntimeError::AlreadyEnded => {
            "WORKER_NO_CONNECTION"
        }
        _ => "WORKER_RUNTIME_FAILURE",
    }
}

/// The durable identity record of a launch intent.
///
/// It carries only identities and the declared profile: never the launch
/// token, a provider credential, or a workspace handle (TA §3.5, ADR-222).
fn launch_intent_payload(intent: &WorkerLaunchIntent) -> Value {
    json!({
        "workerRunId": intent.worker_run_id,
        "leaseId": intent.lease_id,
        "attemptId": intent.attempt_id,
        "role": intent.role,
        "executionProfile": intent.execution_profile,
        "modelProfileId": intent.model_profile_id,
        "pipeName": intent.pipe_name,
        "executable": intent.executable.executable_path,
        "executableVersion": intent.executable.version,
    })
}

/// The durable record of a requeued lease attempt.
fn requeue_payload(requeue: &WorkerRequeue, exit_code: Option<i32>) -> Value {
    json!({
        "leaseId": requeue.lease_id,
        "failedAttemptId": requeue.failed_attempt_id,
        "reason": requeue.reason.as_str(),
        "resumeFromDurableState": requeue.resume_from_durable_state,
        "exitCode": exit_code,
    })
}

/// Record the launch intent, spawn the worker, and record the spawn.
///
/// The intent and lease identities are committed to the event stream *before*
/// the process is created, so a crash between the two leaves a durable record
/// of what was about to run. A failed spawn records a terminal outcome before
/// its error is returned.
fn launch_worker<T: WorkerTransport>(
    ledger: &Ledger,
    project: &str,
    task_id: &str,
    runtime: &mut WorkerRuntime<T>,
    intent: &WorkerLaunchIntent,
    now: u64,
) -> Result<WorkerSpawn, AgentLoopError> {
    record_task_event(
        ledger,
        project,
        task_id,
        "worker.launch_intent",
        launch_intent_payload(intent),
    )?;
    match runtime.spawn(intent.clone(), now) {
        Ok(spawn) => {
            record_task_event(
                ledger,
                project,
                task_id,
                "worker.spawned",
                json!({
                    "workerRunId": intent.worker_run_id,
                    "leaseId": intent.lease_id,
                    "attemptId": intent.attempt_id,
                    "processId": spawn.process.process_id(),
                    "role": intent.role,
                }),
            )?;
            Ok(spawn)
        }
        Err(error) => {
            // The spawn error is the one that is reported; a ledger failure
            // while recording the terminal outcome must not mask it.
            let _ = record_task_event(
                ledger,
                project,
                task_id,
                "worker.spawn_failed",
                json!({
                    "workerRunId": intent.worker_run_id,
                    "leaseId": intent.lease_id,
                    "attemptId": intent.attempt_id,
                    "classification": "TERMINAL_FAILURE",
                    "errorCode": worker_error_code(&error),
                    "message": error.to_string(),
                }),
            );
            Err(error.into())
        }
    }
}

/// What one empty receive produced.
#[derive(Debug, PartialEq, Eq)]
enum IdleOutcome {
    /// The worker is still live; keep polling.
    Healthy,
    /// The worker passed the stale threshold and its attempt was requeued.
    Requeued(WorkerRequeue),
    /// The worker was stale but the requeue could not be recorded.
    RequeueFailed(String),
}

/// Terminate the worker through the transport and requeue its attempt.
///
/// The requeue is a durable-state handoff: the replacement resumes from the
/// ledger, never from the terminated process (TA §3.5).
fn terminate_and_requeue<T: WorkerTransport>(
    runtime: &mut WorkerRuntime<T>,
    reason: RequeueReason,
    now: u64,
) -> Result<WorkerRequeue, WorkerRuntimeError> {
    if let Some(process) = runtime.process() {
        let _ = runtime.transport_mut().terminate(process);
    }
    runtime.handle_process_death(reason, None, now)
}

/// Check staleness and, when the worker is stale, end its attempt.
///
/// A stale connection is never left alive for the next heartbeat to revive:
/// it is terminated through the transport and requeued from durable state.
fn observe_idle<T: WorkerTransport>(runtime: &mut WorkerRuntime<T>, now: u64) -> IdleOutcome {
    if !runtime.check_stale(now) {
        return IdleOutcome::Healthy;
    }
    match terminate_and_requeue(runtime, RequeueReason::Stale, now) {
        Ok(requeue) => IdleOutcome::Requeued(requeue),
        Err(error) => IdleOutcome::RequeueFailed(error.to_string()),
    }
}

/// End an attempt whose transport failed, leaving a durable requeue.
fn requeue_after_transport_error<T: WorkerTransport>(
    runtime: &mut WorkerRuntime<T>,
    now: u64,
) -> Result<WorkerRequeue, WorkerRuntimeError> {
    terminate_and_requeue(runtime, RequeueReason::Closed, now)
}

/// A required string payload field.
fn required_str<'a>(payload: &'a Value, field: &str) -> Result<&'a str, AgentLoopError> {
    payload
        .get(field)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| {
            invalid(
                "MISSING_FIELD",
                format!("the command payload requires a non-empty '{field}'"),
            )
        })
}

/// Wait for the worker's `HELLO` within [`HANDSHAKE_DEADLINE`].
async fn await_hello(
    runtime: &mut WorkerRuntime<WorkerHostTransport>,
) -> Result<WorkerMessage, AgentLoopError> {
    let deadline = Instant::now() + HANDSHAKE_DEADLINE;
    loop {
        match runtime.receive(now_ms()) {
            Ok(Some(message)) if message.kind == WorkerToSupervisorKind::Hello => {
                return Ok(message);
            }
            Ok(_) => {}
            Err(error) => return Err(error.into()),
        }
        if Instant::now() >= deadline {
            return Err(invalid(
                "HANDSHAKE_TIMEOUT",
                "the worker did not present HELLO before the deadline",
            ));
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Close the worker and report its exit code.
fn end_worker(
    runtime: &mut WorkerRuntime<WorkerHostTransport>,
    reason: &str,
    now: u64,
) -> Option<i32> {
    if !runtime.is_ended() {
        let _ = runtime.send(&SupervisorMessage::new(SupervisorToWorkerKind::Close), now);
    }
    if !runtime.is_ended() {
        let _ = runtime.terminate(reason, None, now);
    }
    if let Some(process) = runtime.process() {
        let _ = runtime.transport_mut().terminate(process);
    }
    runtime.transport().exit_code()
}

/// The result of one bounded cycle.
struct CycleOutcome {
    stop_reason: String,
    steps: Vec<Value>,
    /// The durable handoff left when the attempt was requeued.
    requeue: Option<WorkerRequeue>,
}

/// The model-call step result.
struct ModelCallStep {
    record: Value,
    stop: Option<String>,
}

/// One agent cycle bound to its task, workspace, and provider.
struct Cycle<'a> {
    ledger: &'a Ledger,
    provider: &'a ProviderRuntime<OsCredentialStore>,
    broker: ToolBroker<'a>,
    project: &'a str,
    task_id: &'a str,
    goal: &'a str,
    worker_run_id: &'a str,
    cycle_id: &'a str,
    input_revision: &'a str,
    provider_profile_id: Option<&'a str>,
    /// Cancelled when the supervisor shuts down or the task is cancelled.
    cancel: CancellationToken,
}

impl Cycle<'_> {
    /// Record one durable event for this task.
    fn record(&self, event_type: &str, payload: Value) -> Result<(), AgentLoopError> {
        self.ledger
            .record_event(self.project, event_type, Some(self.task_id), payload)?;
        Ok(())
    }

    /// Deliver `CYCLE_INPUT` and serve the agent message loop.
    ///
    /// The loop runs while the worker is alive, the user has not cancelled, and
    /// the worker has not gone stale: process-liveness conditions only. ADR-218
    /// and BS §72 forbid stopping valid work for token, provider-request,
    /// elapsed-duration, or step-count consumption, so there is no step cap and
    /// no wall-clock cycle deadline; the `step` field is a monotonic sequence
    /// number for records, never a limit.
    async fn run(
        &self,
        runtime: &mut WorkerRuntime<WorkerHostTransport>,
    ) -> Result<CycleOutcome, AgentLoopError> {
        let cycle_input = SupervisorMessage::with_payload(
            SupervisorToWorkerKind::CycleInput,
            &json!({
                "cycleId": self.cycle_id,
                "taskId": self.task_id,
                "goal": self.goal,
                "workerId": self.worker_run_id,
                "providerId": self.provider_profile_id.unwrap_or_default(),
                "inputRevision": self.input_revision,
                "requiredCapabilities": ["read_file", "edit_file", "checkpoint"],
                "activeConstraints": [
                    "the approved workspace root is the only writable boundary"
                ],
                "lockedDecisions": [],
            }),
        )
        .map_err(payload_error)?;
        runtime.send(&cycle_input, now_ms())?;
        let mut steps = vec![json!({
            "step": 0,
            "kind": "CYCLE_INPUT",
            "cycleId": self.cycle_id,
        })];
        self.record("agent.step", steps[0].clone())?;

        let mut stop_reason: Option<String> = None;
        let mut requeue: Option<WorkerRequeue> = None;
        let mut step = 1usize;
        while !runtime.is_ended() && !self.cancel.is_cancelled() {
            let received = match runtime.receive(now_ms()) {
                Ok(message) => message,
                Err(error) => {
                    match requeue_after_transport_error(runtime, now_ms()) {
                        Ok(attempt_requeue) => {
                            self.commit_step(
                                &mut steps,
                                json!({
                                    "step": step,
                                    "kind": "TRANSPORT_ERROR_REQUEUED",
                                    "error": error.to_string(),
                                    "leaseId": attempt_requeue.lease_id,
                                    "failedAttemptId": attempt_requeue.failed_attempt_id,
                                    "reason": attempt_requeue.reason.as_str(),
                                    "resumeFromDurableState": attempt_requeue.resume_from_durable_state,
                                }),
                            )?;
                            requeue = Some(attempt_requeue);
                        }
                        Err(requeue_error) => {
                            self.commit_step(
                                &mut steps,
                                json!({
                                    "step": step,
                                    "kind": "TRANSPORT_ERROR",
                                    "error": error.to_string(),
                                    "requeueError": requeue_error.to_string(),
                                }),
                            )?;
                        }
                    }
                    stop_reason = Some("WORKER_TRANSPORT_ERROR".to_owned());
                    break;
                }
            };
            let Some(message) = received else {
                match observe_idle(runtime, now_ms()) {
                    IdleOutcome::Healthy => {
                        tokio::time::sleep(POLL_INTERVAL).await;
                    }
                    IdleOutcome::Requeued(attempt_requeue) => {
                        self.commit_step(
                            &mut steps,
                            json!({
                                "step": step,
                                "kind": "STALE_REQUEUED",
                                "leaseId": attempt_requeue.lease_id,
                                "failedAttemptId": attempt_requeue.failed_attempt_id,
                                "reason": attempt_requeue.reason.as_str(),
                                "resumeFromDurableState": attempt_requeue.resume_from_durable_state,
                            }),
                        )?;
                        requeue = Some(attempt_requeue);
                        stop_reason = Some("WORKER_STALE".to_owned());
                        break;
                    }
                    IdleOutcome::RequeueFailed(message) => {
                        self.commit_step(
                            &mut steps,
                            json!({
                                "step": step,
                                "kind": "STALE_TERMINATION_FAILED",
                                "requeueError": message,
                            }),
                        )?;
                        stop_reason = Some("WORKER_STALE".to_owned());
                        break;
                    }
                }
                continue;
            };
            match message.kind {
                WorkerToSupervisorKind::Heartbeat => {
                    self.commit_step(
                        &mut steps,
                        json!({
                            "step": step,
                            "kind": "HEARTBEAT",
                            "sequence": message.payload.get("sequence"),
                        }),
                    )?;
                }
                WorkerToSupervisorKind::ModelCall => {
                    let outcome = self.model_call(runtime, &message.payload, step).await?;
                    self.commit_step(&mut steps, outcome.record)?;
                    if let Some(reason) = outcome.stop {
                        stop_reason = Some(reason);
                        break;
                    }
                }
                WorkerToSupervisorKind::Proposal => {
                    let record = self.proposal(runtime, &message.payload, step)?;
                    self.commit_step(&mut steps, record)?;
                }
                WorkerToSupervisorKind::CapabilityQuery => {
                    let record = self.capability_query(runtime, &message.payload, step)?;
                    self.commit_step(&mut steps, record)?;
                }
                WorkerToSupervisorKind::ReasoningArtifact
                | WorkerToSupervisorKind::DeliberationRecord => {
                    self.commit_step(
                        &mut steps,
                        json!({
                            "step": step,
                            "kind": message.kind.as_str(),
                            "artifact": message.payload,
                        }),
                    )?;
                }
                WorkerToSupervisorKind::CancelAck => {
                    self.commit_step(
                        &mut steps,
                        json!({
                            "step": step,
                            "kind": "CANCEL_ACK",
                            "correlationId": message.payload.get("correlationId"),
                        }),
                    )?;
                }
                WorkerToSupervisorKind::Exit => {
                    stop_reason = Some("WORKER_EXIT".to_owned());
                    self.commit_step(
                        &mut steps,
                        json!({
                            "step": step,
                            "kind": "EXIT",
                            "reason": message.payload.get("reason"),
                        }),
                    )?;
                    break;
                }
                WorkerToSupervisorKind::Hello => {}
            }
            step += 1;
        }
        let stop_reason = stop_reason.unwrap_or_else(|| {
            if self.cancel.is_cancelled() {
                "CANCELLED".to_owned()
            } else {
                "WORKER_ENDED".to_owned()
            }
        });
        Ok(CycleOutcome {
            stop_reason,
            steps,
            requeue,
        })
    }

    /// Append one step to the result and to the durable event stream.
    fn commit_step(&self, steps: &mut Vec<Value>, record: Value) -> Result<(), AgentLoopError> {
        self.record("agent.step", record.clone())?;
        steps.push(record);
        Ok(())
    }

    /// Fulfil one `MODEL_CALL` through the provider runtime.
    ///
    /// Retryable failures are retried up to [`MAX_PROVIDER_ATTEMPTS`] with a
    /// bounded backoff that honours the provider's `retry-after`, and every
    /// retry is a materially different attempt: a new request identity and a
    /// prompt that names the previous failure. Non-retryable failures, and a
    /// retryable one whose attempt bound is exhausted, terminate the loop with
    /// a typed reason.
    async fn model_call(
        &self,
        runtime: &mut WorkerRuntime<WorkerHostTransport>,
        payload: &Value,
        step: usize,
    ) -> Result<ModelCallStep, AgentLoopError> {
        let purpose = payload
            .get("purpose")
            .and_then(Value::as_str)
            .unwrap_or("HYPOTHESIZE");
        let Some(profile_id) = self.provider_profile_id else {
            let reason = "PROVIDER_PROFILE_UNCONFIGURED";
            let decision = SupervisorMessage::with_payload(
                SupervisorToWorkerKind::Decision,
                &json!({ "decision": "terminate", "reason": reason }),
            )
            .map_err(payload_error)?;
            runtime.send(&decision, now_ms())?;
            return Ok(ModelCallStep {
                record: json!({
                    "step": step,
                    "kind": "MODEL_CALL",
                    "outcome": reason,
                    "purpose": purpose,
                }),
                stop: Some(reason.to_owned()),
            });
        };
        let profile = self.ledger.provider_profile(profile_id)?.ok_or_else(|| {
            invalid(
                "PROVIDER_PROFILE_NOT_FOUND",
                format!("the provider profile '{profile_id}' is not configured"),
            )
        })?;
        let mut attempt_source = ProviderAttempt {
            provider: self.provider,
            profile: &profile,
            cancel: self.cancel.clone(),
            cycle_id: self.cycle_id,
            task_id: self.task_id,
            worker_run_id: self.worker_run_id,
            goal: self.goal,
            purpose,
            payload,
            step,
        };
        let outcome = drive_model_attempts(
            &mut attempt_source,
            RetryPolicy::default_policy(),
            &self.cancel,
            |attempt, error, retry_delay_ms| {
                if let (Some(provider_attempt), Some(effect)) = (&error.attempt, &error.effect) {
                    self.ledger
                        .record_provider_request(provider_attempt, effect, &[])?;
                }
                if let Some(delay_ms) = retry_delay_ms {
                    self.record(
                        "agent.provider_retry",
                        json!({
                            "step": step,
                            "purpose": purpose,
                            "attempt": attempt,
                            "nextAttempt": attempt + 1,
                            "failureCode": error.failure.code(),
                            "delayMs": delay_ms,
                        }),
                    )?;
                }
                Ok(())
            },
        )
        .await?;

        match outcome {
            ModelAttemptOutcome::Completed { outcome, attempts } => {
                let outcome = *outcome;
                self.ledger.record_provider_request(
                    &outcome.attempt,
                    &outcome.effect,
                    &outcome.usage,
                )?;
                let request_id = outcome.attempt.logical_request_id.clone();
                let text = outcome.response.text();
                runtime.send(&model_event(&request_id, 1, "started", None), now_ms())?;
                let content = structured_action(&text);
                runtime.send(
                    &model_event(&request_id, 2, "completed", content.as_ref()),
                    now_ms(),
                )?;
                Ok(ModelCallStep {
                    record: json!({
                        "step": step,
                        "kind": "MODEL_CALL",
                        "purpose": purpose,
                        "outcome": "COMPLETED",
                        "requestId": request_id,
                        "attempts": attempts,
                        "modelId": outcome.response.model_id,
                        "usage": outcome.usage,
                        "textBytes": text.len(),
                        "structuredAction": content.is_some(),
                    }),
                    stop: None,
                })
            }
            ModelAttemptOutcome::Failed {
                failure,
                attempts,
                exhausted,
            } => {
                let code = failure.code();
                let reason = if exhausted {
                    format!("PROVIDER_FAILURE:{code}:ATTEMPTS_EXHAUSTED")
                } else {
                    format!("PROVIDER_FAILURE:{code}:NON_RETRYABLE")
                };
                let decision = SupervisorMessage::with_payload(
                    SupervisorToWorkerKind::Decision,
                    &json!({
                        "decision": "terminate",
                        "reason": reason,
                        "detail": failure.detail(),
                        "attempts": attempts,
                    }),
                )
                .map_err(payload_error)?;
                runtime.send(&decision, now_ms())?;
                Ok(ModelCallStep {
                    record: json!({
                        "step": step,
                        "kind": "MODEL_CALL",
                        "purpose": purpose,
                        "outcome": "FAILED",
                        "failureCode": code,
                        "attempts": attempts,
                        "escalation": reason,
                    }),
                    stop: Some(reason),
                })
            }
            ModelAttemptOutcome::Cancelled { attempts } => Ok(ModelCallStep {
                record: json!({
                    "step": step,
                    "kind": "MODEL_CALL",
                    "purpose": purpose,
                    "outcome": "CANCELLED",
                    "attempts": attempts,
                }),
                stop: Some("CANCELLED".to_owned()),
            }),
        }
    }

    /// Authorize and execute one `PROPOSAL`, then answer it.
    fn proposal(
        &self,
        runtime: &mut WorkerRuntime<WorkerHostTransport>,
        payload: &Value,
        step: usize,
    ) -> Result<Value, AgentLoopError> {
        let proposal_id = payload
            .get("proposalId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let (decision, outcome) = match ProposedAction::parse(payload) {
            Ok(action) => match self.execute_action(&action) {
                Ok(result) => ("GRANTED", json!({ "result": result })),
                Err(error) => (
                    "DENIED",
                    json!({ "code": tool_error_code(&error), "message": error.to_string() }),
                ),
            },
            Err(error) => (
                "DENIED",
                json!({ "code": "PROPOSAL_INVALID", "message": error.to_string() }),
            ),
        };
        let reply = SupervisorMessage::with_payload(
            SupervisorToWorkerKind::ProposalResult,
            &json!({
                "proposalId": proposal_id,
                "decision": decision,
                "outcome": outcome,
            }),
        )
        .map_err(payload_error)?;
        runtime.send(&reply, now_ms())?;
        Ok(json!({
            "step": step,
            "kind": "PROPOSAL",
            "proposalId": proposal_id,
            "decision": decision,
            "outcome": outcome,
        }))
    }

    /// Answer a `CAPABILITY_QUERY` with the capabilities this build serves.
    fn capability_query(
        &self,
        runtime: &mut WorkerRuntime<WorkerHostTransport>,
        payload: &Value,
        step: usize,
    ) -> Result<Value, AgentLoopError> {
        let requested: Vec<String> = payload
            .get("requested")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let granted: Vec<String> = requested
            .iter()
            .filter(|capability| SUPPORTED_CAPABILITIES.contains(&capability.as_str()))
            .cloned()
            .collect();
        let answer = SupervisorMessage::with_payload(
            SupervisorToWorkerKind::CapabilityAnswer,
            &json!({ "granted": granted }),
        )
        .map_err(payload_error)?;
        runtime.send(&answer, now_ms())?;
        Ok(json!({
            "step": step,
            "kind": "CAPABILITY_QUERY",
            "requested": requested,
            "granted": granted,
        }))
    }

    /// Check the policy engine, then run the matching broker tool.
    fn execute_action(&self, action: &ProposedAction) -> Result<Value, ToolError> {
        let policy = PolicyEngine::new(self.broker.workspace_root());
        authorize(&policy, action)?;
        match action.capability.as_str() {
            "read_file" => self
                .broker
                .read(self.task_id, Path::new(argument(action, "path")?)),
            "inspect_directory" | "list_directory" => self
                .broker
                .inspect(self.task_id, Path::new(argument(action, "path")?)),
            "search" => self.broker.search(
                self.task_id,
                Path::new(argument(action, "path")?),
                argument(action, "query")?,
            ),
            "write_file" => self.broker.write(
                self.task_id,
                Path::new(argument(action, "path")?),
                argument(action, "content")?,
                "agent proposal",
            ),
            "edit_file" | "patch_file" => self.broker.patch(
                self.task_id,
                Path::new(argument(action, "path")?),
                argument(action, "oldText")?,
                argument(action, "newText")?,
                "agent proposal",
            ),
            "checkpoint" => self.broker.checkpoint(
                self.task_id,
                action
                    .arguments
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or("agent proposal"),
            ),
            "run_command" => {
                let program = argument(action, "program")?;
                let arguments: Vec<String> = action
                    .arguments
                    .get("args")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                self.broker.command(self.task_id, program, &arguments, None)
            }
            other => Err(ToolError::Invalid {
                code: "CAPABILITY_UNAVAILABLE",
                message: format!("no tool serves the '{other}' capability"),
            }),
        }
    }
}

/// The stable code of one tool failure.
fn tool_error_code(error: &ToolError) -> &'static str {
    match error {
        ToolError::Denied { code, .. } | ToolError::Invalid { code, .. } => code,
        ToolError::Ledger(_) => "LEDGER_FAILURE",
        ToolError::Io(_) => "TOOL_IO_FAILURE",
    }
}

/// A named argument of a proposal.
fn argument<'a>(action: &'a ProposedAction, name: &str) -> Result<&'a str, ToolError> {
    action
        .arguments
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| ToolError::Invalid {
            code: "MISSING_ARGUMENT",
            message: format!("the proposal omits the '{name}' argument"),
        })
}

/// Ask the policy engine before the broker is invoked.
fn authorize(policy: &PolicyEngine, action: &ProposedAction) -> Result<(), ToolError> {
    let path = action.arguments.get("path").and_then(Value::as_str);
    let request = match action.capability.as_str() {
        "read_file" | "inspect_directory" | "list_directory" | "search" => {
            path.map(|path| PolicyRequest::read_file(resolve(policy, path)))
        }
        "write_file" | "edit_file" | "patch_file" => {
            path.map(|path| PolicyRequest::write_file(resolve(policy, path)))
        }
        "run_command" => Some(PolicyRequest::execute(
            action
                .arguments
                .get("program")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        )),
        _ => None,
    };
    let Some(request) = request else {
        return Ok(());
    };
    match policy.evaluate(&request).outcome {
        PolicyOutcome::Allow => Ok(()),
        PolicyOutcome::Ask => Err(ToolError::Denied {
            code: "APPROVAL_REQUIRED",
            message: "the policy requires explicit user approval for this proposal".to_owned(),
        }),
        PolicyOutcome::Deny => Err(ToolError::Denied {
            code: "POLICY_DENIED",
            message: "the policy authority denied this proposal".to_owned(),
        }),
    }
}

/// Resolve a caller path against the workspace root the way the broker does.
fn resolve(policy: &PolicyEngine, path: &str) -> PathBuf {
    let path = PathBuf::from(path);
    if path.is_absolute() {
        path
    } else {
        policy.workspace_root().join(path)
    }
}

/// One worker proposal, reduced to the capability and its arguments.
struct ProposedAction {
    capability: String,
    arguments: BTreeMap<String, Value>,
}

impl ProposedAction {
    /// Parse the `PROPOSAL` payload the worker sends.
    ///
    /// The canonical shape names `actionType.capabilityId` and
    /// `actionArguments`; the flat `capabilityId` / `arguments` spelling of a
    /// normalized action artifact is accepted too.
    fn parse(payload: &Value) -> Result<Self, AgentLoopError> {
        let action = payload.get("actionType");
        let capability = action
            .and_then(|value| value.get("capabilityId"))
            .and_then(Value::as_str)
            .or_else(|| payload.get("capabilityId").and_then(Value::as_str))
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                invalid(
                    "PROPOSAL_WITHOUT_CAPABILITY",
                    "the proposal names no capability",
                )
            })?;
        let mut arguments = BTreeMap::new();
        if let Some(items) = payload
            .get("actionArguments")
            .or_else(|| payload.get("arguments"))
            .and_then(Value::as_array)
        {
            for item in items {
                if let (Some(name), Some(value)) =
                    (item.get("name").and_then(Value::as_str), item.get("value"))
                {
                    arguments.insert(name.to_owned(), value.clone());
                }
            }
        }
        Ok(Self {
            capability: capability.to_owned(),
            arguments,
        })
    }
}

/// Build one `MODEL_EVENT` message.
fn model_event(
    request_id: &str,
    sequence: u64,
    event_type: &str,
    content: Option<&Value>,
) -> SupervisorMessage {
    let mut payload = json!({
        "requestId": request_id,
        "sequence": sequence,
        "type": event_type,
    });
    if let Some(content) = content {
        payload["content"] = content.clone();
    }
    SupervisorMessage {
        kind: SupervisorToWorkerKind::ModelEvent,
        payload,
    }
}

/// Keep a model reply only when it is exactly the structured action the
/// worker's cycle understands.
///
/// Free-form prose is never forwarded as an action: an unparsable reply
/// produces a completed event with no content, so nothing becomes a proposal
/// by accident.
fn structured_action(text: &str) -> Option<Value> {
    let value: Value = serde_json::from_str(text.trim()).ok()?;
    let object = value.as_object()?;
    if object.get("kind")?.as_str()? != "action" {
        return None;
    }
    let action_kind = object.get("actionKind")?.as_str()?;
    if !matches!(action_kind, "observation" | "mutation") {
        return None;
    }
    object.get("capabilityId")?.as_str()?;
    Some(value)
}

/// The prompt one model call is fulfilled with.
///
/// From the second attempt on, the prompt names the previous failure so the
/// retry is materially different input, not the same request repeated.
fn model_prompt(
    goal: &str,
    purpose: &str,
    payload: &Value,
    attempt: u32,
    prior_failure: Option<&ProviderFailure>,
) -> String {
    let context = payload
        .get("contextItems")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let kind = item.get("kind")?.as_str()?;
                    let reference = item.get("reference")?.as_str()?;
                    Some(format!("{kind}:{reference}"))
                })
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let retry = match prior_failure {
        Some(failure) if attempt > 1 => format!(
            "\nThis is attempt {attempt}. The previous attempt failed with {}. \
             Take a materially different approach that does not repeat that failure.",
            failure.code()
        ),
        _ => String::new(),
    };
    format!(
        "You are a Nirman implementation worker. Goal: {goal}\n\
         Cycle stage: {purpose}.\n\
         Context references: {context}\n\
         Reply with exactly one JSON object and nothing else:\n\
         {{\"kind\":\"action\",\"actionKind\":\"observation\" or \"mutation\",\
         \"capabilityId\":\"read_file\"|\"edit_file\"|\"checkpoint\"|\"search\"|\"run_command\",\
         \"arguments\":[{{\"name\":\"path\",\"value\":\"relative/path\"}}]}}{retry}"
    )
}

/// The request identity of one model attempt.
///
/// Every retry gets a fresh identity, so its provider attempt and external
/// effect records can never collide with those of the attempt it replaces.
fn provider_request_id(cycle_id: &str, step: usize, attempt: u32) -> String {
    format!("agent-{cycle_id}-{step}-a{attempt}")
}

/// How many attempts a model call may make and how long it waits between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RetryPolicy {
    max_attempts: u32,
    base_backoff_ms: u64,
    max_backoff_ms: u64,
}

impl RetryPolicy {
    /// Build a policy; at least one attempt is always allowed.
    fn new(max_attempts: u32, base_backoff_ms: u64, max_backoff_ms: u64) -> Self {
        Self {
            max_attempts: max_attempts.max(1),
            base_backoff_ms,
            max_backoff_ms: max_backoff_ms.max(base_backoff_ms),
        }
    }

    /// The policy this build uses.
    fn default_policy() -> Self {
        Self::new(
            MAX_PROVIDER_ATTEMPTS,
            PROVIDER_BACKOFF_BASE_MS,
            PROVIDER_BACKOFF_MAX_MS,
        )
    }

    /// The delay before the next attempt, or `None` when the failure is not
    /// retryable or the attempt bound is reached.
    ///
    /// A provider-stated `retry-after` is honoured (bounded by
    /// [`Self::max_backoff_ms`]); otherwise the delay grows exponentially from
    /// [`Self::base_backoff_ms`]. Neither is a budget on valid work: only a
    /// failing call waits.
    fn delay_ms(&self, failure: &ProviderFailure, attempt: u32) -> Option<u64> {
        if !failure.is_retryable() || attempt >= self.max_attempts {
            return None;
        }
        let exponential = self
            .base_backoff_ms
            .saturating_mul(1u64 << attempt.saturating_sub(1).min(10))
            .min(self.max_backoff_ms);
        Some(match failure {
            ProviderFailure::RateLimited {
                retry_after_ms: Some(requested),
                ..
            } => (*requested).min(self.max_backoff_ms),
            _ => exponential,
        })
    }
}

/// One model attempt against a provider.
trait ModelAttempt {
    /// Execute attempt `attempt`; `prior_failure` is the failure that caused it.
    // The error carries the durable attempt and effect identities, as the
    // provider runtime's own signature does.
    #[allow(clippy::result_large_err)]
    async fn execute(
        &mut self,
        attempt: u32,
        prior_failure: Option<&ProviderFailure>,
    ) -> Result<ExecutionOutcome, ProviderError>;
}

/// How a sequence of model attempts ended.
enum ModelAttemptOutcome {
    /// An attempt succeeded.
    Completed {
        /// The provider's successful outcome, boxed to keep the enum small.
        outcome: Box<ExecutionOutcome>,
        /// The attempt number that succeeded.
        attempts: u32,
    },
    /// No attempt succeeded and none will be retried.
    Failed {
        /// The last classified failure.
        failure: ProviderFailure,
        /// The attempts made.
        attempts: u32,
        /// Whether the attempt bound was reached rather than the failure being
        /// non-retryable.
        exhausted: bool,
    },
    /// The caller cancelled the call.
    Cancelled {
        /// The attempts made before cancellation.
        attempts: u32,
    },
}

/// Drive model attempts under a retry policy.
///
/// `observe` is told about every failure and, when one will be retried, the
/// delay before the next attempt. It is the caller's only hook for durable
/// recording; this function holds no authority and writes nothing itself.
async fn drive_model_attempts<A, F>(
    attempt_source: &mut A,
    policy: RetryPolicy,
    cancel: &CancellationToken,
    mut observe: F,
) -> Result<ModelAttemptOutcome, AgentLoopError>
where
    A: ModelAttempt,
    F: FnMut(u32, &ProviderError, Option<u64>) -> Result<(), AgentLoopError>,
{
    let mut prior_failure: Option<ProviderFailure> = None;
    for attempt in 1..=policy.max_attempts {
        if cancel.is_cancelled() {
            return Ok(ModelAttemptOutcome::Cancelled {
                attempts: attempt.saturating_sub(1),
            });
        }
        match attempt_source
            .execute(attempt, prior_failure.as_ref())
            .await
        {
            Ok(outcome) => {
                return Ok(ModelAttemptOutcome::Completed {
                    outcome: Box::new(outcome),
                    attempts: attempt,
                });
            }
            Err(error) => {
                let delay_ms = policy.delay_ms(&error.failure, attempt);
                observe(attempt, &error, delay_ms)?;
                let Some(delay_ms) = delay_ms else {
                    let exhausted = error.failure.is_retryable() && attempt >= policy.max_attempts;
                    return Ok(ModelAttemptOutcome::Failed {
                        failure: error.failure,
                        attempts: attempt,
                        exhausted,
                    });
                };
                prior_failure = Some(error.failure);
                if delay_ms > 0 {
                    tokio::select! {
                        _ = cancel.cancelled() => {
                            return Ok(ModelAttemptOutcome::Cancelled { attempts: attempt });
                        }
                        _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
                    }
                }
            }
        }
    }
    // The policy always allows at least one attempt, and the last attempt
    // always returns from inside the loop.
    unreachable!("a retry policy always terminates on its final attempt")
}

/// The real model attempt: one provider request with a retry-specific identity.
struct ProviderAttempt<'a> {
    provider: &'a ProviderRuntime<OsCredentialStore>,
    profile: &'a nirman_domain::provider::ProviderProfile,
    cancel: CancellationToken,
    cycle_id: &'a str,
    task_id: &'a str,
    worker_run_id: &'a str,
    goal: &'a str,
    purpose: &'a str,
    payload: &'a Value,
    step: usize,
}

impl ModelAttempt for ProviderAttempt<'_> {
    #[allow(clippy::result_large_err)]
    async fn execute(
        &mut self,
        attempt: u32,
        prior_failure: Option<&ProviderFailure>,
    ) -> Result<ExecutionOutcome, ProviderError> {
        let request_id = provider_request_id(self.cycle_id, self.step, attempt);
        let prompt = model_prompt(
            self.goal,
            self.purpose,
            self.payload,
            attempt,
            prior_failure,
        );
        let request = ModelRequest::text(&request_id, self.task_id, self.worker_run_id, &prompt);
        self.provider
            .execute(self.profile, &request, self.cancel.clone())
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_launch_role_is_the_requested_canonical_role() {
        assert_eq!(
            launch_role(&json!({})).expect("the default role"),
            WorkerRole::PrimaryOrchestrator
        );
        let role = WorkerRole::ALL[4];
        assert_eq!(
            launch_role(&json!({ "role": role.as_str() })).expect("a named role"),
            role
        );
        assert!(launch_role(&json!({ "role": "IMPLEMENTATION_WORKER" })).is_err());
    }

    #[test]
    fn a_structured_action_is_recognized_only_in_the_canonical_shape() {
        let action = r#"{"kind":"action","actionKind":"observation","capabilityId":"read_file","arguments":[{"name":"path","value":"src/main.kt"}]}"#;
        assert!(structured_action(action).is_some());
        assert!(structured_action("plain prose is not an action").is_none());
        assert!(
            structured_action(
                r#"{"kind":"action","actionKind":"nonsense","capabilityId":"read_file"}"#
            )
            .is_none()
        );
        assert!(structured_action(r#"{"kind":"action","actionKind":"mutation"}"#).is_none());
    }

    #[test]
    fn a_proposal_parses_both_argument_spellings() {
        let canonical = json!({
            "proposalId": "p-1",
            "actionType": { "kind": "mutation", "capabilityId": "edit_file" },
            "actionArguments": [
                { "name": "path", "value": "a.txt" },
                { "name": "oldText", "value": "x" },
                { "name": "newText", "value": "y" }
            ]
        });
        let action = ProposedAction::parse(&canonical).expect("canonical proposal");
        assert_eq!(action.capability, "edit_file");
        assert_eq!(action.arguments.len(), 3);
        assert_eq!(argument(&action, "path").expect("path"), "a.txt");

        let flat = json!({
            "capabilityId": "read_file",
            "arguments": [{ "name": "path", "value": "b.txt" }]
        });
        assert_eq!(
            ProposedAction::parse(&flat)
                .expect("flat proposal")
                .capability,
            "read_file"
        );
        assert!(ProposedAction::parse(&json!({ "proposalId": "p" })).is_err());
    }

    #[test]
    fn the_policy_engine_denies_a_protected_path_before_the_broker_runs() {
        let workspace =
            std::env::temp_dir().join(format!("nirman-agent-policy-{}", std::process::id()));
        std::fs::create_dir_all(&workspace).expect("workspace");
        let engine = PolicyEngine::new(&workspace);

        let protected = ProposedAction {
            capability: "read_file".to_owned(),
            arguments: BTreeMap::from([("path".to_owned(), json!(".env"))]),
        };
        let error = authorize(&engine, &protected).expect_err("a protected path is denied");
        assert_eq!(tool_error_code(&error), "POLICY_DENIED");

        let ordinary = ProposedAction {
            capability: "read_file".to_owned(),
            arguments: BTreeMap::from([("path".to_owned(), json!("note.txt"))]),
        };
        assert!(authorize(&engine, &ordinary).is_ok());
        let _ = std::fs::remove_dir_all(&workspace);
    }

    // -- worker launch durability ------------------------------------------

    const NOW: u64 = 1_000;

    fn test_intent() -> WorkerLaunchIntent {
        WorkerLaunchIntent {
            worker_run_id: "worker-run-1".to_owned(),
            lease_id: "lease-1".to_owned(),
            attempt_id: "attempt-1".to_owned(),
            role: WorkerRole::PrimaryOrchestrator.as_str().to_owned(),
            execution_profile: SandboxProfile::AUTONOMOUS_DEFAULT.as_str().to_owned(),
            model_profile_id: "profile-a".to_owned(),
            limits: nirman_worker_ipc::WorkerLimits::default(),
            pipe_name: "nirman-worker-lease-1".to_owned(),
            executable: WorkerExecutableIdentity::new(r"C:\Nirman\NirmanWorker.exe", "0.1.0"),
        }
    }

    fn hello(token: &nirman_worker_ipc::LaunchToken) -> WorkerMessage {
        WorkerMessage::hello(token).expect("hello")
    }

    fn active_fake() -> WorkerRuntime<nirman_kernel::FakeTransport> {
        let intent = test_intent();
        let mut runtime = WorkerRuntime::new(nirman_kernel::FakeTransport::new());
        runtime.spawn(intent, NOW).expect("spawn");
        // The runtime attaches the per-launch nonce to the token it hands the
        // transport; HELLO must echo that token, not the intent's bare token.
        let token = runtime
            .transport()
            .spawns()
            .last()
            .expect("a spawn was recorded")
            .launch_token
            .clone();
        runtime.handshake(&hello(&token), NOW).expect("handshake");
        runtime
    }

    #[test]
    fn the_launch_intent_is_recorded_before_the_worker_spawns() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger
            .create_task("proj-1", "task-1", "launch intent")
            .expect("task");
        let mut runtime = WorkerRuntime::new(nirman_kernel::FakeTransport::new());
        let intent = test_intent();

        launch_worker(&ledger, "proj-1", "task-1", &mut runtime, &intent, NOW).expect("launch");

        let events = ledger.events_after("proj-1", 0).expect("events");
        let worker_events: Vec<&nirman_control_plane::EventRecord> = events
            .iter()
            .filter(|event| event.event_type.starts_with("worker."))
            .collect();
        let types: Vec<&str> = worker_events
            .iter()
            .map(|event| event.event_type.as_str())
            .collect();
        assert_eq!(types, ["worker.launch_intent", "worker.spawned"]);
        let intent_event = worker_events[0];
        assert_eq!(intent_event.payload["workerRunId"], "worker-run-1");
        assert_eq!(intent_event.payload["leaseId"], "lease-1");
        assert_eq!(intent_event.payload["attemptId"], "attempt-1");
        assert_eq!(
            intent_event.payload["executionProfile"],
            SandboxProfile::AUTONOMOUS_DEFAULT.as_str()
        );
        // The launch token is never recorded, only identities.
        assert!(intent_event.payload.get("launchToken").is_none());
        assert_eq!(worker_events[1].payload["leaseId"], "lease-1");
        assert!(worker_events[1].payload["processId"].as_u64().is_some());
    }

    #[test]
    fn a_failed_spawn_records_a_terminal_outcome_after_the_intent() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger
            .create_task("proj-1", "task-1", "failed launch")
            .expect("task");
        let mut runtime = WorkerRuntime::new(nirman_kernel::FakeTransport::new());
        runtime.transport_mut().fail_next_spawn("image missing");
        let intent = test_intent();

        let error = launch_worker(&ledger, "proj-1", "task-1", &mut runtime, &intent, NOW)
            .expect_err("the spawn fails");
        assert!(
            matches!(error, AgentLoopError::Worker { .. }),
            "unexpected: {error:?}"
        );

        let events = ledger.events_after("proj-1", 0).expect("events");
        let worker_events: Vec<&nirman_control_plane::EventRecord> = events
            .iter()
            .filter(|event| event.event_type.starts_with("worker."))
            .collect();
        let types: Vec<&str> = worker_events
            .iter()
            .map(|event| event.event_type.as_str())
            .collect();
        assert_eq!(types, ["worker.launch_intent", "worker.spawn_failed"]);
        let failed = worker_events[1];
        assert_eq!(failed.payload["classification"], "TERMINAL_FAILURE");
        assert_eq!(failed.payload["errorCode"], "WORKER_TRANSPORT_FAILURE");
        assert_eq!(failed.payload["leaseId"], "lease-1");
    }

    // -- stale and transport-error handling --------------------------------

    /// A transport whose `receive` fails once, to exercise the error path.
    struct FailureTransport {
        receive_error: Option<String>,
        terminations: Vec<nirman_kernel::WorkerProcessHandle>,
        next_process_id: u32,
        launch_token: Option<nirman_worker_ipc::LaunchToken>,
    }

    impl FailureTransport {
        fn new(receive_error: impl Into<String>) -> Self {
            Self {
                receive_error: Some(receive_error.into()),
                terminations: Vec::new(),
                next_process_id: 0,
                launch_token: None,
            }
        }
    }

    impl WorkerTransport for FailureTransport {
        type Error = std::io::Error;

        fn spawn(
            &mut self,
            _executable: &WorkerExecutableIdentity,
            launch_token: &nirman_worker_ipc::LaunchToken,
        ) -> Result<nirman_kernel::WorkerProcessHandle, Self::Error> {
            self.launch_token = Some(launch_token.clone());
            self.next_process_id += 1;
            Ok(nirman_kernel::WorkerProcessHandle::from_process_id(
                700 + self.next_process_id,
            ))
        }

        fn open_connection(
            &mut self,
            _process: nirman_kernel::WorkerProcessHandle,
            _intent: &WorkerLaunchIntent,
        ) -> Result<(), Self::Error> {
            Ok(())
        }

        fn send(
            &mut self,
            _process: nirman_kernel::WorkerProcessHandle,
            _message: &SupervisorMessage,
        ) -> Result<(), Self::Error> {
            Ok(())
        }

        fn receive(
            &mut self,
            _process: nirman_kernel::WorkerProcessHandle,
        ) -> Result<Option<WorkerMessage>, Self::Error> {
            match self.receive_error.take() {
                Some(reason) => Err(std::io::Error::other(reason)),
                None => Ok(None),
            }
        }

        fn terminate(
            &mut self,
            process: nirman_kernel::WorkerProcessHandle,
        ) -> Result<(), Self::Error> {
            self.terminations.push(process);
            Ok(())
        }
    }

    fn active_failure_transport(reason: &str) -> WorkerRuntime<FailureTransport> {
        let intent = test_intent();
        let mut runtime = WorkerRuntime::new(FailureTransport::new(reason));
        runtime.spawn(intent, NOW).expect("spawn");
        let token = runtime
            .transport()
            .launch_token
            .clone()
            .expect("the transport received the launch token");
        runtime.handshake(&hello(&token), NOW).expect("handshake");
        runtime
    }

    #[test]
    fn a_stale_worker_is_terminated_and_requeued_instead_of_revived() {
        let mut runtime = active_fake();
        let process = runtime.process().expect("process");
        let stale_at = NOW + runtime.stale_threshold_ms();

        assert_eq!(
            observe_idle(&mut runtime, stale_at - 1),
            IdleOutcome::Healthy
        );
        assert!(!runtime.is_ended());

        let IdleOutcome::Requeued(requeue) = observe_idle(&mut runtime, stale_at) else {
            panic!("the stale worker must be requeued");
        };
        assert_eq!(requeue.reason, RequeueReason::Stale);
        assert_eq!(requeue.lease_id, "lease-1");
        assert_eq!(requeue.failed_attempt_id, "attempt-1");
        assert!(requeue.resume_from_durable_state);
        assert!(runtime.is_ended());
        assert_eq!(runtime.requeue(), Some(&requeue));
        assert_eq!(runtime.transport().terminations(), &[process]);

        // The attempt is over: a late heartbeat cannot revive it.
        let late = WorkerMessage::heartbeat("lease-1", "attempt-1", 1, 0);
        assert_eq!(
            runtime.heartbeat(&late, stale_at + 1),
            Err(WorkerRuntimeError::AlreadyEnded)
        );
    }

    #[test]
    fn a_transport_error_ends_the_attempt_with_a_durable_requeue() {
        let mut runtime = active_failure_transport("the pipe broke");
        let process = runtime.process().expect("process");
        assert!(runtime.receive(NOW + 1).is_err());

        let requeue = requeue_after_transport_error(&mut runtime, NOW + 1).expect("requeue");
        assert_eq!(requeue.reason, RequeueReason::Closed);
        assert_eq!(requeue.failed_attempt_id, "attempt-1");
        assert!(requeue.resume_from_durable_state);
        assert!(runtime.is_ended());
        assert_eq!(runtime.requeue(), Some(&requeue));
        assert_eq!(runtime.transport().terminations, vec![process]);
    }

    // -- provider retry policy --------------------------------------------

    struct FakeAttempt {
        failures: Vec<ProviderFailure>,
        calls: Vec<(u32, Option<ProviderFailure>)>,
    }

    impl FakeAttempt {
        fn new(failures: Vec<ProviderFailure>) -> Self {
            Self {
                failures,
                calls: Vec::new(),
            }
        }
    }

    impl ModelAttempt for FakeAttempt {
        #[allow(clippy::result_large_err)]
        async fn execute(
            &mut self,
            attempt: u32,
            prior_failure: Option<&ProviderFailure>,
        ) -> Result<ExecutionOutcome, ProviderError> {
            self.calls.push((attempt, prior_failure.cloned()));
            let failure = self.failures.remove(0);
            Err(ProviderError {
                failure,
                attempt: None,
                effect: None,
            })
        }
    }

    fn rate_limited(retry_after_ms: Option<u64>) -> ProviderFailure {
        ProviderFailure::RateLimited {
            retry_after_ms,
            detail: "slow down".to_owned(),
        }
    }

    #[tokio::test]
    async fn retryable_failures_retry_with_materially_different_attempts() {
        let mut source = FakeAttempt::new(vec![
            rate_limited(Some(120)),
            ProviderFailure::Transport {
                detail: "reset".to_owned(),
            },
            rate_limited(None),
        ]);
        let cancel = CancellationToken::new();
        let mut observed: Vec<(u32, &'static str, Option<u64>)> = Vec::new();

        let outcome = drive_model_attempts(
            &mut source,
            RetryPolicy::new(3, 10, 1_000),
            &cancel,
            |attempt, error, delay| {
                observed.push((attempt, error.failure.code(), delay));
                Ok(())
            },
        )
        .await
        .expect("drive");

        let ModelAttemptOutcome::Failed {
            failure,
            attempts,
            exhausted,
        } = outcome
        else {
            panic!("every attempt failed");
        };
        assert!(exhausted);
        assert_eq!(attempts, 3);
        assert_eq!(failure.code(), "PROVIDER_RATE_LIMITED");
        assert_eq!(
            observed,
            vec![
                (1, "PROVIDER_RATE_LIMITED", Some(120)),
                (2, "PROVIDER_TRANSPORT_FAILED", Some(20)),
                (3, "PROVIDER_RATE_LIMITED", None),
            ]
        );
        // Each attempt was fed the previous failure, so it is not a blind repeat.
        assert_eq!(source.calls.len(), 3);
        assert_eq!(source.calls[0], (1, None));
        assert_eq!(
            source.calls[1].1.as_ref().map(ProviderFailure::code),
            Some("PROVIDER_RATE_LIMITED")
        );
        assert_eq!(
            source.calls[2].1.as_ref().map(ProviderFailure::code),
            Some("PROVIDER_TRANSPORT_FAILED")
        );
    }

    #[tokio::test]
    async fn a_non_retryable_failure_terminates_immediately() {
        let mut source = FakeAttempt::new(vec![ProviderFailure::Timeout { timeout_ms: 500 }]);
        let cancel = CancellationToken::new();
        let mut delays: Vec<Option<u64>> = Vec::new();

        let outcome = drive_model_attempts(
            &mut source,
            RetryPolicy::new(3, 10, 1_000),
            &cancel,
            |_, _, delay| {
                delays.push(delay);
                Ok(())
            },
        )
        .await
        .expect("drive");

        let ModelAttemptOutcome::Failed {
            failure,
            attempts,
            exhausted,
        } = outcome
        else {
            panic!("the attempt failed");
        };
        assert_eq!(failure.code(), "PROVIDER_TIMEOUT");
        assert_eq!(attempts, 1);
        assert!(!exhausted, "a timeout is not retried, not even once");
        assert_eq!(delays, vec![None]);
        assert_eq!(source.calls.len(), 1);
    }

    #[tokio::test]
    async fn cancellation_interrupts_the_retry_backoff() {
        let mut source = FakeAttempt::new(vec![rate_limited(Some(10_000)), rate_limited(None)]);
        let cancel = CancellationToken::new();
        let cancel_in_observer = cancel.clone();

        let outcome = drive_model_attempts(
            &mut source,
            RetryPolicy::new(3, 10, 10_000),
            &cancel,
            move |_, _, _| {
                cancel_in_observer.cancel();
                Ok(())
            },
        )
        .await
        .expect("drive");

        assert!(matches!(
            outcome,
            ModelAttemptOutcome::Cancelled { attempts: 1 }
        ));
        assert_eq!(source.calls.len(), 1);
    }

    #[test]
    fn the_retry_policy_honours_retry_after_within_its_bound() {
        let policy = RetryPolicy::new(4, 100, 1_000);
        assert_eq!(policy.delay_ms(&rate_limited(Some(750)), 1), Some(750));
        assert_eq!(policy.delay_ms(&rate_limited(Some(60_000)), 1), Some(1_000));
        assert_eq!(policy.delay_ms(&rate_limited(None), 1), Some(100));
        assert_eq!(policy.delay_ms(&rate_limited(None), 2), Some(200));
        let transport = ProviderFailure::Transport {
            detail: String::new(),
        };
        assert_eq!(policy.delay_ms(&transport, 1), Some(100));
        assert_eq!(policy.delay_ms(&transport, 4), None);
        assert_eq!(
            policy.delay_ms(&ProviderFailure::Timeout { timeout_ms: 5 }, 1),
            None
        );
        assert_eq!(
            policy.delay_ms(
                &ProviderFailure::Authentication {
                    status: Some(401),
                    detail: String::new()
                },
                1
            ),
            None
        );
    }

    #[test]
    fn a_retry_uses_a_new_request_identity_and_a_prompt_naming_the_prior_failure() {
        let payload = json!({});
        let first = model_prompt("goal", "HYPOTHESIZE", &payload, 1, None);
        let failure = rate_limited(None);
        let second = model_prompt("goal", "HYPOTHESIZE", &payload, 2, Some(&failure));
        assert_ne!(first, second);
        assert!(second.contains("PROVIDER_RATE_LIMITED"));
        assert!(!first.contains("PROVIDER_RATE_LIMITED"));
        assert_eq!(
            first,
            model_prompt("goal", "HYPOTHESIZE", &payload, 1, Some(&failure))
        );
        assert_ne!(
            provider_request_id("cycle-1", 1, 1),
            provider_request_id("cycle-1", 1, 2)
        );
    }
}
