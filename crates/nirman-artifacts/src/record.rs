//! The export request, the durable `ExportVerificationRecord` construction,
//! and deterministic request fingerprinting.
//!
//! The record type itself is the canonical one from `nirman-domain`
//! (nirman-schemas.md §2.74); this module only fills it. There is no second
//! export record type.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use nirman_domain::{ExportVerificationRecord, PackagingProfile};

use crate::error::ExportError;
use crate::hash::content_hash_text;
use crate::inspect::AndroidArtifactInspectionRecord;
use crate::profile::{ArtifactKind, DeploymentDelivery, DestinationKind, PackagingAdmission};
use crate::state::ExportState;

/// A request to export a verified artifact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportRequest {
    /// Identity of this durable export.
    pub export_id: String,
    /// Identity of the artifact being exported.
    pub artifact_id: String,
    /// The artifact kind.
    pub artifact_kind: ArtifactKind,
    /// The immutable packaging profile that admits the artifact.
    pub packaging_profile: PackagingProfile,
    /// The built artifact to copy.
    pub source_path: PathBuf,
    /// The approved destination file.
    pub destination_path: PathBuf,
    /// The destination class.
    pub destination_kind: DestinationKind,
    /// The hash the build/artifact authority recorded for the verified
    /// artifact. A source whose bytes differ is not the verified artifact.
    pub declared_source_hash: String,
    /// The source revision the artifact was built from.
    pub source_revision: String,
    /// The checkpoint the artifact is bound to.
    pub checkpoint_id: String,
    /// The policy decision that admitted the operation.
    pub policy_decision_id: String,
    /// The signing identity binding.
    pub signing_identity_binding_id: String,
    /// The validation decision.
    pub validation_decision_id: String,
    /// The promotion decision.
    pub promotion_decision_id: String,
    /// The caller's idempotency key.
    pub idempotency_key: String,
    /// The mandatory artifact inspection (build spec §78.1). A deployment
    /// export is admitted only when this record is `PASS` and is bound to the
    /// requested artifact, kind, and source bytes.
    pub inspection: Option<AndroidArtifactInspectionRecord>,
}

impl ExportRequest {
    /// A request with empty admission references, ready to be filled in.
    #[must_use]
    pub fn new(
        export_id: impl Into<String>,
        artifact_id: impl Into<String>,
        artifact_kind: ArtifactKind,
        packaging_profile: PackagingProfile,
        source_path: impl Into<PathBuf>,
        destination_path: impl Into<PathBuf>,
        idempotency_key: impl Into<String>,
    ) -> Self {
        Self {
            export_id: export_id.into(),
            artifact_id: artifact_id.into(),
            artifact_kind,
            packaging_profile,
            source_path: source_path.into(),
            destination_path: destination_path.into(),
            destination_kind: DestinationKind::LocalWindowsFilesystem,
            declared_source_hash: String::new(),
            source_revision: String::new(),
            checkpoint_id: String::new(),
            policy_decision_id: String::new(),
            signing_identity_binding_id: String::new(),
            validation_decision_id: String::new(),
            promotion_decision_id: String::new(),
            idempotency_key: idempotency_key.into(),
            inspection: None,
        }
    }

    /// The deterministic fingerprint of this request.
    ///
    /// It covers every field that changes what the export would do, in a
    /// fixed order, with the profile's artifact tokens sorted. The idempotency
    /// key is excluded: it identifies the request, while the fingerprint says
    /// whether a repeated key describes the same request.
    #[must_use]
    pub fn fingerprint(&self) -> String {
        let artifacts = self
            .packaging_profile
            .required_artifacts
            .iter()
            .map(|value| value.trim().to_ascii_uppercase())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .join(",");
        let (inspection_id, inspection_result, inspection_fingerprint) =
            self.inspection.as_ref().map_or(("", "", ""), |inspection| {
                (
                    inspection.inspection_id.as_str(),
                    inspection.result.as_str(),
                    inspection.artifact_fingerprint.as_str(),
                )
            });
        let material = format!(
            "exportId={}\nartifactId={}\nartifactKind={}\npackagingProfileId={}\nrequiredArtifacts={}\nsource={}\ndeclaredSourceHash={}\ndestination={}\ndestinationKind={}\nsourceRevision={}\ncheckpoint={}\npolicyDecision={}\nsigningBinding={}\nvalidationDecision={}\npromotionDecision={}\ninspectionId={inspection_id}\ninspectionResult={inspection_result}\ninspectionFingerprint={inspection_fingerprint}",
            self.export_id,
            self.artifact_id,
            self.artifact_kind.as_str(),
            self.packaging_profile.profile_id,
            artifacts,
            self.source_path.display(),
            self.declared_source_hash,
            self.destination_path.display(),
            self.destination_kind.as_str(),
            self.source_revision,
            self.checkpoint_id,
            self.policy_decision_id,
            self.signing_identity_binding_id,
            self.validation_decision_id,
            self.promotion_decision_id,
        );
        content_hash_text(&material)
    }
}

