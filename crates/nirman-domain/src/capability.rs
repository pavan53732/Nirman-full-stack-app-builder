//! Platform capability identity, classification, and aggregation.
//!
//! The capability-id vocabulary is the closed set of build spec §79.7 (the
//! `PlatformCapabilityEntry.capability_id` matrix of technical architecture
//! §84.1): exactly the twenty-four upper-case ids a
//! `SkillPackage.requiredCapabilities` may name. The four-state classification
//! is the §79.4 / §52.9 vocabulary already defined in [`crate::environment`].
//! The product-facing status vocabulary is the §5.6 derivation.
//!
//! Host and target stay separate here as they do in §79.1: an observation made
//! on the host can never establish target-runtime validation (§79.5, §79.6,
//! §79.10).

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

pub use crate::environment::CapabilityState;

/// One capability id of the closed §79.7 vocabulary.
///
/// Every variant renders to and parses from the exact canonical string. There
/// are no aliases and no legacy lowercase spellings: §79.7.1 rejects any legacy
/// or alias capability identifier where a canonical identifier exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CapabilityId {
    /// Host tools can be enumerated and version-probed.
    HostToolObservation,
    /// Authorized toolchain, SDK, PATH, or configuration repair may execute.
    EnvironmentRepair,
    /// .NET SDK, Windows App SDK, MSBuild, and the Rust toolchain for Windows
    /// x64 are present.
    WindowsHostToolchain,
    /// A leased Windows `ValidationEnvironment` can launch and observe
    /// Nirman's own executables.
    WindowsNativeExecution,
    /// JDK, Gradle, Android SDK, and platform tools are present and locked.
    AndroidBuildToolchain,
    /// An accelerated Nirman-managed local emulator session can be leased.
    AndroidEmulatorExecution,
    /// A Figma access token or local design file is available.
    DesignImport,
    /// Android source code can be generated, edited, and statically analyzed.
    AndroidSourceEngineering,
    /// Android projects can be compiled, packaged, and produce APK or
    /// optional AAB artifacts.
    AndroidBuild,
    /// APK artifacts can be installed and launched on the target runtime.
    AndroidInstallLaunch,
    /// The running application UI hierarchy can be captured and analyzed.
    AndroidUiObservation,
    /// User interactions can be executed on the running application.
    AndroidInteractionExecution,
    /// Logcat and runtime diagnostics can be captured from the target.
    AndroidLogcatDiagnostics,
    /// Screenshots can be captured and compared against design
    /// specifications.
    AndroidVisualValidation,
    /// Accessibility properties can be verified.
    AndroidAccessibilityValidation,
    /// Performance metrics can be measured.
    AndroidPerformanceValidation,
    /// Background work can be executed and observed.
    AndroidBackgroundExecution,
    /// Native device capabilities can be accessed.
    AndroidNativeDeviceCapabilities,
    /// Network integrations can be executed and verified.
    AndroidNetworkIntegration,
    /// Authentication flows can be executed.
    AndroidAuthentication,
    /// App packaging can be produced and inspected.
    AndroidPackaging,
    /// Produced artifacts can be inspected for content and structure.
    AndroidArtifactInspection,
    /// Signing configuration and certificate fingerprints can be verified.
    AndroidSigningInspection,
    /// Release readiness can be verified.
    AndroidReleaseValidation,
}

impl CapabilityId {
    /// Every member of the closed vocabulary, in the §79.7 table order.
    pub const ALL: [Self; 24] = [
        Self::HostToolObservation,
        Self::EnvironmentRepair,
        Self::WindowsHostToolchain,
        Self::WindowsNativeExecution,
        Self::AndroidBuildToolchain,
        Self::AndroidEmulatorExecution,
        Self::DesignImport,
        Self::AndroidSourceEngineering,
        Self::AndroidBuild,
        Self::AndroidInstallLaunch,
        Self::AndroidUiObservation,
        Self::AndroidInteractionExecution,
        Self::AndroidLogcatDiagnostics,
        Self::AndroidVisualValidation,
        Self::AndroidAccessibilityValidation,
        Self::AndroidPerformanceValidation,
        Self::AndroidBackgroundExecution,
        Self::AndroidNativeDeviceCapabilities,
        Self::AndroidNetworkIntegration,
        Self::AndroidAuthentication,
        Self::AndroidPackaging,
        Self::AndroidArtifactInspection,
        Self::AndroidSigningInspection,
        Self::AndroidReleaseValidation,
    ];

