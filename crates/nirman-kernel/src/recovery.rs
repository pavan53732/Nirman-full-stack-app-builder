//! Graduated recovery ladder (M26; TA §28.1–§28.3; BS §27.7, §27.10, §28.2,
//! §80.4.1; SCHEMAS §2.14; ADR-225, ADR-226).
//!
//! This module holds the kernel-side recovery state machines:
//!
//! - [`FailureFingerprint`] normalizes a failure so repeated causes collapse
//!   and a new cause does not (TA §28.2).
//! - [`StrategyFingerprint`] records the authoritative strategy dimensions and
//!   decides whether a new attempt is materially different from an exhausted
//!   one (TA §28.1).
//! - [`RecoveryLevel`] is the canonical ten-level ladder, with the
//!   applicability preconditions of BS §80.4.1.
//! - [`RecoveryLadder`] ascends levels in numeric order, records executed,
//!   skipped, and not-reached levels, and emits backtracking, delegation,
//!   branching, or escalation proposals.
//! - [`AndroidRuntimeSubLadder`] is the Android runtime sub-ladder of BS §28.2:
//!   rung selection from the failure family, per-rung fingerprint exhaustion,
//!   and the build-family skip.
//! - [`ProgressMeasurement`] measures verified progress (TA §28.3).
//! - [`RepairOscillationDetector`] detects cyclic patch regressions and forces
//!   level 4 (TA §58.1.1).
//!
//! Nothing here holds authority. The ladder proposes; `RecoveryAuthority`
//! decides and the control plane commits the durable `RecoveryAttempt`
//! (SCHEMAS §2.14; TA §18). No ladder step terminates a goal on its own:
//! level 8 records `USER_REQUIRED`, level 9 records `BLOCKED`, and only the
//! five goal-level terminal conditions of BS §27.10 end a goal. Token,
//! request, monetary, reasoning, or elapsed-time usage never pauses, throttles,
//! degrades, or ends valid work (ADR-218; ADR-226).

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

/// A stable 64-bit fingerprint digest.
///
/// The digest is FNV-1a over the canonical form of a fingerprint. It is a
/// deterministic identity, not a cryptographic hash: it exists so two
/// fingerprints can be compared and recorded without carrying their prose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FingerprintDigest(u64);

impl FingerprintDigest {
    /// Digest one canonical string.
    pub fn of(canonical: &str) -> Self {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in canonical.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        Self(hash)
    }

    /// The raw digest value.
    pub const fn as_u64(self) -> u64 {
        self.0
    }

    /// The lower-case hexadecimal form recorded in the ledger.
    pub fn to_hex(self) -> String {
        format!("{:016x}", self.0)
    }
}

impl fmt::Display for FingerprintDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

/// The failure family of a fingerprint.
///
/// The five runtime families enter the Android runtime sub-ladder; the four
/// build families skip it (BS §28.2). The remaining families are classified
/// so that a fingerprint always names one family, but they select neither
/// branch of the sub-ladder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FailureFamily {
    /// Install failure of the artifact on the running device.
    Install,
    /// Launch failure of the installed application.
    Launch,
    /// Application-not-responding failure.
    Anr,
    /// Emulator session failure.
    Emulator,
    /// ADB transport or command failure.
    Adb,
    /// Kotlin/Java compilation failure.
    Compile,
    /// Android resource linkage failure.
    Resource,
    /// Dependency resolution failure.
    Dependency,
    /// APK/AAB signing failure.
    Signing,
    /// AI provider request failure.
    Provider,
    /// Network transport failure.
    Network,
    /// A temporary lock on a file, database, or process.
    TransientLock,
    /// Any other failure.
    Other,
}

impl FailureFamily {
    /// Every family, in declaration order.
    pub const ALL: [Self; 13] = [
        Self::Install,
        Self::Launch,
        Self::Anr,
        Self::Emulator,
        Self::Adb,
        Self::Compile,
        Self::Resource,
        Self::Dependency,
        Self::Signing,
        Self::Provider,
        Self::Network,
        Self::TransientLock,
        Self::Other,
    ];

    /// The canonical lower-case name used in the fingerprint canonical form.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Launch => "launch",
            Self::Anr => "anr",
            Self::Emulator => "emulator",
            Self::Adb => "adb",
            Self::Compile => "compile",
            Self::Resource => "resource",
            Self::Dependency => "dependency",
            Self::Signing => "signing",
            Self::Provider => "provider",
            Self::Network => "network",
            Self::TransientLock => "transient_lock",
            Self::Other => "other",
        }
    }

    /// Whether this family enters the Android runtime sub-ladder (BS §28.2).
    pub fn enters_runtime_sub_ladder(self) -> bool {
        matches!(
            self,
            Self::Install | Self::Launch | Self::Anr | Self::Emulator | Self::Adb
        )
    }

    /// Whether this family is a build family that skips the sub-ladder
    /// entirely, because no runtime action can repair a build (BS §28.2).
    pub fn is_build_family(self) -> bool {
        matches!(
            self,
            Self::Compile | Self::Resource | Self::Dependency | Self::Signing
        )
    }
}

impl fmt::Display for FailureFamily {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The failure class level 0 tests for transience (BS §80.4.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FingerprintClass {
    /// A transient network failure.
    TransientNetwork,
    /// A provider rate limit.
    RateLimit,
    /// A temporary lock.
    TemporaryLock,
    /// Any other class.
    #[default]
    Other,
}

impl FingerprintClass {
    /// Every class.
    pub const ALL: [Self; 4] = [
        Self::TransientNetwork,
        Self::RateLimit,
        Self::TemporaryLock,
        Self::Other,
    ];

    /// Whether level 0's transient family covers this class.
    pub fn is_transient(self) -> bool {
        !matches!(self, Self::Other)
    }

    /// The canonical lower-case name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TransientNetwork => "transient_network",
            Self::RateLimit => "rate_limit",
            Self::TemporaryLock => "temporary_lock",
            Self::Other => "other",
        }
    }
}

/// A normalized failure identity (TA §28.2; SCHEMAS §2.14
/// `RecoveryAttempt.failureFingerprint`).
///
/// The fingerprint is built from the normalized command, exit code, error
/// class, stack-trace structure, changed-file set, environment state, provider
/// response class, validation stage, and failure family. Stack frames keep
/// their order; the changed-file set is canonicalized as a sorted set, so the
/// same failure observed with a different file enumeration order collapses to
/// the same [`FingerprintDigest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureFingerprint {
    /// The normalized command, with surrounding whitespace removed.
    pub normalized_command: String,
    /// The process exit code, when one exists.
    pub exit_code: Option<i32>,
    /// The error class (for example a diagnostic code).
    pub error_class: String,
    /// The normalized stack-trace structure, outermost frame first.
    pub stack_trace_structure: Vec<String>,
    /// The files changed by the failing mutation, as a set.
    pub changed_file_set: Vec<String>,
    /// The environment state that participated in the failure.
    pub environment_state: String,
    /// The provider response class, for provider-backed failures.
    pub provider_response_class: Option<String>,
    /// The validation stage that reported the failure.
    pub validation_stage: String,
    /// The failure family used by the Android runtime sub-ladder.
    pub family: FailureFamily,
}

impl FailureFingerprint {
    /// A fingerprint with the required identity fields and empty optional
    /// detail.
    pub fn new(
        normalized_command: impl Into<String>,
        family: FailureFamily,
        error_class: impl Into<String>,
    ) -> Self {
        Self {
            normalized_command: normalized_command.into(),
            exit_code: None,
            error_class: error_class.into(),
            stack_trace_structure: Vec::new(),
            changed_file_set: Vec::new(),
            environment_state: String::new(),
            provider_response_class: None,
            validation_stage: String::new(),
            family,
        }
    }

    /// The changed-file set in canonical sorted, deduplicated order.
    pub fn sorted_changed_files(&self) -> Vec<String> {
        let mut files = self.changed_file_set.clone();
        files.sort();
        files.dedup();
        files
    }

    /// The canonical text every digest is computed over.
    pub fn canonical_form(&self) -> String {
        format!(
            "family={}\ncommand={}\nexit={}\nerrorClass={}\nstack={}\nfiles={}\nenvironment={}\nprovider={}\nvalidationStage={}",
            self.family.as_str(),
            self.normalized_command.trim(),
            self.exit_code
                .map(|code| code.to_string())
                .unwrap_or_else(|| "none".to_owned()),
            self.error_class.trim(),
            self.stack_trace_structure.join(" <- "),
            self.sorted_changed_files().join(","),
            self.environment_state.trim(),
            self.provider_response_class.as_deref().unwrap_or("none"),
            self.validation_stage.trim(),
        )
    }

    /// The stable digest of this failure.
    pub fn digest(&self) -> FingerprintDigest {
        FingerprintDigest::of(&self.canonical_form())
    }

    /// Whether two observations are the same failure.
    pub fn same_failure_as(&self, other: &Self) -> bool {
        self.digest() == other.digest()
    }
}

/// One authoritative strategy dimension (TA §28.1).
///
/// A materially different recovery strategy must differ in at least one of
/// these dimensions. Cosmetic wording, formatting, equivalent patches, and
/// reordered equivalent actions are not dimensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StrategyDimension {
    /// The recovery level.
    RecoveryLevel,
    /// The targeted evidence.
    TargetedEvidence,
    /// The implementation approach.
    ImplementationApproach,
    /// The worker role.
    WorkerRole,
    /// The model profile.
    ModelProfile,
    /// The context or retrieval mode.
    ContextRetrievalMode,
    /// The restored checkpoint.
    RestoredCheckpoint,
    /// The validation method.
    ValidationMethod,
    /// The environment condition.
    EnvironmentCondition,
}

impl StrategyDimension {
    /// Every authoritative dimension, in TA §28.1 order.
    pub const ALL: [Self; 9] = [
        Self::RecoveryLevel,
        Self::TargetedEvidence,
        Self::ImplementationApproach,
        Self::WorkerRole,
        Self::ModelProfile,
        Self::ContextRetrievalMode,
        Self::RestoredCheckpoint,
        Self::ValidationMethod,
        Self::EnvironmentCondition,
    ];

    /// The canonical camel-case name of the dimension.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RecoveryLevel => "recoveryLevel",
            Self::TargetedEvidence => "targetedEvidence",
            Self::ImplementationApproach => "implementationApproach",
            Self::WorkerRole => "workerRole",
            Self::ModelProfile => "modelProfile",
            Self::ContextRetrievalMode => "contextRetrievalMode",
            Self::RestoredCheckpoint => "restoredCheckpoint",
            Self::ValidationMethod => "validationMethod",
            Self::EnvironmentCondition => "environmentCondition",
        }
    }
}

impl fmt::Display for StrategyDimension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The recorded strategy identity used for equivalence detection
/// (TA §28.1; SCHEMAS §2.14 `RecoveryAttempt.strategyFingerprint`).
///
/// Values are canonical identities, not prose: whitespace is trimmed and an
/// empty value removes the dimension. Two fingerprints are materially
/// different exactly when at least one authoritative dimension differs,
/// including the case where one records a dimension the other does not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StrategyFingerprint {
    entries: BTreeMap<StrategyDimension, String>,
}

impl StrategyFingerprint {
    /// An empty strategy fingerprint.
    pub fn new() -> Self {
        Self::default()
    }

    /// A fingerprint whose only recorded dimension is the recovery level.
    pub fn for_level(level: RecoveryLevel) -> Self {
        let mut strategy = Self::new();
        strategy.set(StrategyDimension::RecoveryLevel, level.number().to_string());
        strategy
    }

