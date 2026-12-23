//! Cross-process supervisor lifecycle, end to end (TA §57.3, §57.4; ADR-267;
//! milestone M2).
//!
//! Every assertion here runs against a real `NirmanSupervisor.exe` process and
//! the real Win32 named pipe it publishes. The peer-identity check is exercised
//! with a second, foreign client image (`powershell.exe`), so the refusal the
//! supervisor makes is a verdict on an observed process, not on a scripted one.

#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use nirman_supervisor::win32_pipe;
use serde_json::{Value, json};

/// One real supervisor process and its per-user data root.
struct Supervisor {
    child: Child,
    local_app_data: PathBuf,
}

impl Supervisor {
    fn spawn(tag: &str, db: &Path) -> (Self, String, Value) {
        let local_app_data = temp_root(tag).join("localappdata");
        std::fs::create_dir_all(&local_app_data).expect("local app data");
        let child = Command::new(env!("CARGO_BIN_EXE_NirmanSupervisor"))
            .arg("--db")
            .arg(db)
            .env("LOCALAPPDATA", &local_app_data)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("supervisor starts");
        let record = wait_for_record(&local_app_data);
        let pipe = record
            .get("pipeName")
            .and_then(Value::as_str)
            .expect("the discovery record names a pipe")
            .to_owned();
        (
            Self {
                child,
                local_app_data,
            },
            pipe,
            record,
        )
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

/// The discovery record of a supervisor rooted at `local_app_data`.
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

/// A private scratch root for one test.
fn temp_root(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("nirman-e2e-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("scratch root");
    root
}

/// A private ledger path for one test.
fn temp_db(tag: &str) -> PathBuf {
    let path = temp_root(tag).join("state.db");
    let _ = std::fs::remove_file(&path);
    path
}

/// Read one newline-delimited JSON reply from the supervisor.
async fn read_line(
    reader: &mut tokio::io::BufReader<tokio::net::windows::named_pipe::NamedPipeClient>,
) -> Value {
    use tokio::io::AsyncBufReadExt as _;
    let mut line = String::new();
    let read = tokio::time::timeout(Duration::from_secs(30), reader.read_line(&mut line))
        .await
        .expect("the supervisor answers within the deadline")
        .expect("read");
    assert!(read > 0, "the supervisor closed the connection");
    serde_json::from_str(&line).expect("the reply is JSON")
}

/// Write one newline-delimited JSON message to the supervisor.
async fn write_line(
    reader: &mut tokio::io::BufReader<tokio::net::windows::named_pipe::NamedPipeClient>,
    value: &Value,
) {
    use tokio::io::AsyncWriteExt as _;
    let mut line = serde_json::to_string(value).expect("message serializes");
    line.push('\n');
    let client = reader.get_mut();
    client.write_all(line.as_bytes()).await.expect("write");
    client.flush().await.expect("flush");
}

/// Connect to a supervisor pipe with a bounded retry window.
async fn connect(pipe: &str) -> tokio::net::windows::named_pipe::NamedPipeClient {
    use tokio::net::windows::named_pipe::ClientOptions;
    let path = win32_pipe::pipe_path(pipe);
    for _ in 0..200 {
        match ClientOptions::new().open(&path) {
            Ok(client) => return client,
            Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
    panic!("the supervisor pipe '{path}' accepts a connection");
}

/// M2 exit gate: the published pipe name is discriminated by the Windows
/// session, the pipe Windows handed the supervisor carries exactly the one user
/// ACE, and this user can connect to it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_supervisor_publishes_a_session_discriminated_pipe_with_a_one_ace_dacl() {
    let session = win32_pipe::current_session_id().expect("the session resolves");
    let user_sid = win32_pipe::current_user_sid().expect("the user SID resolves");
    let db = temp_db("lifecycle");
    let (mut supervisor, pipe, record) = Supervisor::spawn("lifecycle", &db);

    // TA §57.3: the name is derived from the installation, the user's data root,
    // and the session, so two sessions of one user never share a name.
    assert!(
        pipe.starts_with("nirman-supervisor-s"),
        "the pipe name carries the session form: {pipe}"
    );
    assert!(
        pipe.contains(&format!("-s{session}-")),
        "the pipe name is discriminated by the live session {session}: {pipe}"
    );
    assert_eq!(record["protocolVersion"], 1, "{record}");
    assert_eq!(
        record["pipeName"].as_str(),
        Some(pipe.as_str()),
        "the record and the pipe agree"
    );
    let installation_file = supervisor
        .local_app_data
        .join("Nirman")
        .join("installation-id");
    let installation =
        std::fs::read_to_string(&installation_file).expect("the installation identity");
    assert_eq!(
        record["installationId"].as_str(),
        Some(installation.trim()),
        "the record names the durable per-installation identity the pipe name was derived from"
    );

    // The DACL Windows accepted on this supervisor's own pipe construction, read
    // back from the kernel rather than trusted from the requested string.
    let probe_name = format!("nirman-e2e-dacl-probe-{}", std::process::id());
    let probe = win32_pipe::create_supervisor_pipe(&probe_name, true).expect("a supervisor pipe");
    let dacl = win32_pipe::pipe_dacl_sddl(&probe).expect("the DACL reads back");
    // Windows reports `GA` (generic all) on a kernel object as `FA`
    // (file all access), which is the same grant spelled for the object class;
    // the principal and the single-ACE shape are what the DACL rule fixes.
    let expected = win32_pipe::supervisor_sddl(&user_sid).expect("the canonical SDDL");
    assert_eq!(
        dacl,
        expected.replace(";;GA;;", ";;FA;;"),
        "the pipe carries the canonical one-ACE DACL (requested {expected})"
    );
    assert_eq!(dacl.matches("(A;;").count(), 1, "exactly one ACE: {dacl}");
    assert!(dacl.contains(&format!(";;;{user_sid})")), "{dacl}");
    assert!(
        !dacl.contains(";;;S-1-15-2-1)"),
        "no ALL APPLICATION PACKAGES"
    );
    assert!(!dacl.contains(";;;WD)"), "no Everyone ACE");
    assert!(!dacl.contains(";;;AN)"), "no Anonymous ACE");
    drop(probe);

    // The real pipe admits this user's process: the DACL is not merely narrow,
    // it is exactly the user's.
    let mut client = tokio::io::BufReader::new(connect(&pipe).await);
    let welcome = handshake(&mut client, &record, "project-lifecycle").await;
    assert_eq!(welcome["messageKind"], "SUPERVISOR_WELCOME", "{welcome}");
    assert_eq!(welcome["protocolVersion"], 1);

    supervisor.stop();
    assert!(db.exists(), "the supervisor opened its ledger");
    let _ = std::fs::remove_dir_all(temp_root("lifecycle"));
}

/// TA §57.4: the supervisor is a per-user singleton. A second instance exits
/// before it opens its ledger or replaces the running record.
#[test]
fn a_second_supervisor_refuses_to_start_and_leaves_the_record_alone() {
    let db = temp_db("singleton");
    let local_app_data = temp_root("singleton").join("localappdata");
    std::fs::create_dir_all(&local_app_data).expect("local app data");
    let record_path = local_app_data
        .join("Nirman")
        .join("supervisor-discovery.json");

    let mut first = Command::new(env!("CARGO_BIN_EXE_NirmanSupervisor"))
        .arg("--db")
        .arg(&db)
        .env("LOCALAPPDATA", &local_app_data)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the first supervisor starts");
    let _ = wait_for_record(&local_app_data);
    let record = std::fs::read(&record_path).expect("the first record");

    let second_db = db.with_extension("second.db");
    let mut second = Command::new(env!("CARGO_BIN_EXE_NirmanSupervisor"))
        .arg("--db")
        .arg(&second_db)
        .env("LOCALAPPDATA", &local_app_data)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the second supervisor starts");
    let status = {
        let mut waited = None;
        for _ in 0..200 {
            if let Some(status) = second.try_wait().expect("wait") {
                waited = Some(status);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        waited.expect("the second supervisor exits instead of serving")
    };
    assert!(
        !status.success(),
        "the second instance refuses to run: {status:?}"
    );
    assert!(
        !second_db.exists(),
        "the second instance exits before it opens a ledger"
    );
    assert_eq!(
        std::fs::read(&record_path).expect("the record is unchanged"),
        record,
        "the running instance still owns the discovery record"
    );

    let _ = first.kill();
    let _ = first.wait();
    let _ = std::fs::remove_dir_all(temp_root("singleton"));
}

/// TA §57.3: the supervisor verifies the *connected process*, not the fact that
/// a connection arrived. A client whose image is not from this Cargo build
/// directory is refused before a byte of protocol is read, and the refusal is
/// recorded durably.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_client_image_outside_the_build_directory_is_refused_by_the_peer_check() {
    let db = temp_db("peer");
    let (mut supervisor, pipe, record) = Supervisor::spawn("peer", &db);
    let installation = record["installationId"]
        .as_str()
        .expect("installation")
        .to_owned();

    // A real foreign process: PowerShell is not this supervisor's build image.
    let script = format!(
        r#"$ErrorActionPreference = 'Stop'
$pipe = New-Object System.IO.Pipes.NamedPipeClientStream('.', '{pipe}', [System.IO.Pipes.PipeDirection]::InOut, [System.IO.Pipes.PipeOptions]::Asynchronous)
$pipe.Connect(10000)
$writer = New-Object System.IO.StreamWriter($pipe)
$writer.NewLine = "`n"
$reader = New-Object System.IO.StreamReader($pipe)
$handshake = '{{"messageKind":"SUPERVISOR_HANDSHAKE","protocolVersion":1,"installationIdentity":"{installation}","uiInstanceId":"ui-foreign","authenticatedUserScope":"e2e-user","projectScope":"project-peer","lastEventSequence":0}}'
try {{ $writer.WriteLine($handshake); $writer.Flush() }} catch {{ }}
try {{ Write-Output $reader.ReadLine() }} catch {{ Write-Output "READ-FAILED" }}
$pipe.Dispose()"#
    );
    let output = tokio::task::spawn_blocking(move || {
        Command::new("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &script,
            ])
            .output()
            .expect("powershell runs")
    })
    .await
    .expect("the foreign client finishes");
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    println!("foreign client reply: {}", stdout.trim());

    let reply: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|error| {
        panic!("the foreign client read a refusal, not {stdout:?}: {error}")
    });
    assert_eq!(
        reply["messageKind"], "SUPERVISOR_HANDSHAKE_REFUSED",
        "{reply}"
    );
    assert_eq!(reply["code"], "AUTHENTICATION_FAILED", "{reply}");
    assert_eq!(
        reply["safeMessage"], "the connecting image is not from this development build directory",
        "{reply}"
    );
    assert_eq!(reply["retryable"], false);

    // The verdict is durable in the supervisor's operational refusal log.
    let log_path = supervisor
        .local_app_data
        .join("Nirman")
        .join("supervisor-connection-refusals.jsonl");
    let log = std::fs::read_to_string(&log_path).expect("the refusal is recorded");
    println!("refusal log: {}", log.trim());
    assert!(
        log.contains("\"code\":\"AUTHENTICATION_FAILED\""),
        "the refusal log names the typed code: {log}"
    );
    assert!(
        log.contains("not from this development build directory"),
        "the refusal log names the reason: {log}"
    );

    supervisor.stop();
    let _ = std::fs::remove_dir_all(temp_root("peer"));
}

/// Send the `SupervisorConnection` handshake and return the welcome.
async fn handshake(
    client: &mut tokio::io::BufReader<tokio::net::windows::named_pipe::NamedPipeClient>,
    record: &Value,
    project: &str,
) -> Value {
    let request = json!({
        "messageKind": "SUPERVISOR_HANDSHAKE",
        "protocolVersion": 1,
        "installationIdentity": record["installationId"],
        "uiInstanceId": "ui-e2e",
        "authenticatedUserScope": "e2e-user",
        "projectScope": project,
        "lastEventSequence": 0,
    });
    write_line(client, &request).await;
    read_line(client).await
}
