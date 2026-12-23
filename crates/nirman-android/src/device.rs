//! `AndroidDeviceAdapter` — the device execution contract of TA §73.12 and
//! `nirman-schemas.md` §2.68, and its Nirman-managed local emulator
//! implementation.
//!
//! The adapter is the *sole* execution surface for install, launch, input,
//! observation, Logcat, crash, permission, clock, and instrumentation
//! operations (TA §73.10). It is an execution contract, not an authority: every
//! operation returns a typed observation and none of them writes a preview
//! projection, promotes an artifact, or decides completion. Policy, tool-broker,
//! device-session, and evidence decisions stay with their existing owners, so
//! the adapter never authorizes its own invocation.
//!
//! # What this module owns
//!
//! - The ten-field identity record of schema §2.68 ([`AndroidDeviceAdapterRecord`])
//!   and the closed operation set of that schema ([`DEVICE_OPERATIONS`], 28
//!   operations, no more and no less).
//! - The typed parameter and result records of every operation.
//! - The observation envelope TA §73.12 requires of every result.
//! - System-surface handling: the adapter classifies a captured UI hierarchy
//!   into a [`ScreenSurface`] and applies the matching [`SystemDialogRule`]
//!   before returning an interaction result (runtime permission, application
//!   crash, ANR, system update, external-intent chooser, keyguard, setup
//!   wizard, launcher-exit).
//! - The virtual clock rule of TA §73.12: virtual time advances only from a
//!   seeded basis, and no host wall-clock read is device evidence.
//!
//! # What this module does not own
//!
//! The `DeviceHygienePolicy` and `GoldenSnapshot` records are owned by TA §10.3
//! (`nirman-schemas.md` §2.93, §2.94). This module consumes the
//! `systemDialogHandling` rules and reports the golden-snapshot invalidation the
//! adapter observed; it never writes either record. `ScreenModel` (§2.91) is
//! owned by TA §74.2; [`ScreenSurface`] is the subset of it the adapter needs to
//! classify a surface, not a second definition of the record.

use std::collections::BTreeSet;
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::build::{ProcessOutput, ProcessRequest, ProcessRunner};

/// The directory under the workspace whose evidence files the adapter pulls.
pub const EVIDENCE_ROOT: &str = "evidence/device";

/// The largest single stdout a device command may return before truncation.
pub const DEVICE_MAX_OUTPUT_BYTES: usize = 8 * 1024 * 1024;

/// The timeout applied to an operation whose caller did not name one.
pub const DEFAULT_DEVICE_TIMEOUT: Duration = Duration::from_secs(30);

/// The schema-declared default of `waitReady(timeoutMs)`.
pub const DEFAULT_WAIT_READY_TIMEOUT_MS: u64 = 30_000;

/// The polling interval of `waitFor`.
pub const WAIT_FOR_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The canonical token of every system dialog kind (`nirman-schemas.md` §2.93).
pub const DIALOG_KINDS: [&str; 7] = [
    "RUNTIME_PERMISSION",
    "APP_CRASH",
    "ANR",
    "KEYGUARD",
    "SETUP_WIZARD",
    "SYSTEM_UPDATE",
    "EXTERNAL_INTENT_CHOOSER",
];

/// The canonical appearance fingerprint an observed screen surface carries.
///
/// Reading a device dump is an observation, never a validation: this value is
/// what the adapter saw, and the evidence authority decides what it proves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScreenWindowKind {
    /// The application's own window.
    #[default]
    App,
    /// A system dialog over the application.
    SystemDialog,
    /// The keyguard or a setup-wizard surface.
    Keyguard,
    /// The launcher: the application is no longer in the foreground.
    Launcher,
    /// An input-method window.
    InputMethod,
}

impl ScreenWindowKind {
    /// The schema token (`nirman-schemas.md` §2.91 `windowKind`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::App => "APP",
            Self::SystemDialog => "SYSTEM_DIALOG",
            Self::Keyguard => "KEYGUARD",
            Self::Launcher => "LAUNCHER",
            Self::InputMethod => "INPUT_METHOD",
        }
    }
}

/// The dialog identity the adapter classified (`nirman-schemas.md` §2.93).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DialogKind {
    /// A runtime-permission prompt.
    RuntimePermission,
    /// An application-crash dialog.
    AppCrash,
    /// An application-not-responding dialog.
    Anr,
    /// The keyguard signal.
    Keyguard,
    /// The first-run setup wizard.
    SetupWizard,
    /// A system-update prompt.
    SystemUpdate,
    /// The external-intent chooser.
    ExternalIntentChooser,
}

impl DialogKind {
    /// The schema token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RuntimePermission => "RUNTIME_PERMISSION",
            Self::AppCrash => "APP_CRASH",
            Self::Anr => "ANR",
            Self::Keyguard => "KEYGUARD",
            Self::SetupWizard => "SETUP_WIZARD",
            Self::SystemUpdate => "SYSTEM_UPDATE",
            Self::ExternalIntentChooser => "EXTERNAL_INTENT_CHOOSER",
        }
    }
}

/// What the adapter does with one dialog kind (`nirman-schemas.md` §2.93
/// `handling`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogHandling {
    /// Answer along the running scenario's declared permission path.
    AnswerPerScenario,
    /// Capture the crash as evidence, then dismiss.
    CaptureAndDismiss,
    /// Dismiss without capturing behaviour.
    Dismiss,
    /// Cancel the surface.
    Cancel,
}

impl DialogHandling {
    /// The schema token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AnswerPerScenario => "ANSWER_PER_SCENARIO",
            Self::CaptureAndDismiss => "CAPTURE_AND_DISMISS",
            Self::Dismiss => "DISMISS",
            Self::Cancel => "CANCEL",
        }
    }
}

/// One entry of `DeviceHygienePolicy.systemDialogHandling`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemDialogRule {
    /// The dialog kind the rule matches.
    pub dialog_kind: DialogKind,
    /// What to do when it matches.
    pub handling: DialogHandling,
    /// Whether the handled surface must become an evidence reference.
    pub evidence_required: bool,
}

/// The scenario's declared answer to a runtime-permission prompt (BS §56.3
/// requires both paths).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PermissionAnswer {
    /// Grant the permission the dialog names.
    Grant,
    /// Deny the permission the dialog names.
    Deny,
    /// The scenario declared no permission path; a prompt is then a failure.
    #[default]
    Undeclared,
}

/// Why a system surface ended the operation instead of a normal result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SurfaceOutcome {
    /// The surface was handled and the operation continued.
    Handled {
        /// The rule that matched.
        rule: SystemDialogRule,
        /// Whether the handler observed the surface as evidence.
        evidence_reference: Option<String>,
    },
    /// A keyguard or setup-wizard surface: a hygiene failure that invalidates
    /// the golden snapshot (TA §73.12).
    HygieneFailure {
        /// The dialog kind that triggered it, or the window kind.
        surface: &'static str,
    },
    /// The application left the foreground: the adapter relaunched it under
    /// rung (c) of BS §28.2.
    LauncherExit {
        /// The relaunched package, empty when no launch target is remembered.
        relaunched_package: String,
    },
}

/// The reviewed rule table the adapter applies, derived from the session's
/// `DeviceHygienePolicy.systemDialogHandling`.
///
/// The selections are fixed by TA §73.12 and are not configurable: a policy
/// that tried to capture a runtime-permission prompt or dismiss a crash would
/// lose either the permission path the scenario declares or the crash evidence
/// the evidence chain requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemDialogRuleTable {
    rules: Vec<SystemDialogRule>,
}

impl Default for SystemDialogRuleTable {
    fn default() -> Self {
        Self::canonical()
    }
}

impl SystemDialogRuleTable {
    /// The canonical table of TA §73.12.
    #[must_use]
    pub fn canonical() -> Self {
        Self {
            rules: vec![
                SystemDialogRule {
                    dialog_kind: DialogKind::RuntimePermission,
                    handling: DialogHandling::AnswerPerScenario,
                    evidence_required: true,
                },
                SystemDialogRule {
                    dialog_kind: DialogKind::AppCrash,
                    handling: DialogHandling::CaptureAndDismiss,
                    evidence_required: true,
                },
                SystemDialogRule {
                    dialog_kind: DialogKind::Anr,
                    handling: DialogHandling::CaptureAndDismiss,
                    evidence_required: true,
                },
                SystemDialogRule {
                    dialog_kind: DialogKind::SystemUpdate,
                    handling: DialogHandling::Dismiss,
                    evidence_required: false,
                },
                SystemDialogRule {
                    dialog_kind: DialogKind::ExternalIntentChooser,
                    handling: DialogHandling::Cancel,
                    evidence_required: true,
                },
            ],
        }
    }

    /// A table from explicit rules, one per dialog kind at most, in canonical
    /// order. A table that contradicts the canonical handling of a kind is
    /// refused, because that handling is normative.
    ///
    /// # Errors
    ///
    /// Returns the offending kind when a kind appears twice or carries a
    /// non-canonical handling.
    pub fn from_rules(rules: Vec<SystemDialogRule>) -> Result<Self, DialogKind> {
        let canonical = Self::canonical();
        let mut seen: BTreeSet<DialogKind> = BTreeSet::new();
        for rule in &rules {
            if !seen.insert(rule.dialog_kind) {
                return Err(rule.dialog_kind);
            }
            let expected = canonical
                .rule_for(rule.dialog_kind)
                .map(|canonical_rule| canonical_rule.handling);
            if expected != Some(rule.handling) {
                return Err(rule.dialog_kind);
            }
        }
        Ok(Self { rules })
    }

    /// The rules, in canonical order.
    #[must_use]
    pub fn rules(&self) -> &[SystemDialogRule] {
        &self.rules
    }

    /// The rule for one kind.
    #[must_use]
    pub fn rule_for(&self, kind: DialogKind) -> Option<SystemDialogRule> {
        self.rules
            .iter()
            .copied()
            .find(|rule| rule.dialog_kind == kind)
    }

    /// Classifies an observed surface and decides the handling.
    ///
    /// A keyguard signal from either `windowKind` or `dialogKind` is a hygiene
    /// failure, the setup wizard arrives as a system dialog with no dedicated
    /// window kind, and a launcher surface is always a launcher exit: the
    /// application left the foreground.
    #[must_use]
    pub fn decide(&self, surface: &ScreenSurface) -> SurfaceOutcome {
        if surface.window_kind == ScreenWindowKind::Keyguard
            || surface.dialog_kind == Some(DialogKind::Keyguard)
        {
            return SurfaceOutcome::HygieneFailure {
                surface: "KEYGUARD",
            };
        }
        if surface.dialog_kind == Some(DialogKind::SetupWizard) {
            return SurfaceOutcome::HygieneFailure {
                surface: "SETUP_WIZARD",
            };
        }
        if surface.window_kind == ScreenWindowKind::Launcher {
            return SurfaceOutcome::LauncherExit {
                relaunched_package: String::new(),
            };
        }
        let Some(kind) = surface.dialog_kind else {
            return SurfaceOutcome::Handled {
                rule: SystemDialogRule {
                    dialog_kind: DialogKind::SystemUpdate,
                    handling: DialogHandling::Dismiss,
                    evidence_required: false,
                },
                evidence_reference: None,
            };
        };
        let rule = self.rule_for(kind).unwrap_or(SystemDialogRule {
            dialog_kind: kind,
            handling: DialogHandling::Cancel,
            evidence_required: true,
        });
        SurfaceOutcome::Handled {
            rule,
            evidence_reference: rule.evidence_required.then(String::new),
        }
    }
}

/// The adapter-side classification of one captured UI hierarchy.
///
/// This is the subset of `ScreenModel` (§2.91) the adapter needs: which window
/// is in front, which dialog it is when it is a system dialog, and the element
/// signatures used to tell them apart.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScreenSurface {
    /// The window in front.
    pub window_kind: ScreenWindowKind,
    /// The dialog identity, when the window is a system dialog.
    pub dialog_kind: Option<DialogKind>,
    /// The package of the focused window, when the dump reported one.
    pub package_id: String,
    /// The focused activity, when the dump reported one.
    pub activity_name: String,
    /// Every text and content-description in the dump, in document order.
    pub texts: Vec<String>,
    /// Every resource id in the dump, in document order.
    pub resource_ids: Vec<String>,
}

impl ScreenSurface {
    /// The permissions the surface names by its `android.permission.*` tokens.
    #[must_use]
    pub fn named_permissions(&self) -> Vec<String> {
        let mut permissions: Vec<String> = Vec::new();
        for text in &self.texts {
            for token in text.split(|character: char| character.is_whitespace() || character == ',')
            {
                if token.starts_with("android.permission.")
                    && !permissions.iter().any(|p| p == token)
                {
                    permissions.push(token.to_string());
                }
            }
        }
        permissions
    }
}

/// Classifies a `uiautomator dump` document into a [`ScreenSurface`].
///
/// The dump is attribute text, so classification is attribute-based and takes
/// no model call, no heuristic scoring, and no wall-clock input: the same dump
/// always classifies the same way.
#[must_use]
pub fn classify_surface(hierarchy: &str) -> ScreenSurface {
    let package_id = attribute(hierarchy, "package").unwrap_or_default();
    let texts = attributes(hierarchy, "text")
        .into_iter()
        .chain(attributes(hierarchy, "content-desc"))
        .filter(|text| !text.trim().is_empty())
        .collect::<Vec<_>>();
    let resource_ids = attributes(hierarchy, "resource-id");
    let lowered: String = format!("{} {}", package_id, texts.join(" ")).to_ascii_lowercase();

    let system_package = package_id.starts_with("android")
        || package_id.starts_with("com.android")
        || package_id.starts_with("com.google.android");
    let keyguard = lowered.contains("keyguard")
        || lowered.contains("lock screen")
        || lowered.contains("swipe up to unlock")
        || lowered.contains("enter your pin");
    if keyguard {
        return ScreenSurface {
            window_kind: ScreenWindowKind::Keyguard,
            dialog_kind: Some(DialogKind::Keyguard),
            package_id,
            activity_name: String::new(),
            texts,
            resource_ids,
        };
    }
    let setup_wizard = package_id.contains("setupwizard")
        || lowered.contains("welcome to your")
        || lowered.contains("copy apps & data");
    let launcher = package_id.contains("launcher")
        || lowered.contains("all apps")
        || resource_ids.iter().any(|id| id.contains("workspace"));
    let dialog_kind = if setup_wizard {
        Some(DialogKind::SetupWizard)
    } else if lowered.contains("isn't responding")
        || lowered.contains("is not responding")
        || (lowered.contains("wait") && lowered.contains("close app"))
    {
        Some(DialogKind::Anr)
    } else if lowered.contains("keeps stopping")
        || lowered.contains("has stopped")
        || lowered.contains("app crashed")
    {
        Some(DialogKind::AppCrash)
    } else if lowered.contains("android.permission.")
        && (lowered.contains("allow") || lowered.contains("while using"))
    {
        Some(DialogKind::RuntimePermission)
    } else if lowered.contains("system update")
        || lowered.contains("software update")
        || lowered.contains("restart to update")
    {
        Some(DialogKind::SystemUpdate)
    } else if lowered.contains("open with") || lowered.contains("complete action using") {
        Some(DialogKind::ExternalIntentChooser)
    } else {
        None
    };

    let window_kind = if launcher {
        ScreenWindowKind::Launcher
    } else if dialog_kind.is_some() && system_package {
        ScreenWindowKind::SystemDialog
    } else {
        ScreenWindowKind::App
    };
    ScreenSurface {
        window_kind,
        dialog_kind,
        package_id,
        activity_name: attribute(hierarchy, "activity").unwrap_or_default(),
        texts,
        resource_ids,
    }
}

