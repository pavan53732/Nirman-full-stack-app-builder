//! Project workspace creation (build spec §79.14, technical architecture §47.2)
//! and the pre-mutation task checkpoint of build spec §11.5 and §27.6.
//!
//! The workspace path is derived from the account SID, never from a username,
//! and is allocated under `C:\Nirman\<sid8>\p\`; a workspace outside that root
//! is refused because a path under the profile, the Desktop, or a synced folder
//! is exactly what §79.14 forbids. The source identity is the canonical project
//! fingerprint of TA §47.2, so a later transaction can prove it read the revision
//! the checkpoint recorded.

use crate::roots;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// `Project` field of `nirman-schemas.md` §1.7, restricted to the fields the
/// workspace creates and the source identity binds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRecord {
    /// `id` field of the canonical record.
    pub id: String,
    /// `name` field of the canonical record.
    pub name: String,
    /// `rootPath` field of the canonical record.
    pub root_path: String,
    /// `projectType` field of the canonical record: always `android`.
    pub project_type: String,
    /// `framework` field of the canonical record: the resolved adapter.
    pub framework: String,
    /// `targetPlatforms` field of the canonical record: exactly `["android"]`.
    pub target_platforms: Vec<String>,
    /// `createdAt` field of the canonical record.
    pub created_at: String,
    /// `updatedAt` field of the canonical record.
    pub updated_at: String,
    /// `activeCheckpointId` field of the canonical record.
    pub active_checkpoint_id: Option<String>,
    /// `providerProfileId` field of the canonical record.
    pub provider_profile_id: Option<String>,
    /// `policyId` field of the canonical record.
    pub policy_id: Option<String>,
}

/// A defect that prevents a workspace from being created or bound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceDefect {
    /// The requested root is not under `C:\Nirman\<sid8>\p\` (BS §79.14).
    OutsideTheManagedRoot {
        /// The requested root.
        requested: String,
        /// The root the account is allowed to use.
        expected: String,
    },
    /// The requested root is a file, or its parent is not a directory.
    NotADirectory(String),
    /// The project id is not usable as a single path segment.
    InvalidProjectId(String),
    /// The workspace could not be created or read.
    Io(String),
    /// The file count exceeds the bound of the fingerprint walk.
    TooManyFiles {
        /// The observed count.
        observed: usize,
        /// The bound.
        limit: usize,
    },
}

impl WorkspaceDefect {
    /// A stable code for logs and typed errors.
    pub fn code(&self) -> &'static str {
        match self {
            Self::OutsideTheManagedRoot { .. } => "WORKSPACE_OUTSIDE_MANAGED_ROOT",
            Self::NotADirectory(_) => "WORKSPACE_NOT_A_DIRECTORY",
            Self::InvalidProjectId(_) => "WORKSPACE_PROJECT_ID_INVALID",
            Self::Io(_) => "WORKSPACE_IO_FAILED",
            Self::TooManyFiles { .. } => "WORKSPACE_FILE_LIMIT_EXCEEDED",
        }
    }
}

/// The bound on the fingerprint walk. A generated Android project is a few
/// thousand files at most; the bound keeps a mis-set root from scanning a disk.
pub const MAX_FINGERPRINT_FILES: usize = 200_000;

/// The identity of the source revision of a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceIdentity {
    /// The canonical project fingerprint of TA §47.2.
    pub source_fingerprint: String,
    /// The files the fingerprint covers, by POSIX-relative path, with their
    /// SHA-256 digest.
    pub content_hashes: BTreeMap<String, String>,
    /// The toolchain-lock hash mixed into the fingerprint.
    pub toolchain_lock_hash: String,
    /// The technology-plan hash mixed into the fingerprint.
    pub technology_plan_hash: String,
}

impl SourceIdentity {
    /// The `revisionReference` a checkpoint records: the fingerprint with the
    /// file count, so a reader can tell an empty workspace from a mismatched one.
    pub fn revision_reference(&self) -> String {
        format!(
            "source:{}:{}",
            self.source_fingerprint,
            self.content_hashes.len()
        )
    }
}

