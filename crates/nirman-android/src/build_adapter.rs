//! `AndroidBuildAdapter` — the build execution contract of TA §73.13 and
//! `nirman-schemas.md` §2.69, and its Gradle implementation.
//!
//! The adapter is the sole execution surface for build, artifact inspection,
//! signing, and export (TA §73.10). It is an execution contract, not an
//! authority: it does not authorize a build, does not decide that an artifact
//! may be promoted, and does not decide that an export may happen. Signing and
//! export each require a policy decision reference the policy authority already
//! issued; the adapter checks the reference and refuses without one
//! (`SigningPolicyViolationError`, `ExportError`), and never issues a decision
//! itself.
//!
//! Every build runs through [`crate::build::GradleBuildExecutor`], so the
//! workspace boundary, argument validation, redaction, and process-tree
//! termination rules of TA §49 are inherited rather than re-implemented.
//!
//! # What this module does not own
//!
//! `BuildOutcome`, `BuildDiagnostic`, and `ProcessRunner` belong to
//! [`crate::build`]; archive inspection belongs to [`crate::artifact`]; the
//! `SigningConfig` record belongs to `nirman-domain` (TA §89.5). The adapter
//! composes them and records the observation of TA §73.13's
//! `AndroidBuildObservation` (`nirman-schemas.md` §2.70).

use std::fmt;
use std::path::{Path, PathBuf};

use nirman_domain::SigningConfig;
use nirman_policy::PolicyOutcome;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::artifact::{AndroidArchiveKind, ArchiveInspection, inspect_archive};
use crate::build::{
    ArtifactKind, BuildDiagnostic, BuildOutcome, GradleBuildExecutor, ProcessRunner,
};

/// The Gradle tasks an artifact-producing variant needs, in execution order.
///
/// The plan is data, so the command set of an adapter identity is auditable and
/// a change to it changes the identity.
pub const GRADLE_BUILD_TASKS: [&str; 1] = ["assemble"];

/// The artifact kind one `artifactRules` entry governs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ArtifactRuleKind {
    /// An installable APK.
    Apk,
    /// An Android App Bundle.
    Aab,
}

impl ArtifactRuleKind {
    /// The schema token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Apk => "APK",
            Self::Aab => "AAB",
        }
    }

    /// The [`ArtifactKind`] the build scanner reports for this rule.
    #[must_use]
    pub const fn build_kind(self) -> ArtifactKind {
        match self {
            Self::Apk => ArtifactKind::Apk,
            Self::Aab => ArtifactKind::Aab,
        }
    }
}

/// One entry of `AndroidBuildAdapter.artifactRules`: which artifact kinds the
/// build must produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactRule {
    /// The artifact kind.
    pub kind: ArtifactRuleKind,
    /// Whether a build that does not produce it is a defective build.
    pub required: bool,
}

/// Why a build-adapter identity record is not usable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildAdapterDefect {
    /// `adapterId` is empty.
    EmptyAdapterId,
    /// `adapterVersion` is empty.
    EmptyAdapterVersion,
    /// `technologyPlanHash` is empty.
    EmptyTechnologyPlanHash,
    /// `toolchainLockId` is empty.
    EmptyToolchainLockId,
    /// `buildVariant` is empty.
    EmptyBuildVariant,
    /// `environmentFingerprint` is empty.
    EmptyEnvironmentFingerprint,
    /// `commandPlan` is empty.
    EmptyCommandPlan,
    /// A command-plan task is not a plain Gradle task path.
    InvalidCommand(String),
    /// No artifact rule is declared.
    NoArtifactRules,
    /// `workingDirectory` is not a directory inside the adapter's workspace.
    WorkingDirectoryOutsideWorkspace {
        /// The declared directory.
        working_directory: String,
        /// The workspace it must stay inside.
        workspace: String,
    },
}

impl BuildAdapterDefect {
    /// A stable code for logs and typed errors.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::EmptyAdapterId => "BUILD_ADAPTER_ID_EMPTY",
            Self::EmptyAdapterVersion => "BUILD_ADAPTER_VERSION_EMPTY",
            Self::EmptyTechnologyPlanHash => "BUILD_ADAPTER_PLAN_HASH_EMPTY",
            Self::EmptyToolchainLockId => "BUILD_ADAPTER_TOOLCHAIN_LOCK_EMPTY",
            Self::EmptyBuildVariant => "BUILD_ADAPTER_VARIANT_EMPTY",
            Self::EmptyEnvironmentFingerprint => "BUILD_ADAPTER_ENVIRONMENT_EMPTY",
            Self::EmptyCommandPlan => "BUILD_ADAPTER_COMMAND_PLAN_EMPTY",
            Self::InvalidCommand(_) => "BUILD_ADAPTER_COMMAND_INVALID",
            Self::NoArtifactRules => "BUILD_ADAPTER_NO_ARTIFACT_RULE",
            Self::WorkingDirectoryOutsideWorkspace { .. } => {
                "BUILD_ADAPTER_WORKING_DIRECTORY_OUTSIDE"
            }
        }
    }
}

