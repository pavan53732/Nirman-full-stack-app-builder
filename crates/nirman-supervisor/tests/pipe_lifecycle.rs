//! M2 exit gate, end to end: a real `NirmanSupervisor.exe` process accepts
//! commands over its named pipe, persists a task, is killed, restarts from the
//! same ledger, and replays the durable state.
//!
//! The test spawns the built binary, so it exercises the real transport, the
//! real SQLite file, and the real restart path.

#![cfg(windows)]

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Duration;

struct Supervisor {
    child: Child,
}

impl Supervisor {
    /// Start the supervisor and discover its pipe from the per-user record.
    ///
    /// TA §57.3: the pipe name is never supplied on the command line, so the
    /// test reads the discovery record the supervisor publishes.
    fn spawn(db: &PathBuf) -> (Self, String) {
        let local_app_data = db.with_extension("localappdata");
        let _ = std::fs::create_dir_all(&local_app_data);
        let record = local_app_data
            .join("Nirman")
            .join("supervisor-discovery.json");
        // A killed supervisor or an earlier run that reused this process id can
        // leave a stale discovery record naming a dead pipe. Keep it in place:
        // wait_for_pipe must skip it until the freshly spawned supervisor
        // publishes its own record, the same state a real restart starts from.
        let previous = std::fs::read(&record).ok();
        let child = Command::new(env!("CARGO_BIN_EXE_NirmanSupervisor"))
            .arg("--db")
            .arg(db)
            .env("LOCALAPPDATA", &local_app_data)
            .spawn()
            .expect("supervisor starts");
        let pipe = wait_for_pipe(&local_app_data, previous.as_deref());
        (Self { child }, pipe)
    }

    fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Read the pipe name from the supervisor's per-user discovery record.
///
/// `previous` is the record bytes that were already on disk before this
/// supervisor was launched; a pre-existing record names a pipe that may belong
/// to a crashed instance, so only a record that replaced it is returned.
fn wait_for_pipe(local_app_data: &Path, previous: Option<&[u8]>) -> String {
    let record = local_app_data
        .join("Nirman")
        .join("supervisor-discovery.json");
    for _ in 0..200 {
        if let Ok(body) = std::fs::read(&record)
            && previous != Some(body.as_slice())
            && let Ok(value) = serde_json::from_slice::<serde_json::Value>(&body)
            && let Some(pipe) = value.get("pipeName").and_then(|value| value.as_str())
        {
            return pipe.to_owned();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the supervisor did not publish its discovery record");
}

async fn request(pipe: &str, command: Value) -> Value {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::windows::named_pipe::ClientOptions;

    let path = format!(r"\\.\pipe\{pipe}");
    let mut client = None;
    for _ in 0..200 {
        match ClientOptions::new().open(&path) {
            Ok(stream) => {
                client = Some(stream);
                break;
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
    let mut client = client.expect("the supervisor pipe accepts a connection");

    let mut line = serde_json::to_string(&command).expect("command serializes");
    line.push('\n');
    client.write_all(line.as_bytes()).await.expect("write");
    client.flush().await.expect("flush");

    let mut reader = BufReader::new(client);
    let mut response = String::new();
    reader.read_line(&mut response).await.expect("read");
    serde_json::from_str(&response).expect("response is JSON")
}

fn envelope(kind: &str, project: &str, payload: Value, key: Option<&str>) -> Value {
    json!({
        "schemaVersion": 1,
        "installationId": "test-install",
        "userScope": "test-user",
        "projectScope": project,
        "commandKind": kind,
        "payload": payload,
        "expectedProjectionRevision": 0,
        "idempotencyKey": key,
        "correlationId": format!("corr-{kind}"),
        "causationId": null,
        "sensitiveFieldPolicy": "default"
    })
}

fn temp_db(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("nirman-m2-pipe");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{tag}-{}.db", std::process::id()));
    // A reused process id can inherit database sidecars and the discovery
    // state from an earlier run; each test starts from a clean slate.
    cleanup(&path);
    path
}

fn cleanup(db: &Path) {
    let _ = std::fs::remove_file(db);
    let _ = std::fs::remove_file(db.with_extension("db-wal"));
    let _ = std::fs::remove_file(db.with_extension("db-shm"));
    let _ = std::fs::remove_dir_all(db.with_extension("localappdata"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_task_survives_a_supervisor_restart_and_replays_its_events() {
    let db = temp_db("restart");

    let (mut supervisor, pipe) = Supervisor::spawn(&db);

    let started = request(
        &pipe,
        envelope(
            "task.start",
            "project-a",
            json!({ "taskId": "task-1", "goal": "build a notes app" }),
            Some("key-start"),
        ),
    )
    .await;
    assert_eq!(
        started["resultRefOptional"]["task"]["state"], "RUNNING",
        "{started}"
    );
    assert_eq!(started["resultRefOptional"]["task"]["taskId"], "task-1");

    let paused = request(
        &pipe,
        envelope(
            "task.pause",
            "project-a",
            json!({ "taskId": "task-1" }),
            None,
        ),
    )
    .await;
    assert_eq!(
        paused["resultRefOptional"]["task"]["state"], "PAUSED",
        "{paused}"
    );

    // A duplicate of the start command returns the prior response and creates
    // no second task.
    let duplicate = request(
        &pipe,
        envelope(
            "task.start",
            "project-a",
            json!({ "taskId": "task-1", "goal": "build a notes app" }),
            Some("key-start"),
        ),
    )
    .await;
    assert_eq!(duplicate["resultRefOptional"]["task"]["taskId"], "task-1");

    supervisor.stop();

    // Restart on the same ledger file.
    let (mut supervisor, pipe) = Supervisor::spawn(&db);
    let reconnected = request(
        &pipe,
        envelope(
            "connection.reconnect",
            "project-a",
            json!({ "afterSequence": 0 }),
            None,
        ),
    )
    .await;

    let tasks = reconnected["resultRefOptional"]["tasks"]
        .as_array()
        .expect("tasks");
    assert_eq!(tasks.len(), 1, "{reconnected}");
    assert_eq!(tasks[0]["state"], "PAUSED");
    let events = reconnected["resultRefOptional"]["events"]
        .as_array()
        .expect("events");
    assert!(events.len() >= 5, "events replayed: {reconnected}");

    let resumed = request(
        &pipe,
        envelope(
            "task.resume",
            "project-a",
            json!({ "taskId": "task-1" }),
            None,
        ),
    )
    .await;
    assert_eq!(
        resumed["resultRefOptional"]["task"]["state"], "RUNNING",
        "{resumed}"
    );

    let cancelled = request(
        &pipe,
        envelope(
            "task.cancel",
            "project-a",
            json!({ "taskId": "task-1" }),
            None,
        ),
    )
    .await;
    assert_eq!(
        cancelled["resultRefOptional"]["task"]["state"], "CANCEL_REQUESTED",
        "{cancelled}"
    );

    supervisor.stop();
    cleanup(&db);
}

/// TA §57.4: the supervisor is a per-user singleton, and a second instance
/// exits before it opens the ledger or replaces the running record.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_supervisor_exits_without_touching_the_first_ones_record() {
    let db = temp_db("singleton");
    let second_db = db.with_extension("second.db");
    let _ = std::fs::remove_file(&second_db);
    let local_app_data = db.with_extension("localappdata");
    let _ = std::fs::create_dir_all(&local_app_data);
    let record_path = local_app_data
        .join("Nirman")
        .join("supervisor-discovery.json");

    let previous = std::fs::read(&record_path).ok();
    let mut first = Command::new(env!("CARGO_BIN_EXE_NirmanSupervisor"))
        .arg("--db")
        .arg(&db)
        .env("LOCALAPPDATA", &local_app_data)
        .spawn()
        .expect("first supervisor starts");
    let _pipe = wait_for_pipe(&local_app_data, previous.as_deref());
    let first_record = std::fs::read(&record_path).expect("first record");

    let mut second = Command::new(env!("CARGO_BIN_EXE_NirmanSupervisor"))
        .arg("--db")
        .arg(&second_db)
        .env("LOCALAPPDATA", &local_app_data)
        .spawn()
        .expect("second supervisor starts");
    let status = {
        let mut waited = None;
        for _ in 0..200 {
            if let Some(status) = second.try_wait().expect("wait") {
                waited = Some(status);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        waited.expect("the second supervisor exits")
    };
    assert!(
        !status.success(),
        "a second supervisor refuses to run: {status:?}"
    );
    assert_eq!(
        std::fs::read(&record_path).expect("record"),
        first_record,
        "the running instance's discovery record is untouched"
    );
    assert!(
        !second_db.exists(),
        "the second instance exits before it opens the ledger"
    );

    let _ = first.kill();
    let _ = first.wait();
    cleanup(&db);
    let _ = std::fs::remove_file(&second_db);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unknown_command_and_a_bad_schema_are_rejected_with_typed_errors() {
    let db = temp_db("errors");
    let (mut supervisor, pipe) = Supervisor::spawn(&db);

    let unknown = request(&pipe, envelope("adb.install", "project-a", json!({}), None)).await;
    assert_eq!(unknown["code"], "UNKNOWN_COMMAND", "{unknown}");

    // `preview.start`, `validation.run`, `artifact.build`, and `artifact.export`
    // are served now, so an empty payload is a typed payload error rather than
    // an unavailable command.
    for kind in [
        "preview.start",
        "validation.run",
        "artifact.build",
        "artifact.export",
    ] {
        let served = request(&pipe, envelope(kind, "project-a", json!({}), None)).await;
        assert_eq!(served["code"], "INVALID_PAYLOAD", "{kind}: {served}");
    }

    let mut bad = envelope("task.start", "project-a", json!({}), None);
    bad["schemaVersion"] = json!(99);
    let mismatch = request(&pipe, bad).await;
    assert_eq!(mismatch["code"], "SCHEMA_MISMATCH", "{mismatch}");

    supervisor.stop();
    cleanup(&db);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_preview_starts_against_a_managed_emulator_and_is_refused_without_one() {
    let db = temp_db("preview");
    // Seed the durable managed emulator session the device authority opens
    // (TA §73.12). Without one, no preview can be started.
    {
        let ledger = nirman_control_plane::Ledger::open(&db).expect("ledger");
        nirman_supervisor::preview_commands::record_managed_device_session(
            &ledger,
            &nirman_supervisor::preview_commands::ManagedDeviceSession {
                project_id: "project-a".to_owned(),
                device_id: "emulator-1".to_owned(),
                emulator_session_id: "emulator-session-1".to_owned(),
                api_level: 34,
                started_at: 1,
                ended_at: None,
            },
        )
        .expect("device session");
    }
    let (mut supervisor, pipe) = Supervisor::spawn(&db);

    let workspace = std::env::temp_dir().join(format!("nirman-preview-ws-{}", std::process::id()));
    let preview_payload = |task: &str| {
        json!({
            "taskId": task,
            "requestId": "request-1",
            "previewRevisionId": "preview-rev-1",
            "projectRevisionId": "project-rev-1",
            "checkpointId": "checkpoint-1",
            "sourceFingerprint": "source-1",
            "assetManifestVersion": "assets-1",
            "technologyPlanVersion": "toolchain-1",
            "androidProfile": "API_34_PHONE",
            "artifactId": "artifact-1",
            "artifactFingerprint": "fingerprint-1",
            "buildIdentity": "build-1",
            // The previewed artifact is served from an authorized workspace, so
            // the request names it rather than relying on a substituted temp
            // directory (BS §71.0, §71.1).
            "workspaceRoot": workspace.to_string_lossy(),
        })
    };

    // A project with no managed emulator session gets the typed capability
    // refusal, never a preview that does not exist.
    let blind = request(
        &pipe,
        envelope(
            "task.start",
            "project-blind",
            json!({ "taskId": "task-blind", "goal": "build a notes app" }),
            None,
        ),
    )
    .await;
    assert_eq!(
        blind["resultRefOptional"]["task"]["state"], "RUNNING",
        "{blind}"
    );
    let refused = request(
        &pipe,
        envelope(
            "preview.start",
            "project-blind",
            preview_payload("task-1"),
            None,
        ),
    )
    .await;
    assert_eq!(refused["code"], "UNAVAILABLE", "{refused}");
    assert!(
        refused["safeMessage"]
            .as_str()
            .is_some_and(|message| message.contains("NO_MANAGED_EMULATOR")),
        "{refused}"
    );

    // The project that owns the managed session previews for real.
    let started = request(
        &pipe,
        envelope(
            "task.start",
            "project-a",
            json!({ "taskId": "task-1", "goal": "build a notes app" }),
            None,
        ),
    )
    .await;
    assert_eq!(
        started["resultRefOptional"]["task"]["state"], "RUNNING",
        "{started}"
    );

    let preview = request(
        &pipe,
        envelope(
            "preview.start",
            "project-a",
            preview_payload("task-1"),
            Some("key-preview"),
        ),
    )
    .await;
    assert_eq!(preview["status"], "COMPLETED", "{preview}");
    assert_eq!(
        preview["resultRefOptional"]["preview"]["stage"], "REQUEST_AUTHORIZED",
        "{preview}"
    );
    assert_eq!(
        preview["resultRefOptional"]["preview"]["authorityState"], "REQUESTED",
        "{preview}"
    );
    assert_eq!(
        preview["resultRefOptional"]["preview"]["emulatorSessionId"], "emulator-session-1",
        "{preview}"
    );
    // The response names the durable decision record the command committed.
    assert!(
        preview["authorityDecisionRef"]
            .as_str()
            .is_some_and(|reference| reference.contains("record:event:project-a:")),
        "{preview}"
    );

    // Nothing was launched yet, so a stop is refused as an illegal transition.
    let unlaunched = request(
        &pipe,
        envelope(
            "preview.stop",
            "project-a",
            json!({ "taskId": "task-1" }),
            None,
        ),
    )
    .await;
    assert_eq!(unlaunched["code"], "INVALID_TRANSITION", "{unlaunched}");
    assert!(
        unlaunched["safeMessage"]
            .as_str()
            .is_some_and(|message| message.contains("PREVIEW_NOT_LAUNCHED")),
        "{unlaunched}"
    );

    supervisor.stop();

    // The preview session is durable: a restart on the same ledger still knows
    // the candidate it is previewing.
    let (mut supervisor, pipe) = Supervisor::spawn(&db);
    let replayed = request(
        &pipe,
        envelope(
            "connection.reconnect",
            "project-a",
            json!({ "afterSequence": 0 }),
            None,
        ),
    )
    .await;
    let events = replayed["resultRefOptional"]["events"]
        .as_array()
        .expect("events");
    assert!(
        events
            .iter()
            .any(|event| event["eventType"] == "event.preview_start"),
        "the preview start is durable: {replayed}"
    );
    supervisor.stop();
    cleanup(&db);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_running_task_is_rehydrated_into_recovering_after_a_restart() {
    let db = temp_db("recover");
    let (mut supervisor, pipe) = Supervisor::spawn(&db);

    let started = request(
        &pipe,
        envelope(
            "task.start",
            "project-b",
            json!({ "taskId": "task-9", "goal": "goal" }),
            None,
        ),
    )
    .await;
    assert_eq!(started["resultRefOptional"]["task"]["state"], "RUNNING");

    supervisor.stop();
    let (mut supervisor, pipe) = Supervisor::spawn(&db);

    let opened = request(
        &pipe,
        envelope("project.open", "project-b", json!({}), None),
    )
    .await;
    assert_eq!(
        opened["resultRefOptional"]["tasks"][0]["state"], "RECOVERING",
        "{opened}"
    );

    supervisor.stop();
    cleanup(&db);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_workspace_patch_is_applied_through_the_pipe_and_escapes_are_refused() {
    let db = temp_db("patch");
    let workspace = std::env::temp_dir().join(format!("nirman-patch-ws-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&workspace);
    std::fs::create_dir_all(&workspace).expect("workspace");
    std::fs::write(workspace.join("note.txt"), "hello world").expect("file");
    let (mut supervisor, pipe) = Supervisor::spawn(&db);

    let started = request(
        &pipe,
        envelope(
            "task.start",
            "project-p",
            json!({ "taskId": "task-p", "goal": "patch a file" }),
            None,
        ),
    )
    .await;
    assert_eq!(
        started["resultRefOptional"]["task"]["state"], "RUNNING",
        "{started}"
    );

    let patched = request(
        &pipe,
        envelope(
            "workspace.apply_patch",
            "project-p",
            json!({
                "workspaceRoot": workspace.to_string_lossy(),
                "taskId": "task-p",
                "path": "note.txt",
                "oldText": "world",
                "newText": "nirman"
            }),
            None,
        ),
    )
    .await;
    assert_eq!(patched["resultRefOptional"]["bytes"], 12, "{patched}");
    assert!(
        patched["resultRefOptional"]["checkpointId"]
            .as_str()
            .is_some(),
        "{patched}"
    );
    assert_eq!(
        std::fs::read_to_string(workspace.join("note.txt")).expect("read"),
        "hello nirman"
    );

    let escaped = request(
        &pipe,
        envelope(
            "workspace.apply_patch",
            "project-p",
            json!({
                "workspaceRoot": workspace.to_string_lossy(),
                "taskId": "task-p",
                "path": "../outside.txt",
                "oldText": "a",
                "newText": "b"
            }),
            None,
        ),
    )
    .await;
    assert_eq!(escaped["code"], "INVALID_PAYLOAD", "{escaped}");

    supervisor.stop();
    cleanup(&db);
    let _ = std::fs::remove_dir_all(&workspace);
}

/// A discovery record left by an earlier killed supervisor (or a previous run
/// that reused this process id) must not send the test to a dead pipe; the
/// fresh supervisor's record must replace it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stale_discovery_record_from_an_earlier_run_does_not_block_the_pipe() {
    const STALE_PIPE: &str = "nirman-supervisor-s1-0000000000000000";
    let db = temp_db("stale");
    let local_app_data = db.with_extension("localappdata");
    let record_path = local_app_data
        .join("Nirman")
        .join("supervisor-discovery.json");
    std::fs::create_dir_all(local_app_data.join("Nirman")).expect("stale record dir");
    std::fs::write(
        &record_path,
        json!({
            "pipeName": STALE_PIPE,
            "supervisorInstanceId": "stale-instance",
            "installationId": "stale-installation",
            "protocolVersion": 1,
            "writtenAt": "2026-12-22T00:00:00.000Z"
        })
        .to_string(),
    )
    .expect("stale record");
    let stale_record = std::fs::read(&record_path).expect("stale record bytes");

    let (mut supervisor, pipe) = Supervisor::spawn(&db);
    assert_ne!(pipe, STALE_PIPE, "the stale pipe name must not be returned");
    let fresh_record = std::fs::read(&record_path).expect("fresh record");
    assert_ne!(
        fresh_record, stale_record,
        "the fresh supervisor must replace the stale record"
    );
    let opened = request(
        &pipe,
        envelope("project.open", "project-a", json!({}), None),
    )
    .await;
    assert_eq!(opened["status"], "COMPLETED", "{opened}");
    assert!(opened["resultRefOptional"]["tasks"].is_array(), "{opened}");

    supervisor.stop();
    cleanup(&db);
}
