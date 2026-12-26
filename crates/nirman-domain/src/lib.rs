//! `nirman-domain` — the canonical schemas of technical architecture §36.1 as
//! Rust types.
//!
//! This crate owns identifiers, the closed enumeration sets of build spec
//! §5.7.2, and `CanonicalSchemaRegistry` metadata. It depends on no other
//! Nirman crate (TA §57.1).
//!
//! M0 scope: identifiers and the schema-metadata surface that later
//! milestones fill in. No lifecycle enum is defined here until its canonical
//! owner section has been transcribed, because a second definition of a
//! lifecycle set is a certification failure (AGENTS.md §15).

/// The name of this crate, for structured logging.
pub const CRATE: &str = "nirman-domain";

#[macro_use]
mod tokens;

pub mod attempt;
pub mod capability;
pub mod checkpoints;
pub mod completion;
pub mod construction;
pub mod coordination;
pub mod effects;
pub mod environment;
pub mod hooks;
pub mod host_lifecycle;
pub mod ids;
pub mod integration_doubles;
pub mod lifecycle;
pub mod provider;
pub mod status;
pub mod task_graph;
pub mod validation;

use std::fmt;

/// A canonical schema name and the section that owns it (ADR-220: each schema
/// has exactly one owning Build Spec or Technical Architecture section).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CanonicalSchema {
    /// Schema name as written in `nirman-schemas.md`.
    pub name: &'static str,
    /// The owning section, for example `"BS §26.14"`.
    pub owner_section: &'static str,
}

