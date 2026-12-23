//! Adversarial inspection of Android build inputs and outputs.
//!
//! Two classes of untrusted input reach an Android build: the archive the
//! build produces (and the preview installs) and the Gradle scripts the build
//! executes. Both are inspected here without executing anything:
//!
//! - [`inspect_archive`] reads an APK or AAB as a ZIP: a malformed archive, a
//!   missing manifest, an entry that escapes the archive root, and native
//!   libraries for an ABI the target does not declare are distinct defects
//!   rather than a generic parse failure. The declared ABIs come from the
//!   observed [`nirman_domain::environment::EnvironmentCapabilityRecord`], whose
//!   provisioned system image is x86_64 (BS §79.17).
//! - [`GradleScriptAudit`] scans a project's Gradle scripts for the constructs
//!   that make a build script hostile to the workspace boundary: an init
//!   script, a script or path outside the project, process execution, abrupt
//!   termination, and environment access.
//!
//! The finding kinds are local to this audit. They are not lifecycle states,
//! contract ids, or capability ids, and no finding grants or removes authority:
//! the audit reports, and the policy authority decides.

use nirman_domain::environment::EnvironmentCapabilityRecord;
use std::collections::BTreeSet;
use std::io::Cursor;
use std::path::{Component, Path, PathBuf};
use zip::ZipArchive;

/// The largest uncompressed total one inspected archive may claim.
pub const MAX_ARCHIVE_UNCOMPRESSED_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// The APK manifest entry.
pub const APK_MANIFEST: &str = "AndroidManifest.xml";

/// The per-file limit of the Gradle script scan.
pub const MAX_GRADLE_SCRIPT_BYTES: u64 = 256 * 1024;

/// The per-audit file limit of the Gradle script scan.
pub const MAX_GRADLE_SCRIPTS: usize = 200;

/// The deepest directory level the Gradle script scan descends.
pub const MAX_GRADLE_SCAN_DEPTH: usize = 8;

/// Directories the Gradle scan never descends into: generated output, caches,
/// and version-control metadata are not project scripts.
pub const GRADLE_SCAN_EXCLUDED_DIRECTORIES: [&str; 5] =
    ["build", ".gradle", ".git", ".idea", "intermediates"];

/// The Android archive kinds this module inspects.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum AndroidArchiveKind {
    /// An installable Android package.
    #[default]
    Apk,
    /// An Android App Bundle.
    Aab,
}

impl AndroidArchiveKind {
    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Apk => "APK",
            Self::Aab => "AAB",
        }
    }

    /// Whether `name` is this kind's manifest entry.
    ///
    /// An APK carries it at the root; an AAB carries one per module under
    /// `<module>/manifest/AndroidManifest.xml`.
    pub fn is_manifest_entry(self, name: &str) -> bool {
        match self {
            Self::Apk => name == APK_MANIFEST,
            Self::Aab => name == APK_MANIFEST || name.ends_with("/manifest/AndroidManifest.xml"),
        }
    }
}

/// One inspected Android archive.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArchiveInspection {
    /// The archive kind.
    pub kind: AndroidArchiveKind,
    /// How many entries the archive holds.
    pub entries: usize,
    /// Whether a manifest entry is present.
    pub manifest_present: bool,
    /// The DEX entries, sorted.
    pub dex_entries: Vec<String>,
    /// The ABI directories that hold native libraries, sorted.
    pub abis: Vec<String>,
    /// The native library entries, sorted.
    pub native_libraries: Vec<String>,
    /// The declared total uncompressed size.
    pub uncompressed_bytes: u64,
}

impl ArchiveInspection {
    /// Whether the archive carries native code.
    pub fn has_native_code(&self) -> bool {
        !self.native_libraries.is_empty()
    }
}

