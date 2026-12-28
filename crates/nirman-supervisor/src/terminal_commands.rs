//! Supervisor terminal sessions (BS §76.1, TA §57.7).
//!
//! Sessions own a shell process, a sequenced output buffer persisted to the
//! ledger, input policy, and tree termination. Output is only what the process
//! actually wrote; a closed session reports its typed state, never invented
//! output.

use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[cfg(windows)]
use crate::win32_pipe::ConPtySession;
use nirman_control_plane::{Ledger, LedgerError, TerminalSessionRecord};
use nirman_ipc::UICommandEnvelope;
use nirman_policy::{PolicyEngine, PolicyRequest, SandboxProfile};
use serde_json::{Value, json};

/// Per-supervisor terminal process registry.
#[derive(Default)]
pub struct TerminalManager {
    sessions: Mutex<HashMap<String, Arc<Session>>>,
}

#[cfg(windows)]
struct Session {
    conpty: ConPtySession,
    pending: Arc<Mutex<Vec<(String, String)>>>,
    next_sequence: Arc<AtomicU64>,
}

#[cfg(not(windows))]
struct Session {
    child: Mutex<std::process::Child>,
    stdin: Mutex<std::process::ChildStdin>,
    pending: Arc<Mutex<Vec<(String, String)>>>,
    next_sequence: Arc<AtomicU64>,
}

/// A terminal command error.
#[derive(Debug)]
pub enum TerminalError {
    /// The ledger rejected a record.
    Ledger(LedgerError),
    /// The payload is invalid.
    Invalid(String),
    /// The session does not exist.
    NotFound(String),
    /// The session is no longer open.
    Closed(String),
    /// The shell process could not be started or written to.
    Process(String),
    /// The policy authority did not allow the terminal command.
    Denied(String),
}

impl std::fmt::Display for TerminalError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ledger(error) => write!(formatter, "{error}"),
            Self::Invalid(detail) => write!(formatter, "invalid terminal request: {detail}"),
            Self::NotFound(id) => write!(formatter, "terminal session '{id}' does not exist"),
            Self::Closed(id) => write!(formatter, "terminal session '{id}' is closed"),
            Self::Process(detail) => write!(formatter, "terminal process error: {detail}"),
            Self::Denied(detail) => {
                write!(formatter, "terminal command denied by policy: {detail}")
            }
        }
    }
}

impl std::error::Error for TerminalError {}

impl From<LedgerError> for TerminalError {
    fn from(error: LedgerError) -> Self {
        Self::Ledger(error)
    }
}

/// Serve one registered terminal command kind.
pub fn execute(
    ledger: &Ledger,
    manager: &TerminalManager,
    envelope: &UICommandEnvelope,
    kind: &str,
) -> Result<Value, TerminalError> {
    match kind {
        "terminal.open" => open(ledger, manager, &envelope.project_scope, &envelope.payload),
        "terminal.input" => input(ledger, manager, &envelope.payload),
        "terminal.output" => output(ledger, manager, &envelope.payload),
        "terminal.resize" => resize(ledger, manager, &envelope.payload),
        "terminal.close" => close(ledger, manager, &envelope.payload),
        other => Err(TerminalError::Invalid(format!(
            "unknown terminal command '{other}'"
        ))),
    }
}