/// The first value of attribute `name` in an XML fragment.
fn attribute(document: &str, name: &str) -> Option<String> {
    attributes(document, name).into_iter().next()
}

/// Every value of attribute `name` in an XML fragment, in document order.
fn attributes(document: &str, name: &str) -> Vec<String> {
    let needle = format!("{name}=\"");
    let mut values = Vec::new();
    let mut rest = document;
    while let Some(start) = rest.find(&needle) {
        rest = &rest[start + needle.len()..];
        if let Some(end) = rest.find('"') {
            values.push(rest[..end].to_string());
            rest = &rest[end..];
        } else {
            break;
        }
    }
    values
}

// ---------------------------------------------------------------------------
// The adapter identity record
// ---------------------------------------------------------------------------

/// One Android ABI family, spelled as the Android toolchain spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AbiFamily {
    /// 64-bit ARM.
    #[serde(rename = "arm64-v8a")]
    Arm64V8a,
    /// 32-bit ARM.
    #[serde(rename = "armeabi-v7a")]
    ArmeabiV7a,
    /// 32-bit x86.
    #[serde(rename = "x86")]
    X86,
    /// 64-bit x86.
    #[serde(rename = "x86_64")]
    X86_64,
}

impl AbiFamily {
    /// The Android ABI token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Arm64V8a => "arm64-v8a",
            Self::ArmeabiV7a => "armeabi-v7a",
            Self::X86 => "x86",
            Self::X86_64 => "x86_64",
        }
    }

    /// Parses an Android ABI token; an unknown token is `None`.
    #[must_use]
    pub fn parse(token: &str) -> Option<Self> {
        match token.trim() {
            "arm64-v8a" => Some(Self::Arm64V8a),
            "armeabi-v7a" => Some(Self::ArmeabiV7a),
            "x86" => Some(Self::X86),
            "x86_64" => Some(Self::X86_64),
            _ => None,
        }
    }
}

impl fmt::Display for AbiFamily {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The device kinds the schema admits. Only a Nirman-managed local emulator is
/// in scope (BS §2, ADR-257): a physical device is not a supported target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeviceKind {
    /// A Nirman-managed local Android emulator.
    Emulator,
}

impl DeviceKind {
    /// The schema token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Emulator => "EMULATOR",
        }
    }
}

/// Why an adapter identity record is not the schema shape it claims to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceAdapterDefect {
    /// `adapterId` is empty.
    EmptyAdapterId,
    /// `adapterVersion` is empty.
    EmptyAdapterVersion,
    /// `supportedAbiFamilies` is empty.
    NoAbiFamilies,
    /// `supportedAndroidApiLevels` is empty.
    NoApiLevels,
    /// An API level is outside the range Android defines.
    ApiLevelOutOfRange(u32),
    /// `supportedDeviceKinds` is empty or names a kind outside `[EMULATOR]`.
    UnsupportedDeviceKind,
}

impl DeviceAdapterDefect {
    /// A stable code for logs and typed errors.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::EmptyAdapterId => "DEVICE_ADAPTER_ID_EMPTY",
            Self::EmptyAdapterVersion => "DEVICE_ADAPTER_VERSION_EMPTY",
            Self::NoAbiFamilies => "DEVICE_ADAPTER_NO_ABI",
            Self::NoApiLevels => "DEVICE_ADAPTER_NO_API_LEVEL",
            Self::ApiLevelOutOfRange(_) => "DEVICE_ADAPTER_API_LEVEL_RANGE",
            Self::UnsupportedDeviceKind => "DEVICE_ADAPTER_KIND_UNSUPPORTED",
        }
    }
}

impl fmt::Display for DeviceAdapterDefect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyAdapterId => formatter.write_str("the adapter id is empty"),
            Self::EmptyAdapterVersion => formatter.write_str("the adapter version is empty"),
            Self::NoAbiFamilies => {
                formatter.write_str("the adapter declares no supported ABI family")
            }
            Self::NoApiLevels => {
                formatter.write_str("the adapter declares no supported Android API level")
            }
            Self::ApiLevelOutOfRange(level) => {
                write!(formatter, "Android API level {level} is outside 1..=99")
            }
            Self::UnsupportedDeviceKind => formatter.write_str(
                "supportedDeviceKinds must be exactly [EMULATOR]: only a Nirman-managed local emulator is in scope",
            ),
        }
    }
}

/// The adapter identity record of `nirman-schemas.md` §2.68.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidDeviceAdapterRecord {
    /// `adapterId` of the record.
    pub adapter_id: String,
    /// `adapterVersion` of the record.
    pub adapter_version: String,
    /// `supportedAbiFamilies`, sorted and duplicate-free.
    pub supported_abi_families: Vec<AbiFamily>,
    /// `supportedAndroidApiLevels`, ascending and duplicate-free.
    pub supported_android_api_levels: Vec<u32>,
    /// `supportedDeviceKinds`; the schema fixes it to `[EMULATOR]`.
    pub supported_device_kinds: Vec<DeviceKind>,
}

impl AndroidDeviceAdapterRecord {
    /// The record for the Nirman-managed x86_64 emulator lane of TA §49.4,
    /// covering the API levels a provisioned system image can offer.
    #[must_use]
    pub fn emulator(adapter_id: impl Into<String>, adapter_version: impl Into<String>) -> Self {
        Self {
            adapter_id: adapter_id.into(),
            adapter_version: adapter_version.into(),
            supported_abi_families: vec![AbiFamily::X86_64],
            supported_android_api_levels: (21..=99).collect(),
            supported_device_kinds: vec![DeviceKind::Emulator],
        }
    }

    /// Validates the record against the schema block, normalizing the two list
    /// fields to sorted, duplicate-free order so record identity does not
    /// depend on the order a caller wrote.
    ///
    /// # Errors
    ///
    /// Returns the first defect found.
    pub fn normalized(mut self) -> Result<Self, DeviceAdapterDefect> {
        if self.adapter_id.trim().is_empty() {
            return Err(DeviceAdapterDefect::EmptyAdapterId);
        }
        if self.adapter_version.trim().is_empty() {
            return Err(DeviceAdapterDefect::EmptyAdapterVersion);
        }
        if self.supported_abi_families.is_empty() {
            return Err(DeviceAdapterDefect::NoAbiFamilies);
        }
        if self.supported_android_api_levels.is_empty() {
            return Err(DeviceAdapterDefect::NoApiLevels);
        }
        if self.supported_device_kinds != [DeviceKind::Emulator] {
            return Err(DeviceAdapterDefect::UnsupportedDeviceKind);
        }
        self.supported_abi_families.sort();
        self.supported_abi_families.dedup();
        self.supported_android_api_levels.sort_unstable();
        self.supported_android_api_levels.dedup();
        if let Some(level) = self
            .supported_android_api_levels
            .iter()
            .find(|level| !(1..=99).contains(*level))
        {
            return Err(DeviceAdapterDefect::ApiLevelOutOfRange(*level));
        }
        Ok(self)
    }

    /// Whether the adapter advertises `abi`.
    #[must_use]
    pub fn supports_abi(&self, abi: AbiFamily) -> bool {
        self.supported_abi_families.contains(&abi)
    }

    /// Whether the adapter advertises `api_level`.
    #[must_use]
    pub fn supports_api_level(&self, api_level: u32) -> bool {
        self.supported_android_api_levels.contains(&api_level)
    }
}

// ---------------------------------------------------------------------------
// The operation registry of schema §2.68
// ---------------------------------------------------------------------------

/// One operation of the adapter contract: its schema name, parameters, result,
/// and declared error set.
///
/// The registry is data so that operation coverage is auditable without reading
/// the trait: [`DEVICE_OPERATIONS`] must reproduce schema §2.68 exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceOperationSpec {
    /// The operation name, spelled as the schema spells it.
    pub name: &'static str,
    /// The declared parameters, empty when the operation takes none.
    pub params: &'static [&'static str],
    /// The declared result type.
    pub returns: &'static str,
    /// The declared error types.
    pub errors: &'static [&'static str],
}

/// The 28 operations of `nirman-schemas.md` §2.68, in schema order.
pub const DEVICE_OPERATIONS: [DeviceOperationSpec; 28] = [
    DeviceOperationSpec {
        name: "enumerate",
        params: &[],
        returns: "DeviceEnumerationResult",
        errors: &["DeviceEnumerationError"],
    },
    DeviceOperationSpec {
        name: "acquire",
        params: &["deviceDescriptor"],
        returns: "DeviceAcquisitionResult",
        errors: &["DeviceAcquisitionError", "DeviceUnavailableError"],
    },
    DeviceOperationSpec {
        name: "prepare",
        params: &[],
        returns: "DevicePreparationResult",
        errors: &["DevicePreparationError"],
    },
    DeviceOperationSpec {
        name: "boot",
        params: &[],
        returns: "DeviceBootResult",
        errors: &["DeviceBootError", "BootTimeoutError"],
    },
    DeviceOperationSpec {
        name: "waitReady",
        params: &["timeoutMs"],
        returns: "DeviceReadyResult",
        errors: &["DeviceBootError", "BootTimeoutError"],
    },
    DeviceOperationSpec {
        name: "install",
        params: &["apkPath"],
        returns: "DeviceInstallResult",
        errors: &["DeviceInstallError", "InstallTimeoutError"],
    },
    DeviceOperationSpec {
        name: "uninstall",
        params: &["packageId"],
        returns: "DeviceUninstallResult",
        errors: &["DeviceUninstallError"],
    },
    DeviceOperationSpec {
        name: "launch",
        params: &["packageId", "activity"],
        returns: "DeviceLaunchResult",
        errors: &["DeviceLaunchError", "LaunchTimeoutError"],
    },
    DeviceOperationSpec {
        name: "forceStop",
        params: &["packageId"],
        returns: "DeviceForceStopResult",
        errors: &["DeviceForceStopError"],
    },
    DeviceOperationSpec {
        name: "reload",
        params: &[],
        returns: "DeviceReloadResult",
        errors: &["DeviceReloadError"],
    },
    DeviceOperationSpec {
        name: "interact",
        params: &["input"],
        returns: "DeviceInteractionResult",
        errors: &["DeviceInteractionError", "InteractionTimeoutError"],
    },
    DeviceOperationSpec {
        name: "setOrientation",
        params: &["orientation"],
        returns: "DeviceOrientationResult",
        errors: &["DeviceOrientationError"],
    },
    DeviceOperationSpec {
        name: "setNetworkState",
        params: &["state"],
        returns: "DeviceNetworkStateResult",
        errors: &["DeviceNetworkStateError"],
    },
    DeviceOperationSpec {
        name: "sendToBackground",
        params: &["packageId", "durationMs"],
        returns: "DeviceBackgroundResult",
        errors: &["DeviceBackgroundError"],
    },
    DeviceOperationSpec {
        name: "seedClock",
        params: &["isoTime"],
        returns: "DeviceClockSeedResult",
        errors: &["DeviceClockError"],
    },
    DeviceOperationSpec {
        name: "advanceClock",
        params: &["durationMs"],
        returns: "DeviceClockAdvanceResult",
        errors: &["DeviceClockError"],
    },
    DeviceOperationSpec {
        name: "waitFor",
        params: &["condition", "timeoutMs"],
        returns: "DeviceWaitResult",
        errors: &["DeviceWaitTimeout"],
    },
    DeviceOperationSpec {
        name: "runInstrumentation",
        params: &["packageId", "testPackageId"],
        returns: "InstrumentationResult",
        errors: &["InstrumentationError"],
    },
    DeviceOperationSpec {
        name: "captureScreenshot",
        params: &[],
        returns: "ScreenshotResult",
        errors: &["ScreenshotCaptureError"],
    },
    DeviceOperationSpec {
        name: "captureUiHierarchy",
        params: &[],
        returns: "UiHierarchyResult",
        errors: &["UiHierarchyCaptureError"],
    },
    DeviceOperationSpec {
        name: "collectLogcat",
        params: &["filter", "since"],
        returns: "LogcatResult",
        errors: &["LogcatCollectionError"],
    },
    DeviceOperationSpec {
        name: "collectCrash",
        params: &[],
        returns: "CrashResult",
        errors: &["CrashCollectionError"],
    },
    DeviceOperationSpec {
        name: "collectPermissionState",
        params: &[],
        returns: "PermissionStateResult",
        errors: &["PermissionStateCollectionError"],
    },
    DeviceOperationSpec {
        name: "collectNotifications",
        params: &["packageId"],
        returns: "NotificationCollectionResult",
        errors: &["NotificationCollectionError"],
    },
    DeviceOperationSpec {
        name: "reset",
        params: &[],
        returns: "DeviceResetResult",
        errors: &["DeviceResetError"],
    },
    DeviceOperationSpec {
        name: "snapshot",
        params: &[],
        returns: "DeviceSnapshotResult",
        errors: &["DeviceSnapshotError"],
    },
    DeviceOperationSpec {
        name: "restore",
        params: &["snapshotId"],
        returns: "DeviceRestoreResult",
        errors: &["DeviceRestoreError"],
    },
    DeviceOperationSpec {
        name: "release",
        params: &[],
        returns: "DeviceReleaseResult",
        errors: &["DeviceReleaseError"],
    },
];

// ---------------------------------------------------------------------------
// Parameters and result records
// ---------------------------------------------------------------------------

/// The orientation an application can be fixed to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ScreenOrientation {
    /// Upright.
    Portrait,
    /// Rotated.
    Landscape,
}

impl ScreenOrientation {
    /// The schema token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Portrait => "PORTRAIT",
            Self::Landscape => "LANDSCAPE",
        }
    }

    /// The `user_rotation` setting value of the orientation.
    #[must_use]
    pub const fn user_rotation(self) -> u8 {
        match self {
            Self::Portrait => 0,
            Self::Landscape => 1,
        }
    }
}

/// The connectivity state a scenario can declare.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NetworkState {
    /// Wi-Fi and mobile data on.
    Online,
    /// Both off.
    Offline,
    /// Airplane mode on.
    Airplane,
    /// Connectivity present but shaped.
    Throttled,
}

impl NetworkState {
    /// The schema token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Online => "ONLINE",
            Self::Offline => "OFFLINE",
            Self::Airplane => "AIRPLANE",
            Self::Throttled => "THROTTLED",
        }
    }
}

/// One deterministic interaction the adapter can perform (schema §2.68
/// `InteractionInput`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum InteractionInput {
    /// A tap at device coordinates.
    Tap {
        /// Horizontal coordinate in device pixels.
        x: u32,
        /// Vertical coordinate in device pixels.
        y: u32,
    },
    /// A long press at device coordinates.
    LongPress {
        /// Horizontal coordinate in device pixels.
        x: u32,
        /// Vertical coordinate in device pixels.
        y: u32,
        /// How long the press is held.
        duration_ms: u64,
    },
    /// A swipe between two points.
    Swipe {
        /// Start coordinate.
        from: (u32, u32),
        /// End coordinate.
        to: (u32, u32),
        /// How long the swipe takes.
        duration_ms: u64,
    },
    /// A scroll in one direction.
    Scroll {
        /// Horizontal coordinate the scroll starts at.
        x: u32,
        /// Vertical coordinate the scroll starts at.
        y: u32,
        /// `up`, `down`, `left`, or `right`.
        direction: String,
        /// How far the scroll travels.
        distance: u32,
    },
    /// Typed text into the focused field.
    Text {
        /// The text to type. A newline, NUL, or carriage return is refused.
        text: String,
    },
    /// A single key event by Android key name.
    Key {
        /// The key name, for example `ENTER`.
        key: String,
    },
    /// The back key.
    Back,
    /// The home key.
    Home,
}

