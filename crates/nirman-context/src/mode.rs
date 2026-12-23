//! Context-mode selection across the six normative retrieval modes
//! (BS §19.1, TA §19).
//!
//! The six mode tokens are the *selection* axis, distinct from the fidelity
//! ladder (`EXACT → STRUCTURAL → SEMANTIC → SUMMARY`) which is the
//! *representation* axis (BS §19.1). This module selects modes
//! deterministically from the twelve selection dimensions and never invents a
//! seventh mode.
//!
//! Provider context capacity is a *technical* capacity, not a usage budget
//! (ADR-218, BS §72): when a large-context estimate exceeds the selected
//! provider's actual capacity the planner falls back to semantic/exact
//! retrieval, records the capacity-driven omission, and never truncates
//! critical files silently (TA §19).

use crate::item::{Anchor, AnchorKind};
use crate::package::{
    AttentionBudget, ContextPackage, EvidenceFrontierEntry, EvidenceFrontierState, PlacementBlock,
};

/// One of the six normative context retrieval modes (BS §19.1).
///
/// `EXACT` and `SEMANTIC` also name fidelity levels; as modes they select
/// which retrieval path runs, and a mode never implies a fidelity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum ContextMode {
    /// Pinned symbols, active file targets, locked decisions, and mandatory
    /// constraints, resolved by deterministic lookup.
    #[default]
    Exact,
    /// Structural repository neighborhood resolved by graph traversal.
    Semantic,
    /// Recent action sequences and events from a sliding chronological window.
    Temporal,
    /// Causal execution records, verified facts, and failure signatures from
    /// the classified memory store.
    StructuredMemory,
    /// Broad synthesis packed up to the provider's actual context capacity.
    LargeContext,
    /// Non-destructive semantic compaction for long-horizon continuity.
    Compacted,
}

impl ContextMode {
    /// Every mode, in canonical order.
    pub const ALL: [ContextMode; 6] = [
        ContextMode::Exact,
        ContextMode::Semantic,
        ContextMode::Temporal,
        ContextMode::StructuredMemory,
        ContextMode::LargeContext,
        ContextMode::Compacted,
    ];

    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "EXACT",
            Self::Semantic => "SEMANTIC",
            Self::Temporal => "TEMPORAL",
            Self::StructuredMemory => "STRUCTURED_MEMORY",
            Self::LargeContext => "LARGE_CONTEXT",
            Self::Compacted => "COMPACTED",
        }
    }

    /// Whether this is the large-context strategy.
    pub const fn is_large_context(self) -> bool {
        matches!(self, Self::LargeContext)
    }

    /// Whether this is one of the five indexed-retrieval modes of BS §19.1.
    ///
    /// The build spec groups `EXACT`, `SEMANTIC`, `TEMPORAL`,
    /// `STRUCTURED_MEMORY`, and `COMPACTED` as indexed retrieval and
    /// `LARGE_CONTEXT` as the large-context strategy.
    pub const fn is_indexed_retrieval(self) -> bool {
        !self.is_large_context()
    }
}

impl std::fmt::Display for ContextMode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The task phase, selection dimension 1 of BS §19.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum TaskPhase {
    /// Specification.
    #[default]
    Specification,
    /// Synthesis.
    Synthesis,
    /// Build.
    Build,
    /// Test.
    Test,
    /// Repair.
    Repair,
    /// Packaging.
    Packaging,
}

impl TaskPhase {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Specification => "SPECIFICATION",
            Self::Synthesis => "SYNTHESIS",
            Self::Build => "BUILD",
            Self::Test => "TEST",
            Self::Repair => "REPAIR",
            Self::Packaging => "PACKAGING",
        }
    }
}