    /// Record one dimension. An empty value removes it.
    pub fn set(&mut self, dimension: StrategyDimension, value: impl Into<String>) {
        let value = value.into();
        let value = value.trim();
        if value.is_empty() {
            self.entries.remove(&dimension);
        } else {
            self.entries.insert(dimension, value.to_owned());
        }
    }

    /// The builder form of [`Self::set`].
    pub fn with(mut self, dimension: StrategyDimension, value: impl Into<String>) -> Self {
        self.set(dimension, value);
        self
    }

    /// The recorded value of one dimension.
    pub fn value(&self, dimension: StrategyDimension) -> Option<&str> {
        self.entries.get(&dimension).map(String::as_str)
    }

    /// Whether no dimension is recorded.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The dimensions recorded by this fingerprint, in canonical order.
    pub fn dimensions_recorded(&self) -> Vec<StrategyDimension> {
        self.entries.keys().copied().collect()
    }

    /// The canonical text every digest is computed over: sorted
    /// `dimension=value` pairs.
    pub fn canonical_form(&self) -> String {
        self.entries
            .iter()
            .map(|(dimension, value)| format!("{}={value}", dimension.as_str()))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The stable digest recorded for equivalence.
    pub fn digest(&self) -> FingerprintDigest {
        FingerprintDigest::of(&self.canonical_form())
    }

    /// Whether this strategy differs from `other` in at least one
    /// authoritative dimension.
    pub fn materially_differs_from(&self, other: &Self) -> bool {
        let mut dimensions = self.dimensions_recorded();
        for dimension in other.dimensions_recorded() {
            if !dimensions.contains(&dimension) {
                dimensions.push(dimension);
            }
        }
        dimensions
            .into_iter()
            .any(|dimension| self.value(dimension) != other.value(dimension))
    }
}

/// One of the ten canonical recovery levels (TA §28.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RecoveryLevel {
    /// Level 0: transient retry with deduplication.
    Level0,
    /// Level 1: focused diagnostics and a minimal repair.
    Level1,
    /// Level 2: context, index, or environment refresh.
    Level2,
    /// Level 3: strategy or worker-role change.
    Level3,
    /// Level 4: checkpoint backtracking and an alternative design.
    Level4,
    /// Level 5: stronger or more suitable model.
    Level5,
    /// Level 6: specialist delegation.
    Level6,
    /// Level 7: isolated alternative branch.
    Level7,
    /// Level 8: user decision required.
    Level8,
    /// Level 9: preserve state and escalate.
    Level9,
}

impl RecoveryLevel {
    /// Every level, in ascending order.
    pub const ALL: [Self; 10] = [
        Self::Level0,
        Self::Level1,
        Self::Level2,
        Self::Level3,
        Self::Level4,
        Self::Level5,
        Self::Level6,
        Self::Level7,
        Self::Level8,
        Self::Level9,
    ];

    /// The canonical number, 0 through 9.
    pub fn number(self) -> u8 {
        match self {
            Self::Level0 => 0,
            Self::Level1 => 1,
            Self::Level2 => 2,
            Self::Level3 => 3,
            Self::Level4 => 4,
            Self::Level5 => 5,
            Self::Level6 => 6,
            Self::Level7 => 7,
            Self::Level8 => 8,
            Self::Level9 => 9,
        }
    }

    /// The level with this number, when it is one of the ten.
    pub fn from_number(number: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.number() == number)
    }

    /// The recovery action, verbatim from the TA §28.1 table.
    pub fn action(self) -> &'static str {
        match self {
            Self::Level0 => {
                "Re-run a transient network or process operation once with deduplication"
            }
            Self::Level1 => "Re-read focused diagnostics and retry a minimal repair",
            Self::Level2 => "Refresh repository context, project index, or environment diagnostics",
            Self::Level3 => "Change implementation strategy or use a different worker role",
            Self::Level4 => "Restore a known-good checkpoint and try an alternative design",
            Self::Level5 => "Route to a stronger or more suitable configured model",
            Self::Level6 => "Delegate to a diagnostic, security, or architecture reviewer",
            Self::Level7 => "Create an isolated alternative branch and compare solutions",
            Self::Level8 => {
                "Ask for a decision only when the requirement, permission, or external fact is genuinely missing"
            }
            Self::Level9 => "Preserve state and escalate when no safe recovery path remains",
        }
    }

    /// The TA §28.1 "Continue automatically?" column.
    pub fn automatic_continuation(self) -> AutomaticContinuation {
        match self {
            Self::Level5 => AutomaticContinuation::YesIfPermitted,
            Self::Level8 | Self::Level9 => AutomaticContinuation::No,
            _ => AutomaticContinuation::Yes,
        }
    }

    /// The continuation decision this level proposes when selected
    /// (SCHEMAS §2.14).
    pub fn continuation_decision(self) -> ContinuationDecision {
        match self {
            Self::Level4 => ContinuationDecision::Backtrack,
            Self::Level6 => ContinuationDecision::Delegate,
            Self::Level7 => ContinuationDecision::Branch,
            Self::Level8 | Self::Level9 => ContinuationDecision::Escalate,
            _ => ContinuationDecision::Continue,
        }
    }
}

impl fmt::Display for RecoveryLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "level {}", self.number())
    }
}

/// The TA §28.1 "Continue automatically?" answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AutomaticContinuation {
    /// Yes.
    Yes,
    /// Yes, if permitted by policy.
    YesIfPermitted,
    /// No: a decision or escalation follows.
    No,
}

impl AutomaticContinuation {
    /// Whether the ladder may continue without a user decision.
    pub fn is_automatic(self) -> bool {
        !matches!(self, Self::No)
    }
}

/// Why a level is inapplicable (BS §80.4.1, "Inapplicable when" column).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LevelSkipReason {
    /// The fingerprint class is not transient.
    FingerprintNotTransient,
    /// An identical operation is already recorded for this fingerprint.
    IdenticalOperationRecorded,
    /// The failure spans multiple subsystems rather than one target.
    NotLocalisedToSingleTarget,
    /// The evidence frontier is current at this revision.
    FrontierCurrentAtRevision,
    /// Fewer than two distinct attempts exist and the worker role matches.
    FewerThanTwoAttemptsAndRoleMatches,
    /// No known-good checkpoint exists in the lineage.
    NoKnownGoodCheckpoint,
    /// No alternative configured model qualifies.
    NoAlternativeModelQualifies,
    /// Policy denies the model route.
    ModelRoutingDeniedByPolicy,
    /// No read-only review role distinct from the active worker exists.
    NoDistinctReviewRole,
    /// The required review role is already the active worker.
    RequiredReviewRoleAlreadyActive,
    /// Levels 3 through 6 are not each attempted or recorded inapplicable.
    LevelsThreeThroughSixIncomplete,
    /// An isolated alternative already exists for this fingerprint.
    IsolatedAlternativeExists,
    /// The workspace does not permit an isolated branch.
    WorkspaceDoesNotPermitBranch,
    /// The blocking input is obtainable by an automated level.
    BlockingInputObtainableAutomatically,
    /// A lower level remains applicable or unattempted.
    LowerLevelRemains,
}

impl LevelSkipReason {
    /// Every reason.
    pub const ALL: [Self; 15] = [
        Self::FingerprintNotTransient,
        Self::IdenticalOperationRecorded,
        Self::NotLocalisedToSingleTarget,
        Self::FrontierCurrentAtRevision,
        Self::FewerThanTwoAttemptsAndRoleMatches,
        Self::NoKnownGoodCheckpoint,
        Self::NoAlternativeModelQualifies,
        Self::ModelRoutingDeniedByPolicy,
        Self::NoDistinctReviewRole,
        Self::RequiredReviewRoleAlreadyActive,
        Self::LevelsThreeThroughSixIncomplete,
        Self::IsolatedAlternativeExists,
        Self::WorkspaceDoesNotPermitBranch,
        Self::BlockingInputObtainableAutomatically,
        Self::LowerLevelRemains,
    ];

    /// The canonical reason code recorded for a skipped level.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FingerprintNotTransient => "FINGERPRINT_NOT_TRANSIENT",
            Self::IdenticalOperationRecorded => "IDENTICAL_OPERATION_RECORDED",
            Self::NotLocalisedToSingleTarget => "NOT_LOCALISED_TO_SINGLE_TARGET",
            Self::FrontierCurrentAtRevision => "FRONTIER_CURRENT_AT_REVISION",
            Self::FewerThanTwoAttemptsAndRoleMatches => "FEWER_THAN_TWO_ATTEMPTS_AND_ROLE_MATCHES",
            Self::NoKnownGoodCheckpoint => "NO_KNOWN_GOOD_CHECKPOINT",
            Self::NoAlternativeModelQualifies => "NO_ALTERNATIVE_MODEL_QUALIFIES",
            Self::ModelRoutingDeniedByPolicy => "MODEL_ROUTING_DENIED_BY_POLICY",
            Self::NoDistinctReviewRole => "NO_DISTINCT_REVIEW_ROLE",
            Self::RequiredReviewRoleAlreadyActive => "REQUIRED_REVIEW_ROLE_ALREADY_ACTIVE",
            Self::LevelsThreeThroughSixIncomplete => "LEVELS_THREE_THROUGH_SIX_INCOMPLETE",
            Self::IsolatedAlternativeExists => "ISOLATED_ALTERNATIVE_EXISTS",
            Self::WorkspaceDoesNotPermitBranch => "WORKSPACE_DOES_NOT_PERMIT_BRANCH",
            Self::BlockingInputObtainableAutomatically => "BLOCKING_INPUT_OBTAINABLE_AUTOMATICALLY",
            Self::LowerLevelRemains => "LOWER_LEVEL_REMAINS",
        }
    }
}

impl fmt::Display for LevelSkipReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The applicability of one level (BS §80.4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LevelApplicability {
    /// The level may be executed.
    Applicable,
    /// The level is skipped, with the recorded reason.
    Inapplicable(LevelSkipReason),
}

impl LevelApplicability {
    /// Whether the level may be executed.
    pub fn is_applicable(self) -> bool {
        matches!(self, Self::Applicable)
    }

    /// The skip reason, when inapplicable.
    pub fn reason(self) -> Option<LevelSkipReason> {
        match self {
            Self::Applicable => None,
            Self::Inapplicable(reason) => Some(reason),
        }
    }
}

/// The durable facts the BS §80.4.1 applicability table reads.
///
/// Every field is an observed fact, never a model claim. Ladder-relative
/// facts (which levels were attempted, whether an isolated alternative
/// exists) are read from [`RecoveryLadder`] itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecoveryFacts {
    /// The fingerprint class tested by level 0.
    pub fingerprint_class: FingerprintClass,
    /// Whether a deduplicated run of the identical operation is recorded.
    pub identical_operation_already_recorded: bool,
    /// Whether the failure output is localised to one file, target, or check.
    pub failure_localised: bool,
    /// Whether the project index, environment fingerprint, or repository
    /// revision changed since the last observation.
    pub frontier_stale_possible: bool,
    /// Distinct attempts recorded for this fingerprint.
    pub distinct_attempts_for_fingerprint: u32,
    /// Whether the assigned worker role matches the task type.
    pub worker_role_matches_task: bool,
    /// Whether the failure is structural and attributable to a checkpointed
    /// mutation.
    pub failure_structural: bool,
    /// The last known-good checkpoint in the task lineage.
    pub known_good_checkpoint: Option<String>,
    /// Whether the failing mutation is attributable to that checkpoint
    /// (BS §80.4.1 level 4).
    pub failing_mutation_attributable_to_checkpoint: bool,
    /// Whether a different configured model satisfies the routing criteria.
    pub alternative_model_qualifies: bool,
    /// Whether policy permits routing to that model.
    pub model_routing_permitted: bool,
    /// The read-only review role the failure requires.
    pub required_review_role: Option<String>,
    /// The role currently active.
    pub active_worker_role: Option<String>,
    /// Whether the workspace permits an isolated branch.
    pub workspace_permits_branch: bool,
    /// Whether an isolated alternative already exists for this fingerprint.
    pub isolated_alternative_exists: bool,
    /// Whether the blocking input is genuinely absent.
    pub blocking_input_genuinely_missing: bool,
    /// Whether some automated level can produce the blocking input.
    pub automated_level_can_produce_input: bool,
}

