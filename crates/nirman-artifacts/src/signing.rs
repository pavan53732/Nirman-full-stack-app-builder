//! Signing identity binding and its verification inputs (build spec §5.7.9,
//! technical architecture §74.3).
//!
//! [`SigningIdentityBinding`] is the canonical immutable binding of
//! nirman-schemas.md §1.5 and [`CertificateInspection`] is the canonical
//! observation of §2.38. A signing request or keystore reference is not proof
//! of signing: [`verify_signing_identity`] accepts a release-signed identity
//! only when the inspection observed the packaged artifact and every identity
//! field agrees with the binding and with the
//! [`AndroidArtifactInspectionRecord`](crate::AndroidArtifactInspectionRecord).
//! The returned [`VerifiedSigningIdentity`] has a private constructor, so a
//! downstream authority can accept only a verification this module performed.

use std::fmt;

use crate::inspect::{AndroidArtifactInspectionRecord, InspectionResult};

/// The canonical `SigningState` values of build spec §5.7.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum SigningState {
    /// The artifact does not require signing.
    NotRequired,
    /// A debug-signed artifact; never a release deliverable.
    UnsignedDebug,
    /// A signing configuration is present.
    Configured,
    /// Signing was authorized by policy.
    Authorized,
    /// A signing operation is running.
    InProgress,
    /// A signature was observed on the artifact.
    SignedObserved,
    /// The observed signature was inspected against its binding.
    Inspected,
    /// Signing failed.
    Failed,
    /// Signing was blocked by policy or identity.
    Blocked,
    /// The signing state is unknown.
    #[default]
    Unknown,
}

impl SigningState {
    /// Every state, in canonical order.
    pub const ALL: [Self; 10] = [
        Self::NotRequired,
        Self::UnsignedDebug,
        Self::Configured,
        Self::Authorized,
        Self::InProgress,
        Self::SignedObserved,
        Self::Inspected,
        Self::Failed,
        Self::Blocked,
        Self::Unknown,
    ];

    /// The canonical token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotRequired => "NOT_REQUIRED",
            Self::UnsignedDebug => "UNSIGNED_DEBUG",
            Self::Configured => "CONFIGURED",
            Self::Authorized => "AUTHORIZED",
            Self::InProgress => "IN_PROGRESS",
            Self::SignedObserved => "SIGNED_OBSERVED",
            Self::Inspected => "INSPECTED",
            Self::Failed => "FAILED",
            Self::Blocked => "BLOCKED",
            Self::Unknown => "UNKNOWN",
        }
    }

    /// Parse a canonical token.
    #[must_use]
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|state| state.as_str() == token.trim())
    }

    /// Whether the state admits release delivery. Only an inspected signature
    /// does; an observed one is not yet a verified identity.
    #[must_use]
    pub const fn is_verified(self) -> bool {
        matches!(self, Self::Inspected)
    }

    /// Whether the state is a terminal failure.
    #[must_use]
    pub const fn is_failure(self) -> bool {
        matches!(self, Self::Failed | Self::Blocked)
    }
}

impl fmt::Display for SigningState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The canonical `result` values of `CertificateInspection` (§2.38).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum CertificateInspectionResult {
    /// The observed certificate agrees with the expected binding.
    Passed,
    /// The observed certificate disagrees with the expected binding.
    Failed,
    /// The inspection could not determine the result.
    #[default]
    Unknown,
}

impl CertificateInspectionResult {
    /// Every result, in canonical order.
    pub const ALL: [Self; 3] = [Self::Passed, Self::Failed, Self::Unknown];

    /// The canonical token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "PASSED",
            Self::Failed => "FAILED",
            Self::Unknown => "UNKNOWN",
        }
    }

    /// Parse a canonical token.
    #[must_use]
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|result| result.as_str() == token.trim())
    }

    /// Whether the inspection passed.
    #[must_use]
    pub const fn is_passed(self) -> bool {
        matches!(self, Self::Passed)
    }
}