/// The deterministic inputs to mode selection.
///
/// The fields cover all twelve mandatory selection dimensions of BS §19.1:
///
/// 1. `task_phase` — specification, synthesis, build, test, repair, packaging.
/// 2. `goal_relevance` — candidates directly related to active user intent and
///    the acceptance contract.
/// 3. `dependency_anchors` — graph distance from active mutation targets in
///    the Repository Semantic Graph.
/// 4. `symbol_relationship` — callers, callees, implementations, routes, and
///    schemas connected to the target surface.
/// 5. `temporal_events` — recent action, test, event, and mutation history.
/// 6. `evidence_freshness` — claims on the `EvidenceFrontier` by state.
/// 7. `failure_fingerprints` — similarity against known session failures.
/// 8. `uncertainties` — unresolved nodes requiring clarification or testing.
/// 9. `project_revision` — workspace transaction and git commit identity.
/// 10. `plan_revision` — active plan node lineage and step dependencies.
/// 11. `context_capacity_units` — the selected provider's actual technical
///     context capacity, never a usage budget; `large_context_estimate_units`
///     is the estimated size of a near-full-repository pack.
/// 12. `provider_capabilities` — the measured `AttentionReliabilityProfile`
///     reported by `attentionCapabilities` (the reliable recall span bounds
///     the DENSE block, not the whole package), together with
///     `cache_available` for prefix/structured caching.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModeSelectionInput {
    /// Dimension 1: the task phase.
    pub task_phase: TaskPhase,
    /// Dimension 2: candidates directly relevant to active user intent and
    /// the acceptance contract.
    pub goal_relevance: usize,
    /// Dimension 9: workspace transaction and git commit boundary.
    pub project_revision: String,
    /// Dimension 10: active plan node lineage and step dependency identity.
    pub plan_revision: String,
    /// Dimension 11: the selected provider's actual context capacity, when
    /// declared.
    pub context_capacity_units: Option<u64>,
    /// Dimension 11: the estimated size of a large-context pack of the
    /// repository.
    pub large_context_estimate_units: u64,
    /// Pinned symbols, targets, constraints, and locked decisions.
    pub pinned_targets: usize,
    /// Dimension 3: dependency-neighborhood anchors.
    pub dependency_anchors: usize,
    /// Dimension 4: callers, callees, implementations, routes, and schemas
    /// connected to the target surface.
    pub symbol_relationship: usize,
    /// Dimension 5: recent events available to the temporal window.
    pub temporal_events: usize,
    /// Dimension 6: claims on the `EvidenceFrontier`.
    pub evidence_freshness: Vec<EvidenceFrontierEntry>,
    /// Classified memory records available.
    pub structured_memory_entries: usize,
    /// Dimension 7: failure fingerprints relevant to the session.
    pub failure_fingerprints: usize,
    /// Dimension 8: unresolved uncertainties.
    pub uncertainties: usize,
    /// Dimension 12: provider attention capabilities from
    /// `attentionCapabilities`.
    pub provider_capabilities: AttentionBudget,
    /// Whether compacted long-horizon history exists.
    pub compacted_history: bool,
    /// Dimension 12: whether prefix/structured caching is available.
    pub cache_available: bool,
}

impl ModeSelectionInput {
    /// An input for one task phase with no declared capacity and no signals.
    pub fn new(task_phase: TaskPhase) -> Self {
        Self {
            task_phase,
            ..Self::default()
        }
    }

    /// Declare the provider's actual context capacity.
    #[must_use]
    pub fn with_capacity(mut self, units: u64) -> Self {
        self.context_capacity_units = Some(units);
        self
    }

    /// Declare the estimated large-context pack size.
    #[must_use]
    pub fn with_large_context_estimate(mut self, units: u64) -> Self {
        self.large_context_estimate_units = units;
        self
    }
}

/// Why one mode was selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModeSelectionReason {
    /// The mode.
    pub mode: ContextMode,
    /// The deterministic reason.
    pub reason: String,
}

impl ModeSelectionReason {
    fn new(mode: ContextMode, reason: impl Into<String>) -> Self {
        Self {
            mode,
            reason: reason.into(),
        }
    }
}

/// A capacity-driven omission recorded when large-context packing does not
/// fit the selected provider.
///
/// It is the mode-level counterpart of `ContextPackage.omittedForCapacity`:
/// the planner records what the capacity excluded instead of silently
/// truncating it (TA §19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapacityDrivenOmission {
    /// The mode that could not be selected.
    pub mode: ContextMode,
    /// Context units the provider is short by.
    pub shortfall_units: u64,
    /// Why it was omitted.
    pub reason: String,
}

/// The large-context fallback record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapacityFallback {
    /// The provider's actual capacity.
    pub provider_capacity_units: u64,
    /// The estimated large-context size.
    pub estimated_units: u64,
    /// The shortfall.
    pub shortfall_units: u64,
    /// The retrieval modes the planner fell back to.
    pub fallback_modes: Vec<ContextMode>,
    /// The capacity-driven omission.
    pub omission: CapacityDrivenOmission,
}