/// A created Android project workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectWorkspace {
    /// The canonical `Project` record.
    pub project: ProjectRecord,
    /// The source identity observed right after the workspace was created.
    pub source: SourceIdentity,
}

/// A workspace whose shape is admitted and whose current source identity is
/// read, but which has not been created or mutated yet.
///
/// Planning is the inspection half of build spec §6: a caller observes the
/// revision, writes a durable checkpoint, and only then calls `create`, so no
/// file system mutation happens before the checkpoint that describes it.
#[derive(Debug, Clone)]
pub struct PlannedWorkspace {
    /// The project record, with the root path the workspace resolves to.
    pub project: ProjectRecord,
    /// The root directory the workspace will occupy.
    pub root: PathBuf,
    /// The source identity observed before the mutation.
    pub before: SourceIdentity,
}

impl PlannedWorkspace {
    /// Create the root and its ancestors, then observe the source identity the
    /// workspace now has.
    pub fn create(
        self,
        toolchain_lock_hash: &str,
        technology_plan_hash: &str,
    ) -> Result<ProjectWorkspace, WorkspaceDefect> {
        create_directories(&self.root)?;
        let source = observe_source(&self.root, toolchain_lock_hash, technology_plan_hash)?;
        Ok(ProjectWorkspace {
            project: self.project,
            source,
        })
    }
}

/// Admit the project and read the source identity of the root it names, without
/// writing anything.
///
/// The root is accepted only when it ends with the account's
/// `\\Nirman\\<sid8>\\p\\<project id>` shape, so a root under the user profile,
/// the Desktop, or a synced folder is refused whatever drive it is on — which is
/// also what lets a test mount the managed shape on a scratch disk instead of
/// writing to the real `C:\Nirman`.
pub fn plan_workspace(
    sid: &str,
    mut project: ProjectRecord,
    toolchain_lock_hash: &str,
    technology_plan_hash: &str,
) -> Result<PlannedWorkspace, WorkspaceDefect> {
    // BS §79.14 fixes the workspace segment as one eight-character id, so a
    // project id that is not that shape cannot name a managed workspace.
    if project.id.is_empty()
        || project.id.contains(['/', '\\', ':'])
        || project.id == "."
        || project.id == ".."
        || !roots::is_id(&project.id.to_ascii_lowercase())
    {
        return Err(WorkspaceDefect::InvalidProjectId(project.id.clone()));
    }
    if project.target_platforms != vec!["android".to_string()] {
        return Err(WorkspaceDefect::InvalidProjectId(format!(
            "target platforms must be exactly [android], found {:?}",
            project.target_platforms
        )));
    }
    let expected_root = roots::project_root(sid, &project.id);
    // The managed root is the four segments of BS §79.14, `Nirman`, `<sid8>`,
    // `p`, and the eight-character project id. The path must end with exactly
    // those segments (not merely contain them as a suffix of a longer name),
    // and none of its ancestors may be a user-content directory such as the
    // Desktop or a OneDrive-synced folder. A host is free to place the account
    // root on another drive only by changing `roots::user_root`, not by passing
    // a path.
    match managed_workspace_segment(&project.root_path, sid) {
        Some(segment) if segment == project.id.to_ascii_lowercase() => {}
        _ => {
            return Err(WorkspaceDefect::OutsideTheManagedRoot {
                requested: project.root_path.clone(),
                expected: expected_root,
            });
        }
    }
    // Record the path the workspace resolves to, without the runtime's long-path
    // prefix, so a durable record never stores a form the guard would refuse.
    let requested = PathBuf::from(&project.root_path);
    let root = strip_verbatim(&requested);
    // Resolving reparse points can move the root: a junction under the managed
    // shape may point at the profile or another protected directory. The
    // admitted path is therefore re-checked after resolution, not only before.
    match managed_workspace_segment(&root.to_string_lossy(), sid) {
        Some(segment) if segment == project.id.to_ascii_lowercase() => {}
        _ => {
            return Err(WorkspaceDefect::OutsideTheManagedRoot {
                requested: project.root_path.clone(),
                expected: expected_root,
            });
        }
    }
    project.root_path = root.to_string_lossy().into_owned();
    let before = if root.is_dir() {
        observe_source(&root, toolchain_lock_hash, technology_plan_hash)?
    } else {
        // A root that does not exist yet holds no file, and its identity is the
        // identity of the empty set bound to the same toolchain and plan.
        identity(&[], toolchain_lock_hash, technology_plan_hash)
    };
    Ok(PlannedWorkspace {
        project,
        root,
        before,
    })
}