impl fmt::Display for CertificateInspectionResult {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The canonical `SigningIdentityBinding` (§1.5, owner build spec §5.7.9).
///
/// The field set and order are exactly the canonical field list. A binding is
/// immutable: it names the artifact hash, application identity, version,
/// certificate, scheme, keystore identity, build variant, policy version, and
/// the inspection evidence that supports it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SigningIdentityBinding {
    /// `artifactHash`: the hash of the artifact this binding signs.
    pub artifact_hash: String,
    /// `applicationId`: the Android application id.
    pub application_id: String,
    /// `versionCode`: the Android version code.
    pub version_code: u32,
    /// `certificateFingerprint`: the expected signing certificate digest.
    pub certificate_fingerprint: String,
    /// `signingScheme`: the expected APK signature scheme.
    pub signing_scheme: String,
    /// `keystoreIdentity`: the keystore identity reference, never key material.
    pub keystore_identity: String,
    /// `buildVariant`: the build variant the binding applies to.
    pub build_variant: String,
    /// `signingPolicyVersion`: the signing policy version in force.
    pub signing_policy_version: String,
    /// `inspectionEvidenceId`: the certificate-inspection evidence.
    pub inspection_evidence_id: String,
}

impl SigningIdentityBinding {
    /// The canonical field names, in canonical order.
    pub const FIELD_NAMES: [&'static str; 9] = [
        "artifactHash",
        "applicationId",
        "versionCode",
        "certificateFingerprint",
        "signingScheme",
        "keystoreIdentity",
        "buildVariant",
        "signingPolicyVersion",
        "inspectionEvidenceId",
    ];

    /// Whether every identity-bearing field is present.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.missing_field().is_none()
    }

    /// The first missing required field, in canonical order.
    #[must_use]
    pub fn missing_field(&self) -> Option<&'static str> {
        let text_fields = [
            ("artifactHash", &self.artifact_hash),
            ("applicationId", &self.application_id),
            ("certificateFingerprint", &self.certificate_fingerprint),
            ("signingScheme", &self.signing_scheme),
            ("keystoreIdentity", &self.keystore_identity),
            ("buildVariant", &self.build_variant),
            ("signingPolicyVersion", &self.signing_policy_version),
            ("inspectionEvidenceId", &self.inspection_evidence_id),
        ];
        text_fields
            .into_iter()
            .find(|(_, value)| value.trim().is_empty())
            .map(|(field, _)| field)
    }
}

/// The canonical `CertificateInspection` (§2.38, owner TA §36.5).
///
/// The field set and order are exactly the canonical field list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CertificateInspection {
    /// `inspectionId`: identity of this inspection.
    pub inspection_id: String,
    /// `artifactId`: the inspected artifact.
    pub artifact_id: String,
    /// `artifactHash`: the inspected artifact's hash.
    pub artifact_hash: String,
    /// `applicationId`: the observed application id.
    pub application_id: String,
    /// `versionCode`: the observed version code.
    pub version_code: u32,
    /// `observedCertificateFingerprint`: the observed certificate digest.
    pub observed_certificate_fingerprint: String,
    /// `signingSchemesObserved`: the signature schemes detected.
    pub signing_schemes_observed: Vec<String>,
    /// `expectedBindingRef`: the binding the inspection compared against.
    pub expected_binding_ref: String,
    /// `result`: the inspection verdict.
    pub result: CertificateInspectionResult,
    /// `inspectedAt`: when the inspection ran.
    pub inspected_at: String,
    /// `evidenceId`: evidence produced by this inspection.
    pub evidence_id: String,
}

impl CertificateInspection {
    /// The canonical field names, in canonical order.
    pub const FIELD_NAMES: [&'static str; 11] = [
        "inspectionId",
        "artifactId",
        "artifactHash",
        "applicationId",
        "versionCode",
        "observedCertificateFingerprint",
        "signingSchemesObserved",
        "expectedBindingRef",
        "result",
        "inspectedAt",
        "evidenceId",
    ];

    /// Whether a signing scheme was observed, case-insensitively.
    #[must_use]
    pub fn observed_scheme(&self, scheme: &str) -> bool {
        let expected = scheme.trim().to_ascii_uppercase();
        self.signing_schemes_observed.iter().any(|observed| {
            let observed = observed.trim().to_ascii_uppercase();
            observed == expected
                || observed
                    .split(['/', ',', '+', '|', ' '])
                    .any(|token| token == expected)
        })
    }
}

/// The canonical `operationState` values of `SigningOperation` (§2.37).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum SigningOperationState {
    /// The operation was requested.
    Requested,
    /// Policy authorized the operation.
    Authorized,
    /// Signing is running.
    InProgress,
    /// The signed artifact was observed.
    Observed,
    /// The operation failed.
    Failed,
    /// The operation was blocked.
    Blocked,
    /// The state is unknown.
    #[default]
    Unknown,
}

impl SigningOperationState {
    /// Every state, in canonical order.
    pub const ALL: [Self; 7] = [
        Self::Requested,
        Self::Authorized,
        Self::InProgress,
        Self::Observed,
        Self::Failed,
        Self::Blocked,
        Self::Unknown,
    ];