impl fmt::Display for CanonicalSchema {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

/// Registry entries implemented so far. Each entry is added only together with
/// the Rust type that realises it, so this list can never claim a schema whose
/// implementation does not exist.
pub const CANONICAL_SCHEMAS: &[CanonicalSchema] = &[
    CanonicalSchema {
        name: "AgentProposal",
        owner_section: "TA §58.3",
    },
    CanonicalSchema {
        name: "AndroidArtifactInspectionRecord",
        owner_section: "TA §74.3",
    },
    CanonicalSchema {
        name: "AndroidBuildObservation",
        owner_section: "TA §73.13",
    },
    CanonicalSchema {
        name: "AndroidCapabilityRegistry",
        owner_section: "TA §89.1",
    },
    CanonicalSchema {
        name: "AndroidConstructionContract",
        owner_section: "BS §80.5.3",
    },
    CanonicalSchema {
        name: "AndroidDeviceProfile",
        owner_section: "TA §10.2",
    },
    CanonicalSchema {
        name: "AndroidDiagnostic",
        owner_section: "TA §89.2",
    },
    CanonicalSchema {
        name: "AndroidLogEntry",
        owner_section: "TA §89.4",
    },
    CanonicalSchema {
        name: "AndroidTechnologyAdapterResolution",
        owner_section: "TA §73.10",
    },
    CanonicalSchema {
        name: "AndroidTechnologyPlan",
        owner_section: "BS §80.5.1",
    },
    CanonicalSchema {
        name: "ArtifactSet",
        owner_section: "TA §36.4",
    },
    CanonicalSchema {
        name: "AttentionReliabilityProfile",
        owner_section: "BS §53.11",
    },
    CanonicalSchema {
        name: "AwaitCondition",
        owner_section: "TA §58.11",
    },
    CanonicalSchema {
        name: "BackgroundContinuityRecord",
        owner_section: "BS §77.2",
    },
    CanonicalSchema {
        name: "BuildGateRecord",
        owner_section: "TA §84.1",
    },
    CanonicalSchema {
        name: "CertificateInspection",
        owner_section: "TA §36.5",
    },
    CanonicalSchema {
        name: "ChangeImpactReport",
        owner_section: "BS §83.1",
    },
    CanonicalSchema {
        name: "ChangeReportRecord",
        owner_section: "BS §83.1",
    },
    CanonicalSchema {
        name: "Checkpoint",
        owner_section: "BS §11.5",
    },
    CanonicalSchema {
        name: "ClarificationRecord",
        owner_section: "BS §69.11",
    },
    CanonicalSchema {
        name: "ConstructionRequirement",
        owner_section: "BS §42.1",
    },
    CanonicalSchema {
        name: "ContextPackage",
        owner_section: "BS §53.3",
    },
    CanonicalSchema {
        name: "ContinuityDimensions",
        owner_section: "BS §77.1",
    },
    CanonicalSchema {
        name: "ContractDouble",
        owner_section: "TA §74.1",
    },
    CanonicalSchema {
        name: "ContractDoubleScenario",
        owner_section: "TA §74.1",
    },
    CanonicalSchema {
        name: "Conversation",
        owner_section: "BS §82",
    },
    CanonicalSchema {
        name: "ConversationAttachment",
        owner_section: "BS §82",
    },
    CanonicalSchema {
        name: "ConversationDecision",
        owner_section: "BS §82",
    },
    CanonicalSchema {
        name: "ConversationDecisionIndex",
        owner_section: "TA §86.1",
    },
    CanonicalSchema {
        name: "ConversationMessage",
        owner_section: "TA §86.1",
    },
    CanonicalSchema {
        name: "ConversationRebaseRecord",
        owner_section: "TA §86.1",
    },
    CanonicalSchema {
        name: "ConversationRequirement",
        owner_section: "BS §82",
    },
    CanonicalSchema {
        name: "ConversationRequirementIndex",
        owner_section: "TA §86.1",
    },
    CanonicalSchema {
        name: "ConversationSuggestion",
        owner_section: "BS §82",
    },
    CanonicalSchema {
        name: "ConversationTaskLink",
        owner_section: "TA §86.1",
    },
    CanonicalSchema {
        name: "CoordinationStallRecord",
        owner_section: "TA §58.13",
    },
    CanonicalSchema {
        name: "CycleDecisionTrace",
        owner_section: "BS §80.4.6",
    },
    CanonicalSchema {
        name: "DeviceMatrixEntry",
        owner_section: "BS §59.2",
    },
    CanonicalSchema {
        name: "DeviceSession",
        owner_section: "TA §89.3",
    },
    CanonicalSchema {
        name: "E2EScenario",
        owner_section: "BS §56.2",
    },
    CanonicalSchema {
        name: "EnvironmentCapabilityRecord",
        owner_section: "BS §79.2",
    },
    CanonicalSchema {
        name: "EventSubscription",
        owner_section: "BS §76.3",
    },
    CanonicalSchema {
        name: "EvidenceDependency",
        owner_section: "TA §36.4",
    },
    CanonicalSchema {
        name: "EvidenceRecord",
        owner_section: "TA §23.3",
    },
    CanonicalSchema {
        name: "ExecutionEpoch",
        owner_section: "TA §58.14",
    },
    CanonicalSchema {
        name: "ExportVerificationRecord",
        owner_section: "TA §74.3",
    },
    CanonicalSchema {
        name: "ExternalEffectRecord",
        owner_section: "TA §36.4",
    },
    CanonicalSchema {
        name: "FeatureModel",
        owner_section: "BS §80.5.3",
    },
    CanonicalSchema {
        name: "FileCheckpoint",
        owner_section: "TA §18",
    },
    CanonicalSchema {
        name: "FixtureRecord",
        owner_section: "TA §89.1",
    },
    CanonicalSchema {
        name: "FrameNotice",
        owner_section: "TA §10.7",
    },
    CanonicalSchema {
        name: "FrameStamp",
        owner_section: "TA §10.7",
    },
    CanonicalSchema {
        name: "ImprovementProposal",
        owner_section: "TA §30.2",
    },
    CanonicalSchema {
        name: "InstallStatus",
        owner_section: "TA §89.4",
    },
    CanonicalSchema {
        name: "IntegrationSpec",
        owner_section: "BS §80.5.3",
    },
    CanonicalSchema {
        name: "JoinBarrierState",
        owner_section: "TA §58.5.1",
    },
    CanonicalSchema {
        name: "KnownExclusion",
        owner_section: "TA §89.1",
    },
    CanonicalSchema {
        name: "LaunchSession",
        owner_section: "TA §10.7",
    },
    CanonicalSchema {
        name: "LoopHeartbeat",
        owner_section: "BS §29.4",
    },
    CanonicalSchema {
        name: "MemoryRecord",
        owner_section: "TA §59.5",
    },
    CanonicalSchema {
        name: "ModelEvent",
        owner_section: "TA §24.4",
    },
    CanonicalSchema {
        name: "ModelRequest",
        owner_section: "TA §24.4",
    },
    CanonicalSchema {
        name: "PackagingProfile",
        owner_section: "BS §5.7.3",
    },
    CanonicalSchema {
        name: "PreflightReport",
        owner_section: "TA §53.2",
    },
    CanonicalSchema {
        name: "PremiseInvalidationRecord",
        owner_section: "TA §58.12",
    },
    CanonicalSchema {
        name: "PreviewProjection",
        owner_section: "BS §71.1",
    },
    CanonicalSchema {
        name: "PreviewProjectionReducer",
        owner_section: "BS §71.1",
    },
    CanonicalSchema {
        name: "PreviewRequest",
        owner_section: "TA §73.3",
    },
    CanonicalSchema {
        name: "PreviewSyncEvent",
        owner_section: "BS §71.1",
    },
    CanonicalSchema {
        name: "PreviewSyncEvidenceRecord",
        owner_section: "BS §71.1",
    },
    CanonicalSchema {
        name: "Project",
        owner_section: "BS §11.1",
    },
    CanonicalSchema {
        name: "ProviderProfile",
        owner_section: "BS §80.5.5",
    },
    CanonicalSchema {
        name: "ProviderRequestAttempt",
        owner_section: "TA §24.6",
    },
    CanonicalSchema {
        name: "ProviderRequestProvenance",
        owner_section: "TA §24.4",
    },
    CanonicalSchema {
        name: "ReasoningArtifact",
        owner_section: "BS §66.2",
    },
    CanonicalSchema {
        name: "ReasoningCapabilityProfile",
        owner_section: "BS §80.5.5",
    },
    CanonicalSchema {
        name: "ReasoningSettings",
        owner_section: "TA §24.4",
    },
    CanonicalSchema {
        name: "RecoveryAttempt",
        owner_section: "TA §18",
    },
    CanonicalSchema {
        name: "ReloadStatus",
        owner_section: "TA §89.4",
    },
    CanonicalSchema {
        name: "RequestSettings",
        owner_section: "BS §80.5.5",
    },
    CanonicalSchema {
        name: "RetryPolicy",
        owner_section: "BS §80.5.5",
    },
    CanonicalSchema {
        name: "ScenarioDivergence",
        owner_section: "TA §65.4",
    },
    CanonicalSchema {
        name: "ScenarioStep",
        owner_section: "TA §62.2",
    },
    CanonicalSchema {
        name: "SigningConfig",
        owner_section: "TA §89.5",
    },
    CanonicalSchema {
        name: "SigningIdentityBinding",
        owner_section: "BS §5.7.9",
    },
    CanonicalSchema {
        name: "SigningOperation",
        owner_section: "TA §36.5",
    },
    CanonicalSchema {
        name: "SkillAdmission",
        owner_section: "TA §19.1",
    },
    CanonicalSchema {
        name: "SkillInvocationRecord",
        owner_section: "TA §19.1",
    },
    CanonicalSchema {
        name: "SkillPackage",
        owner_section: "BS §23.11",
    },
    CanonicalSchema {
        name: "SupervisorConnection",
        owner_section: "TA §57.3",
    },
    CanonicalSchema {
        name: "TaskCheckpoint",
        owner_section: "TA §18",
    },
    CanonicalSchema {
        name: "TaskGraph",
        owner_section: "BS §80.5.4",
    },
    CanonicalSchema {
        name: "TaskNode",
        owner_section: "BS §80.5.4",
    },
    CanonicalSchema {
        name: "TaskPhase",
        owner_section: "BS §80.5.4",
    },
    CanonicalSchema {
        name: "TaskRevision",
        owner_section: "TA §45.3",
    },
    CanonicalSchema {
        name: "TechnologyComposition",
        owner_section: "TA §89.1",
    },
    CanonicalSchema {
        name: "ToolchainLock",
        owner_section: "TA §89.1",
    },
    CanonicalSchema {
        name: "ToolchainProvisioningManifest",
        owner_section: "TA §49.4",
    },
    CanonicalSchema {
        name: "ToolchainProvisioningRecord",
        owner_section: "TA §49.4",
    },
    CanonicalSchema {
        name: "UIErrorEnvelope",
        owner_section: "BS §76.2",
    },
    CanonicalSchema {
        name: "UIResponseEnvelope",
        owner_section: "BS §76.2",
    },
    CanonicalSchema {
        name: "UsageRecord",
        owner_section: "TA §36.4",
    },
    CanonicalSchema {
        name: "ValidationEnvironment",
        owner_section: "BS §79.8",
    },
    CanonicalSchema {
        name: "ValidationPlan",
        owner_section: "TA §58.9",
    },
    CanonicalSchema {
        name: "VerificationRun",
        owner_section: "TA §64.5",
    },
    CanonicalSchema {
        name: "WorkerAssignment",
        owner_section: "BS §80.5.4",
    },
    CanonicalSchema {
        name: "WorkerConnection",
        owner_section: "TA §57.11",
    },
    CanonicalSchema {
        name: "WorkerLease",
        owner_section: "TA §27.4",
    },
    CanonicalSchema {
        name: "WorkspaceLease",
        owner_section: "BS §52.8",
    },
];

// Canonical schema records transcribed from `nirman-schemas.md` under their
// owner sections (ADR-220). Field-list types only: behaviour belongs to the
// authority that owns each record.

/// Canonical `AndroidCapabilityRegistry` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AndroidCapabilityRegistry {
    /// `compositions` field of the canonical record.
    pub compositions: Vec<String>,
    /// `deviceMatrix` field of the canonical record.
    pub device_matrix: String,
    /// `fixtures` field of the canonical record.
    pub fixtures: Vec<String>,
    /// `knownExclusions` field of the canonical record.
    pub known_exclusions: Vec<String>,
    /// `registryId` field of the canonical record.
    pub registry_id: String,
    /// `schemaVersion` field of the canonical record.
    pub schema_version: u32,
    /// `toolchainLocks` field of the canonical record.
    pub toolchain_locks: Vec<ToolchainLock>,
}

