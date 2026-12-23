//! `AndroidTechnologyAdapter` — the strategy/composition resolver of TA §73.10
//! and `nirman-schemas.md` §2.64.
//!
//! The technology adapter resolves *which* execution authorities run a preview;
//! it never executes them. Its six operations return an
//! [`AndroidTechnologyAdapterResolution`] (`nirman-schemas.md` §2.65) that names
//! the locked plan, the toolchain lock, the resolved `AndroidBuildAdapter` and
//! `AndroidDeviceAdapter` identities, and a compatibility decision with its
//! reason.
//!
//! Resolution is a pure function of locked state — the `AndroidTechnologyPlan`,
//! the `AndroidToolchainLock` set, and the observed device capabilities (TA
//! §73.10). It reads no mutable runtime state, performs no model call, and
//! writes nothing: a change to the plan, the toolchain, or the device
//! capabilities changes the resolution's inputs, and `PreviewCoordinator` must
//! re-resolve before dispatching any concrete operation.
//!
//! Resolution results are not a second authority. The registered
//! `AndroidBuildAdapter` and `AndroidDeviceAdapter` remain the sole execution
//! surfaces for their operations.

use std::fmt;

use nirman_domain::ToolchainLock;
use nirman_domain::construction::{AndroidTechnologyAdapter, AndroidTechnologyPlan, UiSystem};
use serde::{Deserialize, Serialize};

use crate::device::AbiFamily;

/// The six operations of TA §73.10, in the order the section declares them.
pub const TECHNOLOGY_ADAPTER_OPERATIONS: [&str; 6] = [
    "validatePlan",
    "initializeProject",
    "planBuild",
    "classifyFailure",
    "resolveBuildAdapter",
    "resolveDeviceAdapter",
];

/// The technology token every adapter family must cover: the Gradle build
/// system itself.
pub const TECHNOLOGY_GRADLE: &str = "gradle";

/// The technology token of an NDK native module.
pub const TECHNOLOGY_NDK: &str = "ndk";

/// The technology token of a CMake native module.
pub const TECHNOLOGY_CMAKE: &str = "cmake";

/// The compatibility decision of a resolution (`nirman-schemas.md` §2.65).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CompatibilityDecision {
    /// The locked plan, toolchain, and device agree.
    Compatible,
    /// The composition is usable once a named repair completes.
    CompatibleWithRepair,
    /// The composition cannot run under this adapter.
    Incompatible,
}

impl CompatibilityDecision {
    /// The schema token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Compatible => "COMPATIBLE",
            Self::CompatibleWithRepair => "COMPATIBLE_WITH_REPAIR",
            Self::Incompatible => "INCOMPATIBLE",
        }
    }

    /// The worse of two decisions.
    #[must_use]
    pub fn worse(self, other: Self) -> Self {
        self.max(other)
    }
}

/// One auditable compatibility rule of the adapter (TA §73.10
/// `compatibility-rules`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatibilityRule {
    /// The rule identity.
    pub rule_id: String,
    /// The toolchain component the rule guards, by `ToolchainLock.component`.
    pub component: String,
    /// The lowest locked version the rule accepts, as dotted decimal.
    pub minimum_version: String,
    /// What the rule yields when the locked version is lower or absent.
    pub on_violation: CompatibilityDecision,
}

impl CompatibilityRule {
    /// Whether the locked version satisfies the rule.
    #[must_use]
    pub fn satisfied_by(&self, locked: Option<&str>) -> bool {
        locked.is_some_and(|locked| compare_versions(locked, &self.minimum_version).is_ge())
    }
}

/// Why an adapter identity record is not usable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TechnologyAdapterDefect {
    /// `adapterId` is empty.
    EmptyAdapterId,
    /// `adapterVersion` is empty.
    EmptyAdapterVersion,
    /// `technologyIds` is empty.
    NoTechnologyIds,
    /// `supportedCompositions` is empty.
    NoCompositions,
    /// A technology id is not a lowercase token.
    InvalidTechnologyId(String),
    /// A compatibility rule names an empty component or a non-numeric version.
    InvalidRule(String),
}

impl TechnologyAdapterDefect {
    /// A stable code for logs and typed errors.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::EmptyAdapterId => "TECHNOLOGY_ADAPTER_ID_EMPTY",
            Self::EmptyAdapterVersion => "TECHNOLOGY_ADAPTER_VERSION_EMPTY",
            Self::NoTechnologyIds => "TECHNOLOGY_ADAPTER_NO_TECHNOLOGY",
            Self::NoCompositions => "TECHNOLOGY_ADAPTER_NO_COMPOSITION",
            Self::InvalidTechnologyId(_) => "TECHNOLOGY_ADAPTER_TECHNOLOGY_INVALID",
            Self::InvalidRule(_) => "TECHNOLOGY_ADAPTER_RULE_INVALID",
        }
    }
}