/// Create the root and its per-user ancestors (`C:\Nirman\<sid8>\p`), each once.
fn create_directories(root: &Path) -> Result<(), WorkspaceDefect> {
    if let Some(parent) = root.parent()
        && !parent.is_dir()
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| WorkspaceDefect::Io(format!("{}: {error}", parent.display())))?;
    }
    match std::fs::create_dir(root) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            if root.is_dir() {
                Ok(())
            } else {
                Err(WorkspaceDefect::NotADirectory(root.display().to_string()))
            }
        }
        Err(error) => Err(WorkspaceDefect::Io(format!("{}: {error}", root.display()))),
    }
}

/// Compare paths case-insensitively with one separator and no trailing one,
/// because the Windows file system is case-insensitive. The `\\?\` long-path
/// prefix the runtime adds is dropped: it names the same directory.
fn normalize(path: &str) -> String {
    let stripped = path.strip_prefix(r"\\?\").unwrap_or(path);
    let stripped = stripped.strip_prefix(r"\\.\").unwrap_or(stripped);
    stripped
        .trim_end_matches(['\\', '/'])
        .replace('/', "\\")
        .to_ascii_lowercase()
}

/// The normalized project-id segment of a managed workspace root, when the
/// path has the exact `\\Nirman\\<sid8>\\p\\<8-char-id>` shape of BS §79.14.
///
/// The match is on complete path segments: `...\\Nirman\\<sid8>\\p\\<id>-sibling`
/// and `...\\Desktop\\Nirman\\<sid8>\\p\\<id>` do not qualify, because the
/// segment after `p\\` is not one id, or because an ancestor is a user-content
/// directory the spec forbids.
fn managed_workspace_segment(root_path: &str, sid: &str) -> Option<String> {
    if !Path::new(root_path).is_absolute() {
        return None;
    }
    // Resolve `.` and `..` lexically first: otherwise a relative segment could
    // hide the real ancestor the path resolves to.
    let requested = collapse_dot_segments(&normalize(root_path));
    let anchor = format!("\\nirman\\{}\\p\\", roots::sid8(sid));
    let index = requested.rfind(&anchor)?;
    let segment = &requested[index + anchor.len()..];
    if segment.contains(['\\', '/']) || !roots::is_id(segment) {
        return None;
    }
    if forbidden_ancestor(&requested[..index]) {
        return None;
    }
    Some(segment.to_owned())
}

/// Resolve `.` and `..` components without touching the file system. A `..`
/// never removes the drive or share root.
fn collapse_dot_segments(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('\\') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| !last.ends_with(':')) {
                    parts.pop();
                }
            }
            other => parts.push(other),
        }
    }
    parts.join("\\")
}

/// Whether a path above the managed shape names a location BS §79.14 forbids:
/// the user profile itself, the Desktop, a documents/downloads folder, or a
/// cloud-synced directory such as OneDrive.
fn forbidden_ancestor(ancestor: &str) -> bool {
    let components: Vec<&str> = ancestor
        .split('\\')
        .filter(|part| !part.is_empty())
        .collect();
    let profile = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .and_then(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().to_ascii_lowercase())
        });
    for (index, component) in components.iter().enumerate() {
        let lowered = component.to_ascii_lowercase();
        if matches!(
            lowered.as_str(),
            "desktop"
                | "documents"
                | "downloads"
                | "appdata"
                | "dropbox"
                | "google drive"
                | "icloud drive"
        ) || lowered.starts_with("onedrive")
        {
            return true;
        }
        // The per-user root is the only managed root: a `Nirman` directory that
        // sits directly in the profile is the profile, not a workspace mount.
        if index + 1 == components.len() && profile.as_deref().is_some_and(|name| name == lowered) {
            return true;
        }
    }
    false
}

