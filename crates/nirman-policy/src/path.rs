//! Deterministic path classification: lexical normalization, physical
//! (link-following) containment, and protected-path detection (build spec
//! §23.7 and §36; technical architecture §9.2).
//!
//! Containment is checked twice. The lexical check resolves `.` and `..`
//! without touching the filesystem. The physical check follows every symbolic
//! link, junction, or other reparse point that already exists on disk, so a
//! link inside the workspace cannot smuggle access to a path outside it. When
//! no operating-system filesystem sandbox is active this crate is the only
//! containment layer, so a path that cannot be inspected is denied rather
//! than trusted.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf, Prefix};

/// Directory names that hold credentials or secret material.
const SECRET_DIR_COMPONENTS: &[&str] = &[
    ".ssh",
    ".aws",
    ".azure",
    ".gnupg",
    ".kube",
    ".password-store",
    ".docker",
    "credentials",
    "credential store",
    "keychain",
    "keychains",
    "vault",
];

/// Exact file names that hold credentials or secret material.
const SECRET_FILE_NAMES: &[&str] = &[
    ".env",
    ".git-credentials",
    ".netrc",
    "_netrc",
    ".npmrc",
    ".pypirc",
    "credentials",
    "credentials.json",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "id_rsa",
];

/// File extensions that denote key or credential material.
const SECRET_EXTENSIONS: &[&str] = &["jks", "kdbx", "key", "keystore", "p12", "pem", "pfx"];

/// User personal-directory names. Access outside the workspace is denied even
/// with an explicit grant.
const PERSONAL_DIR_COMPONENTS: &[&str] = &[
    "desktop",
    "documents",
    "downloads",
    "dropbox",
    "google drive",
    "icloud drive",
    "music",
    "onedrive",
    "pictures",
    "videos",
];

/// Whether a path names credentials, secrets, a keychain, or a credential
/// store. The check is case-insensitive and component-wise, so a protected
/// directory anywhere in the path protects everything beneath it.
#[must_use]
pub fn is_protected_path(path: &Path) -> bool {
    for component in path.components() {
        let Component::Normal(name) = component else {
            continue;
        };
        let name = name.to_string_lossy();
        let mut lower = name.to_ascii_lowercase();
        if cfg!(windows) {
            // Win32 opens the base file for an alternate-data-stream suffix
            // and ignores trailing dots and spaces, so `.env:stream` and
            // `id_rsa.` name the same files as `.env` and `id_rsa`.
            if let Some((base, _stream)) = lower.split_once(':') {
                lower = base.to_owned();
            }
            while lower.ends_with('.') || lower.ends_with(' ') {
                lower.pop();
            }
        }
        if SECRET_DIR_COMPONENTS.iter().any(|secret| lower == *secret) {
            return true;
        }
        if SECRET_FILE_NAMES.iter().any(|secret| lower == *secret) {
            return true;
        }
        if lower.starts_with(".env.") {
            return true;
        }
        if let Some(extension) = Path::new(lower.as_str()).extension() {
            let extension = extension.to_string_lossy();
            if SECRET_EXTENSIONS
                .iter()
                .any(|secret| extension.eq_ignore_ascii_case(secret))
            {
                return true;
            }
        }
    }
    false
}

/// Whether a path names a user personal directory.
#[must_use]
pub(crate) fn is_personal_directory(path: &Path) -> bool {
    path.components().any(|component| {
        let Component::Normal(name) = component else {
            return false;
        };
        let name = name.to_string_lossy();
        PERSONAL_DIR_COMPONENTS
            .iter()
            .any(|personal| names_eq(&name, personal))
    })
}

/// Lexically resolves `.` and `..` without touching the filesystem.
///
/// Returns `None` when a `..` would escape the filesystem root; the caller
/// treats that as a denied path.
pub(crate) fn normalize_lexical(path: &Path) -> Option<PathBuf> {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                normalized.push(component.as_os_str());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    return None;
                }
            }
        }
    }
    Some(normalized)
}

