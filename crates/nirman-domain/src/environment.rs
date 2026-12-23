//! The `EnvironmentCapabilityRecord` of build spec §79.2 (schema: `nirman-schemas.md`
//! §1.46) and the two closed vocabularies it carries.
//!
//! Tool and dependency state uses the §9.2 diagnostic vocabulary
//! (`installed`, `missing`, `outdated`, `misconfigured`, `inaccessible`). Platform
//! capability state uses the §79.4 / §52.9 classification (`AVAILABLE`,
//! `REPAIRABLE`, `USER_REQUIRED`, `UNAVAILABLE`). The two are deliberately
//! distinct: BS §9.2 and §79.2 forbid collapsing a present tool into a proven
//! target-platform runtime capability.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The platform capability classification of build spec §79.4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CapabilityState {
    /// The capability was observed to work in this environment.
    #[serde(rename = "AVAILABLE")]
    Available,
    /// The capability is absent but a policy-permitted repair can provide it.
    #[serde(rename = "REPAIRABLE")]
    Repairable,
    /// Only the user can provide it: a credential, a privilege, or a device.
    #[serde(rename = "USER_REQUIRED")]
    UserRequired,
    /// The host cannot provide it at all.
    #[serde(rename = "UNAVAILABLE")]
    Unavailable,
}

impl Default for CapabilityState {
    /// An unobserved capability is never silently treated as available.
    fn default() -> Self {
        Self::Unavailable
    }
}

impl CapabilityState {
    /// The wire token of build spec §79.4.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Available => "AVAILABLE",
            Self::Repairable => "REPAIRABLE",
            Self::UserRequired => "USER_REQUIRED",
            Self::Unavailable => "UNAVAILABLE",
        }
    }

    /// Whether work may be scheduled inside this classification (BS §79.4).
    pub fn admits_work(self) -> bool {
        matches!(self, Self::Available | Self::Repairable)
    }
}

/// The per-tool diagnostic vocabulary of build spec §9.2.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum ToolState {
    /// Present and reporting a version.
    #[serde(rename = "installed")]
    Installed,
    /// Not found.
    #[default]
    #[serde(rename = "missing")]
    Missing,
    /// Present but below the required version.
    #[serde(rename = "outdated")]
    Outdated,
    /// Present but inconsistent or unusable as configured.
    #[serde(rename = "misconfigured")]
    Misconfigured,
    /// Present but not readable or executable by this process.
    #[serde(rename = "inaccessible")]
    Inaccessible,
}

impl ToolState {
    /// The wire token of build spec §9.2.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::Missing => "missing",
            Self::Outdated => "outdated",
            Self::Misconfigured => "misconfigured",
            Self::Inaccessible => "inaccessible",
        }
    }
}

/// One observed tool: its §9.2 state, the version it reported, where it was
/// found, and the observation that produced the state.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ToolFact {
    /// The tool name as the diagnostics table of BS §9.2 writes it.
    pub tool: String,
    /// The per-tool diagnostic state.
    pub state: ToolState,
    /// The version string the tool reported, when it reported one.
    pub version: Option<String>,
    /// The absolute path or directory the observation used.
    pub path: Option<String>,
    /// What was observed, in one line, so the record is auditable.
    pub detail: Option<String>,
}

/// `EnvironmentCapabilityRecord` (build spec §79.2; `nirman-schemas.md` §1.46).
///
/// Host and target are explicit fields. No consumer may infer either one from
/// toolchain heuristics, directory layout, or conversation context (BS §79.2).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EnvironmentCapabilityRecord {
    /// `environment_id` field of the canonical record.
    pub environment_id: String,
    /// `host_platform` field of the canonical record.
    pub host_platform: String,
    /// `host_architecture` field of the canonical record.
    pub host_architecture: String,
    /// `target_platform` field of the canonical record.
    pub target_platform: String,
    /// `target_architecture` field of the canonical record.
    pub target_architecture: Vec<String>,
    /// `shell` field of the canonical record.
    pub shell: String,
    /// `compiler` field of the canonical record.
    pub compiler: Option<ToolFact>,
    /// `linker` field of the canonical record.
    pub linker: Option<ToolFact>,
    /// `sdk` field of the canonical record.
    pub sdk: Option<ToolFact>,
    /// `runtime` field of the canonical record.
    pub runtime: Option<ToolFact>,
    /// `build_tools` field of the canonical record.
    pub build_tools: Vec<ToolFact>,
    /// `installer_tools` field of the canonical record.
    pub installer_tools: Vec<ToolFact>,
    /// `native_dependencies` field of the canonical record.
    pub native_dependencies: Vec<ToolFact>,
    /// `tool_versions` field of the canonical record.
    pub tool_versions: BTreeMap<String, String>,
    /// `environment_fingerprint` field of the canonical record.
    pub environment_fingerprint: String,
    /// `capability_results` field of the canonical record.
    pub capability_results: BTreeMap<String, CapabilityState>,
    /// `security_software_interference` field of the canonical record.
    ///
    /// What active real-time scanning over the workspace, Gradle home, or
    /// toolchain directory means for this host (build spec §79.15): a
    /// performance consequence, never a failure and never silence. `None`
    /// when a probe did not observe security software.
    pub security_software_interference: Option<String>,
    /// `repair_attempts` field of the canonical record.
    pub repair_attempts: Vec<String>,
    /// `required_user_actions` field of the canonical record.
    pub required_user_actions: Vec<String>,
    /// `runtime_validation_available` field of the canonical record.
    pub runtime_validation_available: CapabilityState,
    /// `cross_compilation_available` field of the canonical record.
    pub cross_compilation_available: CapabilityState,
    /// `evidence_ids` field of the canonical record.
    pub evidence_ids: Vec<String>,
}

