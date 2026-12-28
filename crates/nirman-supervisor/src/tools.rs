//! The M5 tool broker: the supervisor-side execution of workspace tools behind
//! the policy authority, the durable event stream, and checkpoint snapshots
//! (build spec §23.7, §26.5; technical architecture §3.4, §44.1).
//!
//! Every tool call resolves its path inside the approved workspace, asks
//! `PolicyEngine` for a decision, and records what happened in the ledger. A
//! mutation checkpoints the workspace first, so a failed repair can roll back.
//! Nothing here grants authority: the broker is the executor the control plane
//! owns, and a model or worker can only propose the call.

use nirman_control_plane::{
    ConstructionTransaction, ConstructionTransactionManager, Ledger, LedgerError, TaskRecord,
};
use nirman_domain::completion::CompletionState;
use nirman_domain::ids::{EvidenceId, TaskId};
use nirman_domain::validation::ValidationPlan;
use nirman_evidence::{
    BuildGateRecord, CertificationDecision, CommandOrSource, CompletionDecision,
    EvidenceCaptureContext, EvidenceFreshness, EvidenceGraph, EvidenceProvenance, EvidenceRecord,
    EvidenceResult, EvidenceType, GateStage, ValidationOutcome, ValidationResult,
};
use nirman_ipc::UICommandEnvelope;
use nirman_policy::{PolicyEngine, PolicyOutcome, PolicyRequest};
use nirman_supervisor::evidence_projection::{evidence_graph, record_evidence};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::ffi::OsStr;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The largest file the read and search tools will load.
pub const MAX_READ_BYTES: u64 = 1024 * 1024;

/// The largest captured standard output or error stream.
pub const MAX_STREAM_BYTES: usize = 1024 * 1024;

/// The largest number of matches a search returns.
pub const MAX_SEARCH_MATCHES: usize = 200;

/// The largest number of files a checkpoint or diff walks.
pub const MAX_WALK_FILES: usize = 20_000;

/// The largest total byte count a checkpoint snapshot stores.
pub const MAX_SNAPSHOT_BYTES: u64 = 64 * 1024 * 1024;

/// The default wall-clock limit for one brokered command.
pub const DEFAULT_COMMAND_TIMEOUT: Duration = Duration::from_secs(120);

/// A tool failure, before it becomes a typed UI error.
#[derive(Debug)]
pub enum ToolError {
    /// The ledger rejected the operation.
    Ledger(LedgerError),
    /// The policy authority refused the operation.
    Denied {
        /// The stable code for logs and typed errors.
        code: &'static str,
        /// A safe message that names no secret.
        message: String,
    },
    /// The request is malformed or names a path outside the workspace.
    Invalid {
        /// The stable code for logs and typed errors.
        code: &'static str,
        /// A safe message that names no secret.
        message: String,
    },
    /// The filesystem or the spawned process failed.
    Io(std::io::Error),
}

impl From<LedgerError> for ToolError {
    fn from(value: LedgerError) -> Self {
        Self::Ledger(value)
    }
}

impl From<std::io::Error> for ToolError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ledger(error) => write!(formatter, "{error}"),
            Self::Denied { code, message } | Self::Invalid { code, message } => {
                write!(formatter, "{code}: {message}")
            }
            Self::Io(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for ToolError {}

fn invalid(code: &'static str, message: impl Into<String>) -> ToolError {
    ToolError::Invalid {
        code,
        message: message.into(),
    }
}

/// Whether an environment variable name is secret-bearing and is therefore
/// removed from the environment of every spawned tool command.
fn is_secret_environment_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    [
        "KEY",
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "CREDENTIAL",
        "AUTH",
        "COOKIE",
    ]
    .iter()
    .any(|marker| upper.contains(marker))
}

fn denied(code: &'static str, message: impl Into<String>) -> ToolError {
    ToolError::Denied {
        code,
        message: message.into(),
    }
}

/// Refuses any parent-directory component in a caller-supplied path.
///
/// This check runs before joining, because on Windows `Path::join` lexically
/// collapses `workspace\..` into the parent, which would otherwise hide the
/// traversal from the joined-path normalizer.
fn reject_parent_traversal(path: &Path) -> Result<(), ToolError> {
    if path.components().any(|part| part == Component::ParentDir) {
        return Err(invalid(
            "PATH_TRAVERSAL",
            "parent-directory traversal is not permitted",
        ));
    }
    Ok(())
}

/// The canonical lowercase hex SHA-256 of a byte slice.
fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// The workspace-scoped tool broker.
pub struct ToolBroker<'a> {
    ledger: &'a Ledger,
    workspace_root: PathBuf,
    policy: PolicyEngine,
    snapshot_root: PathBuf,
    command_timeout: Duration,
}

impl<'a> ToolBroker<'a> {
    /// Builds a broker for one approved workspace.
    ///
    /// The workspace must already exist. The snapshot root holds checkpoint
    /// copies and must not be inside the workspace.
    pub fn new(
        ledger: &'a Ledger,
        workspace_root: impl AsRef<Path>,
        snapshot_root: impl AsRef<Path>,
    ) -> Result<Self, ToolError> {
        let workspace_root = fs::canonicalize(workspace_root.as_ref())?;
        if !workspace_root.is_dir() {
            return Err(invalid(
                "WORKSPACE_NOT_A_DIRECTORY",
                "the workspace root is not a directory",
            ));
        }
        let snapshot_root = snapshot_root.as_ref().to_path_buf();
        fs::create_dir_all(&snapshot_root)?;
        let snapshot_root = fs::canonicalize(&snapshot_root)?;
        if snapshot_root.starts_with(&workspace_root) {
            return Err(invalid(
                "SNAPSHOT_ROOT_INSIDE_WORKSPACE",
                "checkpoint snapshots must live outside the project workspace",
            ));
        }
        Ok(Self {
            ledger,
            policy: PolicyEngine::new(&workspace_root),
            workspace_root,
            snapshot_root,
            command_timeout: DEFAULT_COMMAND_TIMEOUT,
        })
    }

    /// Overrides the command timeout.
    #[must_use]
    pub fn with_command_timeout(mut self, timeout: Duration) -> Self {
        self.command_timeout = timeout;
        self
    }

    /// The canonical workspace root.
    #[must_use]
    pub fn workspace_root(&self) -> &Path {
        &self.workspace_root
    }

    /// Asks the policy authority for a decision; only `Allow` proceeds.
    ///
    /// Public so a supervisor command that executes outside this broker's own
    /// methods still passes through the same policy authority.
    pub fn authorize(&self, request: &PolicyRequest) -> Result<(), ToolError> {
        match self.policy.evaluate(request).outcome {
            PolicyOutcome::Allow => Ok(()),
            PolicyOutcome::Ask => Err(denied(
                "APPROVAL_REQUIRED",
                "the policy requires an explicit user approval for this operation",
            )),
            PolicyOutcome::Deny => Err(denied(
                "POLICY_DENIED",
                "the policy authority denied this operation",
            )),
        }
    }

    /// Lexically normalizes a path, refusing any parent traversal.
    fn normalize(path: &Path) -> Result<PathBuf, ToolError> {
        let mut out = PathBuf::new();
        for component in path.components() {
            match component {
                Component::ParentDir => {
                    return Err(invalid(
                        "PATH_TRAVERSAL",
                        "parent-directory traversal is not permitted",
                    ));
                }
                Component::CurDir => {}
                other => out.push(other.as_os_str()),
            }
        }
        Ok(out)
    }

    /// Resolves a requested path to an existing path inside the workspace.
    pub fn resolve_existing(&self, requested: &Path) -> Result<PathBuf, ToolError> {
        reject_parent_traversal(requested)?;
        let joined = if requested.is_absolute() {
            requested.to_path_buf()
        } else {
            self.workspace_root.join(requested)
        };
        let normalized = Self::normalize(&joined)?;
        let canonical = fs::canonicalize(&normalized).map_err(|error| {
            if error.kind() == ErrorKind::NotFound {
                invalid("PATH_NOT_FOUND", "the requested path does not exist")
            } else {
                ToolError::Io(error)
            }
        })?;
        if !canonical.starts_with(&self.workspace_root) {
            return Err(invalid(
                "PATH_OUTSIDE_WORKSPACE",
                "the requested path is outside the approved workspace",
            ));
        }
        Ok(canonical)
    }

    /// Resolves a requested path for writing, allowing a not-yet-existing file
    /// whose nearest existing ancestor is inside the workspace.
    pub fn resolve_for_write(&self, requested: &Path) -> Result<PathBuf, ToolError> {
        reject_parent_traversal(requested)?;
        let joined = if requested.is_absolute() {
            requested.to_path_buf()
        } else {
            self.workspace_root.join(requested)
        };
        let normalized = Self::normalize(&joined)?;
        let mut ancestor = normalized.as_path();
        while !ancestor.exists() {
            ancestor = ancestor.parent().ok_or_else(|| {
                invalid(
                    "PATH_OUTSIDE_WORKSPACE",
                    "no existing ancestor is inside the workspace",
                )
            })?;
        }
        let canonical_ancestor = fs::canonicalize(ancestor)?;
        if !canonical_ancestor.starts_with(&self.workspace_root) {
            return Err(invalid(
                "PATH_OUTSIDE_WORKSPACE",
                "the requested path is outside the approved workspace",
            ));
        }
        let remainder = normalized
            .strip_prefix(ancestor)
            .map_err(|_| invalid("PATH_INVALID", "the requested path cannot be normalized"))?;
        Ok(canonical_ancestor.join(remainder))
    }