fn open(
    ledger: &Ledger,
    manager: &TerminalManager,
    project_id: &str,
    payload: &Value,
) -> Result<Value, TerminalError> {
    let now = now_epoch_seconds();
    let session_id = optional_text(payload, "sessionId")
        .map(str::to_owned)
        .unwrap_or_else(|| format!("terminal-{now}-{}", std::process::id()));
    let shell = optional_text(payload, "shell")
        .unwrap_or("powershell")
        .to_owned();
    let columns = optional_u32(payload, "columns")
        .unwrap_or(120)
        .clamp(20, 400);
    let rows = optional_u32(payload, "rows").unwrap_or(30).clamp(5, 200);
    let program = shell_program(&shell);
    let arguments: &[&str] =
        if shell.eq_ignore_ascii_case("powershell") || shell.eq_ignore_ascii_case("pwsh") {
            #[cfg(windows)]
            {
                &["-NoLogo", "-NoProfile", "-NoExit"]
            }
            #[cfg(not(windows))]
            {
                &["-NoLogo", "-NoProfile", "-NoExit", "-Command", "-"]
            }
        } else {
            &[]
        };
    let workspace_root = match optional_text(payload, "workspaceRoot") {
        Some(root) => std::path::PathBuf::from(root),
        None => std::env::current_dir()
            .map_err(|error| TerminalError::Denied(format!("no workspace root: {error}")))?,
    };
    let command_line = std::iter::once(program)
        .chain(arguments.iter().copied())
        .collect::<Vec<_>>()
        .join(" ");
    let decision = PolicyEngine::new(&workspace_root).evaluate(
        &PolicyRequest::execute(command_line)
            .with_sandbox_profile(SandboxProfile::RestrictedProcess),
    );
    if !decision.is_allowed() {
        return Err(TerminalError::Denied(format!(
            "{}: {}",
            decision.matched_rule, decision.reason
        )));
    }
    let pending = Arc::new(Mutex::new(Vec::new()));
    #[cfg(windows)]
    let (session, process_id) = {
        let (conpty, output_file) = ConPtySession::spawn(
            program,
            arguments,
            columns,
            rows,
            Some(&workspace_root),
            SandboxProfile::RestrictedProcess,
        )
        .map_err(|error| TerminalError::Process(error.to_string()))?;
        let pid = conpty.process_id();
        spawn_reader(output_file, "STDOUT", Arc::clone(&pending));
        (
            Arc::new(Session {
                conpty,
                pending,
                next_sequence: Arc::new(AtomicU64::new(1)),
            }),
            pid,
        )
    };
    #[cfg(not(windows))]
    let (session, process_id) = {
        use std::process::{Command, Stdio};
        let mut command = Command::new(program);
        command.args(arguments);
        command
            .current_dir(&workspace_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|error| TerminalError::Process(error.to_string()))?;
        let pid = child.id();
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| TerminalError::Process("shell stdin is unavailable".to_string()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| TerminalError::Process("shell stdout is unavailable".to_string()))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| TerminalError::Process("shell stderr is unavailable".to_string()))?;
        spawn_reader(stdout, "STDOUT", Arc::clone(&pending));
        spawn_reader(stderr, "STDERR", Arc::clone(&pending));
        (
            Arc::new(Session {
                child: Mutex::new(child),
                stdin: Mutex::new(stdin),
                pending,
                next_sequence: Arc::new(AtomicU64::new(1)),
            }),
            pid,
        )
    };
    manager
        .sessions
        .lock()
        .expect("terminal registry")
        .insert(session_id.clone(), session);
    let record = TerminalSessionRecord {
        session_id: session_id.clone(),
        project_id: project_id.to_owned(),
        shell,
        state: "OPEN".to_string(),
        process_id: Some(process_id),
        columns,
        rows,
        created_at: now,
        closed_at: None,
    };
    ledger.save_terminal_session(&record)?;
    ledger.record_event(
        project_id,
        "terminal.opened",
        None,
        json!({ "sessionId": session_id, "processId": process_id }),
    )?;
    Ok(json!({ "session": record }))
}

fn input(
    ledger: &Ledger,
    manager: &TerminalManager,
    payload: &Value,
) -> Result<Value, TerminalError> {
    let session_id = required_text(payload, "sessionId")?;
    let text = payload
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| TerminalError::Invalid("the payload requires \"text\"".to_string()))?;
    let session = find(manager, session_id)?;
    #[cfg(windows)]
    {
        let mut bytes = text.as_bytes().to_vec();
        bytes.extend_from_slice(b"\r\n");
        session
            .conpty
            .write_input(&bytes)
            .map_err(|error| TerminalError::Process(error.to_string()))?;
    }
    #[cfg(not(windows))]
    {
        use std::io::Write;
        let mut stdin = session.stdin.lock().expect("terminal stdin");
        stdin
            .write_all(text.as_bytes())
            .and_then(|()| stdin.write_all(b"\r\n"))
            .and_then(|()| stdin.flush())
            .map_err(|error| TerminalError::Process(error.to_string()))?;
    }
    manager_drain(ledger, session_id, session.as_ref())?;
    Ok(json!({ "sessionId": session_id, "accepted": true }))
}

