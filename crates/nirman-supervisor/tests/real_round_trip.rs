//! Real Android round trip through the product boundary: a real
//! `NirmanSupervisor.exe` receives `artifact.build`, then `validation.run`
//! commands that install, launch, and observe the application on the managed
//! emulator through the policy-gated `ToolBroker`.
//!
//! Ignored by default: it needs the local Gradle smoke project, the Android SDK,
//! and a booted emulator. Run it with
//! `cargo test -p nirman-supervisor --test real_round_trip -- --ignored --nocapture`.

#![cfg(windows)]

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Duration;

const EMULATOR_SERIAL: &str = "emulator-5554";
const ADB_DIR: &str = r"C:\Users\pavan\AppData\Local\Android\Sdk\platform-tools";

struct Supervisor {
    child: Child,
}

impl Supervisor {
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
        // The tool broker resolves a bare program name through the supervisor's
        // PATH; the Android platform-tools directory is the toolchain root the
        // real product would resolve.
        let path = format!("{ADB_DIR};{}", std::env::var("PATH").unwrap_or_default());
        let child = Command::new(env!("CARGO_BIN_EXE_NirmanSupervisor"))
            .arg("--db")
            .arg(db)
            .env("LOCALAPPDATA", &local_app_data)
            .env("PATH", path)
            .spawn()
            .expect("supervisor starts");
        let pipe = wait_for_pipe(&local_app_data, previous.as_deref());
        (Self { child }, pipe)
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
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

fn envelope(kind: &str, project: &str, payload: Value) -> Value {
    json!({
        "schemaVersion": 1,
        "installationId": "round-trip-install",
        "userScope": "round-trip-user",
        "projectScope": project,
        "commandKind": kind,
        "payload": payload,
        "expectedProjectionRevision": 0,
        "idempotencyKey": null,
        "correlationId": format!("corr-{kind}"),
        "causationId": null,
        "sensitiveFieldPolicy": "default"
    })
}

fn temp_db(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("nirman-round-trip");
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

fn completed(response: &Value) -> &Value {
    assert_eq!(response["status"], "COMPLETED", "{response}");
    &response["resultRefOptional"]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires the local Gradle smoke project, the Android SDK, and a booted emulator"]
async fn build_install_launch_observe_on_the_managed_emulator() {
    let root = std::env::temp_dir().join("nirman-gradle-smoke");
    let project = root.join("project");
    let gradle = root.join("dist/gradle-8.13/bin/gradle.bat");
    let apk = project.join("app/build/outputs/apk/debug/app-debug.apk");
    if !project.is_dir() || !gradle.is_file() || !apk.is_file() {
        return;
    }

    let db = temp_db("roundtrip");
    let (supervisor, pipe) = Supervisor::spawn(&db);
    let project_scope = "round-trip";

    let opened = request(&pipe, envelope("project.open", project_scope, json!({}))).await;
    completed(&opened);

    let started = request(
        &pipe,
        envelope(
            "task.start",
            project_scope,
            json!({ "taskId": "task-round-trip", "goal": "run on the emulator" }),
        ),
    )
    .await;
    let started = completed(&started);
    assert_eq!(started["task"]["state"], "RUNNING");

    // 1. Build: the real Gradle project through the supervisor's artifact path.
    let built = request(
        &pipe,
        envelope(
            "artifact.build",
            project_scope,
            json!({
                "workspaceRoot": root.to_string_lossy(),
                "taskId": "task-round-trip",
                "projectDir": project.to_string_lossy(),
                "gradleExecutable": gradle.to_string_lossy(),
                "tasks": ["assembleDebug"],
            }),
        ),
    )
    .await;
    let built = completed(&built);
    assert_eq!(built["classification"], "SUCCESS", "{built}");

    let validate = |program: &str, args: Vec<String>| {
        envelope(
            "validation.run",
            project_scope,
            json!({
                "workspaceRoot": root.to_string_lossy(),
                "taskId": "task-round-trip",
                "program": program,
                "args": args,
            }),
        )
    };

    // 2. Install on the managed emulator through the supervised process path.
    let installed = request(
        &pipe,
        validate(
            "adb",
            vec![
                "-s".into(),
                EMULATOR_SERIAL.into(),
                "install".into(),
                "-r".into(),
                apk.to_string_lossy().into_owned(),
            ],
        ),
    )
    .await;
    let installed = completed(&installed);
    assert_eq!(installed["classification"], "PASSED", "{installed}");
    assert!(
        installed["command"]["stdout"]
            .as_str()
            .unwrap_or_default()
            .contains("Success"),
        "{installed}"
    );

    // 3. Launch, waiting for the activity to be drawn.
    let launched = request(
        &pipe,
        validate(
            "adb",
            vec![
                "-s".into(),
                EMULATOR_SERIAL.into(),
                "shell".into(),
                "am".into(),
                "start".into(),
                "-W".into(),
                "-n".into(),
                "com.nirman.smoke/.MainActivity".into(),
            ],
        ),
    )
    .await;
    let launched = completed(&launched);
    assert_eq!(launched["classification"], "PASSED", "{launched}");
    assert!(
        launched["command"]["stdout"]
            .as_str()
            .unwrap_or_default()
            .contains("Status: ok"),
        "{launched}"
    );

    // 4. Observe: the application process is running and its activity record
    // exists in the activity manager. The resumed-activity line is not
    // asserted because a system dialog on a shared emulator can cover the app
    // without the application having failed; the process identity is retried
    // for a bounded window because it appears shortly after the launch returns.
    let mut pid = String::new();
    for _ in 0..20 {
        let running = request(
            &pipe,
            validate(
                "adb",
                vec![
                    "-s".into(),
                    EMULATOR_SERIAL.into(),
                    "shell".into(),
                    "pidof".into(),
                    "com.nirman.smoke".into(),
                ],
            ),
        )
        .await;
        let running = completed(&running);
        let observed_pid = running["command"]["stdout"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_owned();
        if running["classification"] == "PASSED"
            && !observed_pid.is_empty()
            && observed_pid
                .chars()
                .all(|character| character.is_ascii_digit())
        {
            pid = observed_pid;
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    assert!(
        !pid.is_empty(),
        "the application process is running on the emulator"
    );

    let observed = request(
        &pipe,
        validate(
            "adb",
            vec![
                "-s".into(),
                EMULATOR_SERIAL.into(),
                "shell".into(),
                "dumpsys".into(),
                "activity".into(),
                "activities".into(),
            ],
        ),
    )
    .await;
    let observed = completed(&observed);
    assert_eq!(observed["classification"], "PASSED", "{observed}");
    let dump = observed["command"]["stdout"].as_str().unwrap_or_default();
    assert!(dump.contains("com.nirman.smoke/.MainActivity"), "{dump}");

    // 5. A real rendered frame: capture on the device, pull it into the
    // workspace, and verify the bytes are a PNG. The frame travels as a file,
    // never as a text stream, so nothing is corrupted by the text channel.
    let captured = request(
        &pipe,
        validate(
            "adb",
            vec![
                "-s".into(),
                EMULATOR_SERIAL.into(),
                "shell".into(),
                "screencap".into(),
                "-p".into(),
                "/sdcard/nirman-round-trip.png".into(),
            ],
        ),
    )
    .await;
    completed(&captured);
    let frame = root.join("nirman-round-trip.png");
    let _ = std::fs::remove_file(&frame);
    let pulled = request(
        &pipe,
        validate(
            "adb",
            vec![
                "-s".into(),
                EMULATOR_SERIAL.into(),
                "pull".into(),
                "/sdcard/nirman-round-trip.png".into(),
                frame.to_string_lossy().into_owned(),
            ],
        ),
    )
    .await;
    let pulled = completed(&pulled);
    assert_eq!(pulled["classification"], "PASSED", "{pulled}");
    let bytes = std::fs::read(&frame).expect("the frame was pulled into the workspace");
    assert!(
        bytes.starts_with(&[0x89, b'P', b'N', b'G']),
        "the pulled frame is a PNG ({} bytes)",
        bytes.len()
    );

    drop(supervisor);
    cleanup(&db);
}
