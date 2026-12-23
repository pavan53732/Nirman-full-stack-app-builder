//! Cross-process durable flows, end to end: known-good checkpoint restore with
//! its evidence chain (TA §18; BS §11.5), an Action Center approval round trip
//! (BS §26.13, §76.1), and a worker claim/handoff/step sequence hosted by the
//! supervisor's real worker transport (TA §3.5, §57.11).
//!
//! The state is seeded through the real `nirman-control-plane` ledger, the
//! supervisor is a real `NirmanSupervisor.exe` process driven over its real
//! named pipe, and the durable outcome is read back from the same ledger — so
//! each assertion spans a process boundary.

#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nirman_control_plane::{
    ApprovalChoice, ApprovalContext, ApprovalRequest, CheckpointManager, KnownGoodEvidence, Ledger,
    LedgerError, TaskScheduler,
};
use nirman_policy::{ApprovalBinding, ApprovalIdentity, PolicyOutcome, RiskClass};
use nirman_supervisor::win32_pipe;
use serde_json::{Value, json};

// --- harness ---------------------------------------------------------------

/// One real supervisor process.
struct Supervisor {
    child: Child,
}

impl Supervisor {
    fn spawn(db: &Path, local_app_data: &Path) -> (Self, Value) {
        std::fs::create_dir_all(local_app_data).expect("local app data");
        let child = Command::new(env!("CARGO_BIN_EXE_NirmanSupervisor"))
            .arg("--db")
            .arg(db)
            .env("LOCALAPPDATA", local_app_data)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the supervisor starts");
        let record = wait_for_record(local_app_data);
        (Self { child }, record)
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn wait_for_record(local_app_data: &Path) -> Value {
    let path = local_app_data
        .join("Nirman")
        .join("supervisor-discovery.json");
    for _ in 0..300 {
        if let Ok(body) = std::fs::read(&path)
            && let Ok(value) = serde_json::from_slice::<Value>(&body)
        {
            return value;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the supervisor did not publish its discovery record");
}

fn temp_root(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("nirman-e2e-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("scratch root");
    root
}

/// One handshaken `SupervisorConnection` over the real pipe.
struct Session {
    reader: tokio::io::BufReader<tokio::net::windows::named_pipe::NamedPipeClient>,
    installation_id: String,
    project: String,
}

impl Session {
    async fn open(record: &Value, project: &str) -> Self {
        use tokio::net::windows::named_pipe::ClientOptions;
        let name = record["pipeName"]
            .as_str()
            .expect("the record names a pipe");
        let path = win32_pipe::pipe_path(name);
        let mut client = None;
        for _ in 0..200 {
            match ClientOptions::new().open(&path) {
                Ok(opened) => {
                    client = Some(opened);
                    break;
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
        let mut session = Self {
            reader: tokio::io::BufReader::new(client.expect("the pipe accepts a connection")),
            installation_id: record["installationId"]
                .as_str()
                .expect("the installation identity")
                .to_owned(),
            project: project.to_owned(),
        };
        let welcome = session
            .exchange(json!({
                "messageKind": "SUPERVISOR_HANDSHAKE",
                "protocolVersion": 1,
                "installationIdentity": session.installation_id,
                "uiInstanceId": "ui-e2e",
                "authenticatedUserScope": "e2e-user",
                "projectScope": project,
                "lastEventSequence": 0,
            }))
            .await;
        assert_eq!(welcome["messageKind"], "SUPERVISOR_WELCOME", "{welcome}");
        session
    }

    /// Open the project, so later commands are admitted on the bound scope.
    async fn open_project(&mut self) -> Value {
        self.send("project.open", json!({})).await
    }

    async fn send(&mut self, kind: &str, payload: Value) -> Value {
        self.exchange(json!({
            "schemaVersion": 1,
            "installationId": self.installation_id,
            "userScope": "e2e-user",
            "projectScope": self.project,
            "commandKind": kind,
            "payload": payload,
            "expectedProjectionRevision": 0,
            "idempotencyKey": null,
            "correlationId": format!("corr-{kind}"),
            "causationId": null,
            "sensitiveFieldPolicy": "default",
        }))
        .await
    }

    async fn exchange(&mut self, message: Value) -> Value {
        use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};
        let mut line = serde_json::to_string(&message).expect("message serializes");
        line.push('\n');
        let client = self.reader.get_mut();
        client.write_all(line.as_bytes()).await.expect("write");
        client.flush().await.expect("flush");
        let mut reply = String::new();
        tokio::time::timeout(Duration::from_secs(60), self.reader.read_line(&mut reply))
            .await
            .expect("the supervisor answers within the deadline")
            .expect("read");
        assert!(!reply.is_empty(), "the supervisor closed the connection");
        serde_json::from_str(&reply).expect("the reply is JSON")
    }
}

/// A served response, or a panic naming the refusal.
fn served<'a>(response: &'a Value, what: &str) -> &'a Value {
    assert_eq!(
        response["status"], "COMPLETED",
        "{what} must be served, not refused: {response}"
    );
    response
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

// --- known-good checkpoint and its evidence chain ---------------------------

/// BS §11.5 / TA §18: a checkpoint is promoted to known-good only by evidence
/// bound to its own revision and fingerprint, the restore restores exactly that
/// checkpoint and invalidates the newer ones, and the durable
/// `checkpoint_restored` event is what a restarted supervisor replays.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_known_good_checkpoint_with_bound_evidence_restores_and_a_bare_claim_is_refused() {
    const PROJECT: &str = "project-ck";
    const TASK: &str = "task-ck";
    let root = temp_root("checkpoint");
    let db = root.join("state.db");
    let local_app_data = root.join("localappdata");

    let (known_good_id, newer_id) = {
        let ledger = Ledger::open(&db).expect("ledger");
        ledger
            .record_event(
                PROJECT,
                "project.opened",
                None,
                json!({ "projectId": PROJECT }),
            )
            .expect("project opens");
        ledger
            .create_task(PROJECT, TASK, "capture a known-good checkpoint")
            .expect("task");
        let manager = CheckpointManager::new(&ledger);

        let first = manager
            .capture_file_checkpoint(
                PROJECT,
                TASK,
                &["app/src/main/kotlin/MainActivity.kt".to_owned()],
                &["sha256:main-v1".to_owned()],
                Some("revision-1"),
                "compiles and launches",
            )
            .expect("a file checkpoint");
        let stored = ledger
            .checkpoints_for_task(TASK)
            .expect("checkpoints")
            .into_iter()
            .find(|record| record.checkpoint_id == first.checkpoint_id)
            .expect("the checkpoint is durable");
        let fingerprint = stored.source_fingerprint.clone();

        // A known-good claim without evidence is refused, and nothing is
        // promoted: the claim is not recorded as a weaker truth.
        let bare = manager.mark_known_good(
            &first.checkpoint_id,
            &KnownGoodEvidence {
                validation_snapshot_id: "validation-1".to_owned(),
                evidence_ids: Vec::new(),
                revision_reference: "revision-1".to_owned(),
                source_fingerprint: fingerprint.clone(),
            },
        );
        assert!(
            matches!(
                bare,
                Err(LedgerError::CheckpointKnownGoodWithoutEvidence { .. })
            ),
            "a claim naming no evidence is refused: {bare:?}"
        );
        assert!(
            manager
                .last_known_good(TASK)
                .expect("last known good")
                .is_none(),
            "a refused claim promotes nothing"
        );

        // Evidence recorded against another revision does not bind either.
        let wrong_revision = manager.mark_known_good(
            &first.checkpoint_id,
            &KnownGoodEvidence {
                validation_snapshot_id: "validation-1".to_owned(),
                evidence_ids: vec!["evidence-1".to_owned()],
                revision_reference: "revision-elsewhere".to_owned(),
                source_fingerprint: fingerprint.clone(),
            },
        );
        assert!(
            matches!(
                wrong_revision,
                Err(LedgerError::CheckpointKnownGoodWithoutEvidence { .. })
            ),
            "evidence bound to another revision is refused: {wrong_revision:?}"
        );

        let marked = manager
            .mark_known_good(
                &first.checkpoint_id,
                &KnownGoodEvidence {
                    validation_snapshot_id: "validation-1".to_owned(),
                    evidence_ids: vec!["evidence-1".to_owned()],
                    revision_reference: "revision-1".to_owned(),
                    source_fingerprint: fingerprint,
                },
            )
            .expect("evidence bound to the checkpoint promotes it");
        assert!(
            marked.known_good,
            "the checkpoint is known-good: {marked:?}"
        );

        // A newer capture must be invalidated by the restore.
        let second = manager
            .capture_file_checkpoint(
                PROJECT,
                TASK,
                &["app/src/main/kotlin/MainActivity.kt".to_owned()],
                &["sha256:main-v2".to_owned()],
                Some("revision-2"),
                "a later candidate",
            )
            .expect("a second checkpoint");

        let restored = manager
            .restore_last_known_good(TASK)
            .expect("the restore runs")
            .expect("a known-good checkpoint exists to restore");
        assert_eq!(
            restored.checkpoint_id, first.checkpoint_id,
            "the newest known-good VALID checkpoint is the restore target"
        );
        let after = ledger.checkpoints_for_task(TASK).expect("checkpoints");
        let newer = after
            .iter()
            .find(|record| record.checkpoint_id == second.checkpoint_id)
            .expect("the newer checkpoint is durable");
        assert_ne!(
            newer.validity, "VALID",
            "a restore invalidates every newer checkpoint of the task: {newer:?}"
        );
        (first.checkpoint_id, second.checkpoint_id)
    };

    // The restore is visible across the process boundary: a supervisor that
    // starts afterwards replays the durable event it committed.
    let (supervisor, record) = Supervisor::spawn(&db, &local_app_data);
    let mut session = Session::open(&record, PROJECT).await;
    session.open_project().await;
    let replay = session
        .send("connection.reconnect", json!({ "afterSequence": 0 }))
        .await;
    let events = replay["resultRefOptional"]["events"]
        .as_array()
        .expect("the replay carries events");
    let restored_event = events
        .iter()
        .find(|event| {
            event["eventType"]
                .as_str()
                .is_some_and(|kind| kind.contains("checkpoint_restored"))
        })
        .unwrap_or_else(|| panic!("the restore event is durable: {replay}"));
    println!("replayed restore event: {restored_event}");
    assert_eq!(
        restored_event["payload"]["checkpointId"].as_str(),
        Some(known_good_id.as_str()),
        "the replayed event names the restored checkpoint"
    );
    assert!(
        !events.iter().any(|event| {
            event["eventType"]
                .as_str()
                .is_some_and(|kind| kind.contains("checkpoint_restored"))
                && event["payload"]["checkpointId"].as_str() == Some(newer_id.as_str())
        }),
        "the invalidated candidate was never restored"
    );

    drop(supervisor);
    let _ = std::fs::remove_dir_all(&root);
}

// --- Action Center approval round trip --------------------------------------

/// BS §26.13 / §76.1: `decision.resolve` over the pipe answers exactly the
/// pending request it was raised for, commits one grant, and a second answer is
/// a typed refusal. The grant authorizes once and is spent once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_approval_is_granted_once_over_the_pipe_and_a_second_use_is_refused() {
    const PROJECT: &str = "project-ap";
    const TASK: &str = "task-ap";
    let root = temp_root("approval");
    let db = root.join("state.db");
    let local_app_data = root.join("localappdata");

    let (request, bound_action_hash) = {
        let ledger = Ledger::open(&db).expect("ledger");
        ledger
            .record_event(
                PROJECT,
                "project.opened",
                None,
                json!({ "projectId": PROJECT }),
            )
            .expect("project opens");
        ledger
            .create_task(PROJECT, TASK, "run a destructive step")
            .expect("task");
        let revision = ledger.task(TASK).expect("task").expect("present").revision;

        let identity = ApprovalIdentity::new(TASK, "approval-1", "workspace-1", revision, 1);
        let binding = ApprovalBinding {
            action: "delete app/build".to_owned(),
            worker_role: "UI Worker".to_owned(),
            workspace_id: "workspace-1".to_owned(),
            path_or_destination: Some("app/build".to_owned()),
            policy_rule: "POLICY.DESTRUCTIVE.DELETE".to_owned(),
        };
        let request = ApprovalRequest {
            request_id: identity.request_id.clone(),
            task_id: TASK.to_owned(),
            binding,
            task_revision: revision,
            policy_revision: 1,
            risk_class: RiskClass::HARD_GATED,
            risk_explanation: "deleting build output is destructive".to_owned(),
            requested_data: vec!["app/build".to_owned()],
            predicted_side_effect: "the build output is removed".to_owned(),
            choices: ApprovalChoice::ALL.to_vec(),
            policy_outcome: PolicyOutcome::Ask,
        };
        let bound_action_hash = request.binding.fingerprint();
        let kept = request.clone();
        let record = ledger
            .request_approval(&nirman_control_plane::ApprovalRequestInput {
                project_id: PROJECT.to_owned(),
                request,
                operation: "WriteFile".to_owned(),
                policy_reason: "the action writes a protected path".to_owned(),
                owning_authority: "PolicyAuthority".to_owned(),
                session_id: None,
                policy_context_ref: None,
                credential_reference: None,
                projection_revision: 0,
                expiry_seconds: 900,
                created_at: now_epoch(),
            })
            .expect("the approval request is durable");
        assert_eq!(record.state.as_str(), "PENDING");
        (kept, bound_action_hash)
    };

    let (supervisor, discovery) = Supervisor::spawn(&db, &local_app_data);
    let mut session = Session::open(&discovery, PROJECT).await;
    session.open_project().await;

    let resolution = json!({
        "requestId": "approval-1",
        "boundActionHash": bound_action_hash,
        "projectionRevision": 0,
        "choice": "APPROVE_ONCE",
    });
    let granted = session.send("decision.resolve", resolution.clone()).await;
    println!("decision.resolve: {granted}");
    served(&granted, "decision.resolve");
    assert_eq!(granted["resultRefOptional"]["approval"]["state"], "GRANTED");
    let grant_id = granted["resultRefOptional"]["grant"]["grantId"]
        .as_str()
        .expect("the answer produced a grant")
        .to_owned();
    println!("grant: {grant_id}");

    // The identical answer is idempotently replayed: it names the same grant
    // and commits nothing new.
    let replay = session.send("decision.resolve", resolution).await;
    println!("replayed decision.resolve: {replay}");
    served(&replay, "a replayed decision.resolve");
    assert_eq!(
        replay["resultRefOptional"]["decision"]["replayed"], true,
        "{replay}"
    );
    assert_eq!(
        replay["resultRefOptional"]["grant"]["grantId"], grant_id,
        "the replay names the same grant, never a second one: {replay}"
    );

    // A different answer to the answered request is a typed refusal.
    let conflicting = session
        .send(
            "decision.resolve",
            json!({
                "requestId": "approval-1",
                "boundActionHash": bound_action_hash,
                "projectionRevision": 0,
                "choice": "DENY_ONCE",
            }),
        )
        .await;
    println!("conflicting decision.resolve: {conflicting}");
    assert_eq!(conflicting["code"], "INVALID_TRANSITION", "{conflicting}");
    assert!(
        conflicting["safeMessage"]
            .as_str()
            .is_some_and(|message| message.contains("already GRANTED")),
        "an answered request is refused instead of re-answered: {conflicting}"
    );

    // The grant is honoured once and refused the second time.
    {
        let ledger = Ledger::open(&db).expect("a second ledger handle");
        let context = ApprovalContext {
            action_fingerprint: bound_action_hash.clone(),
            task_revision: request.task_revision,
            policy_revision: request.policy_revision,
        };
        assert_eq!(
            context.action_fingerprint,
            request.binding.fingerprint(),
            "the bound action is the one that was answered"
        );
        let grants = ledger
            .approval_grants("approval-1")
            .expect("the grants are durable");
        assert_eq!(
            grants.len(),
            1,
            "one answer commits exactly one grant: {grants:?}"
        );
        let grant = ledger
            .approval_grant(&grant_id)
            .expect("the grant is durable")
            .expect("the grant exists");
        assert_eq!(
            grant.scope.as_str().to_ascii_uppercase(),
            "ONCE",
            "APPROVE_ONCE grants once"
        );
        assert!(grant.consumed_at.is_none(), "the grant starts unspent");
        assert!(
            ledger
                .approval_authorizes(&request, None, now_epoch())
                .expect("the authorization check runs"),
            "the recorded grant authorizes the bound action"
        );
        assert!(
            ledger
                .consume_approval_grant(&grant_id, now_epoch())
                .expect("the grant is spent"),
            "the first use of the grant is honoured"
        );
        assert!(
            !ledger
                .consume_approval_grant(&grant_id, now_epoch())
                .expect("the second spend is checked"),
            "the second use of the same grant is refused"
        );
        assert!(
            !ledger
                .approval_authorizes(&request, None, now_epoch())
                .expect("the authorization check runs"),
            "a spent grant no longer authorizes the action"
        );
    }

    drop(supervisor);
    let _ = std::fs::remove_dir_all(&root);
}

// --- worker round trip ------------------------------------------------------

/// TA §57.11: the worker pipe carries the user ACE and, when the lease declares
/// a per-lease AppContainer, exactly one more; then a real `NirmanWorker.exe`
/// completes the handshake against it, and the worker-coordination commands
/// serve a claim/handoff/step sequence through the supervisor pipe.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_worker_pipe_carries_two_aces_and_a_claim_handoff_step_sequence_is_served() {
    const PROJECT: &str = "project-wk";
    const TASK: &str = "task-wk";
    const RUN: &str = "run-wk";
    let user_sid = win32_pipe::current_user_sid().expect("the user SID resolves");
    let container = "S-1-15-2-1860-3060-4100-2245-2696-310-1745-3060";

    // The worker pipe DACL, read back from the kernel.
    let two_ace_name = format!("nirman-e2e-worker-two-ace-{}", std::process::id());
    let two_ace = win32_pipe::create_worker_pipe(&two_ace_name, Some(container), true)
        .expect("a worker pipe");
    let two_ace_dacl = win32_pipe::pipe_dacl_sddl(&two_ace).expect("the DACL reads back");
    println!("worker pipe DACL with a container: {two_ace_dacl}");
    assert_eq!(two_ace_dacl.matches("(A;;").count(), 2, "{two_ace_dacl}");
    assert!(
        two_ace_dacl.contains(&format!(";;;{user_sid})")),
        "{two_ace_dacl}"
    );
    assert!(
        two_ace_dacl.contains(&format!(";;;{container})")),
        "{two_ace_dacl}"
    );
    assert!(
        !two_ace_dacl.contains(";;;S-1-15-2-1)"),
        "no ALL APPLICATION PACKAGES: {two_ace_dacl}"
    );
    drop(two_ace);

    let one_ace_name = format!("nirman-e2e-worker-one-ace-{}", std::process::id());
    let one_ace = win32_pipe::create_worker_pipe(&one_ace_name, None, true).expect("a worker pipe");
    let one_ace_dacl = win32_pipe::pipe_dacl_sddl(&one_ace).expect("the DACL reads back");
    println!("worker pipe DACL without a container: {one_ace_dacl}");
    assert_eq!(one_ace_dacl.matches("(A;;").count(), 1, "{one_ace_dacl}");
    assert!(
        one_ace_dacl.contains(&format!(";;;{user_sid})")),
        "{one_ace_dacl}"
    );
    drop(one_ace);

    // The durable attempt the coordination commands are checked against.
    let root = temp_root("worker");
    let db = root.join("state.db");
    let local_app_data = root.join("localappdata");
    let lease = {
        let ledger = Ledger::open(&db).expect("ledger");
        ledger
            .record_event(
                PROJECT,
                "project.opened",
                None,
                json!({ "projectId": PROJECT }),
            )
            .expect("project opens");
        ledger
            .create_task(PROJECT, TASK, "implement the notes list")
            .expect("task");
        let claim = TaskScheduler::new(&ledger)
            .claim(TASK, RUN)
            .expect("the claim runs")
            .expect("the queued task is claimed");
        assert_eq!(claim.worker_id, RUN);
        ledger
            .persist_worker_launch_intent(&nirman_control_plane::WorkerLaunchIntentRecord {
                worker_run_id: RUN.to_owned(),
                task_id: TASK.to_owned(),
                node_id: "node-1".to_owned(),
                workspace: "C:/workspace".to_owned(),
                role: "UI Worker".to_owned(),
                execution_profile: "AUTONOMOUS_BUILD".to_owned(),
                model_profile_id: "profile-1".to_owned(),
                pipe_name: format!(r"\\.\pipe\nirman-{RUN}"),
                executable_path: r"C:\Nirman\NirmanWorker.exe".to_owned(),
                executable_version: "1.0.0".to_owned(),
                lease_duration_seconds: 3600,
                resource_snapshot: None,
            })
            .expect("the launch intent is durable")
    };
    {
        let ledger = Ledger::open(&db).expect("ledger");
        ledger
            .create_task(PROJECT, "task-claim", "claim me")
            .expect("a second task");
    }

    let (supervisor, discovery) = Supervisor::spawn(&db, &local_app_data);
    let mut session = Session::open(&discovery, PROJECT).await;
    session.open_project().await;

    // claim
    let claim = session
        .send(
            "worker.task.claim",
            json!({ "taskId": "task-claim", "workerId": RUN }),
        )
        .await;
    println!("worker.task.claim: {claim}");
    served(&claim, "worker.task.claim");
    assert_eq!(claim["resultRefOptional"]["claimed"], true, "{claim}");

    // handoff
    let ledger = Ledger::open(&db).expect("ledger for durable facts");
    let task_revision = ledger.task(TASK).expect("task").expect("present").revision;
    let head = ledger
        .projection_revision(PROJECT)
        .expect("projection revision");
    let handoff = session
        .send(
            "worker.handoff.submit",
            json!({
                "handoffId": "handoff-1",
                "taskId": TASK,
                "workerRunId": RUN,
                "leaseEpoch": lease.lease_epoch,
                "taskRevision": task_revision,
                "evidenceWatermark": head,
                "summary": "added the notes list screen",
                "filesInspected": ["app/src/main/kotlin/MainActivity.kt"],
                "filesChanged": ["app/src/main/kotlin/NotesList.kt"],
                "testsCompleted": ["NotesListTest"],
                "evidenceRefs": ["evidence-1"],
                "confidence": 0.8,
                "recommendedNextAction": "run the emulator scenario suite",
            }),
        )
        .await;
    println!("worker.handoff.submit: {handoff}");
    served(&handoff, "worker.handoff.submit");
    assert_eq!(
        handoff["resultRefOptional"]["state"], "SUBMITTED",
        "{handoff}"
    );

    // step
    let step = session
        .send(
            "worker.step",
            json!({
                "taskId": TASK,
                "workerRunId": RUN,
                "leaseEpoch": lease.lease_epoch,
                "stage": "IMPLEMENT",
                "capability": "READ",
                "evidenceRefs": ["evidence-1"],
            }),
        )
        .await;
    println!("worker.step: {step}");
    served(&step, "worker.step");
    assert_eq!(
        step["resultRefOptional"]["step"]["workerRunId"], RUN,
        "{step}"
    );
    drop(ledger);

    // acknowledge
    let acknowledged = session
        .send(
            "worker.handoff.acknowledge",
            json!({
                "handoffId": "handoff-1",
                "decision": "ACCEPTED",
                "acknowledgedBy": "orchestrator",
            }),
        )
        .await;
    println!("worker.handoff.acknowledge: {acknowledged}");
    served(&acknowledged, "worker.handoff.acknowledge");
    assert_eq!(
        acknowledged["resultRefOptional"]["handoff"]["acknowledgement"]["decision"], "ACCEPTED",
        "{acknowledged}"
    );

    // A stale epoch is refused, never re-anchored.
    let stale = session
        .send(
            "worker.step",
            json!({
                "taskId": TASK,
                "workerRunId": RUN,
                "leaseEpoch": lease.lease_epoch + 40,
                "stage": "IMPLEMENT",
                "capability": "READ",
            }),
        )
        .await;
    println!("worker.step at a fenced epoch: {stale}");
    assert!(
        stale["code"].as_str().is_some(),
        "a stale epoch is a typed refusal: {stale}"
    );

    drop(supervisor);

    // The real worker binary, hosted by the supervisor's transport over a
    // two-ACE worker pipe.
    real_worker_round_trip(container).await;
    let _ = std::fs::remove_dir_all(&root);
}

/// Drive a real `NirmanWorker.exe` through the supervisor's worker transport.
async fn real_worker_round_trip(container_sid: &str) {
    use nirman_kernel::{WorkerExecutableIdentity, WorkerLaunchIntent, WorkerRuntime};
    use nirman_supervisor::worker_host::WorkerHostTransport;
    use nirman_worker_ipc::{
        SupervisorMessage, SupervisorToWorkerKind, WorkerLimits, WorkerToSupervisorKind,
    };

    let Some(executable) = worker_executable() else {
        eprintln!(
            "skipping the worker-process half: target/debug/NirmanWorker.exe is not built; \
             run `cargo build -p nirman-worker` first"
        );
        return;
    };
    let unique = format!("{}-{}", std::process::id(), now_epoch());
    let intent = WorkerLaunchIntent {
        worker_run_id: format!("worker-run-{unique}"),
        lease_id: format!("lease-{unique}"),
        attempt_id: "attempt-1".to_owned(),
        role: "IMPLEMENTATION_WORKER".to_owned(),
        execution_profile: "workspace-write".to_owned(),
        model_profile_id: "profile-test".to_owned(),
        limits: WorkerLimits::default(),
        pipe_name: format!("nirman-e2e-worker-{unique}"),
        executable: WorkerExecutableIdentity::new(executable.to_string_lossy(), "e2e"),
    };
    let mut runtime = WorkerRuntime::new(
        WorkerHostTransport::new().with_worker_container_sid(Some(container_sid.to_owned())),
    );
    runtime
        .spawn(intent.clone(), now_epoch())
        .expect("the worker spawns");
    let hello = wait_for(&mut runtime, |message| {
        message.kind == WorkerToSupervisorKind::Hello
    })
    .expect("the worker presents HELLO");
    let handshake = runtime
        .handshake(&hello, now_epoch())
        .expect("the handshake is admitted");
    assert_eq!(handshake.lease_id, intent.lease_id);
    println!(
        "worker process handshake admitted for lease {}",
        handshake.lease_id
    );

    let cancel = SupervisorMessage::with_payload(
        SupervisorToWorkerKind::Cancel,
        &json!({ "correlationId": "corr-e2e" }),
    )
    .expect("the cancel message encodes");
    runtime
        .send(&cancel, now_epoch())
        .expect("the cancel is delivered");
    let answered = wait_for(&mut runtime, |message| {
        matches!(
            message.kind,
            WorkerToSupervisorKind::CancelAck | WorkerToSupervisorKind::Heartbeat
        )
    });
    assert!(
        answered.is_some(),
        "the worker answered CANCEL or heartbeated"
    );

    runtime
        .send(
            &SupervisorMessage::new(SupervisorToWorkerKind::Close),
            now_epoch(),
        )
        .expect("CLOSE is delivered");
    if !runtime.is_ended() {
        runtime
            .terminate("CLOSE", None, now_epoch())
            .expect("the worker terminates");
    }
    runtime.transport_mut().join_thread();
    println!(
        "worker process exit code: {:?}",
        runtime.transport().exit_code()
    );
    assert!(
        runtime.transport().exit_code().is_some(),
        "the worker process exited"
    );
}

/// The worker image the workspace build placed beside the test executable.
fn worker_executable() -> Option<PathBuf> {
    let test_executable = std::env::current_exe().ok()?;
    let debug_directory = test_executable.parent()?.parent()?;
    let candidate = debug_directory.join("NirmanWorker.exe");
    candidate.is_file().then_some(candidate)
}

/// Receive until one message satisfies `predicate`, or the window closes.
fn wait_for(
    runtime: &mut nirman_kernel::WorkerRuntime<nirman_supervisor::worker_host::WorkerHostTransport>,
    predicate: impl Fn(&nirman_worker_ipc::WorkerMessage) -> bool,
) -> Option<nirman_worker_ipc::WorkerMessage> {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while std::time::Instant::now() < deadline {
        match runtime.receive(now_epoch() * 1000) {
            Ok(Some(message)) if predicate(&message) => return Some(message),
            Ok(_) => {}
            Err(error) => panic!("worker receive failed: {error}"),
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}
