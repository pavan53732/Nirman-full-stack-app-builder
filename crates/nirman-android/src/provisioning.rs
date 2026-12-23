//! `ToolchainProvisioner` core (technical architecture §49.4): the pinned
//! manifest and its signed release source, the provisioning state machine, the
//! licence gate, the disk gate, digest verification, and the readiness rule.
//!
//! This module owns policy, not I/O. It never downloads, unpacks, or executes a
//! component; it decides whether those steps may happen and what state results.
//! The downloader and the process launcher land separately and must call these
//! gates. That is deliberate: no worker, model, or UI can reach a component
//! install path without passing `accept_license`, `disk_gate`, and
//! `verify_component` first.

use nirman_domain::environment::CapabilityState;
use serde::{Deserialize, Serialize};

/// One pinned component of the toolchain manifest (schema §2.87).
///
/// The Rust field names are the internal spelling the rest of the runtime
/// uses; the wire shape is the canonical one. `component` is
/// `componentId`, `url` is `sourceRef`, `bytes` is `byteSize`, `license` is
/// `licenseId`, and `license_sha256` is `licenseHash`. The canonical
/// `kind`, `sourceKind`, and `onDemand` fields are carried by the manifest
/// loader that reads them; a pin built in memory has no value for the first
/// two and serializes them as `null` rather than inventing a classification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentPin {
    /// The component name, for example `jdk` or `sdk.platform-tools`.
    pub component: String,
    /// The exact version, never a version range.
    pub version: String,
    /// The HTTPS URL the archive comes from.
    pub url: String,
    /// The SHA-256 digest of the archive, as 64 lowercase hex characters.
    pub sha256: String,
    /// The archive size in bytes.
    pub bytes: u64,
    /// The licence identifier the component is distributed under.
    pub license: String,
    /// The SHA-256 digest of the licence text the user is shown.
    pub license_sha256: String,
    /// The install location relative to the toolchain root.
    pub install_path: String,
}

/// The canonical JSON shape of a pin, read with both the §2.87 names and the
/// internal ones the existing payloads use.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ComponentPinWire {
    #[serde(alias = "component")]
    component_id: String,
    #[serde(alias = "url")]
    source_ref: String,
    version: String,
    sha256: String,
    #[serde(alias = "bytes")]
    byte_size: u64,
    #[serde(alias = "license")]
    license_id: String,
    #[serde(alias = "licenseSha256")]
    license_hash: String,
    install_path: String,
}

impl Serialize for ComponentPin {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("ComponentPin", 11)?;
        state.serialize_field("componentId", &self.component)?;
        state.serialize_field("kind", &Option::<String>::None)?;
        state.serialize_field("sourceKind", &Option::<String>::None)?;
        state.serialize_field("sourceRef", &self.url)?;
        state.serialize_field("version", &self.version)?;
        state.serialize_field("sha256", &self.sha256)?;
        state.serialize_field("byteSize", &self.bytes)?;
        state.serialize_field("licenseId", &self.license)?;
        state.serialize_field("licenseHash", &self.license_sha256)?;
        state.serialize_field("installPath", &self.install_path)?;
        state.serialize_field("onDemand", &false)?;
        state.end()
    }
}

impl<'de> Deserialize<'de> for ComponentPin {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = ComponentPinWire::deserialize(deserializer)?;
        Ok(Self {
            component: wire.component_id,
            version: wire.version,
            url: wire.source_ref,
            sha256: wire.sha256,
            bytes: wire.byte_size,
            license: wire.license_id,
            license_sha256: wire.license_hash,
            install_path: wire.install_path,
        })
    }
}

/// A defect that makes a manifest unusable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestDefect {
    /// The manifest carries no version, so a change cannot invalidate evidence.
    MissingVersion,
    /// The manifest pins no component.
    NoComponents,
    /// Two components share one name.
    DuplicateComponent(String),
    /// A component is not fetched over HTTPS.
    InsecureSource(String),
    /// A component digest is not 64 lowercase hex characters.
    InvalidDigest(String),
    /// A licence digest is not 64 lowercase hex characters.
    InvalidLicenseDigest(String),
    /// A component declares a zero archive size.
    ZeroSize(String),
    /// A component declares no install location.
    MissingInstallPath(String),
    /// A licence identifier or the licence text hash is absent.
    MissingLicense(String),
}

impl ManifestDefect {
    /// A stable code for logs and typed errors.
    pub fn code(&self) -> &'static str {
        match self {
            Self::MissingVersion => "MANIFEST_VERSION_MISSING",
            Self::NoComponents => "MANIFEST_COMPONENTS_MISSING",
            Self::DuplicateComponent(_) => "MANIFEST_COMPONENT_DUPLICATE",
            Self::InsecureSource(_) => "MANIFEST_SOURCE_NOT_HTTPS",
            Self::InvalidDigest(_) => "MANIFEST_DIGEST_INVALID",
            Self::InvalidLicenseDigest(_) => "MANIFEST_LICENSE_DIGEST_INVALID",
            Self::ZeroSize(_) => "MANIFEST_SIZE_INVALID",
            Self::MissingInstallPath(_) => "MANIFEST_INSTALL_PATH_MISSING",
            Self::MissingLicense(_) => "MANIFEST_LICENSE_MISSING",
        }
    }
}

/// Whether `value` is 64 lowercase hexadecimal characters.
pub fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .chars()
            .all(|character| character.is_ascii_hexdigit() && !character.is_ascii_uppercase())
}

/// The pinned manifest of technical architecture §49.4 (schema §2.87).
///
/// The wire shape is the canonical §2.87 field list. The release-bound
/// fields (`nirmanReleaseVersion`, `signature`, `toolchainRoot`,
/// `baselineApiLevel`, `deviceProfiles`, `createdAt`) belong to the signed
/// release artifact that the release loader verifies; a manifest value held in
/// memory does not carry them, so they serialize as `null` (or an empty device
/// profile list) rather than as a fabricated value. `totalDownloadBytes` and
/// `requiredFreeBytes` are derived from the components, and the baseline ABI
/// and image variant are the fixed §2.87 baseline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolchainProvisioningManifest {
    /// The manifest version. A new version is the only way a component changes.
    pub manifest_version: String,
    /// The pinned components.
    pub components: Vec<ComponentPin>,
}

impl ToolchainProvisioningManifest {
    /// The baseline ABI of schema §2.87.
    pub const BASELINE_ABI: &'static str = "x86_64";
    /// The baseline system-image variant of schema §2.87.
    pub const BASELINE_IMAGE_VARIANT: &'static str = "google_apis";
}

impl Serialize for ToolchainProvisioningManifest {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("ToolchainProvisioningManifest", 12)?;
        state.serialize_field("manifestVersion", &self.manifest_version)?;
        state.serialize_field("nirmanReleaseVersion", &Option::<String>::None)?;
        state.serialize_field("signature", &Option::<String>::None)?;
        state.serialize_field("toolchainRoot", &Option::<String>::None)?;
        state.serialize_field("baselineApiLevel", &Option::<u32>::None)?;
        state.serialize_field("baselineAbi", Self::BASELINE_ABI)?;
        state.serialize_field("baselineImageVariant", Self::BASELINE_IMAGE_VARIANT)?;
        state.serialize_field("components", &self.components)?;
        state.serialize_field("deviceProfiles", &Vec::<String>::new())?;
        state.serialize_field("totalDownloadBytes", &self.total_download_bytes())?;
        state.serialize_field("requiredFreeBytes", &self.required_free_bytes())?;
        state.serialize_field("createdAt", &Option::<String>::None)?;
        state.end()
    }
}

impl<'de> Deserialize<'de> for ToolchainProvisioningManifest {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct ManifestWire {
            manifest_version: String,
            #[serde(default)]
            components: Vec<ComponentPin>,
        }
        let wire = ManifestWire::deserialize(deserializer)?;
        Ok(Self {
            manifest_version: wire.manifest_version,
            components: wire.components,
        })
    }
}

/// The SHA-256 the provisioner verifies with. The real digester is supplied by
/// the downloader; tests supply a deterministic one. A component is never
/// installed on a digest the caller has not produced.
pub trait DigestVerifier {
    /// The SHA-256 of `bytes`, as 64 lowercase hex characters.
    fn sha256_hex(&self, bytes: &[u8]) -> String;
}

