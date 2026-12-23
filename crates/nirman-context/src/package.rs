//! The canonical `ContextPackage` projection (nirman-schemas.md §1.16,
//! owner BS §53.3).
//!
//! A `ContextPackage` is a derived projection. It holds no authority: it
//! cannot mutate project, task, evidence, preview, artifact, or completion
//! state, and no consumer may treat it as authoritative state. It is
//! revision-bound by construction and carries an integrity hash over its
//! ordered content.

use crate::capacity::{CapacityAllocation, OmittedItem};
use crate::fidelity::Fidelity;
use crate::item::{
    Anchor, AnchorKind, ContextItemKind, ContextRole, EssentialRole, Premise, Provenance,
    SelectionReason,
};

/// One assembled item in a package partition.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContextItem {
    /// Stable item identity.
    pub item_id: String,
    /// What the item is.
    pub kind: ContextItemKind,
    /// The fidelity it was delivered at.
    pub fidelity: Fidelity,
    /// The delivered content.
    pub content: String,
    /// Estimated context units.
    pub units: u64,
    /// Where the item came from.
    pub provenance: Provenance,
    /// Repository path, when path-backed.
    pub path: Option<String>,
    /// Working-set partition.
    pub role: ContextRole,
    /// Why the item may not be reduced, when essential.
    pub essential_role: Option<EssentialRole>,
    /// Why the item was selected.
    pub selection_reason: SelectionReason,
    /// Deterministic selection score.
    pub score: i64,
    /// Anchors the item is bound to.
    pub anchors: Vec<Anchor>,
    /// Premises the item relies on.
    pub premises: Vec<Premise>,
}

impl ContextItem {
    /// Whether this item is protected from reduction, omission, or exclusion.
    ///
    /// Mirrors [`crate::item::ContextItemRef::is_protected`]: the required
    /// partition, an essential role, or a selection reason naming an active
    /// mutation target, interface, or constraint protects the item
    /// (BS §53.3, §53.11; TA §59.3).
    pub fn is_protected(&self) -> bool {
        self.role == ContextRole::Required
            || self.essential_role.is_some()
            || matches!(
                self.selection_reason,
                SelectionReason::RequiredMutationTarget
                    | SelectionReason::RequiredInterface
                    | SelectionReason::ActiveConstraint
            )
    }
}

/// Why an item was excluded from the package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ExclusionReason {
    /// The caller placed the item in the excluded partition.
    #[default]
    ExcludedByRequest,
}

impl ExclusionReason {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ExcludedByRequest => "EXCLUDED_BY_REQUEST",
        }
    }
}

/// One excluded item.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExcludedItem {
    /// The excluded item.
    pub item_id: String,
    /// What the item was.
    pub kind: ContextItemKind,
    /// Repository path, when path-backed.
    pub path: Option<String>,
    /// Why it was excluded.
    pub reason: ExclusionReason,
}

/// One summary entry.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SummaryEntry {
    /// The summarized item.
    pub item_id: String,
    /// The summary text.
    pub text: String,
}

/// One per-item context-unit estimate.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TokenEstimate {
    /// The item.
    pub item_id: String,
    /// Estimated context units.
    pub units: u64,
}

/// Why a redaction was applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RedactionReason {
    /// A secret.
    #[default]
    Secret,
    /// A credential.
    Credential,
    /// Private project content.
    PrivateContent,
}

impl RedactionReason {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Secret => "SECRET",
            Self::Credential => "CREDENTIAL",
            Self::PrivateContent => "PRIVATE_CONTENT",
        }
    }
}

/// One redaction record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Redaction {
    /// The affected item, when the redaction is item-scoped.
    pub item_id: Option<String>,
    /// Why the content was redacted.
    pub reason: RedactionReason,
    /// What replaced the redacted content.
    pub replacement: String,
}

/// One selection score.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SelectionScore {
    /// The item.
    pub item_id: String,
    /// Its deterministic score.
    pub score: i64,
}

/// One fidelity-map entry.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FidelityEntry {
    /// The item.
    pub item_id: String,
    /// Its delivered fidelity.
    pub fidelity: Fidelity,
}

/// One selection-reason entry.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SelectionReasonEntry {
    /// The item.
    pub item_id: String,
    /// Why it was selected.
    pub reason: SelectionReason,
}

/// The empirical state of one project claim (BS §53.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EvidenceFrontierState {
    /// Confirmed by observation.
    Verified,
    /// Previously verified but invalidated upstream.
    #[default]
    Stale,
    /// Claimed or required but not observed.
    Unresolved,
    /// Observation conflicts with the claim.
    Contradicted,
    /// Projected but not validated.
    Predicted,
    /// A mandatory gate item awaiting execution.
    RequiredValidation,
}

impl EvidenceFrontierState {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "VERIFIED",
            Self::Stale => "STALE",
            Self::Unresolved => "UNRESOLVED",
            Self::Contradicted => "CONTRADICTED",
            Self::Predicted => "PREDICTED",
            Self::RequiredValidation => "REQUIRED_VALIDATION",
        }
    }
}

/// One evidence-frontier entry.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EvidenceFrontierEntry {
    /// The claim.
    pub claim_id: String,
    /// Its empirical state.
    pub state: EvidenceFrontierState,
}

/// A physical block of the transmitted request (BS §53.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum PlacementBlock {
    /// Cache-stable prefix.
    #[default]
    CacheStablePrefix,
    /// Sparse breadth block.
    SparseBreadth,
    /// Dense precision block, adjacent to the instruction.
    DensePrecision,
    /// State digest.
    StateDigest,
    /// The instruction.
    Instruction,
}

impl PlacementBlock {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CacheStablePrefix => "CACHE_STABLE_PREFIX",
            Self::SparseBreadth => "SPARSE_BREADTH",
            Self::DensePrecision => "DENSE_PRECISION",
            Self::StateDigest => "STATE_DIGEST",
            Self::Instruction => "INSTRUCTION",
        }
    }
}