    /// The canonical token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Requested => "REQUESTED",
            Self::Authorized => "AUTHORIZED",
            Self::InProgress => "IN_PROGRESS",
            Self::Observed => "OBSERVED",
            Self::Failed => "FAILED",
            Self::Blocked => "BLOCKED",
            Self::Unknown => "UNKNOWN",
        }
    }

    /// Parse a canonical token.
    #[must_use]
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|state| state.as_str() == token.trim())
    }
}

impl fmt::Display for SigningOperationState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The canonical `SigningOperation` (§2.37, owner TA §36.5).
///
/// The field set and order are exactly the canonical field list. A signing
/// operation is a request and an observation trail; it is not itself proof
/// that the packaged artifact carries the requested certificate.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SigningOperation {
    /// `operationId`: identity of this signing operation.
    pub operation_id: String,
    /// `artifactId`: the artifact being signed.
    pub artifact_id: String,
    /// `artifactHashBeforeSigning`: the artifact hash before signing.
    pub artifact_hash_before_signing: String,
    /// `keystoreIdentityReference`: the keystore identity reference.
    pub keystore_identity_reference: String,
    /// `requestedCertificateFingerprint`: the certificate requested.
    pub requested_certificate_fingerprint: String,
    /// `buildVariant`: the build variant.
    pub build_variant: String,
    /// `signingScheme`: the requested signature scheme.
    pub signing_scheme: String,
    /// `policyDecisionId`: the policy decision that admitted it.
    pub policy_decision_id: String,
    /// `operationState`: the operation state.
    pub operation_state: SigningOperationState,
    /// `startedAt`: when the operation started.
    pub started_at: String,
    /// `completedAt`: when the operation ended.
    pub completed_at: String,
    /// `evidenceId`: evidence produced by the operation.
    pub evidence_id: String,
}

impl SigningOperation {
    /// The canonical field names, in canonical order.
    pub const FIELD_NAMES: [&'static str; 12] = [
        "operationId",
        "artifactId",
        "artifactHashBeforeSigning",
        "keystoreIdentityReference",
        "requestedCertificateFingerprint",
        "buildVariant",
        "signingScheme",
        "policyDecisionId",
        "operationState",
        "startedAt",
        "completedAt",
        "evidenceId",
    ];
}

/// The binding reference is the string stored in
/// `ExportVerificationRecord.signingIdentityBindingId` (§2.74).
///
/// The canonical `SigningIdentityBinding` block has no id field of its own, so
/// the reference is supplied by the caller and verified against
/// `CertificateInspection.expectedBindingRef`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedSigningIdentity {
    binding_reference: String,
    artifact_hash: String,
    application_id: String,
    version_code: u32,
    certificate_fingerprint: String,
    signing_scheme: String,
    inspection_evidence_id: String,
}

impl VerifiedSigningIdentity {
    /// The binding reference that was verified.
    #[must_use]
    pub fn binding_reference(&self) -> &str {
        &self.binding_reference
    }

    /// The verified artifact hash.
    #[must_use]
    pub fn artifact_hash(&self) -> &str {
        &self.artifact_hash
    }

    /// The verified application id.
    #[must_use]
    pub fn application_id(&self) -> &str {
        &self.application_id
    }

    /// The verified version code.
    #[must_use]
    pub const fn version_code(&self) -> u32 {
        self.version_code
    }

    /// The verified certificate fingerprint.
    #[must_use]
    pub fn certificate_fingerprint(&self) -> &str {
        &self.certificate_fingerprint
    }

    /// The verified signature scheme.
    #[must_use]
    pub fn signing_scheme(&self) -> &str {
        &self.signing_scheme
    }

    /// The inspection evidence that supports the binding.
    #[must_use]
    pub fn inspection_evidence_id(&self) -> &str {
        &self.inspection_evidence_id
    }
}

