//! `ContextCachePolicy` and context-governance records
//! (BS §74, TA §79; `nirman-schemas.md` §3 entry `ContextCachePolicy`).
//!
//! The canonical `ContextCachePolicy` governs compaction and provider
//! caching independently of memory, retrieval, and provider selection. It is
//! the policy that decides *what may be compacted, cached, redacted, or
//! disclosed*, never *how much AI usage is permitted*: `reservedTokenFloor`
//! is a technical capacity reserve, not a usage budget (ADR-218, BS §72).
//!
//! Cache is strictly an optimization, never memory authority (TA §59.8):
//! a cache hit is not an observation, an evidence item, or authoritative
//! state, and cache invalidation is not task failure.

use crate::mode::ContextMode;
use crate::package::{PlacementPlan, RecallProbe, Redaction};

/// Why compaction may run (BS §74).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum CompactionTriggerKind {
    /// Context utilization crossed a threshold.
    #[default]
    ContextUtilizationThreshold,
    /// A phase boundary was reached.
    PhaseBoundary,
    /// The provider signalled a continuation limit.
    ProviderContinuationLimit,
    /// A failure boundary was reached.
    FailureBoundary,
    /// An explicit policy request.
    ExplicitPolicyRequest,
}

impl CompactionTriggerKind {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ContextUtilizationThreshold => "CONTEXT_UTILIZATION_THRESHOLD",
            Self::PhaseBoundary => "PHASE_BOUNDARY",
            Self::ProviderContinuationLimit => "PROVIDER_CONTINUATION_LIMIT",
            Self::FailureBoundary => "FAILURE_BOUNDARY",
            Self::ExplicitPolicyRequest => "EXPLICIT_POLICY_REQUEST",
        }
    }
}

/// One compaction trigger.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CompactionTrigger {
    /// The trigger kind.
    pub kind: CompactionTriggerKind,
    /// The utilization threshold in context units, for the threshold kind.
    ///
    /// This is a technical capacity fraction of the provider's actual
    /// capacity, never a usage budget.
    pub threshold_units: Option<u64>,
}

impl CompactionTrigger {
    /// A threshold trigger.
    pub fn utilization(threshold_units: u64) -> Self {
        Self {
            kind: CompactionTriggerKind::ContextUtilizationThreshold,
            threshold_units: Some(threshold_units),
        }
    }

    /// A phase-boundary trigger.
    pub fn phase_boundary() -> Self {
        Self {
            kind: CompactionTriggerKind::PhaseBoundary,
            threshold_units: None,
        }
    }
}

/// A class of context that compaction and caching must preserve (BS §74).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum ProtectedContextClass {
    /// Active constraints.
    #[default]
    ActiveConstraint,
    /// Locked decisions.
    LockedDecision,
    /// Source and revision identity.
    SourceRevisionIdentity,
    /// Acceptance criteria.
    AcceptanceCriteria,
    /// Evidence lineage.
    EvidenceLineage,
    /// Unresolved failures.
    UnresolvedFailure,
    /// Required tool results.
    RequiredToolResult,
    /// Signing or privacy restrictions.
    SigningOrPrivacyRestriction,
}

impl ProtectedContextClass {
    /// Every protected class, in canonical order.
    pub const ALL: [ProtectedContextClass; 8] = [
        ProtectedContextClass::ActiveConstraint,
        ProtectedContextClass::LockedDecision,
        ProtectedContextClass::SourceRevisionIdentity,
        ProtectedContextClass::AcceptanceCriteria,
        ProtectedContextClass::EvidenceLineage,
        ProtectedContextClass::UnresolvedFailure,
        ProtectedContextClass::RequiredToolResult,
        ProtectedContextClass::SigningOrPrivacyRestriction,
    ];

    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ActiveConstraint => "ACTIVE_CONSTRAINT",
            Self::LockedDecision => "LOCKED_DECISION",
            Self::SourceRevisionIdentity => "SOURCE_REVISION_IDENTITY",
            Self::AcceptanceCriteria => "ACCEPTANCE_CRITERIA",
            Self::EvidenceLineage => "EVIDENCE_LINEAGE",
            Self::UnresolvedFailure => "UNRESOLVED_FAILURE",
            Self::RequiredToolResult => "REQUIRED_TOOL_RESULT",
            Self::SigningOrPrivacyRestriction => "SIGNING_OR_PRIVACY_RESTRICTION",
        }
    }
}