/// Where one item was placed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlacementEntry {
    /// The item.
    pub item_id: String,
    /// Its block.
    pub block: PlacementBlock,
    /// Zero-based position within the block.
    pub position: usize,
}

/// The placement plan of one package.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlacementPlan {
    /// One entry per placed item.
    pub entries: Vec<PlacementEntry>,
    /// Units placed in the dense block.
    pub dense_units: u64,
    /// Units placed in the sparse block.
    pub sparse_units: u64,
}

/// Whether an item is expected to be attendable where it was placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AttendabilityState {
    /// Expected to be reliably recalled.
    ExpectedReliable,
    /// Expected to be partially recalled.
    ExpectedDegraded,
    /// No profile evidence.
    #[default]
    Unknown,
}

impl AttendabilityState {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ExpectedReliable => "EXPECTED_RELIABLE",
            Self::ExpectedDegraded => "EXPECTED_DEGRADED",
            Self::Unknown => "UNKNOWN",
        }
    }
}

/// One attendability-map entry.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AttendabilityEntry {
    /// The item.
    pub item_id: String,
    /// The expected attendability.
    pub state: AttendabilityState,
}

/// One deterministic recall probe.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RecallProbe {
    /// Probe identity.
    pub probe_id: String,
    /// The item the probe targets, or `None` for a package-wide probe.
    pub target_item_id: Option<String>,
    /// Whether the probe passed.
    pub passed: bool,
}

impl RecallProbe {
    /// A probe with a known outcome.
    pub fn new(probe_id: impl Into<String>, target_item_id: Option<String>, passed: bool) -> Self {
        Self {
            probe_id: probe_id.into(),
            target_item_id,
            passed,
        }
    }

    /// Whether this probe covers `item_id`.
    pub fn covers(&self, item_id: &str) -> bool {
        self.passed
            && self
                .target_item_id
                .as_deref()
                .is_none_or(|target| target == item_id)
    }
}

/// The result of the attention check of BS §53.11.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AttentionGate {
    /// Whether every required or mutation-target item is reliable or probed.
    pub satisfied: bool,
    /// Items that are neither reliable nor covered by a passing probe.
    pub unreliable_required: Vec<String>,
    /// Items covered by a passing probe.
    pub covered_by_probe: Vec<String>,
}

/// The provider attention inputs available to assembly.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AttentionBudget {
    /// The `AttentionReliabilityProfile` reference, when one exists.
    pub profile_ref: Option<String>,
    /// The measured reliable literal span, in context units.
    pub reliable_literal_span_units: Option<u64>,
}

impl AttentionBudget {
    /// No profile: every attendability state is `UNKNOWN`.
    pub fn unprofiled() -> Self {
        Self::default()
    }

    /// A profiled model.
    pub fn profiled(
        profile_ref: impl Into<String>,
        reliable_literal_span_units: Option<u64>,
    ) -> Self {
        Self {
            profile_ref: Some(profile_ref.into()),
            reliable_literal_span_units,
        }
    }
}

/// The canonical `ContextPackage` (nirman-schemas.md §1.16).
///
/// Derived projection, no authority. All `snake_case` Rust fields correspond
/// to the canonical `camelCase` field list, in canonical order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContextPackage {
    /// `contextId` field of the canonical record.
    pub context_id: String,
    /// `contextRevision` field of the canonical record.
    pub context_revision: String,
    /// `goalRevision` field of the canonical record.
    pub goal_revision: String,
    /// `planRevision` field of the canonical record.
    pub plan_revision: String,
    /// `projectRevision` field of the canonical record.
    pub project_revision: String,
    /// `evidenceRevision` field of the canonical record.
    pub evidence_revision: String,
    /// `workingSetId` field of the canonical record.
    pub working_set_id: String,
    /// `requiredItems` field of the canonical record.
    pub required_items: Vec<ContextItem>,
    /// `activeItems` field of the canonical record.
    pub active_items: Vec<ContextItem>,
    /// `supportingItems` field of the canonical record.
    pub supporting_items: Vec<ContextItem>,
    /// `historicalItems` field of the canonical record.
    pub historical_items: Vec<ContextItem>,
    /// `excludedItems` field of the canonical record.
    pub excluded_items: Vec<ExcludedItem>,
    /// `includedPaths` field of the canonical record.
    pub included_paths: Vec<String>,
    /// `excludedPaths` field of the canonical record.
    pub excluded_paths: Vec<String>,
    /// `summaries` field of the canonical record.
    pub summaries: Vec<SummaryEntry>,
    /// `tokenEstimates` field of the canonical record.
    pub token_estimates: Vec<TokenEstimate>,
    /// `redactions` field of the canonical record.
    pub redactions: Vec<Redaction>,
    /// `selectionScores` field of the canonical record.
    pub selection_scores: Vec<SelectionScore>,
    /// `fidelityMap` field of the canonical record.
    pub fidelity_map: Vec<FidelityEntry>,
    /// `semanticAnchors` field of the canonical record.
    pub semantic_anchors: Vec<String>,
    /// `temporalAnchors` field of the canonical record.
    pub temporal_anchors: Vec<String>,
    /// `evidenceFrontier` field of the canonical record.
    pub evidence_frontier: Vec<EvidenceFrontierEntry>,
    /// `uncertainties` field of the canonical record.
    pub uncertainties: Vec<String>,
    /// `failureFingerprints` field of the canonical record.
    pub failure_fingerprints: Vec<String>,
    /// `capacityAllocation` field of the canonical record.
    pub capacity_allocation: CapacityAllocation,
    /// `selectionReasons` field of the canonical record.
    pub selection_reasons: Vec<SelectionReasonEntry>,
    /// `omittedForCapacity` field of the canonical record.
    pub omitted_for_capacity: Vec<OmittedItem>,
    /// `attentionProfileRef` field of the canonical record.
    pub attention_profile_ref: Option<String>,
    /// `placementPlan` field of the canonical record.
    pub placement_plan: PlacementPlan,
    /// `attendabilityMap` field of the canonical record.
    pub attendability_map: Vec<AttendabilityEntry>,
    /// `recallProbes` field of the canonical record.
    pub recall_probes: Vec<RecallProbe>,
    /// `cacheReferences` field of the canonical record.
    pub cache_references: Vec<String>,
    /// `integrityHash` field of the canonical record.
    pub integrity_hash: String,
}