/// Why a signing identity could not be verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SigningVerificationError {
    /// A required binding field is empty.
    IncompleteBinding {
        /// The first missing field.
        field: &'static str,
    },
    /// The inspection did not compare against the offered binding.
    BindingReferenceMismatch {
        /// The reference the caller offered.
        expected: String,
        /// The reference the inspection recorded.
        observed: String,
    },
    /// The certificate inspection did not pass.
    InspectionNotPassed {
        /// The recorded result.
        result: CertificateInspectionResult,
    },
    /// The artifact inspection did not pass.
    ArtifactInspectionNotPassed {
        /// The recorded result.
        result: InspectionResult,
    },
    /// Two records name different artifact hashes.
    ArtifactHashMismatch {
        /// What the binding declares.
        expected: String,
        /// What the observation recorded.
        observed: String,
    },
    /// Two records name different application ids.
    ApplicationIdMismatch {
        /// What the binding declares.
        expected: String,
        /// What the observation recorded.
        observed: String,
    },
    /// Two records name different version codes.
    VersionCodeMismatch {
        /// What the binding declares.
        expected: u32,
        /// What the observation recorded.
        observed: u32,
    },
    /// Two records name different certificate fingerprints.
    CertificateFingerprintMismatch {
        /// What the binding declares.
        expected: String,
        /// What the observation recorded.
        observed: String,
    },
    /// The binding's scheme was not observed in the artifact.
    SigningSchemeNotObserved {
        /// The requested scheme.
        scheme: String,
        /// The schemes observed.
        observed: Vec<String>,
    },
    /// The binding's inspection evidence is not the inspection's evidence.
    InspectionEvidenceMismatch {
        /// What the binding declares.
        expected: String,
        /// What the inspection recorded.
        observed: String,
    },
    /// The inspection and the artifact inspection name different artifacts.
    ArtifactIdentityMismatch {
        /// The canonical field name.
        field: &'static str,
        /// What the certificate inspection recorded.
        expected: String,
        /// What the artifact inspection recorded.
        observed: String,
    },
}

impl fmt::Display for SigningVerificationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IncompleteBinding { field } => {
                write!(formatter, "signing identity binding field {field} is empty")
            }
            Self::BindingReferenceMismatch { expected, observed } => write!(
                formatter,
                "certificate inspection compared against {observed:?}, not the offered binding {expected:?}"
            ),
            Self::InspectionNotPassed { result } => {
                write!(formatter, "certificate inspection is {result}")
            }
            Self::ArtifactInspectionNotPassed { result } => {
                write!(formatter, "artifact inspection is {result}")
            }
            Self::ArtifactHashMismatch { expected, observed } => write!(
                formatter,
                "artifact hash mismatch: binding {expected:?}, observed {observed:?}"
            ),
            Self::ApplicationIdMismatch { expected, observed } => write!(
                formatter,
                "application id mismatch: binding {expected:?}, observed {observed:?}"
            ),
            Self::VersionCodeMismatch { expected, observed } => write!(
                formatter,
                "version code mismatch: binding {expected}, observed {observed}"
            ),
            Self::CertificateFingerprintMismatch { expected, observed } => write!(
                formatter,
                "certificate fingerprint mismatch: expected {expected:?}, observed {observed:?}"
            ),
            Self::SigningSchemeNotObserved { scheme, observed } => write!(
                formatter,
                "signing scheme {scheme:?} was not observed; artifact carries {observed:?}"
            ),
            Self::InspectionEvidenceMismatch { expected, observed } => write!(
                formatter,
                "binding inspection evidence {expected:?} is not the inspection evidence {observed:?}"
            ),
            Self::ArtifactIdentityMismatch {
                field,
                expected,
                observed,
            } => write!(
                formatter,
                "certificate inspection and artifact inspection disagree on {field}: {expected:?} vs {observed:?}"
            ),
        }
    }
}

impl std::error::Error for SigningVerificationError {}

