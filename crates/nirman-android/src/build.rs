//! Android build execution and Gradle diagnostics (M5; TA §3.4, §49; BS §42).
//!
//! [`ProcessRunner`] abstracts process execution so a build can be exercised
//! without a toolchain; [`StdProcessRunner`] is the real implementation. The
//! runner is responsible for *process-tree* termination on timeout or
//! cancellation, but it is not a sandbox: assigning the child to a Windows Job
//! Object, restricting handles, and enforcing the workspace boundary for the
//! child are the supervisor's responsibility (TA §3.5, §49), and this module
//! does not pretend otherwise. On Windows tree termination is delegated to
//! `taskkill /T /F /PID`; on other hosts only the direct child is killed.
//!
//! [`GradleBuildExecutor`] validates that the working directory is inside the
//! declared workspace, passes every argument as a separate `argv` entry (never
//! through a shell), classifies the outcome, parses Gradle's output into
//! structured diagnostics with credential-shaped values redacted, and lists the
//! artifacts found under `build/outputs` inside the workspace.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The default output-size limit of a captured stream: four mebibytes.
pub const DEFAULT_MAX_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

/// How often a running child is polled for exit, timeout, and cancellation.
pub const PROCESS_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// The deepest directory level the artifact scan descends.
pub const MAX_ARTIFACT_SCAN_DEPTH: usize = 16;

/// The Gradle flags every invocation carries: plain console output for the
/// parser and no long-lived daemon, so the process tree the runner terminates
/// is the tree Gradle created for this build.
pub const GRADLE_BASE_ARGS: [&str; 2] = ["--console=plain", "--no-daemon"];

// ---------------------------------------------------------------------------
// Process execution
// ---------------------------------------------------------------------------

/// A cooperative cancellation signal shared with a running process.
#[derive(Debug, Clone, Default)]
pub struct CancelFlag {
    flag: Arc<AtomicBool>,
}

impl CancelFlag {
    /// A flag that is not yet set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Request cancellation. The runner terminates the process tree at its next
    /// poll; the call itself never blocks.
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }

    /// Whether cancellation has been requested.
    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }
}

/// One command to run, with no shell in between.
#[derive(Debug, Clone)]
pub struct ProcessRequest {
    /// The executable to run.
    pub program: PathBuf,
    /// The arguments, each passed as one `argv` entry.
    pub args: Vec<String>,
    /// The working directory.
    pub cwd: PathBuf,
    /// The wall-clock limit; `None` runs without a timeout.
    pub timeout: Option<Duration>,
    /// The cancellation signal, when the caller has one.
    pub cancel: Option<CancelFlag>,
    /// Environment variables set for the child only, never for the host.
    /// The child still inherits the parent environment; a later duplicate key
    /// wins. The supervisor's full environment filtering is the boundary
    /// (TA §9.2, §49.4).
    pub env: Vec<(String, String)>,
    /// The per-stream byte limit after which output is discarded and flagged
    /// truncated. Reading continues so the child never blocks on a full pipe.
    pub max_output_bytes: usize,
}

impl ProcessRequest {
    /// A request for `program` in `cwd` with no arguments, no timeout, and the
    /// default output limit.
    pub fn new(program: impl Into<PathBuf>, cwd: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            cwd: cwd.into(),
            timeout: None,
            cancel: None,
            env: Vec::new(),
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
        }
    }

    /// Append one argument.
    pub fn arg(mut self, argument: impl Into<String>) -> Self {
        self.args.push(argument.into());
        self
    }

    /// Append several arguments.
    pub fn args<I, S>(mut self, arguments: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(arguments.into_iter().map(Into::into));
        self
    }

    /// Set the wall-clock limit.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Attach a cancellation signal.
    pub fn with_cancel(mut self, cancel: CancelFlag) -> Self {
        self.cancel = Some(cancel);
        self
    }

    /// Add one environment variable for the child process only.
    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    /// Add several environment variables for the child process only.
    pub fn envs<I, K, V>(mut self, variables: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        self.env.extend(
            variables
                .into_iter()
                .map(|(key, value)| (key.into(), value.into())),
        );
        self
    }

    /// Set the per-stream output limit.
    pub fn with_max_output_bytes(mut self, limit: usize) -> Self {
        self.max_output_bytes = limit;
        self
    }

    /// Reject a request that cannot be executed.
    pub fn validate(&self) -> Result<(), ProcessRunError> {
        if self.program.as_os_str().is_empty() {
            return Err(ProcessRunError::InvalidRequest(
                "the program is empty".to_string(),
            ));
        }
        if !self.cwd.is_dir() {
            return Err(ProcessRunError::InvalidRequest(format!(
                "the working directory {} is not a directory",
                self.cwd.display()
            )));
        }
        if self.max_output_bytes == 0 {
            return Err(ProcessRunError::InvalidRequest(
                "the output limit is zero".to_string(),
            ));
        }
        for (key, value) in &self.env {
            if key.is_empty() || key.contains(['=', '\0']) {
                return Err(ProcessRunError::InvalidRequest(format!(
                    "the environment variable name {key:?} is invalid"
                )));
            }
            if value.contains('\0') {
                return Err(ProcessRunError::InvalidRequest(format!(
                    "the value of the environment variable {key:?} contains a NUL"
                )));
            }
        }
        Ok(())
    }
}

/// The captured result of a finished process.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessOutput {
    /// The exit code, or `None` when the process was killed without one.
    pub exit_code: Option<i32>,
    /// Captured standard output, possibly truncated.
    pub stdout: String,
    /// Captured standard error, possibly truncated.
    pub stderr: String,
    /// Whether the timeout fired and the process tree was terminated.
    pub timed_out: bool,
    /// Whether cancellation was observed and the process tree was terminated.
    pub cancelled: bool,
    /// Whether standard output exceeded the limit and was discarded past it.
    pub stdout_truncated: bool,
    /// Whether standard error exceeded the limit and was discarded past it.
    pub stderr_truncated: bool,
    /// The wall-clock duration of the run, in milliseconds.
    pub duration_ms: u64,
}

impl ProcessOutput {
    /// Standard output followed by standard error, for classification.
    pub fn combined(&self) -> String {
        format!("{}\n{}", self.stdout, self.stderr)
    }

    /// Whether the process exited with code zero.
    pub fn succeeded(&self) -> bool {
        self.exit_code == Some(0) && !self.timed_out && !self.cancelled
    }
}

/// Why a process could not be run or observed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessRunError {
    /// The request is unusable (empty program, missing working directory, zero
    /// output limit).
    InvalidRequest(String),
    /// The process could not be started. `not_found` distinguishes a missing
    /// executable from a permission or other spawn failure.
    SpawnFailed {
        /// The program that was requested.
        program: String,
        /// The operating-system message.
        message: String,
        /// Whether the executable was not found.
        not_found: bool,
    },
    /// An operating-system error while observing the running process.
    Io(String),
}

impl ProcessRunError {
    /// A stable code for logs and typed errors.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidRequest(_) => "PROCESS_INVALID_REQUEST",
            Self::SpawnFailed { .. } => "PROCESS_SPAWN_FAILED",
            Self::Io(_) => "PROCESS_IO_FAILED",
        }
    }
}

/// Runs one command and captures its separated output.
///
/// Implementations must terminate the *process tree* when the timeout fires or
/// the cancellation flag is set, and must never pass arguments through a shell.
pub trait ProcessRunner {
    /// Run `request` to completion, timeout, or cancellation.
    fn run(&self, request: &ProcessRequest) -> Result<ProcessOutput, ProcessRunError>;
}

/// The real runner: [`std::process::Command`] with piped, separately captured
/// streams.
///
/// The child inherits this process's environment (Gradle needs `JAVA_HOME` and
/// `ANDROID_HOME`) and receives no standard input. Job Object assignment is the
/// supervisor's responsibility and is deliberately not performed here.
#[derive(Debug, Clone, Copy, Default)]
pub struct StdProcessRunner;