    /// The canonical upper-case token of §79.7.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HostToolObservation => "HOST_TOOL_OBSERVATION",
            Self::EnvironmentRepair => "ENVIRONMENT_REPAIR",
            Self::WindowsHostToolchain => "WINDOWS_HOST_TOOLCHAIN",
            Self::WindowsNativeExecution => "WINDOWS_NATIVE_EXECUTION",
            Self::AndroidBuildToolchain => "ANDROID_BUILD_TOOLCHAIN",
            Self::AndroidEmulatorExecution => "ANDROID_EMULATOR_EXECUTION",
            Self::DesignImport => "DESIGN_IMPORT",
            Self::AndroidSourceEngineering => "ANDROID_SOURCE_ENGINEERING",
            Self::AndroidBuild => "ANDROID_BUILD",
            Self::AndroidInstallLaunch => "ANDROID_INSTALL_LAUNCH",
            Self::AndroidUiObservation => "ANDROID_UI_OBSERVATION",
            Self::AndroidInteractionExecution => "ANDROID_INTERACTION_EXECUTION",
            Self::AndroidLogcatDiagnostics => "ANDROID_LOGCAT_DIAGNOSTICS",
            Self::AndroidVisualValidation => "ANDROID_VISUAL_VALIDATION",
            Self::AndroidAccessibilityValidation => "ANDROID_ACCESSIBILITY_VALIDATION",
            Self::AndroidPerformanceValidation => "ANDROID_PERFORMANCE_VALIDATION",
            Self::AndroidBackgroundExecution => "ANDROID_BACKGROUND_EXECUTION",
            Self::AndroidNativeDeviceCapabilities => "ANDROID_NATIVE_DEVICE_CAPABILITIES",
            Self::AndroidNetworkIntegration => "ANDROID_NETWORK_INTEGRATION",
            Self::AndroidAuthentication => "ANDROID_AUTHENTICATION",
            Self::AndroidPackaging => "ANDROID_PACKAGING",
            Self::AndroidArtifactInspection => "ANDROID_ARTIFACT_INSPECTION",
            Self::AndroidSigningInspection => "ANDROID_SIGNING_INSPECTION",
            Self::AndroidReleaseValidation => "ANDROID_RELEASE_VALIDATION",
        }
    }

    /// Parse one canonical §79.7 token.
    ///
    /// Matching is exact: a legacy lowercase id such as `android_build` is an
    /// error, not an alias (BS §79.7.1).
    pub fn parse(value: &str) -> Result<Self, CapabilityIdError> {
        let id = match value {
            "HOST_TOOL_OBSERVATION" => Self::HostToolObservation,
            "ENVIRONMENT_REPAIR" => Self::EnvironmentRepair,
            "WINDOWS_HOST_TOOLCHAIN" => Self::WindowsHostToolchain,
            "WINDOWS_NATIVE_EXECUTION" => Self::WindowsNativeExecution,
            "ANDROID_BUILD_TOOLCHAIN" => Self::AndroidBuildToolchain,
            "ANDROID_EMULATOR_EXECUTION" => Self::AndroidEmulatorExecution,
            "DESIGN_IMPORT" => Self::DesignImport,
            "ANDROID_SOURCE_ENGINEERING" => Self::AndroidSourceEngineering,
            "ANDROID_BUILD" => Self::AndroidBuild,
            "ANDROID_INSTALL_LAUNCH" => Self::AndroidInstallLaunch,
            "ANDROID_UI_OBSERVATION" => Self::AndroidUiObservation,
            "ANDROID_INTERACTION_EXECUTION" => Self::AndroidInteractionExecution,
            "ANDROID_LOGCAT_DIAGNOSTICS" => Self::AndroidLogcatDiagnostics,
            "ANDROID_VISUAL_VALIDATION" => Self::AndroidVisualValidation,
            "ANDROID_ACCESSIBILITY_VALIDATION" => Self::AndroidAccessibilityValidation,
            "ANDROID_PERFORMANCE_VALIDATION" => Self::AndroidPerformanceValidation,
            "ANDROID_BACKGROUND_EXECUTION" => Self::AndroidBackgroundExecution,
            "ANDROID_NATIVE_DEVICE_CAPABILITIES" => Self::AndroidNativeDeviceCapabilities,
            "ANDROID_NETWORK_INTEGRATION" => Self::AndroidNetworkIntegration,
            "ANDROID_AUTHENTICATION" => Self::AndroidAuthentication,
            "ANDROID_PACKAGING" => Self::AndroidPackaging,
            "ANDROID_ARTIFACT_INSPECTION" => Self::AndroidArtifactInspection,
            "ANDROID_SIGNING_INSPECTION" => Self::AndroidSigningInspection,
            "ANDROID_RELEASE_VALIDATION" => Self::AndroidReleaseValidation,
            other => {
                return Err(CapabilityIdError {
                    value: other.to_owned(),
                });
            }
        };
        Ok(id)
    }

    /// The evidence class that produces this capability's classification, from
    /// the "Classified from" column of BS §79.7.
    pub fn evidence_source(self) -> CapabilityEvidenceSource {
        match self {
            Self::HostToolObservation => CapabilityEvidenceSource::HostTools,
            Self::EnvironmentRepair => CapabilityEvidenceSource::RepairAdmission,
            Self::WindowsHostToolchain => CapabilityEvidenceSource::ToolchainPreflight,
            Self::WindowsNativeExecution => CapabilityEvidenceSource::ValidationEnvironmentLease,
            Self::AndroidBuildToolchain => CapabilityEvidenceSource::ToolchainAuthority,
            Self::AndroidEmulatorExecution => CapabilityEvidenceSource::HypervisorEmulatorPreflight,
            Self::DesignImport => CapabilityEvidenceSource::DesignSource,
            Self::AndroidSourceEngineering
            | Self::AndroidBuild
            | Self::AndroidPackaging
            | Self::AndroidArtifactInspection
            | Self::AndroidSigningInspection
            | Self::AndroidReleaseValidation => CapabilityEvidenceSource::BuildToolchainObservation,
            Self::AndroidInstallLaunch
            | Self::AndroidUiObservation
            | Self::AndroidInteractionExecution
            | Self::AndroidLogcatDiagnostics
            | Self::AndroidVisualValidation
            | Self::AndroidAccessibilityValidation
            | Self::AndroidPerformanceValidation
            | Self::AndroidBackgroundExecution
            | Self::AndroidNativeDeviceCapabilities
            | Self::AndroidNetworkIntegration
            | Self::AndroidAuthentication => CapabilityEvidenceSource::EmulatorObservation,
        }
    }

    /// Whether the capability needs runtime perception, per BS §79.7.1: exactly
    /// when it is classified `emulator observation`.
    pub fn requires_runtime_perception(self) -> bool {
        self.evidence_source() == CapabilityEvidenceSource::EmulatorObservation
    }

    /// Whether the capability needs *visual* perception, per BS §79.7.1.
    pub fn requires_visual_perception(self) -> bool {
        matches!(
            self,
            Self::AndroidUiObservation
                | Self::AndroidVisualValidation
                | Self::AndroidAccessibilityValidation
        )
    }
}

