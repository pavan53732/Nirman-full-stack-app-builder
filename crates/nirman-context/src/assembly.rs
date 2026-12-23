//! `ContextOrchestrator` and deterministic `ContextPackage` assembly
//! (TA §59.6, BS §53.3–§53.7).
//!
//! Assembly is a pure projection: it reads item references and a revision
//! binding, refuses stale or premise-mismatched inputs, fits the result to a
//! declared physical capacity, and emits a sealed package. It never mutates
//! authoritative state.

use std::fmt;

use crate::capacity::{CapacityPlan, ContextCapacityPlanner, DeclaredContextCapacity};
use crate::fidelity::Fidelity;
use crate::item::{AnchorKind, ContextItemRef, ContextRole, SelectionReason};
use crate::package::{
    AttendabilityEntry, AttentionBudget, ContextItem, ContextPackage, EvidenceFrontierEntry,
    ExcludedItem, ExclusionReason, FidelityEntry, RecallProbe, Redaction, SelectionReasonEntry,
    SelectionScore, SummaryEntry, TokenEstimate, collect_anchors, plan_attendability,
    plan_placement,
};
use crate::secrets::RedactionFilter;

/// The revision state an assembly is bound to (BS §53.7).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RevisionBinding {
    /// Package identity.
    pub context_id: String,
    /// Context revision.
    pub context_revision: String,
    /// Goal revision.
    pub goal_revision: String,
    /// Plan revision.
    pub plan_revision: String,
    /// Project revision.
    pub project_revision: String,
    /// Evidence revision.
    pub evidence_revision: String,
    /// Working-set identity.
    pub working_set_id: String,
}

impl RevisionBinding {
    /// A complete binding.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        context_id: impl Into<String>,
        context_revision: impl Into<String>,
        goal_revision: impl Into<String>,
        plan_revision: impl Into<String>,
        project_revision: impl Into<String>,
        evidence_revision: impl Into<String>,
        working_set_id: impl Into<String>,
    ) -> Self {
        Self {
            context_id: context_id.into(),
            context_revision: context_revision.into(),
            goal_revision: goal_revision.into(),
            plan_revision: plan_revision.into(),
            project_revision: project_revision.into(),
            evidence_revision: evidence_revision.into(),
            working_set_id: working_set_id.into(),
        }
    }
}

/// Why assembly refused its inputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextAssemblyError {
    /// An input is bound to a different project revision than the request.
    StaleInput {
        /// The offending item (or `package`).
        item_id: String,
        /// The expected revision.
        expected: String,
        /// The observed revision.
        actual: String,
    },
    /// An input's premise or plan revision disagrees with the request.
    PremiseMismatch {
        /// The offending item (or `package`).
        item_id: String,
        /// The expected revision.
        expected: String,
        /// The observed revision.
        actual: String,
    },
    /// An item carries no complete provenance.
    MissingProvenance {
        /// The offending item.
        item_id: String,
    },
    /// Two items share an identity.
    DuplicateItem {
        /// The duplicated item id.
        item_id: String,
    },
    /// An item was placed in the excluded partition while it is required,
    /// essential, or selected as a mutation target, interface, or active
    /// constraint. Such an item can never be dropped (BS §53.3), so the
    /// contradictory request is refused rather than silently excluded.
    ExcludedProtectedItem {
        /// The contradictory item.
        item_id: String,
    },
    /// The terminal BS §53.4 attention gate refused dispatch: required or
    /// otherwise protected items are neither `EXPECTED_RELIABLE` nor covered
    /// by a passing recall probe in the same package.
    AttendabilityRequired {
        /// Items that are neither reliable nor probe-covered.
        item_ids: Vec<String>,
    },
}

impl ContextAssemblyError {
    /// The canonical uppercase token.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::StaleInput { .. } => "STALE_INPUT",
            Self::PremiseMismatch { .. } => "PREMISE_MISMATCH",
            Self::MissingProvenance { .. } => "MISSING_PROVENANCE",
            Self::DuplicateItem { .. } => "DUPLICATE_ITEM",
            Self::ExcludedProtectedItem { .. } => "EXCLUDED_PROTECTED_ITEM",
            Self::AttendabilityRequired { .. } => "ATTENDABILITY_REQUIRED",
        }
    }
}