/// Canonical `TechnologyComposition` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TechnologyComposition {
    /// `buildPlugins` field of the canonical record.
    pub build_plugins: Vec<String>,
    /// `compositionId` field of the canonical record.
    pub composition_id: String,
    /// `deviceApis` field of the canonical record.
    pub device_apis: Vec<String>,
    /// `language` field of the canonical record.
    pub language: String,
    /// `mixedArchitecture` field of the canonical record.
    pub mixed_architecture: String,
    /// `nativeModules` field of the canonical record.
    pub native_modules: Vec<String>,
    /// `runtimeLayer` field of the canonical record.
    pub runtime_layer: String,
    /// `uiFramework` field of the canonical record.
    pub ui_framework: String,
}

/// Canonical `ToolchainLock` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToolchainLock {
    /// `compatibleRange` field of the canonical record.
    pub compatible_range: String,
    /// `component` field of the canonical record.
    pub component: String,
    /// `lockedVersion` field of the canonical record.
    pub locked_version: String,
}

/// Canonical `DeviceMatrixEntry` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeviceMatrixEntry {
    /// `abi` field of the canonical record.
    pub abi: String,
    /// `apiLevel` field of the canonical record.
    pub api_level: u32,
    /// `availability` field of the canonical record.
    pub availability: String,
    /// `density` field of the canonical record.
    pub density: String,
    /// `deviceId` field of the canonical record.
    pub device_id: String,
    /// `formFactor` field of the canonical record.
    pub form_factor: String,
    /// `kind` field of the canonical record.
    pub kind: String,
    /// `role` field of the canonical record.
    pub role: String,
    /// `screenSize` field of the canonical record.
    pub screen_size: String,
}