impl fmt::Display for CapabilityId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CapabilityId {
    type Err = CapabilityIdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl Serialize for CapabilityId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for CapabilityId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value).map_err(serde::de::Error::custom)
    }
}

/// An id that is not in the closed §79.7 vocabulary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityIdError {
    value: String,
}

impl CapabilityIdError {
    /// The rejected token.
    pub fn value(&self) -> &str {
        &self.value
    }
}

impl fmt::Display for CapabilityIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "unknown capability id `{}`; the closed vocabulary is BS §79.7",
            self.value
        )
    }
}

impl std::error::Error for CapabilityIdError {}

/// The evidence class of a capability id, transcribed from BS §79.7.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityEvidenceSource {
    /// Host tools can be enumerated and version-probed.
    HostTools,
    /// Repair capability plus policy admission.
    RepairAdmission,
    /// Toolchain preflight.
    ToolchainPreflight,
    /// Lease acquisition plus observation.
    ValidationEnvironmentLease,
    /// The registered `ToolchainAuthority` of TA §57.12, which BS §79.7 names
    /// as the classifier of `ANDROID_BUILD_TOOLCHAIN`.
    ToolchainAuthority,
    /// Hypervisor and emulator preflight.
    HypervisorEmulatorPreflight,
    /// Figma API connectivity or local file presence.
    DesignSource,
    /// Build toolchain observation.
    BuildToolchainObservation,
    /// Emulator observation.
    EmulatorObservation,
}

/// Where a capability observation was made (BS §79.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ObservationScope {
    /// The machine on which the command executed.
    #[serde(rename = "HOST")]
    Host,
    /// The platform the artifact or capability is declared for, observed on a
    /// matching validation environment.
    #[serde(rename = "TARGET")]
    Target,
}

impl ObservationScope {
    /// Whether observations in this scope can establish target-runtime
    /// validation. Only a target observation can (BS §79.5, §79.6).
    pub fn can_establish_target_runtime_validation(self) -> bool {
        matches!(self, Self::Target)
    }
}

/// One observed capability classification, bound to the scope that produced
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapabilityObservation {
    /// The capability observed.
    pub capability: CapabilityId,
    /// Whether the observation was made on the host or the target runtime.
    pub scope: ObservationScope,
    /// The observed classification.
    pub state: CapabilityState,
}