impl fmt::Display for ContextAssemblyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StaleInput {
                item_id,
                expected,
                actual,
            } => write!(
                formatter,
                "STALE_INPUT item={item_id} expected={expected} actual={actual}"
            ),
            Self::PremiseMismatch {
                item_id,
                expected,
                actual,
            } => write!(
                formatter,
                "PREMISE_MISMATCH item={item_id} expected={expected} actual={actual}"
            ),
            Self::MissingProvenance { item_id } => {
                write!(formatter, "MISSING_PROVENANCE item={item_id}")
            }
            Self::DuplicateItem { item_id } => write!(formatter, "DUPLICATE_ITEM item={item_id}"),
            Self::ExcludedProtectedItem { item_id } => {
                write!(formatter, "EXCLUDED_PROTECTED_ITEM item={item_id}")
            }
            Self::AttendabilityRequired { item_ids } => {
                write!(
                    formatter,
                    "ATTENDABILITY_REQUIRED items={}",
                    item_ids.join(",")
                )
            }
        }
    }
}

impl std::error::Error for ContextAssemblyError {}

/// Everything an assembly pass consumes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AssemblyRequest {
    /// The revision state the package is bound to.
    pub binding: RevisionBinding,
    /// Item references.
    pub items: Vec<ContextItemRef>,
    /// Declared physical capacity, when the provider declares one.
    pub capacity: Option<DeclaredContextCapacity>,
    /// Attention profile inputs.
    pub attention: AttentionBudget,
    /// Explicitly excluded paths.
    pub excluded_paths: Vec<String>,
    /// Known uncertainties.
    pub uncertainties: Vec<String>,
    /// Failure fingerprints carried forward.
    pub failure_fingerprints: Vec<String>,
    /// The evidence frontier.
    pub evidence_frontier: Vec<EvidenceFrontierEntry>,
    /// Recall probes attached to this package.
    pub recall_probes: Vec<RecallProbe>,
    /// Cache references.
    pub cache_references: Vec<String>,
    /// Redactions already applied by the privacy filter.
    pub redactions: Vec<Redaction>,
}

impl AssemblyRequest {
    /// A request with a binding and items.
    pub fn new(binding: RevisionBinding, items: Vec<ContextItemRef>) -> Self {
        Self {
            binding,
            items,
            ..Self::default()
        }
    }

    /// Set the declared capacity.
    #[must_use]
    pub fn with_capacity(mut self, capacity: DeclaredContextCapacity) -> Self {
        self.capacity = Some(capacity);
        self
    }

    /// Set the attention inputs.
    #[must_use]
    pub fn with_attention(mut self, attention: AttentionBudget) -> Self {
        self.attention = attention;
        self
    }

    /// Set the excluded paths.
    #[must_use]
    pub fn with_excluded_paths(mut self, paths: Vec<String>) -> Self {
        self.excluded_paths = paths;
        self
    }

    /// Set the uncertainties.
    #[must_use]
    pub fn with_uncertainties(mut self, uncertainties: Vec<String>) -> Self {
        self.uncertainties = uncertainties;
        self
    }

    /// Set the failure fingerprints.
    #[must_use]
    pub fn with_failure_fingerprints(mut self, fingerprints: Vec<String>) -> Self {
        self.failure_fingerprints = fingerprints;
        self
    }

    /// Set the evidence frontier.
    #[must_use]
    pub fn with_evidence_frontier(mut self, frontier: Vec<EvidenceFrontierEntry>) -> Self {
        self.evidence_frontier = frontier;
        self
    }

    /// Set the recall probes.
    #[must_use]
    pub fn with_recall_probes(mut self, probes: Vec<RecallProbe>) -> Self {
        self.recall_probes = probes;
        self
    }

    /// Set the cache references.
    #[must_use]
    pub fn with_cache_references(mut self, references: Vec<String>) -> Self {
        self.cache_references = references;
        self
    }

    /// Set the redactions.
    #[must_use]
    pub fn with_redactions(mut self, redactions: Vec<Redaction>) -> Self {
        self.redactions = redactions;
        self
    }
}

/// The primary context engine (TA §59.1).
///
/// The orchestrator holds no authority and no durable state; it assembles one
/// revision-bound projection per call.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContextOrchestrator {
    capacity: Option<DeclaredContextCapacity>,
    attention: AttentionBudget,
}