/// Why a cache must be invalidated (BS §74).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum CacheInvalidationEvent {
    /// Project source changed.
    #[default]
    SourceChange,
    /// Policy changed.
    PolicyChange,
    /// Credentials changed.
    CredentialChange,
    /// Provider changed.
    ProviderChange,
    /// Model changed.
    ModelChange,
    /// Tool results changed.
    ToolResultChange,
    /// Evidence was invalidated.
    EvidenceInvalidation,
    /// Privacy classification changed.
    PrivacyClassificationChange,
}

impl CacheInvalidationEvent {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SourceChange => "SOURCE_CHANGE",
            Self::PolicyChange => "POLICY_CHANGE",
            Self::CredentialChange => "CREDENTIAL_CHANGE",
            Self::ProviderChange => "PROVIDER_CHANGE",
            Self::ModelChange => "MODEL_CHANGE",
            Self::ToolResultChange => "TOOL_RESULT_CHANGE",
            Self::EvidenceInvalidation => "EVIDENCE_INVALIDATION",
            Self::PrivacyClassificationChange => "PRIVACY_CLASSIFICATION_CHANGE",
        }
    }
}

/// Where the cache breakpoint sits (BS §53.11, §74).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CacheBreakpointPolicy {
    /// The breakpoint precedes the DENSE block. Must be `true`.
    pub breakpoint_before_dense_block: bool,
    /// Prefix caching is enabled.
    pub prefix_cache_enabled: bool,
}

impl Default for CacheBreakpointPolicy {
    fn default() -> Self {
        Self {
            breakpoint_before_dense_block: true,
            prefix_cache_enabled: true,
        }
    }
}

impl CacheBreakpointPolicy {
    /// The canonical policy: breakpoint before DENSE, prefix caching on.
    pub const fn dense_first() -> Self {
        Self {
            breakpoint_before_dense_block: true,
            prefix_cache_enabled: true,
        }
    }

    /// Whether a cache hit may move DENSE content into the prefix.
    ///
    /// It never may: the DENSE copy is authoritative for the request.
    pub const fn allows_dense_into_prefix(&self) -> bool {
        false
    }
}

/// The identity inputs of a cache key (BS §74).
///
/// Cache reuse is valid only when provider, model, policy, context
/// selection, project revision, relevant files, tool results, and privacy
/// classification are compatible.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CacheKeyInputs {
    /// Provider profile identity.
    pub provider_profile_id: String,
    /// Model identity.
    pub model_id: String,
    /// Policy identity.
    pub policy_id: String,
    /// Hash of the selected context.
    pub context_selection_hash: String,
    /// Project revision.
    pub project_revision: String,
    /// Hash of the relevant files.
    pub relevant_files_hash: String,
    /// Hash of the relevant tool results.
    pub tool_results_hash: String,
    /// Privacy classification.
    pub privacy_classification: String,
}

impl CacheKeyInputs {
    /// Whether every input is populated.
    pub fn is_complete(&self) -> bool {
        [
            &self.provider_profile_id,
            &self.model_id,
            &self.policy_id,
            &self.context_selection_hash,
            &self.project_revision,
            &self.relevant_files_hash,
            &self.tool_results_hash,
            &self.privacy_classification,
        ]
        .iter()
        .all(|value| !value.trim().is_empty())
    }