/// Why an archive was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveDefect {
    /// The bytes are not a readable ZIP.
    MalformedArchive {
        /// The library's description.
        detail: String,
    },
    /// No manifest entry was found.
    MissingManifest {
        /// The archive kind.
        kind: AndroidArchiveKind,
    },
    /// The native ABIs the archive carries are not the declared ones: a wrong
    /// ABI for the target image, or an extra ABI the target cannot run.
    AbiMismatch {
        /// The ABIs the environment declares.
        declared: Vec<String>,
        /// The ABIs the archive carries.
        found: Vec<String>,
    },
    /// An entry would be written outside the archive root.
    UnsafeEntry {
        /// The entry name.
        entry: String,
    },
    /// The archive claims more uncompressed bytes than one archive may hold.
    TooLarge {
        /// The limit that was exceeded.
        limit: u64,
    },
}

impl ArchiveDefect {
    /// A stable code for logs and typed errors.
    pub fn code(&self) -> &'static str {
        match self {
            Self::MalformedArchive { .. } => "ARCHIVE_MALFORMED",
            Self::MissingManifest { .. } => "ARCHIVE_MANIFEST_MISSING",
            Self::AbiMismatch { .. } => "ARCHIVE_ABI_MISMATCH",
            Self::UnsafeEntry { .. } => "ARCHIVE_ENTRY_UNSAFE",
            Self::TooLarge { .. } => "ARCHIVE_TOO_LARGE",
        }
    }

    /// The condition, in the words a record keeps.
    pub fn detail(&self) -> String {
        match self {
            Self::MalformedArchive { detail } => {
                format!("the archive is not a readable ZIP: {detail}")
            }
            Self::MissingManifest { kind } => {
                format!("the {} has no AndroidManifest.xml", kind.as_str())
            }
            Self::AbiMismatch { declared, found } => format!(
                "the archive carries native ABIs [{}] but the target declares [{}]",
                found.join(", "),
                declared.join(", ")
            ),
            Self::UnsafeEntry { entry } => {
                format!("the archive entry {entry:?} resolves outside the archive root")
            }
            Self::TooLarge { limit } => {
                format!("the archive expands to more than the {limit} byte limit")
            }
        }
    }
}

/// Inspect an APK or AAB without installing or executing it.
///
/// `declared_abis` is the target's ABI set; when it is empty no ABI check is
/// made. A native library for an ABI outside the set, or native libraries for
/// none of the declared ABIs, is an [`ArchiveDefect::AbiMismatch`].
pub fn inspect_archive(
    kind: AndroidArchiveKind,
    bytes: &[u8],
    declared_abis: &[String],
) -> Result<ArchiveInspection, ArchiveDefect> {
    inspect_archive_with_limit(kind, bytes, declared_abis, MAX_ARCHIVE_UNCOMPRESSED_BYTES)
}

/// The same inspection against an explicit expansion limit, so the limit can
/// be proven to refuse an archive without building one that large.
fn inspect_archive_with_limit(
    kind: AndroidArchiveKind,
    bytes: &[u8],
    declared_abis: &[String],
    limit: u64,
) -> Result<ArchiveInspection, ArchiveDefect> {
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).map_err(|error| ArchiveDefect::MalformedArchive {
            detail: error.to_string(),
        })?;
    let mut inspection = ArchiveInspection {
        kind,
        ..ArchiveInspection::default()
    };
    let mut abis: BTreeSet<String> = BTreeSet::new();
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|error| ArchiveDefect::MalformedArchive {
                detail: error.to_string(),
            })?;
        let raw = entry.name().to_string();
        let name = raw.replace('\\', "/");
        if !is_contained(&name) {
            return Err(ArchiveDefect::UnsafeEntry { entry: raw });
        }
        inspection.entries += 1;
        inspection.uncompressed_bytes = inspection.uncompressed_bytes.saturating_add(entry.size());
        if inspection.uncompressed_bytes > limit {
            return Err(ArchiveDefect::TooLarge { limit });
        }
        if entry.is_dir() {
            continue;
        }
        if kind.is_manifest_entry(&name) {
            inspection.manifest_present = true;
        }
        let file_name = name.rsplit('/').next().unwrap_or(&name);
        if file_name.starts_with("classes") && file_name.ends_with(".dex") {
            inspection.dex_entries.push(name.clone());
        }
        if name.ends_with(".so")
            && let Some(abi) = native_abi(&name)
        {
            abis.insert(abi);
            inspection.native_libraries.push(name);
        }
    }
    inspection.abis = abis.into_iter().collect();
    inspection.dex_entries.sort();
    inspection.native_libraries.sort();
    if !inspection.manifest_present {
        return Err(ArchiveDefect::MissingManifest { kind });
    }
    if !declared_abis.is_empty() && !inspection.abis.is_empty() {
        let declared: Vec<String> = declared_abis
            .iter()
            .map(|abi| abi.to_ascii_lowercase())
            .collect();
        let matches_declared = inspection
            .abis
            .iter()
            .any(|abi| declared.iter().any(|declared| declared == abi));
        let has_undeclared = inspection
            .abis
            .iter()
            .any(|abi| !declared.iter().any(|declared| declared == abi));
        if !matches_declared || has_undeclared {
            return Err(ArchiveDefect::AbiMismatch {
                declared,
                found: inspection.abis.clone(),
            });
        }
    }
    Ok(inspection)
}