impl ContextOrchestrator {
    /// An orchestrator with no capacity or attention profile configured.
    pub fn new() -> Self {
        Self::default()
    }

    /// Configure a default declared capacity.
    #[must_use]
    pub fn with_capacity(mut self, capacity: DeclaredContextCapacity) -> Self {
        self.capacity = Some(capacity);
        self
    }

    /// Configure default attention inputs.
    #[must_use]
    pub fn with_attention(mut self, attention: AttentionBudget) -> Self {
        self.attention = attention;
        self
    }

    /// Assemble one `ContextPackage`.
    ///
    /// Items are ordered deterministically, checked against the binding,
    /// fitted to capacity, placed, and sealed with an integrity hash. The same
    /// logical inputs always produce the same package.
    pub fn assemble(
        &self,
        request: AssemblyRequest,
    ) -> Result<ContextPackage, ContextAssemblyError> {
        let AssemblyRequest {
            binding,
            items,
            capacity,
            attention,
            excluded_paths,
            uncertainties,
            failure_fingerprints,
            evidence_frontier,
            recall_probes,
            cache_references,
            redactions,
        } = request;
        let capacity = capacity.or(self.capacity);
        let attention = if attention.profile_ref.is_none() {
            self.attention.clone()
        } else {
            attention
        };

        let mut items = items;
        items.sort_by(|left, right| left.order_key().cmp(&right.order_key()));

        for pair in items.windows(2) {
            if pair[0].item_id == pair[1].item_id {
                return Err(ContextAssemblyError::DuplicateItem {
                    item_id: pair[0].item_id.clone(),
                });
            }
        }

        for item in &items {
            if !item.provenance.is_complete() {
                return Err(ContextAssemblyError::MissingProvenance {
                    item_id: item.item_id.clone(),
                });
            }
        }

        for item in &items {
            if item.project_revision != binding.project_revision {
                return Err(ContextAssemblyError::StaleInput {
                    item_id: item.item_id.clone(),
                    expected: binding.project_revision.clone(),
                    actual: item.project_revision.clone(),
                });
            }
            if item.provenance.project_revision != binding.project_revision {
                return Err(ContextAssemblyError::StaleInput {
                    item_id: item.item_id.clone(),
                    expected: binding.project_revision.clone(),
                    actual: item.provenance.project_revision.clone(),
                });
            }
            if let Some(plan_revision) = &item.plan_revision
                && plan_revision != &binding.plan_revision
            {
                return Err(ContextAssemblyError::PremiseMismatch {
                    item_id: item.item_id.clone(),
                    expected: binding.plan_revision.clone(),
                    actual: plan_revision.clone(),
                });
            }
            for premise in &item.premises {
                if premise.declared_revision != binding.project_revision {
                    return Err(ContextAssemblyError::PremiseMismatch {
                        item_id: item.item_id.clone(),
                        expected: binding.project_revision.clone(),
                        actual: premise.declared_revision.clone(),
                    });
                }
            }
        }

        // Exclusion is a partition request, never a way to drop protected
        // context: required items, mutation targets, interfaces, acceptance
        // evidence, and constraints are never evicted (BS §53.3, TA §59.3).
        if let Some(item) = items
            .iter()
            .find(|item| item.role == ContextRole::Excluded && item.is_protected())
        {
            return Err(ContextAssemblyError::ExcludedProtectedItem {
                item_id: item.item_id.clone(),
            });
        }

        let (excluded, included): (Vec<ContextItemRef>, Vec<ContextItemRef>) = items
            .into_iter()
            .partition(|item| item.role == ContextRole::Excluded);

        let plan = match capacity {
            Some(capacity) => ContextCapacityPlanner::new(capacity)
                .with_reliable_literal_span(attention.reliable_literal_span_units)
                .plan(&included),
            None if attention.reliable_literal_span_units.is_some() => {
                let mut plan = ContextCapacityPlanner::new(DeclaredContextCapacity::new(u64::MAX))
                    .with_reliable_literal_span(attention.reliable_literal_span_units)
                    .plan(&included);
                plan.allocation.declared_capacity_units = None;
                plan.allocation.exceeded = false;
                plan
            }
            None => ContextCapacityPlanner::unconstrained(&included),
        };

        let mut kept = build_kept_items(&included, &plan);
        let placement_plan = plan_placement(&kept);
        let attendability_map = plan_attendability(&kept, &placement_plan, &attention);
        let redactions = apply_redaction_filter(&mut kept, redactions);
        let required_items = partition(&kept, ContextRole::Required);
        let active_items = partition(&kept, ContextRole::Active);
        let supporting_items = partition(&kept, ContextRole::Supporting);
        let historical_items = partition(&kept, ContextRole::Historical);

        let excluded_items: Vec<ExcludedItem> = excluded
            .iter()
            .map(|item| ExcludedItem {
                item_id: item.item_id.clone(),
                kind: item.kind,
                path: item.path.clone(),
                reason: ExclusionReason::ExcludedByRequest,
            })
            .collect();

        let included_paths = unique_paths(kept.iter().filter_map(|item| item.path.clone()));
        let mut all_excluded_paths = excluded_paths;
        for item in &excluded_items {
            if let Some(path) = &item.path {
                all_excluded_paths.push(path.clone());
            }
        }
        let excluded_paths = dedupe(all_excluded_paths);

        let summaries: Vec<SummaryEntry> = kept
            .iter()
            .filter(|item| item.fidelity == Fidelity::Summary)
            .map(|item| SummaryEntry {
                item_id: item.item_id.clone(),
                text: item.content.clone(),
            })
            .collect();
        let token_estimates: Vec<TokenEstimate> = kept
            .iter()
            .map(|item| TokenEstimate {
                item_id: item.item_id.clone(),
                units: item.units,
            })
            .collect();
        let selection_scores: Vec<SelectionScore> = kept
            .iter()
            .map(|item| SelectionScore {
                item_id: item.item_id.clone(),
                score: item.score,
            })
            .collect();
        let fidelity_map: Vec<FidelityEntry> = kept
            .iter()
            .map(|item| FidelityEntry {
                item_id: item.item_id.clone(),
                fidelity: item.fidelity,
            })
            .collect();
        let selection_reasons: Vec<SelectionReasonEntry> = kept
            .iter()
            .map(|item| SelectionReasonEntry {
                item_id: item.item_id.clone(),
                reason: item.selection_reason,
            })
            .collect();
        let (semantic_anchors, temporal_anchors) = collect_anchors(&kept);

        let binding_snapshot = binding.clone();
        let mut package = ContextPackage {
            context_id: binding.context_id,
            context_revision: binding.context_revision,
            goal_revision: binding.goal_revision,
            plan_revision: binding.plan_revision,
            project_revision: binding.project_revision,
            evidence_revision: binding.evidence_revision,
            working_set_id: binding.working_set_id,
            required_items,
            active_items,
            supporting_items,
            historical_items,
            excluded_items,
            included_paths,
            excluded_paths,
            summaries,
            token_estimates,
            redactions,
            selection_scores,
            fidelity_map,
            semantic_anchors,
            temporal_anchors,
            evidence_frontier,
            uncertainties,
            failure_fingerprints,
            capacity_allocation: plan.allocation,
            selection_reasons,
            omitted_for_capacity: plan.omitted,
            attention_profile_ref: attention.profile_ref,
            placement_plan,
            attendability_map,
            recall_probes,
            cache_references,
            integrity_hash: String::new(),
        };
        package.integrity_hash = package.recompute_integrity_hash();
        package.ensure_revision(&binding_snapshot)?;
        // BS §53.4: every protected item must be EXPECTED_RELIABLE in the
        // attendability map or covered by a passing recall probe. A request
        // that declares an attention profile is held to that gate here; a
        // request that declares none cannot be assessed, so the package
        // carries the unsatisfied gate for the pre-dispatch COVERAGE_CHECK
        // of BS §53.4 to refuse.
        if package.attention_profile_ref.is_some() {
            let gate = package.attention_gate();
            if !gate.satisfied {
                return Err(ContextAssemblyError::AttendabilityRequired {
                    item_ids: gate.unreliable_required,
                });
            }
        }
        Ok(package)
    }
}

