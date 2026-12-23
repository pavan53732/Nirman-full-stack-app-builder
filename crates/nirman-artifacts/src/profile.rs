//! `PackagingProfile` admission and the artifact, delivery, and destination
//! vocabulary of build spec §78 / technical architecture §83.

use std::fmt;

use nirman_domain::PackagingProfile;

use crate::error::ExportError;

/// The canonical `artifactKind` values of `ExportVerificationRecord`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum ArtifactKind {
    /// An installable Android APK.
    #[default]
    Apk,
    /// An Android App Bundle, admitted only under an `APK_AND_AAB` profile.
    Aab,
    /// Source, workspace, ZIP, or Git access. Never a deployment artifact.
    Source,
}

impl ArtifactKind {
    /// The canonical token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Apk => "APK",
            Self::Aab => "AAB",
            Self::Source => "SOURCE",
        }
    }

    /// Parse a canonical token, case-insensitively.
    #[must_use]
    pub fn parse(token: &str) -> Option<Self> {
        match token.trim().to_ascii_uppercase().as_str() {
            "APK" => Some(Self::Apk),
            "AAB" => Some(Self::Aab),
            "SOURCE" => Some(Self::Source),
            _ => None,
        }
    }
}

impl fmt::Display for ArtifactKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The canonical `deploymentDelivery` values of `ExportVerificationRecord`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DeploymentDelivery {
    /// The required local APK deliverable.
    RequiredApk,
    /// A declared AAB under an `APK_AND_AAB` profile. Never mandatory.
    DeclaredAabOptional,
    /// Source access only; never deployment completion.
    SourceAccessOnly,
}

impl DeploymentDelivery {
    /// The canonical token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RequiredApk => "REQUIRED_APK",
            Self::DeclaredAabOptional => "DECLARED_AAB_OPTIONAL",
            Self::SourceAccessOnly => "SOURCE_ACCESS_ONLY",
        }
    }

    /// Whether this delivery class is a deployment export.
    #[must_use]
    pub const fn is_deployment(self) -> bool {
        !matches!(self, Self::SourceAccessOnly)
    }
}

impl fmt::Display for DeploymentDelivery {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The canonical `destinationKind` values of `ExportVerificationRecord`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DestinationKind {
    /// An approved location on the local Windows filesystem.
    LocalWindowsFilesystem,
    /// A user-approved source location, used for source access only.
    UserApprovedSourceLocation,
}

impl DestinationKind {
    /// The canonical token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LocalWindowsFilesystem => "LOCAL_WINDOWS_FILESYSTEM",
            Self::UserApprovedSourceLocation => "USER_APPROVED_SOURCE_LOCATION",
        }
    }
}

impl fmt::Display for DestinationKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// What a validated `PackagingProfile` declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackagingAdmission {
    /// The immutable profile identity.
    pub profile_id: String,
    /// Whether the profile declares the required APK deliverable.
    pub declares_apk: bool,
    /// Whether the profile explicitly declares AAB (`APK_AND_AAB`).
    pub declares_aab: bool,
}

impl PackagingAdmission {
    /// The delivery class of `artifact_kind` under this profile.
    ///
    /// APK delivery is always `REQUIRED_APK`; AAB is `DECLARED_AAB_OPTIONAL`;
    /// source access is `SOURCE_ACCESS_ONLY`.
    #[must_use]
    pub const fn deployment_delivery(&self, artifact_kind: ArtifactKind) -> DeploymentDelivery {
        match artifact_kind {
            ArtifactKind::Apk => DeploymentDelivery::RequiredApk,
            ArtifactKind::Aab => DeploymentDelivery::DeclaredAabOptional,
            ArtifactKind::Source => DeploymentDelivery::SourceAccessOnly,
        }
    }

    /// Admit `artifact_kind` under this profile.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError::ArtifactKindNotDeclared`] for an AAB that the
    /// profile did not declare as `APK_AND_AAB`.
    pub fn admits(&self, artifact_kind: ArtifactKind) -> Result<(), ExportError> {
        match artifact_kind {
            ArtifactKind::Apk | ArtifactKind::Source => Ok(()),
            ArtifactKind::Aab if self.declares_aab => Ok(()),
            ArtifactKind::Aab => Err(ExportError::ArtifactKindNotDeclared {
                profile_id: self.profile_id.clone(),
                artifact_kind,
            }),
        }
    }
}