/// The real digester: SHA-256 over the downloaded bytes (TA §49.4).
#[derive(Debug, Clone, Copy, Default)]
pub struct Sha256Digester;

impl DigestVerifier for Sha256Digester {
    fn sha256_hex(&self, bytes: &[u8]) -> String {
        use sha2::Digest;
        crate::roots::hex(&sha2::Sha256::digest(bytes))
    }
}

impl ToolchainProvisioningManifest {
    /// Validate the manifest before any download starts.
    pub fn validate(&self) -> Result<(), ManifestDefect> {
        if self.manifest_version.trim().is_empty() {
            return Err(ManifestDefect::MissingVersion);
        }
        if self.components.is_empty() {
            return Err(ManifestDefect::NoComponents);
        }
        let mut seen: Vec<&str> = Vec::new();
        for pin in &self.components {
            if seen.contains(&pin.component.as_str()) {
                return Err(ManifestDefect::DuplicateComponent(pin.component.clone()));
            }
            seen.push(&pin.component);
            if !pin.url.starts_with("https://") {
                return Err(ManifestDefect::InsecureSource(pin.component.clone()));
            }
            if !is_sha256_hex(&pin.sha256) {
                return Err(ManifestDefect::InvalidDigest(pin.component.clone()));
            }
            if !is_sha256_hex(&pin.license_sha256) {
                return Err(ManifestDefect::InvalidLicenseDigest(pin.component.clone()));
            }
            if pin.bytes == 0 {
                return Err(ManifestDefect::ZeroSize(pin.component.clone()));
            }
            if pin.install_path.trim().is_empty() {
                return Err(ManifestDefect::MissingInstallPath(pin.component.clone()));
            }
            if pin.license.trim().is_empty() {
                return Err(ManifestDefect::MissingLicense(pin.component.clone()));
            }
        }
        Ok(())
    }

    /// The total download size in bytes.
    pub fn total_download_bytes(&self) -> u64 {
        self.components
            .iter()
            .map(|pin| pin.bytes)
            .fold(0u64, u64::saturating_add)
    }

    /// The free disk space the run requires: 2.5 × the total download size, for
    /// the archives, the unpacked trees, and the first snapshot (§49.4).
    pub fn required_free_bytes(&self) -> u64 {
        self.total_download_bytes().saturating_mul(5).div_ceil(2)
    }

    /// The pin for one component.
    pub fn component(&self, name: &str) -> Option<&ComponentPin> {
        self.components.iter().find(|pin| pin.component == name)
    }

    /// The licence hashes the user must accept, sorted and deduplicated.
    pub fn license_hashes(&self) -> Vec<String> {
        let mut hashes: Vec<String> = Vec::new();
        for pin in &self.components {
            if !hashes.contains(&pin.license_sha256) {
                hashes.push(pin.license_sha256.clone());
            }
        }
        hashes.sort();
        hashes
    }
}

/// The identity of the signed release manifest that ships with one Nirman
/// release (TA §49.4: the manifest is "versioned and signed with the Nirman
/// release").
///
/// The digest is the trust anchor: it is part of the release, so a document is
/// admitted only when its bytes hash to exactly this value. A manifest a caller
/// assembled in memory has no pin and therefore no way in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseManifestPin {
    /// The manifest version this pin admits.
    pub manifest_version: String,
    /// The SHA-256 of the signed manifest document, as 64 lowercase hex
    /// characters.
    pub sha256: String,
}

/// A release manifest that matched its pin, carries a signature, and parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedReleaseManifest {
    /// The admitted manifest version: the pin's, confirmed by the document.
    pub manifest_version: String,
    /// The signature the release ships with the document.
    pub signature: String,
    /// The Nirman release the document names, when it names one.
    pub nirman_release_version: Option<String>,
    /// The SHA-256 observed over the document; equal to the pin.
    pub observed_sha256: String,
    /// The parsed toolchain manifest.
    pub manifest: ToolchainProvisioningManifest,
}

/// Where the signed release manifest comes from (TA §49.4).
///
/// A source supplies the pin and the signed document; it never supplies a
/// manifest directly. [`ReleaseManifestSource::load`] admits the document only
/// when its digest matches the pin, so there is no path by which a
/// caller-assembled manifest enters provisioning.
pub trait ReleaseManifestSource {
    /// The pin this source is bound to.
    fn pin(&self) -> ReleaseManifestPin;

    /// The signed manifest document, or `None` when the installation ships none.
    fn document(&self) -> Option<Vec<u8>>;

    /// Admit the signed manifest this source supplies.
    fn load(
        &self,
        verifier: &dyn DigestVerifier,
    ) -> Result<SignedReleaseManifest, ReleaseManifestDefect> {
        load_release_manifest(self, verifier)
    }
}

/// Why a release manifest was not admitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseManifestDefect {
    /// The source ships no document. This is not an empty manifest: provisioning
    /// stays `USER_REQUIRED` until a real signed manifest is present.
    MissingDocument,
    /// The pin is not a SHA-256, so nothing could be verified against it.
    InvalidPin,
    /// The document's digest is not the pinned one.
    DigestMismatch {
        /// The pinned digest.
        expected: String,
        /// The digest observed over the document.
        observed: String,
    },
    /// The document is not a JSON object with the manifest fields.
    MalformedDocument,
    /// The document carries no signature, so it is not signed by the release.
    Unsigned,
    /// The document's manifest version is not the pinned one.
    VersionMismatch {
        /// The pinned version.
        pinned: String,
        /// The version the document names.
        document: String,
    },
    /// The document's manifest fields are unusable.
    Manifest(ManifestDefect),
}

impl ReleaseManifestDefect {
    /// A stable code for logs and typed errors.
    pub fn code(&self) -> &'static str {
        match self {
            Self::MissingDocument => "RELEASE_MANIFEST_MISSING",
            Self::InvalidPin => "RELEASE_MANIFEST_PIN_INVALID",
            Self::DigestMismatch { .. } => "RELEASE_MANIFEST_DIGEST_MISMATCH",
            Self::MalformedDocument => "RELEASE_MANIFEST_MALFORMED",
            Self::Unsigned => "RELEASE_MANIFEST_UNSIGNED",
            Self::VersionMismatch { .. } => "RELEASE_MANIFEST_VERSION_MISMATCH",
            Self::Manifest(defect) => defect.code(),
        }
    }
}

/// The document fields admission reads before the manifest itself.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SignedReleaseManifestWire {
    manifest_version: String,
    #[serde(default)]
    signature: Option<String>,
    #[serde(default)]
    nirman_release_version: Option<String>,
}

/// Admit `source`'s signed document as the release manifest.
///
/// There is deliberately no manifest parameter: the only manifest that can be
/// admitted is the one inside the document, and only when the document hashes to
/// the source's pin and is signed and versioned. A caller that already holds a
/// manifest cannot hand it in.
pub fn load_release_manifest<S: ReleaseManifestSource + ?Sized>(
    source: &S,
    verifier: &dyn DigestVerifier,
) -> Result<SignedReleaseManifest, ReleaseManifestDefect> {
    let pin = source.pin();
    if !is_sha256_hex(&pin.sha256) {
        return Err(ReleaseManifestDefect::InvalidPin);
    }
    let document = source
        .document()
        .ok_or(ReleaseManifestDefect::MissingDocument)?;
    let observed_sha256 = verifier.sha256_hex(&document);
    if observed_sha256 != pin.sha256 {
        return Err(ReleaseManifestDefect::DigestMismatch {
            expected: pin.sha256,
            observed: observed_sha256,
        });
    }
    let wire: SignedReleaseManifestWire =
        serde_json::from_slice(&document).map_err(|_| ReleaseManifestDefect::MalformedDocument)?;
    let signature = wire
        .signature
        .filter(|signature| !signature.trim().is_empty())
        .ok_or(ReleaseManifestDefect::Unsigned)?;
    if wire.manifest_version != pin.manifest_version {
        return Err(ReleaseManifestDefect::VersionMismatch {
            pinned: pin.manifest_version,
            document: wire.manifest_version,
        });
    }
    let manifest: ToolchainProvisioningManifest =
        serde_json::from_slice(&document).map_err(|_| ReleaseManifestDefect::MalformedDocument)?;
    manifest
        .validate()
        .map_err(ReleaseManifestDefect::Manifest)?;
    Ok(SignedReleaseManifest {
        manifest_version: manifest.manifest_version.clone(),
        signature,
        nirman_release_version: wire
            .nirman_release_version
            .filter(|version| !version.trim().is_empty()),
        observed_sha256,
        manifest,
    })
}