impl ContextPackage {
    /// Refuse this package unless it is still bound to `binding`.
    ///
    /// A plan-revision disagreement is a `PREMISE_MISMATCH`; every other
    /// revision disagreement is a `STALE_INPUT` (BS §53.7).
    pub fn ensure_revision(&self, binding: &RevisionBinding) -> Result<(), ContextAssemblyError> {
        if !self.integrity_is_valid() {
            return Err(ContextAssemblyError::StaleInput {
                item_id: "package".to_string(),
                expected: self.integrity_hash.clone(),
                actual: self.recompute_integrity_hash(),
            });
        }
        if self.plan_revision != binding.plan_revision {
            return Err(ContextAssemblyError::PremiseMismatch {
                item_id: "package".to_string(),
                expected: binding.plan_revision.clone(),
                actual: self.plan_revision.clone(),
            });
        }
        for (expected, actual) in [
            (&binding.context_revision, &self.context_revision),
            (&binding.goal_revision, &self.goal_revision),
            (&binding.project_revision, &self.project_revision),
            (&binding.evidence_revision, &self.evidence_revision),
        ] {
            if expected != actual {
                return Err(ContextAssemblyError::StaleInput {
                    item_id: "package".to_string(),
                    expected: expected.clone(),
                    actual: actual.clone(),
                });
            }
        }
        Ok(())
    }
}