/// Canonical `FixtureRecord` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FixtureRecord {
    /// `compositionId` field of the canonical record.
    pub composition_id: String,
    /// `evidenceStatus` field of the canonical record.
    pub evidence_status: String,
    /// `fixtureId` field of the canonical record.
    pub fixture_id: String,
    /// `lastVerifiedAtEpochSeconds` field of the canonical record.
    pub last_verified_at_epoch_seconds: u64,
}

/// Canonical `KnownExclusion` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KnownExclusion {
    /// `description` field of the canonical record.
    pub description: String,
    /// `exclusionId` field of the canonical record.
    pub exclusion_id: String,
    /// `rationale` field of the canonical record.
    pub rationale: String,
}

/// Canonical `AndroidDiagnostic` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AndroidDiagnostic {
    /// `detectedAtEpochSeconds` field of the canonical record.
    pub detected_at_epoch_seconds: u64,
    /// `diagnosticId` field of the canonical record.
    pub diagnostic_id: String,
    /// `kind` field of the canonical record.
    pub kind: String,
    /// `message` field of the canonical record.
    pub message: String,
    /// `remediation` field of the canonical record.
    pub remediation: String,
    /// `schemaVersion` field of the canonical record.
    pub schema_version: u32,
    /// `status` field of the canonical record.
    pub status: Vec<String>,
}