/// A condition `waitFor` polls a captured surface for (schema §2.68
/// `WaitCondition`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "condition")]
pub enum WaitCondition {
    /// An element with this resource id is present.
    ElementPresent {
        /// The resource id the capture must contain.
        resource_id: String,
    },
    /// No element with this resource id is present.
    ElementAbsent {
        /// The resource id the capture must not contain.
        resource_id: String,
    },
    /// This text is present.
    TextPresent {
        /// The text the capture must contain.
        text: String,
    },
    /// The named activity is resumed.
    ActivityResumed {
        /// The activity component the device must report as resumed.
        activity: String,
    },
    /// The device reports no running window animations.
    Idle,
    /// A notification is present.
    NotificationPresent {
        /// The package whose notification must be present.
        package_id: String,
    },
}

/// One observed emulator, as `enumerate` reports it (schema §2.68
/// `DeviceDescriptor`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceDescriptor {
    /// The device serial, for example `emulator-5554`.
    pub device_id: String,
    /// The device kind, always [`DeviceKind::Emulator`].
    pub kind: DeviceKind,
    /// The API level, once a query observed it.
    pub api_level: Option<u32>,
    /// The ABI family, once a query observed it.
    pub abi_family: Option<AbiFamily>,
    /// The form factor the emulator reports, when a query observed it.
    pub form_factor: String,
}

/// The observation envelope TA §73.12 requires of every result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceOperationObservation {
    /// `adapterId` of the adapter that observed the operation.
    pub adapter_id: String,
    /// `adapterVersion` of the adapter.
    pub adapter_version: String,
    /// The device the operation ran against; empty before a session exists.
    pub device_id: String,
    /// The device session, empty before a session exists.
    pub device_session_id: String,
    /// The runtime session of the running application.
    pub runtime_session_id: String,
    /// The environment fingerprint the session was acquired against.
    pub environment_fingerprint: String,
    /// The fingerprint of the last observed application state.
    pub application_state_fingerprint: String,
    /// Evidence the operation produced or consumed.
    pub evidence_references: Vec<String>,
    /// The failure classification, empty when the operation did not fail.
    pub failure_classification: String,
    /// What invalidates the observation (revision, toolchain, environment,
    /// device identity, capability revocation).
    pub invalidation_dependencies: Vec<String>,
}

/// One operation result with its observation envelope.
macro_rules! device_result {
    ($(#[$meta:meta])* $name:ident { $( $(#[$field_meta:meta])* $field:ident : $kind:ty ),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub struct $name {
            $( $(#[$field_meta])* pub $field: $kind, )*
            /// The observation envelope of TA §73.12.
            pub observation: DeviceOperationObservation,
        }
    };
}

device_result! {
    /// The devices `enumerate` observed.
    DeviceEnumerationResult {
        /// Every Nirman-managed local emulator the device bridge reported.
        devices: Vec<DeviceDescriptor>,
    }
}

device_result! {
    /// The session `acquire` established.
    DeviceAcquisitionResult {
        /// The allocated device-session identity.
        device_session_id: String,
        /// The allocated runtime-session identity.
        runtime_session_id: String,
        /// The environment fingerprint the session was acquired against.
        environment_fingerprint: String,
        /// The device the session holds.
        device_id: String,
        /// The API level the device reported.
        api_level: u32,
        /// The ABI family the device reported.
        abi_family: AbiFamily,
    }
}

device_result! {
    /// The hygiene preparation `prepare` applied.
    DevicePreparationResult {
        /// Whether every hygiene command succeeded.
        prepared: bool,
        /// The fingerprint of the prepared device state.
        device_state_fingerprint: String,
        /// The toolchain lock the preparation ran under.
        toolchain_lock_id: String,
    }
}

device_result! {
    /// The outcome of `boot`.
    DeviceBootResult {
        /// Whether the device reported a completed boot.
        booted: bool,
        /// When the boot was observed, in epoch milliseconds.
        boot_timestamp: u64,
        /// The API level of the booted device.
        api_level: u32,
        /// The ABI family of the booted device.
        abi_family: AbiFamily,
    }
}

device_result! {
    /// The readiness `waitReady` observed.
    DeviceReadyResult {
        /// Whether the device is ready for install and launch.
        ready: bool,
        /// When readiness was observed, in epoch milliseconds.
        ready_timestamp: u64,
        /// What the readiness probe observed.
        health_observation: String,
    }
}

device_result! {
    /// The outcome of `install`.
    DeviceInstallResult {
        /// Whether the install reported success.
        installed: bool,
        /// When the install finished, in epoch milliseconds.
        install_timestamp: u64,
        /// The package the artifact installs.
        package_id: String,
    }
}

device_result! {
    /// The outcome of `uninstall`.
    DeviceUninstallResult {
        /// Whether the uninstall reported success.
        uninstalled: bool,
        /// When the uninstall finished, in epoch milliseconds.
        uninstall_timestamp: u64,
    }
}

device_result! {
    /// The outcome of `launch`.
    DeviceLaunchResult {
        /// Whether the launch reported success.
        launched: bool,
        /// When the launch was observed, in epoch milliseconds.
        launch_timestamp: u64,
        /// The process id the device reported, `0` when it reported none.
        process_id: u32,
    }
}

device_result! {
    /// The outcome of `forceStop`.
    DeviceForceStopResult {
        /// Whether the force-stop reported success.
        stopped: bool,
        /// When the force-stop finished, in epoch milliseconds.
        stop_timestamp: u64,
    }
}

device_result! {
    /// The outcome of `reload`.
    DeviceReloadResult {
        /// Whether the remembered launch target was restarted.
        reloaded: bool,
        /// When the reload finished, in epoch milliseconds.
        reload_timestamp: u64,
    }
}

device_result! {
    /// The outcome of `interact`.
    DeviceInteractionResult {
        /// The identity of the interaction.
        interaction_id: String,
        /// Whether the interaction command succeeded.
        result: bool,
        /// The screenshot evidence reference the interaction produced.
        screenshot_ref: String,
        /// The UI-hierarchy evidence reference the interaction produced.
        ui_hierarchy_ref: String,
        /// The system surfaces the adapter had to handle.
        surfaces: Vec<SurfaceRecord>,
    }
}

device_result! {
    /// The outcome of `setOrientation`.
    DeviceOrientationResult {
        /// The orientation the device was set to.
        orientation: ScreenOrientation,
        /// Whether the device reported the configuration change.
        configuration_change_observed: bool,
        /// The screenshot evidence reference.
        screenshot_ref: String,
        /// The UI-hierarchy evidence reference.
        ui_hierarchy_ref: String,
    }
}

device_result! {
    /// The outcome of `setNetworkState`.
    DeviceNetworkStateResult {
        /// The state the device was set to.
        state: NetworkState,
        /// When the state was applied, in epoch milliseconds.
        applied_at: u64,
    }
}

device_result! {
    /// The outcome of `sendToBackground`.
    DeviceBackgroundResult {
        /// Whether the process survived the background interval.
        process_survived: bool,
        /// The activity the device resumed, empty when none was reported.
        resumed_activity: String,
        /// The screenshot evidence reference.
        screenshot_ref: String,
    }
}

device_result! {
    /// The outcome of `seedClock`.
    DeviceClockSeedResult {
        /// The UTC instant the scenario clock starts from.
        clock_basis: String,
        /// When the seed was applied, in epoch milliseconds.
        applied_at: u64,
        /// The fingerprint of the seeded device state.
        device_state_fingerprint: String,
    }
}

device_result! {
    /// The outcome of `advanceClock`.
    DeviceClockAdvanceResult {
        /// How many virtual milliseconds were advanced.
        advanced_ms: u64,
        /// The alarms the device reported as fired.
        alarms_fired: Vec<String>,
        /// The notifications the device posted after the advance.
        notifications_posted: Vec<String>,
        /// The fingerprint of the advanced device state.
        device_state_fingerprint: String,
    }
}

device_result! {
    /// The outcome of `waitFor`.
    DeviceWaitResult {
        /// Whether the condition was satisfied inside the timeout.
        satisfied: bool,
        /// How long the wait took, in milliseconds.
        elapsed_ms: u64,
        /// The identity of the UI-hierarchy observation that satisfied the
        /// condition; empty when no capture was needed.
        screen_model_id: String,
    }
}

device_result! {
    /// The outcome of `runInstrumentation`.
    InstrumentationResult {
        /// How many tests the runner reported.
        tests_run: u32,
        /// How many of them passed.
        tests_passed: u32,
        /// The failed tests, one entry per failure line.
        test_failures: Vec<String>,
        /// The Logcat evidence reference holding the run.
        logcat_ref: String,
    }
}

device_result! {
    /// The outcome of `captureScreenshot`.
    ScreenshotResult {
        /// The identity of the screenshot.
        screenshot_id: String,
        /// The evidence reference of the screenshot file.
        screenshot_ref: String,
        /// When the capture happened, in epoch milliseconds.
        captured_at: u64,
        /// The fingerprint of the device state at capture time.
        device_state_fingerprint: String,
    }
}

device_result! {
    /// The outcome of `captureUiHierarchy`.
    UiHierarchyResult {
        /// The identity of the hierarchy capture.
        ui_hierarchy_id: String,
        /// The evidence reference of the hierarchy file.
        ui_hierarchy_ref: String,
        /// When the capture happened, in epoch milliseconds.
        captured_at: u64,
        /// The class of the surface the capture showed.
        window_kind: String,
    }
}

device_result! {
    /// The outcome of `collectLogcat`.
    LogcatResult {
        /// The identity of the collection.
        logcat_id: String,
        /// The evidence reference of the Logcat file.
        logcat_ref: String,
        /// How many lines the collection holds.
        line_count: u64,
        /// When the collection finished, in epoch milliseconds.
        captured_at: u64,
    }
}

device_result! {
    /// The outcome of `collectCrash`.
    CrashResult {
        /// The identity of the crash observation.
        crash_id: String,
        /// The evidence reference of the crash observation.
        crash_ref: String,
        /// The crash type the device reported, empty when none did.
        crash_type: String,
        /// The stack trace the device reported, empty when none did.
        stack_trace: String,
        /// When the collection happened, in epoch milliseconds.
        captured_at: u64,
        /// Whether the device buffer held a crash at all.
        crash_observed: bool,
    }
}

device_result! {
    /// The outcome of `collectPermissionState`.
    PermissionStateResult {
        /// The identity of the permission observation.
        permission_state_id: String,
        /// One entry per permission the device reported.
        permissions: Vec<PermissionState>,
        /// When the collection happened, in epoch milliseconds.
        captured_at: u64,
    }
}

device_result! {
    /// The outcome of `collectNotifications`.
    NotificationCollectionResult {
        /// The identity of the notification observation.
        notification_id: String,
        /// One entry per posted notification.
        notifications: Vec<NotificationEntry>,
        /// When the collection happened, in epoch milliseconds.
        captured_at: u64,
    }
}

device_result! {
    /// The outcome of `reset`.
    DeviceResetResult {
        /// Whether the reset command succeeded.
        reset: bool,
        /// When the reset finished, in epoch milliseconds.
        reset_timestamp: u64,
    }
}

device_result! {
    /// The outcome of `snapshot`.
    DeviceSnapshotResult {
        /// The snapshot name the emulator saved.
        snapshot_id: String,
        /// The evidence reference of the snapshot.
        snapshot_ref: String,
        /// The fingerprint of the device state at snapshot time.
        device_state_fingerprint: String,
    }
}

device_result! {
    /// The outcome of `restore`.
    DeviceRestoreResult {
        /// Whether the emulator reported the restore.
        restored: bool,
        /// When the restore finished, in epoch milliseconds.
        restore_timestamp: u64,
    }
}

device_result! {
    /// The outcome of `release`.
    DeviceReleaseResult {
        /// Whether the session was released.
        released: bool,
        /// When the release finished, in epoch milliseconds.
        release_timestamp: u64,
    }
}

/// One system surface the adapter handled during an interaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurfaceRecord {
    /// The window kind the adapter classified.
    pub window_kind: String,
    /// The dialog kind, empty when the surface was the application window.
    pub dialog_kind: String,
    /// The handling applied.
    pub handling: String,
    /// The evidence reference the handling produced, empty when none was
    /// required.
    pub evidence_reference: String,
}

/// One permission the device reported (`collectPermissionState`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionState {
    /// The permission name.
    pub permission: String,
    /// Whether the device reports it granted.
    pub granted: bool,
}

/// One posted notification (`collectNotifications`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationEntry {
    /// The package that posted it.
    pub package_id: String,
    /// The notification id the device reported.
    pub notification_id: String,
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// The declared error kind of one operation failure (schema §2.68).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeviceAdapterErrorKind {
    /// `DeviceEnumerationError`.
    Enumeration,
    /// `DeviceAcquisitionError`.
    Acquisition,
    /// `DeviceUnavailableError`.
    Unavailable,
    /// `DevicePreparationError`.
    Preparation,
    /// `DeviceBootError`.
    Boot,
    /// `BootTimeoutError`.
    BootTimeout,
    /// `DeviceInstallError`.
    Install,
    /// `InstallTimeoutError`.
    InstallTimeout,
    /// `DeviceUninstallError`.
    Uninstall,
    /// `DeviceLaunchError`.
    Launch,
    /// `LaunchTimeoutError`.
    LaunchTimeout,
    /// `DeviceForceStopError`.
    ForceStop,
    /// `DeviceReloadError`.
    Reload,
    /// `DeviceInteractionError`.
    Interaction,
    /// `InteractionTimeoutError`.
    InteractionTimeout,
    /// `DeviceOrientationError`.
    Orientation,
    /// `DeviceNetworkStateError`.
    NetworkState,
    /// `DeviceBackgroundError`.
    Background,
    /// `DeviceClockError`.
    Clock,
    /// `DeviceWaitTimeout`.
    WaitTimeout,
    /// `InstrumentationError`.
    Instrumentation,
    /// `ScreenshotCaptureError`.
    Screenshot,
    /// `UiHierarchyCaptureError`.
    UiHierarchy,
    /// `LogcatCollectionError`.
    Logcat,
    /// `CrashCollectionError`.
    Crash,
    /// `PermissionStateCollectionError`.
    PermissionState,
    /// `NotificationCollectionError`.
    Notification,
    /// `DeviceResetError`.
    Reset,
    /// `DeviceSnapshotError`.
    Snapshot,
    /// `DeviceRestoreError`.
    Restore,
    /// `DeviceReleaseError`.
    Release,
}

impl DeviceAdapterErrorKind {
    /// The error name the schema declares.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Enumeration => "DeviceEnumerationError",
            Self::Acquisition => "DeviceAcquisitionError",
            Self::Unavailable => "DeviceUnavailableError",
            Self::Preparation => "DevicePreparationError",
            Self::Boot => "DeviceBootError",
            Self::BootTimeout => "BootTimeoutError",
            Self::Install => "DeviceInstallError",
            Self::InstallTimeout => "InstallTimeoutError",
            Self::Uninstall => "DeviceUninstallError",
            Self::Launch => "DeviceLaunchError",
            Self::LaunchTimeout => "LaunchTimeoutError",
            Self::ForceStop => "DeviceForceStopError",
            Self::Reload => "DeviceReloadError",
            Self::Interaction => "DeviceInteractionError",
            Self::InteractionTimeout => "InteractionTimeoutError",
            Self::Orientation => "DeviceOrientationError",
            Self::NetworkState => "DeviceNetworkStateError",
            Self::Background => "DeviceBackgroundError",
            Self::Clock => "DeviceClockError",
            Self::WaitTimeout => "DeviceWaitTimeout",
            Self::Instrumentation => "InstrumentationError",
            Self::Screenshot => "ScreenshotCaptureError",
            Self::UiHierarchy => "UiHierarchyCaptureError",
            Self::Logcat => "LogcatCollectionError",
            Self::Crash => "CrashCollectionError",
            Self::PermissionState => "PermissionStateCollectionError",
            Self::Notification => "NotificationCollectionError",
            Self::Reset => "DeviceResetError",
            Self::Snapshot => "DeviceSnapshotError",
            Self::Restore => "DeviceRestoreError",
            Self::Release => "DeviceReleaseError",
        }
    }
}