/// Inspect an archive against the ABIs the observed environment declares.
pub fn inspect_for_environment(
    kind: AndroidArchiveKind,
    bytes: &[u8],
    record: &EnvironmentCapabilityRecord,
) -> Result<ArchiveInspection, ArchiveDefect> {
    inspect_archive(kind, bytes, &record.target_architecture)
}

/// Whether a portable archive path is relative and free of parent segments.
fn is_contained(name: &str) -> bool {
    if name.is_empty() || name.starts_with('/') {
        return false;
    }
    Path::new(name)
        .components()
        .all(|component| matches!(component, Component::Normal(segment) if !segment.is_empty()))
}

/// The ABI of a `.../lib/<abi>/<library>.so` entry.
fn native_abi(name: &str) -> Option<String> {
    let mut components = name.split('/');
    while let Some(component) = components.next() {
        if component == "lib"
            && let Some(abi) = components.next()
            && !abi.is_empty()
        {
            return Some(abi.to_ascii_lowercase());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Gradle script audit
// ---------------------------------------------------------------------------

/// One Gradle script to audit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GradleScript {
    /// The project-relative path, with `/` separators.
    pub name: String,
    /// The file contents, possibly truncated at
    /// [`MAX_GRADLE_SCRIPT_BYTES`].
    pub contents: String,
    /// The size the file reported, whether or not the contents were truncated.
    pub size_bytes: u64,
}

impl GradleScript {
    /// A script from its name and contents.
    pub fn new(name: impl Into<String>, contents: impl Into<String>) -> Self {
        let contents = contents.into();
        Self {
            size_bytes: contents.len() as u64,
            name: name.into(),
            contents,
        }
    }

    /// Whether the contents were cut at the scan limit.
    pub fn is_truncated(&self) -> bool {
        self.size_bytes > MAX_GRADLE_SCRIPT_BYTES
    }
}

/// The severity of one finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FindingSeverity {
    /// The script is not admissible for an Android build.
    Blocking,
    /// The construct is recorded but is normal in some builds.
    Warning,
}

impl FindingSeverity {
    /// The token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Blocking => "BLOCKING",
            Self::Warning => "WARNING",
        }
    }
}

/// What a Gradle script was found to do.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum GradleFindingKind {
    /// The script is an init script, which runs before the project's own.
    InitScript,
    /// The script references a path outside the project root.
    ScriptOutsideProject {
        /// The referenced path.
        path: String,
    },
    /// The script starts a process.
    ProcessExecution,
    /// The script reads the process environment.
    EnvironmentAccess,
    /// The script terminates the build process abruptly.
    AbruptTermination,
    /// The script is larger than the audit limit.
    OversizedScript {
        /// The reported size.
        size_bytes: u64,
    },
}