    /// The deterministic cache key over every identity input.
    pub fn cache_key(&self) -> String {
        use sha2::Digest;
        let parts = [
            ("providerProfileId", self.provider_profile_id.as_str()),
            ("modelId", self.model_id.as_str()),
            ("policyId", self.policy_id.as_str()),
            ("contextSelectionHash", self.context_selection_hash.as_str()),
            ("projectRevision", self.project_revision.as_str()),
            ("relevantFilesHash", self.relevant_files_hash.as_str()),
            ("toolResultsHash", self.tool_results_hash.as_str()),
            (
                "privacyClassification",
                self.privacy_classification.as_str(),
            ),
        ];
        let mut hasher = sha2::Sha256::new();
        for (name, value) in parts {
            hasher.update(name.as_bytes());
            hasher.update(b"=");
            hasher.update(value.len().to_string().as_bytes());
            hasher.update(b":");
            hasher.update(value.as_bytes());
            hasher.update([0xff]);
        }
        let digest = hasher.finalize();
        let mut hex = String::with_capacity(digest.len() * 2);
        for byte in digest {
            use std::fmt::Write;
            let _ = write!(hex, "{byte:02x}");
        }
        hex
    }

    /// The names of the inputs that differ from `other`.
    ///
    /// An empty result means reuse is compatible; any difference means the
    /// cache must miss and be rebuilt from durable state.
    pub fn incompatible_fields(&self, other: &Self) -> Vec<&'static str> {
        let mut fields = Vec::new();
        if self.provider_profile_id != other.provider_profile_id {
            fields.push("providerProfileId");
        }
        if self.model_id != other.model_id {
            fields.push("modelId");
        }
        if self.policy_id != other.policy_id {
            fields.push("policyId");
        }
        if self.context_selection_hash != other.context_selection_hash {
            fields.push("contextSelectionHash");
        }
        if self.project_revision != other.project_revision {
            fields.push("projectRevision");
        }
        if self.relevant_files_hash != other.relevant_files_hash {
            fields.push("relevantFilesHash");
        }
        if self.tool_results_hash != other.tool_results_hash {
            fields.push("toolResultsHash");
        }
        if self.privacy_classification != other.privacy_classification {
            fields.push("privacyClassification");
        }
        fields
    }

    /// Whether `other` may reuse this cache entry.
    pub fn is_compatible_with(&self, other: &Self) -> bool {
        self.incompatible_fields(other).is_empty()
    }
}

/// How redaction is applied (BS §74).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedactionPolicy {
    /// Redact before content enters the cache.
    pub before_cache: bool,
    /// Redact before content is transmitted to the provider.
    pub before_transmission: bool,
    /// The replacement marker.
    pub replacement_marker: String,
}

impl Default for RedactionPolicy {
    fn default() -> Self {
        Self {
            before_cache: true,
            before_transmission: true,
            replacement_marker: "[REDACTED]".to_string(),
        }
    }
}

/// What cache and context telemetry is disclosed (BS §74).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TelemetryDisclosure {
    /// Cache hits are visible in telemetry. Must be `true`.
    pub cache_hits_visible: bool,
    /// Context units are visible.
    pub context_units_visible: bool,
    /// The disclosed field names.
    pub disclosed_fields: Vec<String>,
}

impl Default for TelemetryDisclosure {
    fn default() -> Self {
        Self {
            cache_hits_visible: true,
            context_units_visible: true,
            disclosed_fields: vec![
                "cacheHit".to_string(),
                "contextUnits".to_string(),
                "compactionTrigger".to_string(),
                "invalidationCause".to_string(),
            ],
        }
    }
}

/// A cache outcome.
///
/// None of these outcomes is an observation, an evidence item, or
/// authoritative state (TA §59.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CacheOutcome {
    /// The cache was reused.
    Hit,
    /// The cache was cold or incompatible.
    #[default]
    Miss,
    /// No cache was available.
    Unavailable,
}

impl CacheOutcome {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hit => "HIT",
            Self::Miss => "MISS",
            Self::Unavailable => "UNAVAILABLE",
        }
    }

    /// Whether this outcome is an observation. Never.
    pub const fn is_observation(self) -> bool {
        false
    }
}

/// Why a `ContextCachePolicy` is invalid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CachePolicyError {
    /// A required identity field is empty.
    MissingIdentity,
    /// The cache breakpoint is not before the DENSE block.
    BreakpointAfterDense,
    /// Cache hits are not visible in telemetry.
    CacheHitsHidden,
    /// A mandatory protected class is absent.
    MissingProtectedClass,
    /// A class is both protected and excluded.
    ProtectedAndExcluded,
    /// A cache key input is incomplete.
    IncompleteCacheKey,
    /// Redaction is not applied before transmission.
    RedactionAfterTransmission,
    /// A governance lifecycle transition is not permitted.
    InvalidLifecycleTransition,
}