/// The result of mode selection.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModeSelection {
    /// Selected modes in canonical order, without duplicates.
    pub modes: Vec<ContextMode>,
    /// The mode that carries the request.
    pub primary: ContextMode,
    /// Why each mode was selected, in canonical mode order.
    pub reasons: Vec<ModeSelectionReason>,
    /// The large-context fallback, when capacity forced one.
    pub capacity_fallback: Option<CapacityFallback>,
    /// Dimension 9 identity this selection is bound to.
    pub project_revision: String,
    /// Dimension 10 identity this selection is bound to.
    pub plan_revision: String,
}

impl ModeSelection {
    /// Whether the selection uses any indexed-retrieval mode.
    pub fn uses_retrieval(&self) -> bool {
        self.modes.iter().any(|mode| mode.is_indexed_retrieval())
    }

    /// Whether the selection uses large-context packing.
    pub fn uses_large_context(&self) -> bool {
        self.modes.contains(&ContextMode::LargeContext)
    }

    /// The recorded capacity-driven omissions.
    pub fn capacity_driven_omissions(&self) -> Vec<&CapacityDrivenOmission> {
        self.capacity_fallback
            .iter()
            .map(|fallback| &fallback.omission)
            .collect()
    }
}

/// Deterministic mode planner (BS §19.1, TA §19).
///
/// It holds no state and makes no model call; the same input always produces
/// the same selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ContextModePlanner;

impl ContextModePlanner {
    /// A planner.
    pub const fn new() -> Self {
        Self
    }