/// A prefix component in one comparable form.
///
/// `fs::canonicalize` returns verbatim (`\\?\`) paths while a command argument
/// is an ordinary `C:\` path. Both name the same root, so the comparison
/// normalizes the verbatim spellings instead of treating them as different
/// trees.
fn comparable_prefix(component: &Component<'_>) -> Option<OsString> {
    let Component::Prefix(prefix) = component else {
        return None;
    };
    Some(match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            OsString::from(format!("{}:", letter as char))
        }
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            let mut name = OsString::from(r"\\");
            name.push(server);
            name.push("\\");
            name.push(share);
            name
        }
        Prefix::Verbatim(name) | Prefix::DeviceNS(name) => name.to_os_string(),
    })
}

/// Whether `path` is inside `root`, compared component-wise. Comparison is
/// ASCII-case-insensitive on Windows, where the filesystem is, and exact
/// elsewhere.
#[must_use]
pub(crate) fn path_within(path: &Path, root: &Path) -> bool {
    let path_components: Vec<Component<'_>> = path.components().collect();
    let root_components: Vec<Component<'_>> = root.components().collect();
    if root_components.len() > path_components.len() {
        return false;
    }
    path_components
        .iter()
        .zip(root_components.iter())
        .all(|(path, root)| {
            let equal = |left: &std::ffi::OsStr, right: &std::ffi::OsStr| {
                if cfg!(windows) {
                    left.eq_ignore_ascii_case(right)
                } else {
                    left == right
                }
            };
            match (comparable_prefix(path), comparable_prefix(root)) {
                (Some(path), Some(root)) => equal(&path, &root),
                _ => equal(path.as_os_str(), root.as_os_str()),
            }
        })
}

fn names_eq(left: &str, right: &str) -> bool {
    if cfg!(windows) {
        left.eq_ignore_ascii_case(right)
    } else {
        left == right
    }
}

/// The maximum number of links followed while resolving one path. A longer
/// chain is a cycle and fails closed.
const MAX_LINK_HOPS: usize = 64;

/// One owned component of the path being resolved. Components are owned so a
/// link target can be spliced back into the remaining work.
#[derive(Debug, Clone)]
enum Step {
    /// A Windows drive or UNC prefix.
    Prefix(OsString),
    /// The filesystem root.
    RootDir,
    /// `.`
    CurDir,
    /// `..`
    ParentDir,
    /// An ordinary name.
    Normal(OsString),
}

/// Splits `path` into owned steps.
fn steps(path: &Path) -> VecDeque<Step> {
    path.components()
        .map(|component| match component {
            Component::Prefix(prefix) => Step::Prefix(prefix.as_os_str().to_os_string()),
            Component::RootDir => Step::RootDir,
            Component::CurDir => Step::CurDir,
            Component::ParentDir => Step::ParentDir,
            Component::Normal(name) => Step::Normal(name.to_os_string()),
        })
        .collect()
}

/// The class of a filesystem entry that path resolution distinguishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntryKind {
    /// The entry does not exist.
    Missing,
    /// The entry exists and is not a link.
    Other,
    /// The entry is a symbolic link, junction, or other reparse point.
    Link,
}

/// The filesystem operations path resolution needs, abstracted so the
/// resolution logic is unit-testable with injected results where a test
/// cannot create a link.
trait ResolveFs {
    /// The class of the entry at `path`.
    fn entry_kind(&self, path: &Path) -> io::Result<EntryKind>;
    /// The target of the link at `path`.
    fn read_link(&self, path: &Path) -> io::Result<PathBuf>;
    /// The final, link-free form of an existing `path`.
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf>;
}

/// The real filesystem.
struct RealFs;

impl ResolveFs for RealFs {
    fn entry_kind(&self, path: &Path) -> io::Result<EntryKind> {
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_symlink() => Ok(EntryKind::Link),
            Ok(_) => Ok(EntryKind::Other),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(EntryKind::Missing),
            Err(error) => Err(error),
        }
    }

    fn read_link(&self, path: &Path) -> io::Result<PathBuf> {
        fs::read_link(path)
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        fs::canonicalize(path)
    }
}

/// The physical form of a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PhysicalPath {
    /// The nearest existing ancestor, canonicalized, followed by the
    /// components that do not exist yet.
    Resolved(PathBuf),
    /// Nothing in the path exists, so no link can be followed and the lexical
    /// path is authoritative.
    NothingExists,
    /// The path could not be inspected; the caller must deny.
    Unresolvable,
}

