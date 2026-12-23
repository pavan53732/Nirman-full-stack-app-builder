//! Context item references and their provenance (BS §53.3, TA §59.1).
//!
//! An item reference is an input to assembly, not an authority: it names
//! content, the revision it was observed at, and where it came from. Assembly
//! refuses an item whose provenance is incomplete or whose revision disagrees
//! with the requested binding.

use crate::fidelity::{Fidelity, FidelityContent, estimate_units};

/// What an item is, as listed by the assembly contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum ContextItemKind {
    /// A file or path.
    #[default]
    File,
    /// A symbol or declaration.
    Symbol,
    /// A runtime, tool, or device observation.
    Observation,
    /// A memory record.
    MemoryEntry,
    /// A model hypothesis.
    Hypothesis,
    /// A strategy that was tried and rejected.
    RejectedStrategy,
    /// An evidence-frontier trigger.
    EvidenceTrigger,
}

impl ContextItemKind {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::File => "FILE",
            Self::Symbol => "SYMBOL",
            Self::Observation => "OBSERVATION",
            Self::MemoryEntry => "MEMORY_ENTRY",
            Self::Hypothesis => "HYPOTHESIS",
            Self::RejectedStrategy => "REJECTED_STRATEGY",
            Self::EvidenceTrigger => "EVIDENCE_TRIGGER",
        }
    }

    const fn rank(self) -> u8 {
        match self {
            Self::File => 0,
            Self::Symbol => 1,
            Self::Observation => 2,
            Self::MemoryEntry => 3,
            Self::Hypothesis => 4,
            Self::RejectedStrategy => 5,
            Self::EvidenceTrigger => 6,
        }
    }
}

/// The working-set partition an item belongs to (BS §53.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum ContextRole {
    /// Required context. It is never evicted or reduced.
    Required,
    /// Active task context.
    #[default]
    Active,
    /// Supporting context.
    Supporting,
    /// Historical context.
    Historical,
    /// Explicitly excluded context.
    Excluded,
}

impl ContextRole {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Required => "REQUIRED",
            Self::Active => "ACTIVE",
            Self::Supporting => "SUPPORTING",
            Self::Historical => "HISTORICAL",
            Self::Excluded => "EXCLUDED",
        }
    }

    const fn rank(self) -> u8 {
        match self {
            Self::Required => 0,
            Self::Active => 1,
            Self::Supporting => 2,
            Self::Historical => 3,
            Self::Excluded => 4,
        }
    }

    /// Capacity reduction order: historical and supporting context give way
    /// before active context, and required context never gives way.
    pub const fn reduction_rank(self) -> u8 {
        match self {
            Self::Historical => 0,
            Self::Supporting => 1,
            Self::Active => 2,
            Self::Required => 3,
            Self::Excluded => 4,
        }
    }
}

/// Why an item may not be reduced or evicted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EssentialRole {
    /// An active mutation target.
    MutationTarget,
    /// An active interface definition.
    Interface,
    /// Required acceptance evidence.
    AcceptanceEvidence,
    /// A required constraint or locked decision.
    RequiredConstraint,
}

impl EssentialRole {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MutationTarget => "MUTATION_TARGET",
            Self::Interface => "INTERFACE",
            Self::AcceptanceEvidence => "ACCEPTANCE_EVIDENCE",
            Self::RequiredConstraint => "REQUIRED_CONSTRAINT",
        }
    }
}

/// Where an item came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ProvenanceSource {
    /// The durable event ledger.
    #[default]
    Ledger,
    /// A tool or device observation.
    ToolObservation,
    /// A user instruction.
    UserInstruction,
    /// The memory store.
    MemoryStore,
    /// A model proposal.
    ModelProposal,
    /// The evidence graph.
    Evidence,
}

impl ProvenanceSource {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ledger => "LEDGER",
            Self::ToolObservation => "TOOL_OBSERVATION",
            Self::UserInstruction => "USER_INSTRUCTION",
            Self::MemoryStore => "MEMORY_STORE",
            Self::ModelProposal => "MODEL_PROPOSAL",
            Self::Evidence => "EVIDENCE",
        }
    }
}

/// Provenance carried by every context item.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Provenance {
    /// The provenance class.
    pub source: ProvenanceSource,
    /// Stable identity of the source (event, decision, file, or proposal id).
    pub source_id: String,
    /// Source event ids backing the item.
    pub source_event_ids: Vec<String>,
    /// The project revision the source was observed at.
    pub project_revision: String,
    /// Hash of the source content.
    pub content_hash: String,
}

impl Provenance {
    /// Complete provenance for an item.
    pub fn new(
        source: ProvenanceSource,
        source_id: impl Into<String>,
        project_revision: impl Into<String>,
        content_hash: impl Into<String>,
    ) -> Self {
        Self {
            source,
            source_id: source_id.into(),
            source_event_ids: Vec::new(),
            project_revision: project_revision.into(),
            content_hash: content_hash.into(),
        }
    }

