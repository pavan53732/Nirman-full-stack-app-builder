//! Unpacking a verified toolchain archive into the per-user toolchain root
//! (technical architecture §49.4).
//!
//! Only an archive whose digest the downloader already verified reaches this
//! module. Its entries are still not trusted: an archive is a container of
//! paths, and a path can aim anywhere. Every entry is therefore resolved against
//! the install root and refused if it leaves it, names a drive, or claims to be
//! a link. Extraction happens in a staging directory beside the destination and
//! replaces it only once the whole archive has been unpacked, so a refused entry
//! never leaves a half-installed component behind.

use std::path::{Component, Path, PathBuf};

/// The largest uncompressed total one archive may claim. A component bigger than
/// this is not a toolchain archive, and expanding it would exhaust the disk.
pub const MAX_UNCOMPRESSED_BYTES: u64 = 8 * 1024 * 1024 * 1024;

/// What an unpack installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnpackOutcome {
    /// The manifest component the archive belongs to.
    pub component: String,
    /// Where the component now lives, relative to the toolchain root.
    pub installed_path: String,
    /// The absolute directory the archive was unpacked into.
    pub destination: PathBuf,
    /// How many files were written.
    pub files: usize,
    /// How many uncompressed bytes were written.
    pub bytes: u64,
}

/// Why an archive was not unpacked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnpackDefect {
    /// The manifest's install path is not a relative path inside the root.
    InvalidInstallPath {
        /// The install path as the manifest wrote it.
        install_path: String,
    },
    /// An entry would be written outside the install root.
    EntryOutsideRoot {
        /// The entry name as the archive wrote it.
        entry: String,
    },
    /// An entry is a link or another kind this unpacker does not create.
    UnsupportedEntry {
        /// The entry name as the archive wrote it.
        entry: String,
        /// The kind that was refused.
        reason: &'static str,
    },
    /// The archive claims more bytes than one archive may expand to.
    TooLarge {
        /// The limit that was refused.
        limit: u64,
    },
    /// The archive is not a readable ZIP.
    Archive {
        /// The library's description of the damage.
        detail: String,
    },
    /// The filesystem refused a write.
    Io {
        /// The path, and what the filesystem said.
        detail: String,
    },
}

impl UnpackDefect {
    /// A stable code for logs and typed errors.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidInstallPath { .. } => "UNPACK_INSTALL_PATH_INVALID",
            Self::EntryOutsideRoot { .. } => "UNPACK_ENTRY_OUTSIDE_ROOT",
            Self::UnsupportedEntry { .. } => "UNPACK_ENTRY_UNSUPPORTED",
            Self::TooLarge { .. } => "UNPACK_ARCHIVE_TOO_LARGE",
            Self::Archive { .. } => "UNPACK_ARCHIVE_MALFORMED",
            Self::Io { .. } => "UNPACK_IO_FAILED",
        }
    }

    /// The condition, in the words a record keeps.
    pub fn detail(&self) -> String {
        match self {
            Self::InvalidInstallPath { install_path } => format!(
                "the install path {install_path:?} is not a relative path inside the toolchain root"
            ),
            Self::EntryOutsideRoot { entry } => {
                format!("the archive entry {entry:?} resolves outside the install root")
            }
            Self::UnsupportedEntry { entry, reason } => {
                format!("the archive entry {entry:?} is refused: {reason}")
            }
            Self::TooLarge { limit } => {
                format!("the archive expands to more than the {limit} byte limit")
            }
            Self::Archive { detail } => format!("the archive is not a readable ZIP: {detail}"),
            Self::Io { detail } => detail.clone(),
        }
    }
}

/// Whether `path` is a relative path of ordinary segments: no root, no drive, no
/// parent, no empty segment.
fn is_contained(path: &Path) -> bool {
    if path.as_os_str().is_empty() {
        return false;
    }
    path.components()
        .all(|component| matches!(component, Component::Normal(segment) if !segment.is_empty()))
}

/// The entry name as a portable relative path, with the separators the ZIP
/// format itself specifies.
fn entry_path(name: &str) -> Option<PathBuf> {
    let portable = name.replace('\\', "/");
    // An absolute name is refused rather than rebased: silently relocating an
    // entry would change what the archive means.
    if portable.starts_with('/') || portable.is_empty() {
        return None;
    }
    let path = PathBuf::from(&portable);
    is_contained(&path).then_some(path)
}

/// Unpack one verified archive into `<toolchain_root>/<install_path>`.
///
/// The archive is replaced all at once: it is expanded into a staging directory
/// beside the destination, and only a complete expansion replaces the previous
/// one. A refused entry removes the staging directory and leaves whatever was
/// installed before untouched.
pub fn unpack_archive(
    component: &str,
    archive: &[u8],
    toolchain_root: &Path,
    install_path: &str,
) -> Result<UnpackOutcome, UnpackDefect> {
    unpack_with_limit(
        component,
        archive,
        toolchain_root,
        install_path,
        MAX_UNCOMPRESSED_BYTES,
    )
}