    /// Select modes for `input`.
    ///
    /// Rules, in application order:
    /// 1. `EXACT` is always selected: it is the floor that resolves pinned
    ///    targets, constraints, and revision identity.
    /// 2. `SEMANTIC` is selected when dependency anchors exist.
    /// 3. `TEMPORAL` is selected when recent events exist.
    /// 4. `STRUCTURED_MEMORY` is selected when memory records, failure
    ///    fingerprints, or unresolved uncertainties exist.
    /// 5. `LARGE_CONTEXT` is selected only when the estimate fits the declared
    ///    capacity. When a declared capacity is exceeded, the planner records
    ///    a [`CapacityFallback`] and omits `LARGE_CONTEXT` instead.
    /// 6. `COMPACTED` is selected when compacted history exists.
    ///
    /// The primary mode is the first applicable of: `EXACT` when pinned
    /// targets exist, `LARGE_CONTEXT` when it fits and the phase is synthesis,
    /// `SEMANTIC`, `TEMPORAL`, `STRUCTURED_MEMORY`, `COMPACTED`, and `EXACT`
    /// as the floor.
    pub fn select(&self, input: &ModeSelectionInput) -> ModeSelection {
        let unsettled_evidence = input
            .evidence_freshness
            .iter()
            .filter(|entry| entry.state != EvidenceFrontierState::Verified)
            .count();
        let mut selected: Vec<(ContextMode, String)> = Vec::new();
        selected.push((
            ContextMode::Exact,
            format!(
                "exact retrieval is the floor for pinned targets, constraints, and revision identity ({} goal-relevant candidates, projectRevision={}, planRevision={})",
                input.goal_relevance,
                if input.project_revision.is_empty() {
                    "unbound"
                } else {
                    input.project_revision.as_str()
                },
                if input.plan_revision.is_empty() {
                    "unbound"
                } else {
                    input.plan_revision.as_str()
                }
            ),
        ));
        if input.dependency_anchors > 0 || input.symbol_relationship > 0 {
            selected.push((
                ContextMode::Semantic,
                format!(
                    "{} dependency anchors and {} symbol relationships require graph traversal",
                    input.dependency_anchors, input.symbol_relationship
                ),
            ));
        }
        if input.temporal_events > 0 {
            selected.push((
                ContextMode::Temporal,
                format!(
                    "{} recent events are available in the temporal window",
                    input.temporal_events
                ),
            ));
        }
        if input.structured_memory_entries > 0
            || input.failure_fingerprints > 0
            || input.uncertainties > 0
            || unsettled_evidence > 0
        {
            selected.push((
                ContextMode::StructuredMemory,
                format!(
                    "{} memory records, {} failure fingerprints, {} uncertainties, {} unsettled evidence claims",
                    input.structured_memory_entries,
                    input.failure_fingerprints,
                    input.uncertainties,
                    unsettled_evidence
                ),
            ));
        }

        let mut capacity_fallback = None;
        match input.context_capacity_units {
            Some(capacity) if input.large_context_estimate_units > capacity => {
                let shortfall_units = input.large_context_estimate_units - capacity;
                let fallback_modes = vec![ContextMode::Semantic, ContextMode::Exact];
                let reason = format!(
                    "large-context estimate {} exceeds provider capacity {}; fell back to semantic/exact retrieval",
                    input.large_context_estimate_units, capacity
                );
                capacity_fallback = Some(CapacityFallback {
                    provider_capacity_units: capacity,
                    estimated_units: input.large_context_estimate_units,
                    shortfall_units,
                    fallback_modes,
                    omission: CapacityDrivenOmission {
                        mode: ContextMode::LargeContext,
                        shortfall_units,
                        reason: reason.clone(),
                    },
                });
                selected.push((
                    ContextMode::Semantic,
                    "capacity fallback selects semantic retrieval".to_string(),
                ));
            }
            Some(_) if input.large_context_estimate_units > 0 => {
                selected.push((
                    ContextMode::LargeContext,
                    format!(
                        "large-context estimate {} fits provider capacity; attention profile={} reliable literal span={:?}, prefix caching={}",
                        input.large_context_estimate_units,
                        input
                            .provider_capabilities
                            .profile_ref
                            .as_deref()
                            .unwrap_or("UNPROFILED"),
                        input.provider_capabilities.reliable_literal_span_units,
                        input.cache_available
                    ),
                ));
            }
            Some(_) => {}
            None => {}
        }

        if input.compacted_history {
            selected.push((
                ContextMode::Compacted,
                "compacted long-horizon history is available".to_string(),
            ));
        }

        // Keep canonical order and one entry per mode; the first reason wins.
        let mut modes: Vec<ContextMode> = Vec::new();
        let mut reasons: Vec<ModeSelectionReason> = Vec::new();
        for (mode, reason) in selected {
            if modes.contains(&mode) {
                continue;
            }
            modes.push(mode);
            reasons.push(ModeSelectionReason::new(mode, reason));
        }
        modes.sort_by_key(|mode| ContextMode::ALL.iter().position(|m| m == mode));

        let primary = if input.pinned_targets > 0 || input.goal_relevance > 0 {
            ContextMode::Exact
        } else if modes.contains(&ContextMode::LargeContext)
            && input.task_phase == TaskPhase::Synthesis
        {
            ContextMode::LargeContext
        } else if modes.contains(&ContextMode::Semantic)
            && (input.dependency_anchors > 0 || input.symbol_relationship > 0)
        {
            ContextMode::Semantic
        } else if modes.contains(&ContextMode::Temporal) && input.temporal_events > 0 {
            ContextMode::Temporal
        } else if modes.contains(&ContextMode::StructuredMemory)
            && (input.structured_memory_entries > 0
                || input.failure_fingerprints > 0
                || input.uncertainties > 0
                || unsettled_evidence > 0)
        {
            ContextMode::StructuredMemory
        } else if modes.contains(&ContextMode::Compacted) {
            ContextMode::Compacted
        } else {
            ContextMode::Exact
        };

        ModeSelection {
            modes,
            primary,
            reasons,
            capacity_fallback,
            project_revision: input.project_revision.clone(),
            plan_revision: input.plan_revision.clone(),
        }
    }
}

/// A retriever or context component of TA §59.1/§59.6.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum RetrieverKind {
    /// Resolves pinned symbols, target files, and explicit references.
    #[default]
    ExactRetriever,
    /// Traverses the Repository Semantic Graph.
    SemanticRetriever,
    /// Reads the recent chronological window.
    TemporalRetriever,
    /// Queries classified memory records.
    MemoryRetriever,
    /// Queries the EvidenceFrontier.
    EvidenceRetriever,
    /// Expands dependency neighborhoods from the ImpactGraph.
    DependencyExpander,
    /// Synthesizes hierarchical project structure.
    HierarchicalSynthesizer,
    /// Compacts historical context non-destructively.
    CompactionPlanner,
}