/// A defect that makes an `EnvironmentCapabilityRecord` unusable as the
/// observed basis for a capability classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvironmentDefect {
    /// `host_platform` is not the Windows host of BS §2 (ADR-108).
    NotTheWindowsHost,
    /// `host_architecture` is not the canonical `X64` (BS §79.17: Windows
    /// ARM64 is out of scope).
    UnsupportedHostArchitecture,
    /// The target is neither of the declared targets of the product scope
    /// (BS §2; TA §84.3: Android for generated applications, the Windows
    /// desktop host for Nirman itself).
    TargetNotDeclared,
    /// The record carries no environment fingerprint, so it cannot be bound to
    /// evidence.
    MissingFingerprint,
}

impl EnvironmentDefect {
    /// A stable code for logs and typed errors.
    pub fn code(self) -> &'static str {
        match self {
            Self::NotTheWindowsHost => "ENVIRONMENT_NOT_WINDOWS_HOST",
            Self::UnsupportedHostArchitecture => "ENVIRONMENT_HOST_ARCHITECTURE_UNSUPPORTED",
            Self::TargetNotDeclared => "ENVIRONMENT_TARGET_NOT_DECLARED",
            Self::MissingFingerprint => "ENVIRONMENT_FINGERPRINT_MISSING",
        }
    }
}

impl EnvironmentCapabilityRecord {
    /// Validate the record against the host and target invariants of BS §2 and
    /// §79.1.
    pub fn validate(&self) -> Result<(), EnvironmentDefect> {
        if !self.host_platform.eq_ignore_ascii_case("windows") {
            return Err(EnvironmentDefect::NotTheWindowsHost);
        }
        // BS §79.17: the host architecture token is `X64`. `x86_64` is the
        // guest ABI, not the host token, and is not an alias for it.
        if !self.host_architecture.eq_ignore_ascii_case("X64") {
            return Err(EnvironmentDefect::UnsupportedHostArchitecture);
        }
        // TA §84.3: `TargetPlatformResolver` "rejects a task whose target is
        // not a declared target of the product scope (Android for generated
        // applications; the Windows desktop host for Nirman itself)". The
        // record describes both lanes, so both targets are valid here.
        if !(self.target_platform.eq_ignore_ascii_case("android")
            || self.target_platform.eq_ignore_ascii_case("windows"))
        {
            return Err(EnvironmentDefect::TargetNotDeclared);
        }
        if self.environment_fingerprint.trim().is_empty() {
            return Err(EnvironmentDefect::MissingFingerprint);
        }
        Ok(())
    }

    /// The classification of one capability, if the preflight observed it.
    pub fn capability(&self, capability: &str) -> Option<CapabilityState> {
        self.capability_results.get(capability).copied()
    }
}

