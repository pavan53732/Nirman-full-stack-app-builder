//! Acceptance fixtures for `AndroidArtifactInspector` (build spec §78.1,
//! technical architecture §74.3, ADR-259): real zip archives built in temp
//! directories.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use nirman_artifacts::{
    AndroidArtifactInspector, ArtifactKind, ExportError, InspectionRequest, InspectionResult,
    content_hash,
};

const MANIFEST: &[u8] = br#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.example.app" android:versionCode="7" android:versionName="1.2.3" android:debuggable="false" android:allowBackup="false" android:usesCleartextTraffic="false"><uses-sdk android:minSdkVersion="26" android:targetSdkVersion="35" /><uses-permission android:name="android.permission.INTERNET" /><activity android:name=".MainActivity" android:exported="true" /></manifest>"#;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "nirman-inspection-{label}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let file = fs::File::create(path).expect("create zip");
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    for (name, data) in entries {
        writer.start_file(*name, options).expect("start entry");
        writer.write_all(data).expect("write entry");
    }
    writer.finish().expect("finish zip");
}

fn request(id: &str, kind: ArtifactKind, path: &Path) -> InspectionRequest {
    let mut request = InspectionRequest::new(id, "artifact-1", kind, path);
    request.project_revision_id = "rev-1".to_owned();
    request.toolchain_lock_id = "toolchain-1".to_owned();
    request.signing_identity_ref = "signing-1".to_owned();
    request.sbom_ref = "sbom-1".to_owned();
    request
}

fn inspect(request: &InspectionRequest) -> nirman_artifacts::InspectionOutcome {
    AndroidArtifactInspector::new()
        .inspect(request)
        .expect("inspection")
}

fn apk_entries<'a>(manifest: &'a [u8], dex: &'a [u8]) -> Vec<(&'static str, &'a [u8])> {
    vec![
        ("AndroidManifest.xml", manifest),
        ("classes.dex", dex),
        ("resources.arsc", b"resource-table"),
        ("lib/arm64-v8a/libexample.so", b"native-library"),
        ("META-INF/CERT.SF", b"Signature-Version: 1.0"),
    ]
}

#[test]
fn a_minimal_apk_shaped_archive_is_admissible_and_fully_recorded() {
    let root = TempDir::new("valid-apk");
    let path = root.path().join("app.apk");
    write_zip(&path, &apk_entries(MANIFEST, b"dex\n035\0fixture"));

    let request = request("inspection-1", ArtifactKind::Apk, &path);
    let outcome = inspect(&request);
    let record = &outcome.record;

    assert!(outcome.verdict.is_admissible());
    assert_eq!(record.result, InspectionResult::Pass);
    assert_eq!(record.inspection_id, "inspection-1");
    assert_eq!(record.artifact_id, "artifact-1");
    assert_eq!(record.artifact_kind, ArtifactKind::Apk);
    assert_eq!(record.project_revision_id, "rev-1");
    assert_eq!(record.toolchain_lock_id, "toolchain-1");
    assert_eq!(record.signing_identity_ref, "signing-1");
    assert_eq!(record.sbom_ref, "sbom-1");
    assert_eq!(record.package_name, "com.example.app");
    assert_eq!(record.version_code, Some(7));
    assert_eq!(record.version_name, "1.2.3");
    assert_eq!(record.min_sdk, Some(26));
    assert_eq!(record.target_sdk, Some(35));
    assert_eq!(record.debuggable, Some(false));
    assert_eq!(record.backup_policy, "false");
    assert_eq!(record.cleartext_policy, "false");
    assert_eq!(record.manifest_digest, content_hash(MANIFEST));
    assert_eq!(record.dex_digests.len(), 1);
    assert!(record.dex_digests[0].starts_with("classes.dex:"));
    assert!(!record.resource_table_digest.is_empty());
    assert_eq!(
        record.native_library_inventory,
        vec!["lib/arm64-v8a/libexample.so".to_owned()]
    );
    assert_eq!(record.abi_inventory, vec!["arm64-v8a".to_owned()]);
    assert_eq!(
        record.permission_inventory,
        vec!["android.permission.INTERNET".to_owned()]
    );
    assert_eq!(
        record.exported_component_inventory,
        vec!["activity:.MainActivity".to_owned()]
    );
    assert!(record.unexpected_entries.is_empty());
    assert_eq!(
        record.artifact_fingerprint,
        content_hash(&fs::read(&path).expect("read"))
    );
    assert_eq!(
        outcome.file_size,
        fs::metadata(&path).expect("metadata").len()
    );
    assert!(outcome.signature_schemes.v1);
    assert!(!outcome.signature_schemes.v2);
    assert!(!outcome.signature_schemes.v3);
    assert!(!record.evidence_ids.is_empty());
    assert!(!record.inspected_at.is_empty());
}

#[test]
fn an_aab_does_not_require_a_dex() {
    let root = TempDir::new("valid-aab");
    let path = root.path().join("app.aab");
    write_zip(
        &path,
        &[
            ("base/manifest/AndroidManifest.xml", MANIFEST),
            ("BundleConfig.pb", b"bundle-config"),
        ],
    );

    let outcome = inspect(&request("inspection-1", ArtifactKind::Aab, &path));
    assert!(outcome.verdict.is_admissible());
    assert_eq!(outcome.record.package_name, "com.example.app");
    assert!(outcome.record.dex_digests.is_empty());
}

#[test]
fn a_non_zip_is_not_admissible() {
    let root = TempDir::new("non-zip");
    let path = root.path().join("app.apk");
    fs::write(&path, b"this is not a zip archive").expect("write");

    let outcome = inspect(&request("inspection-1", ArtifactKind::Apk, &path));
    assert_eq!(outcome.record.result, InspectionResult::Fail);
    let nirman_artifacts::InspectionVerdict::Blocked { reason } = &outcome.verdict else {
        panic!("a non-zip must not be admissible");
    };
    assert!(reason.contains("zip"));
}

