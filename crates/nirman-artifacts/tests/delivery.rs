//! Acceptance fixtures for signing identity verification, artifact promotion,
//! delivery admission, and export-record verification (BS §78, TA §83).

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use nirman_artifacts::{
    AndroidArtifactInspectionRecord, AndroidArtifactInspector, ArtifactKind, ArtifactPromotion,
    ArtifactRecord, ArtifactSet, CertificateInspection, CertificateInspectionResult,
    DeliveryRefusal, DeliveryState, ExportError, ExportRequest, ExportState, InspectionRequest,
    LocalArtifactExporter, PackagingAdmission, PromotionRefusal, SigningIdentityBinding,
    SigningState, admit_artifact_promotion, admit_delivery, admit_packaging_profile,
    apk_export_view, content_hash_file, validate_reconciliation_evidence, validate_verified_record,
    verify_signing_identity,
};
use nirman_domain::PackagingProfile;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "nirman-delivery-{label}-{}-{unique}",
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

fn apk_payload() -> Vec<u8> {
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
                br#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.example.app" android:versionCode="7" android:versionName="1.2.3" android:debuggable="false"><uses-sdk android:minSdkVersion="26" android:targetSdkVersion="35" /><activity android:name=".MainActivity" android:exported="true" /></manifest>"#,
            )
            .expect("write manifest");
        writer
            .start_file("classes.dex", options)
            .expect("start dex");
        writer.write_all(b"dex\n035\0fixture").expect("write dex");
        writer.finish().expect("finish archive");
    }
    buffer.into_inner()
}

fn inspection(source: &Path) -> AndroidArtifactInspectionRecord {
    let mut request =
        InspectionRequest::new("inspection-1", "artifact-1", ArtifactKind::Apk, source);
    request.project_revision_id = "rev-1".to_owned();
    request.signing_identity_ref = "signing-binding-1".to_owned();
    AndroidArtifactInspector::new()
        .inspect(&request)
        .expect("inspect")
        .record
}

fn certificate(record: &AndroidArtifactInspectionRecord) -> CertificateInspection {
    CertificateInspection {
        inspection_id: "cert-inspection-1".to_owned(),
        artifact_id: record.artifact_id.clone(),
        artifact_hash: record.artifact_fingerprint.clone(),
        application_id: record.package_name.clone(),
        version_code: record.version_code.expect("version code"),
        observed_certificate_fingerprint: "cert-fp".to_owned(),
        signing_schemes_observed: vec!["v1".to_owned(), "v2".to_owned()],
        expected_binding_ref: "signing-binding-1".to_owned(),
        result: CertificateInspectionResult::Passed,
        inspected_at: "2026-01-01T00:00:00Z".to_owned(),
        evidence_id: "EV-CERT-1".to_owned(),
    }
}

fn binding(record: &AndroidArtifactInspectionRecord) -> SigningIdentityBinding {
    SigningIdentityBinding {
        artifact_hash: record.artifact_fingerprint.clone(),
        application_id: record.package_name.clone(),
        version_code: record.version_code.expect("version code"),
        certificate_fingerprint: "cert-fp".to_owned(),
        signing_scheme: "v2".to_owned(),
        keystore_identity: "keystore-1".to_owned(),
        build_variant: "release".to_owned(),
        signing_policy_version: "policy-1".to_owned(),
        inspection_evidence_id: "EV-CERT-1".to_owned(),
    }
}

fn profile(tokens: &[&str]) -> PackagingProfile {
    PackagingProfile {
        profile_id: "profile-1".to_owned(),
        required_artifacts: tokens.iter().map(|token| (*token).to_owned()).collect(),
        ..PackagingProfile::default()
    }
}

fn request(
    source: &Path,
    destination: &Path,
    inspection: &AndroidArtifactInspectionRecord,
) -> ExportRequest {
    let mut request = ExportRequest::new(
        "export-1",
        "artifact-1",
        ArtifactKind::Apk,
        profile(&["APK"]),
        source,
        destination,
        "idem-1",
    );
    request.declared_source_hash = content_hash_file(source).expect("hash source");
    request.source_revision = "rev-1".to_owned();
    request.checkpoint_id = "checkpoint-1".to_owned();
    request.policy_decision_id = "policy-1".to_owned();
    request.signing_identity_binding_id = "signing-binding-1".to_owned();
    request.validation_decision_id = "validation-1".to_owned();
    request.promotion_decision_id = "promotion-1".to_owned();
    request.inspection = Some(inspection.clone());
    request
}