impl ProcessRunner for StdProcessRunner {
    fn run(&self, request: &ProcessRequest) -> Result<ProcessOutput, ProcessRunError> {
        request.validate()?;
        let started = Instant::now();
        let mut command = Command::new(&request.program);
        command
            .args(&request.args)
            .envs(request.env.iter().map(|(key, value)| (key, value)))
            .current_dir(&request.cwd);
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| ProcessRunError::SpawnFailed {
                program: request.program.display().to_string(),
                message: error.to_string(),
                not_found: error.kind() == std::io::ErrorKind::NotFound,
            })?;
        let pid = child.id();
        let stdout_pipe = child.stdout.take().ok_or_else(|| {
            ProcessRunError::Io("the standard-output pipe is unavailable".to_string())
        })?;
        let stderr_pipe = child.stderr.take().ok_or_else(|| {
            ProcessRunError::Io("the standard-error pipe is unavailable".to_string())
        })?;
        let limit = request.max_output_bytes;
        let stdout_reader = std::thread::spawn(move || drain(stdout_pipe, limit));
        let stderr_reader = std::thread::spawn(move || drain(stderr_pipe, limit));

        let mut timed_out = false;
        let mut cancelled = false;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => {}
                Err(error) => {
                    terminate_tree(pid, &mut child);
                    let _ = child.wait();
                    return Err(ProcessRunError::Io(error.to_string()));
                }
            }
            if request
                .cancel
                .as_ref()
                .is_some_and(CancelFlag::is_cancelled)
            {
                cancelled = true;
                terminate_tree(pid, &mut child);
                break child.wait().ok();
            }
            if let Some(timeout) = request.timeout.filter(|timeout| !timeout.is_zero())
                && started.elapsed() >= timeout
            {
                timed_out = true;
                terminate_tree(pid, &mut child);
                break child.wait().ok();
            }
            std::thread::sleep(PROCESS_POLL_INTERVAL);
        };
        let (stdout, stdout_truncated) = stdout_reader
            .join()
            .unwrap_or_else(|_| (String::new(), false));
        let (stderr, stderr_truncated) = stderr_reader
            .join()
            .unwrap_or_else(|_| (String::new(), false));
        Ok(ProcessOutput {
            exit_code: status.and_then(|status| status.code()),
            stdout,
            stderr,
            timed_out,
            cancelled,
            stdout_truncated,
            stderr_truncated,
            duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        })
    }
}

/// Read a pipe to end of stream, keeping at most `limit` bytes and flagging
/// whether anything was discarded. Reading continues past the limit so the
/// child never blocks on a full pipe.
fn drain(mut reader: impl Read, limit: usize) -> (String, bool) {
    let mut kept: Vec<u8> = Vec::new();
    let mut truncated = false;
    let mut buffer = [0u8; 8192];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                let remaining = limit.saturating_sub(kept.len());
                let take = remaining.min(read);
                kept.extend_from_slice(&buffer[..take]);
                if take < read {
                    truncated = true;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    (String::from_utf8_lossy(&kept).into_owned(), truncated)
}

/// Terminate the child and its descendants.
///
/// On Windows `taskkill /T /F` walks the process tree; elsewhere only the direct
/// child is killed, because this module creates no process group. The caller's
/// supervisor owns stronger containment (Job Objects on Windows).
fn terminate_tree(pid: u32, child: &mut Child) {
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
    }
    let _ = child.kill();
}

// ---------------------------------------------------------------------------
// Gradle diagnostics
// ---------------------------------------------------------------------------

/// The classification of a Gradle invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BuildClassification {
    /// Gradle exited zero and reported `BUILD SUCCESSFUL`.
    Success,
    /// Gradle failed, or reported `BUILD FAILED`.
    BuildFailed,
    /// The timeout fired and the process tree was terminated.
    Timeout,
    /// Cancellation was observed and the process tree was terminated.
    Cancelled,
    /// The Gradle or Java toolchain could not be found or started.
    UnavailableToolchain,
    /// A host process (typically security software) held a file lock the
    /// build needed. Retryable after a short wait, and never a compilation
    /// error (build spec §79.15).
    ScannerFileLock,
}

impl BuildClassification {
    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "SUCCESS",
            Self::BuildFailed => "BUILD_FAILED",
            Self::Timeout => "TIMEOUT",
            Self::Cancelled => "CANCELLED",
            Self::UnavailableToolchain => "UNAVAILABLE_TOOLCHAIN",
            Self::ScannerFileLock => "SCANNER_FILE_LOCK",
        }
    }

    /// Whether the same inputs may be retried unchanged.
    ///
    /// Only a file lock is: the holder is another process, so the build
    /// itself was not at fault and a retry after a short wait is the right
    /// response (build spec §79.15).
    pub fn is_retryable(self) -> bool {
        matches!(self, Self::ScannerFileLock)
    }

    /// Whether the build completed successfully.
    pub fn is_success(self) -> bool {
        matches!(self, Self::Success)
    }
}

/// The state Gradle reported for one task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskState {
    /// The task ran.
    Executed,
    /// The task was up to date.
    UpToDate,
    /// The task's output came from the build cache.
    FromCache,
    /// The task had no source to process.
    NoSource,
    /// The task was skipped.
    Skipped,
    /// The task failed.
    Failed,
}

/// One Gradle task observed in the output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskResult {
    /// The task path, for example `:app:compileDebugKotlin`.
    pub path: String,
    /// The last state Gradle reported for it.
    pub state: TaskState,
}

/// The kind of one parsed diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DiagnosticKind {
    /// The `BUILD SUCCESSFUL` marker.
    BuildSuccessful,
    /// The `BUILD FAILED` marker.
    BuildFailed,
    /// A `FAILURE:` reason line.
    FailureReason,
    /// The `* What went wrong:` block.
    WhatWentWrong,
    /// A `file:line[:column]: error:` line.
    FileError,
    /// A task that Gradle reported as failed.
    TaskFailed,
    /// A toolchain-unavailable diagnosis.
    ToolchainUnavailable,
}

/// One structured diagnostic parsed from Gradle output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildDiagnostic {
    /// What kind of diagnostic this is.
    pub kind: DiagnosticKind,
    /// The message, with credential-shaped values redacted.
    pub message: String,
    /// The file the diagnostic names, when it names one.
    pub file: Option<String>,
    /// The one-based line, when the diagnostic names one.
    pub line: Option<u32>,
    /// The one-based column, when the diagnostic names one.
    pub column: Option<u32>,
    /// The task the diagnostic belongs to, when known.
    pub task: Option<String>,
    /// Whether a credential-shaped value was redacted from the message.
    pub redacted: bool,
}

impl BuildDiagnostic {
    fn new(kind: DiagnosticKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            file: None,
            line: None,
            column: None,
            task: None,
            redacted: false,
        }
    }
}

/// The kinds of Android artifact the build output directory can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ArtifactKind {
    /// An installable Android package.
    Apk,
    /// An Android App Bundle.
    Aab,
    /// An Android archive library.
    Aar,
}

impl ArtifactKind {
    /// The kind of a file path, by extension.
    pub fn of(path: &Path) -> Option<Self> {
        match path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("apk") => Some(Self::Apk),
            Some("aab") => Some(Self::Aab),
            Some("aar") => Some(Self::Aar),
            _ => None,
        }
    }
}

/// One artifact found under a `build/outputs` directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildArtifact {
    /// The POSIX-relative path from the workspace root.
    pub relative_path: String,
    /// The artifact kind.
    pub kind: ArtifactKind,
    /// The file size.
    pub size_bytes: u64,
}

/// The structured result of one Gradle invocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildOutcome {
    /// The classification.
    pub classification: BuildClassification,
    /// The exit code, when the process produced one.
    pub exit_code: Option<i32>,
    /// The wall-clock duration, in milliseconds.
    pub duration_ms: u64,
    /// The tasks Gradle reported, sorted by path.
    pub tasks: Vec<TaskResult>,
    /// The parsed diagnostics.
    pub diagnostics: Vec<BuildDiagnostic>,
    /// The artifacts under `build/outputs` in the workspace. They are current
    /// only when `classification` is `SUCCESS`.
    pub artifacts: Vec<BuildArtifact>,
    /// Whether standard output was truncated at the limit.
    pub stdout_truncated: bool,
    /// Whether standard error was truncated at the limit.
    pub stderr_truncated: bool,
}

impl BuildOutcome {
    /// Whether the build succeeded.
    pub fn succeeded(&self) -> bool {
        self.classification.is_success()
    }
}

// ---------------------------------------------------------------------------
// Secret redaction
// ---------------------------------------------------------------------------

/// Words whose presence in a key marks the following value as a credential.
const SENSITIVE_KEYS: [&str; 11] = [
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "api-key",
    "authorization",
    "credential",
    "access_key",
    "private_key",
];

