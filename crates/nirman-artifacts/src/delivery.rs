//! Delivery admission for a verified declared artifact (build spec §78.1,
//! technical architecture §83.1).
//!
//! A deployment export is admitted only when the `ArtifactSet` (§2.31) that
//! owns the artifact agrees with the export request: the same source revision,
//! the same packaging profile, the declared artifact record, a verified
//! signing state, and an eligible delivery state. [`admit_delivery`] returns a
//! [`DeliveryAdmission`] token whose constructor is private, so the export
//! handler cannot be called with an unverified set.

use std::collections::BTreeMap;
use std::fmt;

use crate::profile::{ArtifactKind, PackagingAdmission};
use crate::promotion::PromotedArtifact;
use crate::record::ExportRequest;
use crate::signing::SigningState;

/// The canonical `DeliveryState` values of build spec §5.7.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum DeliveryState {
    /// No delivery was requested.
    #[default]
    NotRequested,
    /// The artifact is eligible for delivery.
    Eligible,
    /// An export is running.
    Exporting,
    /// The export completed.
    Exported,
    /// The artifact was delivered to the approved destination.
    Delivered,
    /// Delivery failed.
    Failed,
    /// Delivery was blocked.
    Blocked,
    /// The delivery state is unknown.
    Unknown,
}

impl DeliveryState {
    /// Every state, in canonical order.
    pub const ALL: [Self; 8] = [
        Self::NotRequested,
        Self::Eligible,
        Self::Exporting,
        Self::Exported,
        Self::Delivered,
        Self::Failed,
        Self::Blocked,
        Self::Unknown,
    ];

    /// The canonical token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotRequested => "NOT_REQUESTED",
            Self::Eligible => "ELIGIBLE",
            Self::Exporting => "EXPORTING",
            Self::Exported => "EXPORTED",
            Self::Delivered => "DELIVERED",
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

    /// Whether a new export may start from this state.
    #[must_use]
    pub const fn admits_new_export(self) -> bool {
        matches!(self, Self::Eligible)
    }
}

impl fmt::Display for DeliveryState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The canonical `ArtifactSet` (§2.31, owner TA §36.4).
///
/// The field set and order are exactly the canonical field list. Every artifact
/// in the set shares one source revision, asset manifest, toolchain lock,
/// environment identity, validation policy, and evidence ledger.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ArtifactSet {
    /// `artifactSetId`: identity of this set.
    pub artifact_set_id: String,
    /// `requiredArtifacts`: `APK | APK_AND_AAB`.
    pub required_artifacts: Vec<String>,
    /// `sourceRevision`: the shared source revision.
    pub source_revision: String,
    /// `assetManifestVersion`: the shared asset manifest version.
    pub asset_manifest_version: String,
    /// `toolchainLockId`: the shared toolchain lock.
    pub toolchain_lock_id: String,
    /// `environmentIdentityId`: the shared environment identity.
    pub environment_identity_id: String,
    /// `validationPolicyVersion`: the shared validation policy.
    pub validation_policy_version: String,
    /// `artifactRecordIds`: the artifact records in the set.
    pub artifact_record_ids: Vec<String>,
    /// `signingState`: the set's aggregate signing state.
    pub signing_state: SigningState,
    /// `reproducibilityLevel`: the observed reproducibility level.
    pub reproducibility_level: String,
    /// `deliveryState`: the set's delivery state.
    pub delivery_state: DeliveryState,
}

impl ArtifactSet {
    /// The canonical field names, in canonical order.
    pub const FIELD_NAMES: [&'static str; 11] = [
        "artifactSetId",
        "requiredArtifacts",
        "sourceRevision",
        "assetManifestVersion",
        "toolchainLockId",
        "environmentIdentityId",
        "validationPolicyVersion",
        "artifactRecordIds",
        "signingState",
        "reproducibilityLevel",
        "deliveryState",
    ];