/// One skipped level, in ascending evaluation order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LevelSkip {
    /// The skipped level.
    pub level: RecoveryLevel,
    /// The recorded reason.
    pub reason: LevelSkipReason,
}

/// What the ladder did with one level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LevelDisposition {
    /// The level ran with this strategy.
    Executed {
        /// The strategy fingerprint recorded for equivalence.
        strategy: StrategyFingerprint,
    },
    /// The level was skipped with this reason.
    Skipped {
        /// The recorded reason.
        reason: LevelSkipReason,
    },
}

impl LevelDisposition {
    /// Whether the level was executed.
    pub fn is_executed(&self) -> bool {
        matches!(self, Self::Executed { .. })
    }

    /// The strategy, when executed.
    pub fn strategy(&self) -> Option<&StrategyFingerprint> {
        match self {
            Self::Executed { strategy } => Some(strategy),
            Self::Skipped { .. } => None,
        }
    }

    /// The reason, when skipped.
    pub fn reason(&self) -> Option<LevelSkipReason> {
        match self {
            Self::Executed { .. } => None,
            Self::Skipped { reason } => Some(*reason),
        }
    }
}

/// `RecoveryAttempt.outcome` (SCHEMAS §2.14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecoveryOutcome {
    /// `SUCCESS`.
    Success,
    /// `PARTIAL`.
    Partial,
    /// `FAILURE`.
    Failure,
    /// `ESCALATED`.
    Escalated,
}

impl RecoveryOutcome {
    /// Every outcome.
    pub const ALL: [Self; 4] = [Self::Success, Self::Partial, Self::Failure, Self::Escalated];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "SUCCESS",
            Self::Partial => "PARTIAL",
            Self::Failure => "FAILURE",
            Self::Escalated => "ESCALATED",
        }
    }
}

/// `RecoveryAttempt.continuationDecision` (SCHEMAS §2.14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContinuationDecision {
    /// `CONTINUE`.
    Continue,
    /// `DELEGATE`.
    Delegate,
    /// `BACKTRACK`.
    Backtrack,
    /// `BRANCH`.
    Branch,
    /// `ESCALATE`.
    Escalate,
    /// `TERMINATE`.
    Terminate,
}

impl ContinuationDecision {
    /// Every decision.
    pub const ALL: [Self; 6] = [
        Self::Continue,
        Self::Delegate,
        Self::Backtrack,
        Self::Branch,
        Self::Escalate,
        Self::Terminate,
    ];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Continue => "CONTINUE",
            Self::Delegate => "DELEGATE",
            Self::Backtrack => "BACKTRACK",
            Self::Branch => "BRANCH",
            Self::Escalate => "ESCALATE",
            Self::Terminate => "TERMINATE",
        }
    }

    /// The legal-precondition test of SCHEMAS §2.14.
    ///
    /// `TERMINATE` is legal only with one of the five goal-level terminal
    /// conditions of BS §27.10. It is never legal merely because attempts were
    /// exhausted, a provider failed, an environment capability is missing, a
    /// human decision is required, or a retry bound was reached.
    pub fn is_legal(
        self,
        level: RecoveryLevel,
        terminal_condition: Option<GoalTerminalCondition>,
    ) -> bool {
        match self {
            Self::Continue => true,
            Self::Delegate => level == RecoveryLevel::Level6,
            Self::Backtrack => level == RecoveryLevel::Level4,
            Self::Branch => level == RecoveryLevel::Level7,
            Self::Escalate => matches!(level, RecoveryLevel::Level8 | RecoveryLevel::Level9),
            Self::Terminate => terminal_condition.is_some(),
        }
    }
}

impl fmt::Display for ContinuationDecision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The five goal-level terminal conditions (BS §27.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GoalTerminalCondition {
    /// Condition 1: all required completion conditions pass.
    AllCompletionConditionsPass,
    /// Condition 2: the user or policy cancels the goal.
    UserOrPolicyCancelled,
    /// Condition 3: an explicit hard safety or policy limit is reached.
    HardSafetyOrPolicyLimit,
    /// Condition 4: an unresponsive or dangerous process must be stopped.
    UnresponsiveOrDangerousProcess,
    /// Condition 5: every remaining requirement is blocked and no
    /// independent work remains.
    AllRemainingBlockedNoIndependentWork,
}

impl GoalTerminalCondition {
    /// Every condition.
    pub const ALL: [Self; 5] = [
        Self::AllCompletionConditionsPass,
        Self::UserOrPolicyCancelled,
        Self::HardSafetyOrPolicyLimit,
        Self::UnresponsiveOrDangerousProcess,
        Self::AllRemainingBlockedNoIndependentWork,
    ];

    /// The condition number, 1 through 5.
    pub fn number(self) -> u8 {
        match self {
            Self::AllCompletionConditionsPass => 1,
            Self::UserOrPolicyCancelled => 2,
            Self::HardSafetyOrPolicyLimit => 3,
            Self::UnresponsiveOrDangerousProcess => 4,
            Self::AllRemainingBlockedNoIndependentWork => 5,
        }
    }
}

/// The requirement-level decision recorded at levels 8 and 9 (BS §27.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RequirementDecision {
    /// `BLOCKED`.
    Blocked,
    /// `USER_REQUIRED`.
    UserRequired,
}

impl RequirementDecision {
    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Blocked => "BLOCKED",
            Self::UserRequired => "USER_REQUIRED",
        }
    }
}

impl fmt::Display for RequirementDecision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A proposal to restore a known-good checkpoint and try an alternative
/// design (TA §28.1 level 4; BS §27.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BacktrackingProposal {
    /// The checkpoint to restore.
    pub checkpoint_id: String,
    /// The strategies already tried against this fingerprint.
    pub attempted_strategies: Vec<FingerprintDigest>,
    /// The alternative design, once one is chosen.
    pub alternative_design: Option<String>,
}

/// A proposal to open an isolated alternative branch (TA §28.1 level 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchProposal {
    /// The branch is isolated from the working workspace.
    pub isolated: bool,
    /// The two solutions must be compared.
    pub comparison_required: bool,
    /// The checkpoint the branch starts from, when one is known.
    pub base_checkpoint: Option<String>,
}

/// The requirement-level decision recorded by a level 8 or 9 step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EscalationDecision {
    /// The level that produced the decision.
    pub level: RecoveryLevel,
    /// `USER_REQUIRED` at level 8, `BLOCKED` at level 9.
    pub decision: RequirementDecision,
    /// The automatic levels already executed for this fingerprint.
    pub automatic_paths_attempted: Vec<RecoveryLevel>,
}

/// The next proposed ladder step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryStep {
    /// Execute a level that is neither a backtrack, delegation, branch, nor
    /// escalation.
    Attempt {
        /// The level to execute.
        level: RecoveryLevel,
    },
    /// Restore a checkpoint and try an alternative design.
    Backtrack(BacktrackingProposal),
    /// Delegate to a specialist review role.
    Delegate {
        /// The level, always level 6.
        level: RecoveryLevel,
        /// The review role.
        role: String,
    },
    /// Open an isolated alternative branch.
    Branch(BranchProposal),
    /// Record a requirement-level decision.
    Escalate(EscalationDecision),
}

impl RecoveryStep {
    /// The level this step belongs to.
    pub fn level(&self) -> RecoveryLevel {
        match self {
            Self::Attempt { level } => *level,
            Self::Backtrack(_) => RecoveryLevel::Level4,
            Self::Delegate { level, .. } => *level,
            Self::Branch(_) => RecoveryLevel::Level7,
            Self::Escalate(decision) => decision.level,
        }
    }

    /// The continuation decision this step records.
    pub fn continuation(&self) -> ContinuationDecision {
        match self {
            Self::Attempt { level } => level.continuation_decision(),
            Self::Backtrack(_) => ContinuationDecision::Backtrack,
            Self::Delegate { .. } => ContinuationDecision::Delegate,
            Self::Branch(_) => ContinuationDecision::Branch,
            Self::Escalate(_) => ContinuationDecision::Escalate,
        }
    }
}

/// One evaluation of the ladder: the levels that must be recorded as skipped
/// before the next step, and the next step itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryEvaluation {
    /// Lower levels determined inapplicable, in ascending order, not yet
    /// recorded on the ladder.
    pub skipped: Vec<LevelSkip>,
    /// The next step, or `None` when every level is recorded.
    pub next: Option<RecoveryStep>,
    /// Whether every level has a recorded disposition.
    pub exhausted: bool,
}

/// The kernel-side proposal for one recovery attempt.
///
/// The control plane commits it as the durable `RecoveryAttempt`
/// (SCHEMAS §2.14; owner TA §18). This proposal carries the fields the ladder
/// decides; identity, timestamps, and persistence belong to the committer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryAttemptProposal {
    /// The level executed.
    pub level: RecoveryLevel,
    /// The strategy fingerprint recorded for equivalence.
    pub strategy: StrategyFingerprint,
    /// What differentiates this attempt from the previous one.
    pub strategy_description: String,
    /// The worker role of the attempt.
    pub worker_role: String,
    /// The model profile of the attempt.
    pub model_profile: String,
    /// The checkpoint involved, when any.
    pub checkpoint_id: Option<String>,
    /// Whether the checkpoint was restored.
    pub checkpoint_restored: bool,
    /// The evidence held before the attempt.
    pub evidence_before: Vec<String>,
    /// The evidence held after the attempt.
    pub evidence_after: Vec<String>,
    /// The attempt outcome.
    pub outcome: RecoveryOutcome,
    /// The next strategy, when one is already known.
    pub next_strategy: Option<String>,
    /// The continuation decision.
    pub continuation_decision: ContinuationDecision,
    /// The validation result.
    pub validation_result: String,
}

impl RecoveryAttemptProposal {
    /// Check the attempt's own invariants: it records its level in the
    /// strategy fingerprint, states its differentiation, and carries a legal
    /// continuation decision.
    pub fn validate(&self) -> Result<(), RecoveryLadderError> {
        let recorded = self.strategy.value(StrategyDimension::RecoveryLevel);
        let expected = self.level.number().to_string();
        if recorded != Some(expected.as_str()) {
            return Err(RecoveryLadderError::LevelDimensionMismatch {
                level: self.level,
                recorded: recorded.map(str::to_owned),
            });
        }
        if self.strategy_description.trim().is_empty() {
            return Err(RecoveryLadderError::MissingDifferentiation { level: self.level });
        }
        // `TERMINATE` is never a ladder proposal: it is legal only with one of
        // the five goal-level terminal conditions of BS §27.10, and goal
        // termination belongs to the completion evaluator, not to recovery.
        if !self.continuation_decision.is_legal(self.level, None) {
            return Err(RecoveryLadderError::IllegalContinuation {
                decision: self.continuation_decision,
                level: self.level,
            });
        }
        Ok(())
    }
}

