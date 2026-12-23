//! `nirman-preview` — the deterministic preview projection data path
//! (TA §10.7; build spec §69.3, §71.1).
//!
//! M9 foundation scope:
//!
//! - [`PreviewCoordinator`], the sole service that sequences preview creation,
//!   launch, reload, promotion, invalidation, and rollback through the TA §73.4
//!   state machine and its `previewAuthorityState` projection (TA §73.3–§73.7);
//! - [`FrameStamp`] and [`LaunchSession`] as the canonical transport and launch
//!   identities of `nirman-schemas.md` §2.136–§2.137;
//! - [`FrameRing`], the bounded shared-memory frame ring with `DROP_OLDEST`
//!   backpressure and drop accounting;
//! - [`PreviewProjectionReducer`], the single reducer that applies durable
//!   events by sequence and compatible identity;
//! - [`SessionMonitor`] for IDLE/LOST detection;
//! - [`PreviewLabel`] with monotonic promotion rules and
//!   [`PreviewPromotionGate`] as the only source of verification, including
//!   the complete required evidence profile of TA §73.5.1;
//! - [`CandidateIdentity`] currentness and [`Paintability`] as display-only
//!   questions, and [`ReconnectSnapshot`] admission;
//! - [`LastKnownGoodPreview`] durable last-known-good protection and rollback.
//!
//! Frames are pixels and events are meaning: a frame never updates the
//! projection, and no screenshot, model claim, or build alone can promote a
//! preview.

mod coordinator;
mod currentness;
mod frame;
mod label;
mod launch;
mod lkg;
mod promotion;
mod reducer;
mod ring;
mod session;

pub use coordinator::{
    CandidatePromotion, DEFAULT_FRAME_RING_CAPACITY, FrameDelivery, FrameGap, LaunchLifecycle,
    LaunchRefusal, LiveLaunch, LivenessReport, PreviewAuthorityState, PreviewCoordinator,
    PreviewStage, PreviewSurface, PreviewTransitionRefusal, PromotionAttempt, ResumeOutcome,
};
pub use currentness::{
    CandidateCurrentness, CandidateIdentity, IdentityMismatch, Paintability, ReconnectOutcome,
    ReconnectSnapshot, assess_candidate_currentness,
};
pub use frame::{FrameBinding, FrameStamp};
pub use label::PreviewLabel;
pub use launch::LaunchSession;
pub use lkg::{LastKnownGoodPreview, RollbackOutcome};
pub use promotion::{
    PreviewPromotionGate, PromotionBlockers, PromotionCandidate, PromotionDecision,
    PromotionEvidenceKind, PromotionRefusal, RequiredEvidenceProfile, VerifiedPromotion,
};
pub use reducer::{
    ApplyOutcome, EventDisposition, FrameAcceptance, PreviewEvent, PreviewEventType,
    PreviewProjection, PreviewProjectionReducer, QuarantineReason, QuarantinedEvent, RejectReason,
    ReplayRequest, StreamStatus,
};
pub use ring::{FrameNotice, FrameRing, RingFrame, RingPushResult, TRANSPORT_KIND};
pub use session::{LivenessTransition, SessionLiveness, SessionMonitor};

// Canonical schema records required by the command-payload
// coverage check (build spec §67.11). Field-list types only.

/// Canonical `PreviewRequest` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PreviewRequest {
    /// `androidApiLevel` field of the canonical record.
    pub android_api_level: u32,
    /// `assetManifestVersion` field of the canonical record.
    pub asset_manifest_version: String,
    /// `buildIdentity` field of the canonical record.
    pub build_identity: String,
    /// `buildVariant` field of the canonical record.
    pub build_variant: String,
    /// `changedPaths` field of the canonical record.
    pub changed_paths: Vec<String>,
    /// `checkpointId` field of the canonical record.
    pub checkpoint_id: String,
    /// `contractVersion` field of the canonical record.
    pub contract_version: String,
    /// `deviceId` field of the canonical record.
    pub device_id: String,
    /// `policyDecisionId` field of the canonical record.
    pub policy_decision_id: String,
    /// `projectId` field of the canonical record.
    pub project_id: String,
    /// `projectRevisionId` field of the canonical record.
    pub project_revision_id: String,
    /// `requestId` field of the canonical record.
    pub request_id: String,
    /// `requestedMode` field of the canonical record.
    pub requested_mode: String,
    /// `requiredEvidenceKinds` field of the canonical record.
    pub required_evidence_kinds: Vec<String>,
    /// `schemaVersion` field of the canonical record.
    pub schema_version: u32,
    /// `selectedLanguage` field of the canonical record.
    pub selected_language: String,
    /// `selectedUiFramework` field of the canonical record.
    pub selected_ui_framework: String,
    /// `sourceFingerprint` field of the canonical record.
    pub source_fingerprint: String,
    /// `taskId` field of the canonical record.
    pub task_id: String,
    /// `technologyPlanVersion` field of the canonical record.
    pub technology_plan_version: String,
    /// `workspaceRoot` field of the canonical record.
    pub workspace_root: String,
}