impl fmt::Display for BuildAdapterDefect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyAdapterId => formatter.write_str("the adapter id is empty"),
            Self::EmptyAdapterVersion => formatter.write_str("the adapter version is empty"),
            Self::EmptyTechnologyPlanHash => {
                formatter.write_str("the technology plan hash is empty")
            }
            Self::EmptyToolchainLockId => formatter.write_str("the toolchain lock id is empty"),
            Self::EmptyBuildVariant => formatter.write_str("the build variant is empty"),
            Self::EmptyEnvironmentFingerprint => {
                formatter.write_str("the environment fingerprint is empty")
            }
            Self::EmptyCommandPlan => formatter.write_str("the command plan is empty"),
            Self::InvalidCommand(command) => {
                write!(formatter, "{command:?} is not a plain Gradle task path")
            }
            Self::NoArtifactRules => formatter.write_str("the adapter declares no artifact rule"),
            Self::WorkingDirectoryOutsideWorkspace {
                working_directory,
                workspace,
            } => write!(
                formatter,
                "working directory {working_directory:?} is not inside the workspace {workspace:?}"
            ),
        }
    }
}

/// The adapter identity record of `nirman-schemas.md` §2.69.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidBuildAdapterRecord {
    /// `adapterId` of the record.
    pub adapter_id: String,
    /// `adapterVersion` of the record.
    pub adapter_version: String,
    /// `technologyPlanHash` the adapter is locked to.
    pub technology_plan_hash: String,
    /// `toolchainLockId` the adapter runs under.
    pub toolchain_lock_id: String,
    /// `buildVariant`, for example `debug`.
    pub build_variant: String,
    /// `workingDirectory`, relative to the workspace root.
    pub working_directory: String,
    /// `environmentFingerprint` the adapter is bound to.
    pub environment_fingerprint: String,
    /// `commandPlan`: the Gradle tasks a build runs, in order.
    pub command_plan: Vec<String>,
    /// `artifactRules`: which artifacts the build must produce.
    pub artifact_rules: Vec<ArtifactRule>,
}

impl AndroidBuildAdapterRecord {
    /// The record for the Gradle lane of TA §73.13.
    #[must_use]
    pub fn gradle(
        adapter_id: impl Into<String>,
        adapter_version: impl Into<String>,
        technology_plan_hash: impl Into<String>,
        toolchain_lock_id: impl Into<String>,
        build_variant: impl Into<String>,
        working_directory: impl Into<String>,
        environment_fingerprint: impl Into<String>,
    ) -> Self {
        let variant = build_variant.into();
        let upper = variant.to_uppercase();
        Self {
            adapter_id: adapter_id.into(),
            adapter_version: adapter_version.into(),
            technology_plan_hash: technology_plan_hash.into(),
            toolchain_lock_id: toolchain_lock_id.into(),
            command_plan: vec![format!("assemble{upper}")],
            build_variant: variant,
            working_directory: working_directory.into(),
            environment_fingerprint: environment_fingerprint.into(),
            artifact_rules: vec![ArtifactRule {
                kind: ArtifactRuleKind::Apk,
                required: true,
            }],
        }
    }

    /// Validates the record against the workspace the adapter will run in.
    ///
    /// # Errors
    ///
    /// Returns the first defect found.
    pub fn validate(&self, workspace: &Path) -> Result<(), BuildAdapterDefect> {
        for (value, defect) in [
            (&self.adapter_id, BuildAdapterDefect::EmptyAdapterId),
            (
                &self.adapter_version,
                BuildAdapterDefect::EmptyAdapterVersion,
            ),
            (
                &self.technology_plan_hash,
                BuildAdapterDefect::EmptyTechnologyPlanHash,
            ),
            (
                &self.toolchain_lock_id,
                BuildAdapterDefect::EmptyToolchainLockId,
            ),
            (&self.build_variant, BuildAdapterDefect::EmptyBuildVariant),
            (
                &self.environment_fingerprint,
                BuildAdapterDefect::EmptyEnvironmentFingerprint,
            ),
        ] {
            if value.trim().is_empty() {
                return Err(defect);
            }
        }
        if self.command_plan.is_empty() {
            return Err(BuildAdapterDefect::EmptyCommandPlan);
        }
        for command in &self.command_plan {
            let valid = !command.is_empty()
                && command.chars().all(|character| {
                    character.is_ascii_alphanumeric() || ":_-".contains(character)
                });
            if !valid {
                return Err(BuildAdapterDefect::InvalidCommand(command.clone()));
            }
        }
        if self.artifact_rules.is_empty() {
            return Err(BuildAdapterDefect::NoArtifactRules);
        }
        let canonical_workspace = std::fs::canonicalize(workspace).map_err(|_| {
            BuildAdapterDefect::WorkingDirectoryOutsideWorkspace {
                working_directory: self.working_directory.clone(),
                workspace: workspace.display().to_string(),
            }
        })?;
        let resolved = canonical_workspace.join(&self.working_directory);
        let canonical = std::fs::canonicalize(&resolved).map_err(|_| {
            BuildAdapterDefect::WorkingDirectoryOutsideWorkspace {
                working_directory: self.working_directory.clone(),
                workspace: canonical_workspace.display().to_string(),
            }
        })?;
        if !canonical.starts_with(&canonical_workspace) {
            return Err(BuildAdapterDefect::WorkingDirectoryOutsideWorkspace {
                working_directory: self.working_directory.clone(),
                workspace: canonical_workspace.display().to_string(),
            });
        }
        Ok(())
    }