fn artifact_set() -> ArtifactSet {
    ArtifactSet {
        artifact_set_id: "set-1".to_owned(),
        required_artifacts: vec!["APK".to_owned()],
        source_revision: "rev-1".to_owned(),
        asset_manifest_version: "asset-1".to_owned(),
        toolchain_lock_id: "toolchain-1".to_owned(),
        environment_identity_id: "environment-1".to_owned(),
        validation_policy_version: "policy-1".to_owned(),
        artifact_record_ids: vec!["artifact-1".to_owned()],
        signing_state: SigningState::Inspected,
        reproducibility_level: "REBUILD_MATCHED".to_owned(),
        delivery_state: DeliveryState::Eligible,
    }
}

fn artifact_record(record: &AndroidArtifactInspectionRecord) -> ArtifactRecord {
    let mut metadata = BTreeMap::new();
    metadata.insert("packageName".to_owned(), record.package_name.clone());
    ArtifactRecord {
        artifact_id: record.artifact_id.clone(),
        artifact_kind: ArtifactKind::Apk,
        metadata,
        checksum: record.artifact_fingerprint.clone(),
        build_profile: "release".to_owned(),
        signing_state: SigningState::Inspected,
        scans: vec!["EV-SCAN-1".to_owned()],
        source_revision: "rev-1".to_owned(),
    }
}

fn promotion(
    record: &AndroidArtifactInspectionRecord,
    set: ArtifactSet,
) -> nirman_artifacts::PromotedArtifact {
    let verified = verify_signing_identity(
        &binding(record),
        &certificate(record),
        record,
        "signing-binding-1",
    )
    .expect("signing verifies");
    admit_artifact_promotion(&ArtifactPromotion {
        promotion_decision_id: "promotion-1".to_owned(),
        artifact_record: artifact_record(record),
        artifact_set: set,
        inspection: record.clone(),
        signing: verified,
    })
    .expect("promotion admitted")
}

struct Fixture {
    root: TempDir,
    approved: PathBuf,
    source: PathBuf,
    destination: PathBuf,
    inspection: AndroidArtifactInspectionRecord,
}

fn fixture(label: &str) -> Fixture {
    let root = TempDir::new(label);
    let approved = root.path().join("approved");
    fs::create_dir_all(&approved).expect("create approved root");
    let source = root.path().join("app.apk");
    fs::write(&source, apk_payload()).expect("write source");
    let inspection = inspection(&source);
    let destination = approved.join("out.apk");
    Fixture {
        root,
        approved,
        source,
        destination,
        inspection,
    }
}

#[test]
fn signing_identity_is_verified_against_the_artifact() {
    let fixture = fixture("signing");
    let verified = verify_signing_identity(
        &binding(&fixture.inspection),
        &certificate(&fixture.inspection),
        &fixture.inspection,
        "signing-binding-1",
    )
    .expect("consistent signing identity verifies");
    assert_eq!(verified.binding_reference(), "signing-binding-1");
    assert_eq!(
        verified.artifact_hash(),
        fixture.inspection.artifact_fingerprint
    );
    assert_eq!(verified.version_code(), 7);
    assert_eq!(verified.signing_scheme(), "v2");
    assert_eq!(verified.inspection_evidence_id(), "EV-CERT-1");
}

#[test]
fn a_certificate_that_does_not_match_the_binding_is_refused() {
    let fixture = fixture("signing-mismatch");
    let mut certificate = certificate(&fixture.inspection);
    certificate.observed_certificate_fingerprint = "other-fp".to_owned();
    assert!(
        verify_signing_identity(
            &binding(&fixture.inspection),
            &certificate,
            &fixture.inspection,
            "signing-binding-1",
        )
        .is_err()
    );
}