/// Canonical `DeviceSession` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeviceSession {
    /// `apiLevel` field of the canonical record.
    pub api_level: u32,
    /// `connectionState` field of the canonical record.
    pub connection_state: String,
    /// `deviceId` field of the canonical record.
    pub device_id: String,
    /// `formFactor` field of the canonical record.
    pub form_factor: String,
    /// `isEmulator` field of the canonical record.
    pub is_emulator: bool,
}

/// Canonical `AndroidLogEntry` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AndroidLogEntry {
    /// `entryId` field of the canonical record.
    pub entry_id: String,
    /// `level` field of the canonical record.
    pub level: String,
    /// `message` field of the canonical record.
    pub message: String,
    /// `recordedAtEpochSeconds` field of the canonical record.
    pub recorded_at_epoch_seconds: u64,
    /// `schemaVersion` field of the canonical record.
    pub schema_version: u32,
    /// `tag` field of the canonical record.
    pub tag: String,
}

/// Canonical `InstallStatus` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstallStatus {
    /// `deviceId` field of the canonical record.
    pub device_id: String,
    /// `errorMessage` field of the canonical record.
    pub error_message: String,
    /// `installedAtEpochSeconds` field of the canonical record.
    pub installed_at_epoch_seconds: u64,
    /// `packageName` field of the canonical record.
    pub package_name: String,
    /// `schemaVersion` field of the canonical record.
    pub schema_version: u32,
    /// `state` field of the canonical record.
    pub state: String,
}

/// Canonical `ReloadStatus` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReloadStatus {
    /// `deviceId` field of the canonical record.
    pub device_id: String,
    /// `errorMessage` field of the canonical record.
    pub error_message: String,
    /// `reloadedAtEpochSeconds` field of the canonical record.
    pub reloaded_at_epoch_seconds: u64,
    /// `schemaVersion` field of the canonical record.
    pub schema_version: u32,
    /// `state` field of the canonical record.
    pub state: String,
}

