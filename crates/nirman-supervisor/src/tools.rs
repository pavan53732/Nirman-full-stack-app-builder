//! The M5 tool broker: the supervisor-side execution of workspace tools behind
//! the policy authority, the durable event stream, and checkpoint snapshots
//! (build spec §23.7, §26.5; technical architecture §3.4, §44.1).
//!
//! Every tool call resolves its path inside the approved workspace, asks
//! `PolicyEngine` for a decision, and records what happened in the ledger. A
//! mutation checkpoints the workspace first, so a failed repair can roll back.
//! Nothing here grants authority: the broker is the executor the control plane
//! owns, and a model or worker can only propose the call.

use nirman_control_plane::{Ledger, LedgerError};
use nirman_ipc::UICommandEnvelope;
use nirman_policy::{PolicyEngine, PolicyOutcome, PolicyRequest};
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
        Ok(json!({
            "path": self.relative(&path),
            "bytes": patched.len(),
            "sha256": sha256_hex(patched.as_bytes()),
            "checkpointId": checkpoint.checkpoint_id,
            "eventSequence": sequence,
        }))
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

        let mut child = Command::new(program)
            .args(args)
            .current_dir(&working_directory)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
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
            let program = payload
                .get("program")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("MISSING_PROGRAM", "program is required"))?;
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
            let broker = ToolBroker::new(ledger, workspace, default_snapshot_root())?;
            let command = broker.command(task_id, program, &args, cwd)?;
            let exit_code = command.get("exitCode").and_then(Value::as_i64);
            let timed_out = command
                .get("timedOut")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let classification = if exit_code == Some(0) && !timed_out {
                "PASSED"
            } else {
                "FAILED"
            };
            let project = ledger
                .task(task_id)?
                .map(|task| task.project_id)
                .ok_or_else(|| invalid("TASK_NOT_FOUND", "the named task does not exist"))?;
            let sequence = ledger.record_event(
                &project,
                "validation.completed",
                Some(task_id),
                json!({
                    "classification": classification,
                    "program": program,
                    "argumentCount": args.len(),
                    "exitCode": exit_code,
                    "timedOut": timed_out,
                }),
            )?;
            Ok(json!({
                "classification": classification,
                "exitCode": exit_code,
                "timedOut": timed_out,
                "command": command,
                "eventSequence": sequence,
            }))
        }
        other => Err(invalid(
            "TOOL_UNAVAILABLE",
            format!("the tool for '{other}' is not implemented in this build"),
        )),
    }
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
        assert_eq!(result["classification"], "PASSED");
        assert_eq!(result["exitCode"], 0);

        let events = fixture.ledger.events_after("proj-1", 0).expect("events");
        assert!(
            events
                .iter()
                .any(|event| event.event_type == "validation.completed")
        );
        assert!(
            events
                .iter()
                .any(|event| event.event_type == "tool.command.executed")
        );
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