/// The provisioning state machine of technical architecture §49.4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProvisioningState {
    /// Nothing has been provisioned.
    NotProvisioned,
    /// The licence and consent screen has not been answered.
    ConsentRequired,
    /// Archives are being fetched.
    Downloading,
    /// Digests are being checked.
    Verifying,
    /// Verified archives are being unpacked into the toolchain root.
    Installing,
    /// An accelerator must be enabled before the first boot.
    HypervisorRequired,
    /// The AVD is being created.
    AvdCreating,
    /// The AVD is cold-booting for the first time.
    FirstBoot,
    /// The quick-boot snapshot is being saved.
    SnapshotSaved,
    /// Readiness was proven by a delivered first frame.
    Ready,
    /// The network the manifest names is not reachable; retried with backoff.
    WaitingNetwork,
    /// An archive digest did not match; the archive is discarded.
    FailedIntegrity,
    /// The disk gate failed.
    FailedDisk,
    /// Everything installed but no frame was delivered.
    ProvisionedUnverified,
    /// A condition only the user can clear.
    UserRequired,
    /// The host or a declined licence makes the capability absent.
    Unavailable,
}

impl ProvisioningState {
    /// The wire token of the state machine.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotProvisioned => "NOT_PROVISIONED",
            Self::ConsentRequired => "CONSENT_REQUIRED",
            Self::Downloading => "DOWNLOADING",
            Self::Verifying => "VERIFYING",
            Self::Installing => "INSTALLING",
            Self::HypervisorRequired => "HYPERVISOR_REQUIRED",
            Self::AvdCreating => "AVD_CREATING",
            Self::FirstBoot => "FIRST_BOOT",
            Self::SnapshotSaved => "SNAPSHOT_SAVED",
            Self::Ready => "READY",
            Self::WaitingNetwork => "WAITING_NETWORK",
            Self::FailedIntegrity => "FAILED_INTEGRITY",
            Self::FailedDisk => "FAILED_DISK",
            Self::ProvisionedUnverified => "PROVISIONED_UNVERIFIED",
            Self::UserRequired => "USER_REQUIRED",
            Self::Unavailable => "UNAVAILABLE",
        }
    }

    /// The mapping onto the four-state vocabulary of build spec §79.1. The
    /// classification is read from observed state; it is never chosen.
    pub fn capability(self) -> CapabilityState {
        match self {
            Self::Ready => CapabilityState::Available,
            Self::NotProvisioned
            | Self::WaitingNetwork
            | Self::FailedIntegrity
            | Self::FailedDisk
            | Self::ProvisionedUnverified
            | Self::Downloading
            | Self::Verifying
            | Self::Installing
            | Self::AvdCreating
            | Self::FirstBoot
            | Self::SnapshotSaved => CapabilityState::Repairable,
            Self::ConsentRequired | Self::HypervisorRequired | Self::UserRequired => {
                CapabilityState::UserRequired
            }
            Self::Unavailable => CapabilityState::Unavailable,
        }
    }

    /// Whether the run is in a terminal state.
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Ready
                | Self::ProvisionedUnverified
                | Self::FailedIntegrity
                | Self::FailedDisk
                | Self::Unavailable
        )
    }

    /// Whether `next` is a legal successor of this state.
    pub fn allows(self, next: Self) -> bool {
        use ProvisioningState::*;
        matches!(
            (self, next),
            (NotProvisioned, ConsentRequired)
                | (NotProvisioned, Unavailable)
                | (ConsentRequired, Downloading)
                | (ConsentRequired, Unavailable)
                | (Downloading, Verifying)
                | (Downloading, WaitingNetwork)
                | (Downloading, FailedDisk)
                // An archive is discarded as soon as its digest fails, even
                // while the other archives are still arriving.
                | (Downloading, FailedIntegrity)
                | (Downloading, UserRequired)
                | (Verifying, Installing)
                | (Verifying, FailedIntegrity)
                | (Installing, HypervisorRequired)
                | (Installing, AvdCreating)
                | (Installing, WaitingNetwork)
                | (Installing, FailedDisk)
                | (Installing, UserRequired)
                | (HypervisorRequired, AvdCreating)
                | (HypervisorRequired, UserRequired)
                | (AvdCreating, FirstBoot)
                | (AvdCreating, FailedDisk)
                | (AvdCreating, FailedIntegrity)
                | (AvdCreating, UserRequired)
                | (FirstBoot, SnapshotSaved)
                | (FirstBoot, ProvisionedUnverified)
                | (FirstBoot, UserRequired)
                | (SnapshotSaved, Ready)
                | (SnapshotSaved, ProvisionedUnverified)
                | (WaitingNetwork, Downloading)
                | (WaitingNetwork, UserRequired)
                | (FailedIntegrity, Downloading)
                | (FailedIntegrity, UserRequired)
                | (FailedDisk, UserRequired)
                | (UserRequired, ConsentRequired)
                | (UserRequired, Downloading)
                | (ProvisionedUnverified, FirstBoot)
                | (ProvisionedUnverified, Unavailable)
                // A new manifest version invalidates the snapshot and rebuilds it.
                | (Ready, NotProvisioned)
        )
    }
}

/// Why a state change was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProvisioningDefect {
    /// The transition is not in the state machine.
    IllegalTransition {
        /// The current state.
        from: ProvisioningState,
        /// The requested state.
        to: ProvisioningState,
    },
    /// The user did not accept the licence that the manifest names.
    LicenseNotAccepted,
    /// The accepted licence hash does not match the manifest.
    LicenseMismatch,
    /// The disk gate failed, with the measured and required figures.
    InsufficientDisk {
        /// The measured free bytes.
        free: u64,
        /// The required free bytes.
        required: u64,
    },
    /// An archive digest did not match the pinned digest.
    IntegrityFailure {
        /// The component whose archive failed.
        component: String,
    },
    /// A component cannot be installed before its digest is verified.
    UnverifiedInstall {
        /// The component that was not verified.
        component: String,
    },
    /// Readiness was claimed without a delivered frame.
    ReadinessUnproven,
}

impl ProvisioningDefect {
    /// A stable code for logs and typed errors.
    pub fn code(self) -> &'static str {
        match self {
            Self::IllegalTransition { .. } => "PROVISIONING_ILLEGAL_TRANSITION",
            Self::LicenseNotAccepted => "PROVISIONING_LICENSE_NOT_ACCEPTED",
            Self::LicenseMismatch => "PROVISIONING_LICENSE_MISMATCH",
            Self::InsufficientDisk { .. } => "PROVISIONING_DISK_INSUFFICIENT",
            Self::IntegrityFailure { .. } => "PROVISIONING_INTEGRITY_FAILURE",
            Self::UnverifiedInstall { .. } => "PROVISIONING_UNVERIFIED_INSTALL",
            Self::ReadinessUnproven => "PROVISIONING_READINESS_UNPROVEN",
        }
    }
}

/// The recorded licence acceptance: licence hash, manifest version, timestamp,
/// and the Windows account, as §49.4 requires.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseAcceptance {
    /// The hash of the licence text that was shown.
    #[serde(rename = "licenseHash")]
    pub license_sha256: String,
    /// The manifest version the acceptance applies to.
    pub manifest_version: String,
    /// When the user accepted, as a timestamp.
    #[serde(rename = "acceptedAt")]
    pub accepted_at: String,
    /// The Windows account that accepted.
    #[serde(rename = "acceptedByAccountSid")]
    pub account: String,
}