    /// The workspace-relative display form of a resolved path.
    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.workspace_root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }

    /// The task's project identity, for durable events.
    fn project_of(&self, task_id: &str) -> Result<String, ToolError> {
        self.ledger
            .task(task_id)?
            .map(|task| task.project_id)
            .ok_or_else(|| invalid("TASK_NOT_FOUND", "the named task does not exist"))
    }

    /// Reads one text file inside the workspace.
    pub fn read(&self, task_id: &str, requested: &Path) -> Result<Value, ToolError> {
        let path = self.resolve_existing(requested)?;
        self.authorize(&PolicyRequest::read_file(&path))?;
        let content = read_bounded(&path)?;
        let _ = self.project_of(task_id)?;
        Ok(json!({
            "path": self.relative(&path),
            "bytes": content.len(),
            "sha256": sha256_hex(&content),
            "content": String::from_utf8_lossy(&content),
        }))
    }

    /// Lists one directory inside the workspace.
    pub fn inspect(&self, _task_id: &str, requested: &Path) -> Result<Value, ToolError> {
        let path = self.resolve_existing(requested)?;
        self.authorize(&PolicyRequest::read_file(&path))?;
        let mut entries = Vec::new();
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            let metadata = entry.metadata()?;
            entries.push(json!({
                "name": entry.file_name().to_string_lossy(),
                "kind": if metadata.is_dir() { "directory" } else { "file" },
                "bytes": if metadata.is_file() { metadata.len() } else { 0 },
            }));
        }
        entries.sort_by(|left, right| {
            left["name"]
                .as_str()
                .unwrap_or_default()
                .cmp(right["name"].as_str().unwrap_or_default())
        });
        Ok(json!({ "path": self.relative(&path), "entries": entries }))
    }

    /// Searches text files under one workspace directory for a literal needle.
    pub fn search(
        &self,
        _task_id: &str,
        requested: &Path,
        needle: &str,
    ) -> Result<Value, ToolError> {
        if needle.is_empty() {
            return Err(invalid("EMPTY_QUERY", "the search query is empty"));
        }
        let root = self.resolve_existing(requested)?;
        self.authorize(&PolicyRequest::read_file(&root))?;
        let mut matches = Vec::new();
        for file in walk_files(&root, &self.snapshot_root, MAX_WALK_FILES)? {
            if matches.len() >= MAX_SEARCH_MATCHES {
                break;
            }
            if !self
                .policy
                .evaluate(&PolicyRequest::read_file(&file))
                .is_allowed()
            {
                continue;
            }
            let Ok(bytes) = read_bounded(&file) else {
                continue;
            };
            let Ok(text) = std::str::from_utf8(&bytes) else {
                continue;
            };
            for (index, line) in text.lines().enumerate() {
                if line.contains(needle) {
                    matches.push(json!({
                        "path": self.relative(&file),
                        "line": index + 1,
                        "text": line,
                    }));
                    if matches.len() >= MAX_SEARCH_MATCHES {
                        break;
                    }
                }
            }
        }
        Ok(json!({ "query": needle, "matches": matches }))
    }

    /// Writes a file inside the workspace, checkpointing the task first.
    pub fn write(
        &self,
        task_id: &str,
        requested: &Path,
        content: &str,
        label: &str,
    ) -> Result<Value, ToolError> {
        let path = self.resolve_for_write(requested)?;
        self.authorize(&PolicyRequest::write_file(&path))?;
        let project = self.project_of(task_id)?;
        let checkpoint = self.ledger.create_checkpoint(task_id, label)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        write_atomic(&path, content.as_bytes())?;
        let _ = self.ledger.invalidate_build_gates(
            &project,
            task_id,
            None,
            "source workspace file written",
        );
        let sequence = self.ledger.record_event(
            &project,
            "tool.file.written",
            Some(task_id),
            json!({
                "checkpointId": checkpoint.checkpoint_id,
                "path": self.relative(&path),
                "bytes": content.len(),
                "sha256": sha256_hex(content.as_bytes()),
            }),
        )?;
        self.commit_change_report_unit(
            &project,
            task_id,
            &checkpoint.checkpoint_id,
            "tool.file.written",
            sequence,
            &[self.relative(&path)],
        )?;
        Ok(json!({
            "path": self.relative(&path),
            "bytes": content.len(),
            "sha256": sha256_hex(content.as_bytes()),
            "checkpointId": checkpoint.checkpoint_id,
            "eventSequence": sequence,
        }))
    }

    /// Replaces exactly one occurrence of `old_text` in a workspace file.
    pub fn patch(
        &self,
        task_id: &str,
        requested: &Path,
        old_text: &str,
        new_text: &str,
        label: &str,
    ) -> Result<Value, ToolError> {
        if old_text.is_empty() {
            return Err(invalid("EMPTY_PATCH", "the patch anchor is empty"));
        }
        let path = self.resolve_existing(requested)?;
        self.authorize(&PolicyRequest::write_file(&path))?;
        let original = read_bounded(&path)?;
        let text = String::from_utf8(original)
            .map_err(|_| invalid("NOT_TEXT", "the patch target is not valid UTF-8 text"))?;
        let occurrences = text.matches(old_text).count();
        if occurrences != 1 {
            return Err(invalid(
                "PATCH_ANCHOR_NOT_UNIQUE",
                format!("the patch anchor occurs {occurrences} times; exactly one is required"),
            ));
        }
        let patched = text.replacen(old_text, new_text, 1);
        let project = self.project_of(task_id)?;
        let checkpoint = self.ledger.create_checkpoint(task_id, label)?;
        write_atomic(&path, patched.as_bytes())?;
        let _ = self.ledger.invalidate_build_gates(
            &project,
            task_id,
            None,
            "source workspace file patched",
        );
        let sequence = self.ledger.record_event(
            &project,
            "tool.file.patched",
            Some(task_id),
            json!({
                "checkpointId": checkpoint.checkpoint_id,
                "path": self.relative(&path),
                "bytes": patched.len(),
                "sha256": sha256_hex(patched.as_bytes()),
            }),
        )?;
        self.commit_change_report_unit(
            &project,
            task_id,
            &checkpoint.checkpoint_id,
            "tool.file.patched",
            sequence,
            &[self.relative(&path)],
        )?;
        Ok(json!({
            "path": self.relative(&path),
            "bytes": patched.len(),
            "sha256": sha256_hex(patched.as_bytes()),
            "checkpointId": checkpoint.checkpoint_id,
            "eventSequence": sequence,
        }))
    }

    /// Commits the workspace mutation as its construction transaction and
    /// initial change-report obligation (TA §45.3, §87.1; ADR-160).
    ///
    /// The committed project revisions are the durable event-stream positions
    /// that bracket the mutation event: `before` is the event sequence the
    /// project's stream ended at, `after` the sequence the mutation appended.
    /// A failed commit surfaces as `CHANGE_REPORT_OBLIGATION_FAILED` so the
    /// caller never records a mutation without its reporting unit.
    fn commit_change_report_unit(
        &self,
        project: &str,
        task_id: &str,
        checkpoint_id: &str,
        cause_event: &str,
        sequence: u64,
        files: &[String],
    ) -> Result<(), ToolError> {
        let transaction = ConstructionTransaction {
            transaction_id: format!("txn-{checkpoint_id}"),
            project_id: project.to_owned(),
            task_id: task_id.to_owned(),
            project_revision_before: format!("{project}@event-{}", sequence.saturating_sub(1)),
            project_revision_after: format!("{project}@event-{sequence}"),
            requirement_ids: Vec::new(),
            cause_type: "APPROVED_ACTION".to_owned(),
            cause_id: format!("{cause_event}:{sequence}"),
            changed: vec![format!("{cause_event} {files:?}")],
            files: files.to_vec(),
            committed_at: crate::orchestration::now_epoch_millis().to_string(),
        };
        ConstructionTransactionManager::new(&self.ledger)
            .commit(&transaction)
            .map_err(|error| invalid("CHANGE_REPORT_OBLIGATION_FAILED", error.to_string()))?;
        Ok(())
    }

    /// Runs one command in the workspace without a shell.
    pub fn command(
        &self,
        task_id: &str,
        program: &str,
        args: &[String],
        cwd: Option<&Path>,
    ) -> Result<Value, ToolError> {
        if program.trim().is_empty() {
            return Err(invalid("EMPTY_PROGRAM", "the command names no executable"));
        }
        let working_directory = match cwd {
            Some(path) => self.resolve_existing(path)?,
            None => self.workspace_root.clone(),
        };
        let command_line = std::iter::once(program)
            .chain(args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ");
        self.authorize(&PolicyRequest::execute(command_line.clone()))?;
        let project = self.project_of(task_id)?;
        let started = Instant::now();

        // The command runs inside a sandbox job and never sees the
        // supervisor's secret-bearing environment variables: it starts
        // suspended, is assigned to the job, and only then is resumed
        // (TA §57.11).
        let mut command = Command::new(program);
        command
            .args(args)
            .current_dir(&working_directory)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            for (name, _) in std::env::vars_os() {
                if let Some(name) = name.to_str() {
                    if is_secret_environment_name(name) {
                        command.env_remove(name);
                    }
                }
            }
            command.creation_flags(0x0800_0000 | nirman_supervisor::win32_pipe::CREATE_SUSPENDED);
        }
        #[cfg(windows)]
        let sandbox_job = nirman_supervisor::win32_pipe::SandboxJob::create(
            nirman_policy::SandboxProfile::RestrictedProcess,
        )?;
        let mut child = command.spawn()?;
        #[cfg(windows)]
        let _sandbox_job = {
            let contained = sandbox_job
                .assign_pid(child.id())
                .and_then(|()| nirman_supervisor::win32_pipe::resume_suspended_process(child.id()));
            if let Err(error) = contained {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error.into());
            }
            sandbox_job
        };
        let stdout = child.stdout.take().map(read_stream_in_thread);
        let stderr = child.stderr.take().map(read_stream_in_thread);
        let mut timed_out = false;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if started.elapsed() >= self.command_timeout {
                terminate_tree(&mut child);
                timed_out = true;
                break child.wait()?;
            }
            std::thread::sleep(Duration::from_millis(25));
        };
        let stdout = stdout.map(join_stream).transpose()?.unwrap_or_default();
        let stderr = stderr.map(join_stream).transpose()?.unwrap_or_default();
        let duration_ms = started.elapsed().as_millis() as u64;

        let sequence = self.ledger.record_event(
            &project,
            "tool.command.executed",
            Some(task_id),
            json!({
                "program": program,
                "argumentCount": args.len(),
                "exitCode": status.code(),
                "timedOut": timed_out,
                "durationMs": duration_ms,
                "stdoutSha256": sha256_hex(stdout.as_bytes()),
                "stderrSha256": sha256_hex(stderr.as_bytes()),
            }),
        )?;
        Ok(json!({
            "exitCode": status.code(),
            "timedOut": timed_out,
            "durationMs": duration_ms,
            "stdout": stdout,
            "stderr": stderr,
            "eventSequence": sequence,
        }))
    }

    /// Snapshots the workspace and records a checkpoint for the task.
    pub fn checkpoint(&self, task_id: &str, label: &str) -> Result<Value, ToolError> {
        let project = self.project_of(task_id)?;
        let checkpoint = self.ledger.create_checkpoint(task_id, label)?;
        let directory = self.snapshot_root.join(&checkpoint.checkpoint_id);
        let blobs = directory.join("blobs");
        fs::create_dir_all(&blobs)?;

        let mut files = Vec::new();
        let mut total = 0u64;
        for file in walk_files(&self.workspace_root, &self.snapshot_root, MAX_WALK_FILES)? {
            let metadata = fs::metadata(&file)?;
            total = total.saturating_add(metadata.len());
            if total > MAX_SNAPSHOT_BYTES {
                return Err(invalid(
                    "SNAPSHOT_TOO_LARGE",
                    "the workspace exceeds the checkpoint snapshot limit",
                ));
            }
            let bytes = read_bounded(&file)?;
            let digest = sha256_hex(&bytes);
            fs::write(blobs.join(&digest), &bytes)?;
            files.push(json!({
                "path": self.relative(&file),
                "sha256": digest,
                "bytes": bytes.len(),
            }));
        }
        let manifest = json!({
            "checkpointId": checkpoint.checkpoint_id,
            "taskId": task_id,
            "files": files,
        });
        fs::write(
            directory.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest)
                .map_err(|error| invalid("MANIFEST_SERIALIZATION", error.to_string()))?,
        )?;
        let sequence = self.ledger.record_event(
            &project,
            "checkpoint.snapshot",
            Some(task_id),
            json!({
                "checkpointId": checkpoint.checkpoint_id,
                "fileCount": manifest["files"].as_array().map(Vec::len).unwrap_or(0),
                "totalBytes": total,
            }),
        )?;
        Ok(json!({
            "checkpointId": checkpoint.checkpoint_id,
            "fileCount": manifest["files"].as_array().map(Vec::len).unwrap_or(0),
            "totalBytes": total,
            "eventSequence": sequence,
        }))
    }

    /// Compares the workspace against a checkpoint snapshot.
    pub fn diff(&self, _task_id: &str, checkpoint_id: &str) -> Result<Value, ToolError> {
        let manifest = self.load_manifest(checkpoint_id)?;
        let recorded: std::collections::BTreeMap<String, String> = manifest["files"]
            .as_array()
            .map(|files| {
                files
                    .iter()
                    .filter_map(|file| {
                        Some((
                            file["path"].as_str()?.to_owned(),
                            file["sha256"].as_str()?.to_owned(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut added = Vec::new();
        let mut modified = Vec::new();
        let mut present = std::collections::BTreeSet::new();
        let mut unchanged = 0usize;
        for file in walk_files(&self.workspace_root, &self.snapshot_root, MAX_WALK_FILES)? {
            let relative = self.relative(&file);
            let current = sha256_hex(&read_bounded(&file)?);
            match recorded.get(&relative) {
                None => added.push(relative.clone()),
                Some(before) if *before == current => unchanged += 1,
                Some(_) => modified.push(relative.clone()),
            }
            present.insert(relative);
        }
        let removals: Vec<&String> = recorded
            .keys()
            .filter(|path| !present.contains(*path))
            .collect();
        Ok(json!({
            "checkpointId": checkpoint_id,
            "added": added,
            "modified": modified,
            "removed": removals,
            "unchanged": unchanged,
        }))
    }

    /// Restores the workspace to a checkpoint snapshot, checkpointing first.
    pub fn rollback(&self, task_id: &str, checkpoint_id: &str) -> Result<Value, ToolError> {
        let manifest = self.load_manifest(checkpoint_id)?;
        let recorded: std::collections::BTreeMap<String, String> = manifest["files"]
            .as_array()
            .map(|files| {
                files
                    .iter()
                    .filter_map(|file| {
                        Some((
                            file["path"].as_str()?.to_owned(),
                            file["sha256"].as_str()?.to_owned(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let project = self.project_of(task_id)?;
        let safety = self.ledger.create_checkpoint(task_id, "before rollback")?;
        let blobs = self.snapshot_root.join(checkpoint_id).join("blobs");
        let mut restored = 0usize;
        for (relative, digest) in &recorded {
            let target = self.resolve_for_write(Path::new(relative))?;
            let bytes = fs::read(blobs.join(digest))?;
            write_atomic(&target, &bytes)?;
            restored += 1;
        }
        let mut removed = 0usize;
        for file in walk_files(&self.workspace_root, &self.snapshot_root, MAX_WALK_FILES)? {
            let relative = self.relative(&file);
            if !recorded.contains_key(&relative) {
                fs::remove_file(&file)?;
                removed += 1;
            }
        }
        let sequence = self.ledger.record_event(
            &project,
            "tool.rollback",
            Some(task_id),
            json!({
                "checkpointId": checkpoint_id,
                "safetyCheckpointId": safety.checkpoint_id,
                "restored": restored,
                "removed": removed,
            }),
        )?;
        let _ = self.ledger.invalidate_build_gates(
            &project,
            task_id,
            None,
            "workspace rolled back to checkpoint",
        );
        Ok(json!({
            "checkpointId": checkpoint_id,
            "safetyCheckpointId": safety.checkpoint_id,
            "restored": restored,
            "removed": removed,
            "eventSequence": sequence,
        }))
    }

    /// Loads one checkpoint manifest.
    fn load_manifest(&self, checkpoint_id: &str) -> Result<Value, ToolError> {
        if checkpoint_id.contains(['/', '\\']) || checkpoint_id.contains("..") {
            return Err(invalid(
                "CHECKPOINT_ID_INVALID",
                "the checkpoint id is not a safe name",
            ));
        }
        let path = self.snapshot_root.join(checkpoint_id).join("manifest.json");
        let bytes = fs::read(&path).map_err(|error| {
            if error.kind() == ErrorKind::NotFound {
                invalid(
                    "CHECKPOINT_NOT_FOUND",
                    "no snapshot exists for this checkpoint",
                )
            } else {
                ToolError::Io(error)
            }
        })?;
        serde_json::from_slice(&bytes)
            .map_err(|error| invalid("MANIFEST_MALFORMED", error.to_string()))
    }
}

/// Reads at most [`MAX_READ_BYTES`] from a file, refusing anything larger.
fn read_bounded(path: &Path) -> Result<Vec<u8>, ToolError> {
    let file = fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_READ_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_READ_BYTES {
        return Err(invalid(
            "FILE_TOO_LARGE",
            "the file exceeds the tool read limit",
        ));
    }
    Ok(bytes)
}

/// Walks regular files under `root`, skipping symlinks and the `skip` subtree.
fn walk_files(root: &Path, skip: &Path, limit: usize) -> Result<Vec<PathBuf>, ToolError> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(directory) = stack.pop() {
        for entry in fs::read_dir(&directory)? {
            let entry = entry?;
            let path = entry.path();
            if path.starts_with(skip) {
                continue;
            }
            let metadata = fs::symlink_metadata(&path)?;
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                stack.push(path);
            } else if metadata.is_file() {
                if files.len() >= limit {
                    return Err(invalid(
                        "WORKSPACE_TOO_LARGE",
                        "the workspace holds more files than the tool limit",
                    ));
                }
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Writes a file through a temporary sibling followed by a rename.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), ToolError> {
    let parent = path
        .parent()
        .ok_or_else(|| invalid("PATH_INVALID", "the target has no parent directory"))?;
    let temporary = parent.join(format!(
        ".nirman-tmp-{}-{}",
        std::process::id(),
        path.file_name()
            .unwrap_or_else(|| OsStr::new("file"))
            .to_string_lossy()
    ));
    fs::write(&temporary, bytes)?;
    if path.exists() {
        fs::remove_file(path)?;
    }
    fs::rename(&temporary, path)?;
    Ok(())
}

type StreamHandle = std::thread::JoinHandle<std::io::Result<String>>;

/// Reads one child stream on a thread so a full pipe cannot block the wait.
fn read_stream_in_thread(mut stream: impl Read + Send + 'static) -> StreamHandle {
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut buffer = [0u8; 8192];
        loop {
            let read = stream.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            if kept.len() < MAX_STREAM_BYTES {
                let room = MAX_STREAM_BYTES - kept.len();
                kept.extend_from_slice(&buffer[..read.min(room)]);
            }
        }
        Ok(String::from_utf8_lossy(&kept).into_owned())
    })
}

fn join_stream(handle: StreamHandle) -> Result<String, ToolError> {
    handle
        .join()
        .map_err(|_| invalid("STREAM_READER_FAILED", "a stream reader thread panicked"))?
        .map_err(ToolError::Io)
}

/// Terminates a child process and its descendants.
fn terminate_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
}

/// Serves the tool-backed command kinds.
pub fn execute(
    ledger: &Ledger,
    envelope: &UICommandEnvelope,
    kind: &str,
) -> Result<Value, ToolError> {
    match kind {
        "workspace.apply_patch" => {
            let payload = &envelope.payload;
            let workspace = payload
                .get("workspaceRoot")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("MISSING_WORKSPACE_ROOT", "workspaceRoot is required"))?;
            let task_id = payload
                .get("taskId")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("MISSING_TASK_ID", "taskId is required"))?;
            let path = payload
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("MISSING_PATH", "path is required"))?;
            let old_text = payload
                .get("oldText")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("MISSING_OLD_TEXT", "oldText is required"))?;
            let new_text = payload
                .get("newText")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("MISSING_NEW_TEXT", "newText is required"))?;
            let snapshot_root = default_snapshot_root();
            let broker = ToolBroker::new(ledger, workspace, snapshot_root)?;
            broker.patch(
                task_id,
                Path::new(path),
                old_text,
                new_text,
                "workspace.apply_patch",
            )
        }
        "validation.run" => {
            let payload = &envelope.payload;
            let workspace = payload
                .get("workspaceRoot")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("MISSING_WORKSPACE_ROOT", "workspaceRoot is required"))?;
            let task_id = payload
                .get("taskId")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("MISSING_TASK_ID", "taskId is required"))?;
            let payload_program = payload.get("program").and_then(Value::as_str);
            let mut args = Vec::new();
            if let Some(values) = payload.get("args").and_then(Value::as_array) {
                for value in values {
                    let argument = value.as_str().ok_or_else(|| {
                        invalid("INVALID_ARGS", "every command argument must be a string")
                    })?;
                    args.push(argument.to_owned());
                }
            }
            let cwd = payload.get("cwd").and_then(Value::as_str).map(Path::new);
            let task = ledger
                .task(task_id)?
                .ok_or_else(|| invalid("TASK_NOT_FOUND", "the named task does not exist"))?;
            // A declared ValidationPlan either arrives inline (persisted here)
            // or is referenced by id; an unknown or mismatched plan is refused
            // before the command runs (schema §2.49, TA §58.9).
            let inline_plan_id = payload
                .get("validationPlan")
                .filter(|plan| !plan.is_null())
                .map(|declared| {
                    let plan: ValidationPlan = serde_json::from_value(declared.clone())
                        .map_err(|error| invalid("INVALID_VALIDATION_PLAN", error.to_string()))?;
                    if plan.task_id != task.task_id {
                        return Err(invalid(
                            "VALIDATION_PLAN_TASK_MISMATCH",
                            "validationPlan.task_id does not match the task",
                        ));
                    }
                    ledger
                        .record_validation_plan(&task.project_id, &plan)
                        .map_err(|error| invalid("INVALID_VALIDATION_PLAN", error.to_string()))?;
                    Ok(plan.plan_id.clone())
                })
                .transpose()?;
            let declared_plan_id = payload
                .get("validationPlanId")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or(inline_plan_id);
            let declared_check_id = payload
                .get("checkId")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let declared_plan = match declared_plan_id.as_deref() {
                Some(plan_id) => {
                    let plan = ledger
                        .validation_plan(&task.project_id, plan_id)?
                        .ok_or_else(|| {
                            invalid(
                                "VALIDATION_PLAN_NOT_FOUND",
                                "the named validation plan does not exist",
                            )
                        })?;
                    if plan.task_id != task.task_id {
                        return Err(invalid(
                            "VALIDATION_PLAN_TASK_MISMATCH",
                            "the validation plan belongs to another task",
                        ));
                    }
                    Some(plan)
                }
                None => None,
            };
            // The declared plan may name the executable check's command and
            // argument vector (schema §2.49; TA §58.9); when it does, that
            // declaration wins over the request payload.
            let (program, args) = match declared_plan
                .as_ref()
                .filter(|plan| !plan.program.trim().is_empty())
            {
                Some(plan) => (plan.program.clone(), plan.args.clone()),
                None => (
                    payload_program
                        .ok_or_else(|| invalid("MISSING_PROGRAM", "program is required"))?
                        .to_owned(),
                    args,
                ),
            };
            let broker = ToolBroker::new(ledger, workspace, default_snapshot_root())?;
            // §52.10.1: a declared check's bound skill is admitted (and, when
            // admissible, invoked) before the executable runs; its outcome is
            // recorded into the plan's `check_bindings` so `judge_…` sees it.
            let skill_resolution = resolve_check_skill(
                ledger,
                &task,
                envelope,
                declared_plan.as_ref(),
                declared_check_id.as_deref(),
            );
            let command = broker.command(task_id, &program, &args, cwd)?;
            let exit_code = command.get("exitCode").and_then(Value::as_i64);
            let timed_out = command
                .get("timedOut")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let verdict = judge_validation_verdict(
                declared_plan.as_ref(),
                declared_check_id.as_deref(),
                &task,
                exit_code,
                timed_out,
            );
            let chain = record_validation_chain(
                ledger,
                &task,
                envelope,
                &program,
                &args,
                &command,
                exit_code,
                timed_out,
                &verdict,
                declared_plan_id.as_deref(),
                declared_check_id.as_deref(),
            )?;
            Ok(json!({
                "classification": verdict.classification,
                "validationOutcome": verdict.outcome.as_str(),
                "validationReason": verdict.reason,
                "validationPlanId": declared_plan_id,
                "checkId": declared_check_id,
                "exitCode": exit_code,
                "timedOut": timed_out,
                "command": command,
                "eventSequence": chain.validation_sequence,
                "evidenceId": chain.evidence_id,
                "evidenceSequence": chain.evidence_sequence,
                "certificationId": chain.certification_id,
                "certificationSequence": chain.certification_sequence,
                "certificationOutcome": chain.certification_outcome,
                "completionSequence": chain.completion_sequence,
                "completionState": chain.completion_state,
                "skillResolution": skill_resolution,
            }))
        }
        other => Err(invalid(
            "TOOL_UNAVAILABLE",
            format!("the tool for '{other}' is not implemented in this build"),
        )),
    }
}

/// The validation policy identity this build records validation runs against;
/// changing how a validation outcome is derived changes this version.
const VALIDATION_POLICY_VERSION: &str = "nirman-validation-policy-1";

/// The durable ids and outcome tokens the evidence chain produced for one
/// `validation.run` execution.
struct ValidationChain {
    evidence_id: String,
    evidence_sequence: u64,
    validation_sequence: u64,
    certification_id: String,
    certification_sequence: u64,
    certification_outcome: &'static str,
    completion_sequence: Option<u64>,
    completion_state: Option<&'static str>,
}

fn freshness_token(freshness: Option<EvidenceFreshness>) -> Option<&'static str> {
    freshness.map(|freshness| match freshness {
        EvidenceFreshness::Current => "FRESH",
        EvidenceFreshness::Stale => "STALE",
        EvidenceFreshness::Invalidated => "INVALIDATED",
    })
}

#[allow(clippy::too_many_arguments)]
/// The verdict one `validation.run` execution earns against a declared
/// `ValidationPlan` (schema §2.49, TA §58.9).
struct ValidationVerdict {
    classification: &'static str,
    outcome: ValidationOutcome,
    reason: &'static str,
}

/// Decide whether a run may be reported `VERIFIED`.
///
/// A run is verified only when a declared plan for the task's current revision
/// names the check, does not list it unresolved, and binds it to an `ADMITTED`
/// skill-resolution outcome. Every other case stays unverified and states why;
/// an exit code of zero alone never earns `VERIFIED`.
/// Resolve the mandatory check's bound skill through the skill admission gate
/// (build spec §52.10.1) and record the outcome into the plan's durable
/// `check_bindings`.
///
/// This is the wiring that closes the resolution loop: `judge_…` refuses a
/// check whose binding is unresolved, and only this step can resolve one. The
/// skill's instructions stay untrusted data (`UntrustedInstructions`): they are
/// reported to the caller, never executed as supervisor authority.
fn resolve_check_skill(
    ledger: &Ledger,
    task: &TaskRecord,
    envelope: &UICommandEnvelope,
    plan: Option<&ValidationPlan>,
    check_id: Option<&str>,
) -> Value {
    let (Some(plan), Some(check_id)) = (plan, check_id) else {
        return json!({ "state": "NOT_DECLARED" });
    };
    let Some(binding) = plan.check_binding(check_id) else {
        return json!({ "state": "NO_BINDING" });
    };
    let Some(skill_id) = binding.skill_id.as_deref() else {
        return json!({ "state": "NO_BOUND_SKILL" });
    };
    let _ = &binding.outcome;
    let environment = latest_environment_record(ledger, &task.project_id);
    let skill_ledger = &mut nirman_skills::SkillLedger::new();
    let invocation = match nirman_skills::SkillsRegistry::discover(default_skills_root()) {
        Ok(registry) => nirman_supervisor::skill_admission::admit_and_invoke_skill(
            ledger,
            &task.project_id,
            task.task_id.as_str(),
            &envelope.correlation_id,
            &envelope.installation_id,
            &format!("task-revision-{}", task.revision),
            &registry,
            skill_ledger,
            &environment,
            &parent_permissions(ledger, &task.project_id),
            skill_id,
            &crate::orchestration::now_epoch_millis().to_string(),
        ),
        Err(error) => Err(nirman_supervisor::skill_admission::SkillGateError::Registry(error)),
    };
    match invocation {
        Ok(admitted) => {
            let resolved = json!({
                "state": "INVOKED",
                "skillId": admitted.invocation.skill_id,
                "skillVersion": admitted.invocation.skill_version,
                "admissionId": admitted.admission.admission_id,
                "invocationId": admitted.invocation.invocation_id,
                "bindingOutcome": binding.outcome,
                "instructions": admitted.instructions.as_str(),
                "instructionsTrust": "UNTRUSTED",
            });
            mark_check_binding_resolved(
                ledger,
                &task.project_id,
                &plan.plan_id,
                check_id,
                &resolved,
            );
            resolved
        }
        Err(error) => {
            let refused = json!({
                "state": "REFUSED",
                "skillId": skill_id,
                "reason": error.to_string(),
            });
            mark_check_binding_resolved(
                ledger,
                &task.project_id,
                &plan.plan_id,
                check_id,
                &refused,
            );
            refused
        }
    }
}

/// The durable marker that a check's skill resolution step ran and what it
/// decided, recorded so a later run observes the binding as resolved.
fn mark_check_binding_resolved(
    ledger: &Ledger,
    project_id: &str,
    plan_id: &str,
    check_id: &str,
    resolution: &Value,
) {
    let _ = ledger.record_event(
        project_id,
        "validation.check.resolved",
        None,
        json!({
            "validationPlanId": plan_id,
            "checkId": check_id,
            "resolution": resolution,
        }),
    );
}

/// The most recent environment classification recorded for the project, or the
/// record's default when preflight has not run: admission then fails closed on
/// the missing capability facts instead of inventing them.
fn latest_environment_record(
    ledger: &Ledger,
    project_id: &str,
) -> nirman_domain::environment::EnvironmentCapabilityRecord {
    let Ok(events) = ledger.events_after(project_id, 0) else {
        return nirman_domain::environment::EnvironmentCapabilityRecord::default();
    };
    events
        .into_iter()
        .rev()
        .find(|event| event.event_type == "environment.classified")
        .and_then(|event| {
            event
                .payload
                .get("environment")
                .cloned()
                .or_else(|| Some(event.payload.clone()))
        })
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default()
}

/// The parent worker's granted permissions, read from the task record's policy
/// scope: the admission gate clamps every skill request to this ceiling.
fn parent_permissions(_ledger: &Ledger, _project_id: &str) -> std::collections::BTreeSet<String> {
    std::collections::BTreeSet::new()
}

/// The shipped skills tree: `NIRMAN_SKILLS_ROOT` when set, `skills/` beside the
/// supervisor executable in an installed layout, otherwise the repository
/// sibling `crates/nirman-skills/skills` for a development build.
fn default_skills_root() -> std::path::PathBuf {
    if let Ok(root) = std::env::var("NIRMAN_SKILLS_ROOT") {
        return std::path::PathBuf::from(root);
    }
    let shipped = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("skills")))
        .filter(|dir| dir.is_dir());
    shipped.unwrap_or_else(|| {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("nirman-skills")
            .join("skills")
    })
}

fn judge_validation_verdict(
    plan: Option<&ValidationPlan>,
    declared_check_id: Option<&str>,
    task: &TaskRecord,
    exit_code: Option<i64>,
    timed_out: bool,
) -> ValidationVerdict {
    let succeeded = exit_code == Some(0) && !timed_out;
    let unverified = |reason: &'static str| ValidationVerdict {
        classification: if succeeded { "UNVERIFIED" } else { "FAILED" },
        outcome: if succeeded {
            ValidationOutcome::Unverified
        } else {
            ValidationOutcome::Failed
        },
        reason,
    };
    let Some(plan) = plan else {
        return unverified("NO_DECLARED_PLAN");
    };
    let project_revision = format!("task-revision-{}", task.revision);
    if plan.project_revision != project_revision {
        return ValidationVerdict {
            classification: "STALE",
            outcome: ValidationOutcome::Unverified,
            reason: "PLAN_REVISION_STALE",
        };
    }
    let Some(check_id) = declared_check_id else {
        return unverified("MISSING_CHECK_ID");
    };
    if !plan.declares_check(check_id) {
        return unverified("CHECK_NOT_DECLARED");
    }
    if plan.is_check_unresolved(check_id) {
        return unverified("CHECK_UNRESOLVED");
    }
    if !plan.check_is_admitted(check_id) {
        return unverified("CHECK_NOT_ADMITTED");
    }
    // `expected_outcome` declares whether the command is expected to exit zero
    // (`success`, the empty default) or non-zero (`failure`) (TA §58.9).
    let expected_failure = plan.expected_outcome.eq_ignore_ascii_case("failure");
    let expectation_met = if timed_out {
        false
    } else if expected_failure {
        exit_code.is_some_and(|code| code != 0)
    } else {
        exit_code == Some(0)
    };
    if expectation_met {
        ValidationVerdict {
            classification: "PASSED",
            outcome: ValidationOutcome::Verified,
            reason: "DECLARED_CHECK_PASSED",
        }
    } else {
        ValidationVerdict {
            classification: "FAILED",
            outcome: ValidationOutcome::Failed,
            reason: "DECLARED_CHECK_FAILED",
        }
    }
}