/// The canonical field names of `ContextPackage`, in schema order.
pub const CONTEXT_PACKAGE_FIELDS: [&str; 33] = [
    "contextId",
    "contextRevision",
    "goalRevision",
    "planRevision",
    "projectRevision",
    "evidenceRevision",
    "workingSetId",
    "requiredItems",
    "activeItems",
    "supportingItems",
    "historicalItems",
    "excludedItems",
    "includedPaths",
    "excludedPaths",
    "summaries",
    "tokenEstimates",
    "redactions",
    "selectionScores",
    "fidelityMap",
    "semanticAnchors",
    "temporalAnchors",
    "evidenceFrontier",
    "uncertainties",
    "failureFingerprints",
    "capacityAllocation",
    "selectionReasons",
    "omittedForCapacity",
    "attentionProfileRef",
    "placementPlan",
    "attendabilityMap",
    "recallProbes",
    "cacheReferences",
    "integrityHash",
];

impl ContextPackage {
    /// Every included item, in canonical partition order.
    pub fn all_items(&self) -> impl Iterator<Item = &ContextItem> {
        self.required_items
            .iter()
            .chain(self.active_items.iter())
            .chain(self.supporting_items.iter())
            .chain(self.historical_items.iter())
    }

    /// Recompute the integrity hash over the ordered package content.
    ///
    /// Every canonical field is covered, in `nirman-schemas.md` §1.16 order,
    /// except [`Self::integrity_hash`] itself. Each value is length-prefixed
    /// so no two distinct packages encode to the same byte stream, and the
    /// digest is SHA-256: BS §53.7 requires the package to be
    /// "cryptographically and revision-bound". The stored
    /// [`Self::integrity_hash`] field is not an input, so
    /// `recompute_integrity_hash() == integrity_hash` holds exactly when the
    /// package is unmodified.
    pub fn recompute_integrity_hash(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        push_field(&mut parts, "contextId", &self.context_id);
        push_field(&mut parts, "contextRevision", &self.context_revision);
        push_field(&mut parts, "goalRevision", &self.goal_revision);
        push_field(&mut parts, "planRevision", &self.plan_revision);
        push_field(&mut parts, "projectRevision", &self.project_revision);
        push_field(&mut parts, "evidenceRevision", &self.evidence_revision);
        push_field(&mut parts, "workingSetId", &self.working_set_id);
        push_items(&mut parts, "requiredItems", &self.required_items);
        push_items(&mut parts, "activeItems", &self.active_items);
        push_items(&mut parts, "supportingItems", &self.supporting_items);
        push_items(&mut parts, "historicalItems", &self.historical_items);
        push_u64(
            &mut parts,
            "excludedItems.len",
            self.excluded_items.len() as u64,
        );
        for (index, item) in self.excluded_items.iter().enumerate() {
            push_field(
                &mut parts,
                &field_at("excludedItems", index, "itemId"),
                &item.item_id,
            );
            push_field(
                &mut parts,
                &field_at("excludedItems", index, "kind"),
                item.kind.as_str(),
            );
            push_opt_str(
                &mut parts,
                &field_at("excludedItems", index, "path"),
                item.path.as_deref(),
            );
            push_field(
                &mut parts,
                &field_at("excludedItems", index, "reason"),
                item.reason.as_str(),
            );
        }
        push_strings(&mut parts, "includedPaths", &self.included_paths);
        push_strings(&mut parts, "excludedPaths", &self.excluded_paths);
        push_u64(&mut parts, "summaries.len", self.summaries.len() as u64);
        for (index, summary) in self.summaries.iter().enumerate() {
            push_field(
                &mut parts,
                &field_at("summaries", index, "itemId"),
                &summary.item_id,
            );
            push_field(
                &mut parts,
                &field_at("summaries", index, "text"),
                &summary.text,
            );
        }
        push_u64(
            &mut parts,
            "tokenEstimates.len",
            self.token_estimates.len() as u64,
        );
        for (index, estimate) in self.token_estimates.iter().enumerate() {
            push_field(
                &mut parts,
                &field_at("tokenEstimates", index, "itemId"),
                &estimate.item_id,
            );
            push_u64(
                &mut parts,
                &field_at("tokenEstimates", index, "units"),
                estimate.units,
            );
        }
        push_u64(&mut parts, "redactions.len", self.redactions.len() as u64);
        for (index, redaction) in self.redactions.iter().enumerate() {
            push_opt_str(
                &mut parts,
                &field_at("redactions", index, "itemId"),
                redaction.item_id.as_deref(),
            );
            push_field(
                &mut parts,
                &field_at("redactions", index, "reason"),
                redaction.reason.as_str(),
            );
            push_field(
                &mut parts,
                &field_at("redactions", index, "replacement"),
                &redaction.replacement,
            );
        }
        push_u64(
            &mut parts,
            "selectionScores.len",
            self.selection_scores.len() as u64,
        );
        for (index, score) in self.selection_scores.iter().enumerate() {
            push_field(
                &mut parts,
                &field_at("selectionScores", index, "itemId"),
                &score.item_id,
            );
            push_i64(
                &mut parts,
                &field_at("selectionScores", index, "score"),
                score.score,
            );
        }
        push_u64(
            &mut parts,
            "fidelityMap.len",
            self.fidelity_map.len() as u64,
        );
        for (index, fidelity) in self.fidelity_map.iter().enumerate() {
            push_field(
                &mut parts,
                &field_at("fidelityMap", index, "itemId"),
                &fidelity.item_id,
            );
            push_field(
                &mut parts,
                &field_at("fidelityMap", index, "fidelity"),
                fidelity.fidelity.as_str(),
            );
        }
        push_strings(&mut parts, "semanticAnchors", &self.semantic_anchors);
        push_strings(&mut parts, "temporalAnchors", &self.temporal_anchors);
        push_u64(
            &mut parts,
            "evidenceFrontier.len",
            self.evidence_frontier.len() as u64,
        );
        for (index, frontier) in self.evidence_frontier.iter().enumerate() {
            push_field(
                &mut parts,
                &field_at("evidenceFrontier", index, "claimId"),
                &frontier.claim_id,
            );
            push_field(
                &mut parts,
                &field_at("evidenceFrontier", index, "state"),
                frontier.state.as_str(),
            );
        }
        push_strings(&mut parts, "uncertainties", &self.uncertainties);
        push_strings(
            &mut parts,
            "failureFingerprints",
            &self.failure_fingerprints,
        );
        push_capacity_allocation(&mut parts, &self.capacity_allocation);
        push_u64(
            &mut parts,
            "selectionReasons.len",
            self.selection_reasons.len() as u64,
        );
        for (index, reason) in self.selection_reasons.iter().enumerate() {
            push_field(
                &mut parts,
                &field_at("selectionReasons", index, "itemId"),
                &reason.item_id,
            );
            push_field(
                &mut parts,
                &field_at("selectionReasons", index, "reason"),
                reason.reason.as_str(),
            );
        }
        push_u64(
            &mut parts,
            "omittedForCapacity.len",
            self.omitted_for_capacity.len() as u64,
        );
        for (index, omitted) in self.omitted_for_capacity.iter().enumerate() {
            push_field(
                &mut parts,
                &field_at("omittedForCapacity", index, "itemId"),
                &omitted.item_id,
            );
            push_field(
                &mut parts,
                &field_at("omittedForCapacity", index, "fidelity"),
                omitted.fidelity.as_str(),
            );
            push_u64(
                &mut parts,
                &field_at("omittedForCapacity", index, "units"),
                omitted.units,
            );
            push_field(
                &mut parts,
                &field_at("omittedForCapacity", index, "reason"),
                omitted.reason.as_str(),
            );
        }
        push_opt_str(
            &mut parts,
            "attentionProfileRef",
            self.attention_profile_ref.as_deref(),
        );
        push_u64(
            &mut parts,
            "placementPlan.entries.len",
            self.placement_plan.entries.len() as u64,
        );
        for (index, placement) in self.placement_plan.entries.iter().enumerate() {
            push_field(
                &mut parts,
                &field_at("placementPlan.entries", index, "itemId"),
                &placement.item_id,
            );
            push_field(
                &mut parts,
                &field_at("placementPlan.entries", index, "block"),
                placement.block.as_str(),
            );
            push_u64(
                &mut parts,
                &field_at("placementPlan.entries", index, "position"),
                placement.position as u64,
            );
        }
        push_u64(
            &mut parts,
            "placementPlan.denseUnits",
            self.placement_plan.dense_units,
        );
        push_u64(
            &mut parts,
            "placementPlan.sparseUnits",
            self.placement_plan.sparse_units,
        );
        push_u64(
            &mut parts,
            "attendabilityMap.len",
            self.attendability_map.len() as u64,
        );
        for (index, entry) in self.attendability_map.iter().enumerate() {
            push_field(
                &mut parts,
                &field_at("attendabilityMap", index, "itemId"),
                &entry.item_id,
            );
            push_field(
                &mut parts,
                &field_at("attendabilityMap", index, "state"),
                entry.state.as_str(),
            );
        }
        push_u64(
            &mut parts,
            "recallProbes.len",
            self.recall_probes.len() as u64,
        );
        for (index, probe) in self.recall_probes.iter().enumerate() {
            push_field(
                &mut parts,
                &field_at("recallProbes", index, "probeId"),
                &probe.probe_id,
            );
            push_opt_str(
                &mut parts,
                &field_at("recallProbes", index, "targetItemId"),
                probe.target_item_id.as_deref(),
            );
            push_bool(
                &mut parts,
                &field_at("recallProbes", index, "passed"),
                probe.passed,
            );
        }
        push_strings(&mut parts, "cacheReferences", &self.cache_references);
        sha256_hex(&parts)
    }