#[test]
fn a_consistent_promotion_is_admitted() {
    let fixture = fixture("promotion");
    let promoted = promotion(&fixture.inspection, artifact_set());
    assert_eq!(promoted.promotion_decision_id(), "promotion-1");
    assert_eq!(promoted.artifact_id(), "artifact-1");
    assert_eq!(promoted.source_revision(), "rev-1");
}

#[test]
fn a_promotion_of_an_uninspected_signing_state_is_refused() {
    let fixture = fixture("promotion-signing");
    let verified = verify_signing_identity(
        &binding(&fixture.inspection),
        &certificate(&fixture.inspection),
        &fixture.inspection,
        "signing-binding-1",
    )
    .expect("signing verifies");
    let mut record = artifact_record(&fixture.inspection);
    record.signing_state = SigningState::SignedObserved;
    let error = admit_artifact_promotion(&ArtifactPromotion {
        promotion_decision_id: "promotion-1".to_owned(),
        artifact_record: record,
        artifact_set: artifact_set(),
        inspection: fixture.inspection.clone(),
        signing: verified,
    })
    .expect_err("an observed-but-uninspected signature is not promoted");
    assert_eq!(
        error,
        PromotionRefusal::SigningStateNotInspected {
            state: SigningState::SignedObserved
        }
    );
}

#[test]
fn delivery_admission_requires_a_matching_profile_revision_and_promotion() {
    let fixture = fixture("delivery");
    let promoted = promotion(&fixture.inspection, artifact_set());
    let request = request(&fixture.source, &fixture.destination, &fixture.inspection);
    let admission = admit_packaging_profile(&request.packaging_profile).expect("profile");
    let admitted = admit_delivery(&request, &artifact_set(), &admission, &promoted)
        .expect("delivery admitted");
    assert_eq!(admitted.artifact_id(), "artifact-1");
    assert_eq!(admitted.artifact_kind(), ArtifactKind::Apk);
    assert_eq!(admitted.source_revision(), "rev-1");
    assert_eq!(admitted.promotion_decision_id(), "promotion-1");

    let mut wrong_revision = artifact_set();
    wrong_revision.source_revision = "rev-2".to_owned();
    assert!(matches!(
        admit_delivery(&request, &wrong_revision, &admission, &promoted),
        Err(DeliveryRefusal::SourceRevisionMismatch { .. })
    ));

    let mut wrong_profile = artifact_set();
    wrong_profile.required_artifacts = vec!["APK_AND_AAB".to_owned()];
    assert!(matches!(
        admit_delivery(&request, &wrong_profile, &admission, &promoted),
        Err(DeliveryRefusal::PackagingProfileMismatch { .. })
    ));

    let mut unverified = artifact_set();
    unverified.signing_state = SigningState::Configured;
    assert!(matches!(
        admit_delivery(&request, &unverified, &admission, &promoted),
        Err(DeliveryRefusal::SigningNotVerified { .. })
    ));

    let mut delivered = artifact_set();
    delivered.delivery_state = DeliveryState::Delivered;
    assert!(matches!(
        admit_delivery(&request, &delivered, &admission, &promoted),
        Err(DeliveryRefusal::DeliveryNotEligible { .. })
    ));
}

#[test]
fn an_export_admitted_through_delivery_produces_a_verified_record() {
    let fixture = fixture("export-admitted");
    let promoted = promotion(&fixture.inspection, artifact_set());
    let request = request(&fixture.source, &fixture.destination, &fixture.inspection);
    let mut exporter = LocalArtifactExporter::new(&fixture.approved);

    let outcome = exporter
        .export_admitted(&request, &artifact_set(), &promoted)
        .expect("admitted export");
    assert_eq!(outcome.record.export_operation_state, "VERIFIED");
    assert_eq!(
        fs::read(&fixture.destination).expect("destination"),
        apk_payload()
    );
    validate_verified_record(&outcome.record).expect("a complete verified record");
    apk_export_view(&outcome.record).expect("the APK export view");
    request
        .verify_record(&outcome.record)
        .expect("the record matches its request");
    assert!(request.fingerprint_matches(&outcome.record));
    assert_eq!(outcome.record.reconciliation_reference, "");
    let _ = fixture.root;
}