/// A typed refusal or defect from the recovery ladder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryLadderError {
    /// The level already has a recorded disposition.
    LevelAlreadyRecorded {
        /// The level.
        level: RecoveryLevel,
    },
    /// A higher level was attempted while a lower applicable level was
    /// unattempted (BS §80.4.1).
    AscensionOrderViolation {
        /// The level attempted.
        attempted: RecoveryLevel,
        /// The level the ladder expected next, if any.
        expected: Option<RecoveryLevel>,
    },
    /// The strategy is materially equivalent to one already tried.
    MateriallyEquivalentStrategy {
        /// The level of the prior attempt, if it was executed.
        prior_level: Option<RecoveryLevel>,
        /// The prior strategy digest.
        prior_digest: FingerprintDigest,
    },
    /// The strategy fingerprint does not record the attempt's level.
    LevelDimensionMismatch {
        /// The level.
        level: RecoveryLevel,
        /// The recorded level dimension, if any.
        recorded: Option<String>,
    },
    /// The attempt states no differentiation from the previous attempt.
    MissingDifferentiation {
        /// The level.
        level: RecoveryLevel,
    },
    /// The continuation decision is not legal for the level.
    IllegalContinuation {
        /// The decision.
        decision: ContinuationDecision,
        /// The level.
        level: RecoveryLevel,
    },
    /// A skip was recorded for a level the current evaluation does not
    /// determine inapplicable with that reason.
    UnexpectedSkip {
        /// The level.
        level: RecoveryLevel,
        /// The reason.
        reason: LevelSkipReason,
    },
    /// No level remains to attempt.
    LadderExhausted,
}

impl fmt::Display for RecoveryLadderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LevelAlreadyRecorded { level } => {
                write!(f, "{level} already has a recorded disposition")
            }
            Self::AscensionOrderViolation {
                attempted,
                expected,
            } => match expected {
                Some(expected) => write!(
                    f,
                    "attempted {attempted} while {expected} was applicable and unattempted"
                ),
                None => write!(f, "attempted {attempted} on an exhausted ladder"),
            },
            Self::MateriallyEquivalentStrategy {
                prior_level,
                prior_digest,
            } => match prior_level {
                Some(level) => write!(
                    f,
                    "strategy is materially equivalent to the {level} strategy {prior_digest}"
                ),
                None => write!(f, "strategy is materially equivalent to {prior_digest}"),
            },
            Self::LevelDimensionMismatch { level, recorded } => {
                write!(f, "{level} strategy records recoveryLevel={recorded:?}")
            }
            Self::MissingDifferentiation { level } => {
                write!(f, "{level} attempt states no differentiation")
            }
            Self::IllegalContinuation { decision, level } => {
                write!(f, "{decision} is not legal for {level}")
            }
            Self::UnexpectedSkip { level, reason } => {
                write!(f, "{level} is not currently inapplicable with {reason}")
            }
            Self::LadderExhausted => f.write_str("every recovery level is recorded"),
        }
    }
}

impl Error for RecoveryLadderError {}

/// The kernel-side graduated recovery ladder for one failure fingerprint.
///
/// The ladder never terminates the goal. It ascends to level 9 at most, where
/// it proposes a requirement-level `BLOCKED` decision; goal termination belongs
/// to the completion evaluator and the five conditions of BS §27.10.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryLadder {
    fingerprint: FailureFingerprint,
    dispositions: Vec<(RecoveryLevel, LevelDisposition)>,
    attempts: Vec<RecoveryAttemptProposal>,
}

impl RecoveryLadder {
    /// Start a ladder for one failure fingerprint.
    pub fn new(fingerprint: FailureFingerprint) -> Self {
        Self {
            fingerprint,
            dispositions: Vec::new(),
            attempts: Vec::new(),
        }
    }

    /// The fingerprint this ladder recovers from.
    pub fn fingerprint(&self) -> &FailureFingerprint {
        &self.fingerprint
    }

    /// Every recorded disposition, in recorded order.
    pub fn dispositions(&self) -> &[(RecoveryLevel, LevelDisposition)] {
        &self.dispositions
    }

    /// The disposition of one level.
    pub fn disposition(&self, level: RecoveryLevel) -> Option<&LevelDisposition> {
        self.dispositions
            .iter()
            .find(|(recorded, _)| *recorded == level)
            .map(|(_, disposition)| disposition)
    }

    /// Every executed attempt proposal, in order.
    pub fn attempts(&self) -> &[RecoveryAttemptProposal] {
        &self.attempts
    }

    /// The number of executed attempts.
    pub fn attempt_count(&self) -> usize {
        self.attempts.len()
    }

    /// Whether the configured `recoveryAttemptPolicy` bound is reached.
    ///
    /// Reaching the bound requires a materially different strategy; it never
    /// terminates the goal (BS §26.3, §27.10; TA §28.1).
    pub fn policy_bound_reached(&self, recovery_attempt_policy: u32) -> bool {
        self.attempts.len() as u32 >= recovery_attempt_policy
    }

    /// Whether a strategy is materially equivalent to one already tried.
    pub fn strategy_already_tried(
        &self,
        strategy: &StrategyFingerprint,
    ) -> Option<FingerprintDigest> {
        self.attempts
            .iter()
            .map(|attempt| &attempt.strategy)
            .find(|prior| !strategy.materially_differs_from(prior))
            .map(StrategyFingerprint::digest)
    }

    /// Whether levels 3 through 6 are each executed or recorded inapplicable.
    pub fn levels_three_through_six_resolved(&self) -> bool {
        self.levels_three_through_six_resolved_with(&[])
    }

    fn levels_three_through_six_resolved_with(&self, pending_skips: &[RecoveryLevel]) -> bool {
        [
            RecoveryLevel::Level3,
            RecoveryLevel::Level4,
            RecoveryLevel::Level5,
            RecoveryLevel::Level6,
        ]
        .into_iter()
        .all(|level| self.disposition(level).is_some() || pending_skips.contains(&level))
    }

    /// The BS §80.4.1 applicability of one level, against recorded state.
    pub fn applicability(&self, level: RecoveryLevel, facts: &RecoveryFacts) -> LevelApplicability {
        self.applicability_with(level, facts, &[])
    }

    fn applicability_with(
        &self,
        level: RecoveryLevel,
        facts: &RecoveryFacts,
        pending_skips: &[RecoveryLevel],
    ) -> LevelApplicability {
        use LevelApplicability::{Applicable, Inapplicable};
        use LevelSkipReason as Reason;
        match level {
            RecoveryLevel::Level0 => {
                if !facts.fingerprint_class.is_transient() {
                    Inapplicable(Reason::FingerprintNotTransient)
                } else if facts.identical_operation_already_recorded {
                    Inapplicable(Reason::IdenticalOperationRecorded)
                } else {
                    Applicable
                }
            }
            RecoveryLevel::Level1 => {
                if facts.failure_localised {
                    Applicable
                } else {
                    Inapplicable(Reason::NotLocalisedToSingleTarget)
                }
            }
            RecoveryLevel::Level2 => {
                if facts.frontier_stale_possible {
                    Applicable
                } else {
                    Inapplicable(Reason::FrontierCurrentAtRevision)
                }
            }
            RecoveryLevel::Level3 => {
                if facts.distinct_attempts_for_fingerprint >= 2 || !facts.worker_role_matches_task {
                    Applicable
                } else {
                    Inapplicable(Reason::FewerThanTwoAttemptsAndRoleMatches)
                }
            }
            RecoveryLevel::Level4 => {
                if facts.failure_structural
                    && facts.known_good_checkpoint.is_some()
                    && facts.failing_mutation_attributable_to_checkpoint
                {
                    Applicable
                } else {
                    Inapplicable(Reason::NoKnownGoodCheckpoint)
                }
            }
            RecoveryLevel::Level5 => {
                if !facts.alternative_model_qualifies {
                    Inapplicable(Reason::NoAlternativeModelQualifies)
                } else if !facts.model_routing_permitted {
                    Inapplicable(Reason::ModelRoutingDeniedByPolicy)
                } else {
                    Applicable
                }
            }
            RecoveryLevel::Level6 => match facts.required_review_role.as_deref() {
                None => Inapplicable(Reason::NoDistinctReviewRole),
                Some(role) if facts.active_worker_role.as_deref() == Some(role) => {
                    Inapplicable(Reason::RequiredReviewRoleAlreadyActive)
                }
                Some(_) => Applicable,
            },
            RecoveryLevel::Level7 => {
                if !self.levels_three_through_six_resolved_with(pending_skips) {
                    Inapplicable(Reason::LevelsThreeThroughSixIncomplete)
                } else if facts.isolated_alternative_exists {
                    Inapplicable(Reason::IsolatedAlternativeExists)
                } else if !facts.workspace_permits_branch {
                    Inapplicable(Reason::WorkspaceDoesNotPermitBranch)
                } else {
                    Applicable
                }
            }
            RecoveryLevel::Level8 => {
                if facts.blocking_input_genuinely_missing
                    && !facts.automated_level_can_produce_input
                {
                    Applicable
                } else {
                    Inapplicable(Reason::BlockingInputObtainableAutomatically)
                }
            }
            RecoveryLevel::Level9 => {
                if self.lower_level_remains(facts, pending_skips) {
                    Inapplicable(Reason::LowerLevelRemains)
                } else {
                    Applicable
                }
            }
        }
    }

    fn lower_level_remains(&self, facts: &RecoveryFacts, pending_skips: &[RecoveryLevel]) -> bool {
        RecoveryLevel::ALL
            .into_iter()
            .filter(|level| level.number() < 9)
            .any(|level| {
                if self.disposition(level).is_some() || pending_skips.contains(&level) {
                    return false;
                }
                self.applicability_with(level, facts, pending_skips)
                    .is_applicable()
            })
    }

    /// Evaluate the ladder: which lower levels are inapplicable, and the next
    /// step.
    ///
    /// Levels are examined in ascending numeric order. A level with no
    /// recorded disposition is returned as a skip when inapplicable and as
    /// the next step when applicable; nothing is recorded by this call.
    pub fn evaluate(&self, facts: &RecoveryFacts) -> RecoveryEvaluation {
        let mut skipped = Vec::new();
        let mut pending = Vec::new();
        for level in RecoveryLevel::ALL {
            if self.disposition(level).is_some() {
                continue;
            }
            match self.applicability_with(level, facts, &pending) {
                LevelApplicability::Applicable => {
                    return RecoveryEvaluation {
                        skipped,
                        next: Some(self.step_for(level, facts)),
                        exhausted: false,
                    };
                }
                LevelApplicability::Inapplicable(reason) => {
                    pending.push(level);
                    skipped.push(LevelSkip { level, reason });
                }
            }
        }
        RecoveryEvaluation {
            skipped,
            next: None,
            exhausted: true,
        }
    }

    fn step_for(&self, level: RecoveryLevel, facts: &RecoveryFacts) -> RecoveryStep {
        match level {
            RecoveryLevel::Level4 => RecoveryStep::Backtrack(BacktrackingProposal {
                checkpoint_id: facts.known_good_checkpoint.clone().unwrap_or_default(),
                attempted_strategies: self
                    .attempts
                    .iter()
                    .map(|attempt| attempt.strategy.digest())
                    .collect(),
                alternative_design: None,
            }),
            RecoveryLevel::Level6 => RecoveryStep::Delegate {
                level,
                role: facts.required_review_role.clone().unwrap_or_default(),
            },
            RecoveryLevel::Level7 => RecoveryStep::Branch(BranchProposal {
                isolated: true,
                comparison_required: true,
                base_checkpoint: facts.known_good_checkpoint.clone(),
            }),
            RecoveryLevel::Level8 | RecoveryLevel::Level9 => {
                RecoveryStep::Escalate(EscalationDecision {
                    level,
                    decision: if level == RecoveryLevel::Level8 {
                        RequirementDecision::UserRequired
                    } else {
                        RequirementDecision::Blocked
                    },
                    automatic_paths_attempted: self.automatic_paths_attempted(level),
                })
            }
            _ => RecoveryStep::Attempt { level },
        }
    }