    /// The first canonical identity field that is empty.
    #[must_use]
    pub fn missing_field(&self) -> Option<&'static str> {
        let text_fields = [
            ("artifactSetId", &self.artifact_set_id),
            ("sourceRevision", &self.source_revision),
            ("assetManifestVersion", &self.asset_manifest_version),
            ("toolchainLockId", &self.toolchain_lock_id),
            ("environmentIdentityId", &self.environment_identity_id),
            ("validationPolicyVersion", &self.validation_policy_version),
        ];
        if let Some((field, _)) = text_fields
            .into_iter()
            .find(|(_, value)| value.trim().is_empty())
        {
            return Some(field);
        }
        if self.required_artifacts.is_empty() {
            return Some("requiredArtifacts");
        }
        if self.artifact_record_ids.is_empty() {
            return Some("artifactRecordIds");
        }
        None
    }

    /// Whether the set declares the required APK deliverable.
    #[must_use]
    pub fn requires_apk(&self) -> bool {
        self.required_artifacts.iter().any(|value| {
            value.split([' ', ',', '+', '|']).any(|token| {
                matches!(
                    token.trim().to_ascii_uppercase().as_str(),
                    "APK" | "APK_AND_AAB"
                )
            })
        })
    }

    /// Whether the set explicitly declares the optional AAB.
    #[must_use]
    pub fn requires_aab(&self) -> bool {
        self.required_artifacts.iter().any(|value| {
            value.split([' ', ',', '+', '|']).any(|token| {
                matches!(
                    token.trim().to_ascii_uppercase().as_str(),
                    "AAB" | "APK_AND_AAB"
                )
            })
        })
    }

    /// Whether the set declares an artifact kind.
    #[must_use]
    pub fn declares(&self, artifact_kind: ArtifactKind) -> bool {
        match artifact_kind {
            ArtifactKind::Apk => self.requires_apk(),
            ArtifactKind::Aab => self.requires_aab(),
            ArtifactKind::Source => false,
        }
    }

    /// Whether the set names a specific artifact record.
    #[must_use]
    pub fn contains_artifact(&self, artifact_id: &str) -> bool {
        self.artifact_record_ids
            .iter()
            .any(|record| record == artifact_id)
    }
}

/// The canonical `ArtifactRecord` contract of build spec §33.1.
///
/// It is a registered identity without a projected field block (ADR-241); its
/// shape is the prose responsibility "Stores APK metadata, checksum, build
/// profile, signing state, scans, and source revision". `metadata` holds the
/// APK metadata as an open key/value map because the prose names no
/// sub-fields.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ArtifactRecord {
    /// The artifact identity shared with `ArtifactSet.artifactRecordIds`.
    pub artifact_id: String,
    /// The artifact kind.
    pub artifact_kind: ArtifactKind,
    /// APK metadata: package identity, version, and any observed detail.
    pub metadata: BTreeMap<String, String>,
    /// The artifact checksum.
    pub checksum: String,
    /// The build profile the artifact was built with.
    pub build_profile: String,
    /// The signing state of this artifact.
    pub signing_state: SigningState,
    /// Scans that ran over the artifact and their references.
    pub scans: Vec<String>,
    /// The source revision the artifact was built from.
    pub source_revision: String,
}

impl ArtifactRecord {
    /// Whether the record carries every field its prose contract names.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        !self.artifact_id.trim().is_empty()
            && !self.checksum.trim().is_empty()
            && !self.build_profile.trim().is_empty()
            && !self.source_revision.trim().is_empty()
    }
}

/// Why delivery admission refused an export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryRefusal {
    /// The artifact set is missing a required field.
    IncompleteArtifactSet {
        /// The first missing field.
        field: &'static str,
    },
    /// The export and the artifact set name different source revisions.
    SourceRevisionMismatch {
        /// The export request's revision.
        export: String,
        /// The artifact set's revision.
        artifacts: String,
    },
    /// The artifact set does not own the exported artifact.
    ArtifactNotDeclared {
        /// The exported artifact.
        artifact_id: String,
    },
    /// The artifact set's declared artifacts disagree with the profile.
    PackagingProfileMismatch {
        /// The packaging profile identity.
        profile_id: String,
        /// What the profile declares.
        profile: String,
        /// What the artifact set declares.
        artifact_set: String,
    },
    /// The artifact set does not declare the requested artifact kind.
    ArtifactKindNotDeclaredBySet {
        /// The requested kind.
        artifact_kind: ArtifactKind,
    },
    /// The set's signing state is not a verified identity.
    SigningNotVerified {
        /// The recorded state.
        state: SigningState,
    },
    /// The set is not eligible for a new delivery.
    DeliveryNotEligible {
        /// The recorded state.
        state: DeliveryState,
    },
    /// The promoted artifact is not the exported artifact.
    PromotionArtifactMismatch {
        /// The exported artifact.
        expected: String,
        /// The promoted artifact.
        observed: String,
    },
    /// The promotion decision is not the one the export names.
    PromotionDecisionMismatch {
        /// The export request's decision.
        expected: String,
        /// The promotion's decision.
        observed: String,
    },
    /// The promotion belongs to a different source revision.
    PromotionRevisionMismatch {
        /// The export request's revision.
        expected: String,
        /// The promotion's revision.
        observed: String,
    },
}