#[test]
fn a_zip_without_a_manifest_is_not_admissible() {
    let root = TempDir::new("no-manifest");
    let path = root.path().join("app.apk");
    write_zip(&path, &[("classes.dex", b"dex\n035\0fixture")]);

    let outcome = inspect(&request("inspection-1", ArtifactKind::Apk, &path));
    assert_eq!(outcome.record.result, InspectionResult::Fail);
    let nirman_artifacts::InspectionVerdict::Blocked { reason } = &outcome.verdict else {
        panic!("a zip without a manifest must not be admissible");
    };
    assert!(reason.contains("AndroidManifest.xml"));
}

#[test]
fn an_apk_without_dex_is_not_admissible() {
    let root = TempDir::new("no-dex");
    let path = root.path().join("app.apk");
    write_zip(&path, &[("AndroidManifest.xml", MANIFEST)]);

    let outcome = inspect(&request("inspection-1", ArtifactKind::Apk, &path));
    assert_eq!(outcome.record.result, InspectionResult::Fail);
    let nirman_artifacts::InspectionVerdict::Blocked { reason } = &outcome.verdict else {
        panic!("an APK without dex must not be admissible");
    };
    assert!(reason.contains("classes*.dex"));
}

#[test]
fn a_debuggable_artifact_is_not_admissible() {
    let root = TempDir::new("debuggable");
    let path = root.path().join("app.apk");
    let manifest = br#"<manifest package="com.example.app" android:debuggable="true"><uses-sdk android:minSdkVersion="26" /></manifest>"#;
    write_zip(&path, &apk_entries(manifest, b"dex\n035\0fixture"));

    let outcome = inspect(&request("inspection-1", ArtifactKind::Apk, &path));
    assert_eq!(outcome.record.debuggable, Some(true));
    assert_eq!(outcome.record.result, InspectionResult::Fail);
}

#[test]
fn an_unsafe_entry_is_flagged_and_not_admissible() {
    let root = TempDir::new("unsafe-entry");
    let path = root.path().join("app.apk");
    write_zip(
        &path,
        &[
            ("AndroidManifest.xml", MANIFEST),
            ("classes.dex", b"dex\n035\0fixture"),
            ("../escaped.dex", b"escape"),
        ],
    );

    let outcome = inspect(&request("inspection-1", ArtifactKind::Apk, &path));
    assert_eq!(
        outcome.record.unexpected_entries,
        vec!["../escaped.dex".to_owned()]
    );
    assert_eq!(outcome.record.result, InspectionResult::Fail);
}

#[test]
fn a_nested_dex_does_not_satisfy_the_apk_code_requirement() {
    let root = TempDir::new("nested-dex");
    let path = root.path().join("app.apk");
    write_zip(
        &path,
        &[
            ("AndroidManifest.xml", MANIFEST),
            ("assets/classes.dex", b"dex\n035\0not-executable"),
        ],
    );

    let outcome = inspect(&request("inspection-1", ArtifactKind::Apk, &path));
    assert_eq!(outcome.record.result, InspectionResult::Fail);
    let nirman_artifacts::InspectionVerdict::Blocked { reason } = &outcome.verdict else {
        panic!("an APK without root dex must not be admissible");
    };
    assert!(reason.contains("classes*.dex"), "{reason}");
}

#[test]
fn a_nested_manifest_does_not_supply_the_package_identity() {
    let root = TempDir::new("nested-manifest");
    let path = root.path().join("app.apk");
    write_zip(
        &path,
        &[
            ("assets/AndroidManifest.xml", MANIFEST),
            ("classes.dex", b"dex\n035\0fixture"),
        ],
    );

    let outcome = inspect(&request("inspection-1", ArtifactKind::Apk, &path));
    assert_eq!(outcome.record.result, InspectionResult::Fail);
    assert_eq!(outcome.record.package_name, "");
}

#[test]
fn the_root_manifest_wins_over_a_nested_one() {
    let root = TempDir::new("decoy-manifest");
    let path = root.path().join("app.apk");
    let decoy =
        br#"<manifest package="com.evil.decoy"><uses-sdk android:minSdkVersion="1" /></manifest>"#;
    write_zip(
        &path,
        &[
            ("AAA/AndroidManifest.xml", decoy),
            ("AndroidManifest.xml", MANIFEST),
            ("classes.dex", b"dex\n035\0fixture"),
        ],
    );

    let outcome = inspect(&request("inspection-1", ArtifactKind::Apk, &path));
    assert!(outcome.verdict.is_admissible());
    assert_eq!(outcome.record.package_name, "com.example.app");
}

#[test]
fn a_missing_artifact_is_blocked() {
    let root = TempDir::new("missing");
    let path = root.path().join("absent.apk");

    let outcome = inspect(&request("inspection-1", ArtifactKind::Apk, &path));
    assert_eq!(outcome.record.result, InspectionResult::Blocked);
    assert_eq!(outcome.file_size, 0);
    assert!(outcome.record.artifact_fingerprint.is_empty());
}

#[test]
fn source_access_is_not_inspectable() {
    let root = TempDir::new("source");
    let path = root.path().join("source.zip");
    fs::write(&path, b"source").expect("write");

    assert_eq!(
        AndroidArtifactInspector::new().inspect(&request(
            "inspection-1",
            ArtifactKind::Source,
            &path
        )),
        Err(ExportError::ArtifactKindNotInspectable {
            artifact_kind: ArtifactKind::Source,
        })
    );
}