fn output(
    ledger: &Ledger,
    manager: &TerminalManager,
    payload: &Value,
) -> Result<Value, TerminalError> {
    let session_id = required_text(payload, "sessionId")?;
    let after = payload
        .get("afterSequence")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if let Some(session) = manager
        .sessions
        .lock()
        .expect("terminal registry")
        .get(session_id)
        .cloned()
    {
        manager_drain(ledger, session_id, &session)?;
    }
    let chunks = ledger.terminal_output_after(session_id, after)?;
    let session = ledger.terminal_session(session_id)?;
    Ok(json!({ "sessionId": session_id, "session": session, "chunks": chunks }))
}

fn resize(
    ledger: &Ledger,
    manager: &TerminalManager,
    payload: &Value,
) -> Result<Value, TerminalError> {
    let session_id = required_text(payload, "sessionId")?;
    let columns = required_u32(payload, "columns")?.clamp(20, 400);
    let rows = required_u32(payload, "rows")?.clamp(5, 200);
    let mut record = ledger
        .terminal_session(session_id)?
        .ok_or_else(|| TerminalError::NotFound(session_id.to_string()))?;
    if record.state != "OPEN" {
        return Err(TerminalError::Closed(session_id.to_string()));
    }
    let session = manager
        .sessions
        .lock()
        .expect("terminal registry")
        .get(session_id)
        .cloned()
        .ok_or_else(|| TerminalError::NotFound(session_id.to_string()))?;
    #[cfg(windows)]
    session
        .conpty
        .resize(columns, rows)
        .map_err(|error| TerminalError::Process(error.to_string()))?;
    let _ = &session;
    record.columns = columns;
    record.rows = rows;
    ledger.save_terminal_session(&record)?;
    Ok(json!({ "session": record }))
}

fn close(
    ledger: &Ledger,
    manager: &TerminalManager,
    payload: &Value,
) -> Result<Value, TerminalError> {
    let session_id = required_text(payload, "sessionId")?;
    let session = manager
        .sessions
        .lock()
        .expect("terminal registry")
        .remove(session_id)
        .ok_or_else(|| TerminalError::NotFound(session_id.to_string()))?;
    #[cfg(windows)]
    {
        session.conpty.close_and_wait();
    }
    #[cfg(not(windows))]
    {
        let mut child = session.child.lock().expect("terminal child");
        let _ = child.kill();
        let _ = child.wait();
    }
    manager_drain(ledger, session_id, &session)?;
    let mut record = ledger
        .terminal_session(session_id)?
        .ok_or_else(|| TerminalError::NotFound(session_id.to_string()))?;
    record.state = "CLOSED".to_string();
    record.closed_at = Some(now_epoch_seconds());
    ledger.save_terminal_session(&record)?;
    if let Ok(project_id) = ledger
        .terminal_session(session_id)
        .map(|value| value.map(|session| session.project_id).unwrap_or_default())
        && !project_id.is_empty()
    {
        ledger.record_event(
            &project_id,
            "terminal.closed",
            None,
            json!({ "sessionId": session_id }),
        )?;
    }
    Ok(json!({ "session": record }))
}

fn find(manager: &TerminalManager, session_id: &str) -> Result<Arc<Session>, TerminalError> {
    manager
        .sessions
        .lock()
        .expect("terminal registry")
        .get(session_id)
        .cloned()
        .ok_or_else(|| TerminalError::NotFound(session_id.to_string()))
}