    /// The identity digest of the record: two adapters with the same inputs
    /// have the same identity, and any change to the plan, toolchain, variant,
    /// command plan, or artifact rules changes it.
    #[must_use]
    pub fn identity_digest(&self) -> String {
        let mut facts: Vec<&str> = vec![
            &self.adapter_id,
            &self.adapter_version,
            &self.technology_plan_hash,
            &self.toolchain_lock_id,
            &self.build_variant,
            &self.working_directory,
            &self.environment_fingerprint,
        ];
        facts.extend(self.command_plan.iter().map(String::as_str));
        for rule in &self.artifact_rules {
            facts.push(rule.kind.as_str());
            facts.push(if rule.required {
                "required"
            } else {
                "optional"
            });
        }
        crate::roots::hex(&Sha256::digest(facts.join("\u{1f}").as_bytes()))
    }
}

/// The `AndroidBuildObservation` record of `nirman-schemas.md` §2.70, as the
/// `build` operation returns it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidBuildObservation {
    /// `buildId` of the observation.
    pub build_id: String,
    /// `sourceRevisionId` the build ran against.
    pub source_revision_id: String,
    /// `toolchainLockId` the build ran under.
    pub toolchain_lock_id: String,
    /// `adapterId` that produced it.
    pub adapter_id: String,
    /// `adapterVersion` that produced it.
    pub adapter_version: String,
    /// `environmentFingerprint` the build ran against.
    pub environment_fingerprint: String,
    /// `exitCode`, when the process produced one.
    pub exit_code: Option<i32>,
    /// `artifactIds` the build produced, sorted.
    pub artifact_ids: Vec<String>,
    /// `artifactFingerprints` of those artifacts, in `artifactIds` order.
    pub artifact_fingerprints: Vec<String>,
    /// `diagnostics` parsed from the build output.
    pub diagnostics: Vec<BuildDiagnostic>,
    /// `logs`: the diagnostic summary, with credential-shaped values redacted.
    pub logs: String,
    /// `reproducibilityStatus` of the inputs.
    pub reproducibility_status: String,
    /// `capturedAt`, in epoch milliseconds.
    pub captured_at: u64,
}

/// The signing state of an artifact, read from the archive itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SigningState {
    /// No signature block and no v1 signature files.
    Unsigned,
    /// Only a v1 (`META-INF/*.SF` with a key file) signature is present.
    V1,
    /// Only an APK Signing Block (v2/v3) is present.
    V2,
    /// Both are present.
    V1AndV2,
}

impl SigningState {
    /// The schema token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unsigned => "UNSIGNED",
            Self::V1 => "V1",
            Self::V2 => "V2",
            Self::V1AndV2 => "V1_AND_V2",
        }
    }
}

/// The result of inspecting one artifact (schema §2.69 `inspectArtifact`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactInspectionResult {
    /// The artifact identity.
    pub artifact_id: String,
    /// The SHA-256 of the artifact bytes.
    pub fingerprint: String,
    /// The size in bytes.
    pub size_bytes: u64,
    /// The signing state read from the archive.
    pub signing_state: SigningState,
    /// The manifest summary: entries, dex files, ABIs, native libraries.
    pub manifest_summary: String,
}

/// The policy decision that authorizes signing or export.
///
/// The adapter never issues this decision; it refuses a missing, `ASK`, or
/// `DENY` outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyAuthorization {
    /// The `policyDecisionId` of the decision.
    pub decision_id: String,
    /// The outcome the policy authority reached.
    pub outcome: PolicyOutcome,
}

impl PolicyAuthorization {
    /// A decision record. The adapter records it; it does not evaluate it.
    #[must_use]
    pub fn new(decision_id: impl Into<String>, outcome: PolicyOutcome) -> Self {
        Self {
            decision_id: decision_id.into(),
            outcome,
        }
    }

    fn is_allowed(&self) -> bool {
        self.outcome == PolicyOutcome::Allow && !self.decision_id.trim().is_empty()
    }
}