impl CapabilityObservation {
    /// Build an observation.
    pub fn new(capability: CapabilityId, scope: ObservationScope, state: CapabilityState) -> Self {
        Self {
            capability,
            scope,
            state,
        }
    }
}

/// Target-runtime validation derived only from target-scope observations.
///
/// Host observations are retained for audit but never contribute to `state`:
/// a host build or cross-build is artifact production, not runtime validation
/// (BS §79.5). With no target observation there is no capability promotion and
/// the state is `UNAVAILABLE` (BS §79.6).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TargetRuntimeValidation {
    /// The classification established by target-scope observations.
    pub state: CapabilityState,
    /// Every observation that was considered, host and target alike.
    pub observations: Vec<CapabilityObservation>,
}

impl TargetRuntimeValidation {
    /// Derive target-runtime validation from a set of observations.
    pub fn from_observations(observations: Vec<CapabilityObservation>) -> Self {
        let state = observations
            .iter()
            .filter(|observation| observation.scope.can_establish_target_runtime_validation())
            .map(|observation| observation.state)
            .max()
            .unwrap_or(CapabilityState::Unavailable);
        Self {
            state,
            observations,
        }
    }

    /// The host-scope observations, retained but non-contributing.
    pub fn host_observations(&self) -> impl Iterator<Item = &CapabilityObservation> {
        self.observations
            .iter()
            .filter(|observation| observation.scope == ObservationScope::Host)
    }

    /// The target-scope observations that established `state`.
    pub fn target_observations(&self) -> impl Iterator<Item = &CapabilityObservation> {
        self.observations
            .iter()
            .filter(|observation| observation.scope == ObservationScope::Target)
    }
}

/// A required capability set and its classifications.
///
/// Scheduling is admitted only inside the admitted set (BS §79.4): every
/// required capability must be `AVAILABLE` or `REPAIRABLE` (BS §52.10.1). An
/// empty set is admitted vacuously.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CapabilitySet {
    entries: BTreeMap<CapabilityId, CapabilityState>,
}

impl CapabilitySet {
    /// An empty set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Build a set from classified entries; a later entry replaces an earlier
    /// one for the same id.
    pub fn from_entries(
        entries: impl IntoIterator<Item = (CapabilityId, CapabilityState)>,
    ) -> Self {
        let mut set = Self::new();
        for (capability, state) in entries {
            set.insert(capability, state);
        }
        set
    }

    /// Record one classification.
    pub fn insert(
        &mut self,
        capability: CapabilityId,
        state: CapabilityState,
    ) -> Option<CapabilityState> {
        self.entries.insert(capability, state)
    }

    /// The classification of one capability, if observed.
    pub fn get(&self, capability: CapabilityId) -> Option<CapabilityState> {
        self.entries.get(&capability).copied()
    }

    /// Whether any capability is recorded.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// How many capabilities are recorded.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Iterate the recorded classifications in id order.
    pub fn iter(&self) -> impl Iterator<Item = (&CapabilityId, &CapabilityState)> {
        self.entries.iter()
    }

    /// Whether every required capability admits work (BS §79.4).
    pub fn admits_work(&self) -> bool {
        self.entries.values().all(|state| state.admits_work())
    }

    /// The capabilities that do not admit work, in id order.
    pub fn blocking(&self) -> Vec<CapabilityId> {
        self.entries
            .iter()
            .filter(|(_, state)| !state.admits_work())
            .map(|(capability, _)| *capability)
            .collect()
    }

    /// The aggregate classification of the set.
    ///
    /// The aggregate is the maximum under the ordering already declared by
    /// [`CapabilityState`] (`Available < Repairable < UserRequired <
    /// Unavailable`), so a set reports its most blocking member. An empty set
    /// aggregates to `Available`, the identity of that maximum.
    pub fn aggregate(&self) -> CapabilityState {
        self.entries
            .values()
            .copied()
            .max()
            .unwrap_or(CapabilityState::Available)
    }
}

/// `CapabilityMaturity` of build spec §5.7.2. Written only by
/// `CapabilityPromotionAuthority`; never asserted by a model or worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CapabilityMaturity {
    /// Accepted contract, no implementation.
    #[serde(rename = "SPECIFIED")]
    Specified,
    /// Implementation exists.
    #[serde(rename = "IMPLEMENTED")]
    Implemented,
    /// Evidence exists.
    #[serde(rename = "VERIFIED")]
    Verified,
    /// Evidence is certified.
    #[serde(rename = "CERTIFIED")]
    Certified,
    /// Reduced behavior is documented.
    #[serde(rename = "DEGRADED")]
    Degraded,
    /// A blocker prevents the capability.
    #[serde(rename = "BLOCKED")]
    Blocked,
    /// Maturity is unknown.
    #[serde(rename = "UNKNOWN")]
    Unknown,
}