/// One operation failure.
///
/// The adapter raises the error kind the schema declares for the operation; the
/// message names what the device or the device bridge reported. A failure is an
/// observation, never a completion decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceAdapterError {
    /// The declared error kind.
    pub kind: DeviceAdapterErrorKind,
    /// What was observed.
    pub message: String,
}

impl DeviceAdapterError {
    /// Build an error of `kind`.
    #[must_use]
    pub fn new(kind: DeviceAdapterErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    /// The stable code, which is the schema error name.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        self.kind.as_str()
    }
}

impl fmt::Display for DeviceAdapterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.kind.as_str(), self.message)
    }
}

impl std::error::Error for DeviceAdapterError {}

// ---------------------------------------------------------------------------
// The contract
// ---------------------------------------------------------------------------

/// The device execution contract of TA §73.12.
///
/// Every operation returns its schema result with the TA §73.12 observation
/// envelope. Operations are `&mut self` because the adapter holds the session
/// state they advance; the adapter is invoked serially by the preview
/// coordinator, never concurrently.
pub trait AndroidDeviceAdapter {
    /// The adapter identity record of schema §2.68.
    fn record(&self) -> &AndroidDeviceAdapterRecord;

    /// The last observation envelope, which names the active session.
    fn observation(&self) -> &DeviceOperationObservation;

    /// Enumerates the Nirman-managed local emulators.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Enumeration`] when the device bridge cannot be
    /// queried.
    fn enumerate(&mut self) -> Result<DeviceEnumerationResult, DeviceAdapterError>;

    /// Acquires the device session for `descriptor`.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Acquisition`] when the adapter's identity does
    /// not cover the descriptor, and
    /// [`DeviceAdapterErrorKind::Unavailable`] when the device is not present or
    /// no longer reports the API level or ABI the descriptor claims.
    fn acquire(
        &mut self,
        descriptor: DeviceDescriptor,
    ) -> Result<DeviceAcquisitionResult, DeviceAdapterError>;

    /// Applies the session hygiene policy.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Preparation`] when no session is acquired or a
    /// hygiene command fails.
    fn prepare(&mut self) -> Result<DevicePreparationResult, DeviceAdapterError>;

    /// Boots the acquired device.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Boot`] when the device reports a failed boot,
    /// and [`DeviceAdapterErrorKind::BootTimeout`] when the boot does not
    /// complete inside the configured timeout.
    fn boot(&mut self) -> Result<DeviceBootResult, DeviceAdapterError>;

    /// Waits for the device to be ready for install and launch.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Boot`] when the probe fails, and
    /// [`DeviceAdapterErrorKind::BootTimeout`] when `timeout_ms` elapses first.
    fn wait_ready(&mut self, timeout_ms: u64) -> Result<DeviceReadyResult, DeviceAdapterError>;

    /// Installs an APK.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Install`] when the artifact is not an absolute
    /// existing file or the install fails, and
    /// [`DeviceAdapterErrorKind::InstallTimeout`] when the install times out.
    fn install(&mut self, apk_path: &str) -> Result<DeviceInstallResult, DeviceAdapterError>;

    /// Uninstalls a package.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Uninstall`] when the uninstall fails.
    fn uninstall(&mut self, package_id: &str) -> Result<DeviceUninstallResult, DeviceAdapterError>;

    /// Launches an activity of a package.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Launch`] when the component is malformed or the
    /// launch fails, and [`DeviceAdapterErrorKind::LaunchTimeout`] when the
    /// launch does not report status inside the timeout.
    fn launch(
        &mut self,
        package_id: &str,
        activity: &str,
    ) -> Result<DeviceLaunchResult, DeviceAdapterError>;

    /// Forces a package to stop.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::ForceStop`] when the command fails.
    fn force_stop(&mut self, package_id: &str)
    -> Result<DeviceForceStopResult, DeviceAdapterError>;

    /// Restarts the remembered launch target.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Reload`] when no launch target is remembered or
    /// the restart fails.
    fn reload(&mut self) -> Result<DeviceReloadResult, DeviceAdapterError>;

    /// Performs one deterministic interaction and handles any system surface it
    /// raises.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Interaction`] when the input is invalid, the
    /// command fails, or a surface cannot be handled, and
    /// [`DeviceAdapterErrorKind::InteractionTimeout`] when the input command
    /// times out.
    fn interact(
        &mut self,
        input: InteractionInput,
    ) -> Result<DeviceInteractionResult, DeviceAdapterError>;

    /// Fixes the device orientation.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Orientation`] when the setting cannot be
    /// applied or observed.
    fn set_orientation(
        &mut self,
        orientation: ScreenOrientation,
    ) -> Result<DeviceOrientationResult, DeviceAdapterError>;

    /// Applies a connectivity state.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::NetworkState`] when a command fails.
    fn set_network_state(
        &mut self,
        state: NetworkState,
    ) -> Result<DeviceNetworkStateResult, DeviceAdapterError>;

    /// Sends the application to the background for `duration_ms` and observes
    /// whether its process survived.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Background`] when the observation fails.
    fn send_to_background(
        &mut self,
        package_id: &str,
        duration_ms: u64,
    ) -> Result<DeviceBackgroundResult, DeviceAdapterError>;

    /// Seeds the scenario's virtual clock.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Clock`] when `iso_time` is not a UTC instant or
    /// the device refuses the clock write.
    fn seed_clock(&mut self, iso_time: &str) -> Result<DeviceClockSeedResult, DeviceAdapterError>;

    /// Advances the seeded virtual clock by `duration_ms`.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Clock`] when no clock was seeded, the advance is
    /// zero, or the device refuses the clock write.
    fn advance_clock(
        &mut self,
        duration_ms: u64,
    ) -> Result<DeviceClockAdvanceResult, DeviceAdapterError>;

    /// Waits for a condition on the device surface.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::WaitTimeout`] when the condition is not
    /// satisfied inside `timeout_ms`.
    fn wait_for(
        &mut self,
        condition: WaitCondition,
        timeout_ms: u64,
    ) -> Result<DeviceWaitResult, DeviceAdapterError>;

    /// Runs an instrumentation test package.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Instrumentation`] when the runner component is
    /// malformed or the run fails to start.
    fn run_instrumentation(
        &mut self,
        package_id: &str,
        test_package_id: &str,
    ) -> Result<InstrumentationResult, DeviceAdapterError>;

    /// Captures a screenshot.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Screenshot`] when the capture or the pull
    /// fails.
    fn capture_screenshot(&mut self) -> Result<ScreenshotResult, DeviceAdapterError>;

    /// Captures the UI hierarchy.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::UiHierarchy`] when the capture or the pull
    /// fails.
    fn capture_ui_hierarchy(&mut self) -> Result<UiHierarchyResult, DeviceAdapterError>;

    /// Collects Logcat output.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Logcat`] when the collection fails.
    fn collect_logcat(
        &mut self,
        filter: &str,
        since: &str,
    ) -> Result<LogcatResult, DeviceAdapterError>;

    /// Collects the last crash the device recorded.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Crash`] when the crash buffer cannot be read.
    fn collect_crash(&mut self) -> Result<CrashResult, DeviceAdapterError>;

    /// Collects the permission state of the configured package.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::PermissionState`] when the package dump cannot
    /// be read.
    fn collect_permission_state(&mut self) -> Result<PermissionStateResult, DeviceAdapterError>;

    /// Collects posted notifications, optionally for one package.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Notification`] when the notification dump
    /// cannot be read.
    fn collect_notifications(
        &mut self,
        package_id: &str,
    ) -> Result<NotificationCollectionResult, DeviceAdapterError>;

    /// Clears the application's data.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Reset`] when the clear fails.
    fn reset(&mut self) -> Result<DeviceResetResult, DeviceAdapterError>;

    /// Saves an emulator snapshot.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Snapshot`] when the emulator console refuses
    /// the save.
    fn snapshot(&mut self) -> Result<DeviceSnapshotResult, DeviceAdapterError>;

    /// Restores an emulator snapshot.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Restore`] when the emulator console refuses the
    /// load.
    fn restore(&mut self, snapshot_id: &str) -> Result<DeviceRestoreResult, DeviceAdapterError>;

    /// Releases the device session.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Release`] when no session is held.
    fn release(&mut self) -> Result<DeviceReleaseResult, DeviceAdapterError>;
}

// ---------------------------------------------------------------------------
// Observation clock
// ---------------------------------------------------------------------------

/// The host clock the adapter timestamps observations with.
///
/// A recording timestamp is not device evidence (TA §73.12): scenario time comes
/// only from [`AndroidDeviceAdapter::seed_clock`] and
/// [`AndroidDeviceAdapter::advance_clock`].
pub trait ObservationClock {
    /// Now, in epoch milliseconds.
    fn now_epoch_millis(&self) -> u64;
}

/// The host clock. Tests use [`FixedClock`] so every observation is
/// reproducible.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl ObservationClock for SystemClock {
    fn now_epoch_millis(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
            .unwrap_or(0)
    }
}

/// A clock that always reports the same instant.
#[derive(Debug, Clone, Copy, Default)]
pub struct FixedClock(pub u64);

impl ObservationClock for FixedClock {
    fn now_epoch_millis(&self) -> u64 {
        self.0
    }
}

// ---------------------------------------------------------------------------
// The emulator implementation
// ---------------------------------------------------------------------------

/// Everything the emulator adapter needs before it can operate.
#[derive(Debug, Clone)]
pub struct DeviceAdapterConfig {
    /// The adapter identity record.
    pub record: AndroidDeviceAdapterRecord,
    /// The `adb` executable of the provisioned toolchain (TA §49.4).
    pub adb: PathBuf,
    /// The workspace root the session's evidence files land under.
    pub workspace: PathBuf,
    /// The environment fingerprint of the session (BS §79).
    pub environment_fingerprint: String,
    /// The toolchain lock the session runs under.
    pub toolchain_lock_id: String,
    /// The package the session installs and observes.
    pub package_id: String,
    /// The system dialog rules the session's hygiene policy declared.
    pub dialog_rules: SystemDialogRuleTable,
    /// The scenario's declared runtime-permission path.
    pub permission_answer: PermissionAnswer,
    /// The per-command timeout.
    pub command_timeout: Duration,
}

impl DeviceAdapterConfig {
    /// Build a config and validate the invariants every operation relies on.
    ///
    /// # Errors
    ///
    /// [`DeviceAdapterErrorKind::Acquisition`] when the adapter record is not
    /// the schema shape, the workspace is not an existing directory, or an
    /// identity the operations need is empty.
    pub fn new(
        record: AndroidDeviceAdapterRecord,
        adb: impl Into<PathBuf>,
        workspace: impl Into<PathBuf>,
        environment_fingerprint: impl Into<String>,
        toolchain_lock_id: impl Into<String>,
        package_id: impl Into<String>,
    ) -> Result<Self, DeviceAdapterError> {
        let record = record.normalized().map_err(|defect| {
            DeviceAdapterError::new(DeviceAdapterErrorKind::Acquisition, defect.to_string())
        })?;
        let workspace = workspace.into();
        if !workspace.is_dir() {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Acquisition,
                format!("the workspace {} is not a directory", workspace.display()),
            ));
        }
        let config = Self {
            record,
            adb: adb.into(),
            workspace,
            environment_fingerprint: environment_fingerprint.into(),
            toolchain_lock_id: toolchain_lock_id.into(),
            package_id: package_id.into(),
            dialog_rules: SystemDialogRuleTable::canonical(),
            permission_answer: PermissionAnswer::Undeclared,
            command_timeout: DEFAULT_DEVICE_TIMEOUT,
        };
        for (field, value) in [
            ("environmentFingerprint", &config.environment_fingerprint),
            ("toolchainLockId", &config.toolchain_lock_id),
            ("packageId", &config.package_id),
        ] {
            if value.trim().is_empty() {
                return Err(DeviceAdapterError::new(
                    DeviceAdapterErrorKind::Acquisition,
                    format!("{field} is required: an operation cannot be attributed without it"),
                ));
            }
        }
        Ok(config)
    }

    /// Set the scenario's declared runtime-permission path (BS §56.3).
    #[must_use]
    pub fn with_permission_answer(mut self, answer: PermissionAnswer) -> Self {
        self.permission_answer = answer;
        self
    }

    /// Set the session's system dialog rules.
    #[must_use]
    pub fn with_dialog_rules(mut self, rules: SystemDialogRuleTable) -> Self {
        self.dialog_rules = rules;
        self
    }

    /// Set the per-command timeout.
    #[must_use]
    pub fn with_command_timeout(mut self, timeout: Duration) -> Self {
        self.command_timeout = timeout;
        self
    }
}

/// The session state one acquired device holds.
#[derive(Debug, Clone)]
struct SessionState {
    descriptor: DeviceDescriptor,
    device_session_id: String,
    runtime_session_id: String,
    prepared: bool,
    booted: bool,
    launch_target: Option<(String, String)>,
    clock_basis_epoch_millis: Option<u64>,
    clock_offset_ms: u64,
    state_fingerprint: String,
}

/// The Nirman-managed local emulator adapter (TA §73.12).
///
/// Every operation lowers to device-bridge commands run through the injected
/// [`ProcessRunner`], exactly as [`crate::build::GradleBuildExecutor`] lowers a
/// build to Gradle. The adapter performs no network access of its own, holds no
/// credential, and writes only into its workspace's evidence directory.
pub struct EmulatorDeviceAdapter<R> {
    runner: R,
    clock: Box<dyn ObservationClock + Send + Sync>,
    config: DeviceAdapterConfig,
    session: Option<SessionState>,
    observation: DeviceOperationObservation,
    evidence_sequence: u64,
    interaction_sequence: u64,
    observation_sequence: u64,
}

impl<R: ProcessRunner> EmulatorDeviceAdapter<R> {
    /// Bind the adapter to a runner, an observation clock, and a config.
    #[must_use]
    pub fn new(
        runner: R,
        clock: Box<dyn ObservationClock + Send + Sync>,
        config: DeviceAdapterConfig,
    ) -> Self {
        let observation = DeviceOperationObservation {
            adapter_id: config.record.adapter_id.clone(),
            adapter_version: config.record.adapter_version.clone(),
            device_id: String::new(),
            device_session_id: String::new(),
            runtime_session_id: String::new(),
            environment_fingerprint: config.environment_fingerprint.clone(),
            application_state_fingerprint: String::new(),
            evidence_references: Vec::new(),
            failure_classification: String::new(),
            invalidation_dependencies: vec![
                "projectRevision".to_owned(),
                "toolchainLockId".to_owned(),
                "environmentFingerprint".to_owned(),
                "deviceIdentity".to_owned(),
                "capabilityRevocation".to_owned(),
            ],
        };
        Self {
            runner,
            clock,
            config,
            session: None,
            observation,
            evidence_sequence: 0,
            interaction_sequence: 0,
            observation_sequence: 0,
        }
    }

    /// The config the adapter runs under.
    #[must_use]
    pub fn config(&self) -> &DeviceAdapterConfig {
        &self.config
    }

    fn now(&self) -> u64 {
        self.clock.now_epoch_millis()
    }