/// Where the signing tooling and keystore are, by reference.
///
/// Passwords are environment-variable *names* the credential authority filled;
/// the adapter never holds, logs, or passes a password value in an argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SigningMaterial {
    /// The `apksigner` executable of the provisioned build-tools.
    pub apksigner: PathBuf,
    /// The keystore file the `SigningConfig` references.
    pub keystore: PathBuf,
    /// The environment variable holding the keystore password.
    pub keystore_password_env: String,
    /// The environment variable holding the key password.
    pub key_password_env: String,
}

/// The result of signing one package (schema §2.69 `sign`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SigningResult {
    /// The identity of the signing operation.
    pub signing_id: String,
    /// The SHA-256 fingerprint of the signing certificate.
    pub certificate_fingerprint: String,
    /// The signature scheme `apksigner` reported.
    pub signing_scheme: String,
    /// The fingerprint of the signed artifact.
    pub artifact_fingerprint: String,
}

/// Where an export goes (`nirman-schemas.md` §2.74 `destinationKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExportDestinationKind {
    /// A local Windows filesystem path the user chose.
    LocalWindowsFilesystem,
    /// A user-approved source location outside the workspace.
    UserApprovedSourceLocation,
}

impl ExportDestinationKind {
    /// The schema token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LocalWindowsFilesystem => "LOCAL_WINDOWS_FILESYSTEM",
            Self::UserApprovedSourceLocation => "USER_APPROVED_SOURCE_LOCATION",
        }
    }
}

/// One export destination (schema §2.69 `ExportDestination`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportDestination {
    /// The destination kind.
    pub kind: ExportDestinationKind,
    /// The destination file path.
    pub path: PathBuf,
}

impl ExportDestination {
    /// A local filesystem destination.
    #[must_use]
    pub fn local(path: impl Into<PathBuf>) -> Self {
        Self {
            kind: ExportDestinationKind::LocalWindowsFilesystem,
            path: path.into(),
        }
    }
}

/// The result of one export (schema §2.69 `export`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    /// The identity of the export operation.
    pub export_id: String,
    /// The path the artifact was written to.
    pub destination_path: String,
    /// How many bytes were written.
    pub byte_count: u64,
    /// The SHA-256 of the copied bytes, which equals the source fingerprint.
    pub content_hash: String,
    /// The reference a later reconciliation compares against.
    pub reconciliation_reference: String,
}

/// The `AndroidBuildAdapter` error set of schema §2.69.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BuildAdapterErrorKind {
    /// `BuildError`.
    Build,
    /// `ToolchainError`.
    Toolchain,
    /// `BuildTimeoutError`.
    BuildTimeout,
    /// `ArtifactInspectionError`.
    ArtifactInspection,
    /// `ArtifactNotFoundError`.
    ArtifactNotFound,
    /// `SigningError`.
    Signing,
    /// `SigningPolicyViolationError`.
    SigningPolicyViolation,
    /// `ExportError`.
    Export,
    /// `ExportTimeoutError`.
    ExportTimeout,
    /// `DestinationUnavailableError`.
    DestinationUnavailable,
}

impl BuildAdapterErrorKind {
    /// The error name the schema declares.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Build => "BuildError",
            Self::Toolchain => "ToolchainError",
            Self::BuildTimeout => "BuildTimeoutError",
            Self::ArtifactInspection => "ArtifactInspectionError",
            Self::ArtifactNotFound => "ArtifactNotFoundError",
            Self::Signing => "SigningError",
            Self::SigningPolicyViolation => "SigningPolicyViolationError",
            Self::Export => "ExportError",
            Self::ExportTimeout => "ExportTimeoutError",
            Self::DestinationUnavailable => "DestinationUnavailableError",
        }
    }
}

/// One build-adapter failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildAdapterError {
    /// The declared error kind.
    pub kind: BuildAdapterErrorKind,
    /// What was observed.
    pub message: String,
}

impl BuildAdapterError {
    /// Build an error of `kind`.
    #[must_use]
    pub fn new(kind: BuildAdapterErrorKind, message: impl Into<String>) -> Self {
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

impl fmt::Display for BuildAdapterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.kind.as_str(), self.message)
    }
}

impl std::error::Error for BuildAdapterError {}

/// The build execution contract of TA §73.13.
pub trait AndroidBuildAdapter {
    /// The adapter identity record of schema §2.69.
    fn record(&self) -> &AndroidBuildAdapterRecord;

    /// Runs the locked command plan and records the observation.
    ///
    /// # Errors
    ///
    /// `BuildError` when Gradle fails, `ToolchainError` when the toolchain is
    /// unavailable, and `BuildTimeoutError` when the build times out.
    fn build(&mut self) -> Result<AndroidBuildObservation, BuildAdapterError>;

    /// Inspects one artifact the last build produced.
    ///
    /// # Errors
    ///
    /// `ArtifactNotFoundError` when the identity is unknown, and
    /// `ArtifactInspectionError` when the archive cannot be read.
    fn inspect_artifact(
        &mut self,
        artifact_id: &str,
    ) -> Result<ArtifactInspectionResult, BuildAdapterError>;