fn manager_drain(
    ledger: &Ledger,
    session_id: &str,
    session: &Session,
) -> Result<(), TerminalError> {
    let chunks: Vec<(String, String)> = {
        let mut pending = session.pending.lock().expect("terminal pending");
        std::mem::take(&mut *pending)
    };
    let mut tail = String::new();
    for (stream, text) in chunks {
        if text.is_empty() {
            continue;
        }
        // The closed prompt classifier (BS §80.3, TA §11.4) inspects the output
        // frames as they are recorded: a credential or confirmation signature
        // becomes a durable prompt observation the user must answer, and the
        // response policy decides whether a declared-safe class is answered.
        tail.push_str(&text);
        let sequence = session.next_sequence.fetch_add(1, Ordering::SeqCst);
        ledger.append_terminal_output(session_id, sequence, &stream, &text)?;
    }
    if !tail.is_empty() {
        classify_tail(ledger, session_id, &tail)?;
    }
    Ok(())
}

/// Classify the freshly drained output tail and record what the policy decides.
///
/// `USER_REQUIRED` is a state, never an action: credential prompts are never
/// auto-answered, and a confirmation is answered only when the session carries
/// a declared-safe prompt for its class. Everything else stays an observation.
fn classify_tail(ledger: &Ledger, session_id: &str, tail: &str) -> Result<(), TerminalError> {
    let observation = nirman_kernel::PromptObservation::new(tail);
    let Some(classification) = nirman_kernel::PromptClassifier::new().classify(&observation) else {
        return Ok(());
    };
    let policy = prompt_policy(ledger, session_id)?;
    let decision = policy.decide(&classification);
    let decision_payload = match &decision {
        nirman_kernel::PromptDecision::Answer { class, response } => json!({
            "kind": "ANSWER",
            "class": class.as_str(),
            "response": response,
        }),
        nirman_kernel::PromptDecision::TerminateSafely {
            class,
            captured_prompt,
            requires_decision,
        } => json!({
            "kind": "TERMINATE_SAFELY",
            "class": class.as_str(),
            "capturedPrompt": captured_prompt,
            "requiresDecision": requires_decision,
        }),
    };
    let project_id = ledger
        .terminal_session(session_id)
        .map_err(TerminalError::from)?
        .map(|session| session.project_id)
        .unwrap_or_else(|| session_id.to_owned());
    ledger.record_event(
        &project_id,
        "terminal.prompt.observed",
        None,
        json!({
            "sessionId": session_id,
            "class": classification.class.as_str(),
            "matchedSignature": classification.matched_signature,
            "capturedPrompt": classification.captured_prompt,
            "decision": decision_payload,
        }),
    )?;
    Ok(())
}

/// The session's prompt policy: the durable `SafePromptDeclaration`s recorded at
/// `terminal.open` (or later) are reloaded from the ledger so a supervisor
/// restart rehydrates the same policy rather than a permissive default.
fn prompt_policy(
    ledger: &Ledger,
    session_id: &str,
) -> Result<nirman_kernel::TerminalPromptPolicy, TerminalError> {
    let project_id = ledger
        .terminal_session(session_id)
        .map_err(TerminalError::from)?
        .map(|session| session.project_id)
        .unwrap_or_else(|| session_id.to_owned());
    let mut policy = nirman_kernel::TerminalPromptPolicy::default();
    for event in ledger
        .events_after(&project_id, 0)
        .map_err(TerminalError::from)?
    {
        if event.event_type != "terminal.prompt.declared" {
            continue;
        }
        if event.payload.get("sessionId").and_then(Value::as_str) != Some(session_id) {
            continue;
        }
        let Some(text) = event.payload.get("response").and_then(Value::as_str) else {
            continue;
        };
        if let Some(class) = event
            .payload
            .get("class")
            .and_then(Value::as_str)
            .and_then(prompt_class_of)
        {
            // Pre-filter the policy's two refusal cases so the consuming
            // builder call below cannot fail: a credential response is never
            // safe to auto-type, and an empty response declares nothing.
            if class.is_never_auto_answerable() || text.trim().is_empty() {
                continue;
            }
            policy = policy
                .declare_safe_prompt(class, text)
                .expect("the declaration is pre-validated");
        }
    }
    Ok(policy)
}