/// The result of an export or reconciliation call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportOutcome {
    /// The durable record after the call.
    pub record: ExportVerificationRecord,
    /// Whether the call returned a previously recorded result instead of
    /// doing new work.
    pub replayed: bool,
}

/// Read the typed state of a durable record.
///
/// # Errors
///
/// Returns [`ExportError::InvalidStateToken`] when the record carries a token
/// outside the canonical state set.
pub fn record_state(record: &ExportVerificationRecord) -> Result<ExportState, ExportError> {
    ExportState::parse(&record.export_operation_state).ok_or_else(|| {
        ExportError::InvalidStateToken {
            token: record.export_operation_state.clone(),
        }
    })
}

impl ExportRequest {
    /// Whether the durable record was produced by this exact request.
    ///
    /// A record is the same request only when its request fingerprint (which
    /// excludes the idempotency key) and its idempotency key both agree.
    #[must_use]
    pub fn fingerprint_matches(&self, record: &ExportVerificationRecord) -> bool {
        record.request_fingerprint == self.fingerprint()
            && record.idempotency_key == self.idempotency_key
    }

    /// Verify a durable record against this request, field by field.
    ///
    /// This is the read-back check for the command boundary: the record must
    /// carry the request's identity, profile, artifact, revision, checkpoint,
    /// policy, signing, validation, promotion, delivery, destination, and
    /// recomputed fingerprint.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError::UnknownPackagingProfile`] for a malformed profile
    /// and [`ExportError::RecordRequestMismatch`] for the first field that
    /// disagrees.
    pub fn verify_record(&self, record: &ExportVerificationRecord) -> Result<(), ExportError> {
        let admission = crate::profile::admit_packaging_profile(&self.packaging_profile)?;
        let comparisons = [
            ("exportId", self.export_id.clone(), record.export_id.clone()),
            (
                "artifactId",
                self.artifact_id.clone(),
                record.artifact_id.clone(),
            ),
            (
                "artifactKind",
                self.artifact_kind.as_str().to_owned(),
                record.artifact_kind.clone(),
            ),
            (
                "packagingProfileId",
                admission.profile_id.clone(),
                record.packaging_profile_id.clone(),
            ),
            (
                "sourceRevision",
                self.source_revision.clone(),
                record.source_revision.clone(),
            ),
            (
                "checkpointId",
                self.checkpoint_id.clone(),
                record.checkpoint_id.clone(),
            ),
            (
                "policyDecisionId",
                self.policy_decision_id.clone(),
                record.policy_decision_id.clone(),
            ),
            (
                "signingIdentityBindingId",
                self.signing_identity_binding_id.clone(),
                record.signing_identity_binding_id.clone(),
            ),
            (
                "validationDecisionId",
                self.validation_decision_id.clone(),
                record.validation_decision_id.clone(),
            ),
            (
                "promotionDecisionId",
                self.promotion_decision_id.clone(),
                record.promotion_decision_id.clone(),
            ),
            (
                "idempotencyKey",
                self.idempotency_key.clone(),
                record.idempotency_key.clone(),
            ),
            (
                "requestFingerprint",
                self.fingerprint(),
                record.request_fingerprint.clone(),
            ),
            (
                "destinationKind",
                self.destination_kind.as_str().to_owned(),
                record.destination_kind.clone(),
            ),
            (
                "deploymentDelivery",
                admission
                    .deployment_delivery(self.artifact_kind)
                    .as_str()
                    .to_owned(),
                record.deployment_delivery.clone(),
            ),
        ];
        for (field, expected, observed) in comparisons {
            if expected != observed {
                return Err(ExportError::RecordRequestMismatch {
                    field,
                    expected,
                    observed,
                });
            }
        }
        Ok(())
    }
}