impl RetrieverKind {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ExactRetriever => "EXACT_RETRIEVER",
            Self::SemanticRetriever => "SEMANTIC_RETRIEVER",
            Self::TemporalRetriever => "TEMPORAL_RETRIEVER",
            Self::MemoryRetriever => "MEMORY_RETRIEVER",
            Self::EvidenceRetriever => "EVIDENCE_RETRIEVER",
            Self::DependencyExpander => "DEPENDENCY_EXPANDER",
            Self::HierarchicalSynthesizer => "HIERARCHICAL_SYNTHESIZER",
            Self::CompactionPlanner => "COMPACTION_PLANNER",
        }
    }
}

/// One retrieval operation in a deterministic plan.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RetrievalOperation {
    /// The mode that selected it.
    pub mode: ContextMode,
    /// The retriever to run.
    pub retriever: RetrieverKind,
    /// Anchor ids routed to it, in input order.
    pub anchors: Vec<String>,
}

/// Plan the retrieval operations for `selection`.
///
/// The mapping is fixed by TA §59.1/§59.6 and never depends on a model:
///
/// | Mode | Retrievers |
/// |---|---|
/// | `EXACT` | `ExactRetriever` |
/// | `SEMANTIC` | `SemanticRetriever`, `DependencyExpander` |
/// | `TEMPORAL` | `TemporalRetriever` |
/// | `STRUCTURED_MEMORY` | `MemoryRetriever`, `EvidenceRetriever` |
/// | `LARGE_CONTEXT` | `HierarchicalSynthesizer` |
/// | `COMPACTED` | `CompactionPlanner` |
///
/// Semantic anchors are routed to `EXACT` and `SEMANTIC`, temporal anchors to
/// `TEMPORAL`, and evidence anchors to `STRUCTURED_MEMORY`. `LARGE_CONTEXT`
/// receives every anchor. Operations are ordered by canonical mode order and
/// then by the retriever order above.
pub fn plan_retrieval(selection: &ModeSelection, anchors: &[Anchor]) -> Vec<RetrievalOperation> {
    let by_kind = |kind: AnchorKind| -> Vec<String> {
        anchors
            .iter()
            .filter(|anchor| anchor.kind == kind)
            .map(|anchor| anchor.anchor_id.clone())
            .collect()
    };
    let semantic = by_kind(AnchorKind::Semantic);
    let temporal = by_kind(AnchorKind::Temporal);
    let evidence = by_kind(AnchorKind::Evidence);
    let all: Vec<String> = anchors
        .iter()
        .map(|anchor| anchor.anchor_id.clone())
        .collect();
    let mut operations: Vec<RetrievalOperation> = Vec::new();
    for mode in ContextMode::ALL {
        if !selection.modes.contains(&mode) {
            continue;
        }
        let (retrievers, mode_anchors): (&[RetrieverKind], Vec<String>) = match mode {
            ContextMode::Exact => (&[RetrieverKind::ExactRetriever], semantic.clone()),
            ContextMode::Semantic => (
                &[
                    RetrieverKind::SemanticRetriever,
                    RetrieverKind::DependencyExpander,
                ],
                semantic.clone(),
            ),
            ContextMode::Temporal => (&[RetrieverKind::TemporalRetriever], temporal.clone()),
            ContextMode::StructuredMemory => (
                &[
                    RetrieverKind::MemoryRetriever,
                    RetrieverKind::EvidenceRetriever,
                ],
                evidence.clone(),
            ),
            ContextMode::LargeContext => (&[RetrieverKind::HierarchicalSynthesizer], all.clone()),
            ContextMode::Compacted => (&[RetrieverKind::CompactionPlanner], Vec::new()),
        };
        for retriever in retrievers {
            operations.push(RetrievalOperation {
                mode,
                retriever: *retriever,
                anchors: mode_anchors.clone(),
            });
        }
    }
    operations
}

/// A deterministic report of one assembled context package (M17).
///
/// It summarizes the package and the mode selection that produced it. It is
/// a report, not a second projection authority: every count is read from the
/// package.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContextPackageReport {
    /// The package identity.
    pub context_id: String,
    /// The project revision the package is bound to.
    pub project_revision: String,
    /// Selected modes, in canonical order.
    pub modes: Vec<ContextMode>,
    /// The primary mode.
    pub primary_mode: ContextMode,
    /// Mode-selection reasons.
    pub selection_reasons: Vec<ModeSelectionReason>,
    /// Included items across all partitions.
    pub included_items: usize,
    /// Required items.
    pub required_items: usize,
    /// Excluded items.
    pub excluded_items: usize,
    /// Included paths.
    pub included_paths: usize,
    /// Excluded paths.
    pub excluded_paths: usize,
    /// Summary entries.
    pub summaries: usize,
    /// Redaction records.
    pub redactions: usize,
    /// Items omitted for capacity.
    pub omitted_for_capacity: usize,
    /// Whether the capacity allocation exceeded the declared capacity.
    pub capacity_exceeded: bool,
    /// Whether the attention gate is satisfied.
    pub attention_gate_satisfied: bool,
    /// Item counts per placement block, in block order.
    pub placement_counts: Vec<(PlacementBlock, usize)>,
}

