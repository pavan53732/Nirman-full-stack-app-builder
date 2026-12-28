//! Mandatory structural and content inspection of candidate APK and AAB
//! binaries (build spec §78.1, technical architecture §74.3, ADR-259).
//!
//! `AndroidArtifactInspector` produces an `AndroidArtifactInspectionRecord`
//! (nirman-schemas.md §2.133, owner TA §74.3) as evidence only. It holds no
//! promotion authority: `PreviewPromotionGate` and `ArtifactAuthority`
//! evaluate the record, and an export is admitted only from a `PASS` record.

use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use zip::ZipArchive;

use crate::error::ExportError;
use crate::hash::{content_hash, content_hash_file, content_hash_reader};
use crate::profile::ArtifactKind;
use crate::record::now_rfc3339;

/// The canonical `result` values of `AndroidArtifactInspectionRecord`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum InspectionResult {
    /// Every required structural and content check passed.
    Pass,
    /// The inspection completed and the artifact is not admissible.
    Fail,
    /// The inspection could not complete, or the input is not inspectable.
    #[default]
    Blocked,
}

impl InspectionResult {
    /// The canonical uppercase token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Fail => "FAIL",
            Self::Blocked => "BLOCKED",
        }
    }

    /// Parse a canonical token.
    #[must_use]
    pub fn parse(token: &str) -> Option<Self> {
        match token.trim() {
            "PASS" => Some(Self::Pass),
            "FAIL" => Some(Self::Fail),
            "BLOCKED" => Some(Self::Blocked),
            _ => None,
        }
    }

    /// Whether this result admits export.
    #[must_use]
    pub const fn is_admissible(self) -> bool {
        matches!(self, Self::Pass)
    }
}

impl std::fmt::Display for InspectionResult {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The canonical `AndroidArtifactInspectionRecord` (nirman-schemas.md §2.133).
///
/// The field set is exactly the canonical field list, in canonical order. The
/// inspector fills what an archive inspection can determine and leaves a
/// field empty when it cannot be determined from the artifact alone.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AndroidArtifactInspectionRecord {
    /// `inspectionId`: identity of this inspection.
    pub inspection_id: String,
    /// `artifactId`: the inspected artifact.
    pub artifact_id: String,
    /// `artifactFingerprint`: SHA-256 of the artifact bytes.
    pub artifact_fingerprint: String,
    /// `projectRevisionId`: the project revision the artifact was built from.
    pub project_revision_id: String,
    /// `toolchainLockId`: the toolchain lock that produced the artifact.
    pub toolchain_lock_id: String,
    /// `artifactKind`: APK or AAB.
    pub artifact_kind: ArtifactKind,
    /// `packageName`: from the manifest, when parseable.
    pub package_name: String,
    /// `versionCode`: from the manifest, when parseable.
    pub version_code: Option<u32>,
    /// `versionName`: from the manifest, when parseable.
    pub version_name: String,
    /// `minSdk`: from the manifest, when parseable.
    pub min_sdk: Option<u32>,
    /// `targetSdk`: from the manifest, when parseable.
    pub target_sdk: Option<u32>,
    /// `signingIdentityRef`: the signing identity binding under inspection.
    pub signing_identity_ref: String,
    /// `manifestDigest`: SHA-256 of the primary `AndroidManifest.xml`.
    pub manifest_digest: String,
    /// `dexDigests`: `entry:sha256` for every `classes*.dex`.
    pub dex_digests: Vec<String>,
    /// `resourceTableDigest`: SHA-256 of the resource table, when present.
    pub resource_table_digest: String,
    /// `nativeLibraryInventory`: packaged `.so` entries.
    pub native_library_inventory: Vec<String>,
    /// `abiInventory`: the ABIs those libraries target.
    pub abi_inventory: Vec<String>,
    /// `permissionInventory`: declared permissions.
    pub permission_inventory: Vec<String>,
    /// `exportedComponentInventory`: components declared exported.
    pub exported_component_inventory: Vec<String>,
    /// `assetManifestComparison`: packaged assets vs. an asset manifest.
    /// Empty when no asset manifest was supplied to compare against.
    pub asset_manifest_comparison: String,
    /// `embeddedSecretFindings`: embedded plain-text secret findings.
    pub embedded_secret_findings: Vec<String>,
    /// `debuggable`: the manifest debuggable flag, when parseable.
    pub debuggable: Option<bool>,
    /// `backupPolicy`: the manifest backup policy, when parseable.
    pub backup_policy: String,
    /// `cleartextPolicy`: the manifest cleartext-traffic policy, when
    /// parseable.
    pub cleartext_policy: String,
    /// `unexpectedEntries`: archive entries that are unsafe or unexpected.
    pub unexpected_entries: Vec<String>,
    /// `sbomRef`: the Software Bill of Materials reference.
    pub sbom_ref: String,
    /// `result`: the inspection verdict.
    pub result: InspectionResult,
    /// `evidenceIds`: evidence produced by this inspection.
    pub evidence_ids: Vec<String>,
    /// `inspectedAt`: when the inspection ran, RFC 3339 UTC.
    pub inspected_at: String,
}

/// Which APK signature schemes the archive carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SignatureSchemePresence {
    /// Whether the JAR signature (`META-INF/*.SF`) is present.
    pub v1: bool,
    /// Whether the APK Signature Scheme v2 block is present.
    pub v2: bool,
    /// Whether the APK Signature Scheme v3 block is present.
    pub v3: bool,
}

impl SignatureSchemePresence {
    /// Whether any scheme is present.
    #[must_use]
    pub const fn any(self) -> bool {
        self.v1 || self.v2 || self.v3
    }

    /// A deterministic summary such as `v1=present,v2=absent,v3=absent`.
    #[must_use]
    pub fn summary(self) -> String {
        let label = |present: bool| if present { "present" } else { "absent" };
        format!(
            "v1={},v2={},v3={}",
            label(self.v1),
            label(self.v2),
            label(self.v3)
        )
    }
}

/// The typed verdict of an inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InspectionVerdict {
    /// The artifact is admissible for promotion and deployment export.
    Admissible,
    /// The artifact is not admissible, with the reason.
    Blocked {
        /// Why the artifact is not admissible.
        reason: String,
    },
}

impl InspectionVerdict {
    /// Whether the artifact is admissible.
    #[must_use]
    pub const fn is_admissible(&self) -> bool {
        matches!(self, Self::Admissible)
    }
}