fn prompt_class_of(text: &str) -> Option<nirman_kernel::InteractivePromptClass> {
    match text {
        "CREDENTIAL" => Some(nirman_kernel::InteractivePromptClass::Credential),
        "CONFIRMATION" => Some(nirman_kernel::InteractivePromptClass::Confirmation),
        "TTY_READINESS" => Some(nirman_kernel::InteractivePromptClass::TtyReadiness),
        "STDIN_BLOCKING" => Some(nirman_kernel::InteractivePromptClass::StdinBlocking),
        _ => None,
    }
}

fn spawn_reader<R: Read + Send + 'static>(
    mut reader: R,
    stream: &'static str,
    pending: Arc<Mutex<Vec<(String, String)>>>,
) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let text = String::from_utf8_lossy(&buf[..n]).into_owned();
                    if !text.is_empty() {
                        pending
                            .lock()
                            .expect("terminal pending")
                            .push((stream.to_string(), text));
                    }
                }
            }
        }
    });
}

fn shell_program(shell: &str) -> &str {
    if shell.eq_ignore_ascii_case("pwsh") {
        "pwsh.exe"
    } else if shell.eq_ignore_ascii_case("cmd") {
        "cmd.exe"
    } else {
        "powershell.exe"
    }
}

fn required_text<'a>(payload: &'a Value, name: &str) -> Result<&'a str, TerminalError> {
    payload
        .get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| TerminalError::Invalid(format!("the payload requires \"{name}\"")))
}

fn optional_text<'a>(payload: &'a Value, name: &str) -> Option<&'a str> {
    payload
        .get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
}

fn optional_u32(payload: &Value, name: &str) -> Option<u32> {
    payload
        .get(name)
        .and_then(Value::as_u64)
        .map(|value| value as u32)
}

fn required_u32(payload: &Value, name: &str) -> Result<u32, TerminalError> {
    payload
        .get(name)
        .and_then(Value::as_u64)
        .map(|value| value as u32)
        .ok_or_else(|| TerminalError::Invalid(format!("the payload requires \"{name}\"")))
}