/// Replace credential-shaped values in `line` with `[REDACTED]`.
///
/// A value is redacted when its key (the text before `=` or `:`) contains one of
/// the sensitive words, when it follows a bare sensitive key, or when it follows
/// `Bearer`. The returned flag reports whether anything was replaced.
pub fn redact_secrets(line: &str) -> (String, bool) {
    let spans = word_spans(line);
    let mut output = String::with_capacity(line.len());
    let mut redacted = false;
    let mut cursor = 0;
    let mut redact_next = false;
    for (start, end) in &spans {
        let word = &line[*start..*end];
        output.push_str(&line[cursor..*start]);
        cursor = *end;
        let key = word
            .split(['=', ':'])
            .next()
            .unwrap_or(word)
            .to_ascii_lowercase();
        let sensitive_key = SENSITIVE_KEYS
            .iter()
            .any(|sensitive| key.contains(sensitive));
        let has_separator = word.contains(['=', ':']);
        let is_bearer = word.eq_ignore_ascii_case("bearer");
        if redact_next {
            if is_bearer {
                // `Authorization: Bearer <token>`: keep the scheme word and
                // redact the token that follows it.
                output.push_str(word);
            } else {
                output.push_str("[REDACTED]");
                redacted = true;
                redact_next = false;
            }
        } else if sensitive_key && has_separator {
            let separator = word.find(['=', ':']).map(|index| index + 1).unwrap_or(0);
            output.push_str(&word[..separator]);
            if word.len() > separator {
                output.push_str("[REDACTED]");
                redacted = true;
            } else {
                // A key with no inline value redacts the next word.
                redact_next = true;
            }
        } else {
            output.push_str(word);
            redact_next = is_bearer || (sensitive_key && !has_separator);
        }
    }
    output.push_str(&line[cursor..]);
    (output, redacted)
}

/// The byte spans of the whitespace-separated words of `line`.
fn word_spans(line: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = None;
    for (index, character) in line.char_indices() {
        if character.is_whitespace() {
            if let Some(begin) = start.take() {
                spans.push((begin, index));
            }
        } else if start.is_none() {
            start = Some(index);
        }
    }
    if let Some(begin) = start {
        spans.push((begin, line.len()));
    }
    spans
}

// ---------------------------------------------------------------------------
// Gradle output parsing
// ---------------------------------------------------------------------------

/// Parse Gradle's standard output and standard error into structured
/// diagnostics.
///
/// Recognized forms: `BUILD SUCCESSFUL`, `BUILD FAILED`, `FAILURE: <reason>`,
/// the `* What went wrong:` block, `file:line[:column]: error: <message>` lines
/// (javac and Kotlin), and `> Task <path> [STATE]` lines. Every message is
/// passed through [`redact_secrets`].
pub fn parse_gradle_output(stdout: &str, stderr: &str) -> Vec<BuildDiagnostic> {
    let mut diagnostics = Vec::new();
    for source in [stdout, stderr] {
        parse_lines(source, &mut diagnostics);
    }
    diagnostics
}

fn parse_lines(source: &str, diagnostics: &mut Vec<BuildDiagnostic>) {
    let mut in_what_went_wrong = false;
    let mut block: Vec<String> = Vec::new();
    let mut block_redacted = false;
    for raw in source.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim();
        if in_what_went_wrong {
            if trimmed.starts_with("* ") || trimmed.starts_with("BUILD ") || trimmed.is_empty() {
                flush_what_went_wrong(&mut block, block_redacted, diagnostics);
                in_what_went_wrong = false;
                block_redacted = false;
                if trimmed.is_empty() {
                    continue;
                }
            } else {
                let (redacted_line, redacted) = redact_secrets(trimmed);
                block_redacted |= redacted;
                block.push(redacted_line);
                continue;
            }
        }
        if trimmed == "* What went wrong:" {
            in_what_went_wrong = true;
            continue;
        }
        if let Some(task) = parse_task(trimmed) {
            if task.state == TaskState::Failed {
                let mut diagnostic = BuildDiagnostic::new(
                    DiagnosticKind::TaskFailed,
                    format!("task {} failed", task.path),
                );
                diagnostic.task = Some(task.path.clone());
                diagnostics.push(diagnostic);
            }
            continue;
        }
        if trimmed.starts_with("BUILD SUCCESSFUL") {
            diagnostics.push(BuildDiagnostic::new(
                DiagnosticKind::BuildSuccessful,
                redacted(trimmed),
            ));
            continue;
        }
        if trimmed.starts_with("BUILD FAILED") {
            diagnostics.push(BuildDiagnostic::new(
                DiagnosticKind::BuildFailed,
                redacted(trimmed),
            ));
            continue;
        }
        if let Some(reason) = trimmed.strip_prefix("FAILURE:") {
            diagnostics.push(BuildDiagnostic::new(
                DiagnosticKind::FailureReason,
                redacted(reason.trim()),
            ));
            continue;
        }
        if let Some((file, line_number, column, message)) = parse_file_error(trimmed) {
            let (message, redacted_message) = redact_secrets(&message);
            diagnostics.push(BuildDiagnostic {
                kind: DiagnosticKind::FileError,
                message,
                file: Some(file),
                line: line_number,
                column,
                task: None,
                redacted: redacted_message,
            });
        }
    }
    flush_what_went_wrong(&mut block, block_redacted, diagnostics);
}

fn flush_what_went_wrong(
    block: &mut Vec<String>,
    redacted: bool,
    diagnostics: &mut Vec<BuildDiagnostic>,
) {
    if block.is_empty() {
        return;
    }
    let message = block.join(" ");
    block.clear();
    let mut diagnostic = BuildDiagnostic::new(DiagnosticKind::WhatWentWrong, message);
    diagnostic.redacted = redacted;
    diagnostics.push(diagnostic);
}

/// Redact one line, returning only the text.
fn redacted(line: &str) -> String {
    redact_secrets(line).0
}

/// Parse `> Task :path:name [STATE]`.
fn parse_task(line: &str) -> Option<TaskResult> {
    let rest = line.strip_prefix("> Task ")?;
    let mut parts = rest.split_whitespace();
    let path = parts.next()?.to_string();
    let state = match parts.next() {
        Some("UP-TO-DATE") => TaskState::UpToDate,
        Some("FROM-CACHE") => TaskState::FromCache,
        Some("NO-SOURCE") => TaskState::NoSource,
        Some("SKIPPED") => TaskState::Skipped,
        Some("FAILED") => TaskState::Failed,
        _ => TaskState::Executed,
    };
    Some(TaskResult { path, state })
}

/// Parse `[e: ]file:line[:column]: error: message`.
fn parse_file_error(line: &str) -> Option<(String, Option<u32>, Option<u32>, String)> {
    let marker = line.find("error:")?;
    let mut location = line[..marker].trim();
    for prefix in ["e: ", "w: "] {
        if let Some(rest) = location.strip_prefix(prefix) {
            location = rest.trim();
        }
    }
    if location.is_empty() {
        return None;
    }
    let message = line[marker + "error:".len()..].trim().to_string();
    let mut rest = location.trim_end_matches(':').trim_end();
    let mut numbers: Vec<u32> = Vec::new();
    while numbers.len() < 2 {
        let Some((head, tail)) = rest.rsplit_once(':') else {
            break;
        };
        if tail.is_empty() || !tail.chars().all(|character| character.is_ascii_digit()) {
            break;
        }
        match tail.parse() {
            Ok(number) => numbers.push(number),
            Err(_) => break,
        }
        rest = head;
    }
    let (line_number, column) = match numbers.as_slice() {
        [single] => (Some(*single), None),
        [column, line] => (Some(*line), Some(*column)),
        _ => (None, None),
    };
    let file = rest
        .strip_prefix("file:///")
        .unwrap_or(rest)
        .trim()
        .to_string();
    if file.is_empty() {
        return None;
    }
    Some((file, line_number, column, message))
}

