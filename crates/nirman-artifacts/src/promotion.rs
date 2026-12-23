//! Artifact promotion admission (technical architecture §44.1, §58.16 rule 6).
//!
//! Only `ArtifactAuthority` promotes APK output. The canonical promotion
//! reference is `ExportVerificationRecord.promotionDecisionId`
//! (nirman-schemas.md §2.74); the canonical artifact records involved are
//! `ArtifactRecord` (build spec §33.1), `ArtifactSet` (§2.31), and
//! `AndroidArtifactInspectionRecord` (§2.133), plus a verified signing
//! identity. [`admit_artifact_promotion`] returns a [`PromotedArtifact`] token
//! whose constructor is private, so a delivery or export cannot claim a
//! promotion that this gate did not admit.
//!
//! `ArtifactPromotion` is the admission input aggregate, not a registered
//! schema: it introduces no field of its own and is never persisted in place
//! of the canonical records it borrows from.

use std::fmt;

use crate::delivery::{ArtifactRecord, ArtifactSet};
use crate::inspect::{AndroidArtifactInspectionRecord, InspectionResult};
use crate::signing::{SigningState, VerifiedSigningIdentity};

/// The canonical records `ArtifactAuthority` evaluates before promotion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactPromotion {
    /// `promotionDecisionId` of `ExportVerificationRecord` (§2.74).
    pub promotion_decision_id: String,
    /// The artifact record being promoted (build spec §33.1).
    pub artifact_record: ArtifactRecord,
    /// The artifact set that owns it (§2.31).
    pub artifact_set: ArtifactSet,
    /// The authoritative inspection record (§2.133).
    pub inspection: AndroidArtifactInspectionRecord,
    /// The verified signing identity (§1.5, §2.38).
    pub signing: VerifiedSigningIdentity,
}

/// Why a promotion was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromotionRefusal {
    /// The canonical promotion reference is empty.
    MissingPromotionDecision,
    /// The artifact record is missing a field its prose contract names.
    IncompleteArtifactRecord {
        /// The first missing field.
        field: &'static str,
    },
    /// The artifact set does not own the artifact record.
    ArtifactRecordNotInSet {
        /// The artifact record.
        artifact_id: String,
    },
    /// The artifact record and the inspection disagree.
    ArtifactRecordMismatch {
        /// The canonical field name.
        field: &'static str,
        /// What the artifact record carries.
        expected: String,
        /// What the inspection carries.
        observed: String,
    },
    /// The artifact record and the artifact set name different revisions.
    SourceRevisionMismatch {
        /// The artifact record's revision.
        expected: String,
        /// The artifact set's revision.
        observed: String,
    },
    /// The artifact record's signing state is not an inspected identity.
    SigningStateNotInspected {
        /// The recorded state.
        state: SigningState,
    },
    /// The authoritative inspection did not pass.
    InspectionNotPassed {
        /// The recorded result.
        result: InspectionResult,
    },
    /// The verified signing identity is for different artifact bytes.
    SigningArtifactMismatch {
        /// The artifact record's checksum.
        expected: String,
        /// The verified signing artifact hash.
        observed: String,
    },
}

impl fmt::Display for PromotionRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingPromotionDecision => formatter.write_str("promotionDecisionId is empty"),
            Self::IncompleteArtifactRecord { field } => {
                write!(formatter, "artifact record field {field} is empty")
            }
            Self::ArtifactRecordNotInSet { artifact_id } => write!(
                formatter,
                "artifact record {artifact_id:?} is not in the artifact set"
            ),
            Self::ArtifactRecordMismatch {
                field,
                expected,
                observed,
            } => write!(
                formatter,
                "artifact record and inspection disagree on {field}: {expected:?} vs {observed:?}"
            ),
            Self::SourceRevisionMismatch { expected, observed } => write!(
                formatter,
                "artifact record is revision {expected:?}, artifact set {observed:?}"
            ),
            Self::SigningStateNotInspected { state } => {
                write!(
                    formatter,
                    "artifact signing state is {state}, not INSPECTED"
                )
            }
            Self::InspectionNotPassed { result } => {
                write!(formatter, "artifact inspection is {result}")
            }
            Self::SigningArtifactMismatch { expected, observed } => write!(
                formatter,
                "signing identity verifies {observed:?}, artifact record is {expected:?}"
            ),
        }
    }
}

impl std::error::Error for PromotionRefusal {}

/// Proof that `ArtifactAuthority` admitted one artifact promotion.
///
/// The token has no public constructor: it can only be produced by
/// [`admit_artifact_promotion`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromotedArtifact {
    promotion_decision_id: String,
    artifact_id: String,
    artifact_fingerprint: String,
    source_revision: String,
    required_artifacts: Vec<String>,
    signing_binding_reference: String,
}

