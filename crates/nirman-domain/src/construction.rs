//! The construction-side canonical records of build spec §42.1 and §47.2:
//! `AndroidConstructionContract` (schema §1.54), `AndroidTechnologyPlan`
//! (schema §1.48), the machine-checked project target invariant of technical
//! architecture §73.2, and `PreflightReport` (schema §2.134).
//!
//! These are field-list types plus their admission rules. Behaviour belongs to
//! the authorities named in the owner sections: `ConstraintRegistry` admits
//! requirements, `ConstructionTransactionManager` commits a contract and plan,
//! and the supervisors assemble the report.

use crate::environment::fnv1a_hex;
use serde::{Deserialize, Serialize};

/// Privacy classification of a construction contract (schema §1.54).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PrivacyClassification {
    /// Public application.
    Public,
    /// Internal application.
    Internal,
    /// Confidential application.
    Confidential,
    /// Restricted application.
    Restricted,
}

/// One feature of the contract (schema §1.55).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FeatureModel {
    /// `featureId` field of the canonical record.
    pub feature_id: String,
    /// `name` field of the canonical record.
    pub name: String,
    /// `description` field of the canonical record.
    pub description: String,
    /// `userStory` field of the canonical record.
    pub user_story: String,
    /// `dependencies` field of the canonical record: other feature IDs.
    pub dependencies: Vec<String>,
    /// `mandatory` field of the canonical record.
    pub mandatory: bool,
    /// `acceptanceTests` field of the canonical record.
    pub acceptance_tests: Vec<String>,
    /// `affectedScreens` field of the canonical record.
    pub affected_screens: Vec<String>,
}

/// The closed integration-kind vocabulary of schema §1.57.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IntegrationKind {
    /// An HTTP API.
    Api,
    /// An authentication provider.
    Auth,
    /// Notifications.
    Notification,
    /// Storage.
    Storage,
    /// Camera.
    Camera,
    /// Location.
    Location,
    /// Bluetooth.
    Bluetooth,
    /// NFC.
    Nfc,
    /// Payment.
    Payment,
    /// Maps.
    Maps,
    /// Biometric authentication.
    Biometric,
}

/// The closed authentication-state vocabulary of schema §1.57.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthState {
    /// No authentication is needed.
    NotRequired,
    /// Credentials are configured but no session exists.
    Configured,
    /// An authenticated session exists.
    Authenticated,
}

/// One integration of the contract (schema §1.57).
///
/// Every field of the canonical record is present, so serde can no longer
/// silently drop canonical data, and an undeclared field is refused instead of
/// being accepted as if the schema had it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IntegrationSpec {
    /// `integrationId` field of the canonical record.
    pub integration_id: String,
    /// `name` field of the canonical record.
    pub name: String,
    /// `kind` field of the canonical record.
    pub kind: IntegrationKind,
    /// `endpointIdentity` field of the canonical record.
    pub endpoint_identity: Option<String>,
    /// `authState` field of the canonical record.
    pub auth_state: AuthState,
    /// `credentialReference` field of the canonical record: an OS-store
    /// reference, never a secret.
    pub credential_reference: Option<String>,
    /// `requestSchemaRef` field of the canonical record.
    pub request_schema_ref: Option<String>,
    /// `responseSchemaRef` field of the canonical record.
    pub response_schema_ref: Option<String>,
    /// `errorSchemaRef` field of the canonical record.
    pub error_schema_ref: Option<String>,
    /// `offlinePolicy` field of the canonical record.
    pub offline_policy: Option<String>,
    /// `retryPolicy` field of the canonical record.
    pub retry_policy: Option<String>,
    /// `timeoutPolicy` field of the canonical record.
    pub timeout_policy: Option<String>,
    /// `idempotencyPolicy` field of the canonical record.
    pub idempotency_policy: Option<String>,
    /// `privacyPolicy` field of the canonical record.
    pub privacy_policy: Option<String>,
    /// `networkPolicy` field of the canonical record.
    pub network_policy: Option<String>,
    /// `functionalScenarioIds` field of the canonical record.
    pub functional_scenario_ids: Vec<String>,
}

/// `AndroidConstructionContract` (build spec §42.1; schema §1.54).
///
/// The four sub-models whose own canonical blocks are not transcribed yet
/// (`screens`, `dataModel`, `validationModel`, `artifactModel`) are carried as
/// canonical JSON. They are stored, not interpreted: a worker cannot invent a
/// field of a sub-model this type does not own (BS §42.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AndroidConstructionContract {
    /// `contractId` field of the canonical record.
    pub contract_id: String,
    /// `projectId` field of the canonical record.
    pub project_id: String,
    /// `revision` field of the canonical record.
    pub revision: String,
    /// `displayName` field of the canonical record.
    pub display_name: String,
    /// `packageId` field of the canonical record: a reverse-domain name.
    pub package_id: String,
    /// `namespace` field of the canonical record.
    pub namespace: String,
    /// `versionCode` field of the canonical record.
    pub version_code: u32,
    /// `versionName` field of the canonical record.
    pub version_name: String,
    /// `description` field of the canonical record.
    pub description: String,
    /// `brandingIntent` field of the canonical record.
    pub branding_intent: Option<String>,
    /// `privacyClassification` field of the canonical record.
    pub privacy_classification: PrivacyClassification,
    /// `originalRequest` field of the canonical record.
    pub original_request: String,
    /// `screenshotRefs` field of the canonical record.
    pub screenshot_refs: Vec<String>,
    /// `explicitConstraints` field of the canonical record.
    pub explicit_constraints: Vec<String>,
    /// `requirementIds` field of the canonical record: references to
    /// `ConstraintRegistry` requirement IDs, never a second copy (BS §42.1).
    pub requirement_ids: Vec<String>,
    /// `assumptions` field of the canonical record.
    pub assumptions: Vec<String>,
    /// `unresolvedAmbiguities` field of the canonical record.
    pub unresolved_ambiguities: Vec<String>,
    /// `features` field of the canonical record.
    pub features: Vec<FeatureModel>,
    /// `screens` field of the canonical record (`ScreenSpec`, schema §1.50).
    pub screens: Vec<serde_json::Value>,
    /// `dataModel` field of the canonical record (schema §1.56).
    pub data_model: Option<serde_json::Value>,
    /// `integrations` field of the canonical record.
    pub integrations: Vec<IntegrationSpec>,
    /// `technologyPlanRef` field of the canonical record.
    pub technology_plan_ref: String,
    /// `validationModel` field of the canonical record.
    pub validation_model: Option<serde_json::Value>,
    /// `artifactModel` field of the canonical record.
    pub artifact_model: Option<serde_json::Value>,
    /// `lockedAt` field of the canonical record.
    pub locked_at: String,
    /// `lockedBy` field of the canonical record.
    pub locked_by: String,
}

/// A defect that prevents a construction contract from being admitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContractDefect {
    /// An identity or revision field is empty.
    MissingIdentity,
    /// `displayName` is empty.
    MissingDisplayName,
    /// `packageId` is absent or is not a reverse-domain name.
    InvalidPackageId,
    /// `versionCode` is zero.
    InvalidVersionCode,
    /// `versionName` is empty.
    InvalidVersionName,
    /// The contract carries no feature.
    NoFeatures,
    /// Two features share one ID.
    DuplicateFeature,
    /// A mandatory feature has no acceptance test.
    FeatureWithoutAcceptanceTest,
    /// A feature depends on a feature the contract does not list.
    FeatureWithUnknownDependency,
    /// A feature-bearing contract lists no canonical requirement.
    NoCanonicalRequirement,
    /// A field declared `uuid` or `semver` in the schema does not have that
    /// shape.
    InvalidIdentityShape {
        /// The canonical field name.
        field: &'static str,
    },
    /// A mandatory feature maps to no `ACTIVE` canonical requirement.
    MandatoryFeatureWithoutRequirement,
    /// A listed requirement id has no registry record bound to this project,
    /// contract, and revision.
    UnboundRequirement,
    /// `technologyPlanRef` is empty.
    MissingTechnologyPlanReference,
    /// The contract was never locked, so it is not an admitted handoff.
    NotLocked,
}