/// Canonical `PackagingProfile` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PackagingProfile {
    /// `buildVariant` field of the canonical record.
    pub build_variant: String,
    /// `profileId` field of the canonical record.
    pub profile_id: String,
    /// `reproducibilityPolicy` field of the canonical record.
    pub reproducibility_policy: String,
    /// `requiredArtifacts` field of the canonical record.
    pub required_artifacts: Vec<String>,
    /// `requiredEvidenceKinds` field of the canonical record.
    pub required_evidence_kinds: Vec<String>,
    /// `requiredInstallabilityChecks` field of the canonical record.
    pub required_installability_checks: Vec<String>,
    /// `signingPolicy` field of the canonical record.
    pub signing_policy: String,
}

/// Canonical `ExportVerificationRecord` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExportVerificationRecord {
    /// `artifactId` field of the canonical record.
    pub artifact_id: String,
    /// `artifactKind` field of the canonical record.
    pub artifact_kind: String,
    /// `byteCount` field of the canonical record.
    pub byte_count: u32,
    /// `checkpointId` field of the canonical record.
    pub checkpoint_id: String,
    /// `deploymentDelivery` field of the canonical record.
    pub deployment_delivery: String,
    /// `destinationFileIdentity` field of the canonical record.
    pub destination_file_identity: String,
    /// `destinationHash` field of the canonical record.
    pub destination_hash: String,
    /// `destinationKind` field of the canonical record.
    pub destination_kind: String,
    /// `destinationPathReference` field of the canonical record.
    pub destination_path_reference: String,
    /// `evidenceId` field of the canonical record.
    pub evidence_id: String,
    /// `exportId` field of the canonical record.
    pub export_id: String,
    /// `exportOperationState` field of the canonical record.
    pub export_operation_state: String,
    /// `failureEvidenceId` field of the canonical record.
    pub failure_evidence_id: String,
    /// `idempotencyKey` field of the canonical record.
    pub idempotency_key: String,
    /// `packagingProfileId` field of the canonical record.
    pub packaging_profile_id: String,
    /// `policyDecisionId` field of the canonical record.
    pub policy_decision_id: String,
    /// `postCopyCheck` field of the canonical record.
    pub post_copy_check: String,
    /// `promotionDecisionId` field of the canonical record.
    pub promotion_decision_id: String,
    /// `reconciliationReference` field of the canonical record.
    pub reconciliation_reference: String,
    /// `requestFingerprint` field of the canonical record.
    pub request_fingerprint: String,
    /// `signingIdentityBindingId` field of the canonical record.
    pub signing_identity_binding_id: String,
    /// `sourceArtifactHash` field of the canonical record.
    pub source_artifact_hash: String,
    /// `sourceFileIdentity` field of the canonical record.
    pub source_file_identity: String,
    /// `sourcePathReference` field of the canonical record.
    pub source_path_reference: String,
    /// `sourceRevision` field of the canonical record.
    pub source_revision: String,
    /// `validationDecisionId` field of the canonical record.
    pub validation_decision_id: String,
    /// `verifiedAt` field of the canonical record.
    pub verified_at: String,
}

/// Canonical `SigningConfig` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SigningConfig {
    /// `configId` field of the canonical record.
    pub config_id: String,
    /// `keyAlias` field of the canonical record.
    pub key_alias: Vec<String>,
    /// `keyPasswordReference` field of the canonical record.
    pub key_password_reference: String,
    /// `keystorePasswordReference` field of the canonical record.
    pub keystore_password_reference: String,
    /// `keystoreReference` field of the canonical record.
    pub keystore_reference: String,
    /// `signingScheme` field of the canonical record.
    pub signing_scheme: String,
}