/// The `APKExportRecord` view of a durable export record (TA §74.3).
///
/// `APKExportRecord` is not a registered schema and carries no field of its
/// own: it is the `ExportVerificationRecord` read as an APK deployment. This
/// returns the same record only when it actually is one.
///
/// # Errors
///
/// Returns [`ExportError::NotAnApkExportView`] when the artifact kind,
/// deployment delivery, or destination kind is not the APK deployment value.
pub fn apk_export_view(
    record: &ExportVerificationRecord,
) -> Result<&ExportVerificationRecord, ExportError> {
    for (field, expected, observed) in [
        ("artifactKind", "APK", record.artifact_kind.as_str()),
        (
            "deploymentDelivery",
            "REQUIRED_APK",
            record.deployment_delivery.as_str(),
        ),
        (
            "destinationKind",
            "LOCAL_WINDOWS_FILESYSTEM",
            record.destination_kind.as_str(),
        ),
    ] {
        if expected != observed {
            return Err(ExportError::NotAnApkExportView {
                field,
                observed: observed.to_owned(),
            });
        }
    }
    Ok(record)
}

/// Validate that a record is a complete `VERIFIED` export.
///
/// A `VERIFIED` record must carry both hashes, both file identities, the
/// post-copy check, a non-zero byte count, its evidence identity, and its
/// verification timestamp (BS §78.2, §78.3).
///
/// # Errors
///
/// Returns [`ExportError::RecordStateMismatch`] when the record is not
/// `VERIFIED` and [`ExportError::IncompleteVerifiedRecord`] for the first
/// required field that is empty.
pub fn validate_verified_record(record: &ExportVerificationRecord) -> Result<(), ExportError> {
    let state = record_state(record)?;
    if state != ExportState::Verified {
        return Err(ExportError::RecordStateMismatch {
            expected: ExportState::Verified,
            observed: state,
        });
    }
    for (field, value) in [
        ("sourceArtifactHash", &record.source_artifact_hash),
        ("destinationHash", &record.destination_hash),
        ("sourceFileIdentity", &record.source_file_identity),
        ("destinationFileIdentity", &record.destination_file_identity),
        ("postCopyCheck", &record.post_copy_check),
        ("evidenceId", &record.evidence_id),
        ("verifiedAt", &record.verified_at),
    ] {
        if value.trim().is_empty() {
            return Err(ExportError::IncompleteVerifiedRecord { field });
        }
    }
    if record.byte_count == 0 {
        return Err(ExportError::IncompleteVerifiedRecord { field: "byteCount" });
    }
    Ok(())
}

/// Validate the mandatory reconciliation evidence of an `UNKNOWN` or
/// `RECONCILING` record (TA §83.2).
///
/// `reconciliationReference` and `failureEvidenceId` are mandatory on that
/// path, and the corresponding inspection evidence must resolve it before any
/// retry.
///
/// # Errors
///
/// Returns [`ExportError::InvalidStateToken`] for an unknown state and
/// [`ExportError::MissingReconciliationEvidence`] for the first empty field.
pub fn validate_reconciliation_evidence(
    record: &ExportVerificationRecord,
) -> Result<(), ExportError> {
    let state = record_state(record)?;
    if !state.is_reconciliation_path() {
        return Ok(());
    }
    for (field, value) in [
        ("reconciliationReference", &record.reconciliation_reference),
        ("failureEvidenceId", &record.failure_evidence_id),
    ] {
        if value.trim().is_empty() {
            return Err(ExportError::MissingReconciliationEvidence { field });
        }
    }
    Ok(())
}

/// A stable identity string for a file: canonical path plus byte length.
#[must_use]
pub fn file_identity(path: &Path, byte_count: u64) -> String {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    format!("{}|len={byte_count}", canonical.display())
}

/// The current UTC time as an RFC 3339 timestamp with second precision.
#[must_use]
pub fn now_rfc3339() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    format_rfc3339(seconds)
}

/// Format seconds since the Unix epoch as `YYYY-MM-DDTHH:MM:SSZ`.
#[must_use]
pub fn format_rfc3339(epoch_seconds: u64) -> String {
    let days = i64::try_from(epoch_seconds / 86_400).unwrap_or(i64::MAX);
    let seconds_of_day = epoch_seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3_600;
    let minute = (seconds_of_day % 3_600) / 60;
    let second = seconds_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Howard Hinnant's days-to-civil algorithm, with day 0 = 1970-01-01.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = u32::try_from(day_of_year - (153 * month_prime + 2) / 5 + 1).unwrap_or(1);
    let month = u32::try_from(if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    })
    .unwrap_or(1);
    let year = if month <= 2 { year + 1 } else { year };
    (year, month, day)
}