impl fmt::Display for TechnologyAdapterDefect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyAdapterId => formatter.write_str("the adapter id is empty"),
            Self::EmptyAdapterVersion => formatter.write_str("the adapter version is empty"),
            Self::NoTechnologyIds => formatter.write_str("the adapter covers no technology"),
            Self::NoCompositions => formatter.write_str("the adapter supports no composition"),
            Self::InvalidTechnologyId(token) => {
                write!(formatter, "{token:?} is not a lowercase technology token")
            }
            Self::InvalidRule(rule) => {
                write!(formatter, "the compatibility rule {rule:?} is invalid")
            }
        }
    }
}

/// The adapter identity record of `nirman-schemas.md` §2.64.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidTechnologyAdapterRecord {
    /// `adapterId`: the registered family identity of TA §73.10.
    pub adapter_id: String,
    /// `adapterVersion` of the registry entry.
    pub adapter_version: String,
    /// `technologyIds` the family can compose.
    pub technology_ids: Vec<String>,
    /// `supportedCompositions`: the composition token each supported combination
    /// of `technologyIds` produces, sorted.
    pub supported_compositions: Vec<String>,
    /// `requiredToolchainCapabilities`: `ToolchainLock.component` names the
    /// plan cannot build without.
    pub required_toolchain_capabilities: Vec<String>,
    /// `requiredDeviceCapabilities`: device capability tokens the plan needs.
    pub required_device_capabilities: Vec<String>,
    /// `compatibilityRules`: the auditable version rules of TA §73.10.
    pub compatibility_rules: Vec<CompatibilityRule>,
}

impl AndroidTechnologyAdapterRecord {
    /// The `NativeAndroidAdapter` family of TA §73.10.
    #[must_use]
    pub fn native(adapter_version: impl Into<String>) -> Self {
        let technology_ids = vec![
            "java".to_owned(),
            "kotlin".to_owned(),
            "jetpack_compose".to_owned(),
            "android_views".to_owned(),
            "view_interop".to_owned(),
            TECHNOLOGY_GRADLE.to_owned(),
        ];
        Self {
            adapter_id: AndroidTechnologyAdapter::ComposeKotlin.id().to_owned(),
            adapter_version: adapter_version.into(),
            supported_compositions: supported_compositions(&[]),
            technology_ids,
            required_toolchain_capabilities: vec![
                "jdk".to_owned(),
                "android-sdk".to_owned(),
                "platform-tools".to_owned(),
                TECHNOLOGY_GRADLE.to_owned(),
            ],
            required_device_capabilities: Vec::new(),
            compatibility_rules: vec![CompatibilityRule {
                rule_id: "rule.agp.minimum".to_owned(),
                component: "agp".to_owned(),
                minimum_version: "8.0.0".to_owned(),
                on_violation: CompatibilityDecision::CompatibleWithRepair,
            }],
        }
    }

    /// The `MixedAndroidAdapter` family of TA §73.10: native modules through the
    /// NDK or CMake.
    #[must_use]
    pub fn mixed(adapter_version: impl Into<String>) -> Self {
        let mut record = Self::native(adapter_version);
        record.adapter_id = AndroidTechnologyAdapter::KotlinNativeMixed.id().to_owned();
        record
            .technology_ids
            .extend([TECHNOLOGY_NDK.to_owned(), TECHNOLOGY_CMAKE.to_owned()]);
        record.supported_compositions = supported_compositions(&[TECHNOLOGY_NDK, TECHNOLOGY_CMAKE]);
        record.required_toolchain_capabilities = vec![
            "jdk".to_owned(),
            "android-sdk".to_owned(),
            "platform-tools".to_owned(),
            TECHNOLOGY_GRADLE.to_owned(),
            "ndk".to_owned(),
            "cmake".to_owned(),
        ];
        record
    }

    /// Validates the record and normalizes its lists to sorted, duplicate-free
    /// order so record identity does not depend on declaration order.
    ///
    /// # Errors
    ///
    /// Returns the first defect found.
    pub fn normalized(mut self) -> Result<Self, TechnologyAdapterDefect> {
        if self.adapter_id.trim().is_empty() {
            return Err(TechnologyAdapterDefect::EmptyAdapterId);
        }
        if self.adapter_version.trim().is_empty() {
            return Err(TechnologyAdapterDefect::EmptyAdapterVersion);
        }
        if self.technology_ids.is_empty() {
            return Err(TechnologyAdapterDefect::NoTechnologyIds);
        }
        for token in &self.technology_ids {
            let valid = !token.is_empty()
                && token.chars().all(|character| {
                    character.is_ascii_lowercase() || character == '_' || character.is_ascii_digit()
                });
            if !valid {
                return Err(TechnologyAdapterDefect::InvalidTechnologyId(token.clone()));
            }
        }
        for rule in &self.compatibility_rules {
            if rule.component.trim().is_empty() || rule.rule_id.trim().is_empty() {
                return Err(TechnologyAdapterDefect::InvalidRule(rule.rule_id.clone()));
            }
            if parse_version(&rule.minimum_version).is_none() {
                return Err(TechnologyAdapterDefect::InvalidRule(rule.rule_id.clone()));
            }
        }
        self.technology_ids.sort();
        self.technology_ids.dedup();
        if self.supported_compositions.is_empty() {
            self.supported_compositions
                .push(composition_token(&self.technology_ids));
        }
        self.supported_compositions.sort();
        self.supported_compositions.dedup();
        self.required_toolchain_capabilities.sort();
        self.required_toolchain_capabilities.dedup();
        self.required_device_capabilities.sort();
        self.required_device_capabilities.dedup();
        self.compatibility_rules
            .sort_by(|left, right| left.rule_id.cmp(&right.rule_id));
        Ok(self)
    }