/// The same unpack against an explicit expansion limit, so the limit can be
/// proven to refuse an archive without building one that large.
fn unpack_with_limit(
    component: &str,
    archive: &[u8],
    toolchain_root: &Path,
    install_path: &str,
    limit: u64,
) -> Result<UnpackOutcome, UnpackDefect> {
    let relative = PathBuf::from(install_path);
    if !is_contained(&relative) {
        return Err(UnpackDefect::InvalidInstallPath {
            install_path: install_path.to_string(),
        });
    }
    let destination = toolchain_root.join(&relative);
    let parent = destination
        .parent()
        .ok_or_else(|| UnpackDefect::InvalidInstallPath {
            install_path: install_path.to_string(),
        })?;
    let name = destination
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "component".to_string());
    let staging = parent.join(format!(".{name}.staging"));

    let mut reader = std::io::Cursor::new(archive);
    let mut zip = zip::ZipArchive::new(&mut reader).map_err(|error| UnpackDefect::Archive {
        detail: error.to_string(),
    })?;

    // Refuse a bomb before writing anything: the declared sizes are checked
    // against the limit in one pass.
    let mut declared = 0u64;
    for index in 0..zip.len() {
        let entry = zip.by_index(index).map_err(|error| UnpackDefect::Archive {
            detail: error.to_string(),
        })?;
        declared = declared.saturating_add(entry.size());
    }
    if declared > limit {
        return Err(UnpackDefect::TooLarge { limit });
    }

    std::fs::create_dir_all(parent).map_err(io_defect)?;
    remove_tree(&staging).map_err(io_defect)?;
    std::fs::create_dir_all(&staging).map_err(io_defect)?;

    let mut files = 0usize;
    let mut bytes = 0u64;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|error| UnpackDefect::Archive {
            detail: error.to_string(),
        })?;
        let raw_name = entry.name().to_string();
        if let Some(mode) = entry.unix_mode()
            && mode & 0o170_000 == 0o120_000
        {
            let _ = remove_tree(&staging);
            return Err(UnpackDefect::UnsupportedEntry {
                entry: raw_name,
                reason: "a symbolic link is not extracted into the toolchain root",
            });
        }
        let Some(path) = entry_path(&raw_name) else {
            let _ = remove_tree(&staging);
            return Err(UnpackDefect::EntryOutsideRoot { entry: raw_name });
        };
        let target = staging.join(&path);
        if !target.starts_with(&staging) {
            let _ = remove_tree(&staging);
            return Err(UnpackDefect::EntryOutsideRoot { entry: raw_name });
        }
        if entry.is_dir() {
            std::fs::create_dir_all(&target).map_err(io_defect)?;
            continue;
        }
        if let Some(directory) = target.parent() {
            std::fs::create_dir_all(directory).map_err(io_defect)?;
        }
        let mut file = std::fs::File::create(&target).map_err(io_defect)?;
        let written = std::io::copy(&mut entry, &mut file).map_err(io_defect)?;
        bytes = bytes.saturating_add(written);
        files += 1;
    }

    if bytes > limit {
        let _ = remove_tree(&staging);
        return Err(UnpackDefect::TooLarge { limit });
    }

    // Replace the previous installation with the staged one. The old copy is
    // moved aside first, so a failed swap can be undone.
    let previous = parent.join(format!(".{name}.previous"));
    remove_tree(&previous).map_err(io_defect)?;
    let had_previous = destination.exists();
    if had_previous {
        std::fs::rename(&destination, &previous).map_err(io_defect)?;
    }
    if let Err(error) = std::fs::rename(&staging, &destination) {
        if had_previous {
            let _ = std::fs::rename(&previous, &destination);
        }
        return Err(io_defect(error));
    }
    remove_tree(&previous).map_err(io_defect)?;

    Ok(UnpackOutcome {
        component: component.to_string(),
        installed_path: install_path.to_string(),
        destination,
        files,
        bytes,
    })
}

fn io_defect(error: std::io::Error) -> UnpackDefect {
    UnpackDefect::Io {
        detail: error.to_string(),
    }
}