/// Verify a signing identity binding against its certificate inspection and
/// the artifact inspection.
///
/// `expected_binding_ref` is the reference stored in
/// `ExportVerificationRecord.signingIdentityBindingId`. Every comparison is an
/// equality check between records the caller supplied; no field is inferred.
///
/// # Errors
///
/// Returns a typed [`SigningVerificationError`] for an incomplete binding, an
/// inspection of different artifact material, a non-passing inspection, a
/// certificate or scheme mismatch, or an evidence mismatch.
pub fn verify_signing_identity(
    binding: &SigningIdentityBinding,
    inspection: &CertificateInspection,
    artifact: &AndroidArtifactInspectionRecord,
    expected_binding_ref: &str,
) -> Result<VerifiedSigningIdentity, SigningVerificationError> {
    if let Some(field) = binding.missing_field() {
        return Err(SigningVerificationError::IncompleteBinding { field });
    }
    if inspection.expected_binding_ref != expected_binding_ref
        || expected_binding_ref.trim().is_empty()
    {
        return Err(SigningVerificationError::BindingReferenceMismatch {
            expected: expected_binding_ref.to_owned(),
            observed: inspection.expected_binding_ref.clone(),
        });
    }
    if !inspection.result.is_passed() {
        return Err(SigningVerificationError::InspectionNotPassed {
            result: inspection.result,
        });
    }
    if artifact.result != InspectionResult::Pass {
        return Err(SigningVerificationError::ArtifactInspectionNotPassed {
            result: artifact.result,
        });
    }
    if inspection.artifact_id != artifact.artifact_id {
        return Err(SigningVerificationError::ArtifactIdentityMismatch {
            field: "artifactId",
            expected: inspection.artifact_id.clone(),
            observed: artifact.artifact_id.clone(),
        });
    }
    if binding.artifact_hash != inspection.artifact_hash {
        return Err(SigningVerificationError::ArtifactHashMismatch {
            expected: binding.artifact_hash.clone(),
            observed: inspection.artifact_hash.clone(),
        });
    }
    if binding.artifact_hash != artifact.artifact_fingerprint {
        return Err(SigningVerificationError::ArtifactHashMismatch {
            expected: binding.artifact_hash.clone(),
            observed: artifact.artifact_fingerprint.clone(),
        });
    }
    if binding.application_id != inspection.application_id {
        return Err(SigningVerificationError::ApplicationIdMismatch {
            expected: binding.application_id.clone(),
            observed: inspection.application_id.clone(),
        });
    }
    if !artifact.package_name.is_empty() && binding.application_id != artifact.package_name {
        return Err(SigningVerificationError::ApplicationIdMismatch {
            expected: binding.application_id.clone(),
            observed: artifact.package_name.clone(),
        });
    }
    if binding.version_code != inspection.version_code {
        return Err(SigningVerificationError::VersionCodeMismatch {
            expected: binding.version_code,
            observed: inspection.version_code,
        });
    }
    if let Some(version_code) = artifact.version_code
        && binding.version_code != version_code
    {
        return Err(SigningVerificationError::VersionCodeMismatch {
            expected: binding.version_code,
            observed: version_code,
        });
    }
    if binding.certificate_fingerprint != inspection.observed_certificate_fingerprint {
        return Err(SigningVerificationError::CertificateFingerprintMismatch {
            expected: binding.certificate_fingerprint.clone(),
            observed: inspection.observed_certificate_fingerprint.clone(),
        });
    }
    if !inspection.observed_scheme(&binding.signing_scheme) {
        return Err(SigningVerificationError::SigningSchemeNotObserved {
            scheme: binding.signing_scheme.clone(),
            observed: inspection.signing_schemes_observed.clone(),
        });
    }
    if binding.inspection_evidence_id != inspection.evidence_id {
        return Err(SigningVerificationError::InspectionEvidenceMismatch {
            expected: binding.inspection_evidence_id.clone(),
            observed: inspection.evidence_id.clone(),
        });
    }

    Ok(VerifiedSigningIdentity {
        binding_reference: expected_binding_ref.to_owned(),
        artifact_hash: binding.artifact_hash.clone(),
        application_id: binding.application_id.clone(),
        version_code: binding.version_code,
        certificate_fingerprint: binding.certificate_fingerprint.clone(),
        signing_scheme: binding.signing_scheme.clone(),
        inspection_evidence_id: binding.inspection_evidence_id.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::{
        CertificateInspection, CertificateInspectionResult, SigningIdentityBinding,
        SigningOperationState, SigningState, verify_signing_identity,
    };
    use crate::inspect::{AndroidArtifactInspectionRecord, InspectionResult};
    use crate::profile::ArtifactKind;

    fn artifact() -> AndroidArtifactInspectionRecord {
        AndroidArtifactInspectionRecord {
            inspection_id: "inspection-1".to_owned(),
            artifact_id: "artifact-1".to_owned(),
            artifact_fingerprint: "sha256-abc".to_owned(),
            artifact_kind: ArtifactKind::Apk,
            package_name: "com.example.app".to_owned(),
            version_code: Some(7),
            result: InspectionResult::Pass,
            evidence_ids: vec!["EV-INSPECT-inspection-1".to_owned()],
            ..AndroidArtifactInspectionRecord::default()
        }
    }

    fn binding() -> SigningIdentityBinding {
        SigningIdentityBinding {
            artifact_hash: "sha256-abc".to_owned(),
            application_id: "com.example.app".to_owned(),
            version_code: 7,
            certificate_fingerprint: "cert-fp".to_owned(),
            signing_scheme: "v2".to_owned(),
            keystore_identity: "keystore-ref".to_owned(),
            build_variant: "release".to_owned(),
            signing_policy_version: "policy-1".to_owned(),
            inspection_evidence_id: "EV-CERT-inspection-1".to_owned(),
        }
    }

    fn inspection() -> CertificateInspection {
        CertificateInspection {
            inspection_id: "inspection-1".to_owned(),
            artifact_id: "artifact-1".to_owned(),
            artifact_hash: "sha256-abc".to_owned(),
            application_id: "com.example.app".to_owned(),
            version_code: 7,
            observed_certificate_fingerprint: "cert-fp".to_owned(),
            signing_schemes_observed: vec!["v1".to_owned(), "v2".to_owned()],
            expected_binding_ref: "signing-binding-1".to_owned(),
            result: CertificateInspectionResult::Passed,
            inspected_at: "2026-01-01T00:00:00Z".to_owned(),
            evidence_id: "EV-CERT-inspection-1".to_owned(),
        }
    }

    #[test]
    fn canonical_tokens_round_trip() {
        for state in SigningState::ALL {
            assert_eq!(SigningState::parse(state.as_str()), Some(state));
        }
        for result in CertificateInspectionResult::ALL {
            assert_eq!(
                CertificateInspectionResult::parse(result.as_str()),
                Some(result)
            );
        }
        for state in SigningOperationState::ALL {
            assert_eq!(SigningOperationState::parse(state.as_str()), Some(state));
        }
        assert_eq!(SigningState::parse("inspected"), None);
        assert!(SigningState::Inspected.is_verified());
        assert!(!SigningState::SignedObserved.is_verified());
    }

    #[test]
    fn a_consistent_binding_verifies() {
        let verified =
            verify_signing_identity(&binding(), &inspection(), &artifact(), "signing-binding-1")
                .expect("consistent records verify");
        assert_eq!(verified.binding_reference(), "signing-binding-1");
        assert_eq!(verified.artifact_hash(), "sha256-abc");
        assert_eq!(verified.version_code(), 7);
        assert_eq!(verified.signing_scheme(), "v2");
    }

    #[test]
    fn binding_reference_must_match_the_inspection() {
        let error =
            verify_signing_identity(&binding(), &inspection(), &artifact(), "signing-binding-2")
                .expect_err("a different binding reference is refused");
        assert!(matches!(
            error,
            super::SigningVerificationError::BindingReferenceMismatch { .. }
        ));
    }

    fn assert_refused(
        mutate: impl Fn(
            &mut SigningIdentityBinding,
            &mut CertificateInspection,
            &mut AndroidArtifactInspectionRecord,
        ),
    ) {
        let mut binding = binding();
        let mut inspection = inspection();
        let mut artifact = artifact();
        mutate(&mut binding, &mut inspection, &mut artifact);
        assert!(
            verify_signing_identity(&binding, &inspection, &artifact, "signing-binding-1").is_err()
        );
    }

    #[test]
    fn every_identity_disagreement_is_refused() {
        assert_refused(|binding, inspection, artifact| {
            inspection.artifact_hash = "other".to_owned();
            artifact.artifact_fingerprint = "other".to_owned();
            binding.artifact_hash = "different".to_owned();
        });
        assert_refused(|binding, _, _| {
            binding.application_id = "com.other".to_owned();
        });
        assert_refused(|binding, _, _| {
            binding.version_code = 8;
        });
        assert_refused(|binding, _, _| {
            binding.certificate_fingerprint = "other-fp".to_owned();
        });
        assert_refused(|binding, _, _| {
            binding.signing_scheme = "v3".to_owned();
        });
        assert_refused(|binding, _, _| {
            binding.inspection_evidence_id = "EV-OTHER".to_owned();
        });
    }

    #[test]
    fn a_non_passing_inspection_is_refused() {
        let mut inspection = inspection();
        inspection.result = CertificateInspectionResult::Failed;
        assert!(matches!(
            verify_signing_identity(&binding(), &inspection, &artifact(), "signing-binding-1"),
            Err(super::SigningVerificationError::InspectionNotPassed { .. })
        ));
    }

    #[test]
    fn an_incomplete_binding_is_refused() {
        let mut binding = binding();
        binding.keystore_identity.clear();
        assert!(matches!(
            verify_signing_identity(&binding, &inspection(), &artifact(), "signing-binding-1"),
            Err(super::SigningVerificationError::IncompleteBinding {
                field: "keystoreIdentity"
            })
        ));
    }
}