    /// Attach source event ids.
    #[must_use]
    pub fn with_source_event_ids(mut self, ids: Vec<String>) -> Self {
        self.source_event_ids = ids;
        self
    }

    /// Whether the provenance names a source, a revision, and a content hash.
    pub fn is_complete(&self) -> bool {
        !self.source_id.trim().is_empty()
            && !self.project_revision.trim().is_empty()
            && !self.content_hash.trim().is_empty()
    }
}

/// An anchor an item is bound to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum AnchorKind {
    /// A repository semantic anchor.
    #[default]
    Semantic,
    /// A temporal or causal anchor.
    Temporal,
    /// An evidence anchor.
    Evidence,
}

impl AnchorKind {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Semantic => "SEMANTIC",
            Self::Temporal => "TEMPORAL",
            Self::Evidence => "EVIDENCE",
        }
    }
}

/// One anchor reference.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Anchor {
    /// Anchor identity.
    pub anchor_id: String,
    /// Hash of the anchored content.
    pub content_hash: String,
    /// Anchor kind.
    pub kind: AnchorKind,
}

impl Anchor {
    /// A semantic anchor.
    pub fn semantic(anchor_id: impl Into<String>, content_hash: impl Into<String>) -> Self {
        Self {
            anchor_id: anchor_id.into(),
            content_hash: content_hash.into(),
            kind: AnchorKind::Semantic,
        }
    }

    /// A temporal anchor.
    pub fn temporal(anchor_id: impl Into<String>, content_hash: impl Into<String>) -> Self {
        Self {
            anchor_id: anchor_id.into(),
            content_hash: content_hash.into(),
            kind: AnchorKind::Temporal,
        }
    }

    /// An evidence anchor.
    pub fn evidence(anchor_id: impl Into<String>, content_hash: impl Into<String>) -> Self {
        Self {
            anchor_id: anchor_id.into(),
            content_hash: content_hash.into(),
            kind: AnchorKind::Evidence,
        }
    }
}

/// A premise an item relies on (BS §43.2).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Premise {
    /// The symbol the premise is about.
    pub symbol_id: String,
    /// The revision the premise was observed at.
    pub declared_revision: String,
    /// Hash of the symbol signature.
    pub signature_hash: String,
}

impl Premise {
    /// A premise bound to a revision.
    pub fn new(
        symbol_id: impl Into<String>,
        declared_revision: impl Into<String>,
        signature_hash: impl Into<String>,
    ) -> Self {
        Self {
            symbol_id: symbol_id.into(),
            declared_revision: declared_revision.into(),
            signature_hash: signature_hash.into(),
        }
    }
}

/// Why an item was selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SelectionReason {
    /// A pinned mutation target.
    RequiredMutationTarget,
    /// An active interface.
    RequiredInterface,
    /// An active constraint or locked decision.
    ActiveConstraint,
    /// An evidence-frontier claim.
    EvidenceFrontier,
    /// A dependency neighborhood.
    DependencyNeighborhood,
    /// Historical context.
    HistoricalContext,
    /// An explicit reference.
    #[default]
    ExplicitReference,
    /// Memory retrieval.
    MemoryRetrieval,
    /// A hypothesis.
    Hypothesis,
    /// A rejected strategy.
    RejectedStrategy,
}

impl SelectionReason {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RequiredMutationTarget => "REQUIRED_MUTATION_TARGET",
            Self::RequiredInterface => "REQUIRED_INTERFACE",
            Self::ActiveConstraint => "ACTIVE_CONSTRAINT",
            Self::EvidenceFrontier => "EVIDENCE_FRONTIER",
            Self::DependencyNeighborhood => "DEPENDENCY_NEIGHBORHOOD",
            Self::HistoricalContext => "HISTORICAL_CONTEXT",
            Self::ExplicitReference => "EXPLICIT_REFERENCE",
            Self::MemoryRetrieval => "MEMORY_RETRIEVAL",
            Self::Hypothesis => "HYPOTHESIS",
            Self::RejectedStrategy => "REJECTED_STRATEGY",
        }
    }
}

/// One context item reference supplied to assembly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextItemRef {
    /// Stable item identity.
    pub item_id: String,
    /// What the item is.
    pub kind: ContextItemKind,
    /// The item's content at each fidelity.
    pub content: FidelityContent,
    /// Where the item came from.
    pub provenance: Provenance,
    /// The project revision the item is bound to.
    pub project_revision: String,
    /// The plan revision the item is bound to, when it is plan-derived.
    pub plan_revision: Option<String>,
    /// Repository path, when the item is path-backed.
    pub path: Option<String>,
    /// Working-set partition.
    pub role: ContextRole,
    /// Why the item may not be reduced, when it is essential.
    pub essential_role: Option<EssentialRole>,
    /// Anchors the item is bound to.
    pub anchors: Vec<Anchor>,
    /// Premises the item relies on.
    pub premises: Vec<Premise>,
    /// Why the item was selected.
    pub selection_reason: SelectionReason,
    /// Deterministic selection score.
    pub score: i64,
}