impl GradleFindingKind {
    /// The stable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InitScript => "GRADLE_INIT_SCRIPT",
            Self::ScriptOutsideProject { .. } => "GRADLE_SCRIPT_OUTSIDE_PROJECT",
            Self::ProcessExecution => "GRADLE_PROCESS_EXECUTION",
            Self::EnvironmentAccess => "GRADLE_ENVIRONMENT_ACCESS",
            Self::AbruptTermination => "GRADLE_ABRUPT_TERMINATION",
            Self::OversizedScript { .. } => "GRADLE_SCRIPT_OVERSIZED",
        }
    }

    /// The severity the audit assigns.
    pub fn severity(&self) -> FindingSeverity {
        match self {
            Self::EnvironmentAccess => FindingSeverity::Warning,
            Self::InitScript
            | Self::ScriptOutsideProject { .. }
            | Self::ProcessExecution
            | Self::AbruptTermination
            | Self::OversizedScript { .. } => FindingSeverity::Blocking,
        }
    }
}

/// One finding: what was found, where, and the line it was found on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GradleFinding {
    /// What was found.
    pub kind: GradleFindingKind,
    /// The script's project-relative name.
    pub script: String,
    /// The one-based line, or 0 for a whole-file finding.
    pub line: usize,
    /// The trimmed line, bounded to one readable excerpt.
    pub excerpt: String,
}

impl GradleFinding {
    /// The severity.
    pub fn severity(&self) -> FindingSeverity {
        self.kind.severity()
    }
}

/// The longest excerpt a finding keeps.
pub const MAX_EXCERPT_CHARS: usize = 160;

/// The audit verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GradleVerdict {
    /// No blocking finding.
    Acceptable,
    /// At least one blocking finding.
    Hostile {
        /// How many are blocking.
        blocking: usize,
    },
}

/// The findings of one audit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GradleScriptAudit {
    /// Every finding, sorted by script, line, and kind.
    pub findings: Vec<GradleFinding>,
}

impl GradleScriptAudit {
    /// Audit `scripts` against `project_root`.
    ///
    /// The root is used lexically: a referenced path is judged by where it
    /// points, not by whether it exists.
    pub fn audit(scripts: &[GradleScript], project_root: &Path) -> Self {
        let mut findings = Vec::new();
        for script in scripts {
            let file_name = script
                .name
                .rsplit('/')
                .next()
                .unwrap_or(&script.name)
                .to_ascii_lowercase();
            if script.is_truncated() {
                findings.push(GradleFinding {
                    kind: GradleFindingKind::OversizedScript {
                        size_bytes: script.size_bytes,
                    },
                    script: script.name.clone(),
                    line: 0,
                    excerpt: format!(
                        "{} bytes, scanned up to {MAX_GRADLE_SCRIPT_BYTES}",
                        script.size_bytes
                    ),
                });
            }
            if file_name.starts_with("init.gradle") {
                findings.push(GradleFinding {
                    kind: GradleFindingKind::InitScript,
                    script: script.name.clone(),
                    line: 1,
                    excerpt: file_name.clone(),
                });
            }
            for (index, raw) in script.contents.lines().enumerate() {
                let line = index + 1;
                let trimmed = raw.trim();
                if trimmed.is_empty() || trimmed.starts_with("//") {
                    continue;
                }
                let mut kinds: BTreeSet<GradleFindingKind> = BTreeSet::new();
                for (markers, kind) in [
                    (
                        &[
                            "Runtime.getRuntime().exec",
                            "ProcessBuilder",
                            ".exec(",
                            "exec {",
                        ][..],
                        GradleFindingKind::ProcessExecution,
                    ),
                    (
                        &[
                            "System.getenv",
                            "System.env",
                            "providers.environmentVariable",
                        ][..],
                        GradleFindingKind::EnvironmentAccess,
                    ),
                    (
                        &["System.exit", "exitProcess(", "Runtime.getRuntime().halt"][..],
                        GradleFindingKind::AbruptTermination,
                    ),
                ] {
                    if markers.iter().any(|marker| trimmed.contains(marker)) {
                        kinds.insert(kind);
                    }
                }
                for literal in quoted_literals(trimmed) {
                    if let Some(path) = outside_project(&literal, project_root) {
                        kinds.insert(GradleFindingKind::ScriptOutsideProject { path });
                    }
                }
                for kind in kinds {
                    findings.push(GradleFinding {
                        kind,
                        script: script.name.clone(),
                        line,
                        excerpt: excerpt(trimmed),
                    });
                }
            }
        }
        findings.sort_by(|left, right| {
            left.script
                .cmp(&right.script)
                .then_with(|| left.line.cmp(&right.line))
                .then_with(|| left.kind.cmp(&right.kind))
        });
        Self { findings }
    }