/// Whether the output names a missing Java or Android toolchain.
fn names_missing_toolchain(output: &str) -> bool {
    let lower = output.to_ascii_lowercase();
    [
        "java_home is not set",
        "could not determine java version",
        "unable to locate a java runtime",
        "no java installations",
        "java runtime not found",
        "sdk location not found",
        "android sdk location not found",
        "gradle requires a java",
        "could not find java",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

// ---------------------------------------------------------------------------
// Gradle executor
// ---------------------------------------------------------------------------

/// Why a build could not be started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildExecutorError {
    /// The workspace root is not a directory.
    WorkspaceNotADirectory(String),
    /// The project directory is not inside the declared workspace.
    ProjectOutsideWorkspace {
        /// The project directory.
        project: String,
        /// The declared workspace root.
        workspace: String,
    },
    /// A task name is empty or contains anything but `[A-Za-z0-9:_-]`.
    InvalidTask(String),
    /// The project carries no Gradle wrapper, so the provisioned lane has no
    /// Gradle executable to run.
    GradleWrapperMissing(String),
    /// The runner rejected the request.
    Process(ProcessRunError),
}

impl BuildExecutorError {
    /// A stable code for logs and typed errors.
    pub fn code(&self) -> &'static str {
        match self {
            Self::WorkspaceNotADirectory(_) => "BUILD_WORKSPACE_NOT_A_DIRECTORY",
            Self::ProjectOutsideWorkspace { .. } => "BUILD_PROJECT_OUTSIDE_WORKSPACE",
            Self::InvalidTask(_) => "BUILD_INVALID_TASK",
            Self::GradleWrapperMissing(_) => "BUILD_GRADLE_WRAPPER_MISSING",
            Self::Process(_) => "BUILD_PROCESS_FAILED",
        }
    }
}

impl std::fmt::Display for BuildExecutorError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WorkspaceNotADirectory(path) => {
                write!(formatter, "the workspace {path} is not a directory")
            }
            Self::ProjectOutsideWorkspace { project, workspace } => {
                write!(
                    formatter,
                    "the project directory {project} is outside the workspace {workspace}"
                )
            }
            Self::InvalidTask(task) => write!(formatter, "invalid Gradle task name {task:?}"),
            Self::GradleWrapperMissing(project) => write!(
                formatter,
                "the project {project} has no gradlew/gradlew.bat wrapper"
            ),
            Self::Process(error) => write!(formatter, "the build process failed: {error:?}"),
        }
    }
}

impl std::error::Error for BuildExecutorError {}

/// Runs Gradle tasks in a project directory inside a declared workspace.
///
/// The executor holds no authority beyond the workspace boundary: it refuses a
/// project directory outside the workspace, refuses task names that are not
/// plain Gradle task paths (so no option, shell metacharacter, or path can be
/// smuggled in), and never scans for artifacts outside the workspace.
#[derive(Debug, Clone)]
pub struct GradleBuildExecutor<R> {
    runner: R,
    workspace: PathBuf,
    project_dir: PathBuf,
    gradle: PathBuf,
    timeout: Option<Duration>,
    cancel: Option<CancelFlag>,
    environment: Vec<(String, String)>,
    max_output_bytes: usize,
}

impl<R: ProcessRunner> GradleBuildExecutor<R> {
    /// Bind an executor to `runner`, a workspace root, a project directory
    /// inside it, and the Gradle executable (for example the `gradlew.bat`
    /// wrapper).
    ///
    /// Both directories must exist; they are canonicalized before the
    /// containment check, so a relative path, a `..` segment, or a differently
    /// cased path cannot escape the workspace.
    pub fn new(
        runner: R,
        workspace: impl Into<PathBuf>,
        project_dir: impl Into<PathBuf>,
        gradle: impl Into<PathBuf>,
    ) -> Result<Self, BuildExecutorError> {
        let workspace = workspace.into();
        let project_dir = project_dir.into();
        let canonical_workspace = std::fs::canonicalize(&workspace)
            .ok()
            .filter(|path| path.is_dir())
            .ok_or_else(|| {
                BuildExecutorError::WorkspaceNotADirectory(workspace.display().to_string())
            })?;
        let canonical_project = std::fs::canonicalize(&project_dir).map_err(|_| {
            BuildExecutorError::ProjectOutsideWorkspace {
                project: project_dir.display().to_string(),
                workspace: canonical_workspace.display().to_string(),
            }
        })?;
        if !canonical_project.starts_with(&canonical_workspace) {
            return Err(BuildExecutorError::ProjectOutsideWorkspace {
                project: canonical_project.display().to_string(),
                workspace: canonical_workspace.display().to_string(),
            });
        }
        Ok(Self {
            runner,
            workspace: canonical_workspace,
            project_dir: canonical_project,
            gradle: gradle.into(),
            timeout: None,
            cancel: None,
            environment: Vec::new(),
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
        })
    }

    /// Bind to a project inside a provisioned toolchain: the project's own
    /// wrapper is the Gradle executable and the toolchain's environment
    /// variables are wired into every build process.
    ///
    /// The wrapper is the only Gradle executable the provisioned lane has; a
    /// project without one is refused rather than run against an unknown
    /// host Gradle (TA §49.1, §49.4).
    pub fn for_provisioned(
        runner: R,
        workspace: impl Into<PathBuf>,
        project_dir: impl Into<PathBuf>,
        toolchain: &crate::toolchain::ProvisionedToolchain,
    ) -> Result<Self, BuildExecutorError> {
        let project_dir = project_dir.into();
        let gradle = toolchain.project_wrapper(&project_dir).ok_or_else(|| {
            BuildExecutorError::GradleWrapperMissing(project_dir.display().to_string())
        })?;
        Ok(Self::new(runner, workspace, project_dir, gradle)?
            .with_environment(toolchain.environment_variables()))
    }

    /// Set the environment variables of every build process.
    ///
    /// The values are for the child only. A caller wires them from
    /// [`crate::toolchain::ProvisionedToolchain::environment_variables`], so
    /// the build sees the provisioned JDK and SDK rather than the host PATH
    /// (TA §49.4).
    pub fn with_environment(mut self, variables: Vec<(String, String)>) -> Self {
        self.environment = variables;
        self
    }

    /// The environment variables every build process is given.
    pub fn environment(&self) -> &[(String, String)] {
        &self.environment
    }

    /// Set the build timeout.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Attach a cancellation signal.
    pub fn with_cancel(mut self, cancel: CancelFlag) -> Self {
        self.cancel = Some(cancel);
        self
    }

    /// Set the per-stream output limit.
    pub fn with_max_output_bytes(mut self, limit: usize) -> Self {
        self.max_output_bytes = limit;
        self
    }

    /// The canonical workspace root.
    pub fn workspace(&self) -> &Path {
        &self.workspace
    }

    /// The runner the executor uses.
    ///
    /// Exposed so an adapter bound to this executor runs build tooling such as
    /// `apksigner` through the same runner, and therefore under the same
    /// process rules, instead of taking a second one.
    pub fn runner(&self) -> &R {
        &self.runner
    }

    /// The canonical project directory.
    pub fn project_dir(&self) -> &Path {
        &self.project_dir
    }