    fn automatic_paths_attempted(&self, before: RecoveryLevel) -> Vec<RecoveryLevel> {
        self.dispositions
            .iter()
            .filter(|(level, disposition)| {
                level.number() < before.number() && disposition.is_executed()
            })
            .map(|(level, _)| *level)
            .collect()
    }

    /// Record an executed attempt.
    ///
    /// Refused unless the attempt is the ladder's current next step, records
    /// its level in the strategy fingerprint, states its differentiation, and
    /// uses a strategy materially different from every strategy already tried.
    pub fn record_attempt(
        &mut self,
        attempt: RecoveryAttemptProposal,
        facts: &RecoveryFacts,
    ) -> Result<(), RecoveryLadderError> {
        attempt.validate()?;
        if self.disposition(attempt.level).is_some() {
            return Err(RecoveryLadderError::LevelAlreadyRecorded {
                level: attempt.level,
            });
        }
        let evaluation = self.evaluate(facts);
        let expected = evaluation.next.as_ref().map(RecoveryStep::level);
        if expected != Some(attempt.level) {
            return Err(RecoveryLadderError::AscensionOrderViolation {
                attempted: attempt.level,
                expected,
            });
        }
        if let Some(prior_digest) = self.strategy_already_tried(&attempt.strategy) {
            let prior_level = self
                .attempts
                .iter()
                .find(|prior| prior.strategy.digest() == prior_digest)
                .map(|prior| prior.level);
            return Err(RecoveryLadderError::MateriallyEquivalentStrategy {
                prior_level,
                prior_digest,
            });
        }
        self.dispositions.push((
            attempt.level,
            LevelDisposition::Executed {
                strategy: attempt.strategy.clone(),
            },
        ));
        self.attempts.push(attempt);
        Ok(())
    }

    /// Record a skipped level, exactly as the current evaluation determined it.
    pub fn record_skip(
        &mut self,
        skip: LevelSkip,
        facts: &RecoveryFacts,
    ) -> Result<(), RecoveryLadderError> {
        if self.disposition(skip.level).is_some() {
            return Err(RecoveryLadderError::LevelAlreadyRecorded { level: skip.level });
        }
        let evaluation = self.evaluate(facts);
        if !evaluation.skipped.contains(&skip) {
            return Err(RecoveryLadderError::UnexpectedSkip {
                level: skip.level,
                reason: skip.reason,
            });
        }
        self.dispositions.push((
            skip.level,
            LevelDisposition::Skipped {
                reason: skip.reason,
            },
        ));
        Ok(())
    }

    /// Record every skip of an evaluation, in order.
    pub fn record_skips(
        &mut self,
        evaluation: &RecoveryEvaluation,
        facts: &RecoveryFacts,
    ) -> Result<(), RecoveryLadderError> {
        for skip in &evaluation.skipped {
            self.record_skip(*skip, facts)?;
        }
        Ok(())
    }
}

/// One measured attempt against a requirement's evidence (TA §28.3).
///
/// Deltas are improvements: a positive value means more passing tests, fewer
/// runtime errors, or a smaller conflict set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProgressMeasurement {
    /// Change in passing tests.
    pub passing_tests_delta: i64,
    /// Runtime errors resolved.
    pub runtime_errors_resolved: i64,
    /// Reduction in the conflict set size.
    pub conflict_set_reduction: i64,
    /// Whether environment setup succeeded.
    pub environment_setup_succeeded: bool,
    /// Whether a valid artifact was produced.
    pub artifact_valid: bool,
    /// Acceptance conditions newly satisfied.
    pub newly_satisfied_acceptance_conditions: u32,
}

impl ProgressMeasurement {
    /// Whether at least one progress dimension improved.
    pub fn made_verified_progress(&self) -> bool {
        self.passing_tests_delta > 0
            || self.runtime_errors_resolved > 0
            || self.conflict_set_reduction > 0
            || self.environment_setup_succeeded
            || self.artifact_valid
            || self.newly_satisfied_acceptance_conditions > 0
    }

    /// Whether the attempt consumed work without improving evidence, and so
    /// must route into recovery rather than continue the same loop (TA §28.3).
    pub fn requires_recovery(&self) -> bool {
        !self.made_verified_progress()
    }
}

/// One rung of the Android runtime sub-ladder (BS §28.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RuntimeRung {
    /// Reload the running application (Compose reload, fast refresh, or
    /// incremental install).
    Reload,
    /// Reseed: restore the golden snapshot, reinstall, and re-apply seed data.
    Reseed,
    /// Force-stop and relaunch the application.
    Relaunch,
    /// Uninstall and reinstall the artifact.
    Reinstall,
    /// Release and re-boot the emulator session.
    EmulatorReboot,
    /// Re-verify and, if needed, re-provision the toolchain.
    ToolchainReprovision,
}

impl RuntimeRung {
    /// Every rung, in ladder order.
    pub const ALL: [Self; 6] = [
        Self::Reload,
        Self::Reseed,
        Self::Relaunch,
        Self::Reinstall,
        Self::EmulatorReboot,
        Self::ToolchainReprovision,
    ];

    /// The canonical lower-case name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reload => "reload",
            Self::Reseed => "reseed",
            Self::Relaunch => "relaunch",
            Self::Reinstall => "reinstall",
            Self::EmulatorReboot => "emulator_reboot",
            Self::ToolchainReprovision => "toolchain_reprovision",
        }
    }
}

impl fmt::Display for RuntimeRung {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The sub-ladder entry determined for one fingerprint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubLadderSelection {
    /// Enter at this rung: the lowest the fingerprint has not exhausted.
    Enter(RuntimeRung),
    /// The failure is a build family; the sub-ladder is skipped entirely.
    BuildFamilySkipsSubLadder,
    /// The family selects neither branch of the sub-ladder.
    NotApplicable,
    /// Every rung is exhausted for this fingerprint.
    Exhausted,
}

/// What one rung execution did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubLadderOutcome {
    /// The observation changed; the rung is not exhausted.
    ObservationChanged,
    /// The observation did not change; the rung is exhausted and absent from
    /// the next attempt.
    RungExhausted,
}

/// A typed sub-ladder refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubLadderError {
    /// The rung is not the one the fingerprint enters at.
    OutOfOrderRung {
        /// The rung that was attempted.
        attempted: RuntimeRung,
        /// The rung the fingerprint enters at now.
        expected: RuntimeRung,
    },
    /// The fingerprint cannot enter the sub-ladder.
    NotEnterable(SubLadderSelection),
}

impl fmt::Display for SubLadderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfOrderRung {
                attempted,
                expected,
            } => {
                write!(f, "rung {attempted} attempted while {expected} is next")
            }
            Self::NotEnterable(selection) => {
                write!(
                    f,
                    "the fingerprint cannot enter the sub-ladder: {selection:?}"
                )
            }
        }
    }
}

impl Error for SubLadderError {}

/// The Android runtime sub-ladder (BS §28.2; ADR-225).
///
/// Exhaustion is per failure fingerprint and per rung: a rung that leaves the
/// observation unchanged is never retried for that fingerprint. Once every
/// rung is exhausted the failure proceeds to the strategy-change rungs of the
/// main ladder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AndroidRuntimeSubLadder {
    exhausted: BTreeMap<FingerprintDigest, Vec<RuntimeRung>>,
}

impl AndroidRuntimeSubLadder {
    /// An empty sub-ladder.
    pub fn new() -> Self {
        Self::default()
    }

    /// The rungs exhausted for one fingerprint.
    pub fn exhausted_rungs(&self, fingerprint: &FailureFingerprint) -> &[RuntimeRung] {
        self.exhausted
            .get(&fingerprint.digest())
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Select the rung a fingerprint enters at.
    pub fn select(&self, fingerprint: &FailureFingerprint) -> SubLadderSelection {
        if fingerprint.family.is_build_family() {
            return SubLadderSelection::BuildFamilySkipsSubLadder;
        }
        if !fingerprint.family.enters_runtime_sub_ladder() {
            return SubLadderSelection::NotApplicable;
        }
        let exhausted = self.exhausted_rungs(fingerprint);
        match RuntimeRung::ALL
            .into_iter()
            .find(|rung| !exhausted.contains(rung))
        {
            Some(rung) => SubLadderSelection::Enter(rung),
            None => SubLadderSelection::Exhausted,
        }
    }

    /// Record the outcome of one rung execution.
    pub fn record_outcome(
        &mut self,
        fingerprint: &FailureFingerprint,
        rung: RuntimeRung,
        observation_changed: bool,
    ) -> Result<SubLadderOutcome, SubLadderError> {
        match self.select(fingerprint) {
            SubLadderSelection::Enter(expected) if expected == rung => {}
            SubLadderSelection::Enter(expected) => {
                return Err(SubLadderError::OutOfOrderRung {
                    attempted: rung,
                    expected,
                });
            }
            other => return Err(SubLadderError::NotEnterable(other)),
        }
        if observation_changed {
            return Ok(SubLadderOutcome::ObservationChanged);
        }
        self.exhausted
            .entry(fingerprint.digest())
            .or_default()
            .push(rung);
        Ok(SubLadderOutcome::RungExhausted)
    }
}

/// One committed repair transaction, as the oscillation detector sees it
/// (TA §58.1.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepairTransaction {
    /// The checkpoint the patch was committed under.
    pub checkpoint_id: String,
    /// The failure the patch targeted.
    pub targeted_failure: String,
    /// The symbol anchors the patch modified.
    pub modified_symbol_anchors: Vec<String>,
    /// Failing tests before the patch.
    pub failing_tests_before: Vec<String>,
    /// Failing tests after the patch.
    pub failing_tests_after: Vec<String>,
}

/// A detected cyclic repair regression (TA §58.1.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OscillationFinding {
    /// The symbols the oscillating patches touched.
    pub oscillating_symbols: Vec<String>,
    /// The mutually conflicting test ids.
    pub conflicting_tests: Vec<String>,
    /// The micro-repair levels that must be bypassed.
    pub bypassed_levels: Vec<RecoveryLevel>,
    /// The level the recovery authority is forced to, level 4.
    pub forced_level: RecoveryLevel,
}

/// Detects "fix A breaks B, fix B breaks A" across transaction checkpoints
/// (TA §58.1.1).
///
/// The detector is the kernel-side decision; the `WorkerAnomalyDetector` that
/// consumes it, the lease revocation, and the `ProjectMemoryEntry` persistence
/// are supervisor and control-plane responsibilities.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepairOscillationDetector {
    history: Vec<RepairTransaction>,
}

impl RepairOscillationDetector {
    /// An empty detector.
    pub fn new() -> Self {
        Self::default()
    }

    /// Every transaction recorded so far, in order.
    pub fn history(&self) -> &[RepairTransaction] {
        &self.history
    }

    /// Record a transaction and report an oscillation it closes, if any.
    ///
    /// A cycle exists when an earlier patch targeting failure F1 newly broke a
    /// test T2, and the current patch targeting a different failure F2 restored
    /// a test T1 that the earlier patch had fixed.
    pub fn record(&mut self, transaction: RepairTransaction) -> Option<OscillationFinding> {
        let finding = self.detect(&transaction);
        self.history.push(transaction);
        finding
    }