impl CachePolicyError {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MissingIdentity => "MISSING_IDENTITY",
            Self::BreakpointAfterDense => "BREAKPOINT_AFTER_DENSE",
            Self::CacheHitsHidden => "CACHE_HITS_HIDDEN",
            Self::MissingProtectedClass => "MISSING_PROTECTED_CLASS",
            Self::ProtectedAndExcluded => "PROTECTED_AND_EXCLUDED",
            Self::IncompleteCacheKey => "INCOMPLETE_CACHE_KEY",
            Self::RedactionAfterTransmission => "REDACTION_AFTER_TRANSMISSION",
            Self::InvalidLifecycleTransition => "INVALID_LIFECYCLE_TRANSITION",
        }
    }
}

/// The canonical `ContextCachePolicy` of BS §74.
///
/// Exactly the fifteen canonical fields. Technical capacity only: no field is
/// a token, request, monetary, reasoning, or duration budget.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContextCachePolicy {
    /// `policyId`.
    pub policy_id: String,
    /// `providerProfileId`.
    pub provider_profile_id: String,
    /// `taskId`.
    pub task_id: String,
    /// `contextMode`.
    pub context_mode: ContextMode,
    /// `compactionTriggers`.
    pub compaction_triggers: Vec<CompactionTrigger>,
    /// `reservedTokenFloor`: capacity reserved for required content, never a
    /// usage budget (ADR-218).
    pub reserved_token_floor: u64,
    /// `protectedContextClasses`.
    pub protected_context_classes: Vec<ProtectedContextClass>,
    /// `cacheBreakpointPolicy`.
    pub cache_breakpoint_policy: CacheBreakpointPolicy,
    /// `cacheKeyInputs`.
    pub cache_key_inputs: CacheKeyInputs,
    /// `cacheInvalidationEvents`.
    pub cache_invalidation_events: Vec<CacheInvalidationEvent>,
    /// `redactionPolicy`.
    pub redaction_policy: RedactionPolicy,
    /// `excludedContentClasses`.
    pub excluded_content_classes: Vec<String>,
    /// `telemetryDisclosure`.
    pub telemetry_disclosure: TelemetryDisclosure,
    /// `retention`.
    pub retention: String,
    /// `evidenceIds`.
    pub evidence_ids: Vec<String>,
}

/// The canonical field names of `ContextCachePolicy`, in schema order.
pub const CONTEXT_CACHE_POLICY_FIELDS: [&str; 15] = [
    "policyId",
    "providerProfileId",
    "taskId",
    "contextMode",
    "compactionTriggers",
    "reservedTokenFloor",
    "protectedContextClasses",
    "cacheBreakpointPolicy",
    "cacheKeyInputs",
    "cacheInvalidationEvents",
    "redactionPolicy",
    "excludedContentClasses",
    "telemetryDisclosure",
    "retention",
    "evidenceIds",
];

impl ContextCachePolicy {
    /// The admissible capacity after the technical reserve floor.
    ///
    /// Saturating: a floor larger than the capacity leaves zero admissible
    /// units. It never fails work.
    pub fn admissible_capacity(&self, capacity_units: u64) -> u64 {
        capacity_units.saturating_sub(self.reserved_token_floor)
    }