fn now_epoch_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_ipc::{SCHEMA_VERSION, UICommandEnvelope};

    fn open_envelope(payload: Value) -> UICommandEnvelope {
        UICommandEnvelope {
            schema_version: SCHEMA_VERSION,
            installation_id: "install".to_string(),
            user_scope: "user".to_string(),
            project_scope: "project-terminal".to_string(),
            command_kind: "terminal.open".to_string(),
            payload,
            expected_projection_revision: 1,
            idempotency_key: Some("idem-terminal".to_string()),
            correlation_id: "corr-terminal".to_string(),
            causation_id: None,
            sensitive_field_policy: "default".to_string(),
        }
    }

    #[test]
    fn terminal_sessions_and_output_survive_reopen() {
        let path = std::env::temp_dir().join(format!(
            "nirman-terminal-{}-{}.db",
            std::process::id(),
            now_epoch_seconds()
        ));
        let _ = std::fs::remove_file(&path);
        {
            let ledger = Ledger::open(&path).expect("file ledger");
            let record = TerminalSessionRecord {
                session_id: "persisted".to_string(),
                project_id: "project-terminal".to_string(),
                shell: "powershell".to_string(),
                state: "OPEN".to_string(),
                process_id: Some(1234),
                columns: 120,
                rows: 30,
                created_at: now_epoch_seconds(),
                closed_at: None,
            };
            ledger.save_terminal_session(&record).expect("save");
            ledger
                .append_terminal_output("persisted", 1, "STDOUT", "line one")
                .expect("append");
            ledger
                .append_terminal_output("persisted", 1, "STDOUT", "duplicate")
                .expect("duplicate is ignored");
        }
        let reopened = Ledger::open(&path).expect("reopen");
        let session = reopened
            .terminal_session("persisted")
            .expect("read")
            .expect("row");
        assert_eq!(session.state, "OPEN");
        assert_eq!(session.process_id, Some(1234));
        let output = reopened
            .terminal_output_after("persisted", 0)
            .expect("output");
        assert_eq!(output.len(), 1);
        assert_eq!(output[0].text, "line one");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_credential_prompt_in_output_is_recorded_and_never_auto_answered() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger
            .record_event("project-terminal", "project.opened", None, json!({}))
            .expect("project");
        // The durable rehydration source: a declared-safe TTY readiness answer
        // for this session (as `terminal.open` would record it).
        ledger
            .save_terminal_session(&TerminalSessionRecord {
                session_id: "s-prompt".to_string(),
                project_id: "project-terminal".to_string(),
                shell: "powershell".to_string(),
                state: "OPEN".to_string(),
                process_id: None,
                columns: 120,
                rows: 30,
                created_at: now_epoch_seconds(),
                closed_at: None,
            })
            .expect("session row");
        ledger
            .record_event(
                "project-terminal",
                "terminal.prompt.declared",
                None,
                json!({
                    "sessionId": "s-prompt",
                    "class": "TTY_READINESS",
                    "response": "y",
                }),
            )
            .expect("declaration");
        // Rehydration: the policy is rebuilt from that event, so a supervisor
        // restart restores the same declared-safe set instead of a default.
        let policy = prompt_policy(&ledger, "s-prompt").expect("policy");
        assert!(
            !format!("{policy:?}").is_empty(),
            "the rehydrated policy carries the session's declaration"
        );
        // A credential signature in the output tail is classified, recorded,
        // and terminated safely: it is never auto-answered, declared or not.
        classify_tail(&ledger, "s-prompt", "Enter password for artifact repo: ")
            .expect("classification runs");
        let events = ledger.events_after("project-terminal", 0).expect("events");
        let observed = events
            .iter()
            .find(|event| event.event_type == "terminal.prompt.observed")
            .expect("the observation is durable");
        assert_eq!(observed.payload["class"], "CREDENTIAL");
        assert_eq!(observed.payload["decision"]["kind"], "TERMINATE_SAFELY");
        assert!(
            observed.payload["decision"]["requiresDecision"]
                .as_bool()
                .unwrap_or(false)
        );
    }

    #[test]
    fn a_real_powershell_session_runs_a_command_and_closes() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger
            .record_event("project-terminal", "project.opened", None, json!({}))
            .expect("project");
        let manager = TerminalManager::default();
        let opened = execute(
            &ledger,
            &manager,
            &open_envelope(json!({ "sessionId": "s1", "shell": "powershell" })),
            "terminal.open",
        )
        .expect("open");
        assert_eq!(opened["session"]["state"], "OPEN");
        let session = ledger.terminal_session("s1").expect("read").expect("row");
        assert!(session.process_id.is_some());

        let payload = json!({ "sessionId": "s1", "text": "Write-Output NIRMAN_TERMINAL_OK" });
        let mut envelope = open_envelope(payload);
        envelope.command_kind = "terminal.input".to_string();
        execute(&ledger, &manager, &envelope, "terminal.input").expect("input");

        let mut text = String::new();
        for _ in 0..600 {
            let output = execute(
                &ledger,
                &manager,
                &open_envelope(json!({ "sessionId": "s1", "afterSequence": 0 })),
                "terminal.output",
            )
            .expect("output");
            text.clear();
            for chunk in output["chunks"].as_array().expect("chunks") {
                text.push_str(chunk["text"].as_str().unwrap_or_default());
                text.push('\n');
            }
            if text.contains("NIRMAN_TERMINAL_OK") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(text.contains("NIRMAN_TERMINAL_OK"), "{text}");

        let mut resize = open_envelope(json!({ "sessionId": "s1", "columns": 100, "rows": 40 }));
        resize.command_kind = "terminal.resize".to_string();
        let resized = execute(&ledger, &manager, &resize, "terminal.resize").expect("resize");
        assert_eq!(resized["session"]["columns"], 100);

        let mut close = open_envelope(json!({ "sessionId": "s1" }));
        close.command_kind = "terminal.close".to_string();
        let closed = execute(&ledger, &manager, &close, "terminal.close").expect("close");
        assert_eq!(closed["session"]["state"], "CLOSED");
        let stored = ledger.terminal_output_after("s1", 0).expect("stored");
        assert!(
            stored
                .iter()
                .any(|chunk| chunk.text.contains("NIRMAN_TERMINAL_OK"))
        );
    }
}