    /// Whether the family composes every technology id the plan needs.
    #[must_use]
    pub fn covers(&self, technology_ids: &[String]) -> bool {
        technology_ids
            .iter()
            .all(|needed| self.technology_ids.iter().any(|owned| owned == needed))
    }
}

/// The composition tokens one family supports: every language it accepts
/// crossed with every interface composition it accepts, plus whatever native
/// technology the family adds.
fn supported_compositions(extra: &[&str]) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    for language in ["java", "kotlin"] {
        for interface in [
            &["jetpack_compose"][..],
            &["android_views"][..],
            &["jetpack_compose", "android_views", "view_interop"][..],
        ] {
            let mut ids: Vec<String> = vec![language.to_owned(), TECHNOLOGY_GRADLE.to_owned()];
            ids.extend(interface.iter().map(|token| (*token).to_owned()));
            ids.extend(extra.iter().map(|token| (*token).to_owned()));
            tokens.push(composition_token(&ids));
        }
    }
    tokens.sort();
    tokens.dedup();
    tokens
}

/// The composition token of a technology set: the sorted ids joined by `+`.
#[must_use]
pub fn composition_token(technology_ids: &[String]) -> String {
    let mut ids: Vec<&str> = technology_ids.iter().map(String::as_str).collect();
    ids.sort_unstable();
    ids.dedup();
    ids.join("+")
}

/// The device capabilities a resolution is evaluated against.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCapabilities {
    /// The API levels the device lane advertises.
    pub api_levels: Vec<u32>,
    /// The ABI families the device lane advertises.
    pub abi_families: Vec<AbiFamily>,
    /// The active device session, empty before acquisition.
    pub device_session_id: String,
    /// The active runtime session, empty before launch.
    pub runtime_session_id: String,
}

impl DeviceCapabilities {
    /// The capability tokens the device lane offers.
    #[must_use]
    pub fn capability_tokens(&self) -> Vec<String> {
        let mut tokens: Vec<String> = self
            .api_levels
            .iter()
            .map(|level| format!("api:{level}"))
            .collect();
        tokens.extend(
            self.abi_families
                .iter()
                .map(|abi| format!("abi:{}", abi.as_str())),
        );
        if !self.device_session_id.is_empty() {
            tokens.push("device-session".to_owned());
        }
        tokens.sort();
        tokens
    }
}

/// The registered adapter identities a resolution records.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterIdentities {
    /// The registered `AndroidBuildAdapter.adapterId`.
    pub build_adapter_id: String,
    /// The registered `AndroidBuildAdapter.adapterVersion`.
    pub build_adapter_version: String,
    /// The registered `AndroidDeviceAdapter.adapterId`.
    pub device_adapter_id: String,
    /// The registered `AndroidDeviceAdapter.adapterVersion`.
    pub device_adapter_version: String,
}

/// The locked state a resolution is derived from (TA §73.10).
#[derive(Debug, Clone, PartialEq)]
pub struct TechnologyAdapterInput {
    /// The locked technology plan.
    pub plan: AndroidTechnologyPlan,
    /// The locked toolchain components.
    pub toolchain_locks: Vec<ToolchainLock>,
    /// The observed device capabilities.
    pub device: DeviceCapabilities,
    /// The registered execution-adapter identities.
    pub identities: AdapterIdentities,
    /// The environment fingerprint the resolution is recorded against.
    pub environment_fingerprint: String,
    /// The identity of this resolution.
    pub resolution_id: String,
    /// When the resolution was produced, as an explicit recorded instant.
    pub resolved_at: String,
}

impl TechnologyAdapterInput {
    /// The binding hash of the locked toolchain.
    #[must_use]
    pub fn toolchain_lock_id(&self) -> String {
        let mut facts: Vec<String> = self
            .toolchain_locks
            .iter()
            .map(|lock| {
                format!(
                    "{}={}~{}",
                    lock.component, lock.locked_version, lock.compatible_range
                )
            })
            .collect();
        facts.sort();
        let refs: Vec<&str> = facts.iter().map(String::as_str).collect();
        nirman_domain::environment::fnv1a_hex(&refs)
    }