    /// Run `tasks` and classify the outcome.
    ///
    /// A Gradle executable that cannot be started yields an
    /// `UNAVAILABLE_TOOLCHAIN` outcome rather than an error, because a missing
    /// toolchain is a diagnosed build result the caller must report. Any other
    /// runner failure is returned as [`BuildExecutorError::Process`].
    pub fn execute(&self, tasks: &[&str]) -> Result<BuildOutcome, BuildExecutorError> {
        if tasks.is_empty() {
            return Err(BuildExecutorError::InvalidTask(
                "at least one task is required".to_string(),
            ));
        }
        for task in tasks {
            validate_task(task)?;
        }
        let mut arguments: Vec<String> = GRADLE_BASE_ARGS
            .iter()
            .map(|arg| (*arg).to_string())
            .collect();
        arguments.extend(tasks.iter().map(|task| (*task).to_string()));
        let mut request = ProcessRequest::new(self.gradle.clone(), self.project_dir.clone())
            .args(arguments)
            .envs(self.environment.clone())
            .with_max_output_bytes(self.max_output_bytes);
        if let Some(timeout) = self.timeout {
            request = request.with_timeout(timeout);
        }
        if let Some(cancel) = &self.cancel {
            request = request.with_cancel(cancel.clone());
        }
        let started = Instant::now();
        let output = match self.runner.run(&request) {
            Ok(output) => output,
            Err(error @ ProcessRunError::SpawnFailed { .. }) => {
                let mut diagnostic =
                    BuildDiagnostic::new(DiagnosticKind::ToolchainUnavailable, describe(&error));
                diagnostic.redacted = false;
                return Ok(BuildOutcome {
                    classification: BuildClassification::UnavailableToolchain,
                    exit_code: None,
                    duration_ms: elapsed_ms(started),
                    tasks: Vec::new(),
                    diagnostics: vec![diagnostic],
                    artifacts: Vec::new(),
                    stdout_truncated: false,
                    stderr_truncated: false,
                });
            }
            Err(error) => return Err(BuildExecutorError::Process(error)),
        };
        let diagnostics = parse_gradle_output(&output.stdout, &output.stderr);
        let classification = classify(&output, &diagnostics);
        let mut tasks = BTreeMap::new();
        for diagnostic in &diagnostics {
            if let Some(task) = &diagnostic.task {
                tasks.insert(task.clone(), TaskState::Failed);
            }
        }
        for line in output.stdout.lines().chain(output.stderr.lines()) {
            if let Some(task) = parse_task(line.trim()) {
                tasks.insert(task.path, task.state);
            }
        }
        Ok(BuildOutcome {
            classification,
            exit_code: output.exit_code,
            duration_ms: elapsed_ms(started),
            tasks: tasks
                .into_iter()
                .map(|(path, state)| TaskResult { path, state })
                .collect(),
            diagnostics,
            artifacts: discover_artifacts(&self.workspace),
            stdout_truncated: output.stdout_truncated,
            stderr_truncated: output.stderr_truncated,
        })
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn describe(error: &ProcessRunError) -> String {
    match error {
        ProcessRunError::InvalidRequest(message) => message.clone(),
        ProcessRunError::SpawnFailed {
            program, message, ..
        } => format!("could not start {program}: {message}"),
        ProcessRunError::Io(message) => message.clone(),
    }
}

fn classify(output: &ProcessOutput, diagnostics: &[BuildDiagnostic]) -> BuildClassification {
    if output.cancelled {
        return BuildClassification::Cancelled;
    }
    if output.timed_out {
        return BuildClassification::Timeout;
    }
    let reported_failure = diagnostics.iter().any(|diagnostic| {
        matches!(
            diagnostic.kind,
            DiagnosticKind::BuildFailed
                | DiagnosticKind::FailureReason
                | DiagnosticKind::TaskFailed
        )
    });
    let reported_success = diagnostics
        .iter()
        .any(|diagnostic| diagnostic.kind == DiagnosticKind::BuildSuccessful);
    // A zero exit code alone is not a successful Gradle build: `Success` means
    // the marker was reported too. When a stream was cut at the output limit
    // the marker may simply not have been captured, so the exit code is the
    // only signal left and the truncation is flagged on the outcome.
    let truncated = output.stdout_truncated || output.stderr_truncated;
    if output.exit_code == Some(0) && !reported_failure && (reported_success || truncated) {
        return BuildClassification::Success;
    }
    if names_missing_toolchain(&output.combined()) {
        return BuildClassification::UnavailableToolchain;
    }
    // A file another process (typically the scanner) holds is not a
    // compilation error: it is classified separately and retried, so the
    // wrong class is never retried blindly (build spec §79.15).
    if names_file_lock_contention(&output.combined()) {
        return BuildClassification::ScannerFileLock;
    }
    BuildClassification::BuildFailed
}

/// Whether the output reports a Windows file lock held by another process.
fn names_file_lock_contention(text: &str) -> bool {
    let lowered = text.to_ascii_lowercase();
    lowered.contains("being used by another process")
        || lowered.contains("sharing violation")
        || lowered.contains("the process cannot access the file")
}

/// Accept only a plain Gradle task path: non-empty and made of `[A-Za-z0-9:_-]`.
///
/// This rejects options (`--init-script`), whitespace, quotes, shell
/// metacharacters, and path separators, so a task can never change the
/// invocation's project directory or run another program.
fn validate_task(task: &str) -> Result<(), BuildExecutorError> {
    let valid = !task.is_empty()
        && !task.starts_with('-')
        && task.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, ':' | '_' | '-')
        });
    if valid {
        Ok(())
    } else {
        Err(BuildExecutorError::InvalidTask(task.to_string()))
    }
}

// ---------------------------------------------------------------------------
// Artifact discovery
// ---------------------------------------------------------------------------

/// Find `.apk`, `.aab`, and `.aar` files under every `build/outputs`
/// directory of `workspace`, sorted by relative path.
///
/// The walk never follows a symbolic link and never leaves the canonical
/// workspace: every candidate file is canonicalized and must still be inside
/// it. Unreadable entries are skipped. This is a read-only observation, not an
/// authority: an artifact is current only when the build that produced it
/// succeeded.
pub fn discover_artifacts(workspace: &Path) -> Vec<BuildArtifact> {
    let Ok(root) = std::fs::canonicalize(workspace) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    walk_for_outputs(&root, &root, 0, &mut found);
    found.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    found
}

fn walk_for_outputs(
    workspace: &Path,
    directory: &Path,
    depth: usize,
    found: &mut Vec<BuildArtifact>,
) {
    if depth > MAX_ARTIFACT_SCAN_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            continue;
        }
        let path = entry.path();
        let is_outputs = path.file_name().is_some_and(|name| name == "outputs")
            && path
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|name| name == "build");
        if is_outputs {
            collect_artifacts(workspace, &path, 0, found);
        } else {
            walk_for_outputs(workspace, &path, depth + 1, found);
        }
    }
}

