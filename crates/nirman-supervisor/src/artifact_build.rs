//! The `artifact.build` command: a policy-authorized, workspace-contained
//! Gradle invocation whose outcome is recorded durably (M5/M10; build spec
//! §42, §47.2; TA §49, §57.2).
//!
//! The command validates its payload, resolves the project directory through
//! the tool broker's containment rules, asks the policy authority to admit the
//! Gradle invocation, then runs [`GradleBuildExecutor`] over the injected
//! [`ProcessRunner`]. The runner is a parameter so a test can exercise the
//! whole command, including the durable events, without a toolchain.
//!
//! Two durable events are recorded: `artifact.build.started` before the
//! process runs and `artifact.build.completed` after it finishes, carrying the
//! classification, exit code, duration, the artifact list with each file's
//! SHA-256, and the diagnostic count. Neither event records the environment or
//! raw process output.

use crate::tools::{ToolBroker, ToolError, default_snapshot_root};
use nirman_android::build::{
    BuildArtifact, BuildClassification, BuildExecutorError, GradleBuildExecutor, ProcessRunner,
};
use nirman_control_plane::Ledger;
use nirman_domain::ids::{EvidenceId, TaskId};
use nirman_evidence::{
    BuildGateRecord, CommandOrSource, EvidenceCaptureContext, EvidenceProvenance, EvidenceRecord,
    EvidenceResult, EvidenceType, GateStage, ValidationOutcome,
};
use nirman_ipc::UICommandEnvelope;
use nirman_policy::PolicyRequest;
use nirman_supervisor::evidence_projection::record_evidence;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// A validated `artifact.build` payload.
struct BuildRequest {
    workspace_root: PathBuf,
    task_id: String,
    project_dir: PathBuf,
    gradle_executable: PathBuf,
    tasks: Vec<String>,
}

impl BuildRequest {
    /// Parse and validate every required field.
    ///
    /// A field that is absent, empty, or not a string is `INVALID_ARGS`; the
    /// same code rejects a task entry that is not a string, so the UI always
    /// sees one typed payload error.
    fn parse(payload: &Value) -> Result<Self, ToolError> {
        let workspace_root = required_text(payload, "workspaceRoot")?;
        let task_id = required_text(payload, "taskId")?;
        let project_dir = required_text(payload, "projectDir")?;
        let gradle_executable = required_text(payload, "gradleExecutable")?;
        let tasks = task_list(payload)?;
        Ok(Self {
            workspace_root: PathBuf::from(workspace_root),
            task_id,
            project_dir: PathBuf::from(project_dir),
            gradle_executable: PathBuf::from(gradle_executable),
            tasks,
        })
    }
}

fn invalid(code: &'static str, message: impl Into<String>) -> ToolError {
    ToolError::Invalid {
        code,
        message: message.into(),
    }
}

/// One required non-empty string field.
fn required_text(payload: &Value, key: &str) -> Result<String, ToolError> {
    match payload.get(key) {
        None | Some(Value::Null) => Err(invalid("INVALID_ARGS", format!("'{key}' is required"))),
        Some(Value::String(value)) if value.trim().is_empty() => Err(invalid(
            "INVALID_ARGS",
            format!("'{key}' must not be empty"),
        )),
        Some(Value::String(value)) => Ok(value.clone()),
        Some(_) => Err(invalid("INVALID_ARGS", format!("'{key}' must be a string"))),
    }
}

/// The non-empty task list; every entry must be a string.
fn task_list(payload: &Value) -> Result<Vec<String>, ToolError> {
    let items = payload
        .get("tasks")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("INVALID_ARGS", "'tasks' must be an array of strings"))?;
    let mut tasks = Vec::with_capacity(items.len());
    for item in items {
        let task = item
            .as_str()
            .ok_or_else(|| invalid("INVALID_ARGS", "every entry of 'tasks' must be a string"))?;
        tasks.push(task.to_owned());
    }
    if tasks.is_empty() {
        return Err(invalid(
            "INVALID_ARGS",
            "'tasks' must name at least one Gradle task",
        ));
    }
    Ok(tasks)
}