    /// The locked version of `component`.
    #[must_use]
    pub fn locked_version(&self, component: &str) -> Option<&str> {
        self.toolchain_locks
            .iter()
            .find(|lock| lock.component == component)
            .map(|lock| lock.locked_version.as_str())
    }
}

/// The resolution record of `nirman-schemas.md` §2.65.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidTechnologyAdapterResolution {
    /// `resolutionId` of the record.
    pub resolution_id: String,
    /// `adapterId` that produced it.
    pub adapter_id: String,
    /// `adapterVersion` that produced it.
    pub adapter_version: String,
    /// `technologyPlanHash` the resolution is bound to.
    pub technology_plan_hash: String,
    /// `toolchainLockId` the resolution is bound to.
    pub toolchain_lock_id: String,
    /// `buildAdapterIdentity` the resolution selects.
    pub build_adapter_identity: String,
    /// `deviceAdapterIdentity` the resolution selects.
    pub device_adapter_identity: String,
    /// `compatibilityDecision` of the resolution.
    pub compatibility_decision: CompatibilityDecision,
    /// `decisionReason`: every fact the decision rests on, in evaluation order.
    pub decision_reason: String,
    /// `resolvedAt` of the record.
    pub resolved_at: String,
}

impl AndroidTechnologyAdapterResolution {
    /// Whether the composition may run under this adapter.
    #[must_use]
    pub fn is_compatible(&self) -> bool {
        self.compatibility_decision == CompatibilityDecision::Compatible
    }

    /// Whether a named repair is required before execution.
    #[must_use]
    pub fn requires_repair(&self) -> bool {
        self.compatibility_decision == CompatibilityDecision::CompatibleWithRepair
    }
}

/// What a specific operation is resolving for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolutionFocus {
    /// `validatePlan`: the composition itself.
    Plan,
    /// `initializeProject`: the project's build configuration.
    Project,
    /// `planBuild`: the build path and artifact path.
    Build,
    /// `resolveBuildAdapter`: the build execution authority identity.
    BuildAdapter,
    /// `resolveDeviceAdapter`: the device execution authority identity.
    DeviceAdapter,
}

/// Why a resolution cannot select an execution authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureClass {
    /// The composition itself is unsupported (for example a prohibited
    /// framework). No repair changes this.
    TechnologyIncompatible,
    /// A toolchain component is missing or broken; provisioning repairs it.
    ToolchainUnavailable,
    /// The build configuration is wrong; re-pinning or editing repairs it.
    BuildConfiguration,
    /// The generated source is defective; the build must change.
    SourceDefect,
}

impl FailureClass {
    /// The schema-free token the decision reason names.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TechnologyIncompatible => "TECHNOLOGY_INCOMPATIBLE",
            Self::ToolchainUnavailable => "TOOLCHAIN_UNAVAILABLE",
            Self::BuildConfiguration => "BUILD_CONFIGURATION",
            Self::SourceDefect => "SOURCE_DEFECT",
        }
    }
}

/// One observed build failure, for `classifyFailure`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureObservation {
    /// The class the build diagnostics established.
    pub class: FailureClass,
    /// The diagnostic detail, already redacted by the build parser.
    pub detail: String,
}

/// The technology adapter of TA §73.10.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TechnologyAdapter {
    record: AndroidTechnologyAdapterRecord,
}

impl TechnologyAdapter {
    /// Bind a validated record.
    ///
    /// # Errors
    ///
    /// Returns the first record defect.
    pub fn new(record: AndroidTechnologyAdapterRecord) -> Result<Self, TechnologyAdapterDefect> {
        Ok(Self {
            record: record.normalized()?,
        })
    }

    /// The adapter identity record.
    #[must_use]
    pub fn record(&self) -> &AndroidTechnologyAdapterRecord {
        &self.record
    }

    /// `validatePlan()`: whether the locked plan is composable by this family.
    #[must_use]
    pub fn validate_plan(
        &self,
        input: &TechnologyAdapterInput,
    ) -> AndroidTechnologyAdapterResolution {
        self.resolve(input, ResolutionFocus::Plan, None)
    }

    /// `initializeProject()`: whether the project's build configuration matches
    /// the locked toolchain.
    #[must_use]
    pub fn initialize_project(
        &self,
        input: &TechnologyAdapterInput,
    ) -> AndroidTechnologyAdapterResolution {
        self.resolve(input, ResolutionFocus::Project, None)
    }

    /// `planBuild()`: whether a build path and artifact path exist for the
    /// locked plan.
    #[must_use]
    pub fn plan_build(&self, input: &TechnologyAdapterInput) -> AndroidTechnologyAdapterResolution {
        self.resolve(input, ResolutionFocus::Build, None)
    }