    fn detect(&self, current: &RepairTransaction) -> Option<OscillationFinding> {
        for prior in self.history.iter().rev() {
            if prior.targeted_failure == current.targeted_failure {
                continue;
            }
            let newly_broken: Vec<String> = prior
                .failing_tests_after
                .iter()
                .filter(|test| !prior.failing_tests_before.contains(test))
                .cloned()
                .collect();
            if newly_broken.is_empty() {
                continue;
            }
            let restored: Vec<String> = prior
                .failing_tests_before
                .iter()
                .filter(|test| !prior.failing_tests_after.contains(test))
                .filter(|test| current.failing_tests_after.contains(test))
                .cloned()
                .collect();
            if restored.is_empty() {
                continue;
            }
            let mut oscillating_symbols: Vec<String> = prior
                .modified_symbol_anchors
                .iter()
                .chain(current.modified_symbol_anchors.iter())
                .cloned()
                .collect();
            oscillating_symbols.sort();
            oscillating_symbols.dedup();
            let mut conflicting_tests: Vec<String> =
                newly_broken.into_iter().chain(restored).collect();
            conflicting_tests.sort();
            conflicting_tests.dedup();
            return Some(OscillationFinding {
                oscillating_symbols,
                conflicting_tests,
                bypassed_levels: vec![RecoveryLevel::Level1, RecoveryLevel::Level2],
                forced_level: RecoveryLevel::Level4,
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fingerprint() -> FailureFingerprint {
        let mut fingerprint = FailureFingerprint::new(
            "  gradle installDebug  ",
            FailureFamily::Install,
            "INSTALL_FAILED_UPDATE_INCOMPATIBLE",
        );
        fingerprint.exit_code = Some(1);
        fingerprint.changed_file_set = vec!["b.kt".to_owned(), "a.kt".to_owned()];
        fingerprint.stack_trace_structure = vec!["Main.kt:10".to_owned(), "Runner.kt:4".to_owned()];
        fingerprint.validation_stage = "install".to_owned();
        fingerprint
    }

    fn strategy(level: RecoveryLevel, approach: &str) -> StrategyFingerprint {
        StrategyFingerprint::for_level(level)
            .with(StrategyDimension::ImplementationApproach, approach)
    }

    fn attempt(level: RecoveryLevel, approach: &str) -> RecoveryAttemptProposal {
        RecoveryAttemptProposal {
            level,
            strategy: strategy(level, approach),
            strategy_description: format!("different approach: {approach}"),
            worker_role: "Debugging Worker".to_owned(),
            model_profile: "balanced".to_owned(),
            checkpoint_id: None,
            checkpoint_restored: false,
            evidence_before: vec!["test failed".to_owned()],
            evidence_after: vec!["test still failed".to_owned()],
            outcome: RecoveryOutcome::Failure,
            next_strategy: None,
            continuation_decision: level.continuation_decision(),
            validation_result: "FAIL".to_owned(),
        }
    }

    fn facts() -> RecoveryFacts {
        RecoveryFacts::default()
    }

    #[test]
    fn fingerprint_digest_is_stable_under_set_order_and_whitespace() {
        let first = fingerprint();
        let mut second = first.clone();
        second.normalized_command = "gradle installDebug".to_owned();
        second.changed_file_set = vec!["a.kt".to_owned(), "b.kt".to_owned(), "a.kt".to_owned()];
        assert_eq!(first.digest(), second.digest());
        assert!(first.same_failure_as(&second));
        assert_eq!(first.digest().to_hex().len(), 16);
    }

    #[test]
    fn fingerprint_distinguishes_a_new_cause() {
        let first = fingerprint();
        let mut second = first.clone();
        second.error_class = "INSTALL_FAILED_INSUFFICIENT_STORAGE".to_owned();
        assert_ne!(first.digest(), second.digest());
        assert!(!first.same_failure_as(&second));
    }

    #[test]
    fn fingerprint_records_every_normalizing_field() {
        let base = fingerprint();
        let mutations: [fn(&mut FailureFingerprint); 8] = [
            |value| value.normalized_command = "gradle assemble".to_owned(),
            |value| value.exit_code = Some(2),
            |value| value.error_class = "OTHER".to_owned(),
            |value| value.stack_trace_structure.push("Extra.kt:1".to_owned()),
            |value| value.changed_file_set.push("c.kt".to_owned()),
            |value| value.environment_state = "JAVA_HOME=other".to_owned(),
            |value| value.provider_response_class = Some("RATE_LIMIT".to_owned()),
            |value| value.validation_stage = "unit_test".to_owned(),
        ];
        for (index, mutate) in mutations.into_iter().enumerate() {
            let mut changed = base.clone();
            mutate(&mut changed);
            assert_ne!(
                base.digest(),
                changed.digest(),
                "field {index} must participate in the fingerprint"
            );
        }
    }

    #[test]
    fn failure_family_selects_the_sub_ladder_branch() {
        assert_eq!(FailureFamily::ALL.len(), 13);
        let entering: Vec<_> = FailureFamily::ALL
            .into_iter()
            .filter(|family| family.enters_runtime_sub_ladder())
            .collect();
        assert_eq!(
            entering,
            vec![
                FailureFamily::Install,
                FailureFamily::Launch,
                FailureFamily::Anr,
                FailureFamily::Emulator,
                FailureFamily::Adb,
            ]
        );
        let build: Vec<_> = FailureFamily::ALL
            .into_iter()
            .filter(|family| family.is_build_family())
            .collect();
        assert_eq!(
            build,
            vec![
                FailureFamily::Compile,
                FailureFamily::Resource,
                FailureFamily::Dependency,
                FailureFamily::Signing,
            ]
        );
        for family in FailureFamily::ALL {
            assert!(!(family.enters_runtime_sub_ladder() && family.is_build_family()));
        }
    }

    #[test]
    fn strategy_has_the_nine_authoritative_dimensions() {
        assert_eq!(StrategyDimension::ALL.len(), 9);
        let mut seen = Vec::new();
        for dimension in StrategyDimension::ALL {
            assert!(!seen.contains(&dimension.as_str()));
            seen.push(dimension.as_str());
        }
        assert_eq!(
            seen,
            vec![
                "recoveryLevel",
                "targetedEvidence",
                "implementationApproach",
                "workerRole",
                "modelProfile",
                "contextRetrievalMode",
                "restoredCheckpoint",
                "validationMethod",
                "environmentCondition",
            ]
        );
    }

    #[test]
    fn every_dimension_makes_a_material_difference() {
        let base = strategy(RecoveryLevel::Level3, "approach-a");
        for dimension in StrategyDimension::ALL {
            let changed = base.clone().with(dimension, "changed");
            assert!(
                changed.materially_differs_from(&base),
                "{dimension} must be authoritative"
            );
            assert!(base.materially_differs_from(&changed));
        }
    }

    #[test]
    fn identical_and_cosmetic_strategies_are_equivalent() {
        let base = strategy(RecoveryLevel::Level3, "approach-a");
        let same = strategy(RecoveryLevel::Level3, "  approach-a  ");
        assert!(!base.materially_differs_from(&same));
        assert_eq!(base.digest(), same.digest());

        let mut missing = base.clone();
        missing.set(StrategyDimension::ImplementationApproach, "");
        assert!(missing.materially_differs_from(&base));
        assert_eq!(
            missing.value(StrategyDimension::ImplementationApproach),
            None
        );
    }

    #[test]
    fn strategy_digest_is_order_independent() {
        let first = StrategyFingerprint::new()
            .with(StrategyDimension::WorkerRole, "debug")
            .with(StrategyDimension::ModelProfile, "strong");
        let second = StrategyFingerprint::new()
            .with(StrategyDimension::ModelProfile, "strong")
            .with(StrategyDimension::WorkerRole, "debug");
        assert_eq!(first.digest(), second.digest());
        assert_eq!(first.dimensions_recorded(), second.dimensions_recorded());
    }

    #[test]
    fn the_ladder_is_exactly_ten_ordered_levels() {
        assert_eq!(RecoveryLevel::ALL.len(), 10);
        for (index, level) in RecoveryLevel::ALL.into_iter().enumerate() {
            assert_eq!(level.number(), index as u8);
            assert_eq!(RecoveryLevel::from_number(index as u8), Some(level));
            assert_eq!(level.to_string(), format!("level {index}"));
        }
        assert_eq!(RecoveryLevel::from_number(10), None);
    }

    #[test]
    fn level_actions_are_the_canonical_ladder() {
        let actions: Vec<_> = RecoveryLevel::ALL
            .into_iter()
            .map(RecoveryLevel::action)
            .collect();
        assert_eq!(
            actions[0],
            "Re-run a transient network or process operation once with deduplication"
        );
        assert_eq!(
            actions[1],
            "Re-read focused diagnostics and retry a minimal repair"
        );
        assert_eq!(
            actions[2],
            "Refresh repository context, project index, or environment diagnostics"
        );
        assert_eq!(
            actions[3],
            "Change implementation strategy or use a different worker role"
        );
        assert_eq!(
            actions[4],
            "Restore a known-good checkpoint and try an alternative design"
        );
        assert_eq!(
            actions[5],
            "Route to a stronger or more suitable configured model"
        );
        assert_eq!(
            actions[6],
            "Delegate to a diagnostic, security, or architecture reviewer"
        );
        assert_eq!(
            actions[7],
            "Create an isolated alternative branch and compare solutions"
        );
        assert!(actions[8].starts_with("Ask for a decision only when"));
        assert_eq!(
            actions[9],
            "Preserve state and escalate when no safe recovery path remains"
        );
    }

    #[test]
    fn level_continuation_matches_the_ta_table() {
        use AutomaticContinuation as A;
        use ContinuationDecision as D;
        let expected: &[(RecoveryLevel, A, D)] = &[
            (RecoveryLevel::Level0, A::Yes, D::Continue),
            (RecoveryLevel::Level1, A::Yes, D::Continue),
            (RecoveryLevel::Level2, A::Yes, D::Continue),
            (RecoveryLevel::Level3, A::Yes, D::Continue),
            (RecoveryLevel::Level4, A::Yes, D::Backtrack),
            (RecoveryLevel::Level5, A::YesIfPermitted, D::Continue),
            (RecoveryLevel::Level6, A::Yes, D::Delegate),
            (RecoveryLevel::Level7, A::Yes, D::Branch),
            (RecoveryLevel::Level8, A::No, D::Escalate),
            (RecoveryLevel::Level9, A::No, D::Escalate),
        ];
        for &(level, continuation, decision) in expected {
            assert_eq!(level.automatic_continuation(), continuation, "{level}");
            assert_eq!(level.continuation_decision(), decision, "{level}");
        }
        assert!(
            RecoveryLevel::Level7
                .automatic_continuation()
                .is_automatic()
        );
        assert!(
            !RecoveryLevel::Level8
                .automatic_continuation()
                .is_automatic()
        );
    }

    #[test]
    fn terminate_is_legal_only_with_a_goal_terminal_condition() {
        for level in RecoveryLevel::ALL {
            assert!(
                !ContinuationDecision::Terminate.is_legal(level, None),
                "{level} must never terminate without a BS §27.10 condition"
            );
            assert!(ContinuationDecision::Terminate.is_legal(
                level,
                Some(GoalTerminalCondition::AllCompletionConditionsPass)
            ));
        }
        assert_eq!(GoalTerminalCondition::ALL.len(), 5);
        for (index, condition) in GoalTerminalCondition::ALL.into_iter().enumerate() {
            assert_eq!(condition.number(), index as u8 + 1);
        }
    }

    #[test]
    fn continuation_preconditions_are_exactly_the_schema_table() {
        let expected: &[(ContinuationDecision, Vec<RecoveryLevel>)] = &[
            (ContinuationDecision::Continue, RecoveryLevel::ALL.to_vec()),
            (ContinuationDecision::Delegate, vec![RecoveryLevel::Level6]),
            (ContinuationDecision::Backtrack, vec![RecoveryLevel::Level4]),
            (ContinuationDecision::Branch, vec![RecoveryLevel::Level7]),
            (
                ContinuationDecision::Escalate,
                vec![RecoveryLevel::Level8, RecoveryLevel::Level9],
            ),
        ];
        for (decision, legal_levels) in expected {
            for level in RecoveryLevel::ALL {
                assert_eq!(
                    decision.is_legal(level, None),
                    legal_levels.contains(&level),
                    "{decision} at {level}"
                );
            }
        }
    }

    #[test]
    fn applicability_follows_the_bs_80_4_1_table() {
        use LevelApplicability as A;
        use LevelSkipReason as R;

        // Level 0: transient family, no duplicate operation.
        let mut input = facts();
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level0, &input),
            A::Inapplicable(R::FingerprintNotTransient)
        );
        input.fingerprint_class = FingerprintClass::RateLimit;
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level0, &input),
            A::Applicable
        );
        input.identical_operation_already_recorded = true;
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level0, &input),
            A::Inapplicable(R::IdenticalOperationRecorded)
        );

        // Level 1: localised.
        let mut input = facts();
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level1, &input),
            A::Inapplicable(R::NotLocalisedToSingleTarget)
        );
        input.failure_localised = true;
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level1, &input),
            A::Applicable
        );

        // Level 2: frontier staleness.
        let mut input = facts();
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level2, &input),
            A::Inapplicable(R::FrontierCurrentAtRevision)
        );
        input.frontier_stale_possible = true;
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level2, &input),
            A::Applicable
        );

        // Level 3: two attempts or role mismatch.
        let mut input = facts();
        input.worker_role_matches_task = true;
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level3, &input),
            A::Inapplicable(R::FewerThanTwoAttemptsAndRoleMatches)
        );
        input.distinct_attempts_for_fingerprint = 2;
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level3, &input),
            A::Applicable
        );
        input.distinct_attempts_for_fingerprint = 0;
        input.worker_role_matches_task = false;
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level3, &input),
            A::Applicable
        );

        // Level 4: structural plus checkpoint plus mutation attribution.
        let mut input = facts();
        input.failure_structural = true;
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level4, &input),
            A::Inapplicable(R::NoKnownGoodCheckpoint)
        );
        input.known_good_checkpoint = Some("checkpoint-1".to_owned());
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level4, &input),
            A::Inapplicable(R::NoKnownGoodCheckpoint)
        );
        input.failing_mutation_attributable_to_checkpoint = true;
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level4, &input),
            A::Applicable
        );
        input.failing_mutation_attributable_to_checkpoint = false;
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level4, &input),
            A::Inapplicable(R::NoKnownGoodCheckpoint)
        );

        // Level 5: model qualifies and routing permitted.
        let mut input = facts();
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level5, &input),
            A::Inapplicable(R::NoAlternativeModelQualifies)
        );
        input.alternative_model_qualifies = true;
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level5, &input),
            A::Inapplicable(R::ModelRoutingDeniedByPolicy)
        );
        input.model_routing_permitted = true;
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level5, &input),
            A::Applicable
        );

        // Level 6: distinct review role.
        let mut input = facts();
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level6, &input),
            A::Inapplicable(R::NoDistinctReviewRole)
        );
        input.required_review_role = Some("Security Reviewer".to_owned());
        input.active_worker_role = Some("Security Reviewer".to_owned());
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level6, &input),
            A::Inapplicable(R::RequiredReviewRoleAlreadyActive)
        );
        input.active_worker_role = Some("Debugging Worker".to_owned());
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level6, &input),
            A::Applicable
        );

        // Level 8: genuinely missing and not obtainable.
        let mut input = facts();
        input.blocking_input_genuinely_missing = true;
        input.automated_level_can_produce_input = true;
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level8, &input),
            A::Inapplicable(R::BlockingInputObtainableAutomatically)
        );
        input.automated_level_can_produce_input = false;
        assert_eq!(
            RecoveryLadder::new(fingerprint()).applicability(RecoveryLevel::Level8, &input),
            A::Applicable
        );
    }

    #[test]
    fn level_four_requires_failing_mutation_attribution() {
        let ladder = RecoveryLadder::new(fingerprint());
        let mut input = facts();
        input.failure_structural = true;
        input.known_good_checkpoint = Some("checkpoint-1".to_owned());
        assert_eq!(
            ladder.applicability(RecoveryLevel::Level4, &input),
            LevelApplicability::Inapplicable(LevelSkipReason::NoKnownGoodCheckpoint)
        );
        input.failing_mutation_attributable_to_checkpoint = true;
        assert_eq!(
            ladder.applicability(RecoveryLevel::Level4, &input),
            LevelApplicability::Applicable
        );
        input.failing_mutation_attributable_to_checkpoint = false;
        assert_eq!(
            ladder.applicability(RecoveryLevel::Level4, &input),
            LevelApplicability::Inapplicable(LevelSkipReason::NoKnownGoodCheckpoint)
        );
    }

    #[test]
    fn level_seven_waits_for_levels_three_through_six() {
        let mut input = facts();
        input.workspace_permits_branch = true;
        let mut ladder = RecoveryLadder::new(fingerprint());
        assert_eq!(
            ladder.applicability(RecoveryLevel::Level7, &input),
            LevelApplicability::Inapplicable(LevelSkipReason::LevelsThreeThroughSixIncomplete)
        );
        for level in [
            RecoveryLevel::Level3,
            RecoveryLevel::Level4,
            RecoveryLevel::Level5,
            RecoveryLevel::Level6,
        ] {
            ladder.dispositions.push((
                level,
                LevelDisposition::Skipped {
                    reason: LevelSkipReason::LowerLevelRemains,
                },
            ));
        }
        assert_eq!(
            ladder.applicability(RecoveryLevel::Level7, &input),
            LevelApplicability::Applicable
        );
        input.isolated_alternative_exists = true;
        assert_eq!(
            ladder.applicability(RecoveryLevel::Level7, &input),
            LevelApplicability::Inapplicable(LevelSkipReason::IsolatedAlternativeExists)
        );
    }

    #[test]
    fn a_branch_decision_is_reached_before_escalation() {
        // Every level below 7 is inapplicable; the workspace permits a branch
        // and no isolated alternative exists yet.
        let mut input = facts();
        input.worker_role_matches_task = true;
        input.workspace_permits_branch = true;
        let mut ladder = RecoveryLadder::new(fingerprint());
        let evaluation = ladder.evaluate(&input);
        assert_eq!(
            evaluation.next.as_ref().map(RecoveryStep::level),
            Some(RecoveryLevel::Level7)
        );
        assert!(matches!(
            evaluation.next,
            Some(RecoveryStep::Branch(BranchProposal { isolated: true, .. }))
        ));
        // Recording the lower skips must not change the selected level: level
        // 7 does not become reachable only after the skips are recorded.
        ladder.record_skips(&evaluation, &input).unwrap();
        let reevaluated = ladder.evaluate(&input);
        assert_eq!(
            reevaluated.next.as_ref().map(RecoveryStep::level),
            Some(RecoveryLevel::Level7)
        );
    }

    #[test]
    fn evaluation_ascends_in_order_and_skips_only_inapplicable_levels() {
        let mut input = facts();
        input.failure_localised = true; // level 1 applicable; level 0 is not transient
        let ladder = RecoveryLadder::new(fingerprint());
        let evaluation = ladder.evaluate(&input);
        assert_eq!(
            evaluation.skipped,
            vec![LevelSkip {
                level: RecoveryLevel::Level0,
                reason: LevelSkipReason::FingerprintNotTransient
            }]
        );
        assert_eq!(
            evaluation.next,
            Some(RecoveryStep::Attempt {
                level: RecoveryLevel::Level1
            })
        );
        assert!(!evaluation.exhausted);
    }

    #[test]
    fn a_backtrack_step_carries_the_checkpoint_and_prior_strategies() {
        let mut input = facts();
        input.worker_role_matches_task = true;
        input.failure_structural = true;
        input.known_good_checkpoint = Some("checkpoint-7".to_owned());
        input.failing_mutation_attributable_to_checkpoint = true;
        let mut ladder = RecoveryLadder::new(fingerprint());
        // Make levels 0-3 inapplicable.
        let evaluation = ladder.evaluate(&input);
        assert_eq!(
            evaluation.next.as_ref().map(RecoveryStep::level),
            Some(RecoveryLevel::Level4)
        );
        match evaluation.next.as_ref().expect("level 4 is next") {
            RecoveryStep::Backtrack(proposal) => {
                assert_eq!(proposal.checkpoint_id, "checkpoint-7");
                assert!(proposal.attempted_strategies.is_empty());
                assert_eq!(proposal.alternative_design, None);
            }
            other => panic!("expected a backtrack, got {other:?}"),
        }
        ladder
            .record_skips(&evaluation, &input)
            .expect("skips are exactly the evaluation");
        assert_eq!(
            ladder.disposition(RecoveryLevel::Level0).unwrap().reason(),
            Some(LevelSkipReason::FingerprintNotTransient)
        );
    }

    #[test]
    fn a_delegate_step_names_the_distinct_review_role() {
        let mut input = facts();
        input.worker_role_matches_task = true;
        input.required_review_role = Some("Architecture Reviewer".to_owned());
        input.active_worker_role = Some("Debugging Worker".to_owned());
        let evaluation = RecoveryLadder::new(fingerprint()).evaluate(&input);
        assert_eq!(
            evaluation.next,
            Some(RecoveryStep::Delegate {
                level: RecoveryLevel::Level6,
                role: "Architecture Reviewer".to_owned()
            })
        );
    }

    #[test]
    fn levels_eight_and_nine_record_requirement_decisions() {
        let mut input = facts();
        input.worker_role_matches_task = true;
        input.blocking_input_genuinely_missing = true;
        let evaluation = RecoveryLadder::new(fingerprint()).evaluate(&input);
        match evaluation.next.expect("level 8 applies") {
            RecoveryStep::Escalate(decision) => {
                assert_eq!(decision.level, RecoveryLevel::Level8);
                assert_eq!(decision.decision, RequirementDecision::UserRequired);
                assert!(decision.automatic_paths_attempted.is_empty());
            }
            other => panic!("expected level 8 escalation, got {other:?}"),
        }

        // With the input obtainable, level 8 is skipped and level 9 applies.
        input.automated_level_can_produce_input = true;
        let evaluation = RecoveryLadder::new(fingerprint()).evaluate(&input);
        assert!(evaluation.skipped.contains(&LevelSkip {
            level: RecoveryLevel::Level8,
            reason: LevelSkipReason::BlockingInputObtainableAutomatically
        }));
        match evaluation.next.expect("level 9 applies") {
            RecoveryStep::Escalate(decision) => {
                assert_eq!(decision.level, RecoveryLevel::Level9);
                assert_eq!(decision.decision, RequirementDecision::Blocked);
            }
            other => panic!("expected level 9 escalation, got {other:?}"),
        }
    }

    #[test]
    fn level_nine_waits_for_every_lower_level() {
        let input = facts();
        let ladder = RecoveryLadder::new(fingerprint());
        assert_eq!(
            ladder.applicability(RecoveryLevel::Level9, &input),
            LevelApplicability::Inapplicable(LevelSkipReason::LowerLevelRemains)
        );
        // Once every lower level is recorded, level 9 applies.
        let mut ladder = ladder;
        for level in RecoveryLevel::ALL
            .into_iter()
            .filter(|level| level.number() < 9)
        {
            ladder.dispositions.push((
                level,
                LevelDisposition::Skipped {
                    reason: LevelSkipReason::LowerLevelRemains,
                },
            ));
        }
        assert_eq!(
            ladder.applicability(RecoveryLevel::Level9, &input),
            LevelApplicability::Applicable
        );
    }

    #[test]
    fn attempts_require_ascending_order_and_material_difference() {
        let mut input = facts();
        input.failure_localised = true;
        let mut ladder = RecoveryLadder::new(fingerprint());
        let evaluation = ladder.evaluate(&input);
        ladder.record_skips(&evaluation, &input).unwrap();

        // A higher level is refused while level 1 is next.
        let higher = attempt(RecoveryLevel::Level4, "checkpoint");
        assert_eq!(
            ladder.record_attempt(higher, &input),
            Err(RecoveryLadderError::AscensionOrderViolation {
                attempted: RecoveryLevel::Level4,
                expected: Some(RecoveryLevel::Level1)
            })
        );

        // The level-1 attempt is accepted.
        ladder
            .record_attempt(attempt(RecoveryLevel::Level1, "read diagnostics"), &input)
            .unwrap();
        assert_eq!(ladder.attempt_count(), 1);

        // The same level cannot run twice, and an equivalent strategy is refused.
        let mut repeat = attempt(RecoveryLevel::Level1, "read diagnostics");
        repeat.level = RecoveryLevel::Level1;
        assert_eq!(
            ladder.record_attempt(repeat, &input),
            Err(RecoveryLadderError::LevelAlreadyRecorded {
                level: RecoveryLevel::Level1
            })
        );
    }

    #[test]
    fn equivalent_strategy_lookup_uses_the_recorded_fingerprint() {
        let mut input = facts();
        input.failure_localised = true;
        let mut ladder = RecoveryLadder::new(fingerprint());
        let evaluation = ladder.evaluate(&input);
        ladder.record_skips(&evaluation, &input).unwrap();
        let first = attempt(RecoveryLevel::Level1, "same approach");
        ladder.record_attempt(first.clone(), &input).unwrap();

        let prior_digest = first.strategy.digest();
        assert_eq!(
            ladder.strategy_already_tried(&first.strategy),
            Some(prior_digest)
        );
        let different = strategy(RecoveryLevel::Level1, "another approach");
        assert_eq!(ladder.strategy_already_tried(&different), None);
        // The recovery level is itself authoritative, so a level-2 strategy
        // with the same prose is materially different.
        let next_level = strategy(RecoveryLevel::Level2, "same approach");
        assert!(next_level.materially_differs_from(&first.strategy));
    }

    #[test]
    fn an_attempt_must_record_its_level_and_differentiation() {
        let mut input = facts();
        input.failure_localised = true;
        let mut ladder = RecoveryLadder::new(fingerprint());
        let evaluation = ladder.evaluate(&input);
        ladder.record_skips(&evaluation, &input).unwrap();

        let mut wrong_level = attempt(RecoveryLevel::Level1, "approach");
        wrong_level.strategy = StrategyFingerprint::for_level(RecoveryLevel::Level2);
        assert!(matches!(
            ladder.record_attempt(wrong_level, &input),
            Err(RecoveryLadderError::LevelDimensionMismatch { .. })
        ));

        let mut no_differentiation = attempt(RecoveryLevel::Level1, "approach");
        no_differentiation.strategy_description = "   ".to_owned();
        assert_eq!(
            ladder.record_attempt(no_differentiation, &input),
            Err(RecoveryLadderError::MissingDifferentiation {
                level: RecoveryLevel::Level1
            })
        );
    }

    #[test]
    fn an_illegal_continuation_is_a_typed_defect() {
        let mut proposal = attempt(RecoveryLevel::Level2, "approach");
        proposal.continuation_decision = ContinuationDecision::Backtrack;
        assert_eq!(
            proposal.validate(),
            Err(RecoveryLadderError::IllegalContinuation {
                decision: ContinuationDecision::Backtrack,
                level: RecoveryLevel::Level2
            })
        );
    }

    #[test]
    fn exhausted_policy_never_terminates_the_goal() {
        let mut input = facts();
        input.failure_localised = true;
        let mut ladder = RecoveryLadder::new(fingerprint());
        // Pretend many attempts happened: the policy bound is reached...
        for level in RecoveryLevel::ALL {
            ladder.dispositions.push((
                level,
                LevelDisposition::Skipped {
                    reason: LevelSkipReason::LowerLevelRemains,
                },
            ));
        }
        for _ in 0..5 {
            ladder.attempts.push(attempt(RecoveryLevel::Level1, "x"));
        }
        assert!(ladder.policy_bound_reached(3));
        // ...but the ladder still proposes an escalation, never a terminate.
        let evaluation = ladder.evaluate(&input);
        assert!(evaluation.next.is_none());
        assert!(evaluation.exhausted);
        // No proposal can carry TERMINATE without a BS §27.10 condition.
        assert!(!ContinuationDecision::Terminate.is_legal(RecoveryLevel::Level9, None));
    }

    #[test]
    fn a_skip_must_match_the_current_evaluation() {
        let input = facts();
        let mut ladder = RecoveryLadder::new(fingerprint());
        assert_eq!(
            ladder.record_skip(
                LevelSkip {
                    level: RecoveryLevel::Level0,
                    reason: LevelSkipReason::IdenticalOperationRecorded
                },
                &input
            ),
            Err(RecoveryLadderError::UnexpectedSkip {
                level: RecoveryLevel::Level0,
                reason: LevelSkipReason::IdenticalOperationRecorded
            })
        );
        ladder
            .record_skip(
                LevelSkip {
                    level: RecoveryLevel::Level0,
                    reason: LevelSkipReason::FingerprintNotTransient,
                },
                &input,
            )
            .unwrap();
        assert!(
            ladder
                .disposition(RecoveryLevel::Level0)
                .unwrap()
                .reason()
                .is_some()
        );
    }

    #[test]
    fn runtime_sub_ladder_selects_by_family() {
        let sub_ladder = AndroidRuntimeSubLadder::new();
        assert_eq!(
            sub_ladder.select(&fingerprint()),
            SubLadderSelection::Enter(RuntimeRung::Reload)
        );
        let mut build = fingerprint();
        build.family = FailureFamily::Compile;
        assert_eq!(
            sub_ladder.select(&build),
            SubLadderSelection::BuildFamilySkipsSubLadder
        );
        let mut provider = fingerprint();
        provider.family = FailureFamily::Provider;
        assert_eq!(
            sub_ladder.select(&provider),
            SubLadderSelection::NotApplicable
        );
    }

    #[test]
    fn an_unchanged_observation_exhausts_the_rung_for_the_fingerprint() {
        let fingerprint = fingerprint();
        let mut sub_ladder = AndroidRuntimeSubLadder::new();
        assert_eq!(
            sub_ladder.record_outcome(&fingerprint, RuntimeRung::Reload, true),
            Ok(SubLadderOutcome::ObservationChanged)
        );
        assert_eq!(
            sub_ladder.select(&fingerprint),
            SubLadderSelection::Enter(RuntimeRung::Reload)
        );
        assert_eq!(
            sub_ladder.record_outcome(&fingerprint, RuntimeRung::Reload, false),
            Ok(SubLadderOutcome::RungExhausted)
        );
        assert_eq!(
            sub_ladder.exhausted_rungs(&fingerprint),
            &[RuntimeRung::Reload]
        );
        assert_eq!(
            sub_ladder.select(&fingerprint),
            SubLadderSelection::Enter(RuntimeRung::Reseed)
        );
        // Out-of-order rungs are refused.
        assert_eq!(
            sub_ladder.record_outcome(&fingerprint, RuntimeRung::Relaunch, false),
            Err(SubLadderError::OutOfOrderRung {
                attempted: RuntimeRung::Relaunch,
                expected: RuntimeRung::Reseed
            })
        );
    }

    #[test]
    fn every_runtime_rung_can_be_exhausted() {
        let fingerprint = fingerprint();
        let mut sub_ladder = AndroidRuntimeSubLadder::new();
        for rung in RuntimeRung::ALL {
            assert_eq!(
                sub_ladder.select(&fingerprint),
                SubLadderSelection::Enter(rung)
            );
            sub_ladder
                .record_outcome(&fingerprint, rung, false)
                .unwrap();
        }
        assert_eq!(
            sub_ladder.select(&fingerprint),
            SubLadderSelection::Exhausted
        );
        // Exhaustion is per fingerprint: another fingerprint still enters.
        let mut other = fingerprint.clone();
        other.error_class = "OTHER".to_owned();
        assert_eq!(
            sub_ladder.select(&other),
            SubLadderSelection::Enter(RuntimeRung::Reload)
        );
    }

    #[test]
    fn progress_is_verified_only_when_a_dimension_improves() {
        assert!(!ProgressMeasurement::default().made_verified_progress());
        assert!(ProgressMeasurement::default().requires_recovery());
        let improvements: [ProgressMeasurement; 6] = [
            ProgressMeasurement {
                passing_tests_delta: 1,
                ..Default::default()
            },
            ProgressMeasurement {
                runtime_errors_resolved: 1,
                ..Default::default()
            },
            ProgressMeasurement {
                conflict_set_reduction: 1,
                ..Default::default()
            },
            ProgressMeasurement {
                environment_setup_succeeded: true,
                ..Default::default()
            },
            ProgressMeasurement {
                artifact_valid: true,
                ..Default::default()
            },
            ProgressMeasurement {
                newly_satisfied_acceptance_conditions: 1,
                ..Default::default()
            },
        ];
        for (index, measurement) in improvements.into_iter().enumerate() {
            assert!(measurement.made_verified_progress(), "dimension {index}");
            assert!(!measurement.requires_recovery());
        }
        // A regression is not progress.
        assert!(
            !ProgressMeasurement {
                passing_tests_delta: -3,
                ..Default::default()
            }
            .made_verified_progress()
        );
    }

    fn transaction(
        checkpoint: &str,
        failure: &str,
        symbols: &[&str],
        before: &[&str],
        after: &[&str],
    ) -> RepairTransaction {
        RepairTransaction {
            checkpoint_id: checkpoint.to_owned(),
            targeted_failure: failure.to_owned(),
            modified_symbol_anchors: symbols.iter().map(|value| (*value).to_owned()).collect(),
            failing_tests_before: before.iter().map(|value| (*value).to_owned()).collect(),
            failing_tests_after: after.iter().map(|value| (*value).to_owned()).collect(),
        }
    }

    #[test]
    fn oscillation_detection_forces_level_four() {
        let mut detector = RepairOscillationDetector::new();
        // Patch 1 targets A: fixes A, breaks B.
        assert_eq!(
            detector.record(transaction(
                "checkpoint-1",
                "failure-A",
                &["symbol.alpha"],
                &["A"],
                &["B"],
            )),
            None
        );
        // Patch 2 targets B: fixes B, restores A.
        let finding = detector
            .record(transaction(
                "checkpoint-2",
                "failure-B",
                &["symbol.beta"],
                &["B"],
                &["A"],
            ))
            .expect("the cycle is detected");
        assert_eq!(finding.forced_level, RecoveryLevel::Level4);
        assert_eq!(
            finding.bypassed_levels,
            vec![RecoveryLevel::Level1, RecoveryLevel::Level2]
        );
        assert_eq!(
            finding.conflicting_tests,
            vec!["A".to_owned(), "B".to_owned()]
        );
        assert_eq!(
            finding.oscillating_symbols,
            vec!["symbol.alpha".to_owned(), "symbol.beta".to_owned()]
        );
        assert_eq!(detector.history().len(), 2);
    }

    #[test]
    fn unrelated_repairs_do_not_oscillate() {
        let mut detector = RepairOscillationDetector::new();
        detector.record(transaction("c1", "failure-A", &["s1"], &["A"], &[]));
        assert_eq!(
            detector.record(transaction("c2", "failure-C", &["s2"], &["C"], &[])),
            None
        );
        // A patch that targets the same failure is not a cycle.
        assert_eq!(
            detector.record(transaction("c3", "failure-A", &["s1"], &[], &["A"])),
            None
        );
    }
}