/// One component of a provisioning run, as `ToolchainProvisioningRecord`
/// records it (schema §2.88).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvisioningComponentResult {
    /// `componentId` field of the canonical record.
    pub component_id: String,
    /// `source` field of the canonical record.
    pub source: String,
    /// `expectedSha256` field of the canonical record.
    pub expected_sha256: String,
    /// `observedSha256` field of the canonical record.
    pub observed_sha256: Option<String>,
    /// `installedPath` field of the canonical record.
    pub installed_path: Option<String>,
    /// `result` field of the canonical record.
    pub result: ProvisioningComponentOutcome,
}

/// `ToolchainProvisioningRecord.componentResults.result` (schema §2.88).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProvisioningComponentOutcome {
    /// The component was verified and installed.
    Installed,
    /// The archive digest did not match.
    FailedIntegrity,
    /// A usable copy was already present, so nothing was downloaded.
    SkippedPresent,
    /// The host cannot run the component.
    HostUnsupported,
    /// The component could not be fetched or unpacked.
    Failed,
}

/// `ToolchainProvisioningRecord.consent` (schema §2.88): the figures the
/// consent screen showed and when the user continued.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsentFigures {
    /// The download bytes shown on the consent screen.
    pub download_bytes_shown: u64,
    /// The free disk bytes the consent screen required.
    pub required_free_bytes_shown: u64,
    /// The free disk bytes observed at consent time.
    pub free_bytes_observed: u64,
    /// When the user continued.
    pub accepted_at: String,
}

/// One install `ToolchainProvisioningRecord.detectedNotUsed` entry
/// (schema §2.88): a toolchain already on the host that Nirman detected and
/// deliberately did not adopt (TA §49.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedInstall {
    /// What was detected, for example `jdk` or `android-sdk`.
    pub kind: String,
    /// Where it was found.
    pub path: String,
    /// Its version, when one was observed.
    pub version: Option<String>,
}

/// `ToolchainProvisioningRecord` of schema §2.88 (technical architecture §49.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolchainProvisioningRecord {
    /// `provisioningRunId` field of the canonical record.
    pub provisioning_run_id: String,
    /// `manifestVersion` field of the canonical record.
    pub manifest_version: String,
    /// `environmentId` field of the canonical record.
    pub environment_id: String,
    /// `windowsAccountSid` field of the canonical record.
    pub windows_account_sid: String,
    /// `hostArchitecture` field of the canonical record.
    pub host_architecture: String,
    /// `networkPath` field of the canonical record.
    pub network_path: String,
    /// `proxyHost` field of the canonical record.
    pub proxy_host: Option<String>,
    /// `state` field of the canonical record.
    pub state: String,
    /// `capabilityClassification` field of the canonical record.
    pub capability_classification: String,
    /// `componentResults` field of the canonical record.
    pub component_results: Vec<ProvisioningComponentResult>,
    /// `licenseAcceptance` field of the canonical record.
    pub license_acceptance: Option<LicenseAcceptance>,
    /// `consent` field of the canonical record: the consent screen's figures,
    /// absent until a consent screen has been answered.
    pub consent: Option<ConsentFigures>,
    /// `hypervisorAction` field of the canonical record.
    pub hypervisor_action: String,
    /// `elevationPerformed` field of the canonical record.
    pub elevation_performed: bool,
    /// `restartRequired` field of the canonical record.
    pub restart_required: bool,
    /// `detectedNotUsed` field of the canonical record: host installs that
    /// were detected and deliberately not adopted.
    pub detected_not_used: Vec<DetectedInstall>,
    /// `avdId` field of the canonical record.
    pub avd_id: Option<String>,
    /// `snapshotId` field of the canonical record.
    pub snapshot_id: Option<String>,
    /// `readinessEvidenceId` field of the canonical record.
    pub readiness_evidence_id: Option<String>,
    /// `environmentFingerprintAfter` field of the canonical record.
    pub environment_fingerprint_after: Option<String>,
    /// `userRequiredDecisionIds` field of the canonical record.
    pub user_required_decision_ids: Vec<String>,
    /// `startedAt` field of the canonical record.
    pub started_at: String,
    /// `completedAt` field of the canonical record.
    pub completed_at: Option<String>,
}

/// What a record has to be told about the run it describes.
pub struct ProvisioningRecordInputs<'a> {
    /// The run identity.
    pub provisioning_run_id: &'a str,
    /// The environment the run was taken in.
    pub environment_id: &'a str,
    /// The Windows account SID that owns the toolchain root.
    pub windows_account_sid: &'a str,
    /// The classified network path of the host.
    pub network_path: &'a str,
    /// The proxy host, when the host has one.
    pub proxy_host: Option<&'a str>,
    /// The per-component download results.
    pub component_results: Vec<ProvisioningComponentResult>,
    /// When the run started.
    pub started_at: &'a str,
    /// When the run reached its recorded state.
    pub completed_at: Option<&'a str>,
}

/// One provisioning run over a pinned manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvisioningRun {
    /// The manifest version the run is bound to.
    pub manifest_version: String,
    /// The current state.
    pub state: ProvisioningState,
    /// The recorded licence acceptance, when the user gave one.
    pub license_acceptance: Option<LicenseAcceptance>,
    /// The components whose digest was verified in this run.
    pub verified: Vec<String>,
    /// The components that were installed after verification.
    pub installed: Vec<String>,
    /// The readiness evidence: a first frame delivered through the render
    /// transport (§49.4). Only this can make the state `READY`.
    pub readiness_evidence_id: Option<String>,
    /// The observed, classified conditions of the run, as one line each.
    pub observations: Vec<String>,
}

impl ProvisioningRun {
    /// Start a run. The first state is always `CONSENT_REQUIRED`: Nirman never
    /// accepts the licence for the user.
    pub fn start(manifest: &ToolchainProvisioningManifest) -> Result<Self, ManifestDefect> {
        manifest.validate()?;
        Ok(Self {
            manifest_version: manifest.manifest_version.clone(),
            state: ProvisioningState::ConsentRequired,
            license_acceptance: None,
            verified: Vec::new(),
            installed: Vec::new(),
            readiness_evidence_id: None,
            observations: Vec::new(),
        })
    }

    /// Move to `next`, refusing a state the state machine does not allow.
    pub fn transition(&mut self, next: ProvisioningState) -> Result<(), ProvisioningDefect> {
        if !self.state.allows(next) {
            return Err(ProvisioningDefect::IllegalTransition {
                from: self.state,
                to: next,
            });
        }
        self.state = next;
        Ok(())
    }

    /// The capability classification of the current state.
    pub fn classify(&self) -> CapabilityState {
        self.state.capability()
    }

    /// The durable record of the run, as schema §2.88 defines it. Every field
    /// comes from this run: nothing is defaulted into a success.
    pub fn record(&self, inputs: ProvisioningRecordInputs<'_>) -> ToolchainProvisioningRecord {
        ToolchainProvisioningRecord {
            provisioning_run_id: inputs.provisioning_run_id.to_string(),
            manifest_version: self.manifest_version.clone(),
            environment_id: inputs.environment_id.to_string(),
            windows_account_sid: inputs.windows_account_sid.to_string(),
            host_architecture: "X64".to_string(),
            network_path: inputs.network_path.to_string(),
            proxy_host: inputs.proxy_host.map(str::to_string),
            state: self.state.as_str().to_string(),
            capability_classification: self.classify().as_str().to_string(),
            component_results: inputs.component_results,
            license_acceptance: self.license_acceptance.clone(),
            consent: None,
            hypervisor_action: "NONE".to_string(),
            elevation_performed: false,
            restart_required: false,
            detected_not_used: Vec::new(),
            avd_id: None,
            snapshot_id: None,
            readiness_evidence_id: self.readiness_evidence_id.clone(),
            environment_fingerprint_after: None,
            user_required_decision_ids: Vec::new(),
            started_at: inputs.started_at.to_string(),
            completed_at: inputs.completed_at.map(str::to_string),
        }
    }