    /// Whether the stored integrity hash still matches the content.
    pub fn integrity_is_valid(&self) -> bool {
        self.integrity_hash == self.recompute_integrity_hash()
    }

    /// The BS §53.11 attention check over this package.
    ///
    /// Every protected item (required context, essential roles, and items
    /// selected as mutation targets, interfaces, or active constraints) must
    /// be `EXPECTED_RELIABLE` or covered by a passing recall probe. Presence
    /// in the package is necessary; attendability is what this gate checks.
    pub fn attention_gate(&self) -> AttentionGate {
        let mut unreliable_required: Vec<String> = Vec::new();
        let mut covered_by_probe: Vec<String> = Vec::new();
        for item in self.all_items() {
            if !item.is_protected() {
                continue;
            }
            let state = self
                .attendability_map
                .iter()
                .find(|entry| entry.item_id == item.item_id)
                .map_or(AttendabilityState::Unknown, |entry| entry.state);
            if state == AttendabilityState::ExpectedReliable {
                continue;
            }
            if self
                .recall_probes
                .iter()
                .any(|probe| probe.covers(&item.item_id))
            {
                covered_by_probe.push(item.item_id.clone());
            } else {
                unreliable_required.push(item.item_id.clone());
            }
        }
        AttentionGate {
            satisfied: unreliable_required.is_empty(),
            unreliable_required,
            covered_by_probe,
        }
    }
}