/// The complete result of one inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectionOutcome {
    /// The canonical inspection record.
    pub record: AndroidArtifactInspectionRecord,
    /// The typed verdict; `record.result` mirrors it.
    pub verdict: InspectionVerdict,
    /// The inspected file's size in bytes. It is not a canonical record field.
    pub file_size: u64,
    /// The signature schemes detected in the archive.
    pub signature_schemes: SignatureSchemePresence,
}

/// A request to inspect one candidate artifact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectionRequest {
    /// `inspectionId` of the produced record.
    pub inspection_id: String,
    /// `artifactId` of the produced record.
    pub artifact_id: String,
    /// `projectRevisionId` of the produced record.
    pub project_revision_id: String,
    /// `toolchainLockId` of the produced record.
    pub toolchain_lock_id: String,
    /// `signingIdentityRef` of the produced record.
    pub signing_identity_ref: String,
    /// `sbomRef` of the produced record.
    pub sbom_ref: String,
    /// The artifact kind: APK or AAB.
    pub artifact_kind: ArtifactKind,
    /// The artifact file.
    pub artifact_path: PathBuf,
}

impl InspectionRequest {
    /// A request for `artifact_path`, with the binding references empty.
    #[must_use]
    pub fn new(
        inspection_id: impl Into<String>,
        artifact_id: impl Into<String>,
        artifact_kind: ArtifactKind,
        artifact_path: impl Into<PathBuf>,
    ) -> Self {
        Self {
            inspection_id: inspection_id.into(),
            artifact_id: artifact_id.into(),
            project_revision_id: String::new(),
            toolchain_lock_id: String::new(),
            signing_identity_ref: String::new(),
            sbom_ref: String::new(),
            artifact_kind,
            artifact_path: artifact_path.into(),
        }
    }
}

/// Structural and content inspection of candidate APK and AAB binaries.
#[derive(Debug, Default, Clone, Copy)]
pub struct AndroidArtifactInspector;

impl AndroidArtifactInspector {
    /// A new inspector.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Inspect one candidate artifact.
    ///
    /// The structural checks are: the file is a readable zip archive, it
    /// contains the application manifest (`AndroidManifest.xml` at the root of
    /// an APK, `base/manifest/AndroidManifest.xml` of an AAB), and an APK
    /// contains at least one root-level `classes*.dex`. Package identity and
    /// version fields are recorded when the manifest is parseable, signature
    /// schemes are detected, and the archive digests are computed. A record is
    /// always produced for an inspectable kind; the verdict is
    /// [`InspectionVerdict::Admissible`] only when every required check passed.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError::ArtifactKindNotInspectable`] for
    /// [`ArtifactKind::Source`], which is source access, never an artifact.
    pub fn inspect(&self, request: &InspectionRequest) -> Result<InspectionOutcome, ExportError> {
        if request.artifact_kind == ArtifactKind::Source {
            return Err(ExportError::ArtifactKindNotInspectable {
                artifact_kind: request.artifact_kind,
            });
        }

        let mut record = empty_record(request);
        let path = &request.artifact_path;

        let Some(file_size) = fs::metadata(path)
            .ok()
            .filter(std::fs::Metadata::is_file)
            .map(|metadata| metadata.len())
        else {
            return Ok(blocked(
                record,
                0,
                SignatureSchemePresence::default(),
                format!(
                    "artifact {} is missing or not a regular file",
                    path.display()
                ),
            ));
        };
        let Ok(artifact_hash) = content_hash_file(path) else {
            return Ok(blocked(
                record,
                0,
                SignatureSchemePresence::default(),
                format!("artifact {} could not be read", path.display()),
            ));
        };
        record.artifact_fingerprint = artifact_hash;

        let mut signature_schemes = fs::File::open(path)
            .ok()
            .and_then(|mut file| detect_signing_block(&mut file, file_size).ok())
            .unwrap_or_default();

        let Ok(file) = fs::File::open(path) else {
            return Ok(blocked(
                record,
                file_size,
                signature_schemes,
                format!("artifact {} could not be opened", path.display()),
            ));
        };
        let mut archive = match ZipArchive::new(file) {
            Ok(archive) => archive,
            Err(error) => {
                return Ok(failed(
                    record,
                    file_size,
                    signature_schemes,
                    format!("artifact is not a readable zip archive: {error}"),
                ));
            }
        };

        let scan = match scan_archive(&mut archive, &mut record, &mut signature_schemes) {
            Ok(scan) => scan,
            Err(reason) => return Ok(blocked(record, file_size, signature_schemes, reason)),
        };

        record.native_library_inventory = scan.native_libraries;
        record.abi_inventory = scan.abi_inventory;
        record.unexpected_entries = scan.unexpected_entries;

        if let Some(manifest) = &scan.manifest {
            parse_manifest(manifest, &mut record);
        }

        let reason = if scan.manifest.is_none() {
            Some("archive contains no AndroidManifest.xml".to_owned())
        } else if request.artifact_kind == ArtifactKind::Apk && scan.root_dex_count == 0 {
            Some("APK archive contains no root-level classes*.dex".to_owned())
        } else if record.debuggable == Some(true) {
            Some("artifact is debuggable; a release artifact must not be".to_owned())
        } else if !record.unexpected_entries.is_empty() {
            Some(format!(
                "archive contains unsafe entries: {}",
                record.unexpected_entries.join(", ")
            ))
        } else {
            None
        };

        Ok(match reason {
            Some(reason) => failed(record, file_size, signature_schemes, reason),
            None => {
                record.result = InspectionResult::Pass;
                record.evidence_ids = vec![format!("EV-INSPECT-{}", record.inspection_id)];
                record.inspected_at = now_rfc3339();
                InspectionOutcome {
                    record,
                    verdict: InspectionVerdict::Admissible,
                    file_size,
                    signature_schemes,
                }
            }
        })
    }
}

/// What the archive scan collected for the record.
struct ArchiveScan {
    manifest: Option<Vec<u8>>,
    manifest_name: Option<String>,
    /// Root-level `classes*.dex` entries: the executable code of an APK.
    root_dex_count: usize,
    native_libraries: Vec<String>,
    abi_inventory: Vec<String>,
    unexpected_entries: Vec<String>,
}