/// The product-facing capability status of build spec §5.6.
///
/// This is a derived projection, never stored as an independent fact
/// (BS §5.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CapabilityStatus {
    /// Implementation contract, validation path, recovery, and fixture
    /// evidence exist.
    #[serde(rename = "SUPPORTED")]
    Supported,
    /// Implementation exists but environment capabilities may be absent.
    #[serde(rename = "SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS")]
    SupportedWithEnvironmentRequirements,
    /// Documented reduced behavior.
    #[serde(rename = "DEGRADED")]
    Degraded,
    /// A credential, device, hardware, approval, or external dependency is
    /// unavailable.
    #[serde(rename = "USER_REQUIRED")]
    UserRequired,
    /// The current runtime cannot safely provide the capability.
    #[serde(rename = "UNAVAILABLE")]
    Unavailable,
    /// Accepted product scope without a complete runtime contract.
    #[serde(rename = "PLANNED")]
    Planned,
}

impl CapabilityStatus {
    /// The canonical §5.6 token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Supported => "SUPPORTED",
            Self::SupportedWithEnvironmentRequirements => "SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS",
            Self::Degraded => "DEGRADED",
            Self::UserRequired => "USER_REQUIRED",
            Self::Unavailable => "UNAVAILABLE",
            Self::Planned => "PLANNED",
        }
    }
}

impl fmt::Display for CapabilityStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The environment condition input of the BS §5.6 derivation table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EnvironmentCondition {
    /// Every required environment entry is present and the evidence was
    /// produced on the declared device matrix.
    Complete,
    /// A required SDK, device, vendor, or toolchain capability may be absent,
    /// or evidence exists only for a subset of the device matrix.
    EnvironmentDependent,
    /// A credential, device, hardware, approval, or external dependency is the
    /// blocker.
    UserDependency,
    /// Any other blocker.
    OtherBlocker,
}

/// Derive the §5.6 status from maturity and environment condition.
///
/// This is the exact, total table of BS §5.6: `SPECIFIED`/`IMPLEMENTED` →
/// `PLANNED`; `VERIFIED`/`CERTIFIED` → `SUPPORTED` only when the environment is
/// complete, otherwise `SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS`; `DEGRADED` →
/// `DEGRADED`; `BLOCKED` → `USER_REQUIRED` for a user dependency and
/// `UNAVAILABLE` otherwise; `UNKNOWN` → `UNAVAILABLE`.
pub fn derive_capability_status(
    maturity: CapabilityMaturity,
    environment: EnvironmentCondition,
) -> CapabilityStatus {
    match maturity {
        CapabilityMaturity::Specified | CapabilityMaturity::Implemented => {
            CapabilityStatus::Planned
        }
        CapabilityMaturity::Verified | CapabilityMaturity::Certified => match environment {
            EnvironmentCondition::Complete => CapabilityStatus::Supported,
            EnvironmentCondition::EnvironmentDependent
            | EnvironmentCondition::UserDependency
            | EnvironmentCondition::OtherBlocker => {
                CapabilityStatus::SupportedWithEnvironmentRequirements
            }
        },
        CapabilityMaturity::Degraded => CapabilityStatus::Degraded,
        CapabilityMaturity::Blocked => match environment {
            EnvironmentCondition::UserDependency => CapabilityStatus::UserRequired,
            EnvironmentCondition::Complete
            | EnvironmentCondition::EnvironmentDependent
            | EnvironmentCondition::OtherBlocker => CapabilityStatus::Unavailable,
        },
        CapabilityMaturity::Unknown => CapabilityStatus::Unavailable,
    }
}