    fn envelope(&mut self, evidence: Vec<String>) -> DeviceOperationObservation {
        self.observation.evidence_references = evidence;
        self.observation.application_state_fingerprint = self
            .session
            .as_ref()
            .map(|session| session.state_fingerprint.clone())
            .unwrap_or_default();
        self.observation.clone()
    }

    fn refresh_identity(&mut self) {
        if let Some(session) = &self.session {
            self.observation.device_id = session.descriptor.device_id.clone();
            self.observation.device_session_id = session.device_session_id.clone();
            self.observation.runtime_session_id = session.runtime_session_id.clone();
        }
    }

    fn require_session(
        &self,
        kind: DeviceAdapterErrorKind,
    ) -> Result<&SessionState, DeviceAdapterError> {
        self.session.as_ref().ok_or_else(|| {
            DeviceAdapterError::new(
                kind,
                "no device session is acquired; acquire() must run first",
            )
        })
    }

    fn update_state_fingerprint(&mut self, facts: &[&str]) {
        let digest = Sha256::digest(facts.join("\u{1f}").as_bytes());
        let fingerprint = crate::roots::hex(&digest);
        if let Some(session) = &mut self.session {
            session.state_fingerprint = fingerprint;
        }
    }

    /// Allocates the next evidence identity: its id, its workspace-relative
    /// reference, and its absolute path.
    fn next_evidence(&mut self, name: &str, extension: &str) -> (String, String, PathBuf) {
        self.evidence_sequence += 1;
        let device = self
            .session
            .as_ref()
            .map(|session| session.descriptor.device_id.clone())
            .unwrap_or_else(|| "unacquired".to_owned());
        let id = format!("{name}-{:04}", self.evidence_sequence);
        let relative = format!("{EVIDENCE_ROOT}/{device}/{id}.{extension}");
        let path = self.config.workspace.join(&relative);
        (id, relative, path)
    }

    /// Writes `bytes` to a new evidence file.
    fn write_evidence(
        &mut self,
        name: &str,
        extension: &str,
        bytes: &[u8],
        kind: DeviceAdapterErrorKind,
    ) -> Result<(String, String), DeviceAdapterError> {
        let (id, relative, path) = self.next_evidence(name, extension);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                DeviceAdapterError::new(
                    kind,
                    format!(
                        "cannot create the evidence directory {}: {error}",
                        parent.display()
                    ),
                )
            })?;
        }
        std::fs::write(&path, bytes).map_err(|error| {
            DeviceAdapterError::new(kind, format!("cannot write {}: {error}", path.display()))
        })?;
        Ok((id, relative))
    }

    fn adb(&self, args: &[&str]) -> ProcessRequest {
        let mut request =
            ProcessRequest::new(self.config.adb.clone(), self.config.workspace.clone())
                .with_timeout(self.config.command_timeout)
                .with_max_output_bytes(DEVICE_MAX_OUTPUT_BYTES);
        request.args = args.iter().map(|arg| (*arg).to_string()).collect();
        request
    }

    fn device(&self, args: &[&str]) -> ProcessRequest {
        let serial = self
            .session
            .as_ref()
            .map(|session| session.descriptor.device_id.clone())
            .unwrap_or_default();
        let mut full = vec!["-s", serial.as_str()];
        full.extend_from_slice(args);
        self.adb(&full)
    }

    fn shell(&self, args: &[&str]) -> ProcessRequest {
        let serial = self
            .session
            .as_ref()
            .map(|session| session.descriptor.device_id.clone())
            .unwrap_or_default();
        let mut full = vec!["-s", serial.as_str(), "shell"];
        full.extend_from_slice(args);
        self.adb(&full)
    }

    /// Runs a command and returns its output, mapping a spawn failure to `kind`.
    fn run(
        &self,
        request: &ProcessRequest,
        kind: DeviceAdapterErrorKind,
    ) -> Result<ProcessOutput, DeviceAdapterError> {
        self.runner.run(request).map_err(|error| {
            let detail = match &error {
                crate::build::ProcessRunError::InvalidRequest(message)
                | crate::build::ProcessRunError::Io(message) => message.clone(),
                crate::build::ProcessRunError::SpawnFailed {
                    program,
                    message,
                    not_found,
                } => {
                    format!(
                        "cannot start {program}{}: {message}",
                        if *not_found { " (not found)" } else { "" }
                    )
                }
            };
            DeviceAdapterError::new(kind, format!("{}: {detail}", error.code()))
        })
    }

    /// Runs a device-shell command and requires exit code zero.
    fn shell_ok(
        &self,
        args: &[&str],
        kind: DeviceAdapterErrorKind,
    ) -> Result<ProcessOutput, DeviceAdapterError> {
        let output = self.run(&self.shell(args), kind)?;
        if output.timed_out {
            return Err(DeviceAdapterError::new(
                timeout_kind(kind),
                format!("the device command timed out: adb shell {}", args.join(" ")),
            ));
        }
        if !output.succeeded() {
            return Err(DeviceAdapterError::new(
                kind,
                format!(
                    "adb shell {} failed with exit {}: {}",
                    args.join(" "),
                    output
                        .exit_code
                        .map(|code| code.to_string())
                        .unwrap_or_else(|| "none".to_owned()),
                    first_line(&output.combined())
                ),
            ));
        }
        Ok(output)
    }

    /// Pulls `remote` from the device into a new evidence file.
    fn pull(
        &mut self,
        remote: &str,
        name: &str,
        extension: &str,
        kind: DeviceAdapterErrorKind,
    ) -> Result<(String, String, PathBuf), DeviceAdapterError> {
        let (id, relative, local) = self.next_evidence(name, extension);
        if let Some(parent) = local.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                DeviceAdapterError::new(
                    kind,
                    format!(
                        "cannot create the evidence directory {}: {error}",
                        parent.display()
                    ),
                )
            })?;
        }
        let local_text = local.to_string_lossy().into_owned();
        let request = self.device(&["pull", remote, local_text.as_str()]);
        let output = self.run(&request, kind)?;
        if !output.succeeded() {
            return Err(DeviceAdapterError::new(
                kind,
                format!("cannot pull {remote}: {}", first_line(&output.combined())),
            ));
        }
        Ok((id, relative, local))
    }

    fn capture_hierarchy_text(
        &mut self,
        kind: DeviceAdapterErrorKind,
    ) -> Result<(String, String, String), DeviceAdapterError> {
        let remote = "/sdcard/nirman-ui.xml";
        self.shell_ok(&["uiautomator", "dump", remote], kind)?;
        let (id, relative, local) = self.pull(remote, "ui-hierarchy", "xml", kind)?;
        let text = std::fs::read_to_string(&local).map_err(|error| {
            DeviceAdapterError::new(
                kind,
                format!("cannot read the hierarchy {}: {error}", local.display()),
            )
        })?;
        Ok((id, relative, text))
    }

    fn capture_screenshot_file(&mut self) -> Result<(String, String), DeviceAdapterError> {
        let remote = "/sdcard/nirman-screen.png";
        self.shell_ok(
            &["screencap", "-p", remote],
            DeviceAdapterErrorKind::Screenshot,
        )?;
        let (id, relative, _) = self.pull(
            remote,
            "screenshot",
            "png",
            DeviceAdapterErrorKind::Screenshot,
        )?;
        Ok((id, relative))
    }

    /// Applies the dialog rule to a captured surface.
    fn handle_surface(
        &mut self,
        surface: &ScreenSurface,
        handled: &mut Vec<SurfaceRecord>,
    ) -> Result<(), DeviceAdapterError> {
        let outcome = self.config.dialog_rules.decide(surface);
        match outcome {
            SurfaceOutcome::HygieneFailure { surface } => Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Interaction,
                format!("{surface} surface is a hygiene failure: the golden snapshot is invalid"),
            )),
            SurfaceOutcome::LauncherExit { .. } => {
                let target = self
                    .session
                    .as_ref()
                    .and_then(|session| session.launch_target.clone())
                    .ok_or_else(|| {
                        DeviceAdapterError::new(
                            DeviceAdapterErrorKind::Interaction,
                            "the application left the foreground and no launch target is remembered to relaunch it",
                        )
                    })?;
                self.shell_ok(
                    &[
                        "am",
                        "start",
                        "-W",
                        "-n",
                        &format!("{}/{}", target.0, target.1),
                    ],
                    DeviceAdapterErrorKind::Interaction,
                )?;
                handled.push(SurfaceRecord {
                    window_kind: surface.window_kind.as_str().to_owned(),
                    dialog_kind: String::new(),
                    handling: "RELAUNCH".to_owned(),
                    evidence_reference: String::new(),
                });
                Ok(())
            }
            SurfaceOutcome::Handled {
                rule,
                evidence_reference,
            } => {
                let mut evidence = evidence_reference.unwrap_or_default();
                match rule.handling {
                    DialogHandling::AnswerPerScenario => {
                        let permissions = surface.named_permissions();
                        if permissions.is_empty() {
                            return Err(DeviceAdapterError::new(
                                DeviceAdapterErrorKind::Interaction,
                                "a runtime-permission dialog named no android.permission.* token",
                            ));
                        }
                        let (verb, answer) = match self.config.permission_answer {
                            PermissionAnswer::Grant => ("grant", "GRANTED"),
                            PermissionAnswer::Deny => ("revoke", "DENIED"),
                            PermissionAnswer::Undeclared => {
                                return Err(DeviceAdapterError::new(
                                    DeviceAdapterErrorKind::Interaction,
                                    "the scenario declares no runtime-permission path, so the prompt cannot be answered",
                                ));
                            }
                        };
                        for permission in &permissions {
                            self.shell_ok(
                                &[verb, &self.config.package_id, permission],
                                DeviceAdapterErrorKind::Interaction,
                            )?;
                        }
                        evidence = format!("{answer}:{}", permissions.join(","));
                    }
                    DialogHandling::CaptureAndDismiss => {
                        let crash = self.collect_crash()?;
                        evidence = crash.crash_ref;
                        self.shell_ok(
                            &["input", "keyevent", "KEYCODE_BACK"],
                            DeviceAdapterErrorKind::Interaction,
                        )?;
                    }
                    DialogHandling::Dismiss | DialogHandling::Cancel => {
                        self.shell_ok(
                            &["input", "keyevent", "KEYCODE_BACK"],
                            DeviceAdapterErrorKind::Interaction,
                        )?;
                    }
                }
                handled.push(SurfaceRecord {
                    window_kind: surface.window_kind.as_str().to_owned(),
                    dialog_kind: rule.dialog_kind.as_str().to_owned(),
                    handling: rule.handling.as_str().to_owned(),
                    evidence_reference: evidence,
                });
                Ok(())
            }
        }
    }

    fn input_args(input: &InteractionInput) -> Result<Vec<String>, DeviceAdapterError> {
        let args: Vec<String> = match input {
            InteractionInput::Tap { x, y } => {
                vec![
                    "input".to_owned(),
                    "tap".to_owned(),
                    x.to_string(),
                    y.to_string(),
                ]
            }
            InteractionInput::LongPress { x, y, duration_ms } => vec![
                "input".to_owned(),
                "swipe".to_owned(),
                x.to_string(),
                y.to_string(),
                x.to_string(),
                y.to_string(),
                duration_ms.to_string(),
            ],
            InteractionInput::Swipe {
                from,
                to,
                duration_ms,
            } => vec![
                "input".to_owned(),
                "swipe".to_owned(),
                from.0.to_string(),
                from.1.to_string(),
                to.0.to_string(),
                to.1.to_string(),
                duration_ms.to_string(),
            ],
            InteractionInput::Scroll {
                x,
                y,
                direction,
                distance,
            } => {
                let distance = i64::from(*distance);
                let (dx, dy) = match direction.as_str() {
                    "up" => (0_i64, -distance),
                    "down" => (0, distance),
                    "left" => (-distance, 0),
                    "right" => (distance, 0),
                    other => {
                        return Err(DeviceAdapterError::new(
                            DeviceAdapterErrorKind::Interaction,
                            format!("scroll direction {other:?} is not up, down, left, or right"),
                        ));
                    }
                };
                let to_x = i64::from(*x) + dx;
                let to_y = i64::from(*y) + dy;
                if to_x < 0 || to_y < 0 {
                    return Err(DeviceAdapterError::new(
                        DeviceAdapterErrorKind::Interaction,
                        "the scroll would leave the device surface",
                    ));
                }
                vec![
                    "input".to_owned(),
                    "swipe".to_owned(),
                    x.to_string(),
                    y.to_string(),
                    to_x.to_string(),
                    to_y.to_string(),
                    "300".to_owned(),
                ]
            }
            InteractionInput::Text { text } => {
                if text.is_empty()
                    || text.contains('\n')
                    || text.contains('\r')
                    || text.contains('\0')
                {
                    return Err(DeviceAdapterError::new(
                        DeviceAdapterErrorKind::Interaction,
                        "text interactions carry one non-empty line with no control character",
                    ));
                }
                vec![
                    "input".to_owned(),
                    "text".to_owned(),
                    text.replace(' ', "%s"),
                ]
            }
            InteractionInput::Key { key } => {
                if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    return Err(DeviceAdapterError::new(
                        DeviceAdapterErrorKind::Interaction,
                        format!("{key:?} is not an Android key name"),
                    ));
                }
                vec!["input".to_owned(), "keyevent".to_owned(), key.clone()]
            }
            InteractionInput::Back => vec![
                "input".to_owned(),
                "keyevent".to_owned(),
                "KEYCODE_BACK".to_owned(),
            ],
            InteractionInput::Home => vec![
                "input".to_owned(),
                "keyevent".to_owned(),
                "KEYCODE_HOME".to_owned(),
            ],
        };
        Ok(args)
    }

    /// Sets the device clock to `epoch_millis`.
    fn write_device_clock(&self, epoch_millis: u64) -> Result<(), DeviceAdapterError> {
        let seconds = epoch_millis / 1000;
        let stamp = format!("@{seconds}");
        self.shell_ok(
            &["su", "0", "date", "-u", &stamp],
            DeviceAdapterErrorKind::Clock,
        )?;
        Ok(())
    }
}

/// The timeout error kind that pairs with `kind` in the schema.
const fn timeout_kind(kind: DeviceAdapterErrorKind) -> DeviceAdapterErrorKind {
    match kind {
        DeviceAdapterErrorKind::Boot => DeviceAdapterErrorKind::BootTimeout,
        DeviceAdapterErrorKind::Install => DeviceAdapterErrorKind::InstallTimeout,
        DeviceAdapterErrorKind::Launch => DeviceAdapterErrorKind::LaunchTimeout,
        DeviceAdapterErrorKind::Interaction => DeviceAdapterErrorKind::InteractionTimeout,
        other => other,
    }
}

fn first_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
        .to_owned()
}

/// Parses the `adb devices -l` output into emulator descriptors.
#[must_use]
pub fn parse_emulator_devices(listing: &str) -> Vec<DeviceDescriptor> {
    let mut devices: Vec<DeviceDescriptor> = Vec::new();
    for line in listing.lines().skip(1) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(serial) = parts.next() else {
            continue;
        };
        if !serial.starts_with("emulator-") {
            continue;
        }
        let mut descriptor = DeviceDescriptor {
            device_id: serial.to_owned(),
            kind: DeviceKind::Emulator,
            api_level: None,
            abi_family: None,
            form_factor: String::new(),
        };
        for part in parts {
            if let Some(form) = part.strip_prefix("device:") {
                descriptor.form_factor = form.to_owned();
            }
        }
        if devices
            .iter()
            .any(|existing| existing.device_id == descriptor.device_id)
        {
            continue;
        }
        devices.push(descriptor);
    }
    devices.sort_by(|left, right| left.device_id.cmp(&right.device_id));
    devices
}