    /// `classifyFailure()`: what an observed build failure says about the
    /// adapter's suitability.
    #[must_use]
    pub fn classify_failure(
        &self,
        input: &TechnologyAdapterInput,
        failure: &FailureObservation,
    ) -> AndroidTechnologyAdapterResolution {
        self.resolve(input, ResolutionFocus::Plan, Some(failure))
    }

    /// `resolveBuildAdapter()`: the build execution authority identity.
    ///
    /// The identity is returned inside the resolution so `PreviewCoordinator`
    /// records it in the `PreviewRequest` decision trace (TA §73.10).
    #[must_use]
    pub fn resolve_build_adapter(
        &self,
        input: &TechnologyAdapterInput,
    ) -> AndroidTechnologyAdapterResolution {
        self.resolve(input, ResolutionFocus::BuildAdapter, None)
    }

    /// `resolveDeviceAdapter()`: the device execution authority identity.
    ///
    /// Resolution requires an active device session: without one the device
    /// adapter has nothing to execute against.
    #[must_use]
    pub fn resolve_device_adapter(
        &self,
        input: &TechnologyAdapterInput,
    ) -> AndroidTechnologyAdapterResolution {
        self.resolve(input, ResolutionFocus::DeviceAdapter, None)
    }

    /// The deterministic evaluation behind all six operations.
    fn resolve(
        &self,
        input: &TechnologyAdapterInput,
        focus: ResolutionFocus,
        failure: Option<&FailureObservation>,
    ) -> AndroidTechnologyAdapterResolution {
        let mut evaluation = Evaluation::new();
        let note = &mut evaluation;

        if input.resolution_id.trim().is_empty() {
            note.note(
                CompatibilityDecision::Incompatible,
                "the resolution carries no resolutionId, so it cannot be audited".to_owned(),
            );
        }
        if input.environment_fingerprint.trim().is_empty() {
            note.note(
                CompatibilityDecision::Incompatible,
                "the resolution carries no environment fingerprint".to_owned(),
            );
        }

        let plan_hash = input.plan.fingerprint();
        let lock_id = input.toolchain_lock_id();

        let technology_ids = plan_technology_ids(&input.plan);
        match input.plan.adapter() {
            None => note.note(
                CompatibilityDecision::Incompatible,
                "the plan selects no supported language or UI system".to_owned(),
            ),
            Some(family) if family.id() != self.record.adapter_id => note.note(
                CompatibilityDecision::Incompatible,
                format!(
                    "the plan resolves to the {} family, but this adapter is {}",
                    family.id(),
                    self.record.adapter_id
                ),
            ),
            Some(family) => {
                note.reasons
                    .push(format!("the plan resolves to {family:?}"));
            }
        }
        if !self.record.covers(&technology_ids) {
            let missing: Vec<&str> = technology_ids
                .iter()
                .filter(|needed| {
                    !self
                        .record
                        .technology_ids
                        .iter()
                        .any(|owned| owned == *needed)
                })
                .map(String::as_str)
                .collect();
            note.note(
                CompatibilityDecision::Incompatible,
                format!(
                    "the plan needs technologies this family does not compose: [{}]",
                    missing.join(", ")
                ),
            );
        }
        let composition = composition_token(&technology_ids);
        if !self.record.supported_compositions.is_empty()
            && !self
                .record
                .supported_compositions
                .iter()
                .any(|supported| supported == &composition)
        {
            note.note(
                CompatibilityDecision::Incompatible,
                format!("composition `{composition}` is not a registered composition"),
            );
        }

        for capability in &self.record.required_toolchain_capabilities {
            if input.locked_version(capability).is_none() {
                note.note(
                    CompatibilityDecision::CompatibleWithRepair,
                    format!(
                        "the toolchain lock carries no `{capability}` component; provisioning repairs it"
                    ),
                );
            }
        }
        for rule in &self.record.compatibility_rules {
            let locked = input.locked_version(&rule.component);
            if !rule.satisfied_by(locked) {
                note.note(
                    rule.on_violation,
                    format!(
                        "rule {} needs {} >= {}, found {:?}",
                        rule.rule_id, rule.component, rule.minimum_version, locked
                    ),
                );
            }
        }

        let device_tokens = input.device.capability_tokens();
        for capability in &self.record.required_device_capabilities {
            if !device_tokens.iter().any(|token| token == capability) {
                note.note(
                    CompatibilityDecision::Incompatible,
                    format!("the device lane does not offer `{capability}`"),
                );
            }
        }
        if let Some(min_sdk) = input.plan.min_sdk {
            let highest = input.device.api_levels.iter().max().copied().unwrap_or(0);
            if highest < min_sdk {
                note.note(
                    CompatibilityDecision::Incompatible,
                    format!(
                        "the plan needs API {min_sdk} or newer and the device lane offers at most {highest}"
                    ),
                );
            }
        }

        match focus {
            ResolutionFocus::Plan => {}
            ResolutionFocus::Project => {
                if input.plan.build_system.is_none() {
                    note.note(
                        CompatibilityDecision::Incompatible,
                        "the plan declares no build system".to_owned(),
                    );
                }
                for (component, planned) in [
                    ("gradle", input.plan.gradle_version.as_deref()),
                    ("agp", input.plan.agp_version.as_deref()),
                    ("kotlin", input.plan.kotlin_version.as_deref()),
                ] {
                    match (planned, input.locked_version(component)) {
                        (Some(planned), Some(locked)) if planned == locked => {
                            note.reasons.push(format!("{component} {planned} matches the lock"));
                        }
                        (_, Some(locked)) => note.note(
                            CompatibilityDecision::CompatibleWithRepair,
                            format!(
                                "the plan's {component} version does not match the locked {locked}; re-pinning repairs it"
                            ),
                        ),
                        (_, None) => note.note(
                            CompatibilityDecision::CompatibleWithRepair,
                            format!("the toolchain lock carries no `{component}` component"),
                        ),
                    }
                }
            }
            ResolutionFocus::Build => {
                if input.plan.compile_sdk.is_none() {
                    note.note(
                        CompatibilityDecision::Incompatible,
                        "the plan declares no compileSdk, so no platform can build it".to_owned(),
                    );
                }
                if input.locked_version(TECHNOLOGY_GRADLE).is_none() {
                    note.note(
                        CompatibilityDecision::CompatibleWithRepair,
                        "the toolchain lock carries no `gradle` component".to_owned(),
                    );
                }
            }
            ResolutionFocus::BuildAdapter => {
                if input.identities.build_adapter_id.trim().is_empty()
                    || input.identities.build_adapter_version.trim().is_empty()
                {
                    note.note(
                        CompatibilityDecision::Incompatible,
                        "no registered AndroidBuildAdapter identity is available".to_owned(),
                    );
                }
                if input.locked_version(TECHNOLOGY_GRADLE).is_none() {
                    note.note(
                        CompatibilityDecision::CompatibleWithRepair,
                        "the toolchain lock carries no `gradle` component".to_owned(),
                    );
                }
            }
            ResolutionFocus::DeviceAdapter => {
                if input.identities.device_adapter_id.trim().is_empty()
                    || input.identities.device_adapter_version.trim().is_empty()
                {
                    note.note(
                        CompatibilityDecision::Incompatible,
                        "no registered AndroidDeviceAdapter identity is available".to_owned(),
                    );
                }
                if input.device.device_session_id.trim().is_empty() {
                    note.note(
                        CompatibilityDecision::Incompatible,
                        "no active device session: resolveDeviceAdapter has no device to execute against"
                            .to_owned(),
                    );
                }
            }
        }

        if let Some(failure) = failure {
            match failure.class {
                FailureClass::TechnologyIncompatible => note.note(
                    CompatibilityDecision::Incompatible,
                    format!(
                        "the build failed as {}: {}",
                        failure.class.as_str(),
                        failure.detail
                    ),
                ),
                FailureClass::ToolchainUnavailable
                | FailureClass::BuildConfiguration
                | FailureClass::SourceDefect => note.note(
                    CompatibilityDecision::CompatibleWithRepair,
                    format!(
                        "the build failed as {}: {}",
                        failure.class.as_str(),
                        failure.detail
                    ),
                ),
            }
        }

        if evaluation.reasons.is_empty() {
            evaluation
                .reasons
                .push("the locked plan, toolchain, and device capabilities agree".to_owned());
        }

        AndroidTechnologyAdapterResolution {
            resolution_id: input.resolution_id.clone(),
            adapter_id: self.record.adapter_id.clone(),
            adapter_version: self.record.adapter_version.clone(),
            technology_plan_hash: plan_hash,
            toolchain_lock_id: lock_id,
            build_adapter_identity: identity(
                &input.identities.build_adapter_id,
                &input.identities.build_adapter_version,
            ),
            device_adapter_identity: identity(
                &input.identities.device_adapter_id,
                &input.identities.device_adapter_version,
            ),
            compatibility_decision: evaluation.decision,
            decision_reason: evaluation.reasons.join("; "),
            resolved_at: input.resolved_at.clone(),
        }
    }
}