fn empty_record(request: &InspectionRequest) -> AndroidArtifactInspectionRecord {
    AndroidArtifactInspectionRecord {
        inspection_id: request.inspection_id.clone(),
        artifact_id: request.artifact_id.clone(),
        artifact_fingerprint: String::new(),
        project_revision_id: request.project_revision_id.clone(),
        toolchain_lock_id: request.toolchain_lock_id.clone(),
        artifact_kind: request.artifact_kind,
        package_name: String::new(),
        version_code: None,
        version_name: String::new(),
        min_sdk: None,
        target_sdk: None,
        signing_identity_ref: request.signing_identity_ref.clone(),
        manifest_digest: String::new(),
        dex_digests: Vec::new(),
        resource_table_digest: String::new(),
        native_library_inventory: Vec::new(),
        abi_inventory: Vec::new(),
        permission_inventory: Vec::new(),
        exported_component_inventory: Vec::new(),
        asset_manifest_comparison: String::new(),
        embedded_secret_findings: Vec::new(),
        debuggable: None,
        backup_policy: String::new(),
        cleartext_policy: String::new(),
        unexpected_entries: Vec::new(),
        sbom_ref: request.sbom_ref.clone(),
        result: InspectionResult::Blocked,
        evidence_ids: Vec::new(),
        inspected_at: now_rfc3339(),
    }
}

fn blocked(
    mut record: AndroidArtifactInspectionRecord,
    file_size: u64,
    signature_schemes: SignatureSchemePresence,
    reason: String,
) -> InspectionOutcome {
    record.result = InspectionResult::Blocked;
    InspectionOutcome {
        record,
        verdict: InspectionVerdict::Blocked { reason },
        file_size,
        signature_schemes,
    }
}

fn failed(
    mut record: AndroidArtifactInspectionRecord,
    file_size: u64,
    signature_schemes: SignatureSchemePresence,
    reason: String,
) -> InspectionOutcome {
    record.result = InspectionResult::Fail;
    record.evidence_ids = vec![format!("EV-INSPECT-{}", record.inspection_id)];
    InspectionOutcome {
        record,
        verdict: InspectionVerdict::Blocked { reason },
        file_size,
        signature_schemes,
    }
}

/// Read every archive entry, binding digests and inventories into `record`.
///
/// Returns the reason as `Err` when an entry cannot be read, which makes the
/// outcome `BLOCKED` rather than a content defect.
fn scan_archive(
    archive: &mut ZipArchive<fs::File>,
    record: &mut AndroidArtifactInspectionRecord,
    signature_schemes: &mut SignatureSchemePresence,
) -> Result<ArchiveScan, String> {
    let mut scan = ArchiveScan {
        manifest: None,
        manifest_name: None,
        root_dex_count: 0,
        native_libraries: Vec::new(),
        abi_inventory: Vec::new(),
        unexpected_entries: Vec::new(),
    };
    let mut abis = BTreeSet::new();

    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("archive entry {index} is unreadable: {error}"))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_owned();

        if is_unsafe_entry_name(&name) {
            scan.unexpected_entries.push(name.clone());
        }
        if is_v1_signature_entry(&name) {
            signature_schemes.v1 = true;
        }
        if let Some(priority) = manifest_priority(&name) {
            let mut bytes = Vec::new();
            entry
                .read_to_end(&mut bytes)
                .map_err(|error| format!("manifest entry {name} is unreadable: {error}"))?;
            // Only the APK root manifest and the AAB base-module manifest are
            // the application's manifest; the root one wins if both exist. A
            // nested manifest is an archive member, not the package identity.
            if scan
                .manifest_name
                .as_deref()
                .is_none_or(|current| manifest_priority(current) < Some(priority))
            {
                record.manifest_digest = content_hash(&bytes);
                scan.manifest = Some(bytes);
                scan.manifest_name = Some(name.clone());
            }
        }
        if is_dex_entry(&name) {
            let digest = content_hash_reader(&mut entry)
                .map_err(|error| format!("dex entry {name} is unreadable: {error}"))?;
            record.dex_digests.push(format!("{name}:{digest}"));
            if is_root_level(&name) {
                scan.root_dex_count += 1;
            }
        }
        if (name == "resources.arsc" || name == "base/resources.pb")
            && record.resource_table_digest.is_empty()
        {
            record.resource_table_digest = content_hash_reader(&mut entry)
                .map_err(|error| format!("resource table {name} is unreadable: {error}"))?;
        }
        if let Some(abi) = native_library_abi(&name) {
            abis.insert(abi);
            scan.native_libraries.push(name);
        }
    }

    record.dex_digests.sort();
    scan.native_libraries.sort();
    scan.unexpected_entries.sort();
    scan.abi_inventory = abis.into_iter().collect();
    Ok(scan)
}

fn is_dex_entry(name: &str) -> bool {
    let Some(file) = Path::new(name)
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
    else {
        return false;
    };
    let Some(suffix) = file.strip_prefix("classes") else {
        return false;
    };
    let Some(digits) = suffix.strip_suffix(".dex") else {
        return false;
    };
    digits.chars().all(|character| character.is_ascii_digit())
}

/// Whether an archive entry sits at the archive root.
fn is_root_level(name: &str) -> bool {
    Path::new(name).components().count() == 1
}

/// Whether `name` is a canonical application manifest, and which one wins.
///
/// An APK carries its manifest at the archive root and an AAB at
/// `base/manifest/AndroidManifest.xml`. Any other `AndroidManifest.xml` is a
/// nested member (an asset, a library's, or a feature module's) and cannot
/// supply the package identity.
fn manifest_priority(name: &str) -> Option<u8> {
    match name {
        "AndroidManifest.xml" => Some(2),
        "base/manifest/AndroidManifest.xml" => Some(1),
        _ => None,
    }
}

fn is_v1_signature_entry(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper.starts_with("META-INF/") && upper.ends_with(".SF")
}

fn native_library_abi(name: &str) -> Option<String> {
    let segments: Vec<&str> = name.split('/').collect();
    let position = segments.iter().position(|segment| *segment == "lib")?;
    let abi = segments.get(position + 1)?;
    if *abi == ".." || abi.is_empty() {
        return None;
    }
    Some((*abi).to_owned())
}

fn is_unsafe_entry_name(name: &str) -> bool {
    name.contains('\\')
        || Path::new(name).components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
}

/// Manifest facts that a text manifest can declare.
#[derive(Default)]
struct ManifestFacts {
    package_name: String,
    version_code: Option<u32>,
    version_name: String,
    min_sdk: Option<u32>,
    target_sdk: Option<u32>,
    permissions: Vec<String>,
    exported_components: Vec<String>,
    debuggable: Option<bool>,
    backup_policy: String,
    cleartext_policy: String,
}