impl ContractDefect {
    /// A stable code for logs and typed errors.
    pub fn code(self) -> &'static str {
        match self {
            Self::MissingIdentity => "CONTRACT_IDENTITY_MISSING",
            Self::MissingDisplayName => "CONTRACT_DISPLAY_NAME_MISSING",
            Self::InvalidPackageId => "CONTRACT_PACKAGE_ID_INVALID",
            Self::InvalidVersionCode => "CONTRACT_VERSION_CODE_INVALID",
            Self::InvalidVersionName => "CONTRACT_VERSION_NAME_INVALID",
            Self::NoFeatures => "CONTRACT_FEATURES_MISSING",
            Self::DuplicateFeature => "CONTRACT_FEATURE_DUPLICATE",
            Self::FeatureWithoutAcceptanceTest => "CONTRACT_FEATURE_UNTESTABLE",
            Self::FeatureWithUnknownDependency => "CONTRACT_FEATURE_DEPENDENCY_UNKNOWN",
            Self::NoCanonicalRequirement => "CONTRACT_REQUIREMENT_MISSING",
            Self::InvalidIdentityShape { .. } => "CONTRACT_IDENTITY_SHAPE_INVALID",
            Self::MandatoryFeatureWithoutRequirement => "CONTRACT_FEATURE_UNCOVERED",
            Self::UnboundRequirement => "CONTRACT_REQUIREMENT_UNBOUND",
            Self::MissingTechnologyPlanReference => "CONTRACT_TECHNOLOGY_PLAN_MISSING",
            Self::NotLocked => "CONTRACT_NOT_LOCKED",
        }
    }
}

/// Whether `value` is a reverse-domain package identifier, for example
/// `com.example.notes`.
pub fn is_reverse_domain(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    if parts.len() < 2 {
        return false;
    }
    parts.iter().all(|part| {
        !part.is_empty()
            && part
                .chars()
                .next()
                .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
            && part
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_')
    })
}

/// Whether `value` is a canonical UUID: 8-4-4-4-12 hexadecimal groups. The
/// schema declares `uuid` for contract, project, feature, integration, and
/// requirement identities.
pub fn is_uuid(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    if groups.len() != 5
        || groups
            .iter()
            .zip([8usize, 4, 4, 4, 12])
            .any(|(group, length)| group.len() != length)
    {
        return false;
    }
    groups
        .iter()
        .all(|group| group.chars().all(|character| character.is_ascii_hexdigit()))
}

/// Whether `value` is a semantic version: `major.minor.patch` with an optional
/// pre-release and build suffix (`1.0.0`, `2.1.3-rc.1`, `1.0.0+20261210`). The
/// schema declares `semver` for `versionName`.
pub fn is_semver(value: &str) -> bool {
    let core = value.split(['-', '+']).next().unwrap_or_default();
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && part.chars().all(|character| character.is_ascii_digit())
                && (part == &"0" || !part.starts_with('0'))
        })
        && !value.trim().is_empty()
}

/// `ConstructionRequirement` (schema §1.81; owner BS §42.1).
///
/// Every field of the canonical record is present, so serde can no longer
/// silently drop canonical data, and an undeclared field is refused instead of
/// being accepted as if the schema had it. `ConstraintRegistry` is the sole
/// authority that admits and stores these records; a contract only references
/// them by id (BS §42.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConstructionRequirement {
    /// `requirementId` field of the canonical record (uuid).
    pub requirement_id: String,
    /// `projectId` field of the canonical record.
    pub project_id: String,
    /// `contractId` field of the canonical record.
    pub contract_id: String,
    /// `requirementRevision` field of the canonical record.
    pub requirement_revision: u32,
    /// `applicableContractRevisions` field of the canonical record.
    pub applicable_contract_revisions: Vec<String>,
    /// `statement` field of the canonical record.
    pub statement: String,
    /// `mandatory` field of the canonical record.
    pub mandatory: bool,
    /// `originKind` field of the canonical record.
    pub origin_kind: RequirementOriginKind,
    /// `sourceFeatureIds` field of the canonical record: the feature-to-
    /// requirement relation.
    pub source_feature_ids: Vec<String>,
    /// `sourceMessageIds` field of the canonical record.
    pub source_message_ids: Vec<String>,
    /// `sourceEvidenceIds` field of the canonical record.
    pub source_evidence_ids: Vec<String>,
    /// `parentRequirementIds` field of the canonical record: derivation
    /// provenance, independent of supersession.
    pub parent_requirement_ids: Vec<String>,
    /// `derivationKinds` field of the canonical record.
    pub derivation_kinds: Vec<RequirementDerivationKind>,
    /// `acceptanceCriteria` field of the canonical record.
    pub acceptance_criteria: Vec<String>,
    /// `admissionSourceId` field of the canonical record.
    pub admission_source_id: String,
    /// `admittedByAuthority` field of the canonical record.
    pub admitted_by_authority: String,
    /// `admittedAt` field of the canonical record.
    pub admitted_at: String,
    /// `state` field of the canonical record.
    pub state: RequirementState,
    /// `supersedes` field of the canonical record.
    pub supersedes: Vec<String>,
    /// `supersededBy` field of the canonical record.
    pub superseded_by: Vec<String>,
    /// `createdAt` field of the canonical record.
    pub created_at: String,
    /// `updatedAt` field of the canonical record.
    pub updated_at: String,
}

/// `ConstructionRequirement.originKind` (schema §1.81).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RequirementOriginKind {
    /// The user stated it explicitly.
    Explicit,
    /// A requirement miner or model inferred it.
    Inferred,
}

/// `ConstructionRequirement.derivationKinds` entries (schema §1.81).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RequirementDerivationKind {
    /// A mandatory companion of an explicit requirement.
    InferredCompanion,
    /// One requirement split into several.
    Split,
    /// Several requirements merged into one.
    Merge,
}

/// `ConstructionRequirement.state` (schema §1.81).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RequirementState {
    /// The requirement is current.
    Active,
    /// A later requirement replaced it.
    Superseded,
    /// It no longer applies.
    Invalidated,
}