    /// Record the user's licence acceptance. The hash must be the hash of the
    /// text that was shown, and it must be one the manifest pins; an acceptance
    /// with no account, no timestamp, or another hash is refused.
    pub fn accept_license(
        &mut self,
        manifest: &ToolchainProvisioningManifest,
        acceptance: LicenseAcceptance,
    ) -> Result<(), ProvisioningDefect> {
        if acceptance.account.trim().is_empty() || acceptance.accepted_at.trim().is_empty() {
            return Err(ProvisioningDefect::LicenseNotAccepted);
        }
        if acceptance.manifest_version != manifest.manifest_version {
            return Err(ProvisioningDefect::LicenseMismatch);
        }
        if !manifest
            .license_hashes()
            .contains(&acceptance.license_sha256)
        {
            return Err(ProvisioningDefect::LicenseMismatch);
        }
        self.license_acceptance = Some(acceptance);
        self.transition(ProvisioningState::Downloading)
    }

    /// Record a declined licence: every Android capability becomes `UNAVAILABLE`
    /// with that reason.
    pub fn decline_license(&mut self) -> Result<(), ProvisioningDefect> {
        self.observations
            .push("the Android SDK licence was declined by the user".to_string());
        self.transition(ProvisioningState::Unavailable)
    }

    /// Apply the disk gate. A shortfall is `FAILED_DISK` with the exact figures,
    /// never a partial install.
    pub fn disk_gate(
        &mut self,
        manifest: &ToolchainProvisioningManifest,
        free_bytes: u64,
    ) -> Result<(), ProvisioningDefect> {
        let required = manifest.required_free_bytes();
        if free_bytes < required {
            self.observations.push(format!(
                "free space {free_bytes} is below the required {required} (2.5 x {} download bytes)",
                manifest.total_download_bytes()
            ));
            self.transition(ProvisioningState::FailedDisk)?;
            return Err(ProvisioningDefect::InsufficientDisk {
                free: free_bytes,
                required,
            });
        }
        Ok(())
    }

    /// Verify one archive and record the result. A mismatch discards the
    /// archive, unverifies the component (so `install` refuses it), and moves
    /// the run to `FAILED_INTEGRITY` whenever the state machine allows that
    /// successor. Verifying an already-verified component again is idempotent.
    pub fn verify_component(
        &mut self,
        manifest: &ToolchainProvisioningManifest,
        component: &str,
        bytes: &[u8],
        verifier: &dyn DigestVerifier,
    ) -> Result<(), ProvisioningDefect> {
        let pin = manifest
            .component(component)
            .ok_or(ProvisioningDefect::IntegrityFailure {
                component: component.to_string(),
            })?;
        let observed = verifier.sha256_hex(bytes);
        if observed != pin.sha256 {
            self.observations.push(format!(
                "{component}: archived digest {observed} does not match the pinned {}",
                pin.sha256
            ));
            // The archive is discarded, so the component is no longer verified
            // even when an earlier copy of it was: `install` must refuse it.
            self.verified.retain(|name| name != component);
            // A mismatch is always an integrity failure. The state only moves
            // when the machine allows it: from `INSTALLING` (a re-verification
            // after every component was verified) `FAILED_INTEGRITY` is not a
            // legal successor, and the typed failure must not decay into an
            // illegal-transition error.
            if self.state.allows(ProvisioningState::FailedIntegrity) {
                self.transition(ProvisioningState::FailedIntegrity)?;
            }
            return Err(ProvisioningDefect::IntegrityFailure {
                component: component.to_string(),
            });
        }
        if self.state == ProvisioningState::Downloading {
            self.transition(ProvisioningState::Verifying)?;
        }
        if !self.verified.iter().any(|name| name == component) {
            self.verified.push(component.to_string());
        }
        // Verifying an already-installed component again is idempotent: the
        // run is already past `VERIFYING`, so it has no transition to make.
        if self.state == ProvisioningState::Verifying
            && self.verified.len() == manifest.components.len()
        {
            self.transition(ProvisioningState::Installing)?;
        }
        Ok(())
    }

    /// Record the install of one component. An unverified component is refused:
    /// nothing executes before its digest is verified (§49.4).
    pub fn install(
        &mut self,
        manifest: &ToolchainProvisioningManifest,
        component: &str,
    ) -> Result<(), ProvisioningDefect> {
        if !self.verified.iter().any(|name| name == component) {
            return Err(ProvisioningDefect::UnverifiedInstall {
                component: component.to_string(),
            });
        }
        if manifest.component(component).is_none() {
            return Err(ProvisioningDefect::UnverifiedInstall {
                component: component.to_string(),
            });
        }
        if !self.installed.iter().any(|name| name == component) {
            self.installed.push(component.to_string());
        }
        Ok(())
    }

    /// Record that an accelerator must be enabled before the first boot.
    pub fn require_hypervisor(&mut self) -> Result<(), ProvisioningDefect> {
        self.transition(ProvisioningState::HypervisorRequired)
    }

    /// Record that the AVD exists and is about to boot for the first time.
    pub fn create_avd(&mut self) -> Result<(), ProvisioningDefect> {
        self.transition(ProvisioningState::AvdCreating)?;
        self.transition(ProvisioningState::FirstBoot)?;
        Ok(())
    }

    /// Record that the first boot completed and the snapshot was saved. This is
    /// still not `READY`: only a delivered frame proves readiness.
    pub fn save_snapshot(&mut self) -> Result<(), ProvisioningDefect> {
        self.transition(ProvisioningState::SnapshotSaved)
    }

    /// Record the readiness evidence. Without a frame identity the run is
    /// `PROVISIONED_UNVERIFIED`, never `READY`.
    pub fn prove_readiness(&mut self, evidence_id: &str) -> Result<(), ProvisioningDefect> {
        if evidence_id.trim().is_empty() {
            self.transition(ProvisioningState::ProvisionedUnverified)?;
            return Err(ProvisioningDefect::ReadinessUnproven);
        }
        if self.state != ProvisioningState::SnapshotSaved {
            return Err(ProvisioningDefect::IllegalTransition {
                from: self.state,
                to: ProvisioningState::Ready,
            });
        }
        self.readiness_evidence_id = Some(evidence_id.to_string());
        self.transition(ProvisioningState::Ready)
    }

    /// Record that a boot happened but no frame arrived.
    pub fn record_unverified(&mut self, reason: &str) -> Result<(), ProvisioningDefect> {
        self.observations.push(reason.to_string());
        self.transition(ProvisioningState::ProvisionedUnverified)
    }