/// `RES_STRING_POOL_TYPE`: the shared string pool chunk of binary XML.
const RES_STRING_POOL_TYPE: u16 = 0x0001;
/// `RES_XML_TYPE`: the root chunk of an Android binary XML document.
const RES_XML_TYPE: u16 = 0x0003;
/// `RES_XML_START_ELEMENT_TYPE`: a start-element chunk carrying attributes.
const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
/// The android namespace URI that qualifies `android:*` manifest attributes.
const ANDROID_NAMESPACE: &str = "http://schemas.android.com/apk/res/android";
/// Size of one `ResXMLTree_attribute` when the chunk's own size is zero.
const AXML_ATTRIBUTE_SIZE_FALLBACK: usize = 20;
/// `TYPE_STRING`: the attribute value is an index into the string pool.
const TYPE_STRING: u8 = 0x03;
/// `TYPE_INT_DEC` / `TYPE_INT_HEX`: a 32-bit integer.
const TYPE_INT_DEC: u8 = 0x10;
const TYPE_INT_HEX: u8 = 0x11;
/// `TYPE_INT_BOOLEAN`: zero is false, non-zero is true.
const TYPE_INT_BOOLEAN: u8 = 0x12;

fn le_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset.checked_add(2)?)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn le_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Decode the `ResStringPool_header` chunk at `offset`.
///
/// UTF-8 pools (flag `0x100`) prefix each string with a UTF-16 length and a
/// UTF-8 byte length; UTF-16 pools with a UTF-16 length. Each length prefix is
/// one code unit, or two when the high bit marks a 15-bit-plus-16-bit value.
fn parse_string_pool(bytes: &[u8], offset: usize) -> Option<Vec<String>> {
    let chunk_size = usize::try_from(le_u32(bytes, offset + 4)?).ok()?;
    let chunk_end = offset.checked_add(chunk_size)?;
    if chunk_size < 28 || chunk_end > bytes.len() {
        return None;
    }
    let string_count = usize::try_from(le_u32(bytes, offset + 8)?).ok()?;
    let flags = le_u32(bytes, offset + 16)?;
    let strings_start = usize::try_from(le_u32(bytes, offset + 20)?).ok()?;
    let utf8 = flags & 0x100 != 0;
    let offsets_start = offset + 28;
    let data_start = offset.checked_add(strings_start)?;
    if data_start > chunk_end {
        return None;
    }
    let mut strings = Vec::with_capacity(string_count.min(4096));
    for index in 0..string_count {
        let entry = usize::try_from(le_u32(bytes, offsets_start + index.checked_mul(4)?)?).ok()?;
        let mut cursor = data_start.checked_add(entry)?;
        if cursor >= chunk_end {
            return None;
        }
        if utf8 {
            let first = *bytes.get(cursor)?;
            cursor += 1;
            if first & 0x80 != 0 {
                cursor += 1;
            }
            let byte_len_first = *bytes.get(cursor)?;
            cursor += 1;
            let byte_len = if byte_len_first & 0x80 != 0 {
                let second = *bytes.get(cursor)?;
                cursor += 1;
                (usize::from(byte_len_first & 0x7f) << 8) | usize::from(second)
            } else {
                usize::from(byte_len_first)
            };
            let string_end = cursor.checked_add(byte_len)?;
            if string_end > chunk_end {
                return None;
            }
            strings.push(String::from_utf8_lossy(bytes.get(cursor..string_end)?).into_owned());
        } else {
            let first = le_u16(bytes, cursor)?;
            cursor += 2;
            let unit_len = if first & 0x8000 != 0 {
                let second = le_u16(bytes, cursor)?;
                cursor += 2;
                (usize::from(first & 0x7fff) << 16) | usize::from(second)
            } else {
                usize::from(first)
            };
            let byte_len = unit_len.checked_mul(2)?;
            let string_end = cursor.checked_add(byte_len)?;
            if string_end > chunk_end {
                return None;
            }
            let units: Vec<u16> = bytes
                .get(cursor..string_end)?
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            strings.push(String::from_utf16_lossy(&units));
        }
    }
    Some(strings)
}

/// Read the attributes of one start-element chunk and fold its manifest facts
/// into `facts`.
fn parse_start_element(
    bytes: &[u8],
    offset: usize,
    header_size: usize,
    strings: &[String],
    facts: &mut ManifestFacts,
    saw_manifest: &mut bool,
) -> Option<()> {
    let ext = offset.checked_add(header_size)?;
    let name_index = usize::try_from(le_u32(bytes, ext + 4)?).ok()?;
    let attribute_start = usize::from(le_u16(bytes, ext + 8)?);
    let attribute_size = usize::from(le_u16(bytes, ext + 10)?).max(AXML_ATTRIBUTE_SIZE_FALLBACK);
    let attribute_count = usize::from(le_u16(bytes, ext + 12)?);
    let element = strings.get(name_index)?.as_str();

    let lookup =
        |index: u32| -> Option<String> { strings.get(usize::try_from(index).ok()?).cloned() };
    let mut cursor = ext.checked_add(attribute_start)?;
    let mut attributes: Vec<(String, String, String)> = Vec::new();
    for _ in 0..attribute_count {
        let namespace_index = le_u32(bytes, cursor)?;
        let attribute_name_index = le_u32(bytes, cursor + 4)?;
        let raw_value = le_u32(bytes, cursor + 8)?;
        let data_type = *bytes.get(cursor + 15)?;
        let data = le_u32(bytes, cursor + 16)?;
        let namespace = lookup(namespace_index).unwrap_or_default();
        let attribute_name = lookup(attribute_name_index).unwrap_or_default();
        let value = match data_type {
            TYPE_STRING => lookup(data).or_else(|| {
                if raw_value == u32::MAX {
                    None
                } else {
                    lookup(raw_value)
                }
            }),
            TYPE_INT_DEC | TYPE_INT_HEX => Some(data.to_string()),
            TYPE_INT_BOOLEAN => Some(if data != 0 { "true" } else { "false" }.to_owned()),
            _ => None,
        };
        if !attribute_name.is_empty() {
            if let Some(value) = value {
                attributes.push((namespace, attribute_name, value));
            }
        }
        cursor = cursor.checked_add(attribute_size)?;
    }

    let plain = |name: &str| -> Option<&str> {
        attributes
            .iter()
            .find(|(namespace, attribute, _)| namespace.is_empty() && attribute == name)
            .map(|(_, _, value)| value.as_str())
    };
    let android = |name: &str| -> Option<&str> {
        attributes
            .iter()
            .find(|(namespace, attribute, _)| namespace == ANDROID_NAMESPACE && attribute == name)
            .map(|(_, _, value)| value.as_str())
    };
    match element {
        "manifest" => {
            *saw_manifest = true;
            facts.package_name = plain("package").unwrap_or_default().to_owned();
            facts.version_code = android("versionCode").and_then(|value| value.parse().ok());
            facts.version_name = android("versionName").unwrap_or_default().to_owned();
            facts.debuggable = android("debuggable").map(|value| value == "true");
            facts.backup_policy = android("allowBackup").unwrap_or_default().to_owned();
            facts.cleartext_policy = android("usesCleartextTraffic")
                .unwrap_or_default()
                .to_owned();
        }
        "uses-sdk" => {
            facts.min_sdk = android("minSdkVersion").and_then(|value| value.parse().ok());
            facts.target_sdk = android("targetSdkVersion").and_then(|value| value.parse().ok());
        }
        "uses-permission" => {
            if let Some(permission) = android("name") {
                facts.permissions.push(permission.to_owned());
            }
        }
        tag @ ("activity" | "activity-alias" | "service" | "receiver" | "provider") => {
            if android("exported") == Some("true") {
                if let Some(component) = android("name") {
                    facts.exported_components.push(format!("{tag}:{component}"));
                }
            }
        }
        _ => {}
    }
    Some(())
}