/// Apply the mandatory BS §53.4 step-9 privacy filter to every kept item and
/// record each redaction on the package's canonical `redactions` field.
fn apply_redaction_filter(items: &mut [ContextItem], existing: Vec<Redaction>) -> Vec<Redaction> {
    let filter = RedactionFilter::new();
    let mut redactions = existing;
    for item in items.iter_mut() {
        let filtered = filter.filter(Some(&item.item_id), &item.content);
        if !filtered.redactions.is_empty() {
            item.content = filtered.text;
            redactions.extend(filtered.redactions);
        }
    }
    redactions
}

fn build_kept_items(included: &[ContextItemRef], plan: &CapacityPlan) -> Vec<ContextItem> {
    let mut kept: Vec<ContextItem> = Vec::with_capacity(plan.items.len());
    for planned in &plan.items {
        let Some(source) = included.iter().find(|item| item.item_id == planned.item_id) else {
            continue;
        };
        kept.push(ContextItem {
            item_id: source.item_id.clone(),
            kind: source.kind,
            fidelity: planned.fidelity,
            content: source.content.representation(planned.fidelity),
            units: planned.units,
            provenance: source.provenance.clone(),
            path: source.path.clone(),
            role: source.role,
            essential_role: source.essential_role,
            selection_reason: source.selection_reason,
            score: source.score,
            anchors: source.anchors.clone(),
            premises: source.premises.clone(),
        });
    }
    kept
}

fn partition(items: &[ContextItem], role: ContextRole) -> Vec<ContextItem> {
    items
        .iter()
        .filter(|item| item.role == role)
        .cloned()
        .collect()
}

fn dedupe(values: Vec<String>) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    for value in values {
        if !result.iter().any(|existing| existing == &value) {
            result.push(value);
        }
    }
    result
}

fn unique_paths(paths: impl Iterator<Item = String>) -> Vec<String> {
    dedupe(paths.collect())
}

/// The anchor kinds an item carries, for callers building requests.
pub fn anchor_kinds(item: &ContextItemRef) -> Vec<AnchorKind> {
    let mut kinds: Vec<AnchorKind> = Vec::new();
    for anchor in &item.anchors {
        if !kinds.contains(&anchor.kind) {
            kinds.push(anchor.kind);
        }
    }
    kinds
}

/// A convenience default selection reason for an item kind.
pub const fn default_selection_reason(kind: crate::item::ContextItemKind) -> SelectionReason {
    use crate::item::ContextItemKind;
    match kind {
        ContextItemKind::Hypothesis => SelectionReason::Hypothesis,
        ContextItemKind::RejectedStrategy => SelectionReason::RejectedStrategy,
        ContextItemKind::MemoryEntry => SelectionReason::MemoryRetrieval,
        ContextItemKind::EvidenceTrigger => SelectionReason::EvidenceFrontier,
        ContextItemKind::File | ContextItemKind::Symbol | ContextItemKind::Observation => {
            SelectionReason::ExplicitReference
        }
    }
}

