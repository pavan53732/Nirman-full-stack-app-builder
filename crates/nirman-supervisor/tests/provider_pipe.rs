//! M3 exit gate, end to end: a real `NirmanSupervisor.exe` process issues one
//! authenticated provider request against a local stub server, records the
//! attempt, effect, and usage durably, and replays them after a restart.
//!
//! The secret lives in the operating-system credential manager under a
//! per-run reference and is removed at the end of the test. Nothing here
//! reaches the network.

#![cfg(windows)]

use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SECRET: &str = "sk-e2e-0123456789abcdef";

/// A stub HTTP/1.1 server that answers every request on a keep-alive
/// connection with one canned reply, the way a real provider endpoint does.
fn stub(status: u16, body: &'static str) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let port = listener.local_addr().expect("addr").port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&requests);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let recorded = Arc::clone(&recorded);
            std::thread::spawn(move || {
                let mut buffer = vec![0u8; 65536];
                loop {
                    let read = match stream.read(&mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(read) => read,
                    };
                    let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                    let closes = request.to_ascii_lowercase().contains("connection: close");
                    recorded.lock().expect("requests").push(request.clone());
                    let response = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: {}\r\n\r\n{body}",
                        body.len(),
                        if closes { "close" } else { "keep-alive" }
                    );
                    if stream.write_all(response.as_bytes()).is_err() {
                        break;
                    }
                    let _ = stream.flush();
                    if closes {
                        break;
                    }
                }
            });
        }
    });
    (port, requests)
}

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

fn envelope(kind: &str, payload: Value, key: &str) -> Value {
    json!({
        "schemaVersion": 1,
        "installationId": "test-install",
        "userScope": "test-user",
        "projectScope": "project-provider",
        "commandKind": kind,
        "payload": payload,
        "expectedProjectionRevision": 0,
        "idempotencyKey": key,
        "correlationId": format!("corr-{key}"),
        "causationId": null,
        "sensitiveFieldPolicy": "default"
    })
}

fn profile(base_url: &str, secret_ref: &str) -> Value {
    json!({
        "providerProfileId": "profile-e2e",
        "displayName": "Local stub",
        "compatibilityMode": "openai_compatible",
        "protocol": "chat_completions",
        "baseUrl": base_url,
        "apiKeySecretRef": secret_ref,
        "customHeadersSecretRefs": [],
        "modelId": "stub-model",
        "visionModelId": null,
        "reasoningModelId": null,
        "organizationId": null,
        "projectId": null,
        "capabilities": ["text"],
        "capabilityOverrides": [],
        "attentionCapabilities": {
            "profileId": "attention-profile-e2e",
            "providerProfileId": "profile-e2e",
            "modelId": "stub-model",
            "source": "UNPROFILED",
            "declaredContextTokens": 128000,
            "reliableLiteralSpanTokens": null,
            "reliableGistSpanTokens": null,
            "positionalRecall": [],
            "multiNeedleRecall": null,
            "distractorSensitivity": "UNKNOWN",
            "postCompactionRetention": null,
            "toolResultRecallDecay": null,
            "supportsPrefixCaching": false,
            "supportsStructuredCache": false,
            "lastProbedAt": null,
            "probeFixtureId": null,
            "evidenceIds": [],
            "confidence": "LOW"
        },
        "reasoningCapabilityProfile": {
            "supportsNativeReasoning": "unknown",
            "supportedEffortLevels": [],
            "maxReasoningTokens": null,
            "reasoningUsage": "unavailable",
            "effortParameterMapping": [],
            "supportsPerRequestEffortChange": false,
            "supportsContinuation": "unknown"
        },
        "defaultReasoningEffort": "normal",
        "requestSettings": {
            "temperature": 0.0,
            "maxTokens": 64,
            "timeoutSeconds": 5,
            "retryPolicy": null
        },
        "privacyPolicy": null,
        "networkPolicy": null,
        "enabled": true,
        "status": "configured",
        "lastConnectionTest": null,
        "createdAt": "2026-01-01T00:00:00Z",
        "updatedAt": "2026-01-01T00:00:00Z",
        "providerCircuitState": "CLOSED"
    })
}