/// The path without the runtime's long-path prefix, when it resolves to the same
/// directory; otherwise the path itself.
fn strip_verbatim(path: &Path) -> PathBuf {
    match std::fs::canonicalize(path) {
        Ok(resolved) => match resolved.to_string_lossy().strip_prefix(r"\\?\") {
            Some(stripped) => PathBuf::from(stripped),
            None => resolved,
        },
        Err(_) => path.to_path_buf(),
    }
}

/// The canonical project fingerprint of TA §47.2: a hash over the sorted
/// POSIX-relative path of every file, its content digest, and its role, mixed
/// with the toolchain-lock hash and the technology-plan hash.
pub fn observe_source(
    root: &Path,
    toolchain_lock_hash: &str,
    technology_plan_hash: &str,
) -> Result<SourceIdentity, WorkspaceDefect> {
    // The resolved root bounds the walk: a directory that resolves outside it
    // (a junction or symlink) is not part of this workspace (TA §8).
    let canonical_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut files: Vec<(String, String, String)> = Vec::new();
    collect(root, root, &canonical_root, &mut files)?;
    Ok(identity(&files, toolchain_lock_hash, technology_plan_hash))
}

/// The `ProjectFingerprint` of a sorted file set (technical architecture §47.2).
fn identity(
    files: &[(String, String, String)],
    toolchain_lock_hash: &str,
    technology_plan_hash: &str,
) -> SourceIdentity {
    let mut files = files.to_vec();
    files.sort_by(|left, right| left.0.cmp(&right.0));
    let mut content_hashes = BTreeMap::new();
    let mut hasher = Sha256::new();
    for (relative, digest, role) in &files {
        hasher.update(relative.as_bytes());
        hasher.update([0u8]);
        hasher.update(digest.as_bytes());
        hasher.update([0u8]);
        hasher.update(role.as_bytes());
        hasher.update([1u8]);
        content_hashes.insert(relative.clone(), digest.clone());
    }
    hasher.update(toolchain_lock_hash.as_bytes());
    hasher.update([2u8]);
    hasher.update(technology_plan_hash.as_bytes());
    SourceIdentity {
        source_fingerprint: roots::hex(&hasher.finalize()),
        content_hashes,
        toolchain_lock_hash: toolchain_lock_hash.to_string(),
        technology_plan_hash: technology_plan_hash.to_string(),
    }
}