impl ContextPackageReport {
    /// Summarize `package` under `selection`.
    pub fn from_package(package: &ContextPackage, selection: &ModeSelection) -> Self {
        let mut placement_counts: Vec<(PlacementBlock, usize)> = Vec::new();
        for entry in &package.placement_plan.entries {
            match placement_counts
                .iter_mut()
                .find(|(block, _)| *block == entry.block)
            {
                Some((_, count)) => *count += 1,
                None => placement_counts.push((entry.block, 1)),
            }
        }
        placement_counts.sort_by_key(|(block, _)| *block);
        Self {
            context_id: package.context_id.clone(),
            project_revision: package.project_revision.clone(),
            modes: selection.modes.clone(),
            primary_mode: selection.primary,
            selection_reasons: selection.reasons.clone(),
            included_items: package.all_items().count(),
            required_items: package.required_items.len(),
            excluded_items: package.excluded_items.len(),
            included_paths: package.included_paths.len(),
            excluded_paths: package.excluded_paths.len(),
            summaries: package.summaries.len(),
            redactions: package.redactions.len(),
            omitted_for_capacity: package.omitted_for_capacity.len(),
            capacity_exceeded: package.capacity_allocation.exceeded,
            attention_gate_satisfied: package.attention_gate().satisfied,
            placement_counts,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_are_exactly_six_modes_and_no_seventh() {
        assert_eq!(ContextMode::ALL.len(), 6);
        let tokens: Vec<&str> = ContextMode::ALL.iter().map(|mode| mode.as_str()).collect();
        assert_eq!(
            tokens,
            vec![
                "EXACT",
                "SEMANTIC",
                "TEMPORAL",
                "STRUCTURED_MEMORY",
                "LARGE_CONTEXT",
                "COMPACTED"
            ]
        );
        assert!(ContextMode::LargeContext.is_large_context());
        assert!(!ContextMode::LargeContext.is_indexed_retrieval());
        assert!(ContextMode::Compacted.is_indexed_retrieval());
    }

    #[test]
    fn small_context_provider_uses_retrieval_not_large_context() {
        let input = ModeSelectionInput {
            task_phase: TaskPhase::Synthesis,
            context_capacity_units: Some(1_000),
            large_context_estimate_units: 8_000,
            dependency_anchors: 3,
            ..ModeSelectionInput::default()
        };
        let selection = ContextModePlanner::new().select(&input);
        assert!(!selection.uses_large_context());
        assert!(selection.uses_retrieval());
        assert!(selection.modes.contains(&ContextMode::Semantic));
        let fallback = selection.capacity_fallback.expect("capacity fallback");
        assert_eq!(fallback.shortfall_units, 7_000);
        assert_eq!(
            fallback.fallback_modes,
            vec![ContextMode::Semantic, ContextMode::Exact]
        );
        assert_eq!(fallback.omission.mode, ContextMode::LargeContext);
    }

    #[test]
    fn large_context_provider_can_pack_the_repository() {
        let input = ModeSelectionInput {
            task_phase: TaskPhase::Synthesis,
            context_capacity_units: Some(100_000),
            large_context_estimate_units: 80_000,
            cache_available: true,
            ..ModeSelectionInput::default()
        };
        let selection = ContextModePlanner::new().select(&input);
        assert!(selection.uses_large_context());
        assert!(selection.capacity_fallback.is_none());
        assert_eq!(selection.primary, ContextMode::LargeContext);
    }

    #[test]
    fn no_declared_capacity_never_selects_large_context() {
        let input = ModeSelectionInput {
            large_context_estimate_units: 10,
            ..ModeSelectionInput::default()
        };
        let selection = ContextModePlanner::new().select(&input);
        assert!(!selection.uses_large_context());
        assert!(selection.capacity_fallback.is_none());
        assert_eq!(selection.primary, ContextMode::Exact);
    }

    #[test]
    fn pinned_targets_make_exact_primary() {
        let input = ModeSelectionInput {
            task_phase: TaskPhase::Synthesis,
            context_capacity_units: Some(100),
            large_context_estimate_units: 10,
            pinned_targets: 2,
            dependency_anchors: 1,
            ..ModeSelectionInput::default()
        };
        let selection = ContextModePlanner::new().select(&input);
        assert_eq!(selection.primary, ContextMode::Exact);
        assert!(selection.modes.contains(&ContextMode::LargeContext));
    }

    #[test]
    fn selection_is_deterministic_and_canonically_ordered() {
        let input = ModeSelectionInput {
            task_phase: TaskPhase::Repair,
            context_capacity_units: Some(50),
            large_context_estimate_units: 60,
            dependency_anchors: 1,
            temporal_events: 2,
            structured_memory_entries: 3,
            failure_fingerprints: 1,
            uncertainties: 1,
            compacted_history: true,
            ..ModeSelectionInput::default()
        };
        let planner = ContextModePlanner::new();
        let first = planner.select(&input);
        let second = planner.select(&input);
        assert_eq!(first, second);
        let mut sorted = first.modes.clone();
        sorted.sort_by_key(|mode| ContextMode::ALL.iter().position(|m| m == mode));
        assert_eq!(first.modes, sorted);
        assert_eq!(first.modes.len(), 5);
    }

    #[test]
    fn fallback_never_silently_truncates_and_is_recorded() {
        let input = ModeSelectionInput::new(TaskPhase::Build)
            .with_capacity(10)
            .with_large_context_estimate(11);
        let selection = ContextModePlanner::new().select(&input);
        let omissions = selection.capacity_driven_omissions();
        assert_eq!(omissions.len(), 1);
        assert_eq!(omissions[0].shortfall_units, 1);
        assert!(omissions[0].reason.contains("semantic/exact"));
    }

    #[test]
    fn retrieval_plan_routes_anchors_by_kind() {
        use crate::item::Anchor;

        let input = ModeSelectionInput {
            context_capacity_units: Some(100),
            large_context_estimate_units: 1_000,
            dependency_anchors: 1,
            temporal_events: 1,
            structured_memory_entries: 1,
            ..ModeSelectionInput::default()
        };
        let selection = ContextModePlanner::new().select(&input);
        let anchors = vec![
            Anchor::semantic("sym1", "h1"),
            Anchor::temporal("evt1", "h2"),
            Anchor::evidence("ev1", "h3"),
        ];
        let plan = plan_retrieval(&selection, &anchors);
        let retrievers: Vec<RetrieverKind> = plan.iter().map(|op| op.retriever).collect();
        assert_eq!(
            retrievers,
            vec![
                RetrieverKind::ExactRetriever,
                RetrieverKind::SemanticRetriever,
                RetrieverKind::DependencyExpander,
                RetrieverKind::TemporalRetriever,
                RetrieverKind::MemoryRetriever,
                RetrieverKind::EvidenceRetriever,
            ]
        );
        let exact = &plan[0];
        assert_eq!(exact.anchors, vec!["sym1"]);
        let temporal = plan
            .iter()
            .find(|op| op.retriever == RetrieverKind::TemporalRetriever)
            .unwrap();
        assert_eq!(temporal.anchors, vec!["evt1"]);
        let evidence = plan
            .iter()
            .find(|op| op.retriever == RetrieverKind::EvidenceRetriever)
            .unwrap();
        assert_eq!(evidence.anchors, vec!["ev1"]);
        // The plan is deterministic.
        assert_eq!(plan, plan_retrieval(&selection, &anchors));
    }

    #[test]
    fn large_context_retrieval_uses_hierarchical_synthesis() {
        let input = ModeSelectionInput::new(TaskPhase::Synthesis)
            .with_capacity(1_000)
            .with_large_context_estimate(500);
        let selection = ContextModePlanner::new().select(&input);
        let plan = plan_retrieval(&selection, &[Anchor::semantic("sym1", "h1")]);
        let large = plan
            .iter()
            .find(|op| op.mode == ContextMode::LargeContext)
            .expect("large-context operation");
        assert_eq!(large.retriever, RetrieverKind::HierarchicalSynthesizer);
        assert_eq!(large.anchors, vec!["sym1"]);
    }

    #[test]
    fn all_twelve_selection_dimensions_are_present_and_populated() {
        let input = ModeSelectionInput {
            task_phase: TaskPhase::Synthesis,
            goal_relevance: 2,
            project_revision: "proj-rev-7".into(),
            plan_revision: "plan-rev-3".into(),
            context_capacity_units: Some(100_000),
            large_context_estimate_units: 80_000,
            pinned_targets: 1,
            dependency_anchors: 1,
            symbol_relationship: 1,
            temporal_events: 2,
            evidence_freshness: vec![EvidenceFrontierEntry {
                claim_id: "claim-1".into(),
                state: EvidenceFrontierState::Unresolved,
            }],
            structured_memory_entries: 1,
            failure_fingerprints: 1,
            uncertainties: 1,
            provider_capabilities: AttentionBudget::profiled("profile-1", Some(100_000)),
            compacted_history: true,
            cache_available: true,
        };
        let selection = ContextModePlanner::new().select(&input);
        assert_eq!(selection.project_revision, "proj-rev-7");
        assert_eq!(selection.plan_revision, "plan-rev-3");
        assert_eq!(selection.primary, ContextMode::Exact);
        for mode in ContextMode::ALL {
            assert!(
                selection.modes.contains(&mode),
                "every mode is reachable when its dimension is populated: {mode:?}"
            );
        }
        let exact_reason = selection
            .reasons
            .iter()
            .find(|reason| reason.mode == ContextMode::Exact)
            .unwrap();
        assert!(exact_reason.reason.contains("goal-relevant"));
        assert!(exact_reason.reason.contains("proj-rev-7"));
        assert!(exact_reason.reason.contains("plan-rev-3"));
        let semantic_reason = selection
            .reasons
            .iter()
            .find(|reason| reason.mode == ContextMode::Semantic)
            .unwrap();
        assert!(semantic_reason.reason.contains("symbol relationships"));
        let large_reason = selection
            .reasons
            .iter()
            .find(|reason| reason.mode == ContextMode::LargeContext)
            .unwrap();
        assert!(large_reason.reason.contains("profile-1"));
        assert!(large_reason.reason.contains("prefix caching=true"));
    }

    #[test]
    fn evidence_freshness_and_symbol_relationships_select_their_modes() {
        let input = ModeSelectionInput {
            evidence_freshness: vec![EvidenceFrontierEntry {
                claim_id: "claim-1".into(),
                state: EvidenceFrontierState::Contradicted,
            }],
            symbol_relationship: 1,
            ..ModeSelectionInput::default()
        };
        let selection = ContextModePlanner::new().select(&input);
        assert!(selection.modes.contains(&ContextMode::Semantic));
        assert!(selection.modes.contains(&ContextMode::StructuredMemory));
        assert_eq!(selection.primary, ContextMode::Semantic);
    }

    #[test]
    fn package_report_counts_match_the_package() {
        use crate::assembly::{AssemblyRequest, ContextOrchestrator, RevisionBinding};
        use crate::fidelity::FidelityContent;
        use crate::item::{ContextItemKind, ContextItemRef, Provenance, ProvenanceSource};

        let binding = RevisionBinding::new("c1", "cr1", "gr1", "pr1", "proj1", "er1", "ws1");
        let item = ContextItemRef::new("a", ContextItemKind::File, FidelityContent::exact("abcd"))
            .with_provenance(Provenance::new(
                ProvenanceSource::Ledger,
                "e1",
                "proj1",
                "h1",
            ))
            .with_project_revision("proj1")
            .with_path("src/a.rs");
        let package = ContextOrchestrator::new()
            .assemble(AssemblyRequest::new(binding, vec![item]))
            .unwrap();
        let selection =
            ContextModePlanner::new().select(&ModeSelectionInput::new(TaskPhase::Synthesis));
        let report = ContextPackageReport::from_package(&package, &selection);
        assert_eq!(report.context_id, "c1");
        assert_eq!(report.included_items, 1);
        assert_eq!(report.included_paths, 1);
        assert_eq!(report.primary_mode, ContextMode::Exact);
        assert_eq!(
            report
                .placement_counts
                .iter()
                .map(|(_, count)| *count)
                .sum::<usize>(),
            1
        );
    }
}