/// Parses `dumpsys notification` for posted notifications.
#[must_use]
pub fn parse_notifications(dump: &str) -> Vec<NotificationEntry> {
    let mut entries: Vec<NotificationEntry> = Vec::new();
    for line in dump.lines() {
        if !line.contains("NotificationRecord(") {
            continue;
        }
        let package = line
            .split_whitespace()
            .find_map(|token| token.strip_prefix("pkg="))
            .unwrap_or("")
            .trim_end_matches(',')
            .to_owned();
        let notification_id = line
            .split_whitespace()
            .find_map(|token| token.strip_prefix("id="))
            .unwrap_or("")
            .trim_end_matches(',')
            .to_owned();
        let entry = NotificationEntry {
            package_id: package,
            notification_id,
        };
        if entry.package_id.is_empty() || entries.contains(&entry) {
            continue;
        }
        entries.push(entry);
    }
    entries
}

/// Parses the granted state of the package's permissions from its dump.
#[must_use]
pub fn parse_permissions(dump: &str) -> Vec<PermissionState> {
    let mut permissions: Vec<PermissionState> = Vec::new();
    for line in dump.lines() {
        let line = line.trim();
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        if !name.starts_with("android.permission.") {
            continue;
        }
        let Some(granted) = rest
            .split_whitespace()
            .find_map(|token| token.strip_prefix("granted="))
        else {
            continue;
        };
        let entry = PermissionState {
            permission: name.trim().to_owned(),
            granted: granted.trim_end_matches(',') == "true",
        };
        if !permissions
            .iter()
            .any(|existing| existing.permission == entry.permission)
        {
            permissions.push(entry);
        }
    }
    permissions
}

/// Parses the alarm tags an `dumpsys alarm` dump reports.
#[must_use]
pub fn parse_alarms(dump: &str) -> Vec<String> {
    let mut alarms: Vec<String> = Vec::new();
    for line in dump.lines() {
        if !line.contains("Alarm{") {
            continue;
        }
        let Some(start) = line.find("tag=") else {
            continue;
        };
        let tag: String = line[start + "tag=".len()..]
            .chars()
            .take_while(|character| {
                !character.is_whitespace() && *character != ',' && *character != '}'
            })
            .collect();
        if !tag.is_empty() && !alarms.contains(&tag) {
            alarms.push(tag);
        }
    }
    alarms
}

/// Parses the `am instrument` summary of one run.
///
/// # Errors
///
/// Returns the offending line when the runner reported neither `OK` nor a
/// `Tests run:` summary.
pub fn parse_instrumentation(output: &str) -> Result<(u32, u32, Vec<String>), String> {
    let mut tests_run = 0_u32;
    let mut tests_passed = 0_u32;
    let mut failures: Vec<String> = Vec::new();
    let mut summary = false;
    for line in output.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("OK (") {
            summary = true;
            let count: u32 = rest
                .split_whitespace()
                .next()
                .unwrap_or("0")
                .parse()
                .unwrap_or(0);
            tests_run = count;
            tests_passed = count;
        }
        if let Some(rest) = line.strip_prefix("Tests run:") {
            summary = true;
            let mut parts = rest.split(',');
            tests_run = parts
                .next()
                .map(str::trim)
                .and_then(|value| value.parse().ok())
                .unwrap_or(0);
            let mut failed = 0_u32;
            for part in parts {
                let part = part.trim();
                if let Some(value) = part.strip_prefix("Failures:") {
                    failed = value.trim().parse().unwrap_or(0);
                }
                if let Some(value) = part.strip_prefix("Errors:") {
                    failed += value.trim().parse().unwrap_or(0);
                }
            }
            tests_passed = tests_run.saturating_sub(failed);
        }
        if let Some(rest) = line.strip_prefix("INSTRUMENTATION_FAILED:") {
            summary = true;
            failures.push(rest.trim().to_owned());
        }
        if line.starts_with("junit.framework.AssertionFailedError")
            || line.starts_with("java.lang.AssertionError")
        {
            failures.push(line.to_owned());
        }
    }
    if !summary {
        return Err(first_line(output));
    }
    Ok((tests_run, tests_passed, failures))
}

/// Parses `YYYY-MM-DDTHH:MM:SSZ` into epoch milliseconds.
///
/// Scenario time is explicit input, never a wall-clock read (TA §73.12), so the
/// adapter accepts exactly one UTC form and refuses everything else rather than
/// guessing a local zone.
///
/// # Errors
///
/// Returns a message when the text is not a UTC instant in that form.
pub fn parse_utc_instant(text: &str) -> Result<u64, String> {
    let trimmed = text.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() != 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || bytes[19] != b'Z'
    {
        return Err(format!(
            "{trimmed:?} is not a UTC instant of the form YYYY-MM-DDTHH:MM:SSZ"
        ));
    }
    let number = |range: std::ops::Range<usize>| -> Result<u64, String> {
        trimmed
            .get(range)
            .filter(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()))
            .ok_or_else(|| format!("{trimmed:?} has a non-digit field"))?
            .parse::<u64>()
            .map_err(|error| error.to_string())
    };
    let year = number(0..4)?;
    let month = number(5..7)?;
    let day = number(8..10)?;
    let hour = number(11..13)?;
    let minute = number(14..16)?;
    let second = number(17..19)?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return Err(format!(
            "{trimmed:?} has an out-of-range date or time field"
        ));
    }
    let days = days_from_civil(year, month, day);
    let millis = days * 86_400_000 + hour * 3_600_000 + minute * 60_000 + second * 1_000;
    Ok(millis)
}

/// Days since 1970-01-01 for a proleptic Gregorian date.
fn days_from_civil(year: u64, month: u64, day: u64) -> u64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year / 400;
    let year_of_era = year - era * 400;
    let shifted_month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

impl<R: ProcessRunner> AndroidDeviceAdapter for EmulatorDeviceAdapter<R> {
    fn record(&self) -> &AndroidDeviceAdapterRecord {
        &self.config.record
    }

    fn observation(&self) -> &DeviceOperationObservation {
        &self.observation
    }