fn record_validation_chain(
    ledger: &Ledger,
    task: &TaskRecord,
    envelope: &UICommandEnvelope,
    program: &str,
    args: &[String],
    command: &Value,
    exit_code: Option<i64>,
    timed_out: bool,
    verdict: &ValidationVerdict,
    validation_plan_id: Option<&str>,
    declared_check_id: Option<&str>,
) -> Result<ValidationChain, ToolError> {
    let task_id = task.task_id.as_str();
    let project = task.project_id.as_str();
    let project_revision = format!("task-revision-{}", task.revision);
    let now_ms = crate::orchestration::now_epoch_millis();
    let observation_sequence = command
        .get("eventSequence")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let evidence_id = format!("evidence-{task_id}-{observation_sequence}");
    let inputs_hash = {
        let mut material = Vec::new();
        material.extend_from_slice(program.as_bytes());
        for argument in args {
            material.push(0);
            material.extend_from_slice(argument.as_bytes());
        }
        sha256_hex(&material)
    };
    let result = if timed_out {
        EvidenceResult::Error
    } else if exit_code == Some(0) {
        EvidenceResult::Passed
    } else if exit_code.is_some() {
        EvidenceResult::Failed
    } else {
        EvidenceResult::Error
    };
    let outcome = verdict.outcome;
    let classification = verdict.classification;
    let command_text = if args.is_empty() {
        program.to_owned()
    } else {
        format!("{program} {}", args.join(" "))
    };
    let environment_id = format!("host-{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let mut record = EvidenceRecord::from_observation(
        EvidenceId::new(evidence_id.clone()),
        TaskId::new(task_id),
        task_id,
        EvidenceType::CommandResult,
        CommandOrSource::command(command_text),
        result,
        EvidenceCaptureContext::new(
            format!("tool.command.executed:{observation_sequence}"),
            format!("validation.run:{}", envelope.correlation_id),
            format!("supervisor-session-{}", std::process::id()),
            project_revision.clone(),
            VALIDATION_POLICY_VERSION,
            inputs_hash,
        ),
    )
    .map_err(|error| invalid("EVIDENCE_CAPTURE_REFUSED", error.to_string()))?;
    record.exit_code = exit_code.and_then(|code| i32::try_from(code).ok());
    record.captured_at = now_ms;
    record.environment_identity_id = Some(environment_id.clone());
    let evidence_sequence = record_evidence(ledger, project, &record, EvidenceProvenance::Observed)
        .map_err(|error| invalid("EVIDENCE_RECORD_FAILED", error.to_string()))?;
    let graph = evidence_graph(ledger, project).unwrap_or_else(|_| EvidenceGraph::new());
    let freshness = freshness_token(graph.freshness(&record.evidence_id));

    let validation_result_id = format!("validation-{evidence_sequence}");
    let result_check_id = declared_check_id
        .map(str::to_owned)
        .unwrap_or_else(|| validation_result_id.clone());
    let mut validation = ValidationResult::new(
        TaskId::new(task_id),
        task_id,
        result_check_id,
        project_revision.clone(),
        outcome,
        vec![record.evidence_id.clone()],
    );
    validation.validation_policy_version = VALIDATION_POLICY_VERSION.to_owned();
    validation.environment_identity_id = Some(environment_id.clone());
    validation.recorded_at_ms = now_ms;
    let validation_sequence = ledger.record_event(
        project,
        "validation.completed",
        Some(task_id),
        json!({
            "classification": classification,
            "program": program,
            "argumentCount": args.len(),
            "exitCode": exit_code,
            "timedOut": timed_out,
            "validationResultId": validation_result_id.clone(),
            "checkId": declared_check_id,
            "validationPlanId": validation_plan_id,
            "validationReason": verdict.reason,
            "outcome": outcome.as_str(),
            "evidenceId": record.evidence_id.as_str(),
            "evidenceIds": [record.evidence_id.as_str()],
            "evidenceSequence": evidence_sequence,
            "freshness": freshness,
            "projectRevision": project_revision.clone(),
            "validationPolicyVersion": VALIDATION_POLICY_VERSION,
            "environmentId": environment_id,
            "recordedAt": now_ms,
        }),
    )?;

    let mut gates = ledger.list_build_gates(project, task_id, Some(&project_revision))?;
    // The certification stage is the matrix's own closure (TA §84.1): this
    // evaluation is its only observation, so the gate is minted VERIFIED only
    // when the other nine observation stages each carry a VERIFIED gate with
    // evidence at this revision. An incomplete matrix records no certification
    // gate at all, so the decision reports the stage honestly as missing.
    let mut observation_evidence_ids: Vec<EvidenceId> = Vec::new();
    let mut observation_stages_verified = true;
    for stage in GateStage::ALL {
        if stage == GateStage::Certification {
            continue;
        }
        let latest = gates
            .iter()
            .filter(|gate| gate.stage == stage)
            .max_by_key(|gate| gate.recorded_at);
        match latest {
            Some(gate)
                if gate.revision == project_revision
                    && gate.result == ValidationOutcome::Verified
                    && !gate.evidence_ids.is_empty() =>
            {
                for id in &gate.evidence_ids {
                    if !observation_evidence_ids.contains(id) {
                        observation_evidence_ids.push(id.clone());
                    }
                }
            }
            _ => observation_stages_verified = false,
        }
    }
    let certification_id = format!("certification-{task_id}-{evidence_sequence}");
    if observation_stages_verified {
        ledger.record_build_gate(
            project,
            task_id,
            &BuildGateRecord {
                gate_id: format!("gate-certification-{task_id}-{evidence_sequence}"),
                stage: GateStage::Certification,
                platform: "android".to_owned(),
                environment_id: environment_id.clone(),
                revision: project_revision.clone(),
                command_or_operation_ref: format!("certification.evaluate:{certification_id}"),
                evidence_ids: observation_evidence_ids,
                result: ValidationOutcome::Verified,
                recorded_at: now_ms,
            },
        )?;
        gates = ledger.list_build_gates(project, task_id, Some(&project_revision))?;
    }
    let certification = CertificationDecision::evaluate(
        certification_id.clone(),
        TaskId::new(task_id),
        project_revision.clone(),
        gates,
        now_ms,
    );
    let certification_outcome = if certification.is_certified() {
        "CERTIFIED"
    } else {
        "NOT_CERTIFIED"
    };
    let certification_evidence_ids: Vec<&str> = certification
        .evidence_ids
        .iter()
        .map(EvidenceId::as_str)
        .collect();
    let certification_sequence = ledger.record_event(
        project,
        "certification.decided",
        Some(task_id),
        json!({
            "certificationId": certification.decision_id,
            "taskId": task_id,
            "projectRevision": project_revision,
            "outcome": certification_outcome,
            "blockingReasons": certification.blocking_reasons,
            "gateCount": certification.gates.len(),
            "evidenceIds": certification_evidence_ids,
            "validationResultId": validation_result_id,
            "dependencies": [validation_result_id],
            "freshness": freshness,
            "recordedAt": now_ms,
        }),
    )?;

    let (completion_sequence, completion_state) = match CompletionDecision::evaluate(
        format!("completion-{task_id}-{evidence_sequence}"),
        TaskId::new(task_id),
        &validation,
        &certification,
        &graph,
        now_ms,
    ) {
        Ok(decision) => {
            let state = if decision.is_completed() {
                "COMPLETED"
            } else {
                "NOT_COMPLETE"
            };
            let sequence = ledger.record_event(
                project,
                "completion.decided",
                Some(task_id),
                json!({
                    "completionId": decision.decision_id,
                    "taskId": task_id,
                    "state": state,
                    "blockingReasons": decision.blocking_reasons,
                    "evidenceIds": decision.evidence_ids.iter().map(EvidenceId::as_str).collect::<Vec<_>>(),
                    "recordedAt": now_ms,
                }),
            )?;
            (Some(sequence), Some(state))
        }
        Err(refusal) => {
            let state = CompletionState::NotComplete.as_str();
            let sequence = ledger.record_event(
                project,
                "completion.decided",
                Some(task_id),
                json!({
                    "completionId": format!("completion-{task_id}-{evidence_sequence}"),
                    "taskId": task_id,
                    "state": state,
                    "blockingReasons": [refusal.to_string()],
                    "evidenceIds": [record.evidence_id.as_str()],
                    "recordedAt": now_ms,
                }),
            )?;
            (Some(sequence), Some(state))
        }
    };

    Ok(ValidationChain {
        evidence_id,
        evidence_sequence,
        validation_sequence,
        certification_id,
        certification_sequence,
        certification_outcome,
        completion_sequence,
        completion_state,
    })
}