    /// Signs one package.
    ///
    /// # Errors
    ///
    /// `SigningPolicyViolationError` without an `ALLOW` authorization, and
    /// `SigningError` when `apksigner` fails.
    fn sign(
        &mut self,
        package_id: &str,
        signing_config: &SigningConfig,
    ) -> Result<SigningResult, BuildAdapterError>;

    /// Exports one artifact to `destination`.
    ///
    /// # Errors
    ///
    /// `ArtifactNotFoundError` for an unknown identity,
    /// `DestinationUnavailableError` when the destination cannot be written,
    /// and `ExportError` when the copy does not verify.
    fn export(
        &mut self,
        artifact_id: &str,
        destination: &ExportDestination,
    ) -> Result<ExportResult, BuildAdapterError>;
}

/// One artifact the adapter knows, with the absolute path it resolves to.
#[derive(Debug, Clone, PartialEq, Eq)]
struct KnownArtifact {
    id: String,
    kind: ArtifactKind,
    path: PathBuf,
    fingerprint: String,
    size_bytes: u64,
}

/// The Gradle build adapter of TA §73.13.
///
/// The executor is supplied, so the adapter inherits the workspace boundary and
/// process rules of [`crate::build`] and can be exercised with a scripted
/// runner.
pub struct GradleAndroidBuildAdapter<R> {
    executor: GradleBuildExecutor<R>,
    record: AndroidBuildAdapterRecord,
    source_revision_id: String,
    captured_at: u64,
    build_sequence: u64,
    signing_authorization: Option<PolicyAuthorization>,
    signing_material: Option<SigningMaterial>,
    export_authorization: Option<PolicyAuthorization>,
    artifacts: Vec<KnownArtifact>,
    last_observation: Option<AndroidBuildObservation>,
}

impl<R: ProcessRunner> GradleAndroidBuildAdapter<R> {
    /// Bind the adapter to an executor, an identity record, the source revision
    /// the build is attributed to, and an observation timestamp.
    ///
    /// # Errors
    ///
    /// [`BuildAdapterDefect`] when the record does not validate against the
    /// executor's workspace.
    pub fn new(
        executor: GradleBuildExecutor<R>,
        record: AndroidBuildAdapterRecord,
        source_revision_id: impl Into<String>,
        captured_at: u64,
    ) -> Result<Self, BuildAdapterDefect> {
        record.validate(executor.workspace())?;
        let source_revision_id = source_revision_id.into();
        if source_revision_id.trim().is_empty() {
            return Err(BuildAdapterDefect::EmptyEnvironmentFingerprint);
        }
        Ok(Self {
            executor,
            record,
            source_revision_id,
            captured_at,
            build_sequence: 0,
            signing_authorization: None,
            signing_material: None,
            export_authorization: None,
            artifacts: Vec::new(),
            last_observation: None,
        })
    }

    /// Attach the `ALLOW` decision the policy authority issued for signing and
    /// the material the credential authority resolved.
    #[must_use]
    pub fn with_signing(
        mut self,
        authorization: PolicyAuthorization,
        material: SigningMaterial,
    ) -> Self {
        self.signing_authorization = Some(authorization);
        self.signing_material = Some(material);
        self
    }

    /// Attach the policy decision for an export to a user-approved location.
    #[must_use]
    pub fn with_export_authorization(mut self, authorization: PolicyAuthorization) -> Self {
        self.export_authorization = Some(authorization);
        self
    }

    /// The last observation, when a build ran.
    #[must_use]
    pub fn last_observation(&self) -> Option<&AndroidBuildObservation> {
        self.last_observation.as_ref()
    }

    /// The workspace the adapter builds in.
    #[must_use]
    pub fn workspace(&self) -> &Path {
        self.executor.workspace()
    }

    fn artifact(&self, artifact_id: &str) -> Result<&KnownArtifact, BuildAdapterError> {
        self.artifacts
            .iter()
            .find(|artifact| artifact.id == artifact_id)
            .ok_or_else(|| {
                BuildAdapterError::new(
                    BuildAdapterErrorKind::ArtifactNotFound,
                    format!("no artifact {artifact_id:?} was produced by the locked build"),
                )
            })
    }

    /// Reads one artifact, refusing a path that escaped the workspace.
    fn read_artifact(
        workspace: &Path,
        path: &Path,
        kind: BuildAdapterErrorKind,
    ) -> Result<Vec<u8>, BuildAdapterError> {
        let canonical = std::fs::canonicalize(path).map_err(|error| {
            BuildAdapterError::new(kind, format!("cannot resolve {}: {error}", path.display()))
        })?;
        if !canonical.starts_with(workspace) {
            return Err(BuildAdapterError::new(
                kind,
                format!("{} resolves outside the workspace", path.display()),
            ));
        }
        std::fs::read(&canonical).map_err(|error| {
            BuildAdapterError::new(
                kind,
                format!("cannot read {}: {error}", canonical.display()),
            )
        })
    }