impl AndroidConstructionContract {
    /// Validate the admission conditions of build spec §42.1 that the contract
    /// alone can prove: identity shapes, feature integrity, and the presence of
    /// canonical requirement references.
    ///
    /// Feature-to-requirement coverage needs the `ConstraintRegistry` records,
    /// so it is enforced by [`Self::validate_with_requirements`], which this
    /// method's shape checks also run under.
    pub fn validate(&self) -> Result<(), ContractDefect> {
        if self.contract_id.trim().is_empty()
            || self.project_id.trim().is_empty()
            || self.revision.trim().is_empty()
            || self.original_request.trim().is_empty()
        {
            return Err(ContractDefect::MissingIdentity);
        }
        for (field, value) in [
            ("contractId", &self.contract_id),
            ("projectId", &self.project_id),
        ] {
            if !is_uuid(value) {
                return Err(ContractDefect::InvalidIdentityShape { field });
            }
        }
        if self.display_name.trim().is_empty() {
            return Err(ContractDefect::MissingDisplayName);
        }
        if !is_reverse_domain(&self.package_id) || self.namespace.trim().is_empty() {
            return Err(ContractDefect::InvalidPackageId);
        }
        if self.version_code == 0 {
            return Err(ContractDefect::InvalidVersionCode);
        }
        if self.version_name.trim().is_empty() {
            return Err(ContractDefect::InvalidVersionName);
        }
        if !is_semver(&self.version_name) {
            return Err(ContractDefect::InvalidIdentityShape {
                field: "versionName",
            });
        }
        if self.features.is_empty() {
            return Err(ContractDefect::NoFeatures);
        }
        if self.technology_plan_ref.trim().is_empty() {
            return Err(ContractDefect::MissingTechnologyPlanReference);
        }
        if !is_uuid(&self.technology_plan_ref) {
            return Err(ContractDefect::InvalidIdentityShape {
                field: "technologyPlanRef",
            });
        }
        if self.locked_at.trim().is_empty() || self.locked_by.trim().is_empty() {
            return Err(ContractDefect::NotLocked);
        }
        // A dependency is known when the contract lists it, wherever it is
        // listed: the features are a set, and their declaration order is not a
        // dependency order (BS §42.1).
        let declared: Vec<&str> = self
            .features
            .iter()
            .map(|feature| feature.feature_id.as_str())
            .collect();
        let mut seen: Vec<&str> = Vec::with_capacity(self.features.len());
        for feature in &self.features {
            if !is_uuid(&feature.feature_id) {
                return Err(ContractDefect::InvalidIdentityShape { field: "featureId" });
            }
            if seen.contains(&feature.feature_id.as_str()) {
                return Err(ContractDefect::DuplicateFeature);
            }
            seen.push(&feature.feature_id);
            if feature.mandatory && feature.acceptance_tests.is_empty() {
                return Err(ContractDefect::FeatureWithoutAcceptanceTest);
            }
            if feature
                .dependencies
                .iter()
                .any(|dependency| !declared.contains(&dependency.as_str()))
            {
                return Err(ContractDefect::FeatureWithUnknownDependency);
            }
        }
        for integration in &self.integrations {
            if !is_uuid(&integration.integration_id) {
                return Err(ContractDefect::InvalidIdentityShape {
                    field: "integrationId",
                });
            }
        }
        if self.requirement_ids.is_empty() {
            return Err(ContractDefect::NoCanonicalRequirement);
        }
        for requirement_id in &self.requirement_ids {
            if !is_uuid(requirement_id) {
                return Err(ContractDefect::InvalidIdentityShape {
                    field: "requirementIds",
                });
            }
        }
        Ok(())
    }

    /// Validate the contract against the `ConstraintRegistry` records it
    /// references: the shape checks of [`Self::validate`], then the BS §42.1
    /// coverage rule.
    ///
    /// Every mandatory feature MUST map to at least one `ACTIVE` canonical
    /// requirement listed in `requirementIds`, and every listed requirement
    /// MUST be bound to the same project and contract revision.
    pub fn validate_with_requirements(
        &self,
        requirements: &[ConstructionRequirement],
    ) -> Result<(), ContractDefect> {
        self.validate()?;
        let bound = |requirement: &ConstructionRequirement| {
            self.requirement_ids
                .iter()
                .any(|id| id == &requirement.requirement_id)
                && requirement.project_id == self.project_id
                && requirement.contract_id == self.contract_id
                && requirement
                    .applicable_contract_revisions
                    .iter()
                    .any(|revision| revision == &self.revision)
        };
        for requirement_id in &self.requirement_ids {
            let found = requirements
                .iter()
                .find(|requirement| &requirement.requirement_id == requirement_id)
                .ok_or(ContractDefect::UnboundRequirement)?;
            if !bound(found) {
                return Err(ContractDefect::UnboundRequirement);
            }
        }
        for feature in self.features.iter().filter(|feature| feature.mandatory) {
            let covered = requirements.iter().any(|requirement| {
                requirement.state == RequirementState::Active
                    && bound(requirement)
                    && requirement
                        .source_feature_ids
                        .iter()
                        .any(|source| source == &feature.feature_id)
            });
            if !covered {
                return Err(ContractDefect::MandatoryFeatureWithoutRequirement);
            }
        }
        Ok(())
    }

    /// The feature IDs that other features depend on, in first-seen order and
    /// deduplicated.
    pub fn required_feature_order(&self) -> Vec<String> {
        let mut order: Vec<String> = Vec::new();
        for feature in &self.features {
            for dependency in &feature.dependencies {
                if !order.contains(dependency) {
                    order.push(dependency.clone());
                }
            }
        }
        order
    }
}

/// The closed language vocabulary of schema §1.48.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SelectedLanguage {
    /// Kotlin.
    Kotlin,
    /// Java.
    Java,
    /// C++.
    Cpp,
    /// C.
    C,
}

impl SelectedLanguage {
    /// The wire token of schema §1.48.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Kotlin => "kotlin",
            Self::Java => "java",
            Self::Cpp => "cpp",
            Self::C => "c",
        }
    }
}

/// The closed UI-system vocabulary of schema §1.48.
///
/// The canonical wire tokens are `jetpack_compose`, `android_views`, and
/// `mixed`. They are written explicitly: `rename_all = "lowercase"` would
/// produce `jetpackcompose` and `androidviews`, which the schema does not
/// declare.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiSystem {
    /// Jetpack Compose.
    #[serde(rename = "jetpack_compose")]
    JetpackCompose,
    /// Android XML views.
    #[serde(rename = "android_views")]
    AndroidViews,
    /// Both, through view interop.
    #[serde(rename = "mixed")]
    Mixed,
}

/// The closed build-system vocabulary of schema §1.48.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildSystem {
    /// A Kotlin DSL build.
    GradleKotlin,
    /// A Groovy DSL build.
    GradleGroovy,
}

/// One rejected alternative, as schema §1.48 writes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TechnologyAlternative {
    /// `technology` field of the canonical record.
    pub technology: String,
    /// `rejectionReason` field of the canonical record.
    pub rejection_reason: String,
}

/// The registered technology adapter a plan resolves to (TA §73.10, §73.11):
/// every plan MUST resolve to exactly one.
///
/// The variants are internal composition strategies of the two registered
/// implementation families of TA §73.10, `NativeAndroidAdapter` and
/// `MixedAndroidAdapter`. They are never a user-facing framework choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AndroidTechnologyAdapter {
    /// JVM language, Compose, no native module.
    ComposeKotlin,
    /// JVM language, Android views, no native module.
    ViewsKotlin,
    /// Compose with view interop for a library that has no Compose binding, no
    /// native module.
    ComposeViewInterop,
    /// Mixed JVM languages or native modules.
    KotlinNativeMixed,
}

impl AndroidTechnologyAdapter {
    /// The registered family identity of TA §73.10. The `adapterId` is the
    /// family the strategy belongs to; the strategy itself is not a second
    /// registered identity, so no sub-identifier is invented here.
    pub fn id(self) -> &'static str {
        match self {
            Self::ComposeKotlin | Self::ViewsKotlin | Self::ComposeViewInterop => {
                "nirman.adapter.native"
            }
            Self::KotlinNativeMixed => "nirman.adapter.mixed",
        }
    }
}