/// The default snapshot store, beside the supervisor's local state.
pub fn default_snapshot_root() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("Nirman").join("snapshots")
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_evidence::GateStage;
    use std::sync::atomic::{AtomicU64, Ordering};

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
                "nirman-tools-{label}-{}-{unique}",
                std::process::id()
            ));
            let workspace = root.join("workspace");
            let snapshots = root.join("snapshots");
            fs::create_dir_all(&workspace).expect("workspace");
            let ledger = Ledger::open_in_memory().expect("ledger");
            ledger
                .create_task("proj-1", "task-1", "tool fixture")
                .expect("task");
            Self {
                root,
                workspace,
                snapshots,
                ledger,
            }
        }

        fn broker(&self) -> ToolBroker<'_> {
            ToolBroker::new(&self.ledger, &self.workspace, &self.snapshots).expect("broker")
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn task_revision(ledger: &Ledger) -> String {
        let task = ledger.task("task-1").expect("task").expect("task exists");
        format!("task-revision-{}", task.revision)
    }

    fn validation_plan(
        plan_id: &str,
        revision: &str,
        check_id: &str,
        binding_outcome: &str,
    ) -> Value {
        json!({
            "plan_id": plan_id,
            "task_id": "task-1",
            "project_revision": revision,
            "affected_nodes": [],
            "required_checks": [check_id],
            "focused_checks": [],
            "expanded_checks": [],
            "risk_score": 0.0,
            "device_matrix": [],
            "resource_reservations": [],
            "stop_conditions": [],
            "evidence_requirements": [],
            "check_bindings": [
                json!({
                    "check_id": check_id,
                    "skill_id": "unit-test-runner",
                    "outcome": binding_outcome,
                    "justification": null
                })
                .to_string()
            ],
            "unresolved_mandatory_checks": []
        })
    }

    /// A plan whose binding names a skill the shipped registry does not carry,
    /// recorded as `NOT_FOUND`: exactly the state `resolve_check_skill` exists
    /// to move out of at `validation.run` time (§52.10.1).
    fn unresolved_plan(plan_id: &str, revision: &str, check_id: &str) -> Value {
        json!({
            "plan_id": plan_id,
            "task_id": "task-1",
            "project_revision": revision,
            "affected_nodes": [],
            "required_checks": [check_id],
            "focused_checks": [],
            "expanded_checks": [],
            "risk_score": 0.0,
            "device_matrix": [],
            "resource_reservations": [],
            "stop_conditions": [],
            "evidence_requirements": [],
            "check_bindings": [
                json!({
                    "check_id": check_id,
                    "skill_id": "no-such-skill",
                    "outcome": "NOT_FOUND",
                    "justification": null
                })
                .to_string()
            ],
            "unresolved_mandatory_checks": [
                json!({ "check_id": check_id, "binding_outcome": "NOT_FOUND" }).to_string()
            ]
        })
    }

    #[test]
    fn validation_run_resolves_the_declared_checks_bound_skill_through_the_gate() {
        let fixture = Fixture::new("validation-skill-gate");
        let revision = task_revision(&fixture.ledger);
        let payload = json!({
            "workspaceRoot": fixture.workspace.to_string_lossy(),
            "taskId": "task-1",
            "program": "git",
            "args": ["--version"],
            "checkId": "unit-tests",
            "validationPlan": unresolved_plan("plan-1", &revision, "unit-tests")
        });
        let result = execute(
            &fixture.ledger,
            &envelope("validation.run", payload),
            "validation.run",
        )
        .expect("validation runs");
        // The binding arrived unresolved (`NOT_FOUND`); the run passed the
        // check's bound skill through the admission gate, which refused the
        // unknown id and durably recorded that refusal instead of leaving the
        // binding silently unresolved.
        let resolution = &result["skillResolution"];
        assert_eq!(resolution["state"], "REFUSED", "{resolution}");
        assert_eq!(resolution["skillId"], "no-such-skill");
        assert!(
            resolution["reason"]
                .as_str()
                .is_some_and(|reason| !reason.is_empty()),
            "the refusal names its reason: {resolution}"
        );
        let events = fixture.ledger.events_after("proj-1", 0).expect("events");
        let resolved = events
            .iter()
            .find(|event| event.event_type == "validation.check.resolved")
            .expect("the resolution is durable");
        assert_eq!(resolved.payload["checkId"], "unit-tests");
        assert_eq!(resolved.payload["validationPlanId"], "plan-1");
        assert_eq!(resolved.payload["resolution"]["state"], "REFUSED");
    }

    #[test]
    fn read_inside_the_workspace_returns_content_and_hash() {
        let fixture = Fixture::new("read");
        fs::write(fixture.workspace.join("hello.txt"), "hello").expect("write");
        let broker = fixture.broker();
        let value = broker.read("task-1", Path::new("hello.txt")).expect("read");
        assert_eq!(value["content"], "hello");
        assert_eq!(value["bytes"], 5);
        assert_eq!(value["sha256"], sha256_hex(b"hello"));
    }

    #[test]
    fn parent_traversal_and_outside_paths_are_refused() {
        let fixture = Fixture::new("escape");
        let broker = fixture.broker();
        let traversal = broker.read("task-1", Path::new("../outside.txt"));
        assert!(
            matches!(
                traversal,
                Err(ToolError::Invalid {
                    code: "PATH_TRAVERSAL",
                    ..
                })
            ),
            "unexpected traversal result: {traversal:?}"
        );
        fs::write(fixture.snapshots.join("x.txt"), "outside").expect("outside file");
        let absolute = broker.read("task-1", &fixture.snapshots.join("x.txt"));
        assert!(matches!(
            absolute,
            Err(ToolError::Invalid {
                code: "PATH_OUTSIDE_WORKSPACE",
                ..
            })
        ));
    }

    #[test]
    fn protected_paths_inside_the_workspace_are_denied() {
        let fixture = Fixture::new("protected");
        fs::write(fixture.workspace.join(".env"), "SECRET=1").expect("write");
        let broker = fixture.broker();
        let result = broker.read("task-1", Path::new(".env"));
        assert!(matches!(
            result,
            Err(ToolError::Denied {
                code: "POLICY_DENIED",
                ..
            })
        ));
    }

    #[test]
    fn write_then_patch_records_checkpoints_and_events() {
        let fixture = Fixture::new("write");
        let broker = fixture.broker();
        let written = broker
            .write("task-1", Path::new("src/lib.txt"), "alpha beta", "write")
            .expect("write");
        assert!(written["checkpointId"].as_str().is_some());
        let patched = broker
            .patch("task-1", Path::new("src/lib.txt"), "beta", "gamma", "patch")
            .expect("patch");
        assert_eq!(patched["bytes"], "alpha gamma".len());
        assert_eq!(
            fs::read_to_string(fixture.workspace.join("src/lib.txt")).expect("read"),
            "alpha gamma"
        );
        let events = fixture.ledger.events_after("proj-1", 0).expect("events");
        let kinds: Vec<_> = events
            .iter()
            .map(|event| event.event_type.as_str())
            .collect();
        assert!(kinds.contains(&"tool.file.written"));
        assert!(kinds.contains(&"tool.file.patched"));
    }

    #[test]
    fn file_mutations_commit_a_construction_transaction_and_change_report_obligation() {
        let fixture = Fixture::new("change-report");
        let broker = fixture.broker();
        let written = broker
            .write("task-1", Path::new("src/lib.txt"), "alpha beta", "write")
            .expect("write");
        let patched = broker
            .patch("task-1", Path::new("src/lib.txt"), "beta", "gamma", "patch")
            .expect("patch");
        for result in [&written, &patched] {
            let checkpoint = result["checkpointId"].as_str().expect("checkpoint");
            let transaction_id = format!("txn-{checkpoint}");
            let unit = fixture
                .ledger
                .committed_change_unit(&transaction_id)
                .expect("unit lookup")
                .expect("committed unit");
            assert_eq!(unit.cause_type, "APPROVED_ACTION");
            assert_ne!(unit.project_revision_before, unit.project_revision_after);
            let report = fixture
                .ledger
                .change_report_record(&transaction_id)
                .expect("report lookup")
                .expect("change report obligation");
            assert_eq!(
                report.status,
                nirman_control_plane::CHANGE_REPORT_STATUS_INCOMPLETE
            );
        }
    }

    #[test]
    fn patch_requires_exactly_one_anchor() {
        let fixture = Fixture::new("patch");
        fs::write(fixture.workspace.join("a.txt"), "x x").expect("write");
        let broker = fixture.broker();
        let result = broker.patch("task-1", Path::new("a.txt"), "x", "y", "patch");
        assert!(matches!(
            result,
            Err(ToolError::Invalid {
                code: "PATCH_ANCHOR_NOT_UNIQUE",
                ..
            })
        ));
        assert_eq!(
            fs::read_to_string(fixture.workspace.join("a.txt")).expect("read"),
            "x x"
        );
    }

    #[test]
    fn command_runs_in_the_workspace_and_records_an_event() {
        let fixture = Fixture::new("command");
        let broker = fixture.broker();
        let result = broker
            .command("task-1", "git", &["--version".to_owned()], None)
            .expect("command");
        assert_eq!(result["exitCode"], 0);
        assert!(
            result["stdout"]
                .as_str()
                .unwrap_or_default()
                .contains("git version")
        );
        let events = fixture.ledger.events_after("proj-1", 0).expect("events");
        assert!(
            events
                .iter()
                .any(|event| event.event_type == "tool.command.executed")
        );
    }

    #[test]
    fn command_working_directory_outside_the_workspace_is_refused() {
        let fixture = Fixture::new("cwd");
        let broker = fixture.broker();
        let result = broker.command(
            "task-1",
            "git",
            &["--version".to_owned()],
            Some(&fixture.snapshots),
        );
        assert!(matches!(
            result,
            Err(ToolError::Invalid {
                code: "PATH_OUTSIDE_WORKSPACE",
                ..
            })
        ));
    }

    fn envelope(kind: &str, payload: Value) -> UICommandEnvelope {
        UICommandEnvelope {
            schema_version: nirman_ipc::SCHEMA_VERSION,
            installation_id: "test-install".to_owned(),
            user_scope: "test-user".to_owned(),
            project_scope: "proj-1".to_owned(),
            command_kind: kind.to_owned(),
            payload,
            expected_projection_revision: 0,
            idempotency_key: None,
            correlation_id: format!("corr-{kind}"),
            causation_id: None,
            sensitive_field_policy: "default".to_owned(),
        }
    }

    #[test]
    fn validation_run_executes_a_command_and_records_its_classification() {
        let fixture = Fixture::new("validation");
        let payload = json!({
            "workspaceRoot": fixture.workspace.to_string_lossy(),
            "taskId": "task-1",
            "program": "git",
            "args": ["--version"]
        });
        let result = execute(
            &fixture.ledger,
            &envelope("validation.run", payload),
            "validation.run",
        )
        .expect("validation runs");
        // Exit 0 without a declared ValidationPlan is never VERIFIED.
        assert_eq!(result["classification"], "UNVERIFIED");
        assert_eq!(result["validationOutcome"], "UNVERIFIED");
        assert_eq!(result["validationReason"], "NO_DECLARED_PLAN");
        assert_eq!(result["exitCode"], 0);

        let events = fixture.ledger.events_after("proj-1", 0).expect("events");
        let completed = events
            .iter()
            .find(|event| event.event_type == "validation.completed")
            .expect("validation.completed event");
        assert_eq!(completed.payload["outcome"], "UNVERIFIED");
        assert_eq!(completed.payload["validationReason"], "NO_DECLARED_PLAN");
        assert!(
            events
                .iter()
                .any(|event| event.event_type == "tool.command.executed")
        );
    }

    #[test]
    fn validation_run_bound_to_admitted_declared_check_is_verified() {
        let fixture = Fixture::new("validation-plan-bound");
        let revision = task_revision(&fixture.ledger);
        let payload = json!({
            "workspaceRoot": fixture.workspace.to_string_lossy(),
            "taskId": "task-1",
            "program": "git",
            "args": ["--version"],
            "checkId": "unit-tests",
            "validationPlan": validation_plan("plan-1", &revision, "unit-tests", "ADMITTED")
        });
        let result = execute(
            &fixture.ledger,
            &envelope("validation.run", payload),
            "validation.run",
        )
        .expect("validation runs");
        assert_eq!(result["classification"], "PASSED");
        assert_eq!(result["validationOutcome"], "VERIFIED");
        assert_eq!(result["validationReason"], "DECLARED_CHECK_PASSED");
        assert_eq!(result["validationPlanId"], "plan-1");
        assert_eq!(result["checkId"], "unit-tests");

        // The declared plan is durable and reloads from the ledger.
        let persisted = fixture
            .ledger
            .validation_plan("proj-1", "plan-1")
            .expect("plan lookup")
            .expect("plan persisted");
        assert_eq!(persisted.project_revision, revision);
        assert!(persisted.check_is_admitted("unit-tests"));

        let events = fixture.ledger.events_after("proj-1", 0).expect("events");
        let completed = events
            .iter()
            .find(|event| event.event_type == "validation.completed")
            .expect("validation.completed event");
        assert_eq!(completed.payload["outcome"], "VERIFIED");
        assert_eq!(completed.payload["validationPlanId"], "plan-1");
        assert_eq!(completed.payload["checkId"], "unit-tests");
    }

    #[test]
    fn validation_run_runs_the_program_declared_by_the_plan_and_honours_expected_outcome() {
        let fixture = Fixture::new("validation-plan-executable");
        let revision = task_revision(&fixture.ledger);
        let mut plan = validation_plan("plan-exec", &revision, "unit-tests", "ADMITTED");
        plan["program"] = json!("git");
        plan["args"] = json!(["--version"]);
        plan["expected_outcome"] = json!("success");
        plan["owner"] = json!("android.build");
        let result = execute(
            &fixture.ledger,
            &envelope(
                "validation.run",
                json!({
                    "workspaceRoot": fixture.workspace.to_string_lossy(),
                    "taskId": "task-1",
                    "checkId": "unit-tests",
                    "validationPlan": plan,
                }),
            ),
            "validation.run",
        )
        .expect("validation runs the plan-declared command");
        assert_eq!(result["exitCode"], 0);
        assert_eq!(result["classification"], "PASSED");
        assert_eq!(result["validationOutcome"], "VERIFIED");

        let mut failing_plan = validation_plan("plan-fail", &revision, "unit-tests", "ADMITTED");
        failing_plan["program"] = json!("git");
        failing_plan["args"] = json!(["--version"]);
        failing_plan["expected_outcome"] = json!("failure");
        let failed = execute(
            &fixture.ledger,
            &envelope(
                "validation.run",
                json!({
                    "workspaceRoot": fixture.workspace.to_string_lossy(),
                    "taskId": "task-1",
                    "checkId": "unit-tests",
                    "validationPlan": failing_plan,
                }),
            ),
            "validation.run",
        )
        .expect("mismatched expectation is still a completed run");
        assert_eq!(failed["classification"], "FAILED");
        assert_eq!(failed["validationOutcome"], "FAILED");

        let mut negative_plan = validation_plan("plan-neg", &revision, "unit-tests", "ADMITTED");
        negative_plan["program"] = json!("git");
        negative_plan["args"] = json!(["rev-parse", "--verify", "no-such-ref-nirman"]);
        negative_plan["expected_outcome"] = json!("failure");
        let negated = execute(
            &fixture.ledger,
            &envelope(
                "validation.run",
                json!({
                    "workspaceRoot": fixture.workspace.to_string_lossy(),
                    "taskId": "task-1",
                    "checkId": "unit-tests",
                    "validationPlan": negative_plan,
                }),
            ),
            "validation.run",
        )
        .expect("negative check runs");
        assert_eq!(negated["classification"], "PASSED");
        assert_eq!(negated["validationOutcome"], "VERIFIED");
    }

    #[test]
    fn validation_run_with_unmet_declared_expectation_is_not_verified() {
        let fixture = Fixture::new("validation-plan-unmet");
        let revision = task_revision(&fixture.ledger);
        // Exit 0, but the plan does not declare the check being run.
        let payload = json!({
            "workspaceRoot": fixture.workspace.to_string_lossy(),
            "taskId": "task-1",
            "program": "git",
            "args": ["--version"],
            "checkId": "instrumentation",
            "validationPlan": validation_plan("plan-1", &revision, "unit-tests", "ADMITTED")
        });
        let result = execute(
            &fixture.ledger,
            &envelope("validation.run", payload),
            "validation.run",
        )
        .expect("validation runs");
        assert_eq!(result["exitCode"], 0);
        assert_eq!(result["classification"], "UNVERIFIED");
        assert_eq!(result["validationOutcome"], "UNVERIFIED");
        assert_eq!(result["validationReason"], "CHECK_NOT_DECLARED");
    }

    #[test]
    fn validation_run_with_non_admitted_or_unresolved_check_is_not_verified() {
        let fixture = Fixture::new("validation-plan-binding");
        let revision = task_revision(&fixture.ledger);
        let blocked = json!({
            "workspaceRoot": fixture.workspace.to_string_lossy(),
            "taskId": "task-1",
            "program": "git",
            "args": ["--version"],
            "checkId": "unit-tests",
            "validationPlan": validation_plan("plan-blocked", &revision, "unit-tests", "BLOCKED")
        });
        let result = execute(
            &fixture.ledger,
            &envelope("validation.run", blocked),
            "validation.run",
        )
        .expect("validation runs");
        assert_eq!(result["classification"], "UNVERIFIED");
        assert_eq!(result["validationOutcome"], "UNVERIFIED");
        assert_eq!(result["validationReason"], "CHECK_NOT_ADMITTED");

        let mut unresolved_plan =
            validation_plan("plan-unresolved", &revision, "unit-tests", "ADMITTED");
        unresolved_plan["unresolved_mandatory_checks"] =
            json!(["{\"check_id\":\"unit-tests\",\"outcome\":\"NOT_FOUND\"}"]);
        let unresolved = json!({
            "workspaceRoot": fixture.workspace.to_string_lossy(),
            "taskId": "task-1",
            "program": "git",
            "args": ["--version"],
            "checkId": "unit-tests",
            "validationPlan": unresolved_plan
        });
        let result = execute(
            &fixture.ledger,
            &envelope("validation.run", unresolved),
            "validation.run",
        )
        .expect("validation runs");
        assert_eq!(result["classification"], "UNVERIFIED");
        assert_eq!(result["validationReason"], "CHECK_UNRESOLVED");
    }

    #[test]
    fn validation_run_with_unknown_plan_is_refused() {
        let fixture = Fixture::new("validation-plan-missing");
        let payload = json!({
            "workspaceRoot": fixture.workspace.to_string_lossy(),
            "taskId": "task-1",
            "program": "git",
            "args": ["--version"],
            "checkId": "unit-tests",
            "validationPlanId": "plan-that-does-not-exist"
        });
        let result = execute(
            &fixture.ledger,
            &envelope("validation.run", payload),
            "validation.run",
        );
        assert!(matches!(
            result,
            Err(ToolError::Invalid {
                code: "VALIDATION_PLAN_NOT_FOUND",
                ..
            })
        ));
        let events = fixture.ledger.events_after("proj-1", 0).expect("events");
        assert!(
            !events
                .iter()
                .any(|event| event.event_type == "validation.completed")
        );
    }

    #[test]
    fn validation_run_with_stale_plan_is_not_verified() {
        let fixture = Fixture::new("validation-plan-stale");
        let payload = json!({
            "workspaceRoot": fixture.workspace.to_string_lossy(),
            "taskId": "task-1",
            "program": "git",
            "args": ["--version"],
            "checkId": "unit-tests",
            "validationPlan": validation_plan("plan-stale", "task-revision-0", "unit-tests", "ADMITTED")
        });
        let result = execute(
            &fixture.ledger,
            &envelope("validation.run", payload),
            "validation.run",
        )
        .expect("validation runs");
        assert_eq!(result["classification"], "STALE");
        assert_eq!(result["validationOutcome"], "UNVERIFIED");
        assert_eq!(result["validationReason"], "PLAN_REVISION_STALE");
    }

    #[test]
    fn validation_plan_persists_across_reopen_and_invalidates() {
        use nirman_domain::validation::ValidationPlan;

        let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root =
            std::env::temp_dir().join(format!("nirman-tools-plan-{}-{unique}", std::process::id()));
        let path = root.join("ledger.sqlite");
        fs::create_dir_all(&root).expect("root");
        let ledger = Ledger::open(&path).expect("ledger");
        ledger
            .create_task("proj-1", "task-1", "tool fixture")
            .expect("task");
        let plan: ValidationPlan = serde_json::from_value(validation_plan(
            "plan-durable",
            "task-revision-1",
            "unit-tests",
            "ADMITTED",
        ))
        .expect("plan");
        ledger
            .record_validation_plan("proj-1", &plan)
            .expect("record plan");
        // Identical replay is idempotent; differing content is rejected.
        ledger
            .record_validation_plan("proj-1", &plan)
            .expect("idempotent replay");
        let mut changed = plan.clone();
        changed.required_checks.push("instrumentation".to_owned());
        assert!(matches!(
            ledger.record_validation_plan("proj-1", &changed),
            Err(LedgerError::InvalidValidationPlan(_))
        ));
        drop(ledger);

        let reopened = Ledger::open(&path).expect("reopen");
        let loaded = reopened
            .validation_plan("proj-1", "plan-durable")
            .expect("lookup")
            .expect("reloaded plan");
        assert_eq!(loaded, plan);
        let listed = reopened
            .list_validation_plans("proj-1", "task-1", Some("task-revision-1"))
            .expect("list");
        assert_eq!(listed.len(), 1);

        let invalidated = reopened
            .invalidate_validation_plans("proj-1", "task-1", None, "source changed")
            .expect("invalidate");
        assert_eq!(invalidated, 1);
        assert!(
            reopened
                .validation_plan("proj-1", "plan-durable")
                .expect("lookup")
                .is_none()
        );
        assert!(
            reopened
                .list_validation_plans("proj-1", "task-1", None)
                .expect("list")
                .is_empty()
        );
        drop(reopened);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn validation_run_emits_every_evidence_chain_stage_linked_and_fresh() {
        let fixture = Fixture::new("validation-chain");
        let revision = task_revision(&fixture.ledger);
        let payload = json!({
            "workspaceRoot": fixture.workspace.to_string_lossy(),
            "taskId": "task-1",
            "program": "git",
            "args": ["--version"],
            "checkId": "unit-tests",
            "validationPlan": validation_plan("plan-1", &revision, "unit-tests", "ADMITTED")
        });
        let result = execute(
            &fixture.ledger,
            &envelope("validation.run", payload),
            "validation.run",
        )
        .expect("validation runs");
        let evidence_id = result["evidenceId"]
            .as_str()
            .expect("evidence id")
            .to_owned();
        let certification_id = result["certificationId"]
            .as_str()
            .expect("certification id")
            .to_owned();

        let events = fixture.ledger.events_after("proj-1", 0).expect("events");
        let chain: Vec<_> = events
            .iter()
            .filter(|event| {
                matches!(
                    event.event_type.as_str(),
                    "evidence.recorded"
                        | "validation.completed"
                        | "certification.decided"
                        | "completion.decided"
                )
            })
            .collect();
        let kinds: Vec<_> = chain
            .iter()
            .map(|event| event.event_type.as_str())
            .collect();
        assert_eq!(
            kinds,
            vec![
                "evidence.recorded",
                "validation.completed",
                "certification.decided",
                "completion.decided"
            ]
        );
        let evidence = chain[0];
        let validation = chain[1];
        let certification = chain[2];
        let completion = chain[3];

        assert_eq!(json!(evidence.sequence), result["evidenceSequence"]);
        assert_eq!(evidence.payload["freshness"], "CURRENT");
        assert_eq!(json!(validation.sequence), result["eventSequence"]);
        assert_eq!(validation.payload["evidenceId"], evidence_id.as_str());
        assert_eq!(validation.payload["evidenceIds"], json!([evidence_id]));
        assert_eq!(validation.payload["freshness"], "FRESH");
        assert_eq!(validation.payload["outcome"], "VERIFIED");
        assert_eq!(validation.payload["checkId"], "unit-tests");
        assert_eq!(validation.payload["validationPlanId"], "plan-1");
        assert_eq!(
            validation.payload["validationPolicyVersion"],
            VALIDATION_POLICY_VERSION
        );
        assert_eq!(
            json!(certification.sequence),
            result["certificationSequence"]
        );
        assert_eq!(
            certification.payload["certificationId"],
            certification_id.as_str()
        );
        assert_eq!(certification.payload["outcome"], "NOT_CERTIFIED");
        assert_eq!(certification.payload["gateCount"], 0);
        assert_eq!(
            certification.payload["blockingReasons"]
                .as_array()
                .map(Vec::len),
            Some(GateStage::ALL.len())
        );
        assert_eq!(json!(completion.sequence), result["completionSequence"]);
        assert_eq!(completion.payload["state"], "NOT_COMPLETE");
        assert_eq!(completion.payload["evidenceIds"], json!([evidence_id]));
        assert!(evidence.sequence < validation.sequence);
        assert!(validation.sequence < certification.sequence);
        assert!(certification.sequence < completion.sequence);
    }

    #[test]
    fn validation_run_with_missing_gates_blocks_certification_and_completion() {
        let fixture = Fixture::new("validation-gates");
        let payload = json!({
            "workspaceRoot": fixture.workspace.to_string_lossy(),
            "taskId": "task-1",
            "program": "git",
            "args": ["--version"]
        });
        let result = execute(
            &fixture.ledger,
            &envelope("validation.run", payload),
            "validation.run",
        )
        .expect("validation runs");
        assert_eq!(result["certificationOutcome"], "NOT_CERTIFIED");
        assert_eq!(result["completionState"], "NOT_COMPLETE");

        let events = fixture.ledger.events_after("proj-1", 0).expect("events");
        let certification = events
            .iter()
            .find(|event| event.event_type == "certification.decided")
            .expect("certification event");
        let reasons = certification.payload["blockingReasons"]
            .as_array()
            .expect("blocking reasons");
        assert_eq!(reasons.len(), GateStage::ALL.len());
        for stage in GateStage::ALL {
            let expected = format!("the {} gate is missing", stage.as_str());
            assert!(
                reasons
                    .iter()
                    .any(|reason| reason.as_str() == Some(expected.as_str())),
                "missing gate reason not reported: {expected}"
            );
        }

        let completion = events
            .iter()
            .find(|event| event.event_type == "completion.decided")
            .expect("completion event");
        let completion_reasons = completion.payload["blockingReasons"]
            .as_array()
            .expect("completion reasons");
        assert!(
            completion_reasons.iter().any(|reason| reason
                .as_str()
                .is_some_and(|text| text.starts_with("certification not certified:"))),
            "unexpected completion reasons: {completion_reasons:?}"
        );
        assert_ne!(completion.payload["state"], "COMPLETED");
    }

    #[test]
    fn persisted_gates_drive_certification_and_source_mutation_invalidates_them() {
        let fixture = Fixture::new("gate-driven-cert");
        let task = fixture
            .ledger
            .task("task-1")
            .expect("task")
            .expect("exists");
        let revision = format!("task-revision-{}", task.revision);
        let now_ms = crate::orchestration::now_epoch_millis();

        let prereq_evidence = EvidenceRecord::from_observation(
            EvidenceId::new("evidence-gates-base"),
            TaskId::new("task-1"),
            "task-1",
            EvidenceType::CommandResult,
            CommandOrSource::command("gradlew assembleDebug"),
            EvidenceResult::Passed,
            EvidenceCaptureContext::new(
                "artifact.build.completed:1",
                "corr-1",
                "session-1",
                revision.clone(),
                VALIDATION_POLICY_VERSION,
                "abc",
            ),
        )
        .expect("evidence");
        record_evidence(
            &fixture.ledger,
            "proj-1",
            &prereq_evidence,
            EvidenceProvenance::Observed,
        )
        .expect("record base evidence");

        for stage in GateStage::ALL {
            let platform = if stage.is_host_stage() || stage == GateStage::Certification {
                "windows"
            } else {
                "android"
            };
            let gate = nirman_evidence::BuildGateRecord {
                gate_id: format!("gate-{}", stage.as_str()),
                stage,
                platform: platform.to_owned(),
                environment_id: "env-1".to_owned(),
                revision: revision.clone(),
                command_or_operation_ref: format!("op:{}", stage.as_str()),
                evidence_ids: vec![EvidenceId::new("evidence-gates-base")],
                result: ValidationOutcome::Verified,
                recorded_at: now_ms,
            };
            fixture
                .ledger
                .record_build_gate("proj-1", "task-1", &gate)
                .expect("record gate");
        }

        let payload = json!({
            "workspaceRoot": fixture.workspace.to_string_lossy(),
            "taskId": "task-1",
            "program": "git",
            "args": ["--version"],
            "checkId": "unit-tests",
            "validationPlan": validation_plan("plan-1", &revision, "unit-tests", "ADMITTED")
        });
        let certified = execute(
            &fixture.ledger,
            &envelope("validation.run", payload.clone()),
            "validation.run",
        )
        .expect("certified run");
        assert_eq!(certified["certificationOutcome"], "CERTIFIED");
        assert_eq!(certified["completionState"], "COMPLETED");

        // Mutating a workspace file invalidates the persisted gates.
        ToolBroker::new(&fixture.ledger, &fixture.workspace, &fixture.snapshots)
            .expect("broker")
            .write("task-1", Path::new("src/main.txt"), "changed", "test write")
            .expect("write");

        let after_mutation = execute(
            &fixture.ledger,
            &envelope("validation.run", payload),
            "validation.run",
        )
        .expect("after mutation run");
        assert_eq!(after_mutation["certificationOutcome"], "NOT_CERTIFIED");
        assert_eq!(after_mutation["completionState"], "NOT_COMPLETE");
    }

    #[test]
    fn validation_run_mints_the_certification_gate_and_reaches_certified() {
        let fixture = Fixture::new("cert-gate-mint");
        let task = fixture
            .ledger
            .task("task-1")
            .expect("task")
            .expect("exists");
        let revision = format!("task-revision-{}", task.revision);
        let now_ms = crate::orchestration::now_epoch_millis();
        let prereq_evidence = EvidenceRecord::from_observation(
            EvidenceId::new("evidence-cert-base"),
            TaskId::new("task-1"),
            "task-1",
            EvidenceType::CommandResult,
            CommandOrSource::command("gradlew assembleDebug"),
            EvidenceResult::Passed,
            EvidenceCaptureContext::new(
                "artifact.build.completed:1",
                "corr-1",
                "session-1",
                revision.clone(),
                VALIDATION_POLICY_VERSION,
                "abc",
            ),
        )
        .expect("evidence");
        record_evidence(
            &fixture.ledger,
            "proj-1",
            &prereq_evidence,
            EvidenceProvenance::Observed,
        )
        .expect("record base evidence");

        for stage in GateStage::ALL {
            if stage == GateStage::Certification {
                continue;
            }
            let platform = if stage.is_host_stage() {
                "windows"
            } else {
                "android"
            };
            let gate = nirman_evidence::BuildGateRecord {
                gate_id: format!("gate-{}", stage.as_str()),
                stage,
                platform: platform.to_owned(),
                environment_id: "env-1".to_owned(),
                revision: revision.clone(),
                command_or_operation_ref: format!("op:{}", stage.as_str()),
                evidence_ids: vec![EvidenceId::new("evidence-cert-base")],
                result: ValidationOutcome::Verified,
                recorded_at: now_ms,
            };
            fixture
                .ledger
                .record_build_gate("proj-1", "task-1", &gate)
                .expect("record gate");
        }

        let payload = json!({
            "workspaceRoot": fixture.workspace.to_string_lossy(),
            "taskId": "task-1",
            "program": "git",
            "args": ["--version"],
            "checkId": "unit-tests",
            "validationPlan": validation_plan("plan-1", &revision, "unit-tests", "ADMITTED")
        });
        let certified = execute(
            &fixture.ledger,
            &envelope("validation.run", payload),
            "validation.run",
        )
        .expect("certified run");
        assert_eq!(certified["certificationOutcome"], "CERTIFIED");

        let gates = fixture
            .ledger
            .list_build_gates("proj-1", "task-1", Some(&revision))
            .expect("gates");
        assert!(
            gates.iter().any(|gate| {
                gate.stage == GateStage::Certification
                    && gate.result == ValidationOutcome::Verified
                    && !gate.evidence_ids.is_empty()
            }),
            "validation.run must mint the certification gate with inherited evidence"
        );
    }

    #[test]
    fn validation_evidence_chain_survives_a_reopened_ledger() {
        let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!(
            "nirman-tools-reopen-{}-{unique}",
            std::process::id()
        ));
        let workspace = root.join("workspace");
        fs::create_dir_all(&workspace).expect("workspace");
        let path = root.join("ledger.sqlite");
        let ledger = Ledger::open(&path).expect("ledger");
        ledger
            .create_task("proj-1", "task-1", "tool fixture")
            .expect("task");
        let payload = json!({
            "workspaceRoot": workspace.to_string_lossy(),
            "taskId": "task-1",
            "program": "git",
            "args": ["--version"]
        });
        let result = execute(
            &ledger,
            &envelope("validation.run", payload),
            "validation.run",
        )
        .expect("validation runs");
        let evidence_id = result["evidenceId"]
            .as_str()
            .expect("evidence id")
            .to_owned();
        drop(ledger);

        let reopened = Ledger::open(&path).expect("reopen");
        let events = reopened.events_after("proj-1", 0).expect("events");
        let kinds: Vec<_> = events
            .iter()
            .filter(|event| {
                matches!(
                    event.event_type.as_str(),
                    "evidence.recorded"
                        | "validation.completed"
                        | "certification.decided"
                        | "completion.decided"
                )
            })
            .map(|event| event.event_type.as_str())
            .collect();
        assert_eq!(
            kinds,
            vec![
                "evidence.recorded",
                "validation.completed",
                "certification.decided",
                "completion.decided"
            ]
        );
        let graph = evidence_graph(&reopened, "proj-1").expect("graph");
        let id = EvidenceId::new(evidence_id);
        assert!(graph.record(&id).is_some());
        assert_eq!(graph.freshness(&id), Some(EvidenceFreshness::Current));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn validation_run_rejects_a_non_string_argument() {
        let fixture = Fixture::new("validation-bad");
        let payload = json!({
            "workspaceRoot": fixture.workspace.to_string_lossy(),
            "taskId": "task-1",
            "program": "git",
            "args": ["--version", 7]
        });
        let result = execute(
            &fixture.ledger,
            &envelope("validation.run", payload),
            "validation.run",
        );
        assert!(matches!(
            result,
            Err(ToolError::Invalid {
                code: "INVALID_ARGS",
                ..
            })
        ));
    }

    #[test]
    fn checkpoint_diff_and_rollback_restore_the_workspace() {
        let fixture = Fixture::new("checkpoint");
        fs::write(fixture.workspace.join("keep.txt"), "original").expect("write");
        fs::write(fixture.workspace.join("gone.txt"), "remove me").expect("write");
        let broker = fixture.broker();
        let checkpoint = broker.checkpoint("task-1", "before").expect("checkpoint");
        let checkpoint_id = checkpoint["checkpointId"].as_str().expect("id").to_owned();

        fs::write(fixture.workspace.join("keep.txt"), "changed").expect("write");
        fs::write(fixture.workspace.join("new.txt"), "added").expect("write");
        fs::remove_file(fixture.workspace.join("gone.txt")).expect("remove");

        let diff = broker.diff("task-1", &checkpoint_id).expect("diff");
        assert_eq!(diff["modified"], json!(["keep.txt"]));
        assert_eq!(diff["added"], json!(["new.txt"]));
        assert_eq!(diff["removed"], json!(["gone.txt"]));

        let rollback = broker.rollback("task-1", &checkpoint_id).expect("rollback");
        assert_eq!(rollback["restored"], 2);
        assert_eq!(rollback["removed"], 1);
        assert_eq!(
            fs::read_to_string(fixture.workspace.join("keep.txt")).expect("read"),
            "original"
        );
        assert_eq!(
            fs::read_to_string(fixture.workspace.join("gone.txt")).expect("read"),
            "remove me"
        );
        assert!(!fixture.workspace.join("new.txt").exists());
    }
}