    fn required_kinds(&self) -> Vec<ArtifactRuleKind> {
        self.record
            .artifact_rules
            .iter()
            .filter(|rule| rule.required)
            .map(|rule| rule.kind)
            .collect()
    }
}

impl<R: ProcessRunner> AndroidBuildAdapter for GradleAndroidBuildAdapter<R> {
    fn record(&self) -> &AndroidBuildAdapterRecord {
        &self.record
    }

    fn build(&mut self) -> Result<AndroidBuildObservation, BuildAdapterError> {
        let tasks: Vec<&str> = self
            .record
            .command_plan
            .iter()
            .map(String::as_str)
            .collect();
        let outcome: BuildOutcome = self.executor.execute(&tasks).map_err(|error| {
            BuildAdapterError::new(BuildAdapterErrorKind::Toolchain, error.code())
        })?;
        self.build_sequence += 1;
        let build_id = format!("build-{:04}", self.build_sequence);
        let workspace = self.executor.workspace().to_path_buf();

        self.artifacts.clear();
        let mut artifact_ids: Vec<String> = Vec::new();
        let mut artifact_fingerprints: Vec<String> = Vec::new();
        if outcome.succeeded() {
            let required = self.required_kinds();
            let mut produced: Vec<ArtifactRuleKind> = Vec::new();
            for artifact in &outcome.artifacts {
                let rule = self
                    .record
                    .artifact_rules
                    .iter()
                    .find(|rule| rule.kind.build_kind() == artifact.kind);
                if rule.is_none() {
                    continue;
                }
                let path = workspace.join(&artifact.relative_path);
                let bytes = Self::read_artifact(
                    &workspace,
                    &path,
                    BuildAdapterErrorKind::ArtifactInspection,
                )?;
                let fingerprint = crate::roots::hex(&Sha256::digest(&bytes));
                let id = format!("{build_id}:{}", artifact.relative_path);
                produced.push(rule.map(|rule| rule.kind).unwrap_or(ArtifactRuleKind::Apk));
                self.artifacts.push(KnownArtifact {
                    id: id.clone(),
                    kind: artifact.kind,
                    path,
                    fingerprint: fingerprint.clone(),
                    size_bytes: artifact.size_bytes,
                });
                artifact_ids.push(id);
                artifact_fingerprints.push(fingerprint);
            }
            for kind in required {
                if !produced.contains(&kind) {
                    return Err(BuildAdapterError::new(
                        BuildAdapterErrorKind::Build,
                        format!(
                            "the build reported success but produced no {} artifact, which the adapter's artifact rules require",
                            kind.as_str()
                        ),
                    ));
                }
            }
        }

        let logs = outcome
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let reproducibility_status = if outcome.succeeded() {
            "LOCKED_INPUTS"
        } else {
            "NOT_ESTABLISHED"
        };
        let observation = AndroidBuildObservation {
            build_id: build_id.clone(),
            source_revision_id: self.source_revision_id.clone(),
            toolchain_lock_id: self.record.toolchain_lock_id.clone(),
            adapter_id: self.record.adapter_id.clone(),
            adapter_version: self.record.adapter_version.clone(),
            environment_fingerprint: self.record.environment_fingerprint.clone(),
            exit_code: outcome.exit_code,
            artifact_ids,
            artifact_fingerprints,
            diagnostics: outcome.diagnostics,
            logs: logs.clone(),
            reproducibility_status: reproducibility_status.to_owned(),
            captured_at: self.captured_at,
        };
        self.last_observation = Some(observation.clone());
        match outcome.classification {
            crate::build::BuildClassification::Success => Ok(observation),
            crate::build::BuildClassification::Timeout => Err(BuildAdapterError::new(
                BuildAdapterErrorKind::BuildTimeout,
                format!("the build did not finish inside the configured timeout: {logs}"),
            )),
            crate::build::BuildClassification::UnavailableToolchain => Err(BuildAdapterError::new(
                BuildAdapterErrorKind::Toolchain,
                format!("the toolchain is unavailable: {logs}"),
            )),
            other => Err(BuildAdapterError::new(
                BuildAdapterErrorKind::Build,
                format!("the build did not succeed ({}) : {logs}", other.as_str()),
            )),
        }
    }