/// `AndroidTechnologyPlan` (schema §1.48).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidTechnologyPlan {
    /// `planId` field of the canonical record.
    pub plan_id: String,
    /// `projectId` field of the canonical record.
    pub project_id: String,
    /// `revision` field of the canonical record.
    pub revision: String,
    /// `capabilityProfileId` field of the canonical record.
    pub capability_profile_id: String,
    /// `requestedCapabilities` field of the canonical record.
    pub requested_capabilities: Vec<String>,
    /// `selectedLanguages` field of the canonical record.
    pub selected_languages: Vec<SelectedLanguage>,
    /// `uiSystem` field of the canonical record.
    pub ui_system: Option<UiSystem>,
    /// `nativeModules` field of the canonical record: Maven coordinates.
    pub native_modules: Vec<String>,
    /// `buildSystem` field of the canonical record.
    pub build_system: Option<BuildSystem>,
    /// `gradleVersion` field of the canonical record.
    pub gradle_version: Option<String>,
    /// `agpVersion` field of the canonical record.
    pub agp_version: Option<String>,
    /// `kotlinVersion` field of the canonical record.
    pub kotlin_version: Option<String>,
    /// `compileSdk` field of the canonical record.
    pub compile_sdk: Option<u32>,
    /// `targetSdk` field of the canonical record.
    pub target_sdk: Option<u32>,
    /// `minSdk` field of the canonical record.
    pub min_sdk: Option<u32>,
    /// `ndkVersion` field of the canonical record.
    pub ndk_version: Option<String>,
    /// `cmakeVersion` field of the canonical record.
    pub cmake_version: Option<String>,
    /// `packageId` field of the canonical record.
    pub package_id: Option<String>,
    /// `versionCode` field of the canonical record.
    pub version_code: Option<u32>,
    /// `versionName` field of the canonical record.
    pub version_name: Option<String>,
    /// `permissions` field of the canonical record.
    pub permissions: Vec<String>,
    /// `features` field of the canonical record: Android features, not
    /// `FeatureModel` entries.
    pub features: Vec<String>,
    /// `services` field of the canonical record.
    pub services: Vec<String>,
    /// `dependencies` field of the canonical record: Maven coordinates.
    pub dependencies: Vec<String>,
    /// `testFrameworks` field of the canonical record.
    pub test_frameworks: Vec<String>,
    /// `validationPlan` field of the canonical record.
    pub validation_plan: Option<String>,
    /// `rationale` field of the canonical record.
    pub rationale: String,
    /// `confidence` field of the canonical record, between 0 and 1.
    pub confidence: f32,
    /// `alternativesConsidered` field of the canonical record.
    pub alternatives_considered: Vec<TechnologyAlternative>,
    /// `lockedAt` field of the canonical record: empty while the plan is a
    /// proposal that no transaction has committed.
    pub locked_at: String,
    /// `lockedBy` field of the canonical record.
    pub locked_by: String,
}

/// A defect that makes a technology plan unusable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanDefect {
    /// `planId`, `projectId`, or `revision` is empty.
    MissingIdentity,
    /// `rationale` is empty: a plan must explain itself (schema §1.48).
    MissingRationale,
    /// The SDK levels are not ordered `minSdk <= targetSdk <= compileSdk`.
    SdkOrder,
    /// The package ID is not a reverse-domain name.
    InvalidPackageId,
    /// `confidence` is outside 0.0 ..= 1.0.
    ConfidenceOutOfRange,
    /// A native module has no NDK or CMake version.
    NativeModuleWithoutToolchain,
    /// The plan does not resolve to exactly one registered adapter (TA §73.11).
    NoAdapter,
    /// A build system is named but its versions are absent.
    MissingBuildVersions,
}

impl PlanDefect {
    /// A stable code for logs and typed errors.
    pub fn code(self) -> &'static str {
        match self {
            Self::MissingIdentity => "PLAN_IDENTITY_MISSING",
            Self::MissingRationale => "PLAN_RATIONALE_MISSING",
            Self::SdkOrder => "PLAN_SDK_ORDER_INVALID",
            Self::InvalidPackageId => "PLAN_PACKAGE_ID_INVALID",
            Self::ConfidenceOutOfRange => "PLAN_CONFIDENCE_OUT_OF_RANGE",
            Self::NativeModuleWithoutToolchain => "PLAN_NATIVE_MODULE_WITHOUT_TOOLCHAIN",
            Self::NoAdapter => "PLAN_NO_REGISTERED_ADAPTER",
            Self::MissingBuildVersions => "PLAN_BUILD_VERSIONS_MISSING",
        }
    }
}

impl AndroidTechnologyPlan {
    /// Validate the plan against schema §1.48 and the adapter rule of TA §73.11.
    pub fn validate(&self) -> Result<(), PlanDefect> {
        if self.plan_id.trim().is_empty()
            || self.project_id.trim().is_empty()
            || self.revision.trim().is_empty()
        {
            return Err(PlanDefect::MissingIdentity);
        }
        if self.rationale.trim().is_empty() {
            return Err(PlanDefect::MissingRationale);
        }
        if let Some(package_id) = &self.package_id
            && !is_reverse_domain(package_id)
        {
            return Err(PlanDefect::InvalidPackageId);
        }
        if let (Some(min), Some(target), Some(compile)) =
            (self.min_sdk, self.target_sdk, self.compile_sdk)
            && !(min <= target && target <= compile)
        {
            return Err(PlanDefect::SdkOrder);
        }
        if !(0.0..=1.0).contains(&self.confidence) {
            return Err(PlanDefect::ConfidenceOutOfRange);
        }
        if self.build_system.is_some()
            && (self.gradle_version.is_none() || self.agp_version.is_none())
        {
            return Err(PlanDefect::MissingBuildVersions);
        }
        if !self.native_modules.is_empty()
            && (self.ndk_version.is_none() || self.cmake_version.is_none())
        {
            return Err(PlanDefect::NativeModuleWithoutToolchain);
        }
        if self.adapter().is_none() {
            return Err(PlanDefect::NoAdapter);
        }
        Ok(())
    }

    /// The single registered adapter this plan runs on, if it is consistent.
    ///
    /// The JVM language of TA §73.10 is Kotlin *or* Java, so a valid Java plan
    /// resolves like a Kotlin one. A plan that selects both languages, or that
    /// carries a native module, belongs to the mixed family.
    pub fn adapter(&self) -> Option<AndroidTechnologyAdapter> {
        let kotlin = self.selected_languages.contains(&SelectedLanguage::Kotlin);
        let java = self.selected_languages.contains(&SelectedLanguage::Java);
        if !kotlin && !java {
            return None;
        }
        let ui_system = self.ui_system?;
        let native = !self.native_modules.is_empty();
        if native || (kotlin && java) {
            return Some(AndroidTechnologyAdapter::KotlinNativeMixed);
        }
        match ui_system {
            UiSystem::JetpackCompose => Some(AndroidTechnologyAdapter::ComposeKotlin),
            UiSystem::AndroidViews => Some(AndroidTechnologyAdapter::ViewsKotlin),
            UiSystem::Mixed => Some(AndroidTechnologyAdapter::ComposeViewInterop),
        }
    }

    /// The binding hash of the plan: evidence and the preflight report are
    /// bound to it, so an edited plan invalidates both (CLAUSE.PLATFORM.
    /// EVIDENCE_ENV_BINDING).
    pub fn fingerprint(&self) -> String {
        let languages: Vec<&str> = self
            .selected_languages
            .iter()
            .map(|language| language.as_str())
            .collect();
        let sdk = [
            self.compile_sdk.unwrap_or(0).to_string(),
            self.target_sdk.unwrap_or(0).to_string(),
            self.min_sdk.unwrap_or(0).to_string(),
        ];
        let mut parts: Vec<&str> = vec![
            &self.plan_id,
            &self.project_id,
            &self.revision,
            &self.rationale,
            self.package_id.as_deref().unwrap_or(""),
            &sdk[0],
            &sdk[1],
            &sdk[2],
        ];
        parts.extend(languages);
        parts.extend(self.dependencies.iter().map(String::as_str));
        parts.extend(self.permissions.iter().map(String::as_str));
        parts.extend(self.native_modules.iter().map(String::as_str));
        fnv1a_hex(&parts)
    }
}

/// A generated output of a project (TA §73.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GeneratedOutput {
    /// An APK.
    Apk,
    /// An AAB.
    Aab,
    /// An Android source project.
    AndroidSourceProject,
}

/// A deployment artifact of a project (TA §73.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeploymentArtifact {
    /// An APK.
    Apk,
    /// An AAB.
    Aab,
}

/// A defect of the project target invariant of technical architecture §73.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectTargetDefect {
    /// `targetPlatforms` is not exactly `["android"]`.
    TargetIsNotAndroidOnly,
    /// The project declares no generated output.
    NoGeneratedOutputs,
    /// A deployment artifact is not APK, or AAB that the packaging profile
    /// explicitly requires.
    DeploymentArtifactNotAllowed,
}