/// The POSIX-relative display form of a path under the workspace.
fn relative(workspace: &Path, path: &Path) -> String {
    path.strip_prefix(workspace)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// The same path without Windows' verbatim (`\\?\`) prefix.
///
/// The tool broker canonicalizes the workspace, and on Windows
/// `std::fs::canonicalize` returns a verbatim path. A caller-supplied
/// executable path is in the ordinary lexical space, so both sides are
/// compared without the prefix before the policy command line is built.
fn plain_path(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => path.to_path_buf(),
    }
}

/// The executable token submitted to the policy authority.
///
/// An executable inside the workspace is named relative to it, so the policy
/// engine resolves it against its own workspace root. Anything else stays
/// absolute, which is what lets the policy authority refuse it.
fn policy_program(workspace: &Path, executable: &Path) -> String {
    let workspace = plain_path(workspace);
    let executable = plain_path(executable);
    match executable.strip_prefix(&workspace) {
        Ok(relative) => relative.to_string_lossy().into_owned(),
        Err(_) => executable.to_string_lossy().into_owned(),
    }
}

/// The lowercase hex SHA-256 of a byte slice.
fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// One artifact as the ledger and the UI see it: workspace-relative path,
/// kind, size, and the SHA-256 of the bytes on disk.
///
/// A file that cannot be read keeps its scanned size and reports a null hash,
/// so an artifact is never claimed as hashed when it was not.
fn artifact_json(workspace: &Path, artifact: &BuildArtifact) -> Value {
    let path = workspace.join(&artifact.relative_path);
    let (sha256, size_bytes) = match std::fs::read(&path) {
        Ok(bytes) => (
            Value::String(sha256_hex(&bytes)),
            u64::try_from(bytes.len()).unwrap_or(artifact.size_bytes),
        ),
        Err(_) => (Value::Null, artifact.size_bytes),
    };
    json!({
        "path": artifact.relative_path,
        "kind": artifact.kind,
        "sha256": sha256,
        "sizeBytes": size_bytes,
    })
}

/// Map a build executor failure to the command error contract.
///
/// A bad workspace, an escaping project directory, or an invalid task name is
/// a payload defect; a process failure is an internal failure.
fn executor_error(error: BuildExecutorError) -> ToolError {
    match error {
        BuildExecutorError::Process(_) => {
            ToolError::Io(std::io::Error::other(format!("{}: {error}", error.code())))
        }
        other => invalid(other.code(), other.to_string()),
    }
}

/// Record the terminal classification of a build that started but could not
/// finish.
///
/// An executor error is never left implicit: `artifact.build.started` always
/// has a terminal counterpart, so a reader of the event stream can tell a
/// running build from one that ended in failure.
fn record_build_failure(
    ledger: &Ledger,
    project_id: &str,
    task_id: &str,
    stage: &'static str,
    error: &BuildExecutorError,
) -> Result<(), ToolError> {
    ledger.record_event(
        project_id,
        "artifact.build.failed",
        Some(task_id),
        json!({
            "classification": "BUILD_ERROR",
            "stage": stage,
            "failureCode": error.code(),
            "terminal": true,
        }),
    )?;
    Ok(())
}

/// Serve one `artifact.build` command with the real standard-process runner.
pub fn execute(ledger: &Ledger, envelope: &UICommandEnvelope) -> Result<Value, ToolError> {
    execute_with(
        ledger,
        envelope,
        nirman_android::build::StdProcessRunner,
        default_snapshot_root(),
    )
}