impl ContextItemRef {
    /// A new item in the `ACTIVE` partition with empty provenance.
    pub fn new(
        item_id: impl Into<String>,
        kind: ContextItemKind,
        content: FidelityContent,
    ) -> Self {
        Self {
            item_id: item_id.into(),
            kind,
            content,
            provenance: Provenance::default(),
            project_revision: String::new(),
            plan_revision: None,
            path: None,
            role: ContextRole::Active,
            essential_role: None,
            anchors: Vec::new(),
            premises: Vec::new(),
            selection_reason: SelectionReason::ExplicitReference,
            score: 0,
        }
    }

    /// Set the provenance.
    #[must_use]
    pub fn with_provenance(mut self, provenance: Provenance) -> Self {
        self.provenance = provenance;
        self
    }

    /// Bind the item to a project revision.
    #[must_use]
    pub fn with_project_revision(mut self, revision: impl Into<String>) -> Self {
        self.project_revision = revision.into();
        self
    }

    /// Bind the item to a plan revision.
    #[must_use]
    pub fn with_plan_revision(mut self, revision: impl Into<String>) -> Self {
        self.plan_revision = Some(revision.into());
        self
    }

    /// Set the repository path.
    #[must_use]
    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Set the working-set partition.
    #[must_use]
    pub fn with_role(mut self, role: ContextRole) -> Self {
        self.role = role;
        self
    }

    /// Mark the item as essential.
    #[must_use]
    pub fn with_essential_role(mut self, role: EssentialRole) -> Self {
        self.essential_role = Some(role);
        self
    }

    /// Add an anchor.
    #[must_use]
    pub fn with_anchor(mut self, anchor: Anchor) -> Self {
        self.anchors.push(anchor);
        self
    }

    /// Add a premise.
    #[must_use]
    pub fn with_premise(mut self, premise: Premise) -> Self {
        self.premises.push(premise);
        self
    }

    /// Set the selection reason.
    #[must_use]
    pub fn with_selection_reason(mut self, reason: SelectionReason) -> Self {
        self.selection_reason = reason;
        self
    }

    /// Set the selection score.
    #[must_use]
    pub fn with_score(mut self, score: i64) -> Self {
        self.score = score;
        self
    }

    /// Whether this item is protected from reduction, omission, or exclusion.
    ///
    /// Protection is carried by the required partition, by an essential role
    /// (mutation target, interface, acceptance evidence, required constraint),
    /// or by a selection reason that names an active mutation target,
    /// interface, or constraint (BS §53.3, §53.11; TA §59.3). The two labels
    /// are independent inputs, so either one protects the item.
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

    /// Whether capacity fit may reduce or omit this item.
    ///
    /// Required context, mutation targets, interfaces, acceptance evidence,
    /// and required constraints are never reducible (BS §53.3, TA §59.3).
    pub fn is_reducible(&self) -> bool {
        !self.is_protected()
    }

    /// Estimated context units at `fidelity`.
    pub fn units_at(&self, fidelity: Fidelity) -> u64 {
        estimate_units(&self.content.representation(fidelity))
    }

    /// Deterministic assembly order key.
    pub fn order_key(&self) -> (u8, u8, &str) {
        (self.role.rank(), self.kind.rank(), self.item_id.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_and_essential_items_are_not_reducible() {
        let base = ContextItemRef::new("i", ContextItemKind::File, FidelityContent::exact("x"));
        assert!(base.clone().is_reducible());
        assert!(!base.clone().with_role(ContextRole::Required).is_reducible());
        assert!(
            !base
                .with_essential_role(EssentialRole::MutationTarget)
                .is_reducible()
        );
    }

    #[test]
    fn protected_selection_reasons_are_not_reducible() {
        let base = ContextItemRef::new("i", ContextItemKind::File, FidelityContent::exact("x"));
        for reason in [
            SelectionReason::RequiredMutationTarget,
            SelectionReason::RequiredInterface,
            SelectionReason::ActiveConstraint,
        ] {
            let item = base.clone().with_selection_reason(reason);
            assert!(item.is_protected(), "{reason:?} protects the item");
            assert!(!item.is_reducible(), "{reason:?} is not reducible");
        }
        assert!(
            base.with_selection_reason(SelectionReason::HistoricalContext)
                .is_reducible()
        );
    }

    #[test]
    fn provenance_requires_source_revision_and_hash() {
        assert!(!Provenance::default().is_complete());
        assert!(Provenance::new(ProvenanceSource::Ledger, "e1", "r1", "h1").is_complete());
    }

    #[test]
    fn order_key_is_partition_then_kind_then_id() {
        let a = ContextItemRef::new("b", ContextItemKind::Symbol, FidelityContent::exact("x"))
            .with_role(ContextRole::Required);
        let b = ContextItemRef::new("a", ContextItemKind::File, FidelityContent::exact("x"))
            .with_role(ContextRole::Active);
        assert!(a.order_key() < b.order_key());
    }
}