/// Deterministic placement of assembled items (BS §53.11).
pub fn plan_placement(items: &[ContextItem]) -> PlacementPlan {
    let mut entries: Vec<PlacementEntry> = Vec::new();
    let mut dense_position = 0;
    let mut sparse_position = 0;
    let mut dense_units = 0;
    let mut sparse_units = 0;
    for item in items {
        // The DENSE block carries active task state, EXACT mutation targets,
        // and interfaces (BS §53.11), so a protected item is never placed in
        // the SPARSE breadth block whatever partition it arrived in.
        let block = match item.role {
            ContextRole::Required | ContextRole::Active => PlacementBlock::DensePrecision,
            ContextRole::Supporting | ContextRole::Historical => {
                if item.is_protected() {
                    PlacementBlock::DensePrecision
                } else {
                    PlacementBlock::SparseBreadth
                }
            }
            ContextRole::Excluded => continue,
        };
        let position = match block {
            PlacementBlock::DensePrecision => {
                dense_units += item.units;
                let position = dense_position;
                dense_position += 1;
                position
            }
            PlacementBlock::SparseBreadth => {
                sparse_units += item.units;
                let position = sparse_position;
                sparse_position += 1;
                position
            }
            PlacementBlock::CacheStablePrefix
            | PlacementBlock::StateDigest
            | PlacementBlock::Instruction => continue,
        };
        entries.push(PlacementEntry {
            item_id: item.item_id.clone(),
            block,
            position,
        });
    }
    PlacementPlan {
        entries,
        dense_units,
        sparse_units,
    }
}

/// Deterministic attendability mapping from placement and attention profile.
pub fn plan_attendability(
    items: &[ContextItem],
    placement: &PlacementPlan,
    attention: &AttentionBudget,
) -> Vec<AttendabilityEntry> {
    let dense_fits = attention
        .reliable_literal_span_units
        .is_some_and(|span| placement.dense_units <= span);
    items
        .iter()
        .filter_map(|item| {
            let entry = placement
                .entries
                .iter()
                .find(|entry| entry.item_id == item.item_id)?;
            let state = if attention.profile_ref.is_none() {
                AttendabilityState::Unknown
            } else {
                match entry.block {
                    PlacementBlock::DensePrecision => {
                        if dense_fits {
                            AttendabilityState::ExpectedReliable
                        } else {
                            AttendabilityState::ExpectedDegraded
                        }
                    }
                    PlacementBlock::SparseBreadth => AttendabilityState::ExpectedDegraded,
                    PlacementBlock::CacheStablePrefix
                    | PlacementBlock::StateDigest
                    | PlacementBlock::Instruction => AttendabilityState::Unknown,
                }
            };
            Some(AttendabilityEntry {
                item_id: item.item_id.clone(),
                state,
            })
        })
        .collect()
}

/// Collect the semantic and temporal anchor ids of assembled items.
pub fn collect_anchors(items: &[ContextItem]) -> (Vec<String>, Vec<String>) {
    let mut semantic: Vec<String> = Vec::new();
    let mut temporal: Vec<String> = Vec::new();
    for item in items {
        for anchor in &item.anchors {
            let target = match anchor.kind {
                AnchorKind::Semantic => &mut semantic,
                AnchorKind::Temporal => &mut temporal,
                AnchorKind::Evidence => continue,
            };
            if !target.iter().any(|existing| existing == &anchor.anchor_id) {
                target.push(anchor.anchor_id.clone());
            }
        }
    }
    (semantic, temporal)
}

fn field_at(collection: &str, index: usize, field: &str) -> String {
    format!("{collection}[{index}].{field}")
}

/// Push one length-prefixed string field. The prefix makes the encoding
/// injective: no value can absorb the separator or the following field name.
fn push_field(parts: &mut Vec<String>, name: &str, value: &str) {
    parts.push(format!("{name}={}:{value}", value.len()));
}

fn push_u64(parts: &mut Vec<String>, name: &str, value: u64) {
    parts.push(format!("{name}=u{value}"));
}

fn push_i64(parts: &mut Vec<String>, name: &str, value: i64) {
    parts.push(format!("{name}=i{value}"));
}

fn push_bool(parts: &mut Vec<String>, name: &str, value: bool) {
    parts.push(format!("{name}=b{value}"));
}

fn push_opt_u64(parts: &mut Vec<String>, name: &str, value: Option<u64>) {
    match value {
        Some(value) => push_u64(parts, name, value),
        None => parts.push(format!("{name}=none")),
    }
}

fn push_opt_str(parts: &mut Vec<String>, name: &str, value: Option<&str>) {
    match value {
        Some(value) => push_field(parts, name, value),
        None => parts.push(format!("{name}=none")),
    }
}

fn push_strings(parts: &mut Vec<String>, name: &str, values: &[String]) {
    push_u64(parts, &format!("{name}.len"), values.len() as u64);
    for (index, value) in values.iter().enumerate() {
        push_field(parts, &format!("{name}[{index}]"), value);
    }
}

fn push_items(parts: &mut Vec<String>, name: &str, items: &[ContextItem]) {
    push_u64(parts, &format!("{name}.len"), items.len() as u64);
    for (index, item) in items.iter().enumerate() {
        push_context_item(parts, &format!("{name}[{index}]"), item);
    }
}