/// Apply the no-runtime-inference ceiling of BS §79.5, §79.6, §79.13, and
/// §79.16.
///
/// Without target-runtime validation the aggregate status is at most
/// `SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS`, never `SUPPORTED`. The ceiling
/// only lowers `SUPPORTED`; it never raises or rewrites another status.
pub fn ceiling_without_target_runtime_validation(
    status: CapabilityStatus,
    target_runtime_validation: CapabilityState,
) -> CapabilityStatus {
    if status == CapabilityStatus::Supported
        && target_runtime_validation != CapabilityState::Available
    {
        CapabilityStatus::SupportedWithEnvironmentRequirements
    } else {
        status
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_vocabulary_is_the_canonical_twenty_four_ids() {
        assert_eq!(CapabilityId::ALL.len(), 24);
        assert_eq!(
            CapabilityId::ALL[0].as_str(),
            "HOST_TOOL_OBSERVATION",
            "the table starts with the preflight capability"
        );
        assert_eq!(CapabilityId::ALL[23].as_str(), "ANDROID_RELEASE_VALIDATION");
    }

    #[test]
    fn the_vocabulary_is_exactly_the_spec_table_in_order() {
        // BS §79.7 (and TA §84.1) fix both the members and the table order.
        const EXPECTED: [&str; 24] = [
            "HOST_TOOL_OBSERVATION",
            "ENVIRONMENT_REPAIR",
            "WINDOWS_HOST_TOOLCHAIN",
            "WINDOWS_NATIVE_EXECUTION",
            "ANDROID_BUILD_TOOLCHAIN",
            "ANDROID_EMULATOR_EXECUTION",
            "DESIGN_IMPORT",
            "ANDROID_SOURCE_ENGINEERING",
            "ANDROID_BUILD",
            "ANDROID_INSTALL_LAUNCH",
            "ANDROID_UI_OBSERVATION",
            "ANDROID_INTERACTION_EXECUTION",
            "ANDROID_LOGCAT_DIAGNOSTICS",
            "ANDROID_VISUAL_VALIDATION",
            "ANDROID_ACCESSIBILITY_VALIDATION",
            "ANDROID_PERFORMANCE_VALIDATION",
            "ANDROID_BACKGROUND_EXECUTION",
            "ANDROID_NATIVE_DEVICE_CAPABILITIES",
            "ANDROID_NETWORK_INTEGRATION",
            "ANDROID_AUTHENTICATION",
            "ANDROID_PACKAGING",
            "ANDROID_ARTIFACT_INSPECTION",
            "ANDROID_SIGNING_INSPECTION",
            "ANDROID_RELEASE_VALIDATION",
        ];
        let actual: Vec<&str> = CapabilityId::ALL.iter().map(|id| id.as_str()).collect();
        assert_eq!(actual, EXPECTED);
    }

    #[test]
    fn every_canonical_id_parses_and_round_trips() {
        let mut seen = std::collections::BTreeSet::new();
        for id in CapabilityId::ALL {
            let token = id.as_str();
            assert!(seen.insert(token), "duplicate token {token}");
            assert_eq!(CapabilityId::parse(token), Ok(id));
            assert_eq!(token.parse::<CapabilityId>(), Ok(id));
            assert_eq!(id.to_string(), token);
            let json = serde_json::to_string(&id).expect("serializes");
            assert_eq!(json, format!("\"{token}\""));
            let back: CapabilityId = serde_json::from_str(&json).expect("deserializes");
            assert_eq!(back, id);
        }
    }

    #[test]
    fn an_unknown_id_is_a_typed_error() {
        for rejected in ["", "ANDROID_BUILDX", "android_build", "cross_build_windows"] {
            let error = CapabilityId::parse(rejected).expect_err("must be rejected");
            assert_eq!(error.value(), rejected);
            assert!(error.to_string().contains(rejected));
            assert!(serde_json::from_str::<CapabilityId>(&format!("\"{rejected}\"")).is_err());
        }
    }

    #[test]
    fn perception_classification_follows_the_evidence_source() {
        assert_eq!(
            CapabilityId::AndroidUiObservation.evidence_source(),
            CapabilityEvidenceSource::EmulatorObservation
        );
        assert!(CapabilityId::AndroidUiObservation.requires_runtime_perception());
        assert!(CapabilityId::AndroidUiObservation.requires_visual_perception());
        assert!(CapabilityId::AndroidVisualValidation.requires_visual_perception());
        assert!(CapabilityId::AndroidAccessibilityValidation.requires_visual_perception());
        assert!(
            !CapabilityId::AndroidBuild.requires_runtime_perception(),
            "a build-toolchain capability needs no runtime perception"
        );
        assert!(!CapabilityId::AndroidBuild.requires_visual_perception());
        assert_eq!(
            CapabilityId::HostToolObservation.evidence_source(),
            CapabilityEvidenceSource::HostTools
        );
    }

    #[test]
    fn the_android_build_toolchain_is_classified_by_the_registered_toolchain_authority() {
        // BS §79.7 classifies ANDROID_BUILD_TOOLCHAIN from "Android toolchain
        // authority"; TA §57.12 registers that component as `ToolchainAuthority`.
        assert_eq!(
            CapabilityId::AndroidBuildToolchain.evidence_source(),
            CapabilityEvidenceSource::ToolchainAuthority
        );
        assert!(!CapabilityId::AndroidBuildToolchain.requires_runtime_perception());
    }

    #[test]
    fn an_empty_set_is_admitted_and_aggregates_to_available() {
        let set = CapabilitySet::new();
        assert!(set.is_empty());
        assert!(set.admits_work());
        assert_eq!(set.aggregate(), CapabilityState::Available);
        assert!(set.blocking().is_empty());
    }

    #[test]
    fn only_available_and_repairable_admit_work() {
        let set = CapabilitySet::from_entries([
            (
                CapabilityId::HostToolObservation,
                CapabilityState::Available,
            ),
            (
                CapabilityId::AndroidBuildToolchain,
                CapabilityState::Repairable,
            ),
        ]);
        assert!(set.admits_work());
        assert_eq!(set.aggregate(), CapabilityState::Repairable);

        let blocked = CapabilitySet::from_entries([
            (
                CapabilityId::HostToolObservation,
                CapabilityState::Available,
            ),
            (
                CapabilityId::AndroidEmulatorExecution,
                CapabilityState::UserRequired,
            ),
        ]);
        assert!(!blocked.admits_work());
        assert_eq!(
            blocked.blocking(),
            vec![CapabilityId::AndroidEmulatorExecution]
        );
    }

    #[test]
    fn the_aggregate_reports_the_most_blocking_member() {
        let set = CapabilitySet::from_entries([
            (
                CapabilityId::HostToolObservation,
                CapabilityState::Available,
            ),
            (
                CapabilityId::AndroidEmulatorExecution,
                CapabilityState::UserRequired,
            ),
            (
                CapabilityId::WindowsNativeExecution,
                CapabilityState::Unavailable,
            ),
            (
                CapabilityId::AndroidBuildToolchain,
                CapabilityState::Repairable,
            ),
        ]);
        assert_eq!(set.aggregate(), CapabilityState::Unavailable);
        assert_eq!(set.len(), 4);

        let without_unavailable = CapabilitySet::from_entries([
            (
                CapabilityId::HostToolObservation,
                CapabilityState::Available,
            ),
            (
                CapabilityId::AndroidEmulatorExecution,
                CapabilityState::UserRequired,
            ),
        ]);
        assert_eq!(
            without_unavailable.aggregate(),
            CapabilityState::UserRequired
        );
    }

    #[test]
    fn the_six_status_derivation_matches_the_table() {
        use CapabilityMaturity as M;
        use CapabilityStatus as S;
        use EnvironmentCondition as E;

        assert_eq!(
            derive_capability_status(M::Specified, E::Complete),
            S::Planned
        );
        assert_eq!(
            derive_capability_status(M::Implemented, E::UserDependency),
            S::Planned
        );
        assert_eq!(
            derive_capability_status(M::Verified, E::Complete),
            S::Supported
        );
        assert_eq!(
            derive_capability_status(M::Certified, E::Complete),
            S::Supported
        );
        assert_eq!(
            derive_capability_status(M::Verified, E::EnvironmentDependent),
            S::SupportedWithEnvironmentRequirements
        );
        assert_eq!(
            derive_capability_status(M::Certified, E::UserDependency),
            S::SupportedWithEnvironmentRequirements
        );
        assert_eq!(
            derive_capability_status(M::Degraded, E::Complete),
            S::Degraded
        );
        assert_eq!(
            derive_capability_status(M::Blocked, E::UserDependency),
            S::UserRequired
        );
        assert_eq!(
            derive_capability_status(M::Blocked, E::EnvironmentDependent),
            S::Unavailable
        );
        assert_eq!(
            derive_capability_status(M::Blocked, E::OtherBlocker),
            S::Unavailable
        );
        assert_eq!(
            derive_capability_status(M::Unknown, E::Complete),
            S::Unavailable
        );
    }

    #[test]
    fn the_status_tokens_are_the_canonical_section_5_6_vocabulary() {
        assert_eq!(CapabilityStatus::Supported.as_str(), "SUPPORTED");
        assert_eq!(
            CapabilityStatus::SupportedWithEnvironmentRequirements.as_str(),
            "SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS"
        );
        assert_eq!(CapabilityStatus::Degraded.as_str(), "DEGRADED");
        assert_eq!(CapabilityStatus::UserRequired.as_str(), "USER_REQUIRED");
        assert_eq!(CapabilityStatus::Unavailable.as_str(), "UNAVAILABLE");
        assert_eq!(CapabilityStatus::Planned.as_str(), "PLANNED");
        assert_eq!(CapabilityStatus::Planned.to_string(), "PLANNED");
    }

    #[test]
    fn the_maturity_and_status_wire_tokens_are_the_canonical_ones() {
        for (maturity, token) in [
            (CapabilityMaturity::Specified, "SPECIFIED"),
            (CapabilityMaturity::Implemented, "IMPLEMENTED"),
            (CapabilityMaturity::Verified, "VERIFIED"),
            (CapabilityMaturity::Certified, "CERTIFIED"),
            (CapabilityMaturity::Degraded, "DEGRADED"),
            (CapabilityMaturity::Blocked, "BLOCKED"),
            (CapabilityMaturity::Unknown, "UNKNOWN"),
        ] {
            let json = serde_json::to_string(&maturity).expect("serializes");
            assert_eq!(json, format!("\"{token}\""));
            let back: CapabilityMaturity = serde_json::from_str(&json).expect("deserializes");
            assert_eq!(back, maturity);
        }
        for (status, token) in [
            (CapabilityStatus::Supported, "SUPPORTED"),
            (
                CapabilityStatus::SupportedWithEnvironmentRequirements,
                "SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS",
            ),
            (CapabilityStatus::Degraded, "DEGRADED"),
            (CapabilityStatus::UserRequired, "USER_REQUIRED"),
            (CapabilityStatus::Unavailable, "UNAVAILABLE"),
            (CapabilityStatus::Planned, "PLANNED"),
        ] {
            assert_eq!(status.as_str(), token);
            let json = serde_json::to_string(&status).expect("serializes");
            assert_eq!(json, format!("\"{token}\""));
            let back: CapabilityStatus = serde_json::from_str(&json).expect("deserializes");
            assert_eq!(back, status);
        }
    }

    #[test]
    fn host_observations_cannot_establish_target_runtime_validation() {
        let host_only = TargetRuntimeValidation::from_observations(vec![
            CapabilityObservation::new(
                CapabilityId::AndroidBuild,
                ObservationScope::Host,
                CapabilityState::Available,
            ),
            CapabilityObservation::new(
                CapabilityId::AndroidUiObservation,
                ObservationScope::Host,
                CapabilityState::Available,
            ),
        ]);
        assert_eq!(
            host_only.state,
            CapabilityState::Unavailable,
            "a host build is artifact production, not runtime validation"
        );
        assert_eq!(host_only.host_observations().count(), 2);
        assert_eq!(host_only.target_observations().count(), 0);

        let with_target = TargetRuntimeValidation::from_observations(vec![
            CapabilityObservation::new(
                CapabilityId::AndroidBuild,
                ObservationScope::Host,
                CapabilityState::Available,
            ),
            CapabilityObservation::new(
                CapabilityId::AndroidUiObservation,
                ObservationScope::Target,
                CapabilityState::Available,
            ),
        ]);
        assert_eq!(with_target.state, CapabilityState::Available);
        assert_eq!(with_target.host_observations().count(), 1);
        assert_eq!(with_target.target_observations().count(), 1);
    }

    #[test]
    fn target_observations_aggregate_by_the_same_severity_order() {
        let validation = TargetRuntimeValidation::from_observations(vec![
            CapabilityObservation::new(
                CapabilityId::AndroidUiObservation,
                ObservationScope::Target,
                CapabilityState::Repairable,
            ),
            CapabilityObservation::new(
                CapabilityId::AndroidInteractionExecution,
                ObservationScope::Target,
                CapabilityState::UserRequired,
            ),
        ]);
        assert_eq!(validation.state, CapabilityState::UserRequired);
        assert!(!ObservationScope::Host.can_establish_target_runtime_validation());
        assert!(ObservationScope::Target.can_establish_target_runtime_validation());
    }

    #[test]
    fn missing_target_runtime_validation_caps_the_status() {
        assert_eq!(
            ceiling_without_target_runtime_validation(
                CapabilityStatus::Supported,
                CapabilityState::Unavailable
            ),
            CapabilityStatus::SupportedWithEnvironmentRequirements
        );
        assert_eq!(
            ceiling_without_target_runtime_validation(
                CapabilityStatus::Supported,
                CapabilityState::Available
            ),
            CapabilityStatus::Supported
        );
        assert_eq!(
            ceiling_without_target_runtime_validation(
                CapabilityStatus::SupportedWithEnvironmentRequirements,
                CapabilityState::Unavailable
            ),
            CapabilityStatus::SupportedWithEnvironmentRequirements
        );
        assert_eq!(
            ceiling_without_target_runtime_validation(
                CapabilityStatus::UserRequired,
                CapabilityState::Unavailable
            ),
            CapabilityStatus::UserRequired,
            "the ceiling never rewrites a status it does not cap"
        );
    }
}