/// The accumulating decision of one evaluation: the worst severity seen and
/// every reason in evaluation order.
struct Evaluation {
    decision: CompatibilityDecision,
    reasons: Vec<String>,
}

impl Evaluation {
    fn new() -> Self {
        Self {
            decision: CompatibilityDecision::Compatible,
            reasons: Vec::new(),
        }
    }

    fn note(&mut self, severity: CompatibilityDecision, reason: String) {
        self.decision = self.decision.worse(severity);
        self.reasons.push(reason);
    }
}

/// The `adapterId@adapterVersion` identity string of a registered adapter.
fn identity(adapter_id: &str, adapter_version: &str) -> String {
    if adapter_id.trim().is_empty() || adapter_version.trim().is_empty() {
        return String::new();
    }
    format!("{adapter_id}@{adapter_version}")
}

/// The technology ids a plan composes, deterministically ordered.
#[must_use]
pub fn plan_technology_ids(plan: &AndroidTechnologyPlan) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for language in &plan.selected_languages {
        ids.push(language.as_str().to_ascii_lowercase());
    }
    match plan.ui_system {
        Some(UiSystem::JetpackCompose) => ids.push("jetpack_compose".to_owned()),
        Some(UiSystem::AndroidViews) => ids.push("android_views".to_owned()),
        Some(UiSystem::Mixed) => {
            ids.push("jetpack_compose".to_owned());
            ids.push("android_views".to_owned());
            ids.push("view_interop".to_owned());
        }
        None => {}
    }
    if plan.build_system.is_some() {
        ids.push(TECHNOLOGY_GRADLE.to_owned());
    }
    if !plan.native_modules.is_empty() {
        ids.push(TECHNOLOGY_NDK.to_owned());
        ids.push(TECHNOLOGY_CMAKE.to_owned());
    }
    ids.sort();
    ids.dedup();
    ids
}