fn push_context_item(parts: &mut Vec<String>, name: &str, item: &ContextItem) {
    push_field(parts, &format!("{name}.itemId"), &item.item_id);
    push_field(parts, &format!("{name}.kind"), item.kind.as_str());
    push_field(parts, &format!("{name}.fidelity"), item.fidelity.as_str());
    push_field(parts, &format!("{name}.content"), &item.content);
    push_u64(parts, &format!("{name}.units"), item.units);
    push_field(
        parts,
        &format!("{name}.provenance.source"),
        item.provenance.source.as_str(),
    );
    push_field(
        parts,
        &format!("{name}.provenance.sourceId"),
        &item.provenance.source_id,
    );
    push_strings(
        parts,
        &format!("{name}.provenance.sourceEventIds"),
        &item.provenance.source_event_ids,
    );
    push_field(
        parts,
        &format!("{name}.provenance.projectRevision"),
        &item.provenance.project_revision,
    );
    push_field(
        parts,
        &format!("{name}.provenance.contentHash"),
        &item.provenance.content_hash,
    );
    push_opt_str(parts, &format!("{name}.path"), item.path.as_deref());
    push_field(parts, &format!("{name}.role"), item.role.as_str());
    push_opt_str(
        parts,
        &format!("{name}.essentialRole"),
        item.essential_role.map(EssentialRole::as_str),
    );
    push_field(
        parts,
        &format!("{name}.selectionReason"),
        item.selection_reason.as_str(),
    );
    push_i64(parts, &format!("{name}.score"), item.score);
    push_u64(
        parts,
        &format!("{name}.anchors.len"),
        item.anchors.len() as u64,
    );
    for (index, anchor) in item.anchors.iter().enumerate() {
        let prefix = format!("{name}.anchors[{index}]");
        push_field(parts, &format!("{prefix}.anchorId"), &anchor.anchor_id);
        push_field(
            parts,
            &format!("{prefix}.contentHash"),
            &anchor.content_hash,
        );
        push_field(parts, &format!("{prefix}.kind"), anchor.kind.as_str());
    }
    push_u64(
        parts,
        &format!("{name}.premises.len"),
        item.premises.len() as u64,
    );
    for (index, premise) in item.premises.iter().enumerate() {
        let prefix = format!("{name}.premises[{index}]");
        push_field(parts, &format!("{prefix}.symbolId"), &premise.symbol_id);
        push_field(
            parts,
            &format!("{prefix}.declaredRevision"),
            &premise.declared_revision,
        );
        push_field(
            parts,
            &format!("{prefix}.signatureHash"),
            &premise.signature_hash,
        );
    }
}

fn push_capacity_allocation(parts: &mut Vec<String>, allocation: &CapacityAllocation) {
    push_opt_u64(
        parts,
        "capacityAllocation.declaredCapacityUnits",
        allocation.declared_capacity_units,
    );
    push_u64(
        parts,
        "capacityAllocation.requiredUnits",
        allocation.required_units,
    );
    push_u64(parts, "capacityAllocation.usedUnits", allocation.used_units);
    push_bool(parts, "capacityAllocation.exceeded", allocation.exceeded);
    push_u64(
        parts,
        "capacityAllocation.reductions.len",
        allocation.reductions.len() as u64,
    );
    for (index, reduction) in allocation.reductions.iter().enumerate() {
        push_field(
            parts,
            &field_at("capacityAllocation.reductions", index, "itemId"),
            &reduction.item_id,
        );
        push_field(
            parts,
            &field_at("capacityAllocation.reductions", index, "from"),
            reduction.from.as_str(),
        );
        push_field(
            parts,
            &field_at("capacityAllocation.reductions", index, "to"),
            reduction.to.as_str(),
        );
        push_u64(
            parts,
            &field_at("capacityAllocation.reductions", index, "unitsBefore"),
            reduction.units_before,
        );
        push_u64(
            parts,
            &field_at("capacityAllocation.reductions", index, "unitsAfter"),
            reduction.units_after,
        );
    }
}