/// Parse and admit an immutable `PackagingProfile`.
///
/// `requiredArtifacts` is `APK | APK_AND_AAB` (nirman-schemas.md §1.2); the
/// domain record carries it as a token list, so both spellings are accepted.
///
/// # Errors
///
/// Returns [`ExportError::UnknownPackagingProfile`] for an empty profile, an
/// unrecognized artifact token, or an AAB declared without the required APK.
pub fn admit_packaging_profile(
    profile: &PackagingProfile,
) -> Result<PackagingAdmission, ExportError> {
    let mut declares_apk = false;
    let mut declares_aab = false;

    for value in &profile.required_artifacts {
        for token in value
            .split([' ', ',', '+', '|'])
            .filter(|token| !token.trim().is_empty())
        {
            match token.trim().to_ascii_uppercase().as_str() {
                "APK" => declares_apk = true,
                "AAB" => declares_aab = true,
                "APK_AND_AAB" => {
                    declares_apk = true;
                    declares_aab = true;
                }
                _ => {
                    return Err(ExportError::UnknownPackagingProfile {
                        profile_id: profile.profile_id.clone(),
                        reason: "requiredArtifacts contains an unrecognized value",
                    });
                }
            }
        }
    }

    if !declares_apk && !declares_aab {
        return Err(ExportError::UnknownPackagingProfile {
            profile_id: profile.profile_id.clone(),
            reason: "requiredArtifacts declares no artifact",
        });
    }
    if declares_aab && !declares_apk {
        return Err(ExportError::UnknownPackagingProfile {
            profile_id: profile.profile_id.clone(),
            reason: "AAB is never implied without the required APK",
        });
    }

    Ok(PackagingAdmission {
        profile_id: profile.profile_id.clone(),
        declares_apk,
        declares_aab,
    })
}

#[cfg(test)]
mod tests {
    use nirman_domain::PackagingProfile;

    use super::{ArtifactKind, DeploymentDelivery, DestinationKind, admit_packaging_profile};
    use crate::error::ExportError;

    fn profile(required: &[&str]) -> PackagingProfile {
        PackagingProfile {
            profile_id: "profile-1".to_owned(),
            required_artifacts: required.iter().map(|value| (*value).to_owned()).collect(),
            ..PackagingProfile::default()
        }
    }

    #[test]
    fn apk_profile_admits_only_apk() {
        let admission = admit_packaging_profile(&profile(&["APK"])).expect("valid profile");
        assert!(admission.declares_apk);
        assert!(!admission.declares_aab);
        assert_eq!(admission.admits(ArtifactKind::Apk), Ok(()));
        assert_eq!(
            admission.admits(ArtifactKind::Aab),
            Err(ExportError::ArtifactKindNotDeclared {
                profile_id: "profile-1".to_owned(),
                artifact_kind: ArtifactKind::Aab,
            })
        );
        assert_eq!(
            admission.deployment_delivery(ArtifactKind::Apk),
            DeploymentDelivery::RequiredApk
        );
    }

    #[test]
    fn apk_and_aab_profile_admits_aab() {
        for required in [&["APK_AND_AAB"][..], &["APK", "AAB"][..]] {
            let admission = admit_packaging_profile(&profile(required)).expect("valid profile");
            assert!(admission.declares_aab);
            assert_eq!(admission.admits(ArtifactKind::Apk), Ok(()));
            assert_eq!(admission.admits(ArtifactKind::Aab), Ok(()));
            assert_eq!(
                admission.deployment_delivery(ArtifactKind::Aab),
                DeploymentDelivery::DeclaredAabOptional
            );
        }
    }

    #[test]
    fn source_access_is_never_a_deployment_delivery() {
        let admission = admit_packaging_profile(&profile(&["APK"])).expect("valid profile");
        assert_eq!(
            admission.deployment_delivery(ArtifactKind::Source),
            DeploymentDelivery::SourceAccessOnly
        );
        assert!(
            !admission
                .deployment_delivery(ArtifactKind::Source)
                .is_deployment()
        );
    }

    #[test]
    fn unknown_profiles_are_rejected() {
        for required in [&[][..], &["JAR"][..], &["AAB"][..], &["APK", "UNKNOWN"][..]] {
            assert!(matches!(
                admit_packaging_profile(&profile(required)),
                Err(ExportError::UnknownPackagingProfile { .. })
            ));
        }
    }

    #[test]
    fn tokens_are_case_insensitive_and_trimmed() {
        let admission =
            admit_packaging_profile(&profile(&[" apk_and_aab "])).expect("valid profile");
        assert!(admission.declares_apk);
        assert!(admission.declares_aab);
        assert_eq!(ArtifactKind::parse("apk"), Some(ArtifactKind::Apk));
        assert_eq!(ArtifactKind::parse("source"), Some(ArtifactKind::Source));
        assert_eq!(ArtifactKind::parse("jar"), None);
        assert_eq!(
            DestinationKind::LocalWindowsFilesystem.as_str(),
            "LOCAL_WINDOWS_FILESYSTEM"
        );
    }
}
