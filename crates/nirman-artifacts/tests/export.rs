//! Acceptance fixtures for build spec §78.2 / technical architecture §83:
//! profile admission, the copy lifecycle, idempotency, and reconciliation.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use nirman_artifacts::{
    AndroidArtifactInspectionRecord, AndroidArtifactInspector, ArtifactCopier, ArtifactKind,
    CopyOutcome, CopyingRecovery, DeploymentDelivery, DestinationKind, ExportError, ExportRequest,
    ExportState, InspectionRequest, LocalArtifactExporter, approve_local_destination, content_hash,
    content_hash_file,
};
use nirman_domain::PackagingProfile;

/// A minimal APK-shaped archive: a text manifest, one DEX, and a JAR
/// signature entry.
fn apk_payload() -> Vec<u8> {
    apk_payload_with(b"dex\n035\0fixture")
}

fn apk_payload_with(dex: &[u8]) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::default());
        writer
            .start_file("AndroidManifest.xml", options)
            .expect("start manifest");
        writer
            .write_all(
                br#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.example.app" android:versionCode="7" android:versionName="1.2.3"><uses-sdk android:minSdkVersion="26" android:targetSdkVersion="35" /><uses-permission android:name="android.permission.INTERNET" /><activity android:name=".MainActivity" android:exported="true" /></manifest>"#,
            )
            .expect("write manifest");
        writer
            .start_file("classes.dex", options)
            .expect("start dex");
        writer.write_all(dex).expect("write dex");
        writer
            .start_file("META-INF/CERT.SF", options)
            .expect("start signature file");
        writer
            .write_all(b"Signature-Version: 1.0")
            .expect("write signature file");
        writer.finish().expect("finish archive");
    }
    buffer.into_inner()
}