impl ProjectTargetDefect {
    /// A stable code for logs and typed errors.
    pub fn code(self) -> &'static str {
        match self {
            Self::TargetIsNotAndroidOnly => "PROJECT_TARGET_NOT_ANDROID_ONLY",
            Self::NoGeneratedOutputs => "PROJECT_GENERATED_OUTPUTS_MISSING",
            Self::DeploymentArtifactNotAllowed => "PROJECT_DEPLOYMENT_ARTIFACT_NOT_ALLOWED",
        }
    }
}

/// The machine-checked project invariant of technical architecture §73.2.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTargets {
    /// `Project.targetPlatforms`.
    pub target_platforms: Vec<String>,
    /// `Project.generatedOutputs`.
    pub generated_outputs: Vec<GeneratedOutput>,
    /// `Project.deploymentArtifacts`.
    pub deployment_artifacts: Vec<DeploymentArtifact>,
    /// Whether a `PackagingProfile` explicitly requires an AAB.
    pub packaging_requires_aab: bool,
}

impl ProjectTargets {
    /// A Windows-generated Android project that delivers an APK.
    pub fn android_apk() -> Self {
        Self {
            target_platforms: vec!["android".to_string()],
            generated_outputs: vec![GeneratedOutput::AndroidSourceProject, GeneratedOutput::Apk],
            deployment_artifacts: vec![DeploymentArtifact::Apk],
            packaging_requires_aab: false,
        }
    }

    /// Validate the invariant. A ZIP, Git bundle, or source archive is
    /// user-owned workspace access and cannot satisfy APK delivery (TA §73.2).
    pub fn validate(&self) -> Result<(), ProjectTargetDefect> {
        // The invariant is exact equality, `Project.targetPlatforms ==
        // ["android"]` (TA §73.2; schema §1.7), not a case-insensitive match.
        if self.target_platforms.len() != 1 || self.target_platforms[0] != "android" {
            return Err(ProjectTargetDefect::TargetIsNotAndroidOnly);
        }
        if self.generated_outputs.is_empty() {
            return Err(ProjectTargetDefect::NoGeneratedOutputs);
        }
        for artifact in &self.deployment_artifacts {
            match artifact {
                DeploymentArtifact::Apk => {}
                DeploymentArtifact::Aab if self.packaging_requires_aab => {}
                DeploymentArtifact::Aab => {
                    return Err(ProjectTargetDefect::DeploymentArtifactNotAllowed);
                }
            }
        }
        Ok(())
    }
}

/// The preflight areas of build spec §47.2. Every area is evaluated: a report
/// that omits one is not a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreflightArea {
    /// Provider authentication, protocol, capabilities, privacy policy.
    Provider,
    /// JDK, Gradle, AGP, Kotlin, SDK, build tools, platform tools, NDK/CMake.
    Toolchain,
    /// Writable scope, disk space, fingerprint, lockfiles, credentials.
    Workspace,
    /// The Nirman-managed local emulator: API level, ABI, ADB health.
    Device,
    /// Dependency availability, compatibility, vulnerabilities, licences.
    Dependencies,
    /// Permissions, manifest, background rules, accessibility, signing.
    Requirements,
    /// CPU, memory, disk, emulator memory, worker count.
    ResourceForecast,
}

impl PreflightArea {
    /// Every area a complete report evaluates, in the order of §47.2.
    pub const ALL: [PreflightArea; 7] = [
        Self::Provider,
        Self::Toolchain,
        Self::Workspace,
        Self::Device,
        Self::Dependencies,
        Self::Requirements,
        Self::ResourceForecast,
    ];

    /// The wire token of the report.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Provider => "provider",
            Self::Toolchain => "toolchain",
            Self::Workspace => "workspace",
            Self::Device => "device",
            Self::Dependencies => "dependencies",
            Self::Requirements => "requirements",
            Self::ResourceForecast => "resource_forecast",
        }
    }
}

/// The status of one preflight check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CheckStatus {
    /// The check passed on observed evidence.
    Pass,
    /// The check has a risk that does not stop the work.
    Warn,
    /// The check failed, so the affected work cannot proceed.
    Fail,
    /// A condition outside Nirman's control blocks the check.
    Blocked,
    /// The check has no observation yet, so it is not a pass.
    NotEvaluated,
}

impl CheckStatus {
    /// The wire token of the report.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Warn => "WARN",
            Self::Fail => "FAIL",
            Self::Blocked => "BLOCKED",
            Self::NotEvaluated => "NOT_EVALUATED",
        }
    }
}

/// The severity of one preflight check (BS §47.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckSeverity {
    /// Prevents the affected work when it fails.
    Blocking,
    /// May proceed with recorded rationale.
    Warning,
    /// Recorded only.
    Informational,
}

/// How likely the risk of one check is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RiskProbability {
    /// Low.
    Low,
    /// Medium.
    Medium,
    /// High.
    High,
}

/// One preflight check (schema §2.134).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightCheck {
    /// `area` field of the canonical record.
    pub area: PreflightArea,
    /// `status` field of the canonical record.
    pub status: CheckStatus,
    /// `severity` field of the canonical record.
    pub severity: CheckSeverity,
    /// `probability` field of the canonical record.
    pub probability: RiskProbability,
    /// `blocker` field of the canonical record: true when this check stops the
    /// affected work until it changes.
    pub blocker: bool,
    /// `evidence_ids` field of the canonical record.
    pub evidence_ids: Vec<String>,
    /// `mitigation` field of the canonical record.
    pub mitigation: String,
    /// `fallback` field of the canonical record.
    pub fallback: String,
    /// `autonomous_repair_allowed` field of the canonical record (BS §47.2):
    /// routine toolchain or cache repair may proceed under policy; a credential
    /// or a privilege may not.
    pub autonomous_repair_allowed: bool,
}

impl PreflightCheck {
    /// Whether this check stops the work it covers.
    pub fn blocks(&self) -> bool {
        self.blocker && matches!(self.status, CheckStatus::Fail | CheckStatus::Blocked)
    }
}

/// The overall status of a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OverallStatus {
    /// Every check passed.
    Pass,
    /// The work may proceed with recorded risk.
    Warn,
    /// At least one check blocks the work.
    Blocked,
}

/// A defect that makes a preflight report unusable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportDefect {
    /// `report_id` or `session_id` is empty.
    MissingIdentity,
    /// The plan or environment binding is empty.
    MissingBinding,
    /// An area has no check.
    MissingArea(PreflightArea),
    /// An area has more than one check.
    DuplicateArea(PreflightArea),
    /// `overall_status` disagrees with the checks.
    InconsistentOverallStatus,
}

impl ReportDefect {
    /// A stable code for logs and typed errors.
    pub fn code(self) -> &'static str {
        match self {
            Self::MissingIdentity => "REPORT_IDENTITY_MISSING",
            Self::MissingBinding => "REPORT_BINDING_MISSING",
            Self::MissingArea(_) => "REPORT_AREA_MISSING",
            Self::DuplicateArea(_) => "REPORT_AREA_DUPLICATE",
            Self::InconsistentOverallStatus => "REPORT_OVERALL_STATUS_INCONSISTENT",
        }
    }
}

/// `PreflightReport` (schema §2.134; owner TA §53.2; projected at BS §47.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightReport {
    /// `report_id` field of the canonical record.
    pub report_id: String,
    /// `session_id` field of the canonical record.
    pub session_id: String,
    /// `technology_plan_hash` field of the canonical record.
    pub technology_plan_hash: String,
    /// `environment_snapshot_id` field of the canonical record: the
    /// `EnvironmentCapabilityRecord.environment_fingerprint` the report
    /// evaluated (CLAUSE.PLATFORM.EVIDENCE_ENV_BINDING).
    pub environment_snapshot_id: String,
    /// `checks` field of the canonical record.
    pub checks: Vec<PreflightCheck>,
    /// `overall_status` field of the canonical record.
    pub overall_status: OverallStatus,
}