/// Resolves `path` on the real filesystem. See [`PhysicalPath`].
pub(crate) fn resolve_physical(path: &Path) -> PhysicalPath {
    match resolve_with(&RealFs, path) {
        Ok(Some(resolved)) => PhysicalPath::Resolved(resolved),
        Ok(None) => PhysicalPath::NothingExists,
        Err(_) => PhysicalPath::Unresolvable,
    }
}

/// Follows every link in `path` that exists, resolving `..` against the
/// physical directory it names rather than lexically, and returns the nearest
/// existing ancestor (canonicalized) with the not-yet-existing suffix
/// appended.
///
/// Returns `Ok(None)` when nothing in the path exists. Returns an error when
/// the path cannot be inspected or when a link chain exceeds
/// [`MAX_LINK_HOPS`]; both are denied by the caller.
fn resolve_with(fs: &dyn ResolveFs, path: &Path) -> io::Result<Option<PathBuf>> {
    let mut resolved = PathBuf::new();
    let mut pending: Vec<OsString> = Vec::new();
    let mut remaining = steps(path);
    let mut hops = 0usize;
    let mut exists = false;

    while let Some(step) = remaining.pop_front() {
        match step {
            Step::Prefix(prefix) => {
                resolved.push(prefix);
                exists = false;
            }
            Step::RootDir => {
                resolved.push(std::path::MAIN_SEPARATOR_STR);
                exists = false;
            }
            Step::CurDir => {}
            Step::ParentDir => {
                if pending.pop().is_none() {
                    let mut parent = resolved.clone();
                    // `pop` is a no-op at a root; the guard keeps a prefix-only
                    // path from being left behind.
                    if parent.pop() && parent.has_root() {
                        resolved = parent;
                    }
                }
            }
            Step::Normal(name) => {
                let mut candidate = resolved.clone();
                for pending_component in &pending {
                    candidate.push(pending_component);
                }
                candidate.push(&name);
                match fs.entry_kind(&candidate)? {
                    EntryKind::Missing => pending.push(name),
                    EntryKind::Other => {
                        resolved = fs.canonicalize(&candidate)?;
                        pending.clear();
                        exists = true;
                    }
                    EntryKind::Link => {
                        hops += 1;
                        if hops > MAX_LINK_HOPS {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidInput,
                                "the link chain in the path is too long",
                            ));
                        }
                        let target = fs.read_link(&candidate)?;
                        let mut target_steps = steps(&target);
                        if target.is_absolute() {
                            resolved.clear();
                            pending.clear();
                            exists = false;
                        }
                        target_steps.extend(remaining);
                        remaining = target_steps;
                    }
                }
            }
        }
    }

    if !exists && !resolved.as_os_str().is_empty() {
        match fs.canonicalize(&resolved) {
            Ok(real) => {
                resolved = real;
                exists = true;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    if !exists {
        return Ok(None);
    }
    for pending_component in pending {
        resolved.push(pending_component);
    }
    Ok(Some(resolved))
}

/// The containment verdict of one declared path against one approved root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Containment {
    /// The declared path is inside the root, and so is its physical form.
    Inside,
    /// The declared path is outside the root, or a link inside it escapes.
    Outside,
    /// The path could not be inspected; the caller must deny.
    Unresolvable,
}

/// Whether `path` is inside `root`, both lexically and physically.
pub(crate) fn containment(path: &Path, root: &Path) -> Containment {
    containment_with(&RealFs, path, root)
}

/// The injectable form of [`containment`].
fn containment_with(fs: &dyn ResolveFs, path: &Path, root: &Path) -> Containment {
    let lexical = match (normalize_lexical(path), normalize_lexical(root)) {
        (Some(path), Some(root)) => path_within(&path, &root),
        _ => return Containment::Outside,
    };
    let (Ok(path), Ok(root)) = (resolve_with(fs, path), resolve_with(fs, root)) else {
        return Containment::Unresolvable;
    };
    match (path, root) {
        (Some(path), Some(root)) => {
            // Both sides exist at least in part: the physical path must be
            // inside the physical root, and the declared path must still be
            // inside the declared root.
            if lexical && path_within(&path, &root) {
                Containment::Inside
            } else {
                Containment::Outside
            }
        }
        // Nothing on either side exists, so no link can be followed and the
        // lexical comparison is the only available truth.
        (None, None) => {
            if lexical {
                Containment::Inside
            } else {
                Containment::Outside
            }
        }
        // One side exists where the other does not, so they cannot name the
        // same tree.
        _ => Containment::Outside,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Containment, EntryKind, PhysicalPath, ResolveFs, containment, containment_with,
        is_protected_path, normalize_lexical, path_within, resolve_physical, resolve_with,
    };
    use std::collections::HashMap;
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};

    fn protected(path: &str) -> bool {
        is_protected_path(Path::new(path))
    }

    #[test]
    fn credential_paths_are_protected() {
        assert!(protected(r"C:\Users\pavan\.ssh\id_rsa"));
        assert!(protected(
            r"C:\Users\pavan\AppData\Roaming\Microsoft\Credentials\abc"
        ));
        assert!(protected("/home/user/.aws/credentials"));
        assert!(protected(r"C:\project\.env"));
        assert!(protected(r"C:\project\.env.local"));
        assert!(protected(r"C:\project\server.pem"));
        assert!(protected(r"C:\project\release.jks"));
        assert!(protected(r"C:\project\config\.npmrc"));
        assert!(protected("/home/user/.netrc"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_aliases_of_secret_names_are_protected() {
        // A stream suffix and a trailing dot or space name the same file on
        // Win32, so they cannot be used to slip past the protected check.
        assert!(protected(r"C:\project\.env:stream"));
        assert!(protected(r"C:\keys\id_rsa."));
        assert!(protected(r"C:\keys\id_rsa. "));
        assert!(protected(r"C:\project\credentials.json."));
        assert!(protected(r"C:\project\server.pem:zone"));
    }

    #[test]
    fn ordinary_project_paths_are_not_protected() {
        assert!(!protected(r"C:\Nirman\sid\p\app\src\main\java\Main.kt"));
        assert!(!protected(r"C:\Nirman\sid\p\app\build.gradle.kts"));
        assert!(!protected("/home/user/project/README.md"));
    }

    #[test]
    fn normalization_resolves_dot_segments() {
        assert_eq!(
            normalize_lexical(Path::new(r"C:\work\project\src\..\app\main.kt")),
            Some(PathBuf::from(r"C:\work\project\app\main.kt"))
        );
        assert_eq!(
            normalize_lexical(Path::new("a/b/../c")),
            Some(PathBuf::from("a/c"))
        );
        assert_eq!(
            normalize_lexical(Path::new("./a/./b")),
            Some(PathBuf::from("a/b"))
        );
    }

    #[test]
    fn normalization_refuses_escape_above_root() {
        assert_eq!(normalize_lexical(Path::new(r"C:\..\..\secret")), None);
        assert_eq!(normalize_lexical(Path::new("../secret")), None);
    }

    #[test]
    fn containment_is_component_wise() {
        let root = Path::new(r"C:\Nirman\sid\p");
        assert!(path_within(Path::new(r"C:\Nirman\sid\p\app\Main.kt"), root));
        assert!(path_within(root, root));
        assert!(!path_within(Path::new(r"C:\Nirman\sid\p2\Main.kt"), root));
        assert!(!path_within(Path::new(r"C:\Nirman"), root));
    }

    #[cfg(windows)]
    #[test]
    fn windows_containment_is_case_insensitive() {
        let root = Path::new(r"C:\Nirman\SID\P");
        assert!(path_within(Path::new(r"c:\nirman\sid\p\app\Main.kt"), root));
    }

    #[cfg(windows)]
    #[test]
    fn a_verbatim_root_still_contains_a_plain_path() {
        // `fs::canonicalize` returns a `\\?\`-prefixed path, and a supervisor
        // canonicalizes its workspace root before any policy check. A command
        // argument is an ordinary `C:\` path, so the prefix forms must compare
        // equal or every path inside the workspace is denied.
        let tree = TempTree::new("verbatim");
        let root = fs::canonicalize(&tree.0).expect("canonical root");
        let inside = tree.0.join("app").join("Main.kt");
        assert!(path_within(&inside, &root), "root: {}", root.display());
        assert_eq!(containment(&inside, &root), Containment::Inside);
    }

    // ---- physical resolution against the real filesystem ----

    /// A temporary directory removed when the test ends.
    struct TempTree(PathBuf);

    impl TempTree {
        fn new(label: &str) -> Self {
            let unique = format!(
                "nirman-policy-{label}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |elapsed| elapsed.as_nanos())
            );
            let root = std::env::temp_dir().join(unique);
            fs::create_dir_all(&root).expect("create temp tree");
            Self(root)
        }

        fn join(&self, relative: &str) -> PathBuf {
            self.0.join(relative)
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn existing_paths_are_contained_physically() {
        let tree = TempTree::new("containment");
        let workspace = tree.join("ws");
        let inside = workspace.join("app").join("Main.kt");
        fs::create_dir_all(inside.parent().expect("parent")).expect("create app dir");
        fs::write(&inside, "x").expect("write file");
        assert_eq!(containment(&inside, &workspace), Containment::Inside);
        // A file that does not exist yet is contained by its nearest existing
        // ancestor.
        assert_eq!(
            containment(&workspace.join("app").join("New.kt"), &workspace),
            Containment::Inside
        );

        let outside = tree.join("outside.txt");
        fs::write(&outside, "x").expect("write file");
        assert_eq!(containment(&outside, &workspace), Containment::Outside);
    }

    #[test]
    fn a_dot_dot_inside_the_workspace_is_contained() {
        let tree = TempTree::new("dotdot");
        let workspace = tree.join("ws");
        fs::create_dir_all(workspace.join("app")).expect("create app dir");
        let path = workspace.join("app").join("..").join("Main.kt");
        assert_eq!(containment(&path, &workspace), Containment::Inside);
    }

    // ---- physical resolution with injected filesystem results ----

    /// An in-memory filesystem: the resolution logic is exercised with
    /// exactly the entries, links, and failures a test needs, independent of
    /// whether the machine lets a test create a link.
    #[derive(Default)]
    struct FakeFs {
        entries: HashMap<PathBuf, EntryKind>,
        links: HashMap<PathBuf, PathBuf>,
        unreadable: Vec<PathBuf>,
    }

    impl FakeFs {
        fn dir(mut self, path: &str) -> Self {
            self.entries.insert(PathBuf::from(path), EntryKind::Other);
            self
        }

        fn link(mut self, path: &str, target: &str) -> Self {
            self.entries.insert(PathBuf::from(path), EntryKind::Link);
            self.links
                .insert(PathBuf::from(path), PathBuf::from(target));
            self
        }

        fn unreadable(mut self, path: &str) -> Self {
            self.unreadable.push(PathBuf::from(path));
            self
        }
    }

    impl ResolveFs for FakeFs {
        fn entry_kind(&self, path: &Path) -> io::Result<EntryKind> {
            if self.unreadable.iter().any(|blocked| blocked == path) {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            }
            Ok(self
                .entries
                .get(path)
                .copied()
                .unwrap_or(EntryKind::Missing))
        }

        fn read_link(&self, path: &Path) -> io::Result<PathBuf> {
            self.links
                .get(path)
                .cloned()
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
        }

        fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
            // The fake has no case folding or short names: an existing entry
            // is its own canonical path.
            if self.entries.get(path) == Some(&EntryKind::Other) {
                Ok(path.to_path_buf())
            } else {
                Err(io::Error::from(io::ErrorKind::NotFound))
            }
        }
    }

    #[test]
    fn a_plain_path_resolves_to_its_nearest_existing_ancestor() {
        let fs = FakeFs::default()
            .dir(r"C:\")
            .dir(r"C:\ws")
            .dir(r"C:\ws\app");
        assert_eq!(
            resolve_with(&fs, Path::new(r"C:\ws\app\New.kt")).expect("resolve"),
            Some(PathBuf::from(r"C:\ws\app\New.kt"))
        );
    }

    #[test]
    fn an_escaping_link_is_followed_physically() {
        let fs = FakeFs::default()
            .dir(r"C:\")
            .dir(r"C:\ws")
            .dir(r"C:\Windows")
            .dir(r"C:\Windows\System32")
            .link(r"C:\ws\link", r"C:\Windows");
        let path = Path::new(r"C:\ws\link\System32\evil.dll");
        assert_eq!(
            resolve_with(&fs, path).expect("resolve"),
            Some(PathBuf::from(r"C:\Windows\System32\evil.dll"))
        );
        assert_eq!(
            containment_with(&fs, path, Path::new(r"C:\ws")),
            Containment::Outside
        );
    }

    #[test]
    fn a_dot_dot_after_a_link_is_resolved_physically() {
        // `C:\ws\link\..\Windows` is `C:\ws\Windows` lexically but
        // `C:\Windows` physically.
        let fs = FakeFs::default()
            .dir(r"C:\")
            .dir(r"C:\ws")
            .dir(r"C:\Windows")
            .link(r"C:\ws\link", r"C:\Windows");
        let path = Path::new(r"C:\ws\link\..\Windows");
        assert_eq!(
            resolve_with(&fs, path).expect("resolve"),
            Some(PathBuf::from(r"C:\Windows"))
        );
        assert_eq!(
            containment_with(&fs, path, Path::new(r"C:\ws")),
            Containment::Outside
        );
    }

    #[test]
    fn a_relative_link_target_resolves_from_the_link_parent() {
        let fs = FakeFs::default()
            .dir(r"C:\")
            .dir(r"C:\ws")
            .dir(r"C:\ws\tools")
            .dir(r"C:\outside")
            .link(r"C:\ws\tools\link", r"..\..\outside");
        assert_eq!(
            resolve_with(&fs, Path::new(r"C:\ws\tools\link\file.txt")).expect("resolve"),
            Some(PathBuf::from(r"C:\outside\file.txt"))
        );
    }

    #[test]
    fn a_dangling_link_is_still_followed() {
        let fs = FakeFs::default()
            .dir(r"C:\")
            .dir(r"C:\ws")
            .link(r"C:\ws\dangling", r"C:\gone");
        let path = Path::new(r"C:\ws\dangling\file.txt");
        assert_eq!(
            resolve_with(&fs, path).expect("resolve"),
            Some(PathBuf::from(r"C:\gone\file.txt"))
        );
        assert_eq!(
            containment_with(&fs, path, Path::new(r"C:\ws")),
            Containment::Outside
        );
    }

    #[test]
    fn a_link_cycle_fails_closed() {
        let fs = FakeFs::default()
            .dir(r"C:\")
            .dir(r"C:\ws")
            .link(r"C:\ws\a", r"C:\ws\b")
            .link(r"C:\ws\b", r"C:\ws\a");
        let path = Path::new(r"C:\ws\a\file.txt");
        assert!(resolve_with(&fs, path).is_err());
        assert_eq!(
            containment_with(&fs, path, Path::new(r"C:\ws")),
            Containment::Unresolvable
        );
    }

    #[test]
    fn an_unreadable_ancestor_is_unresolvable() {
        let fs = FakeFs::default().dir(r"C:\").unreadable(r"C:\ws");
        let path = Path::new(r"C:\ws\file.txt");
        assert!(resolve_with(&fs, path).is_err());
        assert_eq!(
            containment_with(&fs, path, Path::new(r"C:\")),
            Containment::Unresolvable
        );
    }

    #[test]
    fn a_missing_drive_falls_back_to_the_lexical_path() {
        // Nothing on D: exists, so there is no link to follow and the lexical
        // comparison decides.
        let fs = FakeFs::default();
        assert_eq!(
            containment_with(
                &fs,
                Path::new(r"D:\approved\input.txt"),
                Path::new(r"D:\approved")
            ),
            Containment::Inside
        );
        assert_eq!(
            containment_with(
                &fs,
                Path::new(r"D:\elsewhere\input.txt"),
                Path::new(r"D:\approved")
            ),
            Containment::Outside
        );
    }

    #[test]
    fn resolve_physical_classifies_a_real_path() {
        let tree = TempTree::new("physical");
        let existing = tree.join("dir");
        fs::create_dir_all(&existing).expect("create dir");
        let canonical = fs::canonicalize(&existing).expect("canonicalize dir");
        assert_eq!(
            resolve_physical(&existing.join("later.txt")),
            PhysicalPath::Resolved(canonical.join("later.txt"))
        );
    }
}