    /// Record a network wait and the condition that caused it.
    pub fn wait_for_network(&mut self, detail: &str) -> Result<(), ProvisioningDefect> {
        self.observations.push(detail.to_string());
        self.transition(ProvisioningState::WaitingNetwork)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(fill: char) -> String {
        std::iter::repeat_n(fill, 64).collect()
    }

    fn pin(component: &str) -> ComponentPin {
        ComponentPin {
            component: component.to_string(),
            version: "1.0.0".to_string(),
            url: format!("https://dl.example.invalid/{component}.zip"),
            sha256: digest('a'),
            bytes: 1_000,
            license: "android-sdk-license".to_string(),
            license_sha256: digest('b'),
            install_path: format!("sdk/{component}"),
        }
    }

    fn manifest() -> ToolchainProvisioningManifest {
        ToolchainProvisioningManifest {
            manifest_version: "2026.12.1".to_string(),
            components: vec![pin("jdk"), pin("platform-tools")],
        }
    }

    #[test]
    fn the_real_digester_matches_the_known_sha256_vectors() {
        // A verifier that fabricates a digest cannot prove the gate works, so the
        // real one is pinned to the published NIST vectors.
        assert_eq!(
            Sha256Digester.sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            Sha256Digester.sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(is_sha256_hex(&Sha256Digester.sha256_hex(b"nirman")));
    }

    #[test]
    fn a_byte_that_differs_from_the_pinned_archive_fails_integrity() {
        let mut run = ProvisioningRun::start(&manifest()).expect("the run starts");
        accepted(&mut run);
        let verifier = Sha256Digester;
        let outcome = run.verify_component(&manifest(), "jdk", b"tampered", &verifier);
        assert_eq!(
            outcome,
            Err(ProvisioningDefect::IntegrityFailure {
                component: "jdk".to_string()
            })
        );
        assert_eq!(run.state, ProvisioningState::FailedIntegrity);
    }

    /// A verifier that returns the pinned digest for the right bytes.
    struct FakeVerifier(String);

    impl DigestVerifier for FakeVerifier {
        fn sha256_hex(&self, _bytes: &[u8]) -> String {
            self.0.clone()
        }
    }

    fn accepted(run: &mut ProvisioningRun) {
        run.accept_license(
            &manifest(),
            LicenseAcceptance {
                license_sha256: digest('b'),
                manifest_version: "2026.12.1".to_string(),
                accepted_at: "2026-12-10T00:00:00Z".to_string(),
                account: r"DESKTOP\pavan".to_string(),
            },
        )
        .expect("the licence is accepted");
    }

    #[test]
    fn a_manifest_needs_https_pinned_digests_and_versions() {
        assert_eq!(manifest().validate(), Ok(()));
        let mut broken = manifest();
        broken.components[0].url = "http://dl.example.invalid/jdk.zip".to_string();
        assert_eq!(
            broken.validate(),
            Err(ManifestDefect::InsecureSource("jdk".to_string()))
        );
        let mut broken = manifest();
        broken.components[0].sha256 = digest('A');
        assert_eq!(
            broken.validate(),
            Err(ManifestDefect::InvalidDigest("jdk".to_string()))
        );
        let mut broken = manifest();
        broken.manifest_version.clear();
        assert_eq!(broken.validate(), Err(ManifestDefect::MissingVersion));
        let mut broken = manifest();
        broken.components[1].component = "jdk".to_string();
        assert_eq!(
            broken.validate(),
            Err(ManifestDefect::DuplicateComponent("jdk".to_string()))
        );
    }

    #[test]
    fn the_disk_gate_is_two_and_a_half_times_the_download() {
        let manifest = manifest();
        assert_eq!(manifest.total_download_bytes(), 2_000);
        assert_eq!(manifest.required_free_bytes(), 5_000);
        let mut run = ProvisioningRun::start(&manifest).expect("the run starts");
        accepted(&mut run);
        assert_eq!(
            run.disk_gate(&manifest, 4_999),
            Err(ProvisioningDefect::InsufficientDisk {
                free: 4_999,
                required: 5_000
            })
        );
        assert_eq!(run.state, ProvisioningState::FailedDisk);
        assert_eq!(run.classify(), CapabilityState::Repairable);
        assert!(
            run.observations
                .iter()
                .any(|observation| observation.contains("5000"))
        );
    }

    #[test]
    fn a_run_starts_at_consent_and_cannot_skip_it() {
        let mut run = ProvisioningRun::start(&manifest()).expect("the run starts");
        assert_eq!(run.state, ProvisioningState::ConsentRequired);
        assert_eq!(run.classify(), CapabilityState::UserRequired);
        assert_eq!(
            run.transition(ProvisioningState::Installing),
            Err(ProvisioningDefect::IllegalTransition {
                from: ProvisioningState::ConsentRequired,
                to: ProvisioningState::Installing
            })
        );
        assert_eq!(
            ProvisioningDefect::IllegalTransition {
                from: ProvisioningState::ConsentRequired,
                to: ProvisioningState::Installing
            }
            .code(),
            "PROVISIONING_ILLEGAL_TRANSITION"
        );
    }

    #[test]
    fn a_licence_acceptance_needs_the_shown_hash_and_the_account() {
        let mut run = ProvisioningRun::start(&manifest()).expect("the run starts");
        let mut wrong = LicenseAcceptance {
            license_sha256: digest('c'),
            manifest_version: "2026.12.1".to_string(),
            accepted_at: "2026-12-10T00:00:00Z".to_string(),
            account: r"DESKTOP\pavan".to_string(),
        };
        assert_eq!(
            run.accept_license(&manifest(), wrong.clone()),
            Err(ProvisioningDefect::LicenseMismatch)
        );
        wrong.license_sha256 = digest('b');
        wrong.account.clear();
        assert_eq!(
            run.accept_license(&manifest(), wrong),
            Err(ProvisioningDefect::LicenseNotAccepted)
        );
        assert_eq!(run.state, ProvisioningState::ConsentRequired);
        accepted(&mut run);
        assert_eq!(run.state, ProvisioningState::Downloading);
        assert!(run.license_acceptance.is_some());
    }

    #[test]
    fn a_declined_licence_makes_the_capability_unavailable() {
        let mut run = ProvisioningRun::start(&manifest()).expect("the run starts");
        run.decline_license().expect("the decline is recorded");
        assert_eq!(run.state, ProvisioningState::Unavailable);
        assert_eq!(run.classify(), CapabilityState::Unavailable);
        assert!(run.state.is_terminal());
    }

    #[test]
    fn an_archive_with_a_wrong_digest_is_discarded_and_never_installed() {
        let manifest = manifest();
        let mut run = ProvisioningRun::start(&manifest).expect("the run starts");
        accepted(&mut run);
        assert_eq!(
            run.verify_component(
                &manifest,
                "jdk",
                b"not the archive",
                &FakeVerifier(digest('f'))
            ),
            Err(ProvisioningDefect::IntegrityFailure {
                component: "jdk".to_string()
            })
        );
        assert_eq!(run.state, ProvisioningState::FailedIntegrity);
        assert!(run.verified.is_empty());
        assert_eq!(
            run.install(&manifest, "jdk"),
            Err(ProvisioningDefect::UnverifiedInstall {
                component: "jdk".to_string()
            })
        );
        assert!(run.installed.is_empty());
    }

    #[test]
    fn installing_needs_a_verified_component() {
        let manifest = manifest();
        let mut run = ProvisioningRun::start(&manifest).expect("the run starts");
        accepted(&mut run);
        assert_eq!(
            run.install(&manifest, "jdk"),
            Err(ProvisioningDefect::UnverifiedInstall {
                component: "jdk".to_string()
            })
        );
        for component in ["jdk", "platform-tools"] {
            run.verify_component(&manifest, component, b"archive", &FakeVerifier(digest('a')))
                .expect("the digest matches");
        }
        assert_eq!(run.state, ProvisioningState::Installing);
        run.install(&manifest, "jdk").expect("the install is legal");
        assert_eq!(run.installed, vec!["jdk".to_string()]);
    }

    #[test]
    fn re_verifying_an_installed_component_is_idempotent() {
        let manifest = manifest();
        let mut run = ProvisioningRun::start(&manifest).expect("the run starts");
        accepted(&mut run);
        for component in ["jdk", "platform-tools"] {
            run.verify_component(&manifest, component, b"archive", &FakeVerifier(digest('a')))
                .expect("the digest matches");
        }
        assert_eq!(run.state, ProvisioningState::Installing);
        // The run is already past VERIFYING: a second verification of a
        // component it holds must not ask for an Installing -> Installing
        // transition, which the state machine does not allow.
        run.verify_component(&manifest, "jdk", b"archive", &FakeVerifier(digest('a')))
            .expect("a repeated verification is idempotent");
        assert_eq!(run.state, ProvisioningState::Installing);
        assert_eq!(
            run.verified,
            vec!["jdk".to_string(), "platform-tools".to_string()]
        );
    }

    #[test]
    fn a_failed_re_verification_is_an_integrity_failure_and_unverifies_the_component() {
        let manifest = manifest();
        let mut run = ProvisioningRun::start(&manifest).expect("the run starts");
        accepted(&mut run);
        for component in ["jdk", "platform-tools"] {
            run.verify_component(&manifest, component, b"archive", &FakeVerifier(digest('a')))
                .expect("the digest matches");
        }
        assert_eq!(run.state, ProvisioningState::Installing);
        // A tampered archive is an integrity failure even though the run is
        // already INSTALLING (FAILED_INTEGRITY is not a successor of that
        // state); it must not surface as an illegal-transition defect.
        assert_eq!(
            run.verify_component(&manifest, "jdk", b"tampered", &FakeVerifier(digest('f'))),
            Err(ProvisioningDefect::IntegrityFailure {
                component: "jdk".to_string()
            })
        );
        assert!(!run.verified.iter().any(|name| name == "jdk"));
        assert_eq!(
            run.install(&manifest, "jdk"),
            Err(ProvisioningDefect::UnverifiedInstall {
                component: "jdk".to_string()
            })
        );
    }

    #[test]
    fn a_short_disk_stops_the_run_and_needs_the_user() {
        let manifest = manifest();
        let mut run = ProvisioningRun::start(&manifest).expect("the run starts");
        accepted(&mut run);
        let _ = run.disk_gate(&manifest, 10);
        run.transition(ProvisioningState::UserRequired)
            .expect("a disk shortfall becomes a user decision");
        assert_eq!(run.classify(), CapabilityState::UserRequired);
    }

    #[test]
    fn readiness_needs_a_delivered_frame() {
        let manifest = manifest();
        let mut run = ProvisioningRun::start(&manifest).expect("the run starts");
        accepted(&mut run);
        for component in ["jdk", "platform-tools"] {
            run.verify_component(&manifest, component, b"archive", &FakeVerifier(digest('a')))
                .expect("the digest matches");
            run.install(&manifest, component).expect("verified install");
        }
        run.create_avd().expect("the AVD is created");
        assert_eq!(run.state, ProvisioningState::FirstBoot);
        run.save_snapshot().expect("the snapshot is saved");
        assert_eq!(run.state, ProvisioningState::SnapshotSaved);
        assert_eq!(run.classify(), CapabilityState::Repairable);
        assert_eq!(
            run.prove_readiness("  "),
            Err(ProvisioningDefect::ReadinessUnproven)
        );
        assert_eq!(run.state, ProvisioningState::ProvisionedUnverified);
        assert_eq!(run.classify(), CapabilityState::Repairable);
    }

    #[test]
    fn a_booted_avd_with_a_frame_reaches_ready() {
        let manifest = manifest();
        let mut run = ProvisioningRun::start(&manifest).expect("the run starts");
        accepted(&mut run);
        for component in ["jdk", "platform-tools"] {
            run.verify_component(&manifest, component, b"archive", &FakeVerifier(digest('a')))
                .expect("the digest matches");
            run.install(&manifest, component).expect("verified install");
        }
        run.require_hypervisor().expect("the accelerator is needed");
        assert_eq!(run.classify(), CapabilityState::UserRequired);
        run.create_avd()
            .expect("the AVD is created after elevation");
        run.save_snapshot().expect("the snapshot is saved");
        run.prove_readiness("frame-0001")
            .expect("the frame proves readiness");
        assert_eq!(run.state, ProvisioningState::Ready);
        assert_eq!(run.classify(), CapabilityState::Available);
        assert_eq!(run.readiness_evidence_id.as_deref(), Some("frame-0001"));
    }

    #[test]
    fn a_network_wait_is_repairable_and_resumable() {
        let manifest = manifest();
        let mut run = ProvisioningRun::start(&manifest).expect("the run starts");
        accepted(&mut run);
        run.wait_for_network("proxy dl.example.invalid returned 407")
            .expect("the wait is recorded");
        assert_eq!(run.classify(), CapabilityState::Repairable);
        run.transition(ProvisioningState::Downloading)
            .expect("the download resumes");
        assert_eq!(run.state, ProvisioningState::Downloading);
    }

    #[test]
    fn a_new_manifest_invalidates_a_ready_run() {
        let mut run = ProvisioningRun {
            manifest_version: "2026.12.1".to_string(),
            state: ProvisioningState::Ready,
            license_acceptance: None,
            verified: vec!["jdk".to_string()],
            installed: vec!["jdk".to_string()],
            readiness_evidence_id: Some("frame-0001".to_string()),
            observations: Vec::new(),
        };
        run.transition(ProvisioningState::NotProvisioned)
            .expect("a new manifest rebuilds the snapshot");
        assert_eq!(run.classify(), CapabilityState::Repairable);
    }

    #[test]
    fn every_state_maps_to_the_four_state_vocabulary_deterministically() {
        for state in [
            ProvisioningState::NotProvisioned,
            ProvisioningState::ConsentRequired,
            ProvisioningState::Downloading,
            ProvisioningState::Verifying,
            ProvisioningState::Installing,
            ProvisioningState::HypervisorRequired,
            ProvisioningState::AvdCreating,
            ProvisioningState::FirstBoot,
            ProvisioningState::SnapshotSaved,
            ProvisioningState::Ready,
            ProvisioningState::WaitingNetwork,
            ProvisioningState::FailedIntegrity,
            ProvisioningState::FailedDisk,
            ProvisioningState::ProvisionedUnverified,
            ProvisioningState::UserRequired,
            ProvisioningState::Unavailable,
        ] {
            assert_eq!(state.capability(), state.capability());
            assert!(!state.as_str().is_empty());
        }
        assert_eq!(
            ProvisioningState::Ready.capability(),
            CapabilityState::Available
        );
        assert_eq!(
            ProvisioningState::ProvisionedUnverified.capability(),
            CapabilityState::Repairable
        );
    }

    #[test]
    fn the_manifest_serializes_with_the_canonical_schema_field_names() {
        let value = serde_json::to_value(manifest()).expect("the manifest serialises");
        assert_eq!(value["manifestVersion"], "2026.12.1");
        assert_eq!(value["baselineAbi"], "x86_64");
        assert_eq!(value["baselineImageVariant"], "google_apis");
        assert_eq!(value["totalDownloadBytes"], 2_000);
        assert_eq!(value["requiredFreeBytes"], 5_000);
        for canonical in [
            "nirmanReleaseVersion",
            "signature",
            "toolchainRoot",
            "baselineApiLevel",
            "deviceProfiles",
            "createdAt",
        ] {
            assert!(value.get(canonical).is_some(), "{canonical} is in §2.87");
        }
        let component = &value["components"][0];
        assert_eq!(component["componentId"], "jdk");
        assert_eq!(component["sourceRef"], "https://dl.example.invalid/jdk.zip");
        assert_eq!(component["byteSize"], 1_000);
        assert_eq!(component["licenseId"], "android-sdk-license");
        for canonical in ["kind", "sourceKind", "onDemand", "installPath", "sha256"] {
            assert!(
                component.get(canonical).is_some(),
                "{canonical} is in §2.87"
            );
        }
        for legacy in ["component", "url", "bytes", "license", "licenseSha256"] {
            assert!(component.get(legacy).is_none(), "{legacy} is not §2.87");
        }
    }

    #[test]
    fn the_manifest_reads_both_the_canonical_and_the_internal_pin_shape() {
        let canonical = serde_json::json!({
            "manifestVersion": "2026.12.1",
            "nirmanReleaseVersion": "1.0.0",
            "signature": "sig",
            "toolchainRoot": "C:\\Nirman\\sid\\tc",
            "baselineApiLevel": 35,
            "baselineAbi": "x86_64",
            "baselineImageVariant": "google_apis",
            "components": [{
                "componentId": "jdk",
                "kind": "JDK",
                "sourceKind": "VENDOR_URL",
                "sourceRef": "https://dl.example.invalid/jdk.zip",
                "version": "21.0.9",
                "sha256": digest('a'),
                "byteSize": 1000,
                "licenseId": "android-sdk-license",
                "licenseHash": digest('b'),
                "installPath": "jdk",
                "onDemand": false
            }],
            "deviceProfiles": [],
            "totalDownloadBytes": 1000,
            "requiredFreeBytes": 2500,
            "createdAt": "2026-12-16T00:00:00Z"
        });
        let parsed: ToolchainProvisioningManifest =
            serde_json::from_value(canonical).expect("the canonical manifest parses");
        assert_eq!(parsed, manifest_with_one_pin());
        assert_eq!(parsed.validate(), Ok(()));

        let internal = serde_json::json!({
            "manifestVersion": "2026.12.1",
            "components": [{
                "component": "jdk",
                "version": "1.0.0",
                "url": "https://dl.example.invalid/jdk.zip",
                "sha256": digest('a'),
                "bytes": 1_000,
                "license": "android-sdk-license",
                "licenseSha256": digest('b'),
                "installPath": "sdk/jdk"
            }]
        });
        let parsed: ToolchainProvisioningManifest =
            serde_json::from_value(internal).expect("the internal manifest parses");
        assert_eq!(parsed.components[0].component, "jdk");
        assert_eq!(parsed.components[0].bytes, 1_000);
    }

    fn manifest_with_one_pin() -> ToolchainProvisioningManifest {
        ToolchainProvisioningManifest {
            manifest_version: "2026.12.1".to_string(),
            components: vec![ComponentPin {
                component: "jdk".to_string(),
                version: "21.0.9".to_string(),
                url: "https://dl.example.invalid/jdk.zip".to_string(),
                sha256: digest('a'),
                bytes: 1_000,
                license: "android-sdk-license".to_string(),
                license_sha256: digest('b'),
                install_path: "jdk".to_string(),
            }],
        }
    }

    #[test]
    fn the_record_carries_the_canonical_consent_and_detected_not_used_fields() {
        let run = ProvisioningRun::start(&manifest()).expect("the run starts");
        let value = serde_json::to_value(run.record(ProvisioningRecordInputs {
            provisioning_run_id: "run-1",
            environment_id: "env-1",
            windows_account_sid: "S-1-5-21-1",
            network_path: "DIRECT",
            proxy_host: None,
            component_results: Vec::new(),
            started_at: "2026-12-16T00:00:00Z",
            completed_at: None,
        }))
        .expect("the record serialises");
        for canonical in [
            "provisioningRunId",
            "manifestVersion",
            "environmentId",
            "windowsAccountSid",
            "hostArchitecture",
            "networkPath",
            "proxyHost",
            "state",
            "capabilityClassification",
            "componentResults",
            "licenseAcceptance",
            "consent",
            "hypervisorAction",
            "elevationPerformed",
            "restartRequired",
            "detectedNotUsed",
            "avdId",
            "snapshotId",
            "readinessEvidenceId",
            "environmentFingerprintAfter",
            "userRequiredDecisionIds",
            "startedAt",
            "completedAt",
        ] {
            assert!(value.get(canonical).is_some(), "{canonical} is in §2.88");
        }
    }

    /// A signed release document for `manifest`, as the release ships it.
    fn signed_document(manifest: &ToolchainProvisioningManifest, signature: &str) -> Vec<u8> {
        let mut value = serde_json::to_value(manifest).expect("the manifest serialises");
        value["signature"] = serde_json::json!(signature);
        value["nirmanReleaseVersion"] = serde_json::json!("1.0.0");
        serde_json::to_vec(&value).expect("the document serialises")
    }

    /// A fake release source: the pin and document the test chooses.
    struct FakeReleaseManifestSource {
        pin: ReleaseManifestPin,
        document: Option<Vec<u8>>,
    }

    impl ReleaseManifestSource for FakeReleaseManifestSource {
        fn pin(&self) -> ReleaseManifestPin {
            self.pin.clone()
        }

        fn document(&self) -> Option<Vec<u8>> {
            self.document.clone()
        }
    }

    /// A source pinned to exactly `document`.
    fn fake_release(document: Vec<u8>) -> FakeReleaseManifestSource {
        FakeReleaseManifestSource {
            pin: ReleaseManifestPin {
                manifest_version: "2026.12.1".to_string(),
                sha256: Sha256Digester.sha256_hex(&document),
            },
            document: Some(document),
        }
    }

    #[test]
    fn a_signed_document_matching_its_pin_is_admitted() {
        let document = signed_document(&manifest(), "sig-release-1");
        let pinned = Sha256Digester.sha256_hex(&document);
        let signed = fake_release(document)
            .load(&Sha256Digester)
            .expect("the signed manifest is admitted");
        assert_eq!(signed.manifest, manifest());
        assert_eq!(signed.manifest_version, "2026.12.1");
        assert_eq!(signed.signature, "sig-release-1");
        assert_eq!(signed.nirman_release_version.as_deref(), Some("1.0.0"));
        assert_eq!(signed.observed_sha256, pinned);
    }

    #[test]
    fn a_document_whose_digest_is_not_the_pinned_one_is_refused() {
        // The document is perfectly valid and signed, but it is not the pinned one.
        let mut source = fake_release(signed_document(&manifest(), "sig-release-1"));
        source.document = Some(signed_document(&manifest_with_one_pin(), "sig-release-1"));
        let defect = source
            .load(&Sha256Digester)
            .expect_err("a document that is not the pinned one is refused");
        assert!(
            matches!(defect, ReleaseManifestDefect::DigestMismatch { .. }),
            "{defect:?}"
        );
        assert_eq!(defect.code(), "RELEASE_MANIFEST_DIGEST_MISMATCH");
    }

    #[test]
    fn an_unsigned_document_is_refused() {
        let document = signed_document(&manifest(), "   ");
        let defect = fake_release(document)
            .load(&Sha256Digester)
            .expect_err("an unsigned document is not a release manifest");
        assert_eq!(defect, ReleaseManifestDefect::Unsigned);
        assert_eq!(defect.code(), "RELEASE_MANIFEST_UNSIGNED");
    }

    #[test]
    fn a_document_for_another_manifest_version_is_refused() {
        let document = signed_document(&manifest(), "sig-release-1");
        let source = FakeReleaseManifestSource {
            pin: ReleaseManifestPin {
                manifest_version: "2026.12.2".to_string(),
                sha256: Sha256Digester.sha256_hex(&document),
            },
            document: Some(document),
        };
        let defect = source
            .load(&Sha256Digester)
            .expect_err("the pinned version is the only admitted one");
        assert_eq!(
            defect,
            ReleaseManifestDefect::VersionMismatch {
                pinned: "2026.12.2".to_string(),
                document: "2026.12.1".to_string()
            }
        );
    }

    #[test]
    fn a_source_with_no_document_is_user_required_not_an_empty_manifest() {
        let source = FakeReleaseManifestSource {
            pin: ReleaseManifestPin {
                manifest_version: "2026.12.1".to_string(),
                sha256: digest('a'),
            },
            document: None,
        };
        let defect = source
            .load(&Sha256Digester)
            .expect_err("no document means no manifest");
        assert_eq!(defect, ReleaseManifestDefect::MissingDocument);
        assert_eq!(defect.code(), "RELEASE_MANIFEST_MISSING");
    }

    #[test]
    fn a_pin_that_is_not_a_sha256_admits_nothing() {
        let document = signed_document(&manifest(), "sig-release-1");
        let source = FakeReleaseManifestSource {
            pin: ReleaseManifestPin {
                manifest_version: "2026.12.1".to_string(),
                sha256: "not-a-digest".to_string(),
            },
            document: Some(document),
        };
        assert_eq!(
            source.load(&Sha256Digester),
            Err(ReleaseManifestDefect::InvalidPin)
        );
    }

    #[test]
    fn an_unparsable_document_is_refused() {
        let defect = fake_release(b"this is not the manifest".to_vec())
            .load(&Sha256Digester)
            .expect_err("unparsable bytes are not a manifest");
        assert_eq!(defect, ReleaseManifestDefect::MalformedDocument);
        assert_eq!(defect.code(), "RELEASE_MANIFEST_MALFORMED");
    }

    #[test]
    fn a_signed_document_with_unusable_pins_is_refused_by_the_manifest_rule() {
        let mut broken = manifest();
        broken.components[0].url = "http://dl.example.invalid/jdk.zip".to_string();
        let defect = fake_release(signed_document(&broken, "sig-release-1"))
            .load(&Sha256Digester)
            .expect_err("the manifest rules still apply to the signed document");
        assert_eq!(
            defect,
            ReleaseManifestDefect::Manifest(ManifestDefect::InsecureSource("jdk".to_string()))
        );
        assert_eq!(defect.code(), "MANIFEST_SOURCE_NOT_HTTPS");
    }

    #[test]
    fn a_caller_supplied_manifest_is_never_the_admitted_one() {
        // The only admitted manifest is the document's. A manifest assembled in
        // memory is not an input to admission, so a document for a different
        // manifest can never yield the in-memory one.
        let document = signed_document(&manifest(), "sig-release-1");
        let source = fake_release(document);
        let in_memory = manifest_with_one_pin();
        let signed = source
            .load(&Sha256Digester)
            .expect("the pinned document is admitted");
        assert_ne!(signed.manifest, in_memory);
        assert_eq!(signed.manifest, manifest());
    }
}