impl PreflightReport {
    /// The status the checks imply. No caller may choose the overall status: it
    /// is derived, so a report cannot talk up a blocked plan.
    pub fn derived_status(&self) -> OverallStatus {
        if self.checks.iter().any(PreflightCheck::blocks) {
            return OverallStatus::Blocked;
        }
        if self
            .checks
            .iter()
            .any(|check| check.status != CheckStatus::Pass)
        {
            return OverallStatus::Warn;
        }
        OverallStatus::Pass
    }

    /// Validate the report: every §47.2 area is evaluated exactly once and the
    /// overall status matches the checks.
    pub fn validate(&self) -> Result<(), ReportDefect> {
        if self.report_id.trim().is_empty() || self.session_id.trim().is_empty() {
            return Err(ReportDefect::MissingIdentity);
        }
        if self.technology_plan_hash.trim().is_empty()
            || self.environment_snapshot_id.trim().is_empty()
        {
            return Err(ReportDefect::MissingBinding);
        }
        for area in PreflightArea::ALL {
            let count = self
                .checks
                .iter()
                .filter(|check| check.area == area)
                .count();
            if count == 0 {
                return Err(ReportDefect::MissingArea(area));
            }
            if count > 1 {
                return Err(ReportDefect::DuplicateArea(area));
            }
        }
        if self.overall_status != self.derived_status() {
            return Err(ReportDefect::InconsistentOverallStatus);
        }
        Ok(())
    }