/// Re-exported attendability entry type for callers reading a package.
pub type PackageAttendability = AttendabilityEntry;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fidelity::FidelityContent;
    use crate::item::{
        ContextItemKind, EssentialRole, Premise, Provenance, ProvenanceSource, SelectionReason,
    };

    fn binding() -> RevisionBinding {
        RevisionBinding::new("c1", "cr1", "gr1", "pr1", "proj1", "er1", "ws1")
    }

    fn item(id: &str) -> ContextItemRef {
        ContextItemRef::new(
            id,
            ContextItemKind::File,
            FidelityContent::exact("pub fn f() {}"),
        )
        .with_provenance(Provenance::new(
            ProvenanceSource::Ledger,
            format!("event-{id}"),
            "proj1",
            format!("hash-{id}"),
        ))
        .with_project_revision("proj1")
    }

    #[test]
    fn seam_assembles_a_complete_package() {
        let request = AssemblyRequest::new(binding(), vec![item("a")]);
        let package = ContextOrchestrator::new().assemble(request).unwrap();
        assert_eq!(package.context_id, "c1");
        assert_eq!(package.required_items.len() + package.active_items.len(), 1);
        assert!(package.integrity_is_valid());
        assert_eq!(package.fidelity_map.len(), 1);
    }

    #[test]
    fn same_inputs_produce_the_same_package_and_hash() {
        let orchestrator = ContextOrchestrator::new();
        let first = orchestrator
            .assemble(AssemblyRequest::new(binding(), vec![item("a"), item("b")]))
            .unwrap();
        let second = orchestrator
            .assemble(AssemblyRequest::new(binding(), vec![item("b"), item("a")]))
            .unwrap();
        assert_eq!(first.integrity_hash, second.integrity_hash);
        assert_eq!(first, second);
    }

    #[test]
    fn stale_project_revision_is_refused() {
        let stale = item("a").with_project_revision("old");
        let error = ContextOrchestrator::new()
            .assemble(AssemblyRequest::new(binding(), vec![stale]))
            .unwrap_err();
        assert_eq!(error.as_str(), "STALE_INPUT");
    }

    #[test]
    fn stale_provenance_revision_is_refused() {
        let stale = ContextItemRef::new("a", ContextItemKind::File, FidelityContent::exact("x"))
            .with_provenance(Provenance::new(ProvenanceSource::Ledger, "e", "old", "h"))
            .with_project_revision("proj1");
        let error = ContextOrchestrator::new()
            .assemble(AssemblyRequest::new(binding(), vec![stale]))
            .unwrap_err();
        assert_eq!(error.as_str(), "STALE_INPUT");
    }

    #[test]
    fn plan_revision_mismatch_is_a_premise_mismatch() {
        let wrong_plan = item("a").with_plan_revision("other-plan");
        let error = ContextOrchestrator::new()
            .assemble(AssemblyRequest::new(binding(), vec![wrong_plan]))
            .unwrap_err();
        assert_eq!(error.as_str(), "PREMISE_MISMATCH");
    }

    #[test]
    fn premise_revision_mismatch_is_a_premise_mismatch() {
        let wrong_premise = item("a").with_premise(Premise::new("sym", "old-revision", "sig-hash"));
        let error = ContextOrchestrator::new()
            .assemble(AssemblyRequest::new(binding(), vec![wrong_premise]))
            .unwrap_err();
        assert_eq!(error.as_str(), "PREMISE_MISMATCH");
    }

    #[test]
    fn missing_provenance_is_refused() {
        let no_provenance =
            ContextItemRef::new("a", ContextItemKind::File, FidelityContent::exact("x"))
                .with_project_revision("proj1");
        let error = ContextOrchestrator::new()
            .assemble(AssemblyRequest::new(binding(), vec![no_provenance]))
            .unwrap_err();
        assert_eq!(error.as_str(), "MISSING_PROVENANCE");
    }

    #[test]
    fn duplicate_items_are_refused() {
        let error = ContextOrchestrator::new()
            .assemble(AssemblyRequest::new(binding(), vec![item("a"), item("a")]))
            .unwrap_err();
        assert_eq!(error.as_str(), "DUPLICATE_ITEM");
    }

    #[test]
    fn capacity_fit_never_drops_a_mutation_target() {
        let body = "pub fn target() { do_work(); }\n";
        let mutation = ContextItemRef::new(
            "mutate",
            ContextItemKind::Symbol,
            FidelityContent::exact(body),
        )
        .with_provenance(Provenance::new(
            ProvenanceSource::ToolObservation,
            "e",
            "proj1",
            "h",
        ))
        .with_project_revision("proj1")
        .with_essential_role(EssentialRole::MutationTarget);
        let support = ContextItemRef::new(
            "support",
            ContextItemKind::File,
            FidelityContent::exact(body),
        )
        .with_provenance(Provenance::new(
            ProvenanceSource::Ledger,
            "e2",
            "proj1",
            "h2",
        ))
        .with_project_revision("proj1")
        .with_role(ContextRole::Supporting);
        let request = AssemblyRequest::new(binding(), vec![mutation, support])
            .with_capacity(DeclaredContextCapacity::new(1))
            .with_recall_probes(vec![RecallProbe::new("p", Some("mutate".into()), true)]);
        let package = ContextOrchestrator::new().assemble(request).unwrap();
        let mutation = package
            .all_items()
            .find(|item| item.item_id == "mutate")
            .expect("mutation target survives capacity fit");
        assert_eq!(mutation.fidelity, Fidelity::Exact);
        assert!(package.capacity_allocation.exceeded);
    }

    #[test]
    fn capacity_fit_never_drops_an_item_selected_as_a_constraint() {
        let body = "pub fn target() { do_work(); }\n";
        let constraint = ContextItemRef::new(
            "constraint",
            ContextItemKind::Symbol,
            FidelityContent::exact(body),
        )
        .with_provenance(Provenance::new(
            ProvenanceSource::Ledger,
            "e1",
            "proj1",
            "h1",
        ))
        .with_project_revision("proj1")
        .with_selection_reason(SelectionReason::ActiveConstraint);
        let support = ContextItemRef::new(
            "support",
            ContextItemKind::File,
            FidelityContent::exact(body),
        )
        .with_provenance(Provenance::new(
            ProvenanceSource::Ledger,
            "e2",
            "proj1",
            "h2",
        ))
        .with_project_revision("proj1")
        .with_role(ContextRole::Supporting);
        let request = AssemblyRequest::new(binding(), vec![constraint, support])
            .with_capacity(DeclaredContextCapacity::new(1))
            .with_recall_probes(vec![RecallProbe::new("p", Some("constraint".into()), true)]);
        let package = ContextOrchestrator::new().assemble(request).unwrap();
        let constraint = package
            .all_items()
            .find(|item| item.item_id == "constraint")
            .expect("an active constraint survives capacity fit");
        assert_eq!(constraint.fidelity, Fidelity::Exact);
    }

    #[test]
    fn excluded_protected_items_are_refused_not_dropped() {
        let excluded = item("x")
            .with_role(ContextRole::Excluded)
            .with_essential_role(EssentialRole::MutationTarget);
        let error = ContextOrchestrator::new()
            .assemble(AssemblyRequest::new(binding(), vec![excluded]))
            .unwrap_err();
        assert_eq!(error.as_str(), "EXCLUDED_PROTECTED_ITEM");
        assert_eq!(error.to_string(), "EXCLUDED_PROTECTED_ITEM item=x");
    }

    #[test]
    fn excluded_items_are_reported_not_included() {
        let excluded = item("x")
            .with_role(ContextRole::Excluded)
            .with_path("a/b.rs");
        let request = AssemblyRequest::new(binding(), vec![excluded])
            .with_excluded_paths(vec!["c/d.rs".into()]);
        let package = ContextOrchestrator::new().assemble(request).unwrap();
        assert_eq!(package.excluded_items.len(), 1);
        assert_eq!(package.excluded_paths, vec!["c/d.rs", "a/b.rs"]);
        assert_eq!(package.all_items().count(), 0);
    }

    #[test]
    fn package_can_be_revalidated_against_a_binding() {
        let binding = binding();
        let package = ContextOrchestrator::new()
            .assemble(AssemblyRequest::new(binding.clone(), vec![item("a")]))
            .unwrap();
        assert!(package.ensure_revision(&binding).is_ok());
        let mut newer = binding;
        newer.project_revision = "proj2".into();
        assert_eq!(
            package.ensure_revision(&newer).unwrap_err().as_str(),
            "STALE_INPUT"
        );
        let mut newer_plan = newer;
        newer_plan.project_revision = "proj1".into();
        newer_plan.plan_revision = "pr2".into();
        assert_eq!(
            package.ensure_revision(&newer_plan).unwrap_err().as_str(),
            "PREMISE_MISMATCH"
        );
    }
}