/// Walk `directory`, collecting `(posix relative path, sha256, role)`.
///
/// `canonical_root` is the resolved workspace root. A reparse point that
/// resolves outside it is skipped: following it would read files that are not
/// part of the project and could expose a protected directory (TA §8).
fn collect(
    root: &Path,
    directory: &Path,
    canonical_root: &Path,
    files: &mut Vec<(String, String, String)>,
) -> Result<(), WorkspaceDefect> {
    let entries = std::fs::read_dir(directory)
        .map_err(|error| WorkspaceDefect::Io(format!("{}: {error}", directory.display())))?;
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|error| WorkspaceDefect::Io(format!("{directory:?}: {error}")))?;
        paths.push(entry.path());
    }
    for path in paths {
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|error| WorkspaceDefect::Io(format!("{}: {error}", path.display())))?;
        // A symbolic link is not source: it may name any location, and reading
        // through it would bind the fingerprint to a file outside the project.
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            // A junction is not always reported as a symbolic link, so the
            // resolved location is checked as well.
            let resolved = std::fs::canonicalize(&path)
                .map_err(|error| WorkspaceDefect::Io(format!("{}: {error}", path.display())))?;
            if !resolved.starts_with(canonical_root) {
                continue;
            }
            // Build output, caches, and IDE state are not part of the source
            // revision: including them would make a checkpoint stale after a
            // build that changed no source (TA §47.2).
            if path
                .file_name()
                .is_some_and(|name| is_excluded_directory(&name.to_string_lossy()))
            {
                continue;
            }
            collect(root, &path, canonical_root, files)?;
            continue;
        }
        if !metadata.is_file() {
            // Devices, pipes, and sockets have no content identity to hash and
            // reading one could block.
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .map(|suffix| suffix.to_string_lossy().replace('\\', "/"))
            .map_err(|_| WorkspaceDefect::Io(format!("{} is outside the root", path.display())))?;
        // Credentials and machine-local configuration are excluded from the
        // project fingerprint (TA §47.2): a keystore or `local.properties`
        // must never enter a hash that is recorded in a checkpoint.
        if is_excluded_file(&relative) {
            continue;
        }
        if files.len() >= MAX_FINGERPRINT_FILES {
            return Err(WorkspaceDefect::TooManyFiles {
                observed: files.len(),
                limit: MAX_FINGERPRINT_FILES,
            });
        }
        let bytes = std::fs::read(&path)
            .map_err(|error| WorkspaceDefect::Io(format!("{}: {error}", path.display())))?;
        files.push((
            relative.clone(),
            roots::hex(&Sha256::digest(&bytes)),
            role_of(&relative),
        ));
    }
    Ok(())
}

/// A directory whose contents are generated rather than authored: Gradle build
/// output, the Gradle cache, IDE state, and screen captures (TA §47.2).
fn is_excluded_directory(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "build" | ".gradle" | ".idea" | "captures" | ".kotlin"
    )
}

/// A file that carries credentials or machine-local configuration rather than
/// project source (TA §47.2).
fn is_excluded_file(relative: &str) -> bool {
    let lowered = relative.to_ascii_lowercase();
    lowered.ends_with(".jks")
        || lowered.ends_with(".keystore")
        || lowered == "local.properties"
        || lowered
            .rsplit('/')
            .next()
            .is_some_and(|name| name.starts_with("daemon-") && name.ends_with(".out.log"))
}

/// The role mixed into the fingerprint (TA §47.2). A build output is not part of
/// the source revision, so generated directories are excluded from the walk and
/// every remaining file is source, manifest, or resource.
fn role_of(relative: &str) -> String {
    if relative.ends_with(".kt") || relative.ends_with(".java") {
        "source"
    } else if relative == "AndroidManifest.xml" || relative.ends_with("build.gradle.kts") {
        "build"
    } else {
        "resource"
    }
    .to_string()
}

/// `Checkpoint` of `nirman-schemas.md` §1.10 (build spec §11.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Checkpoint {
    /// `id` field of the canonical record.
    pub id: String,
    /// `projectId` field of the canonical record.
    pub project_id: String,
    /// `taskId` field of the canonical record.
    pub task_id: String,
    /// `tier` field of the canonical record.
    pub tier: CheckpointTier,
    /// `parentCheckpointId` field of the canonical record.
    pub parent_checkpoint_id: Option<String>,
    /// `workspaceId` field of the canonical record.
    pub workspace_id: String,
    /// `leaseId` field of the canonical record.
    pub lease_id: Option<String>,
    /// `revisionReference` field of the canonical record.
    pub revision_reference: String,
    /// `sourceFingerprint` field of the canonical record.
    pub source_fingerprint: String,
    /// `filePaths` field of the canonical record.
    pub file_paths: Vec<String>,
    /// `contentHashes` field of the canonical record.
    pub content_hashes: BTreeMap<String, String>,
    /// `previewRevisionId` field of the canonical record.
    pub preview_revision_id: Option<String>,
    /// `validationSnapshotId` field of the canonical record.
    pub validation_snapshot_id: Option<String>,
    /// `restoreReference` field of the canonical record.
    pub restore_reference: Option<String>,
    /// `validity` field of the canonical record.
    pub validity: CheckpointValidity,
    /// `knownGood` field of the canonical record.
    pub known_good: bool,
    /// `retentionClass` field of the canonical record.
    pub retention_class: RetentionClass,
    /// `evidenceIds` field of the canonical record.
    pub evidence_ids: Vec<String>,
    /// `description` field of the canonical record.
    pub description: String,
    /// `createdAt` field of the canonical record.
    pub created_at: String,
}