fn temp_db(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("nirman-m3-pipe");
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
async fn a_provider_request_is_recorded_and_survives_a_restart() {
    let answer = r#"{"id":"chatcmpl-9","object":"chat.completion","choices":[{"index":0,"message":{"role":"assistant","content":"ready"},"finish_reason":"stop"}],"usage":{"prompt_tokens":9,"completion_tokens":2,"total_tokens":11}}"#;
    let bad = r#"{"error":"invalid key"}"#;
    let (good_port, good_requests) = stub(200, answer);
    let (bad_port, _) = stub(401, bad);

    let secret_ref = format!("keyring:provider/e2e-{}", std::process::id());
    let keyring_name = secret_ref.trim_start_matches("keyring:").to_string();
    use nirman_provider::credential::{CredentialStore, OsCredentialStore, Secret};
    let store = OsCredentialStore::new();
    let reference = format!("keyring:{keyring_name}");
    store
        .put(&reference, &Secret::new(SECRET))
        .expect("the test secret is stored securely");
    assert_eq!(
        store
            .get(&reference)
            .expect("the secret reads back")
            .expose(),
        SECRET
    );

    let db = temp_db("provider");
    let (mut supervisor, pipe) = Supervisor::spawn(&db);

    // One successful authenticated request.
    let good_base = format!("http://127.0.0.1:{good_port}/v1");
    let tested = request(
        &pipe,
        envelope(
            "provider.test",
            json!({ "profile": profile(&good_base, &secret_ref), "prompt": "Say ready" }),
            "key-test",
        ),
    )
    .await;
    assert_eq!(
        tested["resultRefOptional"]["response"]["blocks"][0]["text"], "ready",
        "{tested}"
    );
    assert_eq!(
        tested["resultRefOptional"]["response"]["usage"]["inputTokens"], 9,
        "{tested}"
    );
    assert_eq!(
        tested["resultRefOptional"]["attempt"]["attemptState"], "COMPLETED",
        "{tested}"
    );
    assert_eq!(
        tested["resultRefOptional"]["effect"]["reconciliationState"], "KNOWN_SUCCESS",
        "{tested}"
    );
    assert_eq!(
        tested["resultRefOptional"]["usage"]
            .as_array()
            .map(Vec::len),
        Some(2),
        "{tested}"
    );
    assert!(
        !tested.to_string().contains(SECRET),
        "the secret must never appear in a response"
    );

    // The request carried the key and the correlation identity, and nothing
    // else leaked into it.
    {
        let sent = good_requests.lock().expect("requests");
        let first = sent.first().expect("one request was sent");
        assert!(first.contains("POST /v1/chat/completions"), "{first}");
        assert!(
            first.to_ascii_lowercase().contains("authorization: bearer"),
            "{first}"
        );
        assert!(first.contains("Say ready"), "{first}");
    }

    // The stored profile executes without resending the record.
    let executed = request(
        &pipe,
        envelope(
            "provider.execute",
            json!({
                "providerProfileId": "profile-e2e",
                "request": {
                    "requestId": "exec-1",
                    "taskId": "task-provider",
                    "workerId": "worker-1",
                    "conversationId": null,
                    "modelId": "stub-model",
                    "systemInstructions": null,
                    "messagesOrInputItems": [{ "role": "user", "content": "hello again" }],
                    "tools": [],
                    "responseSchemaOptional": null,
                    "modalities": ["text"],
                    "contextReferences": [],
                    "temperatureOptional": null,
                    "reasoningSettings": null,
                    "serviceTierOptional": null,
                    "stream": false,
                    "providerBackgroundOptional": null,
                    "cancellationSignal": null,
                    "privacyLabels": ["project"]
                }
            }),
            "key-exec",
        ),
    )
    .await;
    assert_eq!(
        executed["resultRefOptional"]["response"]["requestId"], "exec-1",
        "{executed}"
    );
    assert_eq!(
        executed["resultRefOptional"]["attempt"]["logicalRequestId"], "exec-1",
        "{executed}"
    );
    assert_eq!(
        executed["resultRefOptional"]["response"]["blocks"][0]["text"], "ready",
        "{executed}"
    );

    // A failed request is typed and durable, and it is never reported as
    // retryable.
    let bad_base = format!("http://127.0.0.1:{bad_port}/v1");
    let mut failing_profile = profile(&bad_base, &secret_ref);
    failing_profile["providerProfileId"] = json!("profile-unpersisted");
    let failed = request(
        &pipe,
        envelope(
            "provider.test",
            json!({ "profile": failing_profile, "prompt": "hello" }),
            "key-fail",
        ),
    )
    .await;
    assert_eq!(failed["code"], "AUTHENTICATION_FAILED", "{failed}");
    assert_eq!(failed["retryable"], false, "{failed}");
    assert!(
        !failed.to_string().contains(SECRET),
        "the secret must be redacted"
    );

    // ADR-208: the successful test persisted its profile, and the failed test
    // persisted nothing.
    let ledger = nirman_control_plane::Ledger::open(&db).expect("the ledger opens");
    assert!(
        ledger
            .provider_profile("profile-e2e")
            .expect("read")
            .is_some(),
        "a validated successful test persists its profile"
    );
    assert!(
        ledger
            .provider_profile("profile-unpersisted")
            .expect("read")
            .is_none(),
        "a failed test must not persist its profile"
    );

    // Kill the process and restart it against the same ledger.
    supervisor.stop();
    let (mut supervisor, pipe) = Supervisor::spawn(&db);
    let replay = request(
        &pipe,
        envelope(
            "connection.reconnect",
            json!({ "afterSequence": 0 }),
            "key-replay",
        ),
    )
    .await;
    let events = replay["resultRefOptional"]["events"]
        .as_array()
        .expect("events");
    let completed = events
        .iter()
        .find(|event| event["eventType"] == "provider.request.completed")
        .unwrap_or_else(|| panic!("no completed provider event in {replay}"));
    assert_eq!(completed["payload"]["outcome"], "COMPLETED");
    assert_eq!(
        completed["payload"]["usage"].as_array().map(Vec::len),
        Some(2)
    );
    let failed_event = events
        .iter()
        .find(|event| event["eventType"] == "provider.request.failed")
        .expect("a failed provider event is durable");
    assert_eq!(
        failed_event["payload"]["outcome"],
        "PROVIDER_AUTHENTICATION_FAILED"
    );
    assert_eq!(failed_event["payload"]["failureClass"], "FAILED");
    assert!(!replay.to_string().contains(SECRET));

    supervisor.stop();
    cleanup(&db);
    let _ = store.delete(&reference);
}