/// Build the durable record for a request, in `REQUESTED`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn base_record(
    request: &ExportRequest,
    admission: &PackagingAdmission,
    fingerprint: &str,
    destination_reference: &str,
    source_hash: &str,
    source_identity: &str,
    byte_count: u32,
) -> ExportVerificationRecord {
    ExportVerificationRecord {
        export_id: request.export_id.clone(),
        artifact_id: request.artifact_id.clone(),
        source_path_reference: request.source_path.display().to_string(),
        destination_path_reference: destination_reference.to_owned(),
        source_artifact_hash: source_hash.to_owned(),
        destination_hash: String::new(),
        byte_count,
        destination_file_identity: String::new(),
        export_operation_state: ExportState::Requested.as_str().to_owned(),
        post_copy_check: String::new(),
        policy_decision_id: request.policy_decision_id.clone(),
        packaging_profile_id: admission.profile_id.clone(),
        artifact_kind: request.artifact_kind.as_str().to_owned(),
        source_revision: request.source_revision.clone(),
        checkpoint_id: request.checkpoint_id.clone(),
        source_file_identity: source_identity.to_owned(),
        request_fingerprint: fingerprint.to_owned(),
        idempotency_key: request.idempotency_key.clone(),
        signing_identity_binding_id: request.signing_identity_binding_id.clone(),
        validation_decision_id: request.validation_decision_id.clone(),
        promotion_decision_id: request.promotion_decision_id.clone(),
        reconciliation_reference: String::new(),
        failure_evidence_id: String::new(),
        deployment_delivery: admission
            .deployment_delivery(request.artifact_kind)
            .as_str()
            .to_owned(),
        destination_kind: request.destination_kind.as_str().to_owned(),
        evidence_id: String::new(),
        verified_at: String::new(),
    }
}

/// Build a record for a request that never got past admission.
pub(crate) fn blocked_record(
    request: &ExportRequest,
    admission: Option<&PackagingAdmission>,
    fingerprint: &str,
    destination_reference: &str,
    reason: &str,
) -> Result<ExportVerificationRecord, ExportError> {
    let delivery = admission.map_or_else(
        || match request.artifact_kind {
            ArtifactKind::Apk => DeploymentDelivery::RequiredApk,
            ArtifactKind::Aab => DeploymentDelivery::DeclaredAabOptional,
            ArtifactKind::Source => DeploymentDelivery::SourceAccessOnly,
        },
        |admission| admission.deployment_delivery(request.artifact_kind),
    );
    let mut record = ExportVerificationRecord {
        export_id: request.export_id.clone(),
        artifact_id: request.artifact_id.clone(),
        source_path_reference: request.source_path.display().to_string(),
        destination_path_reference: destination_reference.to_owned(),
        source_artifact_hash: request.declared_source_hash.clone(),
        destination_hash: String::new(),
        byte_count: 0,
        destination_file_identity: String::new(),
        export_operation_state: ExportState::Requested.as_str().to_owned(),
        post_copy_check: reason.to_owned(),
        policy_decision_id: request.policy_decision_id.clone(),
        packaging_profile_id: request.packaging_profile.profile_id.clone(),
        artifact_kind: request.artifact_kind.as_str().to_owned(),
        source_revision: request.source_revision.clone(),
        checkpoint_id: request.checkpoint_id.clone(),
        source_file_identity: String::new(),
        request_fingerprint: fingerprint.to_owned(),
        idempotency_key: request.idempotency_key.clone(),
        signing_identity_binding_id: request.signing_identity_binding_id.clone(),
        validation_decision_id: request.validation_decision_id.clone(),
        promotion_decision_id: request.promotion_decision_id.clone(),
        reconciliation_reference: String::new(),
        failure_evidence_id: String::new(),
        deployment_delivery: delivery.as_str().to_owned(),
        destination_kind: request.destination_kind.as_str().to_owned(),
        evidence_id: String::new(),
        verified_at: String::new(),
    };
    // REQUESTED -> BLOCKED is the exact admission-failure edge of BS §78.2.
    record.export_operation_state = ExportState::Requested
        .transition(ExportState::Blocked)?
        .as_str()
        .to_owned();
    record.failure_evidence_id = format!("EV-EXPORT-{}-ADMISSION", request.export_id);
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::format_rfc3339;

    #[test]
    fn formats_known_instants() {
        assert_eq!(format_rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_rfc3339(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(format_rfc3339(1_735_689_600), "2025-01-01T00:00:00Z");
        assert_eq!(format_rfc3339(951_782_400), "2000-02-29T00:00:00Z");
    }
}