fn sha256_hex(parts: &[String]) -> String {
    use sha2::Digest;
    let mut hasher = sha2::Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
        // 0xff never occurs in valid UTF-8, so it separates parts unambiguously.
        hasher.update([0xff]);
    }
    hex(&hasher.finalize())
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capacity::{FidelityReduction, OmittedItem};
    use crate::fidelity::FidelityContent;
    use crate::item::{ContextItemRef, ProvenanceSource, SelectionReason};

    fn assembled_item(
        id: &str,
        role: ContextRole,
        fidelity: Fidelity,
        content: &str,
    ) -> ContextItem {
        ContextItem {
            item_id: id.to_string(),
            kind: ContextItemKind::File,
            fidelity,
            content: content.to_string(),
            units: crate::fidelity::estimate_units(content),
            provenance: Provenance::new(ProvenanceSource::Ledger, "e1", "r1", "h1"),
            path: None,
            role,
            essential_role: None,
            selection_reason: SelectionReason::ExplicitReference,
            score: 0,
            anchors: Vec::new(),
            premises: Vec::new(),
        }
    }

    #[test]
    fn field_list_matches_the_canonical_schema() {
        assert_eq!(CONTEXT_PACKAGE_FIELDS.len(), 33);
        assert_eq!(CONTEXT_PACKAGE_FIELDS[0], "contextId");
        assert_eq!(CONTEXT_PACKAGE_FIELDS[6], "workingSetId");
        assert_eq!(CONTEXT_PACKAGE_FIELDS[32], "integrityHash");
        let mut unique = CONTEXT_PACKAGE_FIELDS.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), 33, "canonical field names are unique");
    }

    #[test]
    fn integrity_hash_is_stable_and_content_sensitive() {
        let mut package = ContextPackage {
            context_id: "c1".into(),
            context_revision: "r1".into(),
            goal_revision: "g1".into(),
            plan_revision: "p1".into(),
            project_revision: "pr1".into(),
            evidence_revision: "e1".into(),
            working_set_id: "w1".into(),
            required_items: vec![assembled_item(
                "a",
                ContextRole::Required,
                Fidelity::Exact,
                "alpha",
            )],
            ..ContextPackage::default()
        };
        package.integrity_hash = package.recompute_integrity_hash();
        assert!(package.integrity_is_valid());
        let original = package.integrity_hash.clone();
        package.required_items[0].content = "beta".into();
        assert!(!package.integrity_is_valid());
        assert_ne!(package.recompute_integrity_hash(), original);
    }

    #[test]
    fn placement_sends_required_and_active_dense() {
        let items = vec![
            assembled_item("req", ContextRole::Required, Fidelity::Exact, "r"),
            assembled_item("sup", ContextRole::Supporting, Fidelity::Semantic, "s"),
            assembled_item("hist", ContextRole::Historical, Fidelity::Summary, "h"),
        ];
        let placement = plan_placement(&items);
        let block = |id: &str| {
            placement
                .entries
                .iter()
                .find(|entry| entry.item_id == id)
                .unwrap()
                .block
        };
        assert_eq!(block("req"), PlacementBlock::DensePrecision);
        assert_eq!(block("sup"), PlacementBlock::SparseBreadth);
        assert_eq!(block("hist"), PlacementBlock::SparseBreadth);
    }

    #[test]
    fn unprofiled_attention_is_unknown_and_gate_reports_unreliable() {
        let items = vec![assembled_item(
            "req",
            ContextRole::Required,
            Fidelity::Exact,
            "r",
        )];
        let placement = plan_placement(&items);
        let map = plan_attendability(&items, &placement, &AttentionBudget::unprofiled());
        assert_eq!(map[0].state, AttendabilityState::Unknown);
        let package = ContextPackage {
            required_items: items,
            attendability_map: map,
            placement_plan: placement,
            ..ContextPackage::default()
        };
        let gate = package.attention_gate();
        assert!(!gate.satisfied);
        assert_eq!(gate.unreliable_required, vec!["req".to_string()]);
    }

    #[test]
    fn passing_probe_covers_an_unreliable_required_item() {
        let items = vec![assembled_item(
            "req",
            ContextRole::Required,
            Fidelity::Exact,
            "r",
        )];
        let placement = plan_placement(&items);
        let map = plan_attendability(&items, &placement, &AttentionBudget::unprofiled());
        let package = ContextPackage {
            required_items: items,
            attendability_map: map,
            placement_plan: placement,
            recall_probes: vec![RecallProbe::new("p1", Some("req".into()), true)],
            ..ContextPackage::default()
        };
        let gate = package.attention_gate();
        assert!(gate.satisfied);
        assert_eq!(gate.covered_by_probe, vec!["req".to_string()]);
    }

    #[test]
    fn profiled_dense_block_within_span_is_reliable() {
        let items = vec![assembled_item(
            "req",
            ContextRole::Required,
            Fidelity::Exact,
            "r",
        )];
        let placement = plan_placement(&items);
        let attention = AttentionBudget::profiled("profile", Some(u64::MAX));
        let map = plan_attendability(&items, &placement, &attention);
        assert_eq!(map[0].state, AttendabilityState::ExpectedReliable);
    }

    fn base_package() -> ContextPackage {
        let mut package = ContextPackage {
            context_id: "c".into(),
            context_revision: "cr".into(),
            goal_revision: "gr".into(),
            plan_revision: "pr".into(),
            project_revision: "proj".into(),
            evidence_revision: "er".into(),
            working_set_id: "ws".into(),
            required_items: vec![assembled_item(
                "a",
                ContextRole::Required,
                Fidelity::Exact,
                "alpha",
            )],
            ..ContextPackage::default()
        };
        package.integrity_hash = package.recompute_integrity_hash();
        package
    }

    #[test]
    fn integrity_hash_covers_every_canonical_field() {
        let base = base_package();
        let base_hash = base.recompute_integrity_hash();
        let mut variants: Vec<(&str, ContextPackage)> = Vec::new();

        let mut changed = base.clone();
        changed.active_items = vec![assembled_item(
            "b",
            ContextRole::Active,
            Fidelity::Exact,
            "b",
        )];
        variants.push(("activeItems", changed));

        let mut changed = base.clone();
        changed.included_paths = vec!["src/a.rs".into()];
        variants.push(("includedPaths", changed));

        let mut changed = base.clone();
        changed.excluded_paths = vec!["src/b.rs".into()];
        variants.push(("excludedPaths", changed));

        let mut changed = base.clone();
        changed.excluded_items = vec![ExcludedItem {
            item_id: "x".into(),
            kind: ContextItemKind::File,
            path: None,
            reason: ExclusionReason::ExcludedByRequest,
        }];
        variants.push(("excludedItems", changed));

        let mut changed = base.clone();
        changed.summaries = vec![SummaryEntry {
            item_id: "a".into(),
            text: "summary".into(),
        }];
        variants.push(("summaries", changed));

        let mut changed = base.clone();
        changed.token_estimates = vec![TokenEstimate {
            item_id: "a".into(),
            units: 9,
        }];
        variants.push(("tokenEstimates", changed));

        let mut changed = base.clone();
        changed.redactions = vec![Redaction {
            item_id: Some("a".into()),
            reason: RedactionReason::Secret,
            replacement: "[redacted]".into(),
        }];
        variants.push(("redactions", changed));

        let mut changed = base.clone();
        changed.selection_scores = vec![SelectionScore {
            item_id: "a".into(),
            score: 7,
        }];
        variants.push(("selectionScores", changed));

        let mut changed = base.clone();
        changed.fidelity_map = vec![FidelityEntry {
            item_id: "a".into(),
            fidelity: Fidelity::Summary,
        }];
        variants.push(("fidelityMap", changed));

        let mut changed = base.clone();
        changed.semantic_anchors = vec!["sym".into()];
        variants.push(("semanticAnchors", changed));

        let mut changed = base.clone();
        changed.temporal_anchors = vec!["evt".into()];
        variants.push(("temporalAnchors", changed));

        let mut changed = base.clone();
        changed.evidence_frontier = vec![EvidenceFrontierEntry {
            claim_id: "cl".into(),
            state: EvidenceFrontierState::Unresolved,
        }];
        variants.push(("evidenceFrontier", changed));

        let mut changed = base.clone();
        changed.uncertainties = vec!["maybe".into()];
        variants.push(("uncertainties", changed));

        let mut changed = base.clone();
        changed.failure_fingerprints = vec!["fp".into()];
        variants.push(("failureFingerprints", changed));

        let mut changed = base.clone();
        changed.capacity_allocation.used_units = 1;
        variants.push(("capacityAllocation.usedUnits", changed));

        let mut changed = base.clone();
        changed.capacity_allocation.reductions = vec![FidelityReduction {
            item_id: "a".into(),
            from: Fidelity::Exact,
            to: Fidelity::Summary,
            units_before: 2,
            units_after: 1,
        }];
        variants.push(("capacityAllocation.reductions", changed));

        let mut changed = base.clone();
        changed.selection_reasons = vec![SelectionReasonEntry {
            item_id: "a".into(),
            reason: SelectionReason::EvidenceFrontier,
        }];
        variants.push(("selectionReasons", changed));

        let mut changed = base.clone();
        changed.attention_profile_ref = Some("profile".into());
        variants.push(("attentionProfileRef", changed));

        let mut changed = base.clone();
        changed.placement_plan.dense_units = 1;
        variants.push(("placementPlan", changed));

        let mut changed = base.clone();
        changed.attendability_map = vec![AttendabilityEntry {
            item_id: "a".into(),
            state: AttendabilityState::ExpectedDegraded,
        }];
        variants.push(("attendabilityMap", changed));

        let mut changed = base.clone();
        changed.recall_probes = vec![RecallProbe::new("p", Some("a".into()), true)];
        variants.push(("recallProbes", changed));

        let mut changed = base.clone();
        changed.cache_references = vec!["cache".into()];
        variants.push(("cacheReferences", changed));

        let mut changed = base.clone();
        changed.required_items[0].anchors = vec![Anchor::semantic("sym", "h")];
        variants.push(("item.anchors", changed));

        let mut changed = base.clone();
        changed.required_items[0].premises = vec![Premise::new("sym", "r", "sig")];
        variants.push(("item.premises", changed));

        let mut changed = base.clone();
        changed.required_items[0].essential_role = Some(EssentialRole::Interface);
        variants.push(("item.essentialRole", changed));

        let mut changed = base.clone();
        changed.required_items[0].selection_reason = SelectionReason::ActiveConstraint;
        variants.push(("item.selectionReason", changed));

        let mut changed = base.clone();
        changed.required_items[0].path = Some("src/a.rs".into());
        variants.push(("item.path", changed));

        let mut changed = base.clone();
        changed.required_items[0].provenance.source_event_ids = vec!["evt".into()];
        variants.push(("item.provenance.sourceEventIds", changed));

        let mut changed = base.clone();
        changed.required_items[0].score = 3;
        variants.push(("item.score", changed));

        for (name, variant) in variants {
            assert_ne!(
                variant.recompute_integrity_hash(),
                base_hash,
                "{name} must be covered by the integrity hash"
            );
        }
    }

    #[test]
    fn integrity_encoding_does_not_confuse_adjacent_fields() {
        let left = ContextPackage {
            context_id: "x".into(),
            working_set_id: "y".into(),
            ..ContextPackage::default()
        };
        let right = ContextPackage {
            context_id: "y".into(),
            working_set_id: "x".into(),
            ..ContextPackage::default()
        };
        assert_ne!(
            left.recompute_integrity_hash(),
            right.recompute_integrity_hash()
        );
    }

    #[test]
    fn protected_items_are_placed_dense_whatever_their_partition() {
        for (role, reason) in [
            (ContextRole::Historical, SelectionReason::ExplicitReference),
            (ContextRole::Supporting, SelectionReason::ActiveConstraint),
            (
                ContextRole::Historical,
                SelectionReason::RequiredMutationTarget,
            ),
        ] {
            let mut item = assembled_item("p", role, Fidelity::Exact, "p");
            item.selection_reason = reason;
            if reason == SelectionReason::ExplicitReference {
                item.essential_role = Some(EssentialRole::Interface);
            }
            let placement = plan_placement(std::slice::from_ref(&item));
            assert_eq!(
                placement.entries[0].block,
                PlacementBlock::DensePrecision,
                "{role:?}/{reason:?} protected item must be dense"
            );
        }
        let plain = assembled_item("s", ContextRole::Supporting, Fidelity::Exact, "s");
        assert_eq!(
            plan_placement(&[plain]).entries[0].block,
            PlacementBlock::SparseBreadth
        );
    }

    #[test]
    fn attention_gate_checks_selection_reason_protected_items() {
        let mut item = assembled_item("c", ContextRole::Supporting, Fidelity::Exact, "c");
        item.selection_reason = SelectionReason::ActiveConstraint;
        let placement = plan_placement(std::slice::from_ref(&item));
        let map = plan_attendability(
            std::slice::from_ref(&item),
            &placement,
            &AttentionBudget::profiled("profile", Some(0)),
        );
        assert_eq!(map[0].state, AttendabilityState::ExpectedDegraded);
        let mut package = ContextPackage {
            supporting_items: vec![item],
            attendability_map: map,
            placement_plan: placement,
            ..ContextPackage::default()
        };
        let gate = package.attention_gate();
        assert!(!gate.satisfied);
        assert_eq!(gate.unreliable_required, vec!["c".to_string()]);
        package.recall_probes = vec![RecallProbe::new("p", Some("c".into()), true)];
        assert!(package.attention_gate().satisfied);
    }

    #[test]
    fn omitted_items_are_part_of_the_hash() {
        let base = ContextPackage {
            context_id: "c".into(),
            ..ContextPackage::default()
        };
        let mut with_omitted = base.clone();
        with_omitted.omitted_for_capacity = vec![OmittedItem {
            item_id: "x".into(),
            fidelity: Fidelity::Summary,
            units: 3,
            reason: crate::capacity::OmissionReason::Capacity,
        }];
        assert_ne!(
            base.recompute_integrity_hash(),
            with_omitted.recompute_integrity_hash()
        );
    }

    #[test]
    fn item_ref_defaults_are_active_and_reducible() {
        let item = ContextItemRef::new("i", ContextItemKind::Symbol, FidelityContent::exact("x"));
        assert_eq!(item.role, ContextRole::Active);
        assert!(item.is_reducible());
    }
}