fn collect_artifacts(
    workspace: &Path,
    directory: &Path,
    depth: usize,
    found: &mut Vec<BuildArtifact>,
) {
    if depth > MAX_ARTIFACT_SCAN_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.file_type().is_symlink() {
            continue;
        }
        let path = entry.path();
        if metadata.is_dir() {
            collect_artifacts(workspace, &path, depth + 1, found);
            continue;
        }
        let Some(kind) = ArtifactKind::of(&path) else {
            continue;
        };
        let Ok(canonical) = std::fs::canonicalize(&path) else {
            continue;
        };
        if !canonical.starts_with(workspace) {
            continue;
        }
        let Ok(relative) = canonical.strip_prefix(workspace) else {
            continue;
        };
        found.push(BuildArtifact {
            relative_path: relative.to_string_lossy().replace('\\', "/"),
            kind,
            size_bytes: metadata.len(),
        });
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    // -- fixtures ---------------------------------------------------------

    struct TempTree {
        root: PathBuf,
    }

    impl TempTree {
        fn new(label: &str) -> Self {
            static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
            let root = std::env::temp_dir().join(format!(
                "nirman-android-build-{label}-{}-{unique}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).expect("the temp root is created");
            Self { root }
        }

        fn dir(&self, relative: &str) -> PathBuf {
            let path = self.root.join(relative);
            std::fs::create_dir_all(&path).expect("the temp directory is created");
            path
        }

        fn file(&self, relative: &str, contents: &[u8]) -> PathBuf {
            let path = self.root.join(relative);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("the parent directory is created");
            }
            std::fs::write(&path, contents).expect("the temp file is written");
            path
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[derive(Debug, Default)]
    struct FakeRunner {
        calls: Mutex<Vec<ProcessRequest>>,
        results: Mutex<VecDeque<Result<ProcessOutput, ProcessRunError>>>,
    }

    impl FakeRunner {
        fn returning(output: ProcessOutput) -> Self {
            let runner = Self::default();
            runner
                .results
                .lock()
                .expect("the results lock is free")
                .push_back(Ok(output));
            runner
        }

        fn failing(error: ProcessRunError) -> Self {
            let runner = Self::default();
            runner
                .results
                .lock()
                .expect("the results lock is free")
                .push_back(Err(error));
            runner
        }
    }

    impl ProcessRunner for FakeRunner {
        fn run(&self, request: &ProcessRequest) -> Result<ProcessOutput, ProcessRunError> {
            self.calls
                .lock()
                .expect("the calls lock is free")
                .push(request.clone());
            self.results
                .lock()
                .expect("the results lock is free")
                .pop_front()
                .unwrap_or_else(|| Ok(ProcessOutput::default()))
        }
    }

    fn output(exit_code: Option<i32>, stdout: &str, stderr: &str) -> ProcessOutput {
        ProcessOutput {
            exit_code,
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
            ..ProcessOutput::default()
        }
    }

    fn executor(runner: FakeRunner, tree: &TempTree) -> (GradleBuildExecutor<FakeRunner>, PathBuf) {
        let project = tree.dir("project");
        let executor =
            GradleBuildExecutor::new(runner, &tree.root, &project, tree.root.join("gradlew.bat"))
                .expect("the executor binds to the workspace");
        (executor, project)
    }

    // -- parsing ----------------------------------------------------------

    #[test]
    fn a_successful_build_parses_tasks_and_finds_artifacts() {
        let tree = TempTree::new("success");
        tree.file(
            "project/app/build/outputs/apk/debug/app-debug.apk",
            b"apk-bytes",
        );
        let runner = FakeRunner::returning(output(
            Some(0),
            "> Task :app:compileDebugKotlin\n\
             > Task :app:packageDebug UP-TO-DATE\n\
             BUILD SUCCESSFUL in 2s\n",
            "",
        ));
        let (executor, _) = executor(runner, &tree);
        let outcome = executor
            .execute(&["assembleDebug"])
            .expect("the build runs");
        assert_eq!(outcome.classification, BuildClassification::Success);
        assert!(outcome.succeeded());
        assert_eq!(outcome.exit_code, Some(0));
        assert_eq!(
            outcome.tasks,
            vec![
                TaskResult {
                    path: ":app:compileDebugKotlin".to_string(),
                    state: TaskState::Executed,
                },
                TaskResult {
                    path: ":app:packageDebug".to_string(),
                    state: TaskState::UpToDate,
                },
            ]
        );
        assert_eq!(
            outcome.artifacts,
            vec![BuildArtifact {
                relative_path: "project/app/build/outputs/apk/debug/app-debug.apk".to_string(),
                kind: ArtifactKind::Apk,
                size_bytes: 9,
            }]
        );
        assert!(
            outcome
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.kind == DiagnosticKind::BuildSuccessful)
        );
    }

    #[test]
    fn a_failed_build_extracts_what_went_wrong_and_file_errors() {
        let tree = TempTree::new("failure");
        let runner = FakeRunner::returning(output(
            Some(1),
            "FAILURE: Build failed with an exception.\n\
             \n\
             * What went wrong:\n\
             Execution failed for task ':app:compileDebugKotlin'.\n\
             > Compilation error. See log for more details\n\
             \n\
             * Try:\n\
             Run with --stacktrace option to get the stack trace.\n\
             \n\
             e: file:///C:/work/MainActivity.kt:12:5: error: unresolved reference: foo\n\
             BUILD FAILED in 3s\n",
            "",
        ));
        let (executor, _) = executor(runner, &tree);
        let outcome = executor
            .execute(&["assembleDebug"])
            .expect("the build runs");
        assert_eq!(outcome.classification, BuildClassification::BuildFailed);

        let what_went_wrong: Vec<&BuildDiagnostic> = outcome
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.kind == DiagnosticKind::WhatWentWrong)
            .collect();
        assert_eq!(what_went_wrong.len(), 1, "{:?}", outcome.diagnostics);
        assert!(
            what_went_wrong[0]
                .message
                .contains("Execution failed for task ':app:compileDebugKotlin'."),
            "{}",
            what_went_wrong[0].message
        );
        assert!(
            !what_went_wrong[0].message.contains("Try:"),
            "the Try block must not leak into the What went wrong block: {}",
            what_went_wrong[0].message
        );

        let file_error = outcome
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.kind == DiagnosticKind::FileError)
            .expect("the Kotlin error is parsed");
        assert_eq!(file_error.file.as_deref(), Some("C:/work/MainActivity.kt"));
        assert_eq!(file_error.line, Some(12));
        assert_eq!(file_error.column, Some(5));
        assert_eq!(file_error.message, "unresolved reference: foo");

        assert!(
            outcome
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.kind == DiagnosticKind::FailureReason)
        );
        assert!(
            outcome
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.kind == DiagnosticKind::BuildFailed)
        );
    }

    #[test]
    fn javac_style_errors_without_a_column_are_parsed() {
        let diagnostics =
            parse_gradle_output("C:\\work\\Main.java:12: error: cannot find symbol\n", "");
        let file_error = diagnostics
            .iter()
            .find(|diagnostic| diagnostic.kind == DiagnosticKind::FileError)
            .expect("the javac error is parsed");
        assert_eq!(file_error.file.as_deref(), Some("C:\\work\\Main.java"));
        assert_eq!(file_error.line, Some(12));
        assert_eq!(file_error.column, None);
        assert_eq!(file_error.message, "cannot find symbol");
    }

    #[test]
    fn a_failed_task_is_recorded_in_the_task_list() {
        let tree = TempTree::new("task-failed");
        let runner = FakeRunner::returning(output(
            Some(1),
            "> Task :app:compileDebugKotlin FAILED\nBUILD FAILED in 1s\n",
            "",
        ));
        let (executor, _) = executor(runner, &tree);
        let outcome = executor
            .execute(&["assembleDebug"])
            .expect("the build runs");
        assert_eq!(outcome.classification, BuildClassification::BuildFailed);
        assert_eq!(
            outcome.tasks,
            vec![TaskResult {
                path: ":app:compileDebugKotlin".to_string(),
                state: TaskState::Failed,
            }]
        );
        assert!(
            outcome
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.kind == DiagnosticKind::TaskFailed)
        );
    }

    #[test]
    fn diagnostics_are_parsed_from_stderr_too() {
        let diagnostics = parse_gradle_output("", "error: something went wrong\n");
        assert!(diagnostics.is_empty(), "a bare error line has no location");

        let diagnostics =
            parse_gradle_output("", "C:\\work\\Main.kt:3:1: error: expected declaration\n");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].kind, DiagnosticKind::FileError);
    }

    // -- redaction --------------------------------------------------------

    #[test]
    fn credential_shaped_lines_are_redacted() {
        let (line, redacted) =
            redact_secrets("-PapiKey=supersecret Authorization: Bearer abc123 password=hunter2");
        assert!(redacted);
        assert!(!line.contains("supersecret"), "{line}");
        assert!(!line.contains("abc123"), "{line}");
        assert!(!line.contains("hunter2"), "{line}");
        assert_eq!(line.matches("[REDACTED]").count(), 3, "{line}");
    }

    #[test]
    fn a_bare_sensitive_key_redacts_the_next_word() {
        let (line, redacted) = redact_secrets("--token abc123 --verbose");
        assert!(redacted);
        assert_eq!(line, "--token [REDACTED] --verbose");
    }

    #[test]
    fn ordinary_lines_are_untouched() {
        let line = "> Task :app:compileDebugKotlin";
        let (redacted_line, redacted) = redact_secrets(line);
        assert!(!redacted);
        assert_eq!(redacted_line, line);
    }

    #[test]
    fn diagnostics_never_carry_the_secret() {
        let diagnostics = parse_gradle_output(
            "C:\\work\\build.gradle.kts:4:1: error: bad signing config storePassword=abc123\n",
            "",
        );
        let file_error = diagnostics
            .iter()
            .find(|diagnostic| diagnostic.kind == DiagnosticKind::FileError)
            .expect("the error is parsed");
        assert!(!file_error.message.contains("abc123"), "{file_error:?}");
        assert!(file_error.redacted);
    }

    // -- classification ---------------------------------------------------

    #[test]
    fn a_timeout_is_classified_as_timeout() {
        let tree = TempTree::new("timeout");
        let mut timed_out = output(None, "", "");
        timed_out.timed_out = true;
        let (executor, _) = executor(FakeRunner::returning(timed_out), &tree);
        let outcome = executor
            .execute(&["assembleDebug"])
            .expect("the build runs");
        assert_eq!(outcome.classification, BuildClassification::Timeout);
        assert!(!outcome.succeeded());
    }

    #[test]
    fn a_scanner_file_lock_is_its_own_retryable_classification() {
        let tree = TempTree::new("scanner-lock");
        let runner = FakeRunner::returning(output(
            Some(1),
            "",
            "java.io.IOException: The process cannot access the file because it is being used by another process\r\n",
        ));
        let (executor, _) = executor(runner, &tree);
        let outcome = executor
            .execute(&["assembleDebug"])
            .expect("the build runs");
        assert_eq!(outcome.classification, BuildClassification::ScannerFileLock);
        assert_eq!(outcome.classification.as_str(), "SCANNER_FILE_LOCK");
        assert!(outcome.classification.is_retryable());
        // A compilation error stays a plain build failure and is not retried.
        assert!(!BuildClassification::BuildFailed.is_retryable());
        assert!(!names_file_lock_contention(
            "e: file.kt:3:1 Unresolved reference: foo"
        ));
    }

    #[test]
    fn a_zero_exit_code_without_the_success_marker_is_not_a_successful_build() {
        let tree = TempTree::new("zero-without-marker");
        let runner = FakeRunner::returning(output(Some(0), "> Task :app:assembleDebug\n", ""));
        let (executor, _) = executor(runner, &tree);
        let outcome = executor
            .execute(&["assembleDebug"])
            .expect("the build runs");
        assert_eq!(outcome.classification, BuildClassification::BuildFailed);
        assert!(!outcome.succeeded());
        assert_eq!(outcome.exit_code, Some(0));
    }

    #[test]
    fn a_truncated_stream_keeps_the_exit_code_as_the_success_signal() {
        let tree = TempTree::new("truncated-success");
        let mut truncated = output(Some(0), "> Task :app:assembleDebug\n", "");
        truncated.stdout_truncated = true;
        let (executor, _) = executor(FakeRunner::returning(truncated), &tree);
        let outcome = executor
            .execute(&["assembleDebug"])
            .expect("the build runs");
        // The marker may have been cut by the output limit; the exit code is
        // the remaining signal and the truncation is flagged on the outcome.
        assert_eq!(outcome.classification, BuildClassification::Success);
        assert!(outcome.stdout_truncated);
    }

    #[test]
    fn a_cancelled_run_is_classified_as_cancelled() {
        let tree = TempTree::new("cancelled");
        let mut cancelled = output(None, "", "");
        cancelled.cancelled = true;
        let (executor, _) = executor(FakeRunner::returning(cancelled), &tree);
        let outcome = executor
            .execute(&["assembleDebug"])
            .expect("the build runs");
        assert_eq!(outcome.classification, BuildClassification::Cancelled);
    }

    #[test]
    fn a_missing_gradle_executable_is_unavailable_toolchain() {
        let tree = TempTree::new("no-toolchain");
        let runner = FakeRunner::failing(ProcessRunError::SpawnFailed {
            program: "gradlew.bat".to_string(),
            message: "The system cannot find the file specified.".to_string(),
            not_found: true,
        });
        let (executor, _) = executor(runner, &tree);
        let outcome = executor
            .execute(&["assembleDebug"])
            .expect("the outcome is diagnosed");
        assert_eq!(
            outcome.classification,
            BuildClassification::UnavailableToolchain
        );
        assert_eq!(outcome.exit_code, None);
        assert!(
            outcome
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.kind == DiagnosticKind::ToolchainUnavailable)
        );
    }

    #[test]
    fn a_missing_java_runtime_is_unavailable_toolchain() {
        let tree = TempTree::new("no-java");
        let runner = FakeRunner::returning(output(
            Some(1),
            "FAILURE: Build failed with an exception.\n\n\
             * What went wrong:\n\
             Could not determine java version from '25'.\n",
            "",
        ));
        let (executor, _) = executor(runner, &tree);
        let outcome = executor
            .execute(&["assembleDebug"])
            .expect("the build runs");
        assert_eq!(
            outcome.classification,
            BuildClassification::UnavailableToolchain
        );
    }

    // -- invocation shape -------------------------------------------------

    #[test]
    fn the_built_argument_list_is_exactly_base_flags_then_tasks() {
        let tree = TempTree::new("argv-shape");
        let calls = Arc::new(Mutex::new(Vec::new()));

        struct RecordingRunner {
            calls: Arc<Mutex<Vec<ProcessRequest>>>,
        }

        impl ProcessRunner for RecordingRunner {
            fn run(&self, request: &ProcessRequest) -> Result<ProcessOutput, ProcessRunError> {
                self.calls
                    .lock()
                    .expect("the calls lock is free")
                    .push(request.clone());
                Ok(output(Some(0), "BUILD SUCCESSFUL in 1s\n", ""))
            }
        }

        let project = tree.dir("project");
        let executor = GradleBuildExecutor::new(
            RecordingRunner {
                calls: Arc::clone(&calls),
            },
            &tree.root,
            &project,
            tree.root.join("gradlew.bat"),
        )
        .expect("the executor binds");
        executor
            .execute(&["assembleDebug", "testDebugUnitTest"])
            .expect("the build runs");

        let recorded = calls.lock().expect("the calls lock is free");
        assert_eq!(recorded.len(), 1);
        assert_eq!(
            recorded[0].args,
            vec![
                "--console=plain".to_string(),
                "--no-daemon".to_string(),
                "assembleDebug".to_string(),
                "testDebugUnitTest".to_string(),
            ]
        );
        assert_eq!(recorded[0].program, tree.root.join("gradlew.bat"));
        assert_eq!(
            recorded[0].cwd,
            std::fs::canonicalize(&project).expect("the project exists")
        );
    }

    #[test]
    fn the_toolchain_environment_is_passed_to_the_build_process() {
        let tree = TempTree::new("env-wiring");
        let calls = Arc::new(Mutex::new(Vec::new()));

        struct RecordingRunner {
            calls: Arc<Mutex<Vec<ProcessRequest>>>,
        }

        impl ProcessRunner for RecordingRunner {
            fn run(&self, request: &ProcessRequest) -> Result<ProcessOutput, ProcessRunError> {
                self.calls
                    .lock()
                    .expect("the calls lock is free")
                    .push(request.clone());
                Ok(output(Some(0), "BUILD SUCCESSFUL in 1s\n", ""))
            }
        }

        let project = tree.dir("project");
        let executor = GradleBuildExecutor::new(
            RecordingRunner {
                calls: Arc::clone(&calls),
            },
            &tree.root,
            &project,
            tree.root.join("gradlew.bat"),
        )
        .expect("the executor binds")
        .with_environment(vec![
            (
                "JAVA_HOME".to_string(),
                r"C:\Nirman\sid\tc\jdk\17".to_string(),
            ),
            (
                "ANDROID_HOME".to_string(),
                r"C:\Nirman\sid\tc\sdk".to_string(),
            ),
        ]);
        assert_eq!(executor.environment().len(), 2);
        executor
            .execute(&["assembleDebug"])
            .expect("the build runs");

        let recorded = calls.lock().expect("the calls lock is free");
        assert_eq!(recorded[0].env.len(), 2);
        assert_eq!(recorded[0].env[0].0, "JAVA_HOME");
        assert_eq!(recorded[0].env[1].0, "ANDROID_HOME");
    }

    #[test]
    fn a_provisioned_executor_uses_the_projects_wrapper_and_the_toolchain_environment() {
        let tree = TempTree::new("provisioned");
        let project = tree.dir("project");
        let toolchain_root = tree.dir("tc");
        std::fs::create_dir_all(toolchain_root.join("jdk").join("temurin-17"))
            .expect("the JDK is creatable");
        std::fs::create_dir_all(toolchain_root.join("sdk")).expect("the SDK is creatable");
        let toolchain = crate::toolchain::ProvisionedToolchain::observe(&toolchain_root);

        // No wrapper: refused rather than run against an unknown host Gradle.
        let error = GradleBuildExecutor::for_provisioned(
            FakeRunner::default(),
            &tree.root,
            &project,
            &toolchain,
        )
        .expect_err("a project without a wrapper is refused");
        assert_eq!(error.code(), "BUILD_GRADLE_WRAPPER_MISSING");

        std::fs::write(project.join("gradlew.bat"), b"@echo off").expect("the wrapper is writable");
        let executor = GradleBuildExecutor::for_provisioned(
            FakeRunner::default(),
            &tree.root,
            &project,
            &toolchain,
        )
        .expect("the wrapper binds");
        let names: Vec<&str> = executor
            .environment()
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert!(names.contains(&"JAVA_HOME"), "{names:?}");
        assert!(names.contains(&"ANDROID_HOME"), "{names:?}");
    }

    #[test]
    fn an_invalid_environment_variable_is_rejected_before_spawning() {
        let cwd = std::env::temp_dir();
        let request = ProcessRequest::new("cmd", &cwd);
        assert!(request.clone().env("BAD=KEY", "value").validate().is_err());
        assert!(request.clone().env("", "value").validate().is_err());
        assert!(request.clone().env("GOOD", "va\0lue").validate().is_err());
        assert!(request.env("GOOD", "value").validate().is_ok());
    }

    #[test]
    fn option_like_tasks_are_rejected_before_anything_runs() {
        let tree = TempTree::new("reject-task");
        let runner = FakeRunner::returning(output(Some(0), "BUILD SUCCESSFUL\n", ""));
        let (executor, _) = executor(runner, &tree);
        for task in [
            "--init-script",
            "assembleDebug --offline",
            "assembleDebug; whoami",
            "..\\..\\other",
            "",
        ] {
            assert_eq!(
                executor.execute(&[task]),
                Err(BuildExecutorError::InvalidTask(task.to_string())),
                "{task:?} must be rejected"
            );
        }
    }

    #[test]
    fn an_empty_task_list_is_rejected() {
        let tree = TempTree::new("empty-tasks");
        let runner = FakeRunner::default();
        let (executor, _) = executor(runner, &tree);
        assert!(matches!(
            executor.execute(&[]),
            Err(BuildExecutorError::InvalidTask(_))
        ));
    }

    // -- workspace boundary ----------------------------------------------

    #[test]
    fn the_project_directory_must_be_inside_the_workspace() {
        let tree = TempTree::new("boundary");
        let workspace = tree.dir("workspace");
        let outside = tree.dir("outside");
        let error = GradleBuildExecutor::new(FakeRunner::default(), &workspace, &outside, "gradle")
            .expect_err("an outside project directory is refused");
        assert_eq!(error.code(), "BUILD_PROJECT_OUTSIDE_WORKSPACE");
    }

    #[test]
    fn a_missing_workspace_is_refused() {
        let tree = TempTree::new("missing-workspace");
        let error = GradleBuildExecutor::new(
            FakeRunner::default(),
            tree.root.join("does-not-exist"),
            tree.root.join("does-not-exist"),
            "gradle",
        )
        .expect_err("a missing workspace is refused");
        assert_eq!(error.code(), "BUILD_WORKSPACE_NOT_A_DIRECTORY");
    }

    #[test]
    fn artifacts_are_only_found_under_build_outputs() {
        let tree = TempTree::new("artifact-shape");
        tree.file("app/build/outputs/apk/debug/app-debug.apk", b"apk");
        tree.file("app/build/outputs/bundle/release/app-release.aab", b"aab");
        tree.file("lib/build/outputs/aar/lib.aar", b"aar");
        tree.file("app/outputs/apk/debug/not-an-output.apk", b"apk");
        tree.file("app/build/intermediates/merged.apk", b"apk");
        tree.file("app/build/outputs/logs/output.txt", b"text");

        let artifacts = discover_artifacts(&tree.root);
        let paths: Vec<&str> = artifacts
            .iter()
            .map(|artifact| artifact.relative_path.as_str())
            .collect();
        assert_eq!(
            paths,
            vec![
                "app/build/outputs/apk/debug/app-debug.apk",
                "app/build/outputs/bundle/release/app-release.aab",
                "lib/build/outputs/aar/lib.aar",
            ]
        );
        assert_eq!(artifacts[0].kind, ArtifactKind::Apk);
        assert_eq!(artifacts[1].kind, ArtifactKind::Aab);
        assert_eq!(artifacts[2].kind, ArtifactKind::Aar);
    }

    #[test]
    fn artifact_discovery_of_a_missing_workspace_is_empty() {
        assert!(discover_artifacts(Path::new("C:\\definitely\\not\\a\\workspace")).is_empty());
    }

    // -- process request validation --------------------------------------

    #[test]
    fn a_request_with_a_missing_working_directory_is_invalid() {
        let request = ProcessRequest::new("cmd", "C:\\definitely\\not\\a\\directory");
        assert!(matches!(
            request.validate(),
            Err(ProcessRunError::InvalidRequest(_))
        ));
    }

    // -- the real runner --------------------------------------------------

    #[cfg(windows)]
    #[test]
    fn std_runner_captures_stdout_and_stderr_separately() {
        let cwd = std::env::temp_dir();
        let request = ProcessRequest::new("cmd", &cwd).args(["/C", "echo out & echo err 1>&2"]);
        let output = StdProcessRunner
            .run(&request)
            .expect("cmd runs on this host");
        assert_eq!(output.exit_code, Some(0));
        assert!(output.succeeded());
        assert!(output.stdout.contains("out"), "{:?}", output.stdout);
        assert!(output.stderr.contains("err"), "{:?}", output.stderr);
        assert!(!output.timed_out);
        assert!(!output.cancelled);
    }

    #[cfg(windows)]
    #[test]
    fn std_runner_passes_declared_environment_variables_to_the_child() {
        let cwd = std::env::temp_dir();
        let request = ProcessRequest::new("cmd", &cwd)
            .args(["/C", "echo %NIRMAN_ENV_PROBE%"])
            .env("NIRMAN_ENV_PROBE", "wired");
        let output = StdProcessRunner.run(&request).expect("cmd runs");
        assert!(
            output.stdout.contains("wired"),
            "the child did not see the variable: {:?}",
            output.stdout
        );
    }

    #[cfg(windows)]
    #[test]
    fn std_runner_times_out_and_terminates_the_tree() {
        let cwd = std::env::temp_dir();
        let request = ProcessRequest::new("ping", &cwd)
            .args(["-n", "10", "127.0.0.1"])
            .with_timeout(Duration::from_millis(200));
        let started = Instant::now();
        let output = StdProcessRunner.run(&request).expect("ping starts");
        assert!(output.timed_out, "{output:?}");
        assert!(!output.succeeded());
        // Same rationale as the cancellation test: the bound detects a hang,
        // not the latency of process-tree termination under a loaded host.
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "the child tree was not terminated: {:?}",
            started.elapsed()
        );
    }

    #[cfg(windows)]
    #[test]
    fn std_runner_observes_a_pre_set_cancel_flag() {
        let cwd = std::env::temp_dir();
        let cancel = CancelFlag::new();
        cancel.cancel();
        let request = ProcessRequest::new("ping", &cwd)
            .args(["-n", "10", "127.0.0.1"])
            .with_cancel(cancel);
        let started = Instant::now();
        let output = StdProcessRunner.run(&request).expect("ping starts");
        assert!(output.cancelled, "{output:?}");
        // The bound proves termination, not scheduling latency: under a fully
        // parallel test run taskkill can take several seconds to reap the tree.
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "the child tree was not terminated: {:?}",
            started.elapsed()
        );
    }

    #[cfg(windows)]
    #[test]
    fn std_runner_truncates_output_past_the_limit() {
        let cwd = std::env::temp_dir();
        let request = ProcessRequest::new("cmd", &cwd)
            .args(["/C", "for /L %i in (1,1,2000) do @echo 0123456789"])
            .with_max_output_bytes(100);
        let output = StdProcessRunner.run(&request).expect("cmd runs");
        assert!(output.stdout_truncated, "{output:?}");
        assert!(output.stdout.len() <= 100, "{}", output.stdout.len());
        assert!(!output.stderr_truncated);
    }

    #[cfg(windows)]
    #[test]
    fn std_runner_reports_a_missing_executable() {
        let request = ProcessRequest::new("nirman-definitely-missing-exe", std::env::temp_dir());
        match StdProcessRunner.run(&request) {
            Err(ProcessRunError::SpawnFailed { not_found, .. }) => assert!(not_found),
            other => panic!("expected a not-found spawn failure, got {other:?}"),
        }
    }

    /// A real Gradle build is not part of the default test run: it needs a
    /// generated Android project, a JDK, and an Android SDK. Run it with
    /// `NIRMAN_REAL_GRADLE_PROJECT=<project dir>` and
    /// `cargo test -p nirman-android -- --ignored real_gradle`.
    #[test]
    #[ignore = "requires a real Android project, JDK, and Android SDK"]
    fn real_gradle_build() {
        let Ok(project) = std::env::var("NIRMAN_REAL_GRADLE_PROJECT") else {
            eprintln!("NIRMAN_REAL_GRADLE_PROJECT is not set; nothing to build");
            return;
        };
        let project = PathBuf::from(project);
        let workspace = project
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| project.clone());
        let gradle = project.join(if cfg!(windows) {
            "gradlew.bat"
        } else {
            "gradlew"
        });
        let executor = GradleBuildExecutor::new(StdProcessRunner, &workspace, &project, gradle)
            .expect("the project is inside the workspace")
            .with_timeout(Duration::from_secs(900));
        let outcome = executor
            .execute(&["assembleDebug"])
            .expect("the build is executed");
        eprintln!(
            "classification={} exit={:?} duration={}ms artifacts={:?}",
            outcome.classification.as_str(),
            outcome.exit_code,
            outcome.duration_ms,
            outcome.artifacts
        );
        assert_eq!(
            outcome.classification,
            BuildClassification::Success,
            "diagnostics: {:#?}",
            outcome.diagnostics
        );
        assert!(
            outcome
                .artifacts
                .iter()
                .any(|artifact| artifact.kind == ArtifactKind::Apk),
            "no APK was produced"
        );
    }
}