    /// Validate the policy against the invariants of BS §74 and TA §79.
    pub fn validate(&self) -> Result<(), CachePolicyError> {
        if self.policy_id.trim().is_empty()
            || self.provider_profile_id.trim().is_empty()
            || self.task_id.trim().is_empty()
            || self.retention.trim().is_empty()
        {
            return Err(CachePolicyError::MissingIdentity);
        }
        if !self.cache_breakpoint_policy.breakpoint_before_dense_block {
            return Err(CachePolicyError::BreakpointAfterDense);
        }
        if !self.telemetry_disclosure.cache_hits_visible {
            return Err(CachePolicyError::CacheHitsHidden);
        }
        // BS §74: compaction must preserve all eight protected context
        // classes. A policy that omits any one of them is invalid, and a class
        // that is protected may never also be excluded or evicted for capacity.
        for class in ProtectedContextClass::ALL {
            if !self.protected_context_classes.contains(&class) {
                return Err(CachePolicyError::MissingProtectedClass);
            }
        }
        for class in &self.protected_context_classes {
            if self
                .excluded_content_classes
                .iter()
                .any(|excluded| excluded == class.as_str())
            {
                return Err(CachePolicyError::ProtectedAndExcluded);
            }
        }
        if !self.cache_key_inputs.is_complete() {
            return Err(CachePolicyError::IncompleteCacheKey);
        }
        if !self.redaction_policy.before_transmission {
            return Err(CachePolicyError::RedactionAfterTransmission);
        }
        Ok(())
    }

    /// Whether `event` invalidates this policy's cache.
    pub fn invalidated_by(&self, event: CacheInvalidationEvent) -> bool {
        self.cache_invalidation_events.contains(&event)
    }
}

/// The lifecycle of a context-governance record (TA §79.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum ContextGovernanceState {
    /// The policy is declared.
    #[default]
    Declared,
    /// Content has been selected.
    Selected,
    /// Content was compacted or kept full.
    CompactedOrFull,
    /// Content was cached or intentionally uncached.
    CachedOrUncached,
    /// Content was transmitted.
    Transmitted,
    /// The record was invalidated.
    Invalidated,
}

impl ContextGovernanceState {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Declared => "DECLARED",
            Self::Selected => "SELECTED",
            Self::CompactedOrFull => "COMPACTED_OR_FULL",
            Self::CachedOrUncached => "CACHED_OR_UNCACHED",
            Self::Transmitted => "TRANSMITTED",
            Self::Invalidated => "INVALIDATED",
        }
    }

    /// The states this state may move to.
    pub const fn successors(self) -> &'static [ContextGovernanceState] {
        match self {
            Self::Declared => &[Self::Selected, Self::Invalidated],
            Self::Selected => &[Self::CompactedOrFull, Self::Invalidated],
            Self::CompactedOrFull => &[Self::CachedOrUncached, Self::Invalidated],
            Self::CachedOrUncached => &[Self::Transmitted, Self::Invalidated],
            Self::Transmitted => &[Self::Invalidated],
            Self::Invalidated => &[],
        }
    }

    /// Whether `next` is a permitted transition.
    pub fn can_transition_to(self, next: ContextGovernanceState) -> bool {
        self.successors().contains(&next)
    }

    /// Apply `next`, or refuse it.
    pub fn transition_to(self, next: ContextGovernanceState) -> Result<Self, CachePolicyError> {
        if self.can_transition_to(next) {
            Ok(next)
        } else {
            Err(CachePolicyError::InvalidLifecycleTransition)
        }
    }
}

/// The durable governance record of one provider request (TA §79.1).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContextGovernanceRecord {
    /// The policy that governed the request.
    pub policy_id: String,
    /// The governance lifecycle state.
    pub state: ContextGovernanceState,
    /// Selected content identities.
    pub selected_content: Vec<String>,
    /// Protected content identities.
    pub protected_content: Vec<String>,
    /// The compaction trigger that fired, if any.
    pub compaction_trigger: Option<CompactionTrigger>,
    /// The cache key.
    pub cache_key: String,
    /// Invalidation causes.
    pub invalidation_causes: Vec<CacheInvalidationEvent>,
    /// Redactions applied.
    pub redactions: Vec<Redaction>,
    /// Telemetry disclosures.
    pub telemetry_disclosures: Vec<String>,
    /// Resulting context lineage.
    pub context_lineage: Vec<String>,
    /// The placement plan of the transmitted package.
    pub placement_plan: PlacementPlan,
    /// The post-compaction recall probe result.
    pub post_compaction_recall_probe: Option<RecallProbe>,
    /// The cache outcome.
    pub cache_outcome: CacheOutcome,
}