/// `Checkpoint.tier` (build spec §27.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum CheckpointTier {
    /// An individual file or small file group.
    File,
    /// The complete project revision, metadata, preview state, and validation.
    Task,
}

/// `Checkpoint.validity` (build spec §11.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum CheckpointValidity {
    /// The workspace, toolchain lock, and dependency snapshot are unchanged.
    Valid,
    /// The conditions the checkpoint was taken under have changed.
    Stale,
    /// The restore reference no longer resolves.
    Invalidated,
}

/// `Checkpoint.retentionClass` (build spec §11.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RetentionClass {
    /// The project's first checkpoint.
    Initial,
    /// The last checkpoint whose validation passed.
    LastKnownGood,
    /// Referenced by a recovery record.
    RecoveryReferenced,
    /// Ordinary recent history.
    Recent,
    /// Eligible for pruning.
    Prunable,
}

impl RetentionClass {
    /// A checkpoint whose class is not `PRUNABLE` is never deleted (BS §11.5).
    pub fn is_prunable(self) -> bool {
        matches!(self, Self::Prunable)
    }
}

/// Capture the pre-mutation task checkpoint of build spec §27.6 and §11.5.
///
/// The checkpoint is taken from the planned workspace, before its root is
/// created, so the record and the mutation it guards are ordered by the caller
/// and never the reverse. A new workspace is `INITIAL` and `VALID`: its restore
/// reference is the source identity it was created with, not a projection of it.
pub fn checkpoint_before_mutation(
    workspace: &PlannedWorkspace,
    task_id: &str,
    workspace_id: &str,
    created_at: &str,
) -> Checkpoint {
    Checkpoint {
        id: format!(
            "checkpoint-{}-{}",
            &workspace.before.source_fingerprint[..12],
            task_id
        ),
        project_id: workspace.project.id.clone(),
        task_id: task_id.to_string(),
        tier: CheckpointTier::Task,
        parent_checkpoint_id: None,
        workspace_id: workspace_id.to_string(),
        lease_id: None,
        revision_reference: workspace.before.revision_reference(),
        source_fingerprint: workspace.before.source_fingerprint.clone(),
        file_paths: workspace.before.content_hashes.keys().cloned().collect(),
        content_hashes: workspace.before.content_hashes.clone(),
        preview_revision_id: None,
        validation_snapshot_id: None,
        restore_reference: Some(workspace.before.revision_reference()),
        validity: CheckpointValidity::Valid,
        known_good: false,
        retention_class: RetentionClass::Initial,
        evidence_ids: Vec::new(),
        description: format!("before-mutation checkpoint of {}", workspace.project.name),
        created_at: created_at.to_string(),
    }
}