impl fmt::Display for DeliveryRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IncompleteArtifactSet { field } => {
                write!(formatter, "artifact set field {field} is empty")
            }
            Self::SourceRevisionMismatch { export, artifacts } => write!(
                formatter,
                "source revision mismatch: export {export:?}, artifact set {artifacts:?}"
            ),
            Self::ArtifactNotDeclared { artifact_id } => write!(
                formatter,
                "artifact {artifact_id:?} is not declared by the artifact set"
            ),
            Self::PackagingProfileMismatch {
                profile_id,
                profile,
                artifact_set,
            } => write!(
                formatter,
                "packaging profile {profile_id:?} declares {profile}, artifact set declares {artifact_set}"
            ),
            Self::ArtifactKindNotDeclaredBySet { artifact_kind } => write!(
                formatter,
                "artifact set does not declare {}",
                artifact_kind.as_str()
            ),
            Self::SigningNotVerified { state } => {
                write!(formatter, "artifact set signing state is {state}")
            }
            Self::DeliveryNotEligible { state } => {
                write!(formatter, "artifact set delivery state is {state}")
            }
            Self::PromotionArtifactMismatch { expected, observed } => write!(
                formatter,
                "promoted artifact {observed:?} is not the exported artifact {expected:?}"
            ),
            Self::PromotionDecisionMismatch { expected, observed } => write!(
                formatter,
                "export names promotion {expected:?}, promotion record is {observed:?}"
            ),
            Self::PromotionRevisionMismatch { expected, observed } => write!(
                formatter,
                "export is bound to revision {expected:?}, promotion to {observed:?}"
            ),
        }
    }
}

impl std::error::Error for DeliveryRefusal {}

/// Proof that one artifact set admits the delivery of one export.
///
/// The token has no public constructor: it can only be produced by
/// [`admit_delivery`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveryAdmission {
    artifact_set_id: String,
    artifact_id: String,
    artifact_kind: ArtifactKind,
    packaging_profile_id: String,
    source_revision: String,
    promotion_decision_id: String,
    signing_state: SigningState,
    delivery_state: DeliveryState,
}

impl DeliveryAdmission {
    /// The admitted artifact set.
    #[must_use]
    pub fn artifact_set_id(&self) -> &str {
        &self.artifact_set_id
    }

    /// The admitted artifact.
    #[must_use]
    pub fn artifact_id(&self) -> &str {
        &self.artifact_id
    }

    /// The admitted artifact kind.
    #[must_use]
    pub const fn artifact_kind(&self) -> ArtifactKind {
        self.artifact_kind
    }

    /// The packaging profile that admitted it.
    #[must_use]
    pub fn packaging_profile_id(&self) -> &str {
        &self.packaging_profile_id
    }

    /// The source revision the artifact set and export share.
    #[must_use]
    pub fn source_revision(&self) -> &str {
        &self.source_revision
    }

    /// The promotion decision the delivery rests on.
    #[must_use]
    pub fn promotion_decision_id(&self) -> &str {
        &self.promotion_decision_id
    }

    /// The verified signing state.
    #[must_use]
    pub const fn signing_state(&self) -> SigningState {
        self.signing_state
    }

    /// The delivery state at admission.
    #[must_use]
    pub const fn delivery_state(&self) -> DeliveryState {
        self.delivery_state
    }
}