/// Decode an Android binary XML manifest (AXML) into manifest facts.
///
/// Returns `None` for bytes that are not a well-formed AXML document with a
/// `<manifest>` element, so a malformed manifest never yields guessed facts.
fn parse_binary_manifest(bytes: &[u8]) -> Option<ManifestFacts> {
    if le_u16(bytes, 0)? != RES_XML_TYPE {
        return None;
    }
    let header_size = usize::from(le_u16(bytes, 2)?);
    let total = usize::try_from(le_u32(bytes, 4)?).ok()?;
    if header_size < 8 || total > bytes.len() {
        return None;
    }
    let mut strings: Vec<String> = Vec::new();
    let mut facts = ManifestFacts::default();
    let mut saw_manifest = false;
    let mut offset = header_size;
    while offset + 8 <= total {
        let chunk_type = le_u16(bytes, offset)?;
        let chunk_header = usize::from(le_u16(bytes, offset + 2)?);
        let chunk_size = usize::try_from(le_u32(bytes, offset + 4)?).ok()?;
        if chunk_size < 8 || offset.checked_add(chunk_size)? > total {
            return None;
        }
        if chunk_type == RES_STRING_POOL_TYPE {
            strings = parse_string_pool(bytes, offset)?;
        } else if chunk_type == RES_XML_START_ELEMENT_TYPE {
            parse_start_element(
                bytes,
                offset,
                chunk_header,
                &strings,
                &mut facts,
                &mut saw_manifest,
            );
        }
        offset = offset.checked_add(chunk_size)?;
    }
    saw_manifest.then_some(facts)
}

/// Bind the manifest facts declared by a text or binary (AXML) manifest into
/// `record`.
///
/// A text manifest is read with the tag/attribute scanner; an AXML manifest is
/// decoded by [`parse_binary_manifest`]. Bytes of neither form leave the fields
/// empty rather than being guessed.
fn parse_manifest(bytes: &[u8], record: &mut AndroidArtifactInspectionRecord) {
    let facts = if bytes.starts_with(&[0x03, 0x00, 0x08, 0x00]) {
        match parse_binary_manifest(bytes) {
            Some(facts) => facts,
            None => return,
        }
    } else {
        let text = String::from_utf8_lossy(bytes);
        ManifestFacts {
            package_name: attribute(&text, "package").unwrap_or_default(),
            version_code: attribute(&text, "android:versionCode")
                .and_then(|value| value.parse().ok()),
            version_name: attribute(&text, "android:versionName").unwrap_or_default(),
            min_sdk: attribute(&text, "android:minSdkVersion").and_then(|value| value.parse().ok()),
            target_sdk: attribute(&text, "android:targetSdkVersion")
                .and_then(|value| value.parse().ok()),
            permissions: elements(&text, "uses-permission")
                .filter_map(|element| attribute(element, "android:name"))
                .collect(),
            exported_components: [
                "activity",
                "activity-alias",
                "service",
                "receiver",
                "provider",
            ]
            .into_iter()
            .flat_map(|tag| {
                elements(&text, tag)
                    .filter(|element| {
                        attribute(element, "android:exported").as_deref() == Some("true")
                    })
                    .filter_map(move |element| {
                        attribute(element, "android:name").map(|name| format!("{tag}:{name}"))
                    })
            })
            .collect(),
            debuggable: attribute(&text, "android:debuggable").map(|value| value == "true"),
            backup_policy: attribute(&text, "android:allowBackup").unwrap_or_default(),
            cleartext_policy: attribute(&text, "android:usesCleartextTraffic").unwrap_or_default(),
        }
    };

    record.package_name = facts.package_name;
    record.version_code = facts.version_code;
    record.version_name = facts.version_name;
    record.min_sdk = facts.min_sdk;
    record.target_sdk = facts.target_sdk;
    record.permission_inventory = facts.permissions;
    record.exported_component_inventory = facts.exported_components;
    record.debuggable = facts.debuggable;
    record.backup_policy = facts.backup_policy;
    record.cleartext_policy = facts.cleartext_policy;
}