/// FNV-1a over the given parts, each closed by a boundary byte. The environment
/// fingerprint and the technology-plan fingerprint share this definition, so
/// the two bindings cannot drift apart.
pub fn fnv1a_hex(parts: &[&str]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// FNV-1a over the record's observed facts, in the order they are written. The
/// fingerprint is stable for a stable environment and changes when an observed
/// tool state or version changes, so evidence can be bound to it.
pub fn environment_fingerprint(facts: &[ToolFact], extra: &[(&str, &str)]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for fact in facts {
        feed(fact.tool.as_bytes());
        feed(&[1u8]);
        feed(fact.state.as_str().as_bytes());
        feed(&[1u8]);
        feed(fact.version.as_deref().unwrap_or("").as_bytes());
        feed(&[2u8]);
    }
    for (key, value) in extra {
        feed(key.as_bytes());
        feed(b"=");
        feed(value.as_bytes());
        feed(&[2u8]);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn windowed() -> EnvironmentCapabilityRecord {
        EnvironmentCapabilityRecord {
            host_platform: "windows".into(),
            host_architecture: "X64".into(),
            target_platform: "android".into(),
            environment_fingerprint: "0123456789abcdef".into(),
            ..EnvironmentCapabilityRecord::default()
        }
    }

    #[test]
    fn the_two_vocabularies_keep_their_canonical_tokens() {
        assert_eq!(CapabilityState::Available.as_str(), "AVAILABLE");
        assert_eq!(CapabilityState::Repairable.as_str(), "REPAIRABLE");
        assert_eq!(CapabilityState::UserRequired.as_str(), "USER_REQUIRED");
        assert_eq!(CapabilityState::Unavailable.as_str(), "UNAVAILABLE");
        assert_eq!(ToolState::Installed.as_str(), "installed");
        assert_eq!(ToolState::Missing.as_str(), "missing");
        assert_eq!(ToolState::Outdated.as_str(), "outdated");
        assert_eq!(ToolState::Misconfigured.as_str(), "misconfigured");
        assert_eq!(ToolState::Inaccessible.as_str(), "inaccessible");
    }

    #[test]
    fn only_available_and_repairable_admit_work() {
        assert!(CapabilityState::Available.admits_work());
        assert!(CapabilityState::Repairable.admits_work());
        assert!(!CapabilityState::UserRequired.admits_work());
        assert!(!CapabilityState::Unavailable.admits_work());
    }

    #[test]
    fn the_record_rejects_a_non_windows_host() {
        let mut record = windowed();
        record.host_platform = "linux".into();
        assert_eq!(record.validate(), Err(EnvironmentDefect::NotTheWindowsHost));
        assert_eq!(
            EnvironmentDefect::NotTheWindowsHost.code(),
            "ENVIRONMENT_NOT_WINDOWS_HOST"
        );
    }

    #[test]
    fn the_record_rejects_arm64_and_undeclared_targets() {
        let mut record = windowed();
        record.host_architecture = "aarch64".into();
        assert_eq!(
            record.validate(),
            Err(EnvironmentDefect::UnsupportedHostArchitecture)
        );
        // `x86_64` is the guest ABI, not an alias for the host token `X64`.
        let mut record = windowed();
        record.host_architecture = "x86_64".into();
        assert_eq!(
            record.validate(),
            Err(EnvironmentDefect::UnsupportedHostArchitecture)
        );
        let mut record = windowed();
        record.target_platform = "linux".into();
        assert_eq!(record.validate(), Err(EnvironmentDefect::TargetNotDeclared));
        assert_eq!(
            EnvironmentDefect::TargetNotDeclared.code(),
            "ENVIRONMENT_TARGET_NOT_DECLARED"
        );
    }

    #[test]
    fn the_windows_self_build_target_lane_is_accepted() {
        // TA §84.3 declares the Windows desktop host a target for Nirman's own
        // artifacts, so a Windows target is not a defect.
        let mut record = windowed();
        record.target_platform = "Windows".into();
        assert_eq!(record.validate(), Ok(()));
    }

    #[test]
    fn the_record_rejects_a_missing_fingerprint() {
        let mut record = windowed();
        record.environment_fingerprint.clear();
        assert_eq!(
            record.validate(),
            Err(EnvironmentDefect::MissingFingerprint)
        );
    }

    #[test]
    fn the_valid_windowed_record_passes() {
        assert_eq!(windowed().validate(), Ok(()));
    }

    #[test]
    fn the_fingerprint_follows_the_observed_facts() {
        let fact = |state: ToolState, version: &str| ToolFact {
            tool: "java".into(),
            state,
            version: Some(version.into()),
            path: None,
            detail: None,
        };
        let first = environment_fingerprint(&[fact(ToolState::Installed, "21.0.5")], &[]);
        let again = environment_fingerprint(&[fact(ToolState::Installed, "21.0.5")], &[]);
        let version_changed = environment_fingerprint(&[fact(ToolState::Installed, "17.0.1")], &[]);
        let state_changed = environment_fingerprint(&[fact(ToolState::Outdated, "21.0.5")], &[]);
        assert_eq!(
            first, again,
            "the fingerprint is stable for a stable environment"
        );
        assert_ne!(
            first, version_changed,
            "a version change must change the fingerprint"
        );
        assert_ne!(
            first, state_changed,
            "a state change must change the fingerprint"
        );
        assert_eq!(first.len(), 16);
    }
}