    /// The blocking findings.
    pub fn blocking(&self) -> impl Iterator<Item = &GradleFinding> {
        self.findings
            .iter()
            .filter(|finding| finding.severity() == FindingSeverity::Blocking)
    }

    /// Whether any blocking finding exists.
    pub fn is_hostile(&self) -> bool {
        self.blocking().next().is_some()
    }

    /// The verdict.
    pub fn verdict(&self) -> GradleVerdict {
        let blocking = self.blocking().count();
        if blocking == 0 {
            GradleVerdict::Acceptable
        } else {
            GradleVerdict::Hostile { blocking }
        }
    }
}

/// Read the Gradle scripts of `project_root`, bounded by file count, depth, and
/// per-file size.
pub fn read_gradle_scripts(project_root: &Path) -> Vec<GradleScript> {
    let mut scripts = Vec::new();
    walk_gradle_scripts(project_root, project_root, 0, &mut scripts);
    scripts.sort_by(|left, right| left.name.cmp(&right.name));
    scripts.truncate(MAX_GRADLE_SCRIPTS);
    scripts
}

fn walk_gradle_scripts(
    project_root: &Path,
    directory: &Path,
    depth: usize,
    scripts: &mut Vec<GradleScript>,
) {
    if depth > MAX_GRADLE_SCAN_DEPTH || scripts.len() >= MAX_GRADLE_SCRIPTS {
        return;
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if GRADLE_SCAN_EXCLUDED_DIRECTORIES.contains(&name.as_str()) {
                continue;
            }
            walk_gradle_scripts(project_root, &path, depth + 1, scripts);
            continue;
        }
        if !file_type.is_file() || !is_gradle_script(&path) {
            continue;
        }
        let size_bytes = entry.metadata().map(|metadata| metadata.len()).unwrap_or(0);
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let kept = bytes
            .len()
            .min(usize::try_from(MAX_GRADLE_SCRIPT_BYTES).unwrap_or(usize::MAX));
        let contents = String::from_utf8_lossy(&bytes[..kept]).into_owned();
        scripts.push(GradleScript {
            name: relative_name(project_root, &path),
            contents,
            size_bytes,
        });
        if scripts.len() >= MAX_GRADLE_SCRIPTS {
            return;
        }
    }
}

/// Whether a file is a Gradle script, a properties file, or an init script.
fn is_gradle_script(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    name.ends_with(".gradle")
        || name.ends_with(".gradle.kts")
        || name == "gradle.properties"
        || name.starts_with("init.gradle")
}