impl ContextGovernanceRecord {
    /// Whether the record may be transmitted.
    ///
    /// After a compaction the re-projected constraint ledger must be verified
    /// by a passing recall probe before the next consequential step
    /// (BS §74, TA §79.2).
    pub fn transmission_ready(&self) -> bool {
        if self.state != ContextGovernanceState::CachedOrUncached {
            return false;
        }
        match &self.compaction_trigger {
            Some(_) => self
                .post_compaction_recall_probe
                .as_ref()
                .is_some_and(|probe| probe.passed),
            None => true,
        }
    }

    /// Invalidate the record for `cause`.
    pub fn invalidate(&mut self, cause: CacheInvalidationEvent) {
        if !self.invalidation_causes.contains(&cause) {
            self.invalidation_causes.push(cause);
        }
        self.state = ContextGovernanceState::Invalidated;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> ContextCachePolicy {
        ContextCachePolicy {
            policy_id: "p1".into(),
            provider_profile_id: "prov1".into(),
            task_id: "t1".into(),
            context_mode: ContextMode::Semantic,
            compaction_triggers: vec![CompactionTrigger::utilization(1000)],
            reserved_token_floor: 100,
            protected_context_classes: ProtectedContextClass::ALL.to_vec(),
            cache_breakpoint_policy: CacheBreakpointPolicy::dense_first(),
            cache_key_inputs: CacheKeyInputs {
                provider_profile_id: "prov1".into(),
                model_id: "m1".into(),
                policy_id: "p1".into(),
                context_selection_hash: "sel".into(),
                project_revision: "rev1".into(),
                relevant_files_hash: "files".into(),
                tool_results_hash: "tools".into(),
                privacy_classification: "PUBLIC".into(),
            },
            cache_invalidation_events: vec![
                CacheInvalidationEvent::SourceChange,
                CacheInvalidationEvent::PolicyChange,
                CacheInvalidationEvent::PrivacyClassificationChange,
            ],
            redaction_policy: RedactionPolicy::default(),
            excluded_content_classes: vec!["PRIVATE_CONTENT".into()],
            telemetry_disclosure: TelemetryDisclosure::default(),
            retention: "task".into(),
            evidence_ids: vec!["ev1".into()],
        }
    }

    #[test]
    fn canonical_field_list_is_exactly_fifteen() {
        assert_eq!(CONTEXT_CACHE_POLICY_FIELDS.len(), 15);
        assert_eq!(CONTEXT_CACHE_POLICY_FIELDS[3], "contextMode");
        assert_eq!(CONTEXT_CACHE_POLICY_FIELDS[5], "reservedTokenFloor");
        assert_eq!(CONTEXT_CACHE_POLICY_FIELDS[14], "evidenceIds");
        let mut unique = CONTEXT_CACHE_POLICY_FIELDS.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), 15);
    }

    #[test]
    fn a_valid_policy_validates() {
        assert_eq!(policy().validate(), Ok(()));
    }

    #[test]
    fn breakpoint_must_precede_dense_block() {
        let mut policy = policy();
        policy.cache_breakpoint_policy.breakpoint_before_dense_block = false;
        assert_eq!(
            policy.validate(),
            Err(CachePolicyError::BreakpointAfterDense)
        );
        assert!(!policy.cache_breakpoint_policy.allows_dense_into_prefix());
    }

    #[test]
    fn cache_hits_must_be_visible() {
        let mut policy = policy();
        policy.telemetry_disclosure.cache_hits_visible = false;
        assert_eq!(policy.validate(), Err(CachePolicyError::CacheHitsHidden));
    }

    #[test]
    fn constraints_and_decisions_must_be_protected() {
        let mut policy = policy();
        policy
            .protected_context_classes
            .retain(|class| *class != ProtectedContextClass::LockedDecision);
        assert_eq!(
            policy.validate(),
            Err(CachePolicyError::MissingProtectedClass)
        );
    }

    #[test]
    fn all_eight_protected_context_classes_are_mandatory_and_never_evicted_for_capacity() {
        assert_eq!(ProtectedContextClass::ALL.len(), 8);
        let mut tokens: Vec<&str> = ProtectedContextClass::ALL
            .iter()
            .map(|class| class.as_str())
            .collect();
        tokens.sort_unstable();
        tokens.dedup();
        assert_eq!(tokens.len(), 8, "every protected class token is unique");

        for class in ProtectedContextClass::ALL {
            let mut missing = policy();
            missing
                .protected_context_classes
                .retain(|protected| *protected != class);
            assert_eq!(
                missing.validate(),
                Err(CachePolicyError::MissingProtectedClass),
                "{} must be mandatory",
                class.as_str()
            );

            let mut excluded = policy();
            excluded
                .excluded_content_classes
                .push(class.as_str().into());
            assert_eq!(
                excluded.validate(),
                Err(CachePolicyError::ProtectedAndExcluded),
                "{} must never be evicted or excluded for capacity",
                class.as_str()
            );

            let retained = policy();
            assert!(
                retained.protected_context_classes.contains(&class),
                "{} must remain protected",
                class.as_str()
            );
        }
    }

    #[test]
    fn a_class_cannot_be_protected_and_excluded() {
        let mut policy = policy();
        policy
            .excluded_content_classes
            .push("ACTIVE_CONSTRAINT".into());
        assert_eq!(
            policy.validate(),
            Err(CachePolicyError::ProtectedAndExcluded)
        );
    }

    #[test]
    fn redaction_must_precede_transmission() {
        let mut policy = policy();
        policy.redaction_policy.before_transmission = false;
        assert_eq!(
            policy.validate(),
            Err(CachePolicyError::RedactionAfterTransmission)
        );
    }

    #[test]
    fn invalidation_is_declared_by_event() {
        let policy = policy();
        assert!(policy.invalidated_by(CacheInvalidationEvent::SourceChange));
        assert!(!policy.invalidated_by(CacheInvalidationEvent::ModelChange));
    }

    #[test]
    fn cache_reuse_requires_compatible_identity() {
        let base = policy().cache_key_inputs;
        assert!(base.is_compatible_with(&base));
        let mut changed = base.clone();
        changed.project_revision = "rev2".into();
        assert_eq!(base.incompatible_fields(&changed), vec!["projectRevision"]);
        assert!(!base.is_compatible_with(&changed));
        assert_ne!(base.cache_key(), changed.cache_key());
    }

    #[test]
    fn cache_outcome_is_never_an_observation() {
        for outcome in [
            CacheOutcome::Hit,
            CacheOutcome::Miss,
            CacheOutcome::Unavailable,
        ] {
            assert!(!outcome.is_observation());
        }
    }

    #[test]
    fn governance_lifecycle_is_linear_and_invalidatable() {
        let mut state = ContextGovernanceState::Declared;
        for next in [
            ContextGovernanceState::Selected,
            ContextGovernanceState::CompactedOrFull,
            ContextGovernanceState::CachedOrUncached,
            ContextGovernanceState::Transmitted,
            ContextGovernanceState::Invalidated,
        ] {
            state = state.transition_to(next).unwrap();
        }
        assert!(!state.can_transition_to(ContextGovernanceState::Declared));
        assert!(
            ContextGovernanceState::Selected.can_transition_to(ContextGovernanceState::Invalidated)
        );
    }

    #[test]
    fn compaction_requires_a_passing_recall_probe_before_transmission() {
        let mut record = ContextGovernanceRecord {
            state: ContextGovernanceState::CachedOrUncached,
            compaction_trigger: Some(CompactionTrigger::phase_boundary()),
            ..ContextGovernanceRecord::default()
        };
        assert!(!record.transmission_ready());
        record.post_compaction_recall_probe = Some(RecallProbe::new("p", None, true));
        assert!(record.transmission_ready());
        record.post_compaction_recall_probe = Some(RecallProbe::new("p", None, false));
        assert!(!record.transmission_ready());
        record.invalidate(CacheInvalidationEvent::SourceChange);
        assert_eq!(record.state, ContextGovernanceState::Invalidated);
        assert!(!record.transmission_ready());
    }

    #[test]
    fn reserved_floor_is_a_technical_reserve_not_a_budget() {
        let policy = policy();
        assert_eq!(policy.admissible_capacity(1000), 900);
        assert_eq!(policy.admissible_capacity(50), 0);
    }
}