    fn inspect_artifact(
        &mut self,
        artifact_id: &str,
    ) -> Result<ArtifactInspectionResult, BuildAdapterError> {
        let artifact = self.artifact(artifact_id)?.clone();
        let workspace = self.executor.workspace().to_path_buf();
        let bytes = Self::read_artifact(
            &workspace,
            &artifact.path,
            BuildAdapterErrorKind::ArtifactInspection,
        )?;
        let archive_kind = match artifact.kind {
            ArtifactKind::Aab => AndroidArchiveKind::Aab,
            ArtifactKind::Apk | ArtifactKind::Aar => AndroidArchiveKind::Apk,
        };
        let inspection: ArchiveInspection =
            inspect_archive(archive_kind, &bytes, &[]).map_err(|defect| {
                BuildAdapterError::new(
                    BuildAdapterErrorKind::ArtifactInspection,
                    format!("{}: {}", defect.code(), defect.detail()),
                )
            })?;
        let signing_state = signing_state(&bytes);
        let manifest_summary = format!(
            "entries={}, dex={}, abis=[{}], nativeLibraries={}, manifest={}",
            inspection.entries,
            inspection.dex_entries.len(),
            inspection.abis.join(","),
            inspection.native_libraries.len(),
            if inspection.manifest_present {
                "present"
            } else {
                "missing"
            }
        );
        Ok(ArtifactInspectionResult {
            artifact_id: artifact.id,
            fingerprint: artifact.fingerprint,
            size_bytes: artifact.size_bytes,
            signing_state,
            manifest_summary,
        })
    }

    fn sign(
        &mut self,
        package_id: &str,
        signing_config: &SigningConfig,
    ) -> Result<SigningResult, BuildAdapterError> {
        if package_id.trim().is_empty() {
            return Err(BuildAdapterError::new(
                BuildAdapterErrorKind::Signing,
                "the package id is empty",
            ));
        }
        let authorization = self
            .signing_authorization
            .as_ref()
            .filter(|authorization| authorization.is_allowed());
        let material = self.signing_material.clone();
        let (Some(authorization), Some(material)) = (authorization, material) else {
            return Err(BuildAdapterError::new(
                BuildAdapterErrorKind::SigningPolicyViolation,
                "signing requires an ALLOW policy decision and resolved credential references; \
                 an adapter never issues that decision",
            ));
        };
        if !signing_config.signing_scheme.eq_ignore_ascii_case("v1")
            && !signing_config.signing_scheme.eq_ignore_ascii_case("v2")
            && !signing_config.signing_scheme.eq_ignore_ascii_case("v3")
            && !signing_config.signing_scheme.eq_ignore_ascii_case("v1+v2")
        {
            return Err(BuildAdapterError::new(
                BuildAdapterErrorKind::Signing,
                format!(
                    "{:?} is not a signature scheme apksigner can produce",
                    signing_config.signing_scheme
                ),
            ));
        }
        let artifact = self
            .artifacts
            .iter()
            .find(|artifact| artifact.kind == ArtifactKind::Apk)
            .cloned()
            .ok_or_else(|| {
                BuildAdapterError::new(
                    BuildAdapterErrorKind::ArtifactNotFound,
                    "no APK was produced by the locked build, so there is nothing to sign",
                )
            })?;
        let mut request = crate::build::ProcessRequest::new(
            material.apksigner.clone(),
            self.executor.workspace().to_path_buf(),
        );
        request.args = vec![
            "sign".to_owned(),
            "--ks".to_owned(),
            material.keystore.display().to_string(),
            "--ks-key-alias".to_owned(),
            signing_config.key_alias.join(","),
            "--ks-pass".to_owned(),
            format!("env:{}", material.keystore_password_env),
            "--key-pass".to_owned(),
            format!("env:{}", material.key_password_env),
            artifact.path.display().to_string(),
        ];
        let output = self.executor.runner().run(&request).map_err(|error| {
            BuildAdapterError::new(BuildAdapterErrorKind::Signing, error.code())
        })?;
        if !output.succeeded() {
            return Err(BuildAdapterError::new(
                BuildAdapterErrorKind::Signing,
                format!("apksigner sign failed: {}", first_line(&output.combined())),
            ));
        }
        let verify = crate::build::ProcessRequest {
            args: vec![
                "verify".to_owned(),
                "--print-certs".to_owned(),
                artifact.path.display().to_string(),
            ],
            ..crate::build::ProcessRequest::new(
                material.apksigner.clone(),
                self.executor.workspace().to_path_buf(),
            )
        };
        let verified = self.executor.runner().run(&verify).map_err(|error| {
            BuildAdapterError::new(BuildAdapterErrorKind::Signing, error.code())
        })?;
        if !verified.succeeded() {
            return Err(BuildAdapterError::new(
                BuildAdapterErrorKind::Signing,
                format!(
                    "apksigner verify failed: {}",
                    first_line(&verified.combined())
                ),
            ));
        }
        let certificate_fingerprint = verified
            .stdout
            .lines()
            .find_map(|line| line.split("SHA-256 digest:").nth(1))
            .map(|digest| digest.trim().to_owned())
            .ok_or_else(|| {
                BuildAdapterError::new(
                    BuildAdapterErrorKind::Signing,
                    "apksigner verify reported no certificate SHA-256 digest",
                )
            })?;
        let signed_bytes = Self::read_artifact(
            self.executor.workspace(),
            &artifact.path,
            BuildAdapterErrorKind::Signing,
        )?;
        self.build_sequence += 1;
        Ok(SigningResult {
            signing_id: format!(
                "signing-{:04}-{}",
                self.build_sequence, authorization.decision_id
            ),
            certificate_fingerprint,
            signing_scheme: signing_config.signing_scheme.to_ascii_uppercase(),
            artifact_fingerprint: crate::roots::hex(&Sha256::digest(&signed_bytes)),
        })
    }