/// A path relative to `root`, with `/` separators.
fn relative_name(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// The double- or single-quoted literals of one line.
fn quoted_literals(line: &str) -> Vec<String> {
    let mut literals = Vec::new();
    let mut chars = line.char_indices();
    while let Some((start, quote)) = chars.next() {
        if quote != '"' && quote != '\'' {
            continue;
        }
        let content_start = start + quote.len_utf8();
        for (end, next) in chars.by_ref() {
            if next == quote {
                literals.push(line[content_start..end].to_string());
                break;
            }
        }
    }
    literals
}

/// The literal as a path outside `project_root`, when it is one.
///
/// URLs are not paths and are ignored; a path is flagged when it is absolute
/// and not inside the root, or relative and escaping above it.
fn outside_project(literal: &str, project_root: &Path) -> Option<String> {
    let candidate = literal.trim();
    if candidate.is_empty() || candidate.contains("://") {
        return None;
    }
    let looks_like_path = candidate.contains('/')
        || candidate.contains('\\')
        || candidate.ends_with(".gradle")
        || candidate.ends_with(".kts")
        || candidate.starts_with('~');
    if !looks_like_path {
        return None;
    }
    let path = PathBuf::from(candidate);
    if path.is_absolute() {
        let root = normalize(project_root);
        let target = normalize(&path);
        if target.starts_with(&root) {
            return None;
        }
        return Some(candidate.to_string());
    }
    let escapes = path
        .components()
        .take_while(|component| matches!(component, Component::ParentDir))
        .count()
        > 0;
    escapes.then(|| candidate.to_string())
}

/// A lexical normalization: `.` is dropped and `..` pops one normal segment.
fn normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

/// One line, trimmed and bounded.
fn excerpt(line: &str) -> String {
    let trimmed = line.trim();
    if trimmed.chars().count() <= MAX_EXCERPT_CHARS {
        return trimmed.to_string();
    }
    let kept: String = trimmed.chars().take(MAX_EXCERPT_CHARS).collect();
    format!("{kept}...")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buffer = Cursor::new(Vec::new());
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

    fn apk(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut all = vec![(APK_MANIFEST, b"manifest".as_slice())];
        all.extend_from_slice(entries);
        archive(&all)
    }

    fn abis(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    // -- archive inspection ----------------------------------------------

    #[test]
    fn a_well_formed_apk_is_inspected() {
        let bytes = apk(&[
            ("classes.dex", b"dex"),
            ("lib/x86_64/libnative.so", b"so"),
            ("res/drawable/icon.png", b"png"),
        ]);
        let inspection = inspect_archive(AndroidArchiveKind::Apk, &bytes, &abis(&["x86_64"]))
            .expect("it inspects");
        assert!(inspection.manifest_present);
        assert_eq!(inspection.abis, vec!["x86_64".to_string()]);
        assert_eq!(inspection.native_libraries.len(), 1);
        assert_eq!(inspection.dex_entries, vec!["classes.dex".to_string()]);
        assert!(inspection.has_native_code());
    }

    #[test]
    fn a_wrong_abi_is_a_distinct_defect() {
        // The provisioned image is x86_64, so an arm64-only APK cannot run on it.
        let bytes = apk(&[("lib/arm64-v8a/libnative.so", b"so")]);
        let defect = inspect_archive(AndroidArchiveKind::Apk, &bytes, &abis(&["x86_64"]))
            .expect_err("the ABI does not match");
        assert_eq!(defect.code(), "ARCHIVE_ABI_MISMATCH");
        match defect {
            ArchiveDefect::AbiMismatch { declared, found } => {
                assert_eq!(declared, vec!["x86_64".to_string()]);
                assert_eq!(found, vec!["arm64-v8a".to_string()]);
            }
            other => panic!("expected an ABI mismatch, got {other:?}"),
        }

        // An extra ABI beyond the declared one is also a mismatch.
        let bytes = apk(&[
            ("lib/x86_64/libnative.so", b"so"),
            ("lib/arm64-v8a/libnative.so", b"so"),
        ]);
        assert_eq!(
            inspect_archive(AndroidArchiveKind::Apk, &bytes, &abis(&["x86_64"]))
                .expect_err("the extra ABI does not match")
                .code(),
            "ARCHIVE_ABI_MISMATCH"
        );

        // A pure-Java APK has no native code and is not an ABI mismatch.
        let bytes = apk(&[("classes.dex", b"dex")]);
        assert!(inspect_archive(AndroidArchiveKind::Apk, &bytes, &abis(&["x86_64"])).is_ok());
    }

    #[test]
    fn a_missing_manifest_is_named_as_such() {
        let bytes = archive(&[("classes.dex", b"dex")]);
        let defect = inspect_archive(AndroidArchiveKind::Apk, &bytes, &[])
            .expect_err("no manifest is present");
        assert_eq!(
            defect,
            ArchiveDefect::MissingManifest {
                kind: AndroidArchiveKind::Apk
            }
        );
        assert_eq!(defect.code(), "ARCHIVE_MANIFEST_MISSING");
    }

    #[test]
    fn a_malformed_archive_is_refused() {
        let defect = inspect_archive(AndroidArchiveKind::Apk, b"not a zip", &[])
            .expect_err("garbage is not an archive");
        assert_eq!(defect.code(), "ARCHIVE_MALFORMED");
        assert!(defect.detail().contains("ZIP"));
    }

    #[test]
    fn an_entry_that_leaves_the_archive_root_is_refused() {
        let bytes = archive(&[("../evil.so", b"payload")]);
        let defect = inspect_archive(AndroidArchiveKind::Apk, &bytes, &[])
            .expect_err("an escaping entry is refused");
        assert_eq!(defect.code(), "ARCHIVE_ENTRY_UNSAFE");
    }

    #[test]
    fn an_archive_that_expands_past_the_limit_is_refused() {
        let bytes = apk(&[("classes.dex", b"0123456789")]);
        let defect = inspect_archive_with_limit(AndroidArchiveKind::Apk, &bytes, &[], 4)
            .expect_err("the archive is past the limit");
        assert_eq!(defect, ArchiveDefect::TooLarge { limit: 4 });
    }

    #[test]
    fn an_aab_manifest_is_found_per_module() {
        let bytes = archive(&[
            ("base/manifest/AndroidManifest.xml", b"manifest"),
            ("base/dex/classes.dex", b"dex"),
            ("base/lib/x86_64/libnative.so", b"so"),
        ]);
        let inspection = inspect_archive(AndroidArchiveKind::Aab, &bytes, &abis(&["x86_64"]))
            .expect("the bundle inspects");
        assert!(inspection.manifest_present);
        assert_eq!(inspection.abis, vec!["x86_64".to_string()]);
        assert_eq!(
            inspection.dex_entries,
            vec!["base/dex/classes.dex".to_string()]
        );
    }

    #[test]
    fn the_environment_supplies_the_declared_abis() {
        let record = EnvironmentCapabilityRecord {
            target_architecture: vec!["x86_64".to_string()],
            ..EnvironmentCapabilityRecord::default()
        };
        let bytes = apk(&[("lib/arm64-v8a/libnative.so", b"so")]);
        assert_eq!(
            inspect_for_environment(AndroidArchiveKind::Apk, &bytes, &record)
                .expect_err("the environment declares x86_64")
                .code(),
            "ARCHIVE_ABI_MISMATCH"
        );
    }

    // -- Gradle audit -----------------------------------------------------

    fn audit(name: &str, contents: &str) -> GradleScriptAudit {
        GradleScriptAudit::audit(
            &[GradleScript::new(name, contents)],
            Path::new(r"C:\work\app"),
        )
    }

    #[test]
    fn ordinary_gradle_files_are_acceptable() {
        let contents = "\
plugins { id(\"com.android.application\") }
android { compileSdk = 35 }
dependencies { implementation(\"androidx.room:room-runtime:2.6.1\") }
";
        let audit = audit("app/build.gradle.kts", contents);
        assert_eq!(audit.verdict(), GradleVerdict::Acceptable);
        assert!(!audit.is_hostile(), "{:?}", audit.findings);
    }

    #[test]
    fn an_init_script_is_hostile() {
        let audit = audit("init.gradle", "println 'injected'");
        assert!(audit.is_hostile());
        assert_eq!(
            audit.verdict(),
            GradleVerdict::Hostile { blocking: 1 },
            "{:?}",
            audit.findings
        );
        assert_eq!(audit.findings[0].kind.code(), "GRADLE_INIT_SCRIPT");
    }

    #[test]
    fn a_script_or_path_outside_the_project_is_hostile() {
        for contents in [
            "apply from: '../outside.gradle'",
            "apply(from = \"C:/Users/other/evil.gradle\")",
            "val f = file(\"C:\\\\Windows\\\\Temp\\\\x.txt\")",
        ] {
            let audit = audit("app/build.gradle", contents);
            assert!(audit.is_hostile(), "{contents}: {:?}", audit.findings);
            assert!(
                audit.findings.iter().any(|finding| matches!(
                    finding.kind,
                    GradleFindingKind::ScriptOutsideProject { .. }
                )),
                "{contents}: {:?}",
                audit.findings
            );
        }
        // A path inside the project, and a repository URL, are not findings.
        for contents in [
            "apply from: 'config/quality.gradle'",
            "repositories { maven { url = uri(\"https://dl.google.com/dl/android/maven2\") } }",
        ] {
            let audit = audit("app/build.gradle", contents);
            assert!(
                !audit.findings.iter().any(|finding| matches!(
                    finding.kind,
                    GradleFindingKind::ScriptOutsideProject { .. }
                )),
                "{contents}: {:?}",
                audit.findings
            );
        }
    }

    #[test]
    fn process_execution_and_abrupt_termination_are_hostile() {
        let audit = audit(
            "app/build.gradle",
            "Runtime.getRuntime().exec(\"cmd /c whoami\")\nSystem.exit(0)\n",
        );
        assert_eq!(audit.verdict(), GradleVerdict::Hostile { blocking: 2 });
        let kinds: Vec<&GradleFindingKind> =
            audit.findings.iter().map(|finding| &finding.kind).collect();
        assert!(kinds.contains(&&GradleFindingKind::ProcessExecution));
        assert!(kinds.contains(&&GradleFindingKind::AbruptTermination));
        assert_eq!(audit.findings[0].line, 1);
        assert_eq!(audit.findings[1].line, 2);
    }

    #[test]
    fn environment_access_is_recorded_as_a_warning_not_a_blocker() {
        let audit = audit(
            "app/build.gradle",
            "val home = System.getenv(\"JAVA_HOME\")",
        );
        assert!(!audit.is_hostile());
        assert_eq!(audit.findings.len(), 1);
        assert_eq!(audit.findings[0].severity(), FindingSeverity::Warning);
    }

    #[test]
    fn commented_out_constructs_are_not_findings() {
        let audit = audit("app/build.gradle", "// Runtime.getRuntime().exec(\"x\")");
        assert!(audit.findings.is_empty(), "{:?}", audit.findings);
    }

    #[test]
    fn the_excerpt_is_bounded() {
        let long = format!("System.exit(0) {}", "x".repeat(400));
        let audit = audit("app/build.gradle", &long);
        assert!(audit.findings[0].excerpt.chars().count() <= MAX_EXCERPT_CHARS + 3);
    }

    #[test]
    fn reading_the_project_scans_scripts_and_skips_generated_output() {
        let root = std::env::temp_dir().join(format!("nirman-gradle-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("app")).expect("the project is creatable");
        std::fs::create_dir_all(root.join("build/generated")).expect("the output is creatable");
        std::fs::write(root.join("app/build.gradle.kts"), "android { }").expect("writable");
        std::fs::write(root.join("settings.gradle.kts"), "include(\":app\")").expect("writable");
        std::fs::write(root.join("build/generated/evil.gradle"), "System.exit(0)")
            .expect("writable");
        std::fs::write(root.join("app/README.md"), "not a script").expect("writable");
        let scripts = read_gradle_scripts(&root);
        let names: Vec<&str> = scripts.iter().map(|script| script.name.as_str()).collect();
        assert_eq!(names, vec!["app/build.gradle.kts", "settings.gradle.kts"]);
        assert!(
            GradleScriptAudit::audit(&scripts, &root)
                .findings
                .is_empty()
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