    fn enumerate(&mut self) -> Result<DeviceEnumerationResult, DeviceAdapterError> {
        let output = self.run(
            &self.adb(&["devices", "-l"]),
            DeviceAdapterErrorKind::Enumeration,
        )?;
        if !output.succeeded() {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Enumeration,
                format!(
                    "the device bridge could not list devices: {}",
                    first_line(&output.combined())
                ),
            ));
        }
        let devices = parse_emulator_devices(&output.stdout);
        Ok(DeviceEnumerationResult {
            devices,
            observation: self.envelope(Vec::new()),
        })
    }

    fn acquire(
        &mut self,
        descriptor: DeviceDescriptor,
    ) -> Result<DeviceAcquisitionResult, DeviceAdapterError> {
        if descriptor.kind != DeviceKind::Emulator {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Acquisition,
                "only a Nirman-managed local emulator can be acquired (BS §2, ADR-257)",
            ));
        }
        if descriptor.device_id.trim().is_empty() {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Acquisition,
                "the device descriptor carries no deviceId",
            ));
        }
        let listing = self.run(&self.adb(&["devices"]), DeviceAdapterErrorKind::Unavailable)?;
        let present = listing.stdout.lines().any(|line| {
            let mut parts = line.split_whitespace();
            parts.next() == Some(descriptor.device_id.as_str())
                && parts.next().is_some_and(|state| state == "device")
        });
        if !present {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Unavailable,
                format!(
                    "device {} is not present and ready in the device bridge",
                    descriptor.device_id
                ),
            ));
        }
        let serial = descriptor.device_id.clone();
        let api_level = self.query_u32(&serial, "ro.build.version.sdk")?;
        let abi_token = self.query_property(&serial, "ro.product.cpu.abi")?;
        let abi_family = AbiFamily::parse(&abi_token).ok_or_else(|| {
            DeviceAdapterError::new(
                DeviceAdapterErrorKind::Acquisition,
                format!("the device reports the unknown ABI {abi_token:?}"),
            )
        })?;
        if !self.config.record.supports_api_level(api_level) {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Acquisition,
                format!("Android API level {api_level} is outside the adapter's supported levels"),
            ));
        }
        if !self.config.record.supports_abi(abi_family) {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Acquisition,
                format!("ABI {abi_family} is outside the adapter's supported families"),
            ));
        }
        let device_session_id = session_id(
            "device-session",
            &[
                &self.config.record.adapter_id,
                &self.config.record.adapter_version,
                &serial,
                &self.config.environment_fingerprint,
            ],
        );
        let runtime_session_id = session_id(
            "runtime-session",
            &[
                &device_session_id,
                &self.config.package_id,
                &self.config.toolchain_lock_id,
            ],
        );
        let mut session = SessionState {
            descriptor: DeviceDescriptor {
                device_id: serial,
                kind: DeviceKind::Emulator,
                api_level: Some(api_level),
                abi_family: Some(abi_family),
                form_factor: descriptor.form_factor,
            },
            device_session_id: device_session_id.clone(),
            runtime_session_id: runtime_session_id.clone(),
            prepared: false,
            booted: false,
            launch_target: None,
            clock_basis_epoch_millis: None,
            clock_offset_ms: 0,
            state_fingerprint: String::new(),
        };
        session.state_fingerprint = fingerprint(&[
            &device_session_id,
            &api_level.to_string(),
            abi_family.as_str(),
            "ACQUIRED",
        ]);
        self.session = Some(session);
        self.refresh_identity();
        Ok(DeviceAcquisitionResult {
            device_session_id: device_session_id.clone(),
            runtime_session_id,
            environment_fingerprint: self.config.environment_fingerprint.clone(),
            device_id: self
                .session
                .as_ref()
                .map(|session| session.descriptor.device_id.clone())
                .unwrap_or_default(),
            api_level,
            abi_family,
            observation: self.envelope(Vec::new()),
        })
    }

    fn prepare(&mut self) -> Result<DevicePreparationResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Preparation)?;
        let commands: Vec<&[&str]> = vec![
            &["settings", "put", "global", "window_animation_scale", "0"],
            &[
                "settings",
                "put",
                "global",
                "transition_animation_scale",
                "0",
            ],
            &["settings", "put", "global", "animator_duration_scale", "0"],
            &["settings", "put", "system", "accelerometer_rotation", "0"],
            &["svc", "power", "stayon", "true"],
            &["input", "keyevent", "KEYCODE_WAKEUP"],
        ];
        for command in commands {
            self.shell_ok(command, DeviceAdapterErrorKind::Preparation)?;
        }
        if let Some(session) = &mut self.session {
            session.prepared = true;
        }
        let toolchain_lock_id = self.config.toolchain_lock_id.clone();
        self.update_state_fingerprint(&[
            "PREPARED",
            &toolchain_lock_id,
            "animationScale=0",
            "stayAwake=true",
        ]);
        let device_state_fingerprint = self
            .session
            .as_ref()
            .map(|session| session.state_fingerprint.clone())
            .unwrap_or_default();
        Ok(DevicePreparationResult {
            prepared: true,
            device_state_fingerprint,
            toolchain_lock_id: self.config.toolchain_lock_id.clone(),
            observation: self.envelope(Vec::new()),
        })
    }

    fn boot(&mut self) -> Result<DeviceBootResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Boot)?;
        let wait = self.run(
            &self.device(&["wait-for-device"]),
            DeviceAdapterErrorKind::Boot,
        )?;
        if wait.timed_out {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::BootTimeout,
                "the device did not become available inside the boot timeout",
            ));
        }
        let completed = self.shell_ok(
            &["getprop", "sys.boot_completed"],
            DeviceAdapterErrorKind::Boot,
        )?;
        if completed.stdout.trim() != "1" {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Boot,
                format!(
                    "the device reports sys.boot_completed={:?}",
                    completed.stdout.trim()
                ),
            ));
        }
        let (api_level, abi_family) = self
            .session
            .as_ref()
            .and_then(|session| {
                session
                    .descriptor
                    .api_level
                    .zip(session.descriptor.abi_family)
            })
            .ok_or_else(|| {
                DeviceAdapterError::new(
                    DeviceAdapterErrorKind::Boot,
                    "the session carries no observed API level and ABI",
                )
            })?;
        if let Some(session) = &mut self.session {
            session.booted = true;
        }
        self.update_state_fingerprint(&["BOOTED", &api_level.to_string(), abi_family.as_str()]);
        Ok(DeviceBootResult {
            booted: true,
            boot_timestamp: self.now(),
            api_level,
            abi_family,
            observation: self.envelope(Vec::new()),
        })
    }

    fn wait_ready(&mut self, timeout_ms: u64) -> Result<DeviceReadyResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Boot)?;
        let timeout = Duration::from_millis(timeout_ms.max(1));
        let request = self
            .shell(&["getprop", "sys.boot_completed"])
            .with_timeout(timeout);
        let output = self.run(&request, DeviceAdapterErrorKind::Boot)?;
        if output.timed_out {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::BootTimeout,
                format!("readiness was not observed inside {timeout_ms} ms"),
            ));
        }
        let observed = output.stdout.trim().to_owned();
        let ready = observed == "1";
        Ok(DeviceReadyResult {
            ready,
            ready_timestamp: self.now(),
            health_observation: if ready {
                "sys.boot_completed=1".to_owned()
            } else {
                format!("sys.boot_completed={observed:?}")
            },
            observation: self.envelope(Vec::new()),
        })
    }

    fn install(&mut self, apk_path: &str) -> Result<DeviceInstallResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Install)?;
        let path = PathBuf::from(apk_path);
        if !path.is_absolute() || !path.is_file() {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Install,
                format!("{apk_path:?} is not an absolute path to an existing APK"),
            ));
        }
        let path_text = path.to_string_lossy().into_owned();
        let request = self.device(&["install", "-r", "-t", path_text.as_str()]);
        let output = self.run(&request, DeviceAdapterErrorKind::Install)?;
        if output.timed_out {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::InstallTimeout,
                "the install did not finish inside the command timeout",
            ));
        }
        let combined = output.combined();
        let installed = output.succeeded() && combined.contains("Success");
        if !installed {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Install,
                format!("the install failed: {}", first_line(&combined)),
            ));
        }
        let package_id = self.config.package_id.clone();
        self.update_state_fingerprint(&["INSTALLED", &package_id]);
        Ok(DeviceInstallResult {
            installed,
            install_timestamp: self.now(),
            package_id: self.config.package_id.clone(),
            observation: self.envelope(Vec::new()),
        })
    }

    fn uninstall(&mut self, package_id: &str) -> Result<DeviceUninstallResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Uninstall)?;
        require_package(package_id, DeviceAdapterErrorKind::Uninstall)?;
        let output = self.run(
            &self.device(&["uninstall", package_id]),
            DeviceAdapterErrorKind::Uninstall,
        )?;
        let combined = output.combined();
        let uninstalled = output.succeeded() && combined.contains("Success");
        if !uninstalled {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Uninstall,
                format!("the uninstall failed: {}", first_line(&combined)),
            ));
        }
        Ok(DeviceUninstallResult {
            uninstalled,
            uninstall_timestamp: self.now(),
            observation: self.envelope(Vec::new()),
        })
    }

    fn launch(
        &mut self,
        package_id: &str,
        activity: &str,
    ) -> Result<DeviceLaunchResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Launch)?;
        require_package(package_id, DeviceAdapterErrorKind::Launch)?;
        let component = launch_component(package_id, activity)?;
        let request = self.shell(&["am", "start", "-W", "-n", &component]);
        let output = self.run(&request, DeviceAdapterErrorKind::Launch)?;
        if output.timed_out {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::LaunchTimeout,
                format!("launching {component} did not report status inside the timeout"),
            ));
        }
        let combined = output.combined();
        if !output.succeeded() || combined.contains("Error:") {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Launch,
                format!("launching {component} failed: {}", first_line(&combined)),
            ));
        }
        let process_id = self
            .shell_ok(&["pidof", package_id], DeviceAdapterErrorKind::Launch)?
            .stdout
            .split_whitespace()
            .next()
            .and_then(|pid| pid.parse::<u32>().ok())
            .unwrap_or(0);
        if let Some(session) = &mut self.session {
            session.launch_target = Some((package_id.to_owned(), activity.to_owned()));
        }
        self.update_state_fingerprint(&["LAUNCHED", package_id, activity]);
        Ok(DeviceLaunchResult {
            launched: true,
            launch_timestamp: self.now(),
            process_id,
            observation: self.envelope(Vec::new()),
        })
    }

    fn force_stop(
        &mut self,
        package_id: &str,
    ) -> Result<DeviceForceStopResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::ForceStop)?;
        require_package(package_id, DeviceAdapterErrorKind::ForceStop)?;
        self.shell_ok(
            &["am", "force-stop", package_id],
            DeviceAdapterErrorKind::ForceStop,
        )?;
        Ok(DeviceForceStopResult {
            stopped: true,
            stop_timestamp: self.now(),
            observation: self.envelope(Vec::new()),
        })
    }

    fn reload(&mut self) -> Result<DeviceReloadResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Reload)?;
        let target = self
            .session
            .as_ref()
            .and_then(|session| session.launch_target.clone())
            .ok_or_else(|| {
                DeviceAdapterError::new(
                    DeviceAdapterErrorKind::Reload,
                    "no launch target is remembered; launch() must run first",
                )
            })?;
        let component = launch_component(&target.0, &target.1).map_err(|error| {
            DeviceAdapterError::new(DeviceAdapterErrorKind::Reload, error.message)
        })?;
        self.shell_ok(
            &["am", "force-stop", &target.0],
            DeviceAdapterErrorKind::Reload,
        )?;
        self.shell_ok(
            &["am", "start", "-W", "-n", &component],
            DeviceAdapterErrorKind::Reload,
        )?;
        Ok(DeviceReloadResult {
            reloaded: true,
            reload_timestamp: self.now(),
            observation: self.envelope(Vec::new()),
        })
    }

    fn interact(
        &mut self,
        input: InteractionInput,
    ) -> Result<DeviceInteractionResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Interaction)?;
        let args = Self::input_args(&input)?;
        let borrowed: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = self.run(&self.shell(&borrowed), DeviceAdapterErrorKind::Interaction)?;
        if output.timed_out {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::InteractionTimeout,
                "the interaction command did not finish inside the timeout",
            ));
        }
        if !output.succeeded() {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Interaction,
                format!(
                    "the interaction command failed: {}",
                    first_line(&output.combined())
                ),
            ));
        }
        self.interaction_sequence += 1;
        let interaction_id = format!("interaction-{:04}", self.interaction_sequence);
        let mut handled: Vec<SurfaceRecord> = Vec::new();
        for _ in 0..3 {
            let (_, _, text) = self.capture_hierarchy_text(DeviceAdapterErrorKind::Interaction)?;
            let surface = classify_surface(&text);
            if surface.window_kind == ScreenWindowKind::App && surface.dialog_kind.is_none() {
                break;
            }
            self.handle_surface(&surface, &mut handled)?;
        }
        let (_, screenshot_ref) = self.capture_screenshot_file()?;
        let (_, ui_hierarchy_ref, text) =
            self.capture_hierarchy_text(DeviceAdapterErrorKind::Interaction)?;
        let surface = classify_surface(&text);
        if surface.window_kind == ScreenWindowKind::Keyguard
            || surface.dialog_kind == Some(DialogKind::Keyguard)
        {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Interaction,
                "a keyguard surface is a hygiene failure: the golden snapshot is invalid",
            ));
        }
        self.update_state_fingerprint(&[
            &interaction_id,
            surface.window_kind.as_str(),
            surface.dialog_kind.map_or("", DialogKind::as_str),
        ]);
        let evidence = vec![screenshot_ref.clone(), ui_hierarchy_ref.clone()];
        Ok(DeviceInteractionResult {
            interaction_id,
            result: true,
            screenshot_ref,
            ui_hierarchy_ref,
            surfaces: handled,
            observation: self.envelope(evidence),
        })
    }

    fn set_orientation(
        &mut self,
        orientation: ScreenOrientation,
    ) -> Result<DeviceOrientationResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Orientation)?;
        let rotation = orientation.user_rotation().to_string();
        self.shell_ok(
            &["settings", "put", "system", "accelerometer_rotation", "0"],
            DeviceAdapterErrorKind::Orientation,
        )?;
        self.shell_ok(
            &["settings", "put", "system", "user_rotation", &rotation],
            DeviceAdapterErrorKind::Orientation,
        )?;
        let dump = self.shell_ok(&["dumpsys", "input"], DeviceAdapterErrorKind::Orientation)?;
        let observed = dump
            .stdout
            .lines()
            .find_map(|line| line.trim().strip_prefix("SurfaceOrientation:"))
            .map(str::trim)
            .and_then(|value| value.parse::<u8>().ok())
            .ok_or_else(|| {
                DeviceAdapterError::new(
                    DeviceAdapterErrorKind::Orientation,
                    "the device dump reports no SurfaceOrientation",
                )
            })?;
        let configuration_change_observed = observed % 2 == rotation.parse::<u8>().unwrap_or(0);
        let (_, screenshot_ref) = self.capture_screenshot_file()?;
        let (_, ui_hierarchy_ref, _) =
            self.capture_hierarchy_text(DeviceAdapterErrorKind::Orientation)?;
        self.update_state_fingerprint(&["ORIENTATION", orientation.as_str()]);
        Ok(DeviceOrientationResult {
            orientation,
            configuration_change_observed,
            screenshot_ref: screenshot_ref.clone(),
            ui_hierarchy_ref: ui_hierarchy_ref.clone(),
            observation: self.envelope(vec![screenshot_ref, ui_hierarchy_ref]),
        })
    }

    fn set_network_state(
        &mut self,
        state: NetworkState,
    ) -> Result<DeviceNetworkStateResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::NetworkState)?;
        let commands: Vec<&[&str]> = match state {
            NetworkState::Online => vec![
                &["svc", "wifi", "enable"],
                &["svc", "data", "enable"],
                &["cmd", "connectivity", "airplane-mode", "disable"],
            ],
            NetworkState::Offline => vec![&["svc", "wifi", "disable"], &["svc", "data", "disable"]],
            NetworkState::Airplane => {
                vec![&["cmd", "connectivity", "airplane-mode", "enable"]]
            }
            NetworkState::Throttled => vec![&["svc", "wifi", "enable"], &["svc", "data", "enable"]],
        };
        for command in commands {
            self.shell_ok(command, DeviceAdapterErrorKind::NetworkState)?;
        }
        if state == NetworkState::Throttled {
            let speed = self.run(
                &self.device(&["emu", "network", "delay", "gprs"]),
                DeviceAdapterErrorKind::NetworkState,
            )?;
            if !speed.succeeded() {
                return Err(DeviceAdapterError::new(
                    DeviceAdapterErrorKind::NetworkState,
                    format!(
                        "the emulator console refused the delay: {}",
                        first_line(&speed.combined())
                    ),
                ));
            }
        }
        self.update_state_fingerprint(&["NETWORK", state.as_str()]);
        Ok(DeviceNetworkStateResult {
            state,
            applied_at: self.now(),
            observation: self.envelope(Vec::new()),
        })
    }

    fn send_to_background(
        &mut self,
        package_id: &str,
        duration_ms: u64,
    ) -> Result<DeviceBackgroundResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Background)?;
        require_package(package_id, DeviceAdapterErrorKind::Background)?;
        self.shell_ok(
            &["input", "keyevent", "KEYCODE_HOME"],
            DeviceAdapterErrorKind::Background,
        )?;
        std::thread::sleep(Duration::from_millis(duration_ms.min(600_000)));
        let survived = !self
            .shell_ok(&["pidof", package_id], DeviceAdapterErrorKind::Background)?
            .stdout
            .trim()
            .is_empty();
        let activity_dump = self.shell_ok(
            &["dumpsys", "activity", "activities"],
            DeviceAdapterErrorKind::Background,
        )?;
        let resumed_activity = activity_dump
            .stdout
            .lines()
            .find_map(|line| line.trim().strip_prefix("mResumedActivity:"))
            .map(str::trim)
            .unwrap_or("")
            .to_owned();
        let (_, screenshot_ref) = self.capture_screenshot_file()?;
        if let Some(target) = self
            .session
            .as_ref()
            .and_then(|session| session.launch_target.clone())
            && let Ok(component) = launch_component(&target.0, &target.1)
        {
            self.shell_ok(
                &["am", "start", "-W", "-n", &component],
                DeviceAdapterErrorKind::Background,
            )?;
        }
        Ok(DeviceBackgroundResult {
            process_survived: survived,
            resumed_activity,
            screenshot_ref: screenshot_ref.clone(),
            observation: self.envelope(vec![screenshot_ref]),
        })
    }

    fn seed_clock(&mut self, iso_time: &str) -> Result<DeviceClockSeedResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Clock)?;
        let epoch = parse_utc_instant(iso_time)
            .map_err(|message| DeviceAdapterError::new(DeviceAdapterErrorKind::Clock, message))?;
        self.write_device_clock(epoch)?;
        if let Some(session) = &mut self.session {
            session.clock_basis_epoch_millis = Some(epoch);
            session.clock_offset_ms = 0;
        }
        self.update_state_fingerprint(&["CLOCK_SEEDED", iso_time]);
        let device_state_fingerprint = self
            .session
            .as_ref()
            .map(|session| session.state_fingerprint.clone())
            .unwrap_or_default();
        Ok(DeviceClockSeedResult {
            clock_basis: iso_time.trim().to_owned(),
            applied_at: self.now(),
            device_state_fingerprint,
            observation: self.envelope(Vec::new()),
        })
    }

    fn advance_clock(
        &mut self,
        duration_ms: u64,
    ) -> Result<DeviceClockAdvanceResult, DeviceAdapterError> {
        let session = self.require_session(DeviceAdapterErrorKind::Clock)?;
        let basis = session.clock_basis_epoch_millis.ok_or_else(|| {
            DeviceAdapterError::new(
                DeviceAdapterErrorKind::Clock,
                "no clock is seeded: virtual time advances only from a seeded basis",
            )
        })?;
        let offset = session.clock_offset_ms;
        if duration_ms == 0 {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Clock,
                "an advance of zero milliseconds is not an advance",
            ));
        }
        let advanced = basis.saturating_add(offset).saturating_add(duration_ms);
        self.write_device_clock(advanced)?;
        if let Some(session) = &mut self.session {
            session.clock_offset_ms = offset.saturating_add(duration_ms);
        }
        let alarms = self.shell_ok(&["dumpsys", "alarm"], DeviceAdapterErrorKind::Clock)?;
        let notifications =
            self.shell_ok(&["dumpsys", "notification"], DeviceAdapterErrorKind::Clock)?;
        self.update_state_fingerprint(&["CLOCK_ADVANCED", &advanced.to_string()]);
        let device_state_fingerprint = self
            .session
            .as_ref()
            .map(|session| session.state_fingerprint.clone())
            .unwrap_or_default();
        Ok(DeviceClockAdvanceResult {
            advanced_ms: duration_ms,
            alarms_fired: parse_alarms(&alarms.stdout),
            notifications_posted: parse_notifications(&notifications.stdout)
                .into_iter()
                .map(|entry| format!("{}#{}", entry.package_id, entry.notification_id))
                .collect(),
            device_state_fingerprint,
            observation: self.envelope(Vec::new()),
        })
    }

    fn wait_for(
        &mut self,
        condition: WaitCondition,
        timeout_ms: u64,
    ) -> Result<DeviceWaitResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::WaitTimeout)?;
        let started = std::time::Instant::now();
        let timeout = Duration::from_millis(timeout_ms.max(1));
        let mut screen_model_id = String::new();
        let mut previous_fingerprint: Option<String> = None;
        loop {
            let (satisfied, captured_id) = match &condition {
                WaitCondition::ElementPresent { resource_id } => {
                    let (id, _, text) =
                        self.capture_hierarchy_text(DeviceAdapterErrorKind::WaitTimeout)?;
                    (text.contains(resource_id.as_str()), Some(id))
                }
                WaitCondition::ElementAbsent { resource_id } => {
                    let (id, _, text) =
                        self.capture_hierarchy_text(DeviceAdapterErrorKind::WaitTimeout)?;
                    (!text.contains(resource_id.as_str()), Some(id))
                }
                WaitCondition::TextPresent { text: expected } => {
                    let (id, _, text) =
                        self.capture_hierarchy_text(DeviceAdapterErrorKind::WaitTimeout)?;
                    (text.contains(expected.as_str()), Some(id))
                }
                WaitCondition::ActivityResumed { activity } => {
                    let dump = self.shell_ok(
                        &["dumpsys", "activity", "activities"],
                        DeviceAdapterErrorKind::WaitTimeout,
                    )?;
                    (dump.stdout.contains(activity.as_str()), None)
                }
                WaitCondition::Idle => {
                    let (id, _, text) =
                        self.capture_hierarchy_text(DeviceAdapterErrorKind::WaitTimeout)?;
                    let fingerprint = fingerprint(&[&text]);
                    let settled = previous_fingerprint.as_deref() == Some(fingerprint.as_str())
                        && self.device_animations_disabled()?;
                    previous_fingerprint = Some(fingerprint);
                    (settled, Some(id))
                }
                WaitCondition::NotificationPresent { package_id } => {
                    let dump = self.shell_ok(
                        &["dumpsys", "notification"],
                        DeviceAdapterErrorKind::WaitTimeout,
                    )?;
                    (
                        parse_notifications(&dump.stdout)
                            .iter()
                            .any(|entry| entry.package_id == *package_id),
                        None,
                    )
                }
            };
            if let Some(id) = captured_id {
                screen_model_id = id;
            }
            if satisfied {
                return Ok(DeviceWaitResult {
                    satisfied: true,
                    elapsed_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                    screen_model_id,
                    observation: self.envelope(Vec::new()),
                });
            }
            if started.elapsed() >= timeout {
                return Err(DeviceAdapterError::new(
                    DeviceAdapterErrorKind::WaitTimeout,
                    format!("the condition was not satisfied inside {timeout_ms} ms"),
                ));
            }
            std::thread::sleep(WAIT_FOR_POLL_INTERVAL);
        }
    }

    fn run_instrumentation(
        &mut self,
        package_id: &str,
        test_package_id: &str,
    ) -> Result<InstrumentationResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Instrumentation)?;
        require_package(package_id, DeviceAdapterErrorKind::Instrumentation)?;
        if !test_package_id.contains('/') {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Instrumentation,
                format!("{test_package_id:?} is not an instrumentation component (package/runner)"),
            ));
        }
        let output = self.shell_ok(
            &[
                "am",
                "instrument",
                "-w",
                "-r",
                "-e",
                "package",
                package_id,
                test_package_id,
            ],
            DeviceAdapterErrorKind::Instrumentation,
        )?;
        let (tests_run, tests_passed, test_failures) = parse_instrumentation(&output.combined())
            .map_err(|line| {
                DeviceAdapterError::new(
                    DeviceAdapterErrorKind::Instrumentation,
                    format!("the instrumentation runner reported no summary: {line}"),
                )
            })?;
        let logcat = self.collect_logcat("", "")?;
        Ok(InstrumentationResult {
            tests_run,
            tests_passed,
            test_failures,
            logcat_ref: logcat.logcat_ref.clone(),
            observation: self.envelope(vec![logcat.logcat_ref]),
        })
    }

    fn capture_screenshot(&mut self) -> Result<ScreenshotResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Screenshot)?;
        let (screenshot_id, screenshot_ref) = self.capture_screenshot_file()?;
        let device_state_fingerprint = self
            .session
            .as_ref()
            .map(|session| session.state_fingerprint.clone())
            .unwrap_or_default();
        Ok(ScreenshotResult {
            screenshot_id,
            screenshot_ref: screenshot_ref.clone(),
            captured_at: self.now(),
            device_state_fingerprint,
            observation: self.envelope(vec![screenshot_ref]),
        })
    }

    fn capture_ui_hierarchy(&mut self) -> Result<UiHierarchyResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::UiHierarchy)?;
        let (ui_hierarchy_id, ui_hierarchy_ref, text) =
            self.capture_hierarchy_text(DeviceAdapterErrorKind::UiHierarchy)?;
        let surface = classify_surface(&text);
        Ok(UiHierarchyResult {
            ui_hierarchy_id,
            ui_hierarchy_ref: ui_hierarchy_ref.clone(),
            captured_at: self.now(),
            window_kind: surface.window_kind.as_str().to_owned(),
            observation: self.envelope(vec![ui_hierarchy_ref]),
        })
    }

    fn collect_logcat(
        &mut self,
        filter: &str,
        since: &str,
    ) -> Result<LogcatResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Logcat)?;
        let mut args: Vec<&str> = vec!["logcat", "-d"];
        if !since.trim().is_empty() {
            args.push("-T");
            args.push(since.trim());
        }
        if !filter.trim().is_empty() {
            args.push("-s");
            args.push(filter.trim());
        }
        let output = self.shell_ok(&args, DeviceAdapterErrorKind::Logcat)?;
        let line_count = output.stdout.lines().count();
        let (logcat_id, logcat_ref) = self.write_evidence(
            "logcat",
            "log",
            output.stdout.as_bytes(),
            DeviceAdapterErrorKind::Logcat,
        )?;
        Ok(LogcatResult {
            logcat_id,
            logcat_ref: logcat_ref.clone(),
            line_count: u64::try_from(line_count).unwrap_or(u64::MAX),
            captured_at: self.now(),
            observation: self.envelope(vec![logcat_ref]),
        })
    }

    fn collect_crash(&mut self) -> Result<CrashResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Crash)?;
        let output = self.shell_ok(
            &["logcat", "-d", "-b", "crash"],
            DeviceAdapterErrorKind::Crash,
        )?;
        let mut crash_type = String::new();
        let mut stack: Vec<&str> = Vec::new();
        for line in output.stdout.lines() {
            if let Some(rest) = line.split("FATAL EXCEPTION:").nth(1) {
                crash_type = rest.trim().to_owned();
                stack.clear();
                stack.push(line);
                continue;
            }
            if !stack.is_empty() {
                stack.push(line);
            }
        }
        let stack_trace = stack.join("\n");
        let crash_observed = !crash_type.is_empty();
        let body = if crash_observed {
            stack_trace.clone()
        } else {
            String::new()
        };
        let (crash_id, crash_ref) = self.write_evidence(
            "crash",
            "txt",
            body.as_bytes(),
            DeviceAdapterErrorKind::Crash,
        )?;
        Ok(CrashResult {
            crash_id,
            crash_ref: crash_ref.clone(),
            crash_type,
            stack_trace,
            captured_at: self.now(),
            crash_observed,
            observation: self.envelope(vec![crash_ref]),
        })
    }

    fn collect_permission_state(&mut self) -> Result<PermissionStateResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::PermissionState)?;
        let dump = self.shell_ok(
            &["dumpsys", "package", &self.config.package_id],
            DeviceAdapterErrorKind::PermissionState,
        )?;
        self.observation_sequence += 1;
        Ok(PermissionStateResult {
            permission_state_id: format!("permission-state-{:04}", self.observation_sequence),
            permissions: parse_permissions(&dump.stdout),
            captured_at: self.now(),
            observation: self.envelope(Vec::new()),
        })
    }

    fn collect_notifications(
        &mut self,
        package_id: &str,
    ) -> Result<NotificationCollectionResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Notification)?;
        let dump = self.shell_ok(
            &["dumpsys", "notification"],
            DeviceAdapterErrorKind::Notification,
        )?;
        let filter = package_id.trim();
        let notifications: Vec<NotificationEntry> = parse_notifications(&dump.stdout)
            .into_iter()
            .filter(|entry| filter.is_empty() || entry.package_id == filter)
            .collect();
        self.observation_sequence += 1;
        Ok(NotificationCollectionResult {
            notification_id: format!("notification-{:04}", self.observation_sequence),
            notifications,
            captured_at: self.now(),
            observation: self.envelope(Vec::new()),
        })
    }

    fn reset(&mut self) -> Result<DeviceResetResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Reset)?;
        self.shell_ok(
            &["pm", "clear", &self.config.package_id],
            DeviceAdapterErrorKind::Reset,
        )?;
        let package_id = self.config.package_id.clone();
        self.update_state_fingerprint(&["RESET", &package_id]);
        Ok(DeviceResetResult {
            reset: true,
            reset_timestamp: self.now(),
            observation: self.envelope(Vec::new()),
        })
    }

    fn snapshot(&mut self) -> Result<DeviceSnapshotResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Snapshot)?;
        self.evidence_sequence += 1;
        let snapshot_id = format!("nirman-snapshot-{:04}", self.evidence_sequence);
        let output = self.run(
            &self.device(&["emu", "avd", "snapshot", "save", &snapshot_id]),
            DeviceAdapterErrorKind::Snapshot,
        )?;
        if !output.succeeded() || output.combined().contains("KO") {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Snapshot,
                format!(
                    "the emulator console refused the snapshot: {}",
                    first_line(&output.combined())
                ),
            ));
        }
        let device_state_fingerprint = self
            .session
            .as_ref()
            .map(|session| session.state_fingerprint.clone())
            .unwrap_or_default();
        Ok(DeviceSnapshotResult {
            snapshot_ref: snapshot_id.clone(),
            snapshot_id,
            device_state_fingerprint,
            observation: self.envelope(Vec::new()),
        })
    }

    fn restore(&mut self, snapshot_id: &str) -> Result<DeviceRestoreResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Restore)?;
        if snapshot_id.trim().is_empty()
            || !snapshot_id.chars().all(|character| {
                character.is_ascii_alphanumeric() || character == '-' || character == '_'
            })
        {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Restore,
                format!("{snapshot_id:?} is not an emulator snapshot name"),
            ));
        }
        let output = self.run(
            &self.device(&["emu", "avd", "snapshot", "load", snapshot_id]),
            DeviceAdapterErrorKind::Restore,
        )?;
        if !output.succeeded() || output.combined().contains("KO") {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Restore,
                format!(
                    "the emulator console refused the restore: {}",
                    first_line(&output.combined())
                ),
            ));
        }
        self.update_state_fingerprint(&["RESTORED", snapshot_id]);
        Ok(DeviceRestoreResult {
            restored: true,
            restore_timestamp: self.now(),
            observation: self.envelope(Vec::new()),
        })
    }

    fn release(&mut self) -> Result<DeviceReleaseResult, DeviceAdapterError> {
        self.require_session(DeviceAdapterErrorKind::Release)?;
        self.session = None;
        self.observation.device_session_id.clear();
        self.observation.runtime_session_id.clear();
        self.observation.application_state_fingerprint.clear();
        Ok(DeviceReleaseResult {
            released: true,
            release_timestamp: self.now(),
            observation: self.envelope(Vec::new()),
        })
    }
}