/// Serve one `artifact.build` command with an injected runner and snapshot
/// root.
///
/// The project directory is resolved through [`ToolBroker`], so the same
/// traversal, existence, and workspace-containment rules that guard every
/// other tool apply here. The Gradle command line is then submitted to the
/// policy authority; nothing runs unless it is allowed.
pub fn execute_with<R: ProcessRunner>(
    ledger: &Ledger,
    envelope: &UICommandEnvelope,
    runner: R,
    snapshot_root: impl AsRef<Path>,
) -> Result<Value, ToolError> {
    let request = BuildRequest::parse(&envelope.payload)?;
    let broker = ToolBroker::new(ledger, &request.workspace_root, snapshot_root)?;
    let workspace = broker.workspace_root().to_path_buf();
    let project_dir = broker.resolve_existing(&request.project_dir)?;

    let command_line = std::iter::once(policy_program(&workspace, &request.gradle_executable))
        .chain(request.tasks.iter().cloned())
        .collect::<Vec<_>>()
        .join(" ");
    broker.authorize(&PolicyRequest::execute(&command_line))?;

    let task_record = ledger
        .task(&request.task_id)?
        .ok_or_else(|| invalid("TASK_NOT_FOUND", "the named task does not exist"))?;
    let project_id = task_record.project_id.clone();
    let project_revision = format!("task-revision-{}", task_record.revision);

    ledger.record_event(
        &project_id,
        "artifact.build.started",
        Some(&request.task_id),
        json!({
            "projectDir": relative(&workspace, &project_dir),
            "gradleExecutable": request.gradle_executable.to_string_lossy(),
            "tasks": request.tasks,
        }),
    )?;

    let executor = match GradleBuildExecutor::new(
        runner,
        &workspace,
        &project_dir,
        &request.gradle_executable,
    ) {
        Ok(executor) => executor,
        Err(error) => {
            record_build_failure(
                ledger,
                &project_id,
                &request.task_id,
                "EXECUTOR_SETUP",
                &error,
            )?;
            return Err(executor_error(error));
        }
    };
    let task_refs: Vec<&str> = request.tasks.iter().map(String::as_str).collect();
    let outcome = match executor.execute(&task_refs) {
        Ok(outcome) => outcome,
        Err(error) => {
            record_build_failure(ledger, &project_id, &request.task_id, "EXECUTION", &error)?;
            return Err(executor_error(error));
        }
    };

    let artifacts: Vec<Value> = outcome
        .artifacts
        .iter()
        .map(|artifact| artifact_json(&workspace, artifact))
        .collect();
    let diagnostic_count = outcome.diagnostics.len();

    let completed_sequence = ledger.record_event(
        &project_id,
        "artifact.build.completed",
        Some(&request.task_id),
        json!({
            "classification": outcome.classification.as_str(),
            "exitCode": outcome.exit_code,
            "durationMs": outcome.duration_ms,
            "artifacts": artifacts,
            "diagnosticCount": diagnostic_count,
        }),
    )?;

    let now_ms = crate::orchestration::now_epoch_millis();
    let evidence_id = format!("evidence-build-{}-{completed_sequence}", request.task_id);
    let evidence_type = if outcome.artifacts.is_empty() {
        EvidenceType::CommandResult
    } else {
        EvidenceType::BuildArtifact
    };
    let evidence_result = match outcome.classification {
        BuildClassification::Success => EvidenceResult::Passed,
        BuildClassification::BuildFailed => EvidenceResult::Failed,
        _ => EvidenceResult::Error,
    };
    let gate_result = match outcome.classification {
        BuildClassification::Success => ValidationOutcome::Verified,
        BuildClassification::UnavailableToolchain => ValidationOutcome::Unavailable,
        _ => ValidationOutcome::Failed,
    };
    let inputs_hash = sha256_hex(command_line.as_bytes());
    if let Ok(mut evidence) = EvidenceRecord::from_observation(
        EvidenceId::new(evidence_id.clone()),
        TaskId::new(&request.task_id),
        &request.task_id,
        evidence_type,
        CommandOrSource::command(command_line.clone()),
        evidence_result,
        EvidenceCaptureContext::new(
            format!("artifact.build.completed:{completed_sequence}"),
            format!("artifact.build:{}", envelope.correlation_id),
            format!("supervisor-session-{}", std::process::id()),
            project_revision.clone(),
            "nirman-build-gate-1",
            inputs_hash,
        ),
    ) {
        evidence.exit_code = outcome.exit_code;
        evidence.captured_at = now_ms;
        let environment_id = format!("host-{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        evidence.environment_identity_id = Some(environment_id.clone());
        if record_evidence(ledger, &project_id, &evidence, EvidenceProvenance::Observed).is_ok() {
            let mut stages = vec![GateStage::Compile, GateStage::TargetBuild];
            let has_bundle = request
                .tasks
                .iter()
                .any(|t| t.to_ascii_lowercase().contains("bundle"))
                || outcome
                    .artifacts
                    .iter()
                    .any(|a| a.relative_path.ends_with(".aab"));
            if has_bundle {
                stages.push(GateStage::Bundle);
            }
            if !outcome.artifacts.is_empty() {
                stages.push(GateStage::ArtifactInspection);
            }
            for stage in stages {
                let gate = BuildGateRecord {
                    gate_id: format!(
                        "gate-{}-{}-{completed_sequence}",
                        request.task_id,
                        stage.as_str()
                    ),
                    stage,
                    platform: std::env::consts::OS.to_owned(),
                    environment_id: environment_id.clone(),
                    revision: project_revision.clone(),
                    command_or_operation_ref: command_line.clone(),
                    evidence_ids: vec![evidence.evidence_id.clone()],
                    result: gate_result,
                    recorded_at: now_ms,
                };
                let _ = ledger.record_build_gate(&project_id, &request.task_id, &gate);
            }
        }
    }

    Ok(json!({
        "classification": outcome.classification.as_str(),
        "exitCode": outcome.exit_code,
        "durationMs": outcome.duration_ms,
        "artifacts": artifacts,
        "diagnostics": outcome.diagnostics,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_android::build::{ProcessOutput, ProcessRequest, ProcessRunError};
    use nirman_ipc::SCHEMA_VERSION;
    use serde_json::json;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct Fixture {
        root: PathBuf,
        workspace: PathBuf,
        snapshots: PathBuf,
        ledger: Ledger,
    }

    impl Fixture {
        fn new(label: &str) -> Self {
            let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
            let root = std::env::temp_dir().join(format!(
                "nirman-artifact-build-{label}-{}-{unique}",
                std::process::id()
            ));
            let workspace = root.join("workspace");
            let snapshots = root.join("snapshots");
            fs::create_dir_all(workspace.join("app")).expect("workspace");
            let ledger = Ledger::open_in_memory().expect("ledger");
            ledger
                .create_task("proj-1", "task-1", "artifact.build fixture")
                .expect("task");
            Self {
                root,
                workspace,
                snapshots,
                ledger,
            }
        }

        fn payload(&self, tasks: Value) -> Value {
            json!({
                "workspaceRoot": self.workspace.to_string_lossy(),
                "taskId": "task-1",
                "projectDir": self.workspace.join("app").to_string_lossy(),
                "gradleExecutable": self.workspace.join("gradlew.bat").to_string_lossy(),
                "tasks": tasks,
            })
        }

        fn envelope(&self, payload: Value) -> UICommandEnvelope {
            UICommandEnvelope {
                schema_version: SCHEMA_VERSION,
                installation_id: "test-install".to_owned(),
                user_scope: "test-user".to_owned(),
                project_scope: "proj-1".to_owned(),
                command_kind: "artifact.build".to_owned(),
                payload,
                expected_projection_revision: 0,
                idempotency_key: None,
                correlation_id: "corr-artifact-build".to_owned(),
                causation_id: None,
                sensitive_field_policy: "default".to_owned(),
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    /// Every durable event this command recorded, newest last.
    fn build_events(fixture: &Fixture) -> Vec<nirman_control_plane::EventRecord> {
        fixture
            .ledger
            .events_after("proj-1", 0)
            .expect("events")
            .into_iter()
            .filter(|event| event.event_type.starts_with("artifact.build."))
            .collect()
    }

    #[derive(Clone)]
    struct FakeRunner {
        output: Result<ProcessOutput, ProcessRunError>,
        requests: Arc<Mutex<Vec<ProcessRequest>>>,
    }

    impl FakeRunner {
        fn new(output: Result<ProcessOutput, ProcessRunError>) -> Self {
            Self {
                output,
                requests: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    impl ProcessRunner for FakeRunner {
        fn run(&self, request: &ProcessRequest) -> Result<ProcessOutput, ProcessRunError> {
            self.requests
                .lock()
                .expect("requests")
                .push(request.clone());
            self.output.clone()
        }
    }

    fn successful_output() -> ProcessOutput {
        ProcessOutput {
            exit_code: Some(0),
            stdout: "> Task :app:assembleDebug\nBUILD SUCCESSFUL in 2s".to_owned(),
            ..ProcessOutput::default()
        }
    }

    fn failed_output() -> ProcessOutput {
        ProcessOutput {
            exit_code: Some(1),
            stdout: "> Task :app:compileDebugKotlin FAILED".to_owned(),
            stderr: "FAILURE: Build failed with an exception.\n\n* What went wrong:\n\
                     Execution failed for task ':app:compileDebugKotlin'."
                .to_owned(),
            ..ProcessOutput::default()
        }
    }

    #[test]
    fn a_successful_build_returns_artifacts_and_records_durable_events() {
        let fixture = Fixture::new("success");
        let artifact_dir = fixture.workspace.join("app/build/outputs/apk/debug");
        fs::create_dir_all(&artifact_dir).expect("artifact dir");
        fs::write(artifact_dir.join("app-debug.apk"), b"apk-bytes").expect("artifact");

        let runner = FakeRunner::new(Ok(successful_output()));
        let requests = runner.requests.clone();
        let result = execute_with(
            &fixture.ledger,
            &fixture.envelope(fixture.payload(json!(["assembleDebug"]))),
            runner,
            &fixture.snapshots,
        )
        .expect("the build is served");

        assert_eq!(result["classification"], "SUCCESS");
        assert_eq!(result["exitCode"], 0);
        assert!(result["durationMs"].is_u64());
        assert_eq!(
            result["artifacts"][0]["path"],
            "app/build/outputs/apk/debug/app-debug.apk"
        );
        assert_eq!(result["artifacts"][0]["sha256"], sha256_hex(b"apk-bytes"));
        assert_eq!(result["artifacts"][0]["sizeBytes"], 9);
        assert_eq!(result["artifacts"][0]["kind"], "APK");
        assert!(result["diagnostics"].is_array());

        // The runner received one request: the supplied executable and tasks,
        // each as its own argument, in the resolved project directory.
        let requests = requests.lock().expect("requests");
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].program, fixture.workspace.join("gradlew.bat"));
        assert_eq!(
            requests[0].args,
            ["--console=plain", "--no-daemon", "assembleDebug"]
        );
        assert_eq!(
            requests[0].cwd,
            fs::canonicalize(fixture.workspace.join("app")).expect("project dir")
        );

        let events = fixture.ledger.events_after("proj-1", 0).expect("events");
        let started = events
            .iter()
            .find(|event| event.event_type == "artifact.build.started")
            .expect("started event");
        assert_eq!(started.task_id.as_deref(), Some("task-1"));
        assert_eq!(started.payload["tasks"], json!(["assembleDebug"]));
        assert_eq!(started.payload["projectDir"], "app");

        let completed = events
            .iter()
            .find(|event| event.event_type == "artifact.build.completed")
            .expect("completed event");
        assert_eq!(completed.task_id.as_deref(), Some("task-1"));
        assert_eq!(completed.payload["classification"], "SUCCESS");
        assert_eq!(completed.payload["exitCode"], 0);
        assert_eq!(
            completed.payload["artifacts"][0]["sha256"],
            sha256_hex(b"apk-bytes")
        );
        assert_eq!(completed.payload["artifacts"][0]["sizeBytes"], 9);
        assert!(completed.payload["diagnosticCount"].as_u64().is_some());
        assert!(completed.payload["durationMs"].as_u64().is_some());
    }

    #[test]
    fn a_failed_build_is_classified_and_recorded() {
        let fixture = Fixture::new("failure");
        let runner = FakeRunner::new(Ok(failed_output()));
        let result = execute_with(
            &fixture.ledger,
            &fixture.envelope(fixture.payload(json!(["assembleDebug"]))),
            runner,
            &fixture.snapshots,
        )
        .expect("a failed build is still an outcome");

        assert_eq!(result["classification"], "BUILD_FAILED");
        assert_eq!(result["exitCode"], 1);
        assert!(
            result["artifacts"]
                .as_array()
                .expect("artifacts")
                .is_empty()
        );
        assert!(
            !result["diagnostics"]
                .as_array()
                .expect("diagnostics")
                .is_empty()
        );

        let events = fixture.ledger.events_after("proj-1", 0).expect("events");
        let completed = events
            .iter()
            .find(|event| event.event_type == "artifact.build.completed")
            .expect("completed event");
        assert_eq!(completed.payload["classification"], "BUILD_FAILED");
        assert_eq!(completed.payload["exitCode"], 1);
        assert!(
            completed.payload["diagnosticCount"]
                .as_u64()
                .expect("diagnostic count")
                > 0
        );
    }

    #[test]
    fn an_executor_error_records_a_terminal_failure_after_started() {
        let fixture = Fixture::new("executor-error");
        // A spawn failure with `not_found` is a diagnosed UNAVAILABLE_TOOLCHAIN
        // outcome; any other runner error is an executor error.
        let runner = FakeRunner::new(Err(ProcessRunError::Io(
            "the pipe to the build process broke".to_owned(),
        )));
        let error = execute_with(
            &fixture.ledger,
            &fixture.envelope(fixture.payload(json!(["assembleDebug"]))),
            runner,
            &fixture.snapshots,
        )
        .expect_err("a runner failure is an error");
        assert!(matches!(error, ToolError::Io(_)), "unexpected: {error:?}");

        let events = build_events(&fixture);
        let types: Vec<&str> = events
            .iter()
            .map(|event| event.event_type.as_str())
            .collect();
        assert_eq!(types, ["artifact.build.started", "artifact.build.failed"]);
        let failed = &events[1];
        assert_eq!(failed.task_id.as_deref(), Some("task-1"));
        assert_eq!(failed.payload["classification"], "BUILD_ERROR");
        assert_eq!(failed.payload["stage"], "EXECUTION");
        assert_eq!(failed.payload["failureCode"], "BUILD_PROCESS_FAILED");
        assert_eq!(failed.payload["terminal"], json!(true));
    }

    #[test]
    fn an_invalid_gradle_task_records_a_terminal_failure_without_running() {
        let fixture = Fixture::new("invalid-task");
        let runner = FakeRunner::new(Ok(successful_output()));
        let requests = runner.requests.clone();
        let error = execute_with(
            &fixture.ledger,
            &fixture.envelope(fixture.payload(json!(["assemble Debug"]))),
            runner,
            &fixture.snapshots,
        )
        .expect_err("an invalid task name is rejected by the executor");
        assert!(
            matches!(
                error,
                ToolError::Invalid {
                    code: "BUILD_INVALID_TASK",
                    ..
                }
            ),
            "unexpected: {error:?}"
        );
        assert!(requests.lock().expect("requests").is_empty());

        let events = build_events(&fixture);
        let failed = events
            .iter()
            .find(|event| event.event_type == "artifact.build.failed")
            .expect("failed event");
        assert_eq!(failed.payload["stage"], "EXECUTION");
        assert_eq!(failed.payload["failureCode"], "BUILD_INVALID_TASK");
        assert!(
            !events
                .iter()
                .any(|event| event.event_type == "artifact.build.completed")
        );
    }

    #[test]
    fn payload_validation_rejects_missing_fields_and_non_string_tasks() {
        let fixture = Fixture::new("payload");

        let mut missing = fixture.payload(json!(["assembleDebug"]));
        missing
            .as_object_mut()
            .expect("object")
            .remove("workspaceRoot");
        let error = execute_with(
            &fixture.ledger,
            &fixture.envelope(missing),
            FakeRunner::new(Ok(successful_output())),
            &fixture.snapshots,
        )
        .expect_err("a missing workspace is rejected");
        assert!(
            matches!(
                error,
                ToolError::Invalid {
                    code: "INVALID_ARGS",
                    ..
                }
            ),
            "unexpected error: {error:?}"
        );

        let error = execute_with(
            &fixture.ledger,
            &fixture.envelope(fixture.payload(json!(["assembleDebug", 7]))),
            FakeRunner::new(Ok(successful_output())),
            &fixture.snapshots,
        )
        .expect_err("a non-string task is rejected");
        assert!(
            matches!(
                error,
                ToolError::Invalid {
                    code: "INVALID_ARGS",
                    ..
                }
            ),
            "unexpected error: {error:?}"
        );

        let error = execute_with(
            &fixture.ledger,
            &fixture.envelope(fixture.payload(json!([]))),
            FakeRunner::new(Ok(successful_output())),
            &fixture.snapshots,
        )
        .expect_err("an empty task list is rejected");
        assert!(
            matches!(
                error,
                ToolError::Invalid {
                    code: "INVALID_ARGS",
                    ..
                }
            ),
            "unexpected error: {error:?}"
        );

        // Nothing ran, so no build event was recorded.
        assert!(build_events(&fixture).is_empty());
    }

    #[test]
    fn a_project_directory_outside_the_workspace_is_rejected() {
        let fixture = Fixture::new("outside");
        let mut payload = fixture.payload(json!(["assembleDebug"]));
        payload["projectDir"] = json!(fixture.snapshots.to_string_lossy());

        let error = execute_with(
            &fixture.ledger,
            &fixture.envelope(payload),
            FakeRunner::new(Ok(successful_output())),
            &fixture.snapshots,
        )
        .expect_err("an escaping project directory is rejected");
        assert!(
            matches!(
                error,
                ToolError::Invalid {
                    code: "PATH_OUTSIDE_WORKSPACE",
                    ..
                }
            ),
            "unexpected error: {error:?}"
        );
        assert!(build_events(&fixture).is_empty());
    }

    #[test]
    fn a_gradle_executable_outside_the_workspace_is_denied_by_policy() {
        let fixture = Fixture::new("policy");
        let mut payload = fixture.payload(json!(["assembleDebug"]));
        payload["gradleExecutable"] = json!(fixture.snapshots.join("gradle.bat").to_string_lossy());

        let error = execute_with(
            &fixture.ledger,
            &fixture.envelope(payload),
            FakeRunner::new(Ok(successful_output())),
            &fixture.snapshots,
        )
        .expect_err("the policy refuses an executable outside the workspace");
        assert!(
            matches!(
                error,
                ToolError::Denied {
                    code: "POLICY_DENIED",
                    ..
                }
            ),
            "unexpected error: {error:?}"
        );
        assert!(build_events(&fixture).is_empty());
    }

    /// The real Gradle project and distribution on this machine, exercised
    /// only when explicitly requested (it downloads dependencies and needs the
    /// Android SDK).
    #[test]
    #[ignore = "requires the local Gradle smoke project and Android SDK"]
    fn real_gradle_smoke_build() {
        let root = PathBuf::from(r"C:\Users\pavan\AppData\Local\Temp\nirman-gradle-smoke");
        let project = root.join("project");
        let gradle = root.join("dist/gradle-8.13/bin/gradle.bat");
        if !project.is_dir() || !gradle.is_file() {
            return;
        }
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger
            .create_task("smoke", "task-smoke", "gradle smoke")
            .expect("task");
        let snapshots =
            std::env::temp_dir().join(format!("nirman-gradle-snapshots-{}", std::process::id()));
        let envelope = UICommandEnvelope {
            schema_version: SCHEMA_VERSION,
            installation_id: "smoke-install".to_owned(),
            user_scope: "smoke-user".to_owned(),
            project_scope: "smoke".to_owned(),
            command_kind: "artifact.build".to_owned(),
            payload: json!({
                "workspaceRoot": root.to_string_lossy(),
                "taskId": "task-smoke",
                "projectDir": project.to_string_lossy(),
                "gradleExecutable": gradle.to_string_lossy(),
                "tasks": ["assembleDebug"],
            }),
            expected_projection_revision: 0,
            idempotency_key: None,
            correlation_id: "corr-smoke".to_owned(),
            causation_id: None,
            sensitive_field_policy: "default".to_owned(),
        };
        let result = execute_with(
            &ledger,
            &envelope,
            nirman_android::build::StdProcessRunner,
            &snapshots,
        )
        .expect("the real build runs");
        assert_eq!(result["classification"], "SUCCESS", "{result}");
    }
}