/// A dotted-decimal version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Version {
    parts: [u64; 3],
}

/// Parses `major.minor.patch`, tolerating a leading `v` and fewer components.
fn parse_version(text: &str) -> Option<Version> {
    let text = text.trim().trim_start_matches('v');
    let mut parts = [0_u64; 3];
    let mut count = 0;
    for (index, component) in text.split('.').enumerate() {
        if index >= 3 {
            return None;
        }
        let digits: String = component.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            return None;
        }
        parts[index] = digits.parse().ok()?;
        count += 1;
    }
    (count > 0).then_some(Version { parts })
}

/// Compares two dotted-decimal versions. A version that does not parse sorts
/// below every version that does, because an unreadable lock cannot satisfy a
/// minimum.
#[must_use]
pub fn compare_versions(left: &str, right: &str) -> std::cmp::Ordering {
    match (parse_version(left), parse_version(right)) {
        (Some(left), Some(right)) => left.parts.cmp(&right.parts),
        (Some(_), None) => std::cmp::Ordering::Greater,
        (None, Some(_)) => std::cmp::Ordering::Less,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_operation_registry_reproduces_ta_73_10() {
        assert_eq!(
            TECHNOLOGY_ADAPTER_OPERATIONS,
            [
                "validatePlan",
                "initializeProject",
                "planBuild",
                "classifyFailure",
                "resolveBuildAdapter",
                "resolveDeviceAdapter",
            ]
        );
    }

    #[test]
    fn a_locked_plan_resolves_to_a_compatible_decision() {
        let adapter = TechnologyAdapter::new(AndroidTechnologyAdapterRecord::native("1.0.0"))
            .expect("the record validates");
        let input = compatible_input();
        let resolution = adapter.validate_plan(&input);
        assert_eq!(
            resolution.compatibility_decision,
            CompatibilityDecision::Compatible,
            "{}",
            resolution.decision_reason
        );
        assert_eq!(
            resolution.build_adapter_identity,
            "nirman.adapter.build@2.0.0"
        );
        assert_eq!(
            resolution.device_adapter_identity,
            "nirman.adapter.device@3.0.0"
        );
    }

    #[test]
    fn a_plan_for_another_family_is_incompatible() {
        let adapter = TechnologyAdapter::new(AndroidTechnologyAdapterRecord::native("1.0.0"))
            .expect("the record validates");
        let mut input = compatible_input();
        input
            .plan
            .native_modules
            .push("com.example:native".to_owned());
        let resolution = adapter.validate_plan(&input);
        assert_eq!(
            resolution.compatibility_decision,
            CompatibilityDecision::Incompatible
        );
        assert!(resolution.decision_reason.contains("does not compose"));
    }

    #[test]
    fn a_missing_toolchain_component_requires_repair_not_refusal() {
        let adapter = TechnologyAdapter::new(AndroidTechnologyAdapterRecord::native("1.0.0"))
            .expect("the record validates");
        let mut input = compatible_input();
        input
            .toolchain_locks
            .retain(|lock| lock.component != "platform-tools");
        let resolution = adapter.plan_build(&input);
        assert_eq!(
            resolution.compatibility_decision,
            CompatibilityDecision::CompatibleWithRepair
        );
        assert!(resolution.decision_reason.contains("platform-tools"));
    }

    #[test]
    fn resolving_the_device_adapter_needs_a_session() {
        let adapter = TechnologyAdapter::new(AndroidTechnologyAdapterRecord::native("1.0.0"))
            .expect("the record validates");
        let mut input = compatible_input();
        input.device.device_session_id.clear();
        let resolution = adapter.resolve_device_adapter(&input);
        assert_eq!(
            resolution.compatibility_decision,
            CompatibilityDecision::Incompatible
        );
        assert!(
            resolution
                .decision_reason
                .contains("no active device session")
        );
    }

    #[test]
    fn an_unsupported_technology_failure_is_never_repairable() {
        let adapter = TechnologyAdapter::new(AndroidTechnologyAdapterRecord::native("1.0.0"))
            .expect("the record validates");
        let input = compatible_input();
        let resolution = adapter.classify_failure(
            &input,
            &FailureObservation {
                class: FailureClass::TechnologyIncompatible,
                detail: "a prohibited cross-platform runtime".to_owned(),
            },
        );
        assert_eq!(
            resolution.compatibility_decision,
            CompatibilityDecision::Incompatible
        );
    }

    #[test]
    fn versions_compare_numerically_not_lexicographically() {
        assert!(compare_versions("8.10.0", "8.9.0").is_gt());
        assert!(compare_versions("8.0", "8.0.0").is_eq());
        assert!(compare_versions("v9", "8.99.99").is_gt());
        assert!(compare_versions("unreadable", "1.0.0").is_lt());
    }

    fn compatible_input() -> TechnologyAdapterInput {
        use nirman_domain::construction::{
            AndroidTechnologyPlan, BuildSystem, SelectedLanguage, UiSystem,
        };
        let plan = AndroidTechnologyPlan {
            plan_id: "plan-1".to_owned(),
            project_id: "project-1".to_owned(),
            revision: "rev-1".to_owned(),
            capability_profile_id: "profile".to_owned(),
            requested_capabilities: Vec::new(),
            selected_languages: vec![SelectedLanguage::Kotlin],
            ui_system: Some(UiSystem::JetpackCompose),
            native_modules: Vec::new(),
            build_system: Some(BuildSystem::GradleKotlin),
            gradle_version: Some("9.0.0".to_owned()),
            agp_version: Some("8.7.0".to_owned()),
            kotlin_version: Some("2.1.0".to_owned()),
            compile_sdk: Some(35),
            target_sdk: Some(35),
            min_sdk: Some(24),
            ndk_version: None,
            cmake_version: None,
            package_id: Some("com.nirman.generated".to_owned()),
            version_code: Some(1),
            version_name: Some("1.0".to_owned()),
            permissions: Vec::new(),
            features: Vec::new(),
            services: Vec::new(),
            dependencies: Vec::new(),
            test_frameworks: Vec::new(),
            validation_plan: None,
            rationale: "compose".to_owned(),
            confidence: 0.9,
            alternatives_considered: Vec::new(),
            locked_at: "2026-12-22T00:00:00Z".to_owned(),
            locked_by: "test".to_owned(),
        };
        TechnologyAdapterInput {
            plan,
            toolchain_locks: vec![
                ToolchainLock {
                    component: "jdk".to_owned(),
                    locked_version: "21.0.1".to_owned(),
                    compatible_range: ">=21".to_owned(),
                },
                ToolchainLock {
                    component: "android-sdk".to_owned(),
                    locked_version: "35.0.0".to_owned(),
                    compatible_range: ">=35".to_owned(),
                },
                ToolchainLock {
                    component: "platform-tools".to_owned(),
                    locked_version: "35.0.2".to_owned(),
                    compatible_range: ">=35".to_owned(),
                },
                ToolchainLock {
                    component: "gradle".to_owned(),
                    locked_version: "9.0.0".to_owned(),
                    compatible_range: ">=9".to_owned(),
                },
                ToolchainLock {
                    component: "agp".to_owned(),
                    locked_version: "8.7.0".to_owned(),
                    compatible_range: ">=8".to_owned(),
                },
                ToolchainLock {
                    component: "kotlin".to_owned(),
                    locked_version: "2.1.0".to_owned(),
                    compatible_range: ">=2".to_owned(),
                },
            ],
            device: DeviceCapabilities {
                api_levels: vec![35],
                abi_families: vec![AbiFamily::X86_64],
                device_session_id: "device-session-1".to_owned(),
                runtime_session_id: "runtime-session-1".to_owned(),
            },
            identities: AdapterIdentities {
                build_adapter_id: "nirman.adapter.build".to_owned(),
                build_adapter_version: "2.0.0".to_owned(),
                device_adapter_id: "nirman.adapter.device".to_owned(),
                device_adapter_version: "3.0.0".to_owned(),
            },
            environment_fingerprint: "environment-1".to_owned(),
            resolution_id: "resolution-1".to_owned(),
            resolved_at: "2026-12-22T00:00:00Z".to_owned(),
        }
    }
}
