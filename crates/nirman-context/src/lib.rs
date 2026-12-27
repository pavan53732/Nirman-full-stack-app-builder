//! `nirman-context` — `ContextOrchestrator` and the build spec §53.1
//! components, `MemoryStore`/`MemoryWriter`, and `ContextPackage` assembly
//! (TA §57.1, TA §59).
//!
//! `ContextPackage` is a derived projection with no authority. It is
//! revision-bound and sealed with an integrity hash; it never mutates
//! project, task, evidence, preview, artifact, or completion state.

/// The name of this crate, for structured logging.
pub const CRATE: &str = "nirman-context";

pub mod assembly;
pub mod cache;
pub mod capacity;
pub mod change;
pub mod change_projector;
pub mod conversation;
pub mod fidelity;
pub mod item;
pub mod memory;
pub mod mode;
pub mod package;
pub mod secrets;

pub use assembly::{
    AssemblyRequest, ContextAssemblyError, ContextOrchestrator, PackageAttendability,
    RevisionBinding, anchor_kinds, default_selection_reason,
};
pub use cache::{
    CONTEXT_CACHE_POLICY_FIELDS, CacheBreakpointPolicy, CacheInvalidationEvent, CacheKeyInputs,
    CacheOutcome, CachePolicyError, CompactionTrigger, CompactionTriggerKind, ContextCachePolicy,
    ContextGovernanceRecord, ContextGovernanceState, ProtectedContextClass, RedactionPolicy,
    TelemetryDisclosure,
};
pub use capacity::{
    CapacityAdmission, CapacityAllocation, CapacityPlan, ContextCapacityPlanner,
    DeclaredContextCapacity, FidelityReduction, OmissionReason, OmittedItem, PlannedItem,
    ProviderContextCapacity, select_provider_capacity,
};
pub use change::{
    CHANGE_IMPACT_REPORT_FIELDS, CHANGE_REPORT_RECORD_FIELDS, ChangeCauseType, ChangeContextInputs,
    ChangeImpactReport, ChangeIntelligenceError, ChangeReportRecord, ChangeReportStatus,
    FieldProvenance, InMemoryChangeIntelligenceStore, ProjectionStatus, SourcePrecedence,
};
pub use change_projector::{
    ChangeIntelligenceProjector, ChangeInvalidationProjection, ChangeProjectionInputs,
    ProjectionEvidence, ProjectionFailure, ProjectionGap, ProjectionImpact, ProjectionOutcome,
    ProjectionPreview, ProjectionRecovery, ProjectionTransaction, ProjectionValidation,
};
pub use conversation::{
    AttachmentDeletionStatus, ContinuationDecision, ContinuationOutcome, Conversation,
    ConversationAttachment, ConversationCommit, ConversationContinuationResolver,
    ConversationDecision, ConversationDecisionIndex, ConversationError, ConversationMessage,
    ConversationRebaseRecord, ConversationRequirement, ConversationRequirementIndex,
    ConversationSuggestion, ConversationTaskLink, InMemoryConversationStore, InterveningChanges,
    MessageRole, ProposalStatus, RevisionConsistency, SuggestionStatus,
};
pub use fidelity::{Fidelity, FidelityContent, estimate_units};
pub use item::{
    Anchor, AnchorKind, ContextItemKind, ContextItemRef, ContextRole, EssentialRole, Premise,
    Provenance, ProvenanceSource, SelectionReason,
};
pub use memory::{
    InMemoryMemoryStore, MemoryClass, MemoryError, MemoryOrigin, MemoryProposal, MemoryProvenance,
    MemoryQuery, MemoryRecord, MemoryScope, MemoryStore, MemoryWriteOutcome, MemoryWriter,
    RuntimeImprovementEntry, RuntimeImprovementQuery, RuntimeImprovementStore, admit_memory,
};
pub use mode::{
    CapacityDrivenOmission, CapacityFallback, ContextMode, ContextModePlanner,
    ContextPackageReport, ModeSelection, ModeSelectionInput, ModeSelectionReason,
    RetrievalOperation, RetrieverKind, TaskPhase, plan_retrieval,
};
pub use package::{
    AttendabilityEntry, AttendabilityState, AttentionBudget, AttentionGate, CONTEXT_PACKAGE_FIELDS,
    ContextItem, ContextPackage, EvidenceFrontierEntry, EvidenceFrontierState, ExcludedItem,
    ExclusionReason, FidelityEntry, PlacementBlock, PlacementEntry, PlacementPlan, RecallProbe,
    Redaction, RedactionReason, SelectionReasonEntry, SelectionScore, SummaryEntry, TokenEstimate,
    collect_anchors, plan_attendability, plan_placement,
};
pub use secrets::{FilteredContent, RedactionFilter, SecretKind};