#[test]
fn a_refused_delivery_is_recorded_as_blocked_not_exported() {
    let fixture = fixture("export-refused");
    let promoted = promotion(&fixture.inspection, artifact_set());
    let request = request(&fixture.source, &fixture.destination, &fixture.inspection);
    let mut exporter = LocalArtifactExporter::new(&fixture.approved);
    let mut delivered = artifact_set();
    delivered.delivery_state = DeliveryState::Delivered;

    let outcome = exporter
        .export_admitted(&request, &delivered, &promoted)
        .expect("a refusal is a durable record, not an error");
    assert_eq!(outcome.record.export_operation_state, "BLOCKED");
    assert!(outcome.record.post_copy_check.contains("DELIVERED"));
    assert!(!fixture.destination.exists());
}

#[test]
fn a_verified_record_view_rejects_other_artifact_kinds() {
    let fixture = fixture("view");
    let promoted = promotion(&fixture.inspection, artifact_set());
    let request = request(&fixture.source, &fixture.destination, &fixture.inspection);
    let mut exporter = LocalArtifactExporter::new(&fixture.approved);
    let outcome = exporter
        .export_admitted(&request, &artifact_set(), &promoted)
        .expect("export");

    let mut aab = outcome.record.clone();
    aab.artifact_kind = "AAB".to_owned();
    assert!(matches!(
        apk_export_view(&aab),
        Err(ExportError::NotAnApkExportView {
            field: "artifactKind",
            ..
        })
    ));

    let mut incomplete = outcome.record.clone();
    incomplete.destination_hash.clear();
    assert!(matches!(
        validate_verified_record(&incomplete),
        Err(ExportError::IncompleteVerifiedRecord {
            field: "destinationHash"
        })
    ));
}

#[test]
fn a_record_that_disagrees_with_its_request_is_rejected() {
    let fixture = fixture("record-mismatch");
    let promoted = promotion(&fixture.inspection, artifact_set());
    let request = request(&fixture.source, &fixture.destination, &fixture.inspection);
    let mut exporter = LocalArtifactExporter::new(&fixture.approved);
    let outcome = exporter
        .export_admitted(&request, &artifact_set(), &promoted)
        .expect("export");

    let mut other = request.clone();
    other.source_revision = "rev-2".to_owned();
    assert!(matches!(
        other.verify_record(&outcome.record),
        Err(ExportError::RecordRequestMismatch {
            field: "sourceRevision",
            ..
        })
    ));
    assert!(!other.fingerprint_matches(&outcome.record));
}

#[test]
fn an_unknown_record_requires_reconciliation_evidence() {
    let fixture = fixture("reconciliation-evidence");
    let promoted = promotion(&fixture.inspection, artifact_set());
    let request = request(&fixture.source, &fixture.destination, &fixture.inspection);
    let mut exporter = LocalArtifactExporter::new(&fixture.approved);
    let outcome = exporter
        .export_admitted(&request, &artifact_set(), &promoted)
        .expect("export");
    validate_reconciliation_evidence(&outcome.record).expect("a verified record needs none");

    let mut unknown = outcome.record.clone();
    unknown.export_operation_state = ExportState::Unknown.as_str().to_owned();
    assert!(matches!(
        validate_reconciliation_evidence(&unknown),
        Err(ExportError::MissingReconciliationEvidence {
            field: "reconciliationReference"
        })
    ));
    unknown.reconciliation_reference = "RECON-export-1".to_owned();
    unknown.failure_evidence_id = "EV-EXPORT-1-UNKNOWN".to_owned();
    validate_reconciliation_evidence(&unknown).expect("the mandatory evidence is present");
}

#[test]
fn packaging_profile_admission_is_the_single_declaration_source() {
    let profile = profile(&["APK"]);
    let admission = admit_packaging_profile(&profile).expect("profile");
    assert_eq!(
        admission,
        PackagingAdmission {
            profile_id: "profile-1".to_owned(),
            declares_apk: true,
            declares_aab: false,
        }
    );
}