impl<R: ProcessRunner> EmulatorDeviceAdapter<R> {
    /// Queries one integer system property of `serial`.
    fn query_u32(&self, serial: &str, property: &str) -> Result<u32, DeviceAdapterError> {
        let text = self.query_property(serial, property)?;
        text.trim().parse::<u32>().map_err(|_| {
            DeviceAdapterError::new(
                DeviceAdapterErrorKind::Acquisition,
                format!("the device reports {property}={text:?}, which is not an integer"),
            )
        })
    }

    /// Queries one string system property of `serial`.
    fn query_property(&self, serial: &str, property: &str) -> Result<String, DeviceAdapterError> {
        let request = self.adb(&["-s", serial, "shell", "getprop", property]);
        let output = self.run(&request, DeviceAdapterErrorKind::Acquisition)?;
        if !output.succeeded() {
            return Err(DeviceAdapterError::new(
                DeviceAdapterErrorKind::Unavailable,
                format!(
                    "the device does not answer getprop {property}: {}",
                    first_line(&output.combined())
                ),
            ));
        }
        Ok(output.stdout.trim().to_owned())
    }

    /// Whether the host sees all three animation scales at zero.
    fn device_animations_disabled(&self) -> Result<bool, DeviceAdapterError> {
        for scale in [
            "window_animation_scale",
            "transition_animation_scale",
            "animator_duration_scale",
        ] {
            let value = self.shell_ok(
                &["settings", "get", "global", scale],
                DeviceAdapterErrorKind::WaitTimeout,
            )?;
            if value.stdout.trim() != "0" {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// A deterministic session-identity hash over the facts that define it.
fn session_id(prefix: &str, facts: &[&str]) -> String {
    format!("{prefix}-{}", &fingerprint(facts)[..16])
}

/// The SHA-256 of `facts` as lowercase hex.
fn fingerprint(facts: &[&str]) -> String {
    crate::roots::hex(&Sha256::digest(facts.join("\u{1f}").as_bytes()))
}

/// Validates a package id used as an `adb` argument.
fn require_package(
    package_id: &str,
    kind: DeviceAdapterErrorKind,
) -> Result<(), DeviceAdapterError> {
    let valid = !package_id.trim().is_empty()
        && package_id.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '.' || character == '_'
        });
    if valid {
        Ok(())
    } else {
        Err(DeviceAdapterError::new(
            kind,
            format!("{package_id:?} is not an Android package id"),
        ))
    }
}

/// Validates and composes a `package/activity` launch component.
fn launch_component(package_id: &str, activity: &str) -> Result<String, DeviceAdapterError> {
    require_package(package_id, DeviceAdapterErrorKind::Launch)?;
    let activity = activity.trim();
    let valid = !activity.is_empty()
        && activity.chars().all(|character| {
            character.is_ascii_alphanumeric()
                || character == '.'
                || character == '_'
                || character == '$'
        });
    if !valid {
        return Err(DeviceAdapterError::new(
            DeviceAdapterErrorKind::Launch,
            format!("{activity:?} is not an Android activity name"),
        ));
    }
    if activity.contains('.') {
        Ok(format!("{package_id}/{activity}"))
    } else {
        Ok(format!("{package_id}/.{activity}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_operation_registry_reproduces_schema_2_68() {
        let names: Vec<&str> = DEVICE_OPERATIONS.iter().map(|spec| spec.name).collect();
        assert_eq!(
            names,
            vec![
                "enumerate",
                "acquire",
                "prepare",
                "boot",
                "waitReady",
                "install",
                "uninstall",
                "launch",
                "forceStop",
                "reload",
                "interact",
                "setOrientation",
                "setNetworkState",
                "sendToBackground",
                "seedClock",
                "advanceClock",
                "waitFor",
                "runInstrumentation",
                "captureScreenshot",
                "captureUiHierarchy",
                "collectLogcat",
                "collectCrash",
                "collectPermissionState",
                "collectNotifications",
                "reset",
                "snapshot",
                "restore",
                "release",
            ]
        );
        assert_eq!(DEVICE_OPERATIONS.len(), 28);
    }

    #[test]
    fn a_physical_device_kind_is_refused_by_the_schema_block() {
        let record = AndroidDeviceAdapterRecord {
            adapter_id: "nirman.adapter.device".to_owned(),
            adapter_version: "1".to_owned(),
            supported_abi_families: vec![AbiFamily::X86_64],
            supported_android_api_levels: vec![35],
            supported_device_kinds: Vec::new(),
        };
        assert_eq!(
            record.normalized(),
            Err(DeviceAdapterDefect::UnsupportedDeviceKind)
        );
    }

    #[test]
    fn a_canonical_dialog_table_refuses_a_non_canonical_handling() {
        let contradictory = SystemDialogRuleTable::from_rules(vec![SystemDialogRule {
            dialog_kind: DialogKind::AppCrash,
            handling: DialogHandling::Dismiss,
            evidence_required: false,
        }]);
        assert_eq!(contradictory, Err(DialogKind::AppCrash));
        assert_eq!(
            SystemDialogRuleTable::from_rules(SystemDialogRuleTable::canonical().rules().to_vec()),
            Ok(SystemDialogRuleTable::canonical())
        );
    }

    #[test]
    fn a_permission_dialog_is_classified_and_its_permissions_extracted() {
        let dump = r#"<?xml version='1.0'?><hierarchy><node text="Allow Camera to access photos?" resource-id="" package="com.android.permissioncontroller"/><node text="android.permission.READ_MEDIA_IMAGES" package="com.android.permissioncontroller"/><node text="While using the app" package="com.android.permissioncontroller"/><node text="Don't allow" package="com.android.permissioncontroller"/></hierarchy>"#;
        let surface = classify_surface(dump);
        assert_eq!(surface.window_kind, ScreenWindowKind::SystemDialog);
        assert_eq!(surface.dialog_kind, Some(DialogKind::RuntimePermission));
        assert_eq!(
            surface.named_permissions(),
            vec!["android.permission.READ_MEDIA_IMAGES"]
        );
    }

    #[test]
    fn a_launcher_surface_is_a_launcher_exit_and_a_keyguard_is_a_hygiene_failure() {
        let launcher = classify_surface(
            r#"<hierarchy><node package="com.android.launcher3" text="All apps"/></hierarchy>"#,
        );
        assert_eq!(
            SystemDialogRuleTable::canonical().decide(&launcher),
            SurfaceOutcome::LauncherExit {
                relaunched_package: String::new()
            }
        );
        let keyguard = classify_surface(
            r#"<hierarchy><node package="com.android.systemui" text="Swipe up to unlock"/></hierarchy>"#,
        );
        assert_eq!(
            SystemDialogRuleTable::canonical().decide(&keyguard),
            SurfaceOutcome::HygieneFailure {
                surface: "KEYGUARD"
            }
        );
    }

    #[test]
    fn utc_instants_parse_and_anything_else_is_refused() {
        assert_eq!(parse_utc_instant("1970-01-01T00:00:00Z"), Ok(0));
        assert_eq!(
            parse_utc_instant("2026-12-22T00:00:00Z"),
            Ok(1_797_897_600_000)
        );
        assert!(parse_utc_instant("2026-12-22T00:00:00").is_err());
        assert!(parse_utc_instant("2026-13-22T00:00:00Z").is_err());
    }

    #[test]
    fn an_instrumentation_summary_is_parsed_with_its_counts() {
        assert_eq!(
            parse_instrumentation("OK (3 tests)\n"),
            Ok((3, 3, Vec::new()))
        );
        assert_eq!(
            parse_instrumentation("Tests run: 4,  Failures: 1,  Errors: 1\n"),
            Ok((4, 2, Vec::new()))
        );
        assert!(parse_instrumentation("no summary").is_err());
    }

    #[test]
    fn only_emulators_are_enumerated() {
        let listing = "List of devices attached\r\nemulator-5554 device product:sdk model:sdk device:generic\r\nR58M1234\tdevice\r\n\r\n";
        let devices = parse_emulator_devices(listing);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].device_id, "emulator-5554");
        assert_eq!(devices[0].kind, DeviceKind::Emulator);
    }
}