/// Remove a directory tree, treating a missing tree as already removed.
fn remove_tree(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buffer = std::io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buffer);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            for (name, body) in entries {
                writer.start_file(*name, options).expect("the entry starts");
                writer.write_all(body).expect("the entry writes");
            }
            writer.finish().expect("the archive finishes");
        }
        buffer.into_inner()
    }

    fn toolchain_root(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("nirman-unpack-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("the toolchain root is creatable");
        root
    }

    #[test]
    fn a_verified_archive_is_unpacked_into_the_install_path() {
        let root = toolchain_root("plain");
        let bytes = archive(&[
            ("platform-tools/adb.exe", b"binary"),
            ("platform-tools/lib/notes.txt", b"text"),
        ]);
        let outcome =
            unpack_archive("platform-tools", &bytes, &root, "platform-tools").expect("it unpacks");
        assert_eq!(outcome.files, 2);
        assert_eq!(outcome.bytes, 10);
        // The archive keeps its own top-level directory inside the install path.
        assert_eq!(
            std::fs::read(outcome.destination.join("platform-tools/adb.exe"))
                .expect("the file exists"),
            b"binary"
        );
        assert_eq!(
            std::fs::read(outcome.destination.join("platform-tools/lib/notes.txt"))
                .expect("the file exists"),
            b"text"
        );
        // The staging directory is gone once the archive is in place.
        assert!(!root.join(".platform-tools.staging").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_entry_that_tries_to_leave_the_root_is_refused_and_writes_nothing() {
        let root = toolchain_root("escape");
        let bytes = archive(&[("../../evil.exe", b"payload")]);
        let defect =
            unpack_archive("jdk", &bytes, &root, "jdk").expect_err("an escaping entry is refused");
        assert!(
            matches!(defect, UnpackDefect::EntryOutsideRoot { .. }),
            "{defect:?}"
        );
        assert!(!root.join("jdk").exists(), "nothing was installed");
        assert!(
            !root.join(".jdk.staging").exists(),
            "the staging copy is gone"
        );
        assert!(
            !root.join("..").join("evil.exe").exists(),
            "nothing was written outside the root"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_absolute_entry_is_refused() {
        let root = toolchain_root("absolute");
        let bytes = archive(&[("/windows/system32/evil.exe", b"payload")]);
        let defect =
            unpack_archive("jdk", &bytes, &root, "jdk").expect_err("an absolute entry is refused");
        assert!(
            matches!(
                defect,
                UnpackDefect::EntryOutsideRoot { .. } | UnpackDefect::UnsupportedEntry { .. }
            ),
            "{defect:?}"
        );
        assert!(!root.join("jdk").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_install_path_that_leaves_the_root_is_refused() {
        let root = toolchain_root("install-path");
        let bytes = archive(&[("a.txt", b"a")]);
        for install_path in ["..", "../outside", "/absolute", "a/../../b", ""] {
            let defect = unpack_archive("jdk", &bytes, &root, install_path)
                .expect_err("an install path outside the root is refused");
            assert!(
                matches!(defect, UnpackDefect::InvalidInstallPath { .. }),
                "{install_path}: {defect:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_reinstall_replaces_the_previous_copy_and_leaves_no_staging_tree() {
        let root = toolchain_root("reinstall");
        let first = archive(&[("bin/tool.exe", b"first"), ("bin/stale.txt", b"old")]);
        unpack_archive("jdk", &first, &root, "jdk").expect("the first install unpacks");
        let second = archive(&[("bin/tool.exe", b"second")]);
        let outcome = unpack_archive("jdk", &second, &root, "jdk").expect("the reinstall unpacks");
        assert_eq!(outcome.files, 1);
        assert_eq!(
            std::fs::read(root.join("jdk/bin/tool.exe")).expect("the file exists"),
            b"second"
        );
        assert!(
            !root.join("jdk/bin/stale.txt").exists(),
            "the replaced tree does not keep the previous files"
        );
        assert!(!root.join(".jdk.previous").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn bytes_that_are_not_a_zip_are_refused() {
        let root = toolchain_root("garbage");
        let defect = unpack_archive("jdk", b"not an archive at all", &root, "jdk")
            .expect_err("garbage is not an archive");
        assert!(matches!(defect, UnpackDefect::Archive { .. }), "{defect:?}");
        assert_eq!(defect.code(), "UNPACK_ARCHIVE_MALFORMED");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_archive_that_expands_past_the_limit_is_refused_before_anything_is_written() {
        let root = toolchain_root("bomb");
        // Four bytes may expand, eight may not: the declared sizes are checked
        // before the first write, so nothing is left on disk.
        let bytes = archive(&[("a.txt", b"0123456789")]);
        let defect = unpack_with_limit("jdk", &bytes, &root, "jdk", 4)
            .expect_err("an archive past the limit is refused");
        assert_eq!(defect, UnpackDefect::TooLarge { limit: 4 });
        assert!(!root.join("jdk").exists());
        assert!(!root.join(".jdk.staging").exists());

        let outcome =
            unpack_with_limit("jdk", &bytes, &root, "jdk", 10).expect("a fitting archive unpacks");
        assert_eq!(outcome.bytes, 10);
        let _ = std::fs::remove_dir_all(&root);
    }
}