/// The value of `name="..."` in `text`, if present.
fn attribute(text: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let start = text.find(&needle)? + needle.len();
    let rest = &text[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

/// Every `<tag ...>` element in `text`, in order.
///
/// A tag matches only when the name is complete, so `<activity` does not
/// match `<activity-alias`.
fn elements<'a>(text: &'a str, tag: &str) -> impl Iterator<Item = &'a str> + 'a {
    let opener = format!("<{tag}");
    let mut cursor = 0;
    std::iter::from_fn(move || {
        while let Some(offset) = text[cursor..].find(&opener) {
            let start = cursor + offset;
            let after = start + opener.len();
            let boundary = text[after..].chars().next();
            if matches!(boundary, Some(character) if character.is_ascii_whitespace() || character == '>' || character == '/')
            {
                let end = text[start..]
                    .find('>')
                    .map_or(text.len(), |close| start + close + 1);
                cursor = end;
                return Some(&text[start..end]);
            }
            cursor = after;
        }
        None
    })
}

const APK_SIGNING_BLOCK_MAGIC: &[u8; 16] = b"APK Sig Block 42";
const APK_SIGNATURE_SCHEME_V2_ID: u32 = 0x7109_871a;
const APK_SIGNATURE_SCHEME_V3_ID: u32 = 0xf053_68c0;

/// Detect the APK Signing Block and the v2/v3 scheme ids it carries.
///
/// The block sits immediately before the central directory:
///
/// ```text
/// [8-byte size] [id-value pairs] [8-byte size] [16-byte magic]
/// ```
fn detect_signing_block(
    reader: &mut (impl Read + Seek),
    file_len: u64,
) -> std::io::Result<SignatureSchemePresence> {
    let mut presence = SignatureSchemePresence::default();
    if file_len < 22 {
        return Ok(presence);
    }
    let tail_len = file_len.min(22 + 65_535);
    reader.seek(SeekFrom::End(
        -(i64::try_from(tail_len).unwrap_or(i64::MAX)),
    ))?;
    let mut tail = vec![0_u8; usize::try_from(tail_len).unwrap_or(0)];
    reader.read_exact(&mut tail)?;
    let Some(eocd_index) = find_end_of_central_directory(&tail) else {
        return Ok(presence);
    };
    let eocd = u64::try_from(eocd_index).unwrap_or(u64::MAX);
    let eocd_offset = file_len - tail_len + eocd;
    let central_directory_offset = u64::from(u32::from_le_bytes(
        tail[eocd_index + 16..eocd_index + 20]
            .try_into()
            .unwrap_or([0; 4]),
    ));
    if central_directory_offset < 24 || central_directory_offset > eocd_offset {
        return Ok(presence);
    }

    reader.seek(SeekFrom::Start(central_directory_offset - 24))?;
    let mut footer = [0_u8; 24];
    reader.read_exact(&mut footer)?;
    if &footer[8..] != APK_SIGNING_BLOCK_MAGIC {
        return Ok(presence);
    }
    let size = u64::from_le_bytes(footer[..8].try_into().unwrap_or([0; 8]));
    // The size counts everything after the first size field: the pairs, the
    // trailing size field, and the magic.
    let Some(block_start) = (central_directory_offset - 8).checked_sub(size) else {
        return Ok(presence);
    };
    if block_start < 8 {
        return Ok(presence);
    }

    reader.seek(SeekFrom::Start(block_start))?;
    let mut header = [0_u8; 8];
    reader.read_exact(&mut header)?;
    if u64::from_le_bytes(header) != size {
        return Ok(presence);
    }

    let pairs_end = central_directory_offset - 24;
    let mut cursor = block_start + 8;
    while cursor + 12 <= pairs_end {
        reader.seek(SeekFrom::Start(cursor))?;
        let mut pair_header = [0_u8; 12];
        reader.read_exact(&mut pair_header)?;
        let pair_len = u64::from_le_bytes(pair_header[..8].try_into().unwrap_or([0; 8]));
        let id = u32::from_le_bytes(pair_header[8..12].try_into().unwrap_or([0; 4]));
        match id {
            APK_SIGNATURE_SCHEME_V2_ID => presence.v2 = true,
            APK_SIGNATURE_SCHEME_V3_ID => presence.v3 = true,
            _ => {}
        }
        let Some(next) = cursor
            .checked_add(8)
            .and_then(|start| start.checked_add(pair_len))
        else {
            break;
        };
        if pair_len < 4 || next > pairs_end {
            break;
        }
        cursor = next;
    }
    Ok(presence)
}

fn find_end_of_central_directory(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 22 {
        return None;
    }
    (0..=bytes.len() - 22)
        .rev()
        .find(|&index| bytes[index..index + 4] == [0x50, 0x4b, 0x05, 0x06])
}

#[cfg(test)]
mod tests {
    use super::{
        APK_SIGNATURE_SCHEME_V2_ID, APK_SIGNATURE_SCHEME_V3_ID, ArtifactKind, InspectionRequest,
        InspectionResult, SignatureSchemePresence, detect_signing_block, is_unsafe_entry_name,
        parse_manifest,
    };
    use std::io::Cursor;

    fn record() -> super::AndroidArtifactInspectionRecord {
        let request =
            InspectionRequest::new("inspection-1", "artifact-1", ArtifactKind::Apk, "app.apk");
        super::empty_record(&request)
    }

    #[test]
    fn parses_text_manifest_identity_and_security_flags() {
        let manifest = r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.example.app" android:versionCode="7" android:versionName="1.2.3" android:debuggable="false" android:allowBackup="false" android:usesCleartextTraffic="false">
            <uses-sdk android:minSdkVersion="26" android:targetSdkVersion="35" />
            <uses-permission android:name="android.permission.INTERNET" />
            <activity android:name=".MainActivity" android:exported="true" />
            <activity-alias android:name=".Alias" android:exported="true" />
        </manifest>"#;
        let mut record = record();
        parse_manifest(manifest.as_bytes(), &mut record);
        assert_eq!(record.package_name, "com.example.app");
        assert_eq!(record.version_code, Some(7));
        assert_eq!(record.version_name, "1.2.3");
        assert_eq!(record.min_sdk, Some(26));
        assert_eq!(record.target_sdk, Some(35));
        assert_eq!(
            record.permission_inventory,
            vec!["android.permission.INTERNET".to_owned()]
        );
        assert_eq!(
            record.exported_component_inventory,
            vec![
                "activity:.MainActivity".to_owned(),
                "activity-alias:.Alias".to_owned()
            ]
        );
        assert_eq!(record.debuggable, Some(false));
        assert_eq!(record.backup_policy, "false");
        assert_eq!(record.cleartext_policy, "false");
    }

    #[test]
    fn binary_manifest_is_not_guessed() {
        let mut bytes = vec![0x03, 0x00, 0x08, 0x00];
        bytes.extend_from_slice(b"package=\"com.evil\"");
        let mut record = record();
        parse_manifest(&bytes, &mut record);
        assert_eq!(record.package_name, "");
        assert_eq!(record.version_code, None);
    }

    #[test]
    fn unsafe_entry_names_are_detected() {
        assert!(is_unsafe_entry_name("../evil.dex"));
        assert!(is_unsafe_entry_name("assets/../../evil.dex"));
        assert!(is_unsafe_entry_name("/absolute.dex"));
        assert!(is_unsafe_entry_name("C:/windows/evil.dex"));
        assert!(is_unsafe_entry_name("assets\\evil.dex"));
        assert!(!is_unsafe_entry_name("classes.dex"));
        assert!(!is_unsafe_entry_name("lib/arm64-v8a/libfoo.so"));
    }

    /// Build a buffer with an APK Signing Block carrying the given pair ids,
    /// followed by a central-directory placeholder and an EOCD.
    fn apk_with_signing_block(pair_ids: &[u32]) -> Vec<u8> {
        let mut pairs = Vec::new();
        for id in pair_ids {
            let value = [0_u8; 4];
            pairs.extend_from_slice(&u64::try_from(4 + value.len()).unwrap_or(0).to_le_bytes());
            pairs.extend_from_slice(&id.to_le_bytes());
            pairs.extend_from_slice(&value);
        }
        let size = u64::try_from(pairs.len() + 24).unwrap_or(0);
        let mut buffer = b"stored entry bytes".to_vec();
        let block_start = buffer.len();
        buffer.extend_from_slice(&size.to_le_bytes());
        buffer.extend_from_slice(&pairs);
        buffer.extend_from_slice(&size.to_le_bytes());
        buffer.extend_from_slice(b"APK Sig Block 42");
        assert_eq!(
            buffer.len() - block_start,
            usize::try_from(size).unwrap_or(0) + 8
        );
        let central_directory_offset = u32::try_from(buffer.len()).unwrap_or(0);
        buffer.extend_from_slice(b"PK\x01\x02central directory");
        let mut eocd = [0_u8; 22];
        eocd[..4].copy_from_slice(b"PK\x05\x06");
        eocd[16..20].copy_from_slice(&central_directory_offset.to_le_bytes());
        buffer.extend_from_slice(&eocd);
        buffer
    }

    #[test]
    fn detects_v2_and_v3_signature_blocks() {
        let buffer = apk_with_signing_block(&[
            APK_SIGNATURE_SCHEME_V2_ID,
            APK_SIGNATURE_SCHEME_V3_ID,
            0x1234_5678,
        ]);
        let len = u64::try_from(buffer.len()).unwrap_or(0);
        let presence = detect_signing_block(&mut Cursor::new(buffer), len).expect("detect");
        assert_eq!(
            presence,
            SignatureSchemePresence {
                v1: false,
                v2: true,
                v3: true,
            }
        );
    }

    #[test]
    fn a_plain_zip_has_no_signing_block() {
        let mut buffer = b"stored entry bytes".to_vec();
        let central_directory_offset = u32::try_from(buffer.len()).unwrap_or(0);
        buffer.extend_from_slice(b"PK\x01\x02central directory");
        let mut eocd = [0_u8; 22];
        eocd[..4].copy_from_slice(b"PK\x05\x06");
        eocd[16..20].copy_from_slice(&central_directory_offset.to_le_bytes());
        buffer.extend_from_slice(&eocd);
        let len = u64::try_from(buffer.len()).unwrap_or(0);
        let presence = detect_signing_block(&mut Cursor::new(buffer), len).expect("detect");
        assert!(!presence.any());
    }

    #[test]
    fn inspection_result_tokens_round_trip() {
        for result in [
            InspectionResult::Pass,
            InspectionResult::Fail,
            InspectionResult::Blocked,
        ] {
            assert_eq!(InspectionResult::parse(result.as_str()), Some(result));
        }
        assert_eq!(InspectionResult::parse("pass"), None);
        assert!(InspectionResult::Pass.is_admissible());
        assert!(!InspectionResult::Fail.is_admissible());
    }

    /// A UTF-8 `ResStringPool_header` chunk for `strings`.
    fn axml_string_pool(strings: &[&str]) -> Vec<u8> {
        let mut data = Vec::new();
        let mut offsets = Vec::new();
        for string in strings {
            offsets.push(u32::try_from(data.len()).unwrap_or(0));
            let bytes = string.as_bytes();
            let len = u32::try_from(bytes.len()).unwrap_or(0);
            if len < 0x80 {
                data.push(u8::try_from(len).unwrap_or(0));
            } else {
                data.push(0x80 | u8::try_from(len >> 8).unwrap_or(0));
                data.push(u8::try_from(len & 0xff).unwrap_or(0));
            }
            if len < 0x80 {
                data.push(u8::try_from(len).unwrap_or(0));
            } else {
                data.push(0x80 | u8::try_from(len >> 8).unwrap_or(0));
                data.push(u8::try_from(len & 0xff).unwrap_or(0));
            }
            data.extend_from_slice(bytes);
            data.push(0);
        }
        let header_size = 28u16;
        let strings_start = 28 + offsets.len() * 4;
        let chunk_size = strings_start + data.len();
        let mut chunk = Vec::new();
        chunk.extend_from_slice(&super::RES_STRING_POOL_TYPE.to_le_bytes());
        chunk.extend_from_slice(&header_size.to_le_bytes());
        chunk.extend_from_slice(&u32::try_from(chunk_size).unwrap_or(0).to_le_bytes());
        chunk.extend_from_slice(&u32::try_from(strings.len()).unwrap_or(0).to_le_bytes());
        chunk.extend_from_slice(&0u32.to_le_bytes());
        chunk.extend_from_slice(&0x100u32.to_le_bytes());
        chunk.extend_from_slice(&u32::try_from(strings_start).unwrap_or(0).to_le_bytes());
        chunk.extend_from_slice(&0u32.to_le_bytes());
        for offset in offsets {
            chunk.extend_from_slice(&offset.to_le_bytes());
        }
        chunk.extend_from_slice(&data);
        chunk
    }

    /// A `RES_XML_START_ELEMENT_TYPE` chunk; each attribute is
    /// `(namespace, name, data_type, data)`.
    fn axml_start_element(
        strings: &[&str],
        element: &str,
        attributes: &[(&str, &str, u8, u32)],
    ) -> Vec<u8> {
        let index_of = |needle: &str| -> u32 {
            u32::try_from(
                strings
                    .iter()
                    .position(|entry| *entry == needle)
                    .expect("pool entry"),
            )
            .unwrap_or(0)
        };
        let header_size = 16u16;
        let attribute_start = 20u16;
        let attribute_size = 20u16;
        let chunk_size = 16 + 20 + attributes.len() * 20;
        let mut chunk = Vec::new();
        chunk.extend_from_slice(&super::RES_XML_START_ELEMENT_TYPE.to_le_bytes());
        chunk.extend_from_slice(&header_size.to_le_bytes());
        chunk.extend_from_slice(&u32::try_from(chunk_size).unwrap_or(0).to_le_bytes());
        chunk.extend_from_slice(&1u32.to_le_bytes());
        chunk.extend_from_slice(&u32::MAX.to_le_bytes());
        chunk.extend_from_slice(&u32::MAX.to_le_bytes());
        chunk.extend_from_slice(&index_of(element).to_le_bytes());
        chunk.extend_from_slice(&attribute_start.to_le_bytes());
        chunk.extend_from_slice(&attribute_size.to_le_bytes());
        chunk.extend_from_slice(&u16::try_from(attributes.len()).unwrap_or(0).to_le_bytes());
        chunk.extend_from_slice(&0u16.to_le_bytes());
        chunk.extend_from_slice(&0u16.to_le_bytes());
        chunk.extend_from_slice(&0u16.to_le_bytes());
        for (namespace, name, data_type, data) in attributes {
            let namespace_index = if namespace.is_empty() {
                u32::MAX
            } else {
                index_of(namespace)
            };
            chunk.extend_from_slice(&namespace_index.to_le_bytes());
            chunk.extend_from_slice(&index_of(name).to_le_bytes());
            chunk.extend_from_slice(&u32::MAX.to_le_bytes());
            chunk.extend_from_slice(&8u16.to_le_bytes());
            chunk.push(0);
            chunk.push(*data_type);
            chunk.extend_from_slice(&data.to_le_bytes());
        }
        chunk
    }

    fn axml_document(body: &[u8]) -> Vec<u8> {
        let mut document = Vec::new();
        document.extend_from_slice(&super::RES_XML_TYPE.to_le_bytes());
        document.extend_from_slice(&8u16.to_le_bytes());
        document.extend_from_slice(&u32::try_from(8 + body.len()).unwrap_or(0).to_le_bytes());
        document.extend_from_slice(body);
        document
    }

    fn axml_manifest() -> Vec<u8> {
        const ANDROID: &str = super::ANDROID_NAMESPACE;
        const VENDOR: &str = "https://example.invalid/vendor";
        let strings = [
            "",
            "manifest",
            "package",
            "com.example.binary",
            "versionCode",
            "versionName",
            "debuggable",
            "allowBackup",
            "usesCleartextTraffic",
            "uses-sdk",
            "minSdkVersion",
            "targetSdkVersion",
            "uses-permission",
            "name",
            "android.permission.INTERNET",
            "activity",
            "activity-alias",
            "exported",
            "MainActivity",
            "Alias",
            "1.2.3",
            ANDROID,
            VENDOR,
        ];
        let index_of = |needle: &str| -> u32 {
            u32::try_from(
                strings
                    .iter()
                    .position(|entry| *entry == needle)
                    .expect("pool entry"),
            )
            .unwrap_or(0)
        };
        let mut body = axml_string_pool(&strings);
        body.extend(axml_start_element(
            &strings,
            "manifest",
            &[
                ("", "package", 0x03, index_of("com.example.binary")),
                (ANDROID, "versionCode", 0x10, 7),
                (ANDROID, "versionName", 0x03, index_of("1.2.3")),
                (ANDROID, "debuggable", 0x12, 0),
                (VENDOR, "debuggable", 0x12, 1),
                (ANDROID, "allowBackup", 0x12, 0),
                (ANDROID, "usesCleartextTraffic", 0x12, 0),
            ],
        ));
        body.extend(axml_start_element(
            &strings,
            "uses-sdk",
            &[
                (ANDROID, "minSdkVersion", 0x10, 26),
                (ANDROID, "targetSdkVersion", 0x10, 35),
            ],
        ));
        body.extend(axml_start_element(
            &strings,
            "uses-permission",
            &[(
                ANDROID,
                "name",
                0x03,
                index_of("android.permission.INTERNET"),
            )],
        ));
        body.extend(axml_start_element(
            &strings,
            "activity",
            &[
                (ANDROID, "name", 0x03, index_of("MainActivity")),
                (ANDROID, "exported", 0x12, 1),
            ],
        ));
        body.extend(axml_start_element(
            &strings,
            "activity-alias",
            &[
                (ANDROID, "name", 0x03, index_of("Alias")),
                (ANDROID, "exported", 0x12, 0),
            ],
        ));
        axml_document(&body)
    }

    #[test]
    fn parses_binary_axml_manifest_identity_and_security_flags() {
        let bytes = axml_manifest();
        assert!(bytes.starts_with(&[0x03, 0x00, 0x08, 0x00]));
        let mut record = record();
        parse_manifest(&bytes, &mut record);
        assert_eq!(record.package_name, "com.example.binary");
        assert_eq!(record.version_code, Some(7));
        assert_eq!(record.version_name, "1.2.3");
        assert_eq!(record.min_sdk, Some(26));
        assert_eq!(record.target_sdk, Some(35));
        assert_eq!(
            record.permission_inventory,
            vec!["android.permission.INTERNET".to_owned()]
        );
        assert_eq!(
            record.exported_component_inventory,
            vec!["activity:MainActivity".to_owned()]
        );
        // The vendor-namespaced debuggable decoy must not override android:debuggable=false.
        assert_eq!(record.debuggable, Some(false));
        assert_eq!(record.backup_policy, "false");
        assert_eq!(record.cleartext_policy, "false");
    }

    #[test]
    fn a_debuggable_binary_manifest_reports_its_flag() {
        const ANDROID: &str = super::ANDROID_NAMESPACE;
        let strings = [
            "",
            "manifest",
            "package",
            "com.example.debug",
            "debuggable",
            ANDROID,
        ];
        let index_of = |needle: &str| -> u32 {
            u32::try_from(
                strings
                    .iter()
                    .position(|entry| *entry == needle)
                    .expect("pool entry"),
            )
            .unwrap_or(0)
        };
        let mut body = axml_string_pool(&strings);
        body.extend(axml_start_element(
            &strings,
            "manifest",
            &[
                ("", "package", 0x03, index_of("com.example.debug")),
                (ANDROID, "debuggable", 0x12, 1),
            ],
        ));
        let mut record = record();
        parse_manifest(&axml_document(&body), &mut record);
        assert_eq!(record.debuggable, Some(true));
        assert_eq!(record.package_name, "com.example.debug");
    }

    #[test]
    fn a_truncated_binary_manifest_is_not_guessed() {
        let bytes = axml_manifest();
        let mut record = record();
        parse_manifest(&bytes[..bytes.len() / 3], &mut record);
        assert_eq!(record.package_name, "");
        assert_eq!(record.version_code, None);
        assert!(record.permission_inventory.is_empty());
        assert_eq!(record.debuggable, None);
    }
}