    /// The blocking checks, in report order.
    pub fn blockers(&self) -> Vec<&PreflightCheck> {
        self.checks.iter().filter(|check| check.blocks()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEATURE_ID: &str = "33333333-3333-4333-8333-333333333333";
    const REQUIREMENT_ID: &str = "44444444-4444-4444-8444-444444444444";

    fn feature(id: &str) -> FeatureModel {
        FeatureModel {
            feature_id: id.to_string(),
            name: format!("feature {id}"),
            description: String::new(),
            user_story: String::new(),
            dependencies: Vec::new(),
            mandatory: true,
            acceptance_tests: vec![format!("test {id}")],
            affected_screens: Vec::new(),
        }
    }

    fn contract() -> AndroidConstructionContract {
        AndroidConstructionContract {
            contract_id: "11111111-1111-4111-8111-111111111111".into(),
            project_id: "22222222-2222-4222-8222-222222222222".into(),
            revision: "rev-1".into(),
            display_name: "Notes".into(),
            package_id: "com.example.notes".into(),
            namespace: "com.example.notes".into(),
            version_code: 1,
            version_name: "1.0.0".into(),
            description: "A notes application".into(),
            branding_intent: None,
            privacy_classification: PrivacyClassification::Internal,
            original_request: "make a notes app".into(),
            screenshot_refs: Vec::new(),
            explicit_constraints: Vec::new(),
            requirement_ids: vec!["44444444-4444-4444-8444-444444444444".into()],
            assumptions: Vec::new(),
            unresolved_ambiguities: Vec::new(),
            features: vec![feature(FEATURE_ID)],
            screens: Vec::new(),
            data_model: None,
            integrations: Vec::new(),
            technology_plan_ref: "55555555-5555-4555-8555-555555555555".into(),
            validation_model: None,
            artifact_model: None,
            locked_at: "2026-12-10T00:00:00Z".into(),
            locked_by: "constraint-registry".into(),
        }
    }

    fn plan() -> AndroidTechnologyPlan {
        AndroidTechnologyPlan {
            plan_id: "plan-1".into(),
            project_id: "project-1".into(),
            revision: "plan-rev-1".into(),
            capability_profile_id: "cap-1".into(),
            requested_capabilities: vec!["CAP.ANDROID.GENERATE".into()],
            selected_languages: vec![SelectedLanguage::Kotlin],
            ui_system: Some(UiSystem::JetpackCompose),
            native_modules: Vec::new(),
            build_system: Some(BuildSystem::GradleKotlin),
            gradle_version: Some("8.7".into()),
            agp_version: Some("8.5.2".into()),
            kotlin_version: Some("2.0.21".into()),
            compile_sdk: Some(35),
            target_sdk: Some(35),
            min_sdk: Some(24),
            ndk_version: None,
            cmake_version: None,
            package_id: Some("com.example.notes".into()),
            version_code: Some(1),
            version_name: Some("1.0.0".into()),
            permissions: Vec::new(),
            features: Vec::new(),
            services: Vec::new(),
            dependencies: vec!["androidx.compose.material3:material3".into()],
            test_frameworks: vec!["junit".into()],
            validation_plan: None,
            rationale: "Compose default for reactive UI".into(),
            confidence: 1.0,
            alternatives_considered: Vec::new(),
            locked_at: String::new(),
            locked_by: String::new(),
        }
    }

    #[test]
    fn a_reverse_domain_name_needs_a_prefix_and_valid_labels() {
        assert!(is_reverse_domain("com.example.notes"));
        assert!(!is_reverse_domain("notes"));
        assert!(!is_reverse_domain("com..notes"));
        assert!(!is_reverse_domain("com.9notes"));
        assert!(!is_reverse_domain(".com.notes"));
    }

    #[test]
    fn the_admitted_contract_passes() {
        assert_eq!(contract().validate(), Ok(()));
    }

    #[test]
    fn a_construction_contract_refuses_an_undeclared_field() {
        let json = serde_json::to_value(contract()).expect("serializes");
        let back: AndroidConstructionContract =
            serde_json::from_value(json.clone()).expect("round-trips");
        assert_eq!(back, contract());
        let mut unknown = json;
        unknown["inventedField"] = serde_json::json!("x");
        assert!(serde_json::from_value::<AndroidConstructionContract>(unknown).is_err());
    }

    #[test]
    fn a_contract_without_a_lock_is_not_an_admitted_handoff() {
        let mut unsafe_contract = contract();
        unsafe_contract.locked_by.clear();
        assert_eq!(unsafe_contract.validate(), Err(ContractDefect::NotLocked));
        assert_eq!(ContractDefect::NotLocked.code(), "CONTRACT_NOT_LOCKED");
    }

    #[test]
    fn a_contract_rejects_an_invalid_package_id_and_a_zero_version_code() {
        let mut broken = contract();
        broken.package_id = "Notes".into();
        assert_eq!(broken.validate(), Err(ContractDefect::InvalidPackageId));
        let mut broken = contract();
        broken.version_code = 0;
        assert_eq!(broken.validate(), Err(ContractDefect::InvalidVersionCode));
    }

    #[test]
    fn a_mandatory_feature_needs_an_acceptance_test() {
        let mut broken = contract();
        broken.features[0].acceptance_tests.clear();
        assert_eq!(
            broken.validate(),
            Err(ContractDefect::FeatureWithoutAcceptanceTest)
        );
    }

    #[test]
    fn a_feature_cannot_depend_on_a_feature_the_contract_lacks() {
        let mut broken = contract();
        broken.features[0].dependencies = vec!["99999999-9999-4999-8999-999999999999".into()];
        assert_eq!(
            broken.validate(),
            Err(ContractDefect::FeatureWithUnknownDependency)
        );
    }

    #[test]
    fn a_feature_may_depend_on_a_feature_listed_later() {
        let later = "77777777-7777-4777-8777-777777777777";
        let mut ordered = contract();
        ordered.features[0].dependencies = vec![later.into()];
        ordered.features.push(feature(later));
        assert_eq!(ordered.validate(), Ok(()));
        assert_eq!(ordered.required_feature_order(), vec![later.to_string()]);
    }

    #[test]
    fn two_features_cannot_share_one_id() {
        let mut broken = contract();
        broken.features.push(feature(FEATURE_ID));
        assert_eq!(broken.validate(), Err(ContractDefect::DuplicateFeature));
    }

    #[test]
    fn a_feature_bearing_contract_needs_a_canonical_requirement() {
        let mut broken = contract();
        broken.requirement_ids.clear();
        assert_eq!(
            broken.validate(),
            Err(ContractDefect::NoCanonicalRequirement)
        );
    }

    #[test]
    fn the_plan_resolves_to_exactly_one_adapter() {
        assert_eq!(
            plan().adapter(),
            Some(AndroidTechnologyAdapter::ComposeKotlin)
        );
        assert_eq!(plan().validate(), Ok(()));
        let mut native = plan();
        native.native_modules = vec!["com.example:native".into()];
        assert_eq!(
            native.validate(),
            Err(PlanDefect::NativeModuleWithoutToolchain)
        );
        native.ndk_version = Some("26.1.10909125".into());
        native.cmake_version = Some("3.22.1".into());
        assert_eq!(native.validate(), Ok(()));
        assert_eq!(
            native.adapter(),
            Some(AndroidTechnologyAdapter::KotlinNativeMixed)
        );
    }

    #[test]
    fn a_plan_without_a_ui_system_has_no_adapter() {
        let mut broken = plan();
        broken.ui_system = None;
        assert_eq!(broken.validate(), Err(PlanDefect::NoAdapter));
    }

    #[test]
    fn the_plan_rejects_unordered_sdk_levels() {
        let mut broken = plan();
        broken.min_sdk = Some(36);
        assert_eq!(broken.validate(), Err(PlanDefect::SdkOrder));
    }

    #[test]
    fn the_plan_fingerprint_binds_the_resolved_stack() {
        let base = plan().fingerprint();
        assert_eq!(base.len(), 16);
        assert_eq!(base, plan().fingerprint());
        let mut changed = plan();
        changed.compile_sdk = Some(36);
        assert_ne!(base, changed.fingerprint());
        let mut changed = plan();
        changed
            .dependencies
            .push("androidx.room:room-runtime".into());
        assert_ne!(base, changed.fingerprint());
    }

    #[test]
    fn the_project_target_invariant_accepts_an_android_apk_project() {
        assert_eq!(ProjectTargets::android_apk().validate(), Ok(()));
    }

    #[test]
    fn the_project_target_invariant_rejects_a_non_android_or_zip_target() {
        let mut broken = ProjectTargets::android_apk();
        broken.target_platforms = vec!["macos".into()];
        assert_eq!(
            broken.validate(),
            Err(ProjectTargetDefect::TargetIsNotAndroidOnly)
        );
        let mut broken = ProjectTargets::android_apk();
        broken.target_platforms = vec!["android".into(), "ios".into()];
        assert_eq!(
            broken.validate(),
            Err(ProjectTargetDefect::TargetIsNotAndroidOnly)
        );
        // The invariant is exact equality, so a case variant is not "android".
        let mut broken = ProjectTargets::android_apk();
        broken.target_platforms = vec!["Android".into()];
        assert_eq!(
            broken.validate(),
            Err(ProjectTargetDefect::TargetIsNotAndroidOnly)
        );
        let mut broken = ProjectTargets::android_apk();
        broken.generated_outputs.clear();
        assert_eq!(
            broken.validate(),
            Err(ProjectTargetDefect::NoGeneratedOutputs)
        );
    }

    #[test]
    fn an_aab_deployment_needs_a_packaging_profile_that_requires_it() {
        let mut targets = ProjectTargets::android_apk();
        targets.deployment_artifacts = vec![DeploymentArtifact::Aab];
        assert_eq!(
            targets.validate(),
            Err(ProjectTargetDefect::DeploymentArtifactNotAllowed)
        );
        targets.packaging_requires_aab = true;
        assert_eq!(targets.validate(), Ok(()));
    }

    fn check(area: PreflightArea, status: CheckStatus) -> PreflightCheck {
        PreflightCheck {
            area,
            status,
            severity: CheckSeverity::Warning,
            probability: RiskProbability::Low,
            blocker: false,
            evidence_ids: Vec::new(),
            mitigation: String::new(),
            fallback: String::new(),
            autonomous_repair_allowed: false,
        }
    }

    fn report() -> PreflightReport {
        PreflightReport {
            report_id: "report-1".into(),
            session_id: "session-1".into(),
            technology_plan_hash: "0123456789abcdef".into(),
            environment_snapshot_id: "fedcba9876543210".into(),
            checks: PreflightArea::ALL
                .into_iter()
                .map(|area| check(area, CheckStatus::Pass))
                .collect(),
            overall_status: OverallStatus::Pass,
        }
    }

    #[test]
    fn a_report_evaluates_every_area_exactly_once() {
        assert_eq!(report().validate(), Ok(()));
        let mut missing = report();
        missing.checks.pop();
        assert_eq!(
            missing.validate(),
            Err(ReportDefect::MissingArea(PreflightArea::ResourceForecast))
        );
        let mut duplicate = report();
        duplicate
            .checks
            .push(check(PreflightArea::Provider, CheckStatus::Pass));
        assert_eq!(
            duplicate.validate(),
            Err(ReportDefect::DuplicateArea(PreflightArea::Provider))
        );
    }

    #[test]
    fn a_report_cannot_claim_a_pass_over_a_blocker_or_a_warning() {
        let mut blocked = report();
        blocked.checks[1] = PreflightCheck {
            blocker: true,
            severity: CheckSeverity::Blocking,
            ..check(PreflightArea::Toolchain, CheckStatus::Fail)
        };
        assert_eq!(
            blocked.validate(),
            Err(ReportDefect::InconsistentOverallStatus)
        );
        blocked.overall_status = OverallStatus::Blocked;
        assert_eq!(blocked.validate(), Ok(()));
        assert_eq!(blocked.blockers().len(), 1);

        let mut warned = report();
        warned.checks[3] = check(PreflightArea::Device, CheckStatus::Warn);
        assert_eq!(warned.derived_status(), OverallStatus::Warn);
        assert_eq!(
            warned.validate(),
            Err(ReportDefect::InconsistentOverallStatus)
        );
    }

    #[test]
    fn a_not_evaluated_area_can_never_make_a_report_pass() {
        let mut unmeasured = report();
        unmeasured.checks[2] = check(PreflightArea::Workspace, CheckStatus::NotEvaluated);
        assert_eq!(unmeasured.derived_status(), OverallStatus::Warn);
    }

    #[test]
    fn the_ui_system_tokens_are_the_canonical_schema_tokens() {
        for (system, token) in [
            (UiSystem::JetpackCompose, "jetpack_compose"),
            (UiSystem::AndroidViews, "android_views"),
            (UiSystem::Mixed, "mixed"),
        ] {
            let json = serde_json::to_string(&system).expect("serializes");
            assert_eq!(json, format!("\"{token}\""));
            let back: UiSystem = serde_json::from_str(&json).expect("deserializes");
            assert_eq!(back, system);
        }
        // The old concatenated spellings are not aliases.
        assert!(serde_json::from_str::<UiSystem>("\"jetpackcompose\"").is_err());
        assert!(serde_json::from_str::<UiSystem>("\"androidviews\"").is_err());
    }

    fn integration() -> IntegrationSpec {
        IntegrationSpec {
            integration_id: "66666666-6666-4666-8666-666666666666".into(),
            name: "Notes API".into(),
            kind: IntegrationKind::Api,
            endpoint_identity: Some("https://api.example.test".into()),
            auth_state: AuthState::Configured,
            credential_reference: Some("credential:notes-api".into()),
            request_schema_ref: Some("schema:notes-request".into()),
            response_schema_ref: Some("schema:notes-response".into()),
            error_schema_ref: Some("schema:notes-error".into()),
            offline_policy: Some("queue-and-retry".into()),
            retry_policy: Some("exponential-backoff".into()),
            timeout_policy: Some("30s".into()),
            idempotency_policy: Some("idempotency-key".into()),
            privacy_policy: Some("minimal-fields".into()),
            network_policy: Some("https-only".into()),
            functional_scenario_ids: vec!["scenario-1".into()],
        }
    }

    #[test]
    fn an_integration_spec_keeps_every_canonical_field_and_refuses_an_unknown_one() {
        let spec = integration();
        let json = serde_json::to_value(&spec).expect("serializes");
        for field in [
            "requestSchemaRef",
            "responseSchemaRef",
            "errorSchemaRef",
            "offlinePolicy",
            "retryPolicy",
            "timeoutPolicy",
            "idempotencyPolicy",
            "privacyPolicy",
            "networkPolicy",
            "functionalScenarioIds",
        ] {
            assert!(json.get(field).is_some(), "{field} was dropped: {json}");
        }
        let back: IntegrationSpec = serde_json::from_value(json.clone()).expect("round-trips");
        assert_eq!(back, spec);
        // A field the schema does not declare is refused, not silently kept.
        let mut unknown = json;
        unknown["inventedField"] = serde_json::json!("x");
        assert!(serde_json::from_value::<IntegrationSpec>(unknown).is_err());
    }

    #[test]
    fn a_java_views_plan_resolves_to_a_registered_adapter() {
        let mut java_views = plan();
        java_views.selected_languages = vec![SelectedLanguage::Java];
        java_views.ui_system = Some(UiSystem::AndroidViews);
        assert_eq!(
            java_views.adapter(),
            Some(AndroidTechnologyAdapter::ViewsKotlin),
            "Java is a JVM language of the native adapter family"
        );
        assert_eq!(java_views.validate(), Ok(()));
        // A plan with neither JVM language has no adapter.
        let mut neither = plan();
        neither.selected_languages = vec![SelectedLanguage::Cpp];
        assert_eq!(neither.adapter(), None);
    }

    #[test]
    fn the_adapter_ids_are_the_registered_families() {
        assert_eq!(
            AndroidTechnologyAdapter::ComposeKotlin.id(),
            "nirman.adapter.native"
        );
        assert_eq!(
            AndroidTechnologyAdapter::ViewsKotlin.id(),
            "nirman.adapter.native"
        );
        assert_eq!(
            AndroidTechnologyAdapter::KotlinNativeMixed.id(),
            "nirman.adapter.mixed"
        );
        for adapter in [
            AndroidTechnologyAdapter::ComposeKotlin,
            AndroidTechnologyAdapter::ViewsKotlin,
            AndroidTechnologyAdapter::ComposeViewInterop,
            AndroidTechnologyAdapter::KotlinNativeMixed,
        ] {
            assert!(
                adapter.id() == "nirman.adapter.native" || adapter.id() == "nirman.adapter.mixed",
                "{:?} is not a registered family",
                adapter
            );
        }
    }

    #[test]
    fn a_contract_identity_must_have_its_declared_shape() {
        let mut broken = contract();
        broken.contract_id = "contract-1".into();
        assert_eq!(
            broken.validate(),
            Err(ContractDefect::InvalidIdentityShape {
                field: "contractId"
            })
        );
        let mut broken = contract();
        broken.version_name = "one".into();
        assert_eq!(
            broken.validate(),
            Err(ContractDefect::InvalidIdentityShape {
                field: "versionName"
            })
        );
        let mut broken = contract();
        broken.features[0].feature_id = "f-1".into();
        assert_eq!(
            broken.validate(),
            Err(ContractDefect::InvalidIdentityShape { field: "featureId" })
        );
        assert!(is_uuid("11111111-1111-4111-8111-111111111111"));
        assert!(!is_uuid("11111111-1111-4111-8111"));
        assert!(is_semver("2.1.3-rc.1"));
        assert!(!is_semver("2.1"));
    }

    fn requirement(state: RequirementState, feature_ids: &[&str]) -> ConstructionRequirement {
        ConstructionRequirement {
            requirement_id: REQUIREMENT_ID.into(),
            project_id: "22222222-2222-4222-8222-222222222222".into(),
            contract_id: "11111111-1111-4111-8111-111111111111".into(),
            requirement_revision: 1,
            applicable_contract_revisions: vec!["rev-1".into()],
            statement: "A note is stored locally".into(),
            mandatory: true,
            origin_kind: RequirementOriginKind::Explicit,
            source_feature_ids: feature_ids.iter().map(|id| (*id).to_string()).collect(),
            source_message_ids: vec!["message-1".into()],
            source_evidence_ids: Vec::new(),
            parent_requirement_ids: Vec::new(),
            derivation_kinds: Vec::new(),
            acceptance_criteria: vec!["the note survives a restart".into()],
            admission_source_id: "admission-1".into(),
            admitted_by_authority: "ConstraintRegistry".into(),
            admitted_at: "2026-12-10T00:00:00Z".into(),
            state,
            supersedes: Vec::new(),
            superseded_by: Vec::new(),
            created_at: "2026-12-10T00:00:00Z".into(),
            updated_at: "2026-12-10T00:00:00Z".into(),
        }
    }

    #[test]
    fn a_mandatory_feature_must_map_to_an_active_bound_requirement() {
        let contract = contract();
        assert_eq!(
            contract.validate_with_requirements(&[requirement(
                RequirementState::Active,
                &[FEATURE_ID]
            )]),
            Ok(())
        );
        // A mandatory feature with no requirement is a contract defect.
        let uncovered = requirement(RequirementState::Active, &[]);
        assert_eq!(
            contract.validate_with_requirements(&[uncovered]),
            Err(ContractDefect::MandatoryFeatureWithoutRequirement)
        );
        // So is a feature whose only requirement is no longer ACTIVE.
        let superseded = requirement(RequirementState::Superseded, &[FEATURE_ID]);
        assert_eq!(
            contract.validate_with_requirements(&[superseded]),
            Err(ContractDefect::MandatoryFeatureWithoutRequirement)
        );
        // A listed requirement bound to another contract revision is unbound.
        let mut elsewhere = requirement(RequirementState::Active, &[FEATURE_ID]);
        elsewhere.applicable_contract_revisions = vec!["rev-2".into()];
        assert_eq!(
            contract.validate_with_requirements(&[elsewhere]),
            Err(ContractDefect::UnboundRequirement)
        );
    }

    #[test]
    fn a_construction_requirement_keeps_every_canonical_field() {
        let record = requirement(RequirementState::Active, &[FEATURE_ID]);
        let json = serde_json::to_value(&record).expect("serializes");
        for field in [
            "requirementId",
            "projectId",
            "contractId",
            "requirementRevision",
            "applicableContractRevisions",
            "statement",
            "mandatory",
            "originKind",
            "sourceFeatureIds",
            "sourceMessageIds",
            "sourceEvidenceIds",
            "parentRequirementIds",
            "derivationKinds",
            "acceptanceCriteria",
            "admissionSourceId",
            "admittedByAuthority",
            "admittedAt",
            "state",
            "supersedes",
            "supersededBy",
            "createdAt",
            "updatedAt",
        ] {
            assert!(json.get(field).is_some(), "{field} was dropped: {json}");
        }
        assert_eq!(json["originKind"], "EXPLICIT");
        assert_eq!(json["state"], "ACTIVE");
        let back: ConstructionRequirement =
            serde_json::from_value(json.clone()).expect("round-trips");
        assert_eq!(back, record);
        // A field the schema does not declare is refused, not silently kept.
        let mut unknown = json;
        unknown["inventedField"] = serde_json::json!("x");
        assert!(serde_json::from_value::<ConstructionRequirement>(unknown).is_err());
    }

    #[test]
    fn the_requirement_derivation_tokens_are_the_canonical_schema_tokens() {
        let mut derived = requirement(RequirementState::Superseded, &[FEATURE_ID]);
        derived.derivation_kinds = vec![
            RequirementDerivationKind::InferredCompanion,
            RequirementDerivationKind::Split,
            RequirementDerivationKind::Merge,
        ];
        let json = serde_json::to_value(&derived).expect("serializes");
        assert_eq!(
            json["derivationKinds"],
            serde_json::json!(["INFERRED_COMPANION", "SPLIT", "MERGE"])
        );
        assert_eq!(json["state"], "SUPERSEDED");
        let back: ConstructionRequirement = serde_json::from_value(json).expect("round-trips");
        assert_eq!(back, derived);
    }
}