fn inspection_for(source: &Path, kind: ArtifactKind) -> AndroidArtifactInspectionRecord {
    let mut inspection = InspectionRequest::new("inspection-1", "artifact-1", kind, source);
    inspection.project_revision_id = "rev-1".to_owned();
    AndroidArtifactInspector::new()
        .inspect(&inspection)
        .expect("inspect source")
        .record
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "nirman-artifacts-{label}-{}-{unique}",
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

#[derive(Debug, Clone, Copy)]
enum CopyMode {
    InterruptAfterWrite,
    InterruptWithoutWrite,
    CompleteButCorrupt,
    CompleteWithoutWrite,
    Crash,
}

struct ScriptedCopier {
    mode: CopyMode,
}

impl ArtifactCopier for ScriptedCopier {
    fn copy(&mut self, source: &Path, destination: &Path) -> CopyOutcome {
        match self.mode {
            CopyMode::InterruptAfterWrite => {
                fs::copy(source, destination).expect("copy");
                CopyOutcome::Interrupted
            }
            CopyMode::InterruptWithoutWrite => CopyOutcome::Interrupted,
            CopyMode::CompleteButCorrupt => {
                fs::write(destination, b"corrupt").expect("write corrupt destination");
                CopyOutcome::Complete
            }
            CopyMode::CompleteWithoutWrite => CopyOutcome::Complete,
            // The supervisor dies between the durable COPYING write and the
            // outcome write, leaving the record in COPYING.
            CopyMode::Crash => panic!("simulated supervisor crash during copy"),
        }
    }
}

fn profile(tokens: &[&str]) -> PackagingProfile {
    PackagingProfile {
        profile_id: "profile-1".to_owned(),
        required_artifacts: tokens.iter().map(|token| (*token).to_owned()).collect(),
        ..PackagingProfile::default()
    }
}

fn source_file(root: &TempDir) -> PathBuf {
    let source = root.path().join("app.apk");
    fs::write(&source, apk_payload()).expect("write source");
    source
}

fn request(
    export_id: &str,
    idempotency_key: &str,
    tokens: &[&str],
    kind: ArtifactKind,
    source: &Path,
    destination: &Path,
) -> ExportRequest {
    let mut request = ExportRequest::new(
        export_id,
        "artifact-1",
        kind,
        profile(tokens),
        source,
        destination,
        idempotency_key,
    );
    request.declared_source_hash = content_hash_file(source).expect("hash source");
    request.source_revision = "rev-1".to_owned();
    request.checkpoint_id = "checkpoint-1".to_owned();
    request.policy_decision_id = "policy-1".to_owned();
    request.signing_identity_binding_id = "signing-1".to_owned();
    request.validation_decision_id = "validation-1".to_owned();
    request.promotion_decision_id = "promotion-1".to_owned();
    request.inspection = match kind {
        ArtifactKind::Source => None,
        ArtifactKind::Apk | ArtifactKind::Aab => Some(inspection_for(source, kind)),
    };
    request
}

fn approved_root(root: &TempDir) -> PathBuf {
    let approved = root.path().join("approved");
    fs::create_dir_all(&approved).expect("create approved root");
    approved
}

#[test]
fn happy_path_copies_and_verifies_every_record_field() {
    let root = TempDir::new("happy");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::new(&approved);

    let outcome = exporter.export(&request).expect("export");
    let record = &outcome.record;

    assert!(!outcome.replayed);
    assert_eq!(record.export_operation_state, "VERIFIED");
    assert_eq!(fs::read(&destination).expect("destination"), apk_payload());
    assert_eq!(record.export_id, "export-1");
    assert_eq!(record.artifact_id, "artifact-1");
    assert_eq!(record.artifact_kind, "APK");
    assert_eq!(record.deployment_delivery, "REQUIRED_APK");
    assert_eq!(record.destination_kind, "LOCAL_WINDOWS_FILESYSTEM");
    assert_eq!(record.packaging_profile_id, "profile-1");
    assert_eq!(record.source_revision, "rev-1");
    assert_eq!(record.checkpoint_id, "checkpoint-1");
    assert_eq!(record.policy_decision_id, "policy-1");
    assert_eq!(record.signing_identity_binding_id, "signing-1");
    assert_eq!(record.validation_decision_id, "validation-1");
    assert_eq!(record.promotion_decision_id, "promotion-1");
    assert_eq!(record.idempotency_key, "idem-1");
    assert_eq!(record.request_fingerprint, request.fingerprint());
    assert_eq!(
        record.byte_count,
        u32::try_from(apk_payload().len()).expect("len")
    );
    assert_eq!(record.source_artifact_hash, content_hash(&apk_payload()));
    assert_eq!(record.destination_hash, content_hash(&apk_payload()));
    assert!(!record.source_file_identity.is_empty());
    assert!(!record.destination_file_identity.is_empty());
    assert!(record.post_copy_check.contains("match"));
    assert!(!record.verified_at.is_empty());
    assert!(!record.evidence_id.is_empty());
    assert_eq!(record.reconciliation_reference, "");
    assert_eq!(record.failure_evidence_id, "");
    assert!(record.source_path_reference.contains("app.apk"));
    assert!(record.destination_path_reference.contains("out.apk"));
    assert_eq!(
        exporter
            .record("export-1")
            .map(|record| &record.export_operation_state),
        Some(&"VERIFIED".to_owned())
    );
}

#[test]
fn hash_mismatch_fails_and_preserves_failure_evidence() {
    let root = TempDir::new("mismatch");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::with_copier(
        &approved,
        Box::new(ScriptedCopier {
            mode: CopyMode::CompleteButCorrupt,
        }),
    );

    let outcome = exporter.export(&request).expect("export");
    assert_eq!(outcome.record.export_operation_state, "FAILED");
    assert_ne!(
        outcome.record.destination_hash,
        outcome.record.source_artifact_hash
    );
    assert!(outcome.record.post_copy_check.contains("mismatch"));
    assert!(!outcome.record.failure_evidence_id.is_empty());
    assert_eq!(outcome.record.verified_at, "");
}

#[test]
fn destination_outside_the_approved_root_is_blocked() {
    let root = TempDir::new("outside");
    let approved = approved_root(&root);
    let elsewhere = root.path().join("elsewhere");
    fs::create_dir_all(&elsewhere).expect("create elsewhere");
    let source = source_file(&root);
    let destination = elsewhere.join("out.apk");
    let request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::new(&approved);

    let outcome = exporter.export(&request).expect("export");
    assert_eq!(outcome.record.export_operation_state, "BLOCKED");
    assert!(
        outcome
            .record
            .post_copy_check
            .contains("outside the approved root")
    );
    assert!(!destination.exists());
}

#[test]
fn external_destination_kind_is_rejected() {
    let root = TempDir::new("external");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let mut request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    request.destination_kind = DestinationKind::UserApprovedSourceLocation;
    let mut exporter = LocalArtifactExporter::new(&approved);

    let outcome = exporter.export(&request).expect("export");
    assert_eq!(outcome.record.export_operation_state, "BLOCKED");
    assert!(
        outcome
            .record
            .post_copy_check
            .contains("external deployment destination")
    );
    assert_eq!(outcome.record.deployment_delivery, "REQUIRED_APK");
}

#[test]
fn unverified_source_artifact_is_blocked() {
    let root = TempDir::new("unverified");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let mut request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    request.declared_source_hash = content_hash(b"a different build");
    let mut exporter = LocalArtifactExporter::new(&approved);

    let outcome = exporter.export(&request).expect("export");
    assert_eq!(outcome.record.export_operation_state, "BLOCKED");
    assert!(
        outcome
            .record
            .post_copy_check
            .contains("not the verified artifact")
    );
    assert!(!destination.exists());
}

#[test]
fn missing_admission_field_is_blocked() {
    let root = TempDir::new("admission-field");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let mut request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    request.validation_decision_id.clear();
    let mut exporter = LocalArtifactExporter::new(&approved);

    let outcome = exporter.export(&request).expect("export");
    assert_eq!(outcome.record.export_operation_state, "BLOCKED");
    assert!(
        outcome
            .record
            .post_copy_check
            .contains("validationDecisionId")
    );
}

#[test]
fn idempotent_replay_returns_the_prior_result() {
    let root = TempDir::new("replay");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::new(&approved);

    let first = exporter.export(&request).expect("first export");
    let second = exporter.export(&request).expect("replayed export");
    assert!(!first.replayed);
    assert!(second.replayed);
    assert_eq!(first.record, second.record);
}

#[test]
fn a_reused_key_with_a_different_request_is_a_conflict() {
    let root = TempDir::new("conflict");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::new(&approved);
    exporter.export(&request).expect("first export");

    let mut changed = request.clone();
    changed.source_revision = "rev-2".to_owned();
    assert_eq!(
        exporter.export(&changed),
        Err(ExportError::IdempotencyConflict {
            idempotency_key: "idem-1".to_owned(),
        })
    );
}

#[test]
fn a_reused_export_id_is_rejected() {
    let root = TempDir::new("duplicate-id");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::new(&approved);
    exporter.export(&request).expect("first export");

    let mut duplicate = request.clone();
    duplicate.idempotency_key = "idem-2".to_owned();
    assert_eq!(
        exporter.export(&duplicate),
        Err(ExportError::DuplicateExportId {
            export_id: "export-1".to_owned(),
        })
    );
}

#[test]
fn interrupted_copy_reconciles_to_verified() {
    let root = TempDir::new("reconcile-verified");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::with_copier(
        &approved,
        Box::new(ScriptedCopier {
            mode: CopyMode::InterruptAfterWrite,
        }),
    );

    let unknown = exporter.export(&request).expect("export");
    assert_eq!(unknown.record.export_operation_state, "UNKNOWN");
    assert!(!unknown.record.reconciliation_reference.is_empty());
    assert!(!unknown.record.failure_evidence_id.is_empty());

    let reconciled = exporter.reconcile("export-1").expect("reconcile");
    assert_eq!(reconciled.record.export_operation_state, "VERIFIED");
    assert_eq!(
        reconciled.record.destination_hash,
        content_hash(&apk_payload())
    );
    assert!(reconciled.record.post_copy_check.contains("reconciled"));
    // A replay after reconciliation returns the resolved record.
    let replay = exporter.export(&request).expect("replay");
    assert!(replay.replayed);
    assert_eq!(replay.record.export_operation_state, "VERIFIED");
}

#[test]
fn interrupted_copy_without_a_destination_reconciles_to_failed() {
    let root = TempDir::new("reconcile-failed");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::with_copier(
        &approved,
        Box::new(ScriptedCopier {
            mode: CopyMode::InterruptWithoutWrite,
        }),
    );

    exporter.export(&request).expect("export");
    let reconciled = exporter.reconcile("export-1").expect("reconcile");
    assert_eq!(reconciled.record.export_operation_state, "FAILED");
    assert!(reconciled.record.post_copy_check.contains("wrote nothing"));
    assert!(!reconciled.record.failure_evidence_id.is_empty());
}

#[test]
fn an_unknown_export_blocks_a_new_attempt_at_the_same_destination() {
    let root = TempDir::new("unresolved");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let first = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::with_copier(
        &approved,
        Box::new(ScriptedCopier {
            mode: CopyMode::InterruptWithoutWrite,
        }),
    );
    exporter.export(&first).expect("first export");

    let second = request(
        "export-2",
        "idem-2",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let blocked = exporter.export(&second).expect("second export");
    assert_eq!(blocked.record.export_operation_state, "BLOCKED");
    assert!(blocked.record.post_copy_check.contains("unreconciled"));
}

#[test]
fn reconciliation_requires_an_unknown_export() {
    let root = TempDir::new("not-reconcilable");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::new(&approved);
    exporter.export(&request).expect("export");

    assert_eq!(
        exporter.reconcile("export-1"),
        Err(ExportError::NotReconcilable {
            export_id: "export-1".to_owned(),
            state: ExportState::Verified,
        })
    );
    assert_eq!(
        exporter.reconcile("missing"),
        Err(ExportError::ExportNotFound {
            export_id: "missing".to_owned(),
        })
    );
}

#[test]
fn reconciliation_blocks_when_the_destination_is_not_inspectable() {
    let root = TempDir::new("reconcile-blocked");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::with_copier(
        &approved,
        Box::new(ScriptedCopier {
            mode: CopyMode::InterruptWithoutWrite,
        }),
    );
    exporter.export(&request).expect("export");

    fs::create_dir(&destination).expect("create directory at destination");
    let reconciled = exporter.reconcile("export-1").expect("reconcile");
    assert_eq!(reconciled.record.export_operation_state, "BLOCKED");
    assert!(
        reconciled
            .record
            .post_copy_check
            .contains("not a regular file")
    );
}

#[test]
fn source_access_is_recorded_but_never_completes_deployment() {
    let root = TempDir::new("source-access");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("source.zip");
    let request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Source,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::new(&approved);

    let outcome = exporter.export(&request).expect("export");
    assert_eq!(outcome.record.export_operation_state, "BLOCKED");
    assert_eq!(outcome.record.deployment_delivery, "SOURCE_ACCESS_ONLY");
    assert!(
        outcome
            .record
            .post_copy_check
            .contains("SOURCE_ACCESS_ONLY")
    );
    assert!(!destination.exists());
}

#[test]
fn aab_is_admitted_only_under_apk_and_aab() {
    let root = TempDir::new("aab");
    let approved = approved_root(&root);
    let source = source_file(&root);

    let apk_only = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Aab,
        &source,
        &approved.join("out.aab"),
    );
    let mut exporter = LocalArtifactExporter::new(&approved);
    let blocked = exporter.export(&apk_only).expect("export");
    assert_eq!(blocked.record.export_operation_state, "BLOCKED");
    assert!(
        blocked
            .record
            .post_copy_check
            .contains("does not declare AAB")
    );

    let apk_and_aab = request(
        "export-2",
        "idem-2",
        &["APK_AND_AAB"],
        ArtifactKind::Aab,
        &source,
        &approved.join("declared.aab"),
    );
    let verified = exporter.export(&apk_and_aab).expect("export");
    assert_eq!(verified.record.export_operation_state, "VERIFIED");
    assert_eq!(verified.record.deployment_delivery, "DECLARED_AAB_OPTIONAL");
}

#[test]
fn malformed_profiles_are_rejected() {
    let root = TempDir::new("profiles");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let mut exporter = LocalArtifactExporter::new(&approved);

    for tokens in [&["JAR"][..], &["AAB"][..], &[][..]] {
        let request = request(
            "export-1",
            "idem-1",
            tokens,
            ArtifactKind::Apk,
            &source,
            &approved.join("out.apk"),
        );
        assert!(matches!(
            exporter.export(&request),
            Err(ExportError::UnknownPackagingProfile { .. })
        ));
    }
}

#[test]
fn fingerprints_are_deterministic_and_content_sensitive() {
    let root = TempDir::new("fingerprint");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let first = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let same = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    assert_eq!(first.fingerprint(), same.fingerprint());

    let mut reordered = same.clone();
    reordered.packaging_profile.required_artifacts = vec!["AAB".to_owned(), "APK".to_owned()];
    // Token order is normalized, but the declared set differs, so the
    // fingerprint must differ from an APK-only profile.
    assert_ne!(first.fingerprint(), reordered.fingerprint());

    let mut moved = same;
    moved.destination_path = approved.join("other.apk");
    assert_ne!(first.fingerprint(), moved.fingerprint());
}

#[test]
fn the_state_machine_rejects_illegal_transitions() {
    assert_eq!(
        ExportState::Copying.transition(ExportState::Verified),
        Err(ExportError::IllegalTransition {
            from: ExportState::Copying,
            to: ExportState::Verified,
        })
    );
    assert_eq!(
        ExportState::Unknown.transition(ExportState::Reconciling),
        Ok(ExportState::Reconciling)
    );
    assert!(!DeploymentDelivery::SourceAccessOnly.is_deployment());
}

#[test]
fn a_successful_copy_with_no_destination_is_reconcilable_not_stranded() {
    let root = TempDir::new("complete-no-destination");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::with_copier(
        &approved,
        Box::new(ScriptedCopier {
            mode: CopyMode::CompleteWithoutWrite,
        }),
    );

    // A reported-success copy that left no destination has an
    // indeterminate outcome: BS §78.2 reaches UNKNOWN from COPYING, never
    // from COPIED, so the record must not be committed as COPIED.
    let outcome = exporter.export(&request).expect("export");
    assert_eq!(outcome.record.export_operation_state, "UNKNOWN");
    assert!(!outcome.record.reconciliation_reference.is_empty());
    assert!(!outcome.record.failure_evidence_id.is_empty());

    // The durable record is reconcilable and reaches a terminal state.
    let reconciled = exporter.reconcile("export-1").expect("reconcile");
    assert_eq!(reconciled.record.export_operation_state, "FAILED");
    assert!(reconciled.record.post_copy_check.contains("wrote nothing"));
    assert!(!reconciled.record.failure_evidence_id.is_empty());
}

#[test]
fn reconciliation_blocks_when_the_source_changed() {
    let root = TempDir::new("reconcile-source-changed");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::with_copier(
        &approved,
        Box::new(ScriptedCopier {
            mode: CopyMode::InterruptAfterWrite,
        }),
    );
    exporter.export(&request).expect("export");

    // Same length, different bytes: a length-only comparison against the
    // current source would still resolve to VERIFIED.
    let swapped = vec![b'x'; apk_payload().len()];
    fs::write(&source, &swapped).expect("swap source");

    let reconciled = exporter.reconcile("export-1").expect("reconcile");
    assert_eq!(reconciled.record.export_operation_state, "BLOCKED");
    assert!(reconciled.record.post_copy_check.contains("source changed"));
    assert!(reconciled.record.verified_at.is_empty());
}

#[test]
fn reconciliation_blocks_when_the_approved_destination_scope_is_gone() {
    let root = TempDir::new("reconcile-scope-gone");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::with_copier(
        &approved,
        Box::new(ScriptedCopier {
            mode: CopyMode::InterruptWithoutWrite,
        }),
    );
    exporter.export(&request).expect("export");

    // The approved tree is gone after the interrupted copy: the destination
    // can no longer be inspected, so the outcome is unresolved, not failed.
    fs::remove_dir_all(&approved).expect("remove approved root");
    let reconciled = exporter.reconcile("export-1").expect("reconcile");
    assert_eq!(reconciled.record.export_operation_state, "BLOCKED");
    assert!(
        reconciled.record.post_copy_check.contains("approved root"),
        "{}",
        reconciled.record.post_copy_check
    );
    assert!(!reconciled.record.failure_evidence_id.is_empty());
}

#[test]
fn reconciliation_blocks_a_destination_that_left_the_approved_root() {
    let root = TempDir::new("reconcile-escape");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::with_copier(
        &approved,
        Box::new(ScriptedCopier {
            mode: CopyMode::InterruptWithoutWrite,
        }),
    );
    exporter.export(&request).expect("export");

    // A link placed at the approved path points outside the root at content
    // that happens to equal the source: verifying through it would certify a
    // delivery the user never approved.
    let outside = root.path().join("outside.apk");
    fs::write(&outside, apk_payload()).expect("write outside target");
    if create_file_symlink(&outside, &destination).is_err() {
        // Creating symlinks needs a privilege this environment lacks.
        return;
    }

    let reconciled = exporter.reconcile("export-1").expect("reconcile");
    assert_eq!(reconciled.record.export_operation_state, "BLOCKED");
    assert!(reconciled.record.verified_at.is_empty());
}

#[test]
fn a_destination_symlink_escaping_the_approved_root_is_rejected() {
    let root = TempDir::new("symlink-escape");
    let approved = approved_root(&root);
    let outside = root.path().join("outside");
    fs::create_dir_all(&outside).expect("create outside dir");
    let outside_target = outside.join("victim.apk");
    fs::write(&outside_target, b"untouched").expect("write outside target");
    let link = approved.join("out.apk");

    if create_file_symlink(&outside_target, &link).is_err() {
        // Creating symlinks needs a privilege this environment lacks;
        // there is nothing left to exercise here.
        return;
    }

    let error = approve_local_destination(&approved, &link)
        .expect_err("a symlink escaping the approved root must be rejected");
    assert!(matches!(
        error,
        ExportError::DestinationOutsideApprovedScope { .. }
    ));
    assert_eq!(
        fs::read(&outside_target).expect("outside target"),
        b"untouched"
    );
}

#[test]
fn export_without_an_inspection_record_is_blocked() {
    let root = TempDir::new("no-inspection");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let mut request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    request.inspection = None;
    let mut exporter = LocalArtifactExporter::new(&approved);

    let outcome = exporter.export(&request).expect("export");
    assert_eq!(outcome.record.export_operation_state, "BLOCKED");
    assert!(
        outcome
            .record
            .post_copy_check
            .contains("AndroidArtifactInspectionRecord")
    );
    assert!(!destination.exists());
}

#[test]
fn export_with_a_non_admissible_inspection_is_blocked() {
    let root = TempDir::new("failed-inspection");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let bogus = root.path().join("bogus.apk");
    fs::write(&bogus, b"not a zip archive").expect("write bogus");
    let mut request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    request.inspection = Some(inspection_for(&bogus, ArtifactKind::Apk));
    let mut exporter = LocalArtifactExporter::new(&approved);

    let outcome = exporter.export(&request).expect("export");
    assert_eq!(outcome.record.export_operation_state, "BLOCKED");
    assert!(outcome.record.post_copy_check.contains("FAIL"));
    assert!(!destination.exists());
}

#[test]
fn export_with_an_inspection_of_other_bytes_is_blocked() {
    let root = TempDir::new("mismatched-inspection");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let other = root.path().join("other.apk");
    fs::write(&other, apk_payload_with(b"dex\n035\0other")).expect("write other");
    let mut request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    request.inspection = Some(inspection_for(&other, ArtifactKind::Apk));
    let mut exporter = LocalArtifactExporter::new(&approved);

    let outcome = exporter.export(&request).expect("export");
    assert_eq!(outcome.record.export_operation_state, "BLOCKED");
    assert!(
        outcome
            .record
            .post_copy_check
            .contains("artifactFingerprint")
    );
    assert!(!destination.exists());
}

#[test]
fn a_durable_copying_record_is_never_overwritten_and_requires_reconciliation() {
    let root = TempDir::new("copying-recovery");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let first = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::with_copier(
        &approved,
        Box::new(ScriptedCopier {
            mode: CopyMode::Crash,
        }),
    );

    let crashed =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| exporter.export(&first)));
    assert!(crashed.is_err());
    assert_eq!(
        exporter
            .record("export-1")
            .map(|record| record.export_operation_state.as_str()),
        Some("COPYING")
    );

    let recovery = exporter.recover_copying("export-1").expect("recovery");
    let CopyingRecovery::ReconcileRequired {
        export_id,
        destination_path_reference,
        source_artifact_hash,
        byte_count,
        guidance,
    } = recovery;
    assert_eq!(export_id, "export-1");
    assert!(destination_path_reference.contains("out.apk"));
    assert_eq!(source_artifact_hash, content_hash(&apk_payload()));
    assert_eq!(byte_count, u32::try_from(apk_payload().len()).expect("len"));
    assert!(guidance.contains("inspect"));

    // The durable record is untouched by recovery.
    assert_eq!(
        exporter
            .record("export-1")
            .map(|record| record.export_operation_state.as_str()),
        Some("COPYING")
    );

    // A new export at the same destination cannot overwrite the unresolved copy.
    let second = request(
        "export-2",
        "idem-2",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let blocked = exporter.export(&second).expect("second export");
    assert_eq!(blocked.record.export_operation_state, "BLOCKED");
    assert!(blocked.record.post_copy_check.contains("unreconciled"));

    assert_eq!(
        exporter.recover_copying("missing"),
        Err(ExportError::ExportNotFound {
            export_id: "missing".to_owned(),
        })
    );
}

#[test]
fn recovery_rejects_a_record_that_is_not_copying() {
    let root = TempDir::new("recovery-not-copying");
    let approved = approved_root(&root);
    let source = source_file(&root);
    let destination = approved.join("out.apk");
    let request = request(
        "export-1",
        "idem-1",
        &["APK"],
        ArtifactKind::Apk,
        &source,
        &destination,
    );
    let mut exporter = LocalArtifactExporter::new(&approved);
    exporter.export(&request).expect("export");

    assert_eq!(
        exporter.recover_copying("export-1"),
        Err(ExportError::NotRecoverable {
            export_id: "export-1".to_owned(),
            state: ExportState::Verified,
        })
    );
}

#[cfg(windows)]
fn create_file_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
}

#[cfg(unix)]
fn create_file_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}