impl PromotedArtifact {
    /// The canonical promotion reference.
    #[must_use]
    pub fn promotion_decision_id(&self) -> &str {
        &self.promotion_decision_id
    }

    /// The promoted artifact.
    #[must_use]
    pub fn artifact_id(&self) -> &str {
        &self.artifact_id
    }

    /// The promoted artifact's checksum.
    #[must_use]
    pub fn artifact_fingerprint(&self) -> &str {
        &self.artifact_fingerprint
    }

    /// The source revision the promotion is bound to.
    #[must_use]
    pub fn source_revision(&self) -> &str {
        &self.source_revision
    }

    /// The packaging artifacts the owning set declared.
    #[must_use]
    pub fn required_artifacts(&self) -> &[String] {
        &self.required_artifacts
    }

    /// The verified signing binding reference.
    #[must_use]
    pub fn signing_binding_reference(&self) -> &str {
        &self.signing_binding_reference
    }
}

/// Admit one artifact promotion from the canonical records.
///
/// # Errors
///
/// Returns a typed [`PromotionRefusal`] when the promotion reference is
/// missing, the artifact record is incomplete or not owned by the set, the
/// record disagrees with the inspection on artifact identity or bytes, the
/// revisions differ, the signing state is not an inspected identity, the
/// inspection did not pass, or the verified signing identity covers different
/// bytes.
pub fn admit_artifact_promotion(
    candidate: &ArtifactPromotion,
) -> Result<PromotedArtifact, PromotionRefusal> {
    if candidate.promotion_decision_id.trim().is_empty() {
        return Err(PromotionRefusal::MissingPromotionDecision);
    }
    let record = &candidate.artifact_record;
    if !record.is_complete() {
        let field = if record.artifact_id.trim().is_empty() {
            "artifactId"
        } else if record.checksum.trim().is_empty() {
            "checksum"
        } else if record.build_profile.trim().is_empty() {
            "buildProfile"
        } else {
            "sourceRevision"
        };
        return Err(PromotionRefusal::IncompleteArtifactRecord { field });
    }
    if !candidate
        .artifact_set
        .contains_artifact(&record.artifact_id)
    {
        return Err(PromotionRefusal::ArtifactRecordNotInSet {
            artifact_id: record.artifact_id.clone(),
        });
    }
    if record.artifact_id != candidate.inspection.artifact_id {
        return Err(PromotionRefusal::ArtifactRecordMismatch {
            field: "artifactId",
            expected: record.artifact_id.clone(),
            observed: candidate.inspection.artifact_id.clone(),
        });
    }
    if record.checksum != candidate.inspection.artifact_fingerprint {
        return Err(PromotionRefusal::ArtifactRecordMismatch {
            field: "checksum",
            expected: record.checksum.clone(),
            observed: candidate.inspection.artifact_fingerprint.clone(),
        });
    }
    if record.artifact_kind != candidate.inspection.artifact_kind {
        return Err(PromotionRefusal::ArtifactRecordMismatch {
            field: "artifactKind",
            expected: record.artifact_kind.as_str().to_owned(),
            observed: candidate.inspection.artifact_kind.as_str().to_owned(),
        });
    }
    if record.source_revision != candidate.artifact_set.source_revision {
        return Err(PromotionRefusal::SourceRevisionMismatch {
            expected: record.source_revision.clone(),
            observed: candidate.artifact_set.source_revision.clone(),
        });
    }
    if !record.signing_state.is_verified() {
        return Err(PromotionRefusal::SigningStateNotInspected {
            state: record.signing_state,
        });
    }
    if candidate.inspection.result != InspectionResult::Pass {
        return Err(PromotionRefusal::InspectionNotPassed {
            result: candidate.inspection.result,
        });
    }
    if candidate.signing.artifact_hash() != record.checksum {
        return Err(PromotionRefusal::SigningArtifactMismatch {
            expected: record.checksum.clone(),
            observed: candidate.signing.artifact_hash().to_owned(),
        });
    }

    Ok(PromotedArtifact {
        promotion_decision_id: candidate.promotion_decision_id.clone(),
        artifact_id: record.artifact_id.clone(),
        artifact_fingerprint: record.checksum.clone(),
        source_revision: record.source_revision.clone(),
        required_artifacts: candidate.artifact_set.required_artifacts.clone(),
        signing_binding_reference: candidate.signing.binding_reference().to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{ArtifactPromotion, PromotionRefusal, admit_artifact_promotion};
    use crate::delivery::{ArtifactRecord, ArtifactSet};
    use crate::inspect::{AndroidArtifactInspectionRecord, InspectionResult};
    use crate::profile::ArtifactKind;
    use crate::signing::{
        CertificateInspection, CertificateInspectionResult, SigningIdentityBinding, SigningState,
        verify_signing_identity,
    };

    fn inspection() -> AndroidArtifactInspectionRecord {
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

    fn signing() -> crate::signing::VerifiedSigningIdentity {
        let binding = SigningIdentityBinding {
            artifact_hash: "sha256-abc".to_owned(),
            application_id: "com.example.app".to_owned(),
            version_code: 7,
            certificate_fingerprint: "cert-fp".to_owned(),
            signing_scheme: "v2".to_owned(),
            keystore_identity: "keystore-ref".to_owned(),
            build_variant: "release".to_owned(),
            signing_policy_version: "policy-1".to_owned(),
            inspection_evidence_id: "EV-CERT-inspection-1".to_owned(),
        };
        let certificate = CertificateInspection {
            inspection_id: "inspection-1".to_owned(),
            artifact_id: "artifact-1".to_owned(),
            artifact_hash: "sha256-abc".to_owned(),
            application_id: "com.example.app".to_owned(),
            version_code: 7,
            observed_certificate_fingerprint: "cert-fp".to_owned(),
            signing_schemes_observed: vec!["v2".to_owned()],
            expected_binding_ref: "signing-binding-1".to_owned(),
            result: CertificateInspectionResult::Passed,
            inspected_at: "2026-01-01T00:00:00Z".to_owned(),
            evidence_id: "EV-CERT-inspection-1".to_owned(),
        };
        verify_signing_identity(&binding, &certificate, &inspection(), "signing-binding-1")
            .expect("consistent signing records verify")
    }

    fn promotion() -> ArtifactPromotion {
        ArtifactPromotion {
            promotion_decision_id: "promotion-1".to_owned(),
            artifact_record: ArtifactRecord {
                artifact_id: "artifact-1".to_owned(),
                artifact_kind: ArtifactKind::Apk,
                metadata: BTreeMap::new(),
                checksum: "sha256-abc".to_owned(),
                build_profile: "release".to_owned(),
                signing_state: SigningState::Inspected,
                scans: Vec::new(),
                source_revision: "rev-1".to_owned(),
            },
            artifact_set: ArtifactSet {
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
                delivery_state: crate::delivery::DeliveryState::Eligible,
            },
            inspection: inspection(),
            signing: signing(),
        }
    }

    #[test]
    fn a_consistent_candidate_promotes() {
        let promoted = admit_artifact_promotion(&promotion()).expect("promotion admitted");
        assert_eq!(promoted.promotion_decision_id(), "promotion-1");
        assert_eq!(promoted.artifact_id(), "artifact-1");
        assert_eq!(promoted.artifact_fingerprint(), "sha256-abc");
        assert_eq!(promoted.source_revision(), "rev-1");
        assert_eq!(promoted.required_artifacts(), ["APK".to_owned()]);
        assert_eq!(promoted.signing_binding_reference(), "signing-binding-1");
    }

    #[test]
    fn a_missing_decision_is_refused() {
        let mut candidate = promotion();
        candidate.promotion_decision_id.clear();
        assert_eq!(
            admit_artifact_promotion(&candidate),
            Err(PromotionRefusal::MissingPromotionDecision)
        );
    }

    #[test]
    fn a_set_that_does_not_own_the_record_is_refused() {
        let mut candidate = promotion();
        candidate.artifact_set.artifact_record_ids.clear();
        assert_eq!(
            admit_artifact_promotion(&candidate),
            Err(PromotionRefusal::ArtifactRecordNotInSet {
                artifact_id: "artifact-1".to_owned()
            })
        );
    }

    #[test]
    fn a_revision_disagreement_is_refused() {
        let mut candidate = promotion();
        candidate.artifact_set.source_revision = "rev-2".to_owned();
        assert!(matches!(
            admit_artifact_promotion(&candidate),
            Err(PromotionRefusal::SourceRevisionMismatch { .. })
        ));
    }

    #[test]
    fn an_uninspected_signing_state_is_refused() {
        let mut candidate = promotion();
        candidate.artifact_record.signing_state = SigningState::SignedObserved;
        assert!(matches!(
            admit_artifact_promotion(&candidate),
            Err(PromotionRefusal::SigningStateNotInspected { .. })
        ));
    }

    #[test]
    fn a_failed_inspection_is_refused() {
        let mut candidate = promotion();
        candidate.inspection.result = InspectionResult::Fail;
        assert!(matches!(
            admit_artifact_promotion(&candidate),
            Err(PromotionRefusal::InspectionNotPassed { .. })
        ));
    }
}