    fn export(
        &mut self,
        artifact_id: &str,
        destination: &ExportDestination,
    ) -> Result<ExportResult, BuildAdapterError> {
        let artifact = self.artifact(artifact_id)?.clone();
        if destination.kind == ExportDestinationKind::UserApprovedSourceLocation
            && !self
                .export_authorization
                .as_ref()
                .is_some_and(PolicyAuthorization::is_allowed)
        {
            return Err(BuildAdapterError::new(
                BuildAdapterErrorKind::Export,
                "an export outside the local filesystem requires an ALLOW policy decision the adapter cannot issue",
            ));
        }
        if destination.path.as_os_str().is_empty() {
            return Err(BuildAdapterError::new(
                BuildAdapterErrorKind::DestinationUnavailable,
                "the export destination names no path",
            ));
        }
        let parent = destination.path.parent().ok_or_else(|| {
            BuildAdapterError::new(
                BuildAdapterErrorKind::DestinationUnavailable,
                format!(
                    "the destination {} has no parent directory",
                    destination.path.display()
                ),
            )
        })?;
        if !parent.is_dir() {
            return Err(BuildAdapterError::new(
                BuildAdapterErrorKind::DestinationUnavailable,
                format!(
                    "the destination directory {} does not exist",
                    parent.display()
                ),
            ));
        }
        let source = Self::read_artifact(
            self.executor.workspace(),
            &artifact.path,
            BuildAdapterErrorKind::Export,
        )?;
        std::fs::write(&destination.path, &source).map_err(|error| {
            BuildAdapterError::new(
                BuildAdapterErrorKind::DestinationUnavailable,
                format!("cannot write {}: {error}", destination.path.display()),
            )
        })?;
        let copied = std::fs::read(&destination.path).map_err(|error| {
            BuildAdapterError::new(
                BuildAdapterErrorKind::Export,
                format!("cannot read back {}: {error}", destination.path.display()),
            )
        })?;
        let content_hash = crate::roots::hex(&Sha256::digest(&copied));
        let source_hash = crate::roots::hex(&Sha256::digest(&source));
        if content_hash != source_hash {
            return Err(BuildAdapterError::new(
                BuildAdapterErrorKind::Export,
                format!(
                    "the copied artifact does not match the source: {content_hash} != {source_hash}"
                ),
            ));
        }
        self.build_sequence += 1;
        let export_id = format!("export-{:04}", self.build_sequence);
        Ok(ExportResult {
            reconciliation_reference: format!(
                "{}:{}:{}",
                artifact.id,
                destination.kind.as_str(),
                content_hash
            ),
            export_id,
            destination_path: destination.path.display().to_string(),
            byte_count: u64::try_from(copied.len()).unwrap_or(u64::MAX),
            content_hash,
        })
    }
}

/// Reads the signing state of an APK from its entries and signature block.
///
/// A v1 signature is the `META-INF/` signature triplet (`MANIFEST.MF` with an
/// `.RSA`, `.DSA`, or `.EC` block); a v2/v3 signature is the `APK Sig Block 42`
/// magic the signing block ends with. Nothing is verified cryptographically
/// here: the state is what the archive declares, and the signing authority
/// decides what it proves.
#[must_use]
pub fn signing_state(bytes: &[u8]) -> SigningState {
    let mut v1 = false;
    if let Ok(mut archive) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) {
        let mut has_manifest = false;
        let mut has_block = false;
        for index in 0..archive.len() {
            let Ok(entry) = archive.by_index(index) else {
                continue;
            };
            let name = entry.name().replace('\\', "/").to_ascii_uppercase();
            if !name.starts_with("META-INF/") || name[9..].contains('/') {
                continue;
            }
            if name.ends_with("MANIFEST.MF") {
                has_manifest = true;
            } else if name.ends_with(".RSA") || name.ends_with(".DSA") || name.ends_with(".EC") {
                has_block = true;
            }
        }
        v1 = has_manifest && has_block;
    }
    let v2 = bytes
        .windows(APK_SIGNING_BLOCK_MAGIC.len())
        .any(|window| window == APK_SIGNING_BLOCK_MAGIC);
    match (v1, v2) {
        (true, true) => SigningState::V1AndV2,
        (true, false) => SigningState::V1,
        (false, true) => SigningState::V2,
        (false, false) => SigningState::Unsigned,
    }
}

/// The magic the APK Signing Block ends with.
const APK_SIGNING_BLOCK_MAGIC: &[u8] = b"APK Sig Block 42";

fn first_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
        .to_owned()
}