/// Admit the delivery of the export request's artifact from a verified set.
///
/// The check requires a promoted artifact, a `PackagingProfile` whose
/// declarations agree with the set's `requiredArtifacts`, the same source
/// revision on the export, the set, and the promotion, a declared artifact
/// record, a verified signing state, and an eligible delivery state.
///
/// # Errors
///
/// Returns a typed [`DeliveryRefusal`] for any disagreement.
pub fn admit_delivery(
    request: &ExportRequest,
    artifacts: &ArtifactSet,
    admission: &PackagingAdmission,
    promotion: &PromotedArtifact,
) -> Result<DeliveryAdmission, DeliveryRefusal> {
    if let Some(field) = artifacts.missing_field() {
        return Err(DeliveryRefusal::IncompleteArtifactSet { field });
    }
    if artifacts.source_revision != request.source_revision {
        return Err(DeliveryRefusal::SourceRevisionMismatch {
            export: request.source_revision.clone(),
            artifacts: artifacts.source_revision.clone(),
        });
    }
    if !artifacts.contains_artifact(&request.artifact_id) {
        return Err(DeliveryRefusal::ArtifactNotDeclared {
            artifact_id: request.artifact_id.clone(),
        });
    }
    let profile = format!(
        "APK={},AAB={}",
        admission.declares_apk, admission.declares_aab
    );
    let artifact_set = format!(
        "APK={},AAB={}",
        artifacts.requires_apk(),
        artifacts.requires_aab()
    );
    if admission.declares_apk != artifacts.requires_apk()
        || admission.declares_aab != artifacts.requires_aab()
    {
        return Err(DeliveryRefusal::PackagingProfileMismatch {
            profile_id: admission.profile_id.clone(),
            profile,
            artifact_set,
        });
    }
    if !artifacts.declares(request.artifact_kind) {
        return Err(DeliveryRefusal::ArtifactKindNotDeclaredBySet {
            artifact_kind: request.artifact_kind,
        });
    }
    if !artifacts.signing_state.is_verified() {
        return Err(DeliveryRefusal::SigningNotVerified {
            state: artifacts.signing_state,
        });
    }
    if !artifacts.delivery_state.admits_new_export() {
        return Err(DeliveryRefusal::DeliveryNotEligible {
            state: artifacts.delivery_state,
        });
    }
    if promotion.artifact_id() != request.artifact_id {
        return Err(DeliveryRefusal::PromotionArtifactMismatch {
            expected: request.artifact_id.clone(),
            observed: promotion.artifact_id().to_owned(),
        });
    }
    if promotion.promotion_decision_id() != request.promotion_decision_id {
        return Err(DeliveryRefusal::PromotionDecisionMismatch {
            expected: request.promotion_decision_id.clone(),
            observed: promotion.promotion_decision_id().to_owned(),
        });
    }
    if promotion.source_revision() != request.source_revision {
        return Err(DeliveryRefusal::PromotionRevisionMismatch {
            expected: request.source_revision.clone(),
            observed: promotion.source_revision().to_owned(),
        });
    }

    Ok(DeliveryAdmission {
        artifact_set_id: artifacts.artifact_set_id.clone(),
        artifact_id: request.artifact_id.clone(),
        artifact_kind: request.artifact_kind,
        packaging_profile_id: admission.profile_id.clone(),
        source_revision: request.source_revision.clone(),
        promotion_decision_id: request.promotion_decision_id.clone(),
        signing_state: artifacts.signing_state,
        delivery_state: artifacts.delivery_state,
    })
}

#[cfg(test)]
mod tests {
    use super::{ArtifactSet, DeliveryState};
    use crate::profile::ArtifactKind;

    #[test]
    fn delivery_state_tokens_round_trip() {
        for state in DeliveryState::ALL {
            assert_eq!(DeliveryState::parse(state.as_str()), Some(state));
        }
        assert_eq!(DeliveryState::parse("eligible"), None);
        assert!(DeliveryState::Eligible.admits_new_export());
        assert!(!DeliveryState::Exported.admits_new_export());
    }

    #[test]
    fn artifact_set_declarations_are_read_from_the_canonical_tokens() {
        let mut set = ArtifactSet {
            required_artifacts: vec!["APK".to_owned()],
            ..ArtifactSet::default()
        };
        assert!(set.requires_apk());
        assert!(!set.requires_aab());
        assert!(set.declares(ArtifactKind::Apk));
        assert!(!set.declares(ArtifactKind::Aab));
        assert!(!set.declares(ArtifactKind::Source));

        set.required_artifacts = vec!["APK_AND_AAB".to_owned()];
        assert!(set.requires_apk());
        assert!(set.requires_aab());
        assert!(set.declares(ArtifactKind::Aab));
    }

    #[test]
    fn an_incomplete_set_names_its_first_missing_field() {
        let set = ArtifactSet::default();
        assert_eq!(set.missing_field(), Some("artifactSetId"));
    }
}
