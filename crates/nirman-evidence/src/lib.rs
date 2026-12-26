//! `nirman-evidence` — `EvidenceAuthority`, the evidence dependency graph,
//! `ExportVerificationRecord` verification, and `CapabilityPromotionAuthority`
//! (TA §57.1).
//!
//! M5 scope: the canonical `EvidenceRecord` (nirman-schemas.md §2.19), the
//! canonical `EvidenceDependency` (§2.30), deterministic cascading
//! invalidation (build spec §5.7.4), supersession, and the completion-support
//! query. Evidence records are data; only [`EvidenceGraph`] assigns freshness
//! and decides whether a record may support completion.
//!
//! M19/M20 scope: the observation-subject rule per evidence kind (TA §23.3),
//! the set-wide completion-support query, [`ValidationResult`] with its
//! dependency-aware support evaluation (TA §84.2), affected-test selection,
//! cached-result reuse, and regression sharding inputs (TA §23.5), and
//! observational-only [`RuntimeTelemetry`] (TA §23.4).

pub mod certification;
pub mod dependency;
pub mod gate;
pub mod graph;
pub mod record;
pub mod selection;
pub mod telemetry;
pub mod validation;

pub use certification::{
    BUILD_GATE_STAGES, CertificationDecision, CertificationOutcome, CompletionDecision,
    CompletionEvaluationRefusal,
};
pub use gate::{BuildGateRecord, GateDefect, GateStage};

pub use dependency::{
    DependencyType, EvidenceDependency, EvidenceDependencyId, InvalidationCause, InvalidationReason,
};
pub use graph::{
    CompletionRefusal, CompletionRefusalKind, CompletionSupport, CompletionSupportSummary,
    EvidenceGraph, EvidenceGraphError, InvalidationOutcome, InvalidationRoot,
};
pub use record::{
    CommandOrSource, EvidenceCaptureContext, EvidenceCaptureError, EvidenceFreshness,
    EvidenceProvenance, EvidenceRecord, EvidenceResult, EvidenceSubject, EvidenceType,
    ReproducibilityStatus,
};
pub use selection::{
    AffectedTestSelectionInputs, CachedTestResult, RegressionShard, RegressionShardingInputs,
    TestCaseInputs, TestResultReuseKey,
};
pub use telemetry::{ResourceUsage, RuntimeTelemetry, TokenUsage};
pub use validation::{ValidationOutcome, ValidationRefusal, ValidationResult, ValidationSupport};