impl Checkpoint {
    /// Whether the checkpoint still describes `root`, i.e. no file was added,
    /// removed, or changed since it was taken.
    pub fn matches(
        &self,
        root: &Path,
        toolchain_lock_hash: &str,
        technology_plan_hash: &str,
    ) -> Result<bool, WorkspaceDefect> {
        let now = observe_source(root, toolchain_lock_hash, technology_plan_hash)?;
        Ok(now.source_fingerprint == self.source_fingerprint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SID: &str = "S-1-5-21-1111111111-2222222222-3333333333-1001";
    const PROJECT_ID: &str = "0a1b2c3d";

    fn probe_base(name: &str) -> PathBuf {
        let base =
            std::env::temp_dir().join(format!("nirman-workspace-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("the probe directory is creatable");
        base
    }

    fn project(root_path: String) -> ProjectRecord {
        ProjectRecord {
            id: PROJECT_ID.to_string(),
            name: "probe".to_string(),
            root_path,
            project_type: "android".to_string(),
            framework: "android-jetpack-compose".to_string(),
            target_platforms: vec!["android".to_string()],
            created_at: "2026-12-10T00:00:00Z".to_string(),
            updated_at: "2026-12-10T00:00:00Z".to_string(),
            active_checkpoint_id: None,
            provider_profile_id: None,
            policy_id: None,
        }
    }

    #[test]
    fn a_generated_project_fingerprint_covers_only_the_project_files() {
        let base = probe_base("fingerprint");
        let root = base.join("project");
        std::fs::create_dir_all(root.join("app/src/main")).expect("the layout is creatable");
        std::fs::write(root.join("app/src/main/Main.kt"), "class Main").expect("source");
        std::fs::write(root.join("local.properties"), "sdk.dir=C:\\SDK").expect("config");
        let identity = observe_source(&root, "lock", "plan").expect("the tree is observed");
        assert_eq!(
            identity.content_hashes.keys().cloned().collect::<Vec<_>>(),
            vec!["app/src/main/Main.kt".to_string()]
        );
        std::fs::remove_dir_all(&base).expect("the probe is removable");
    }

    /// A junction is creatable without elevation, so the containment rule is
    /// exercised on a real reparse point rather than an imagined one.
    #[cfg(windows)]
    fn create_junction(link: &Path, target: &Path) -> bool {
        std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_out_of_the_workspace_is_not_fingerprinted() {
        let base = probe_base("junction");
        let root = base.join("root");
        let outside = base.join("outside");
        std::fs::create_dir_all(root.join("app")).expect("the workspace is creatable");
        std::fs::create_dir_all(&outside).expect("the outside directory is creatable");
        std::fs::write(root.join("app/Main.kt"), "class Main").expect("source");
        std::fs::write(outside.join("secret.txt"), "secret").expect("outside file");
        let junction = root.join("linked");
        assert!(
            create_junction(&junction, &outside),
            "this host creates junctions without elevation"
        );

        let identity = observe_source(&root, "lock", "plan").expect("the tree is observed");
        assert_eq!(
            identity.content_hashes.keys().cloned().collect::<Vec<_>>(),
            vec!["app/Main.kt".to_string()],
            "a directory outside the workspace is never read into the fingerprint"
        );
        // Removing the junction removes the link, never its target.
        std::fs::remove_dir(&junction).expect("the junction is removable");
        assert!(outside.join("secret.txt").is_file());
        std::fs::remove_dir_all(&base).expect("the probe is removable");
    }

    #[cfg(windows)]
    #[test]
    fn a_root_junction_that_resolves_outside_the_managed_root_is_refused() {
        let base = probe_base("root-junction");
        let managed = base
            .join("Nirman")
            .join(roots::sid8(SID))
            .join("p")
            .join(PROJECT_ID);
        std::fs::create_dir_all(managed.parent().expect("the root has a parent"))
            .expect("the managed prefix is creatable");
        let outside = base.join("outside");
        std::fs::create_dir_all(&outside).expect("the outside directory is creatable");
        assert!(
            create_junction(&managed, &outside),
            "this host creates junctions without elevation"
        );

        let outcome = plan_workspace(
            SID,
            project(managed.to_string_lossy().into_owned()),
            "lock-hash",
            "plan-hash",
        );
        assert!(
            matches!(outcome, Err(WorkspaceDefect::OutsideTheManagedRoot { .. })),
            "a root that resolves out of the managed shape is refused: {outcome:?}"
        );
        std::fs::remove_dir(&managed).expect("the junction is removable");
        std::fs::remove_dir_all(&base).expect("the probe is removable");
    }
}
