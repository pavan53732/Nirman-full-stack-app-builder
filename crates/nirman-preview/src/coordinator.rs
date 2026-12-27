//! The preview coordinator: the sole service allowed to create, reload,
//! install, promote, invalidate, or roll back a live Android preview
//! (TA §73.3, §73.4, §73.7; build spec §69.4, §69.8).
//!
//! [`PreviewCoordinator`] composes the crate's existing pieces rather than
//! reimplementing them:
//!
//! - [`PreviewStage`] is the TA §73.4 pipeline machine; [`PreviewAuthorityState`]
//!   is the durable `PreviewRevision.previewAuthorityState` vocabulary of
//!   `nirman-schemas.md` §1.35 and build spec §69.4. A stage may move only along
//!   the transitions [`PreviewStage::legal_successors`] lists; every other move
//!   is a typed [`PreviewTransitionRefusal`], never a silent success.
//! - [`LaunchSession`] is the durable launch identity (`nirman-schemas.md`
//!   §2.136). Its lifecycle is `start → commit → observe` with `reload` and
//!   `stop` on top; the record itself carries no status field.
//! - [`FrameRing`] and [`FrameStamp`] are the volatile frame pipeline. Only a
//!   complete, bound stamp whose identity matches the committed launch is ever
//!   painted, and the coordinator never fabricates a frame, a sequence, or a
//!   missing span of pixels.
//! - [`SessionMonitor`] (inside [`PreviewProjectionReducer`]) owns liveness. A
//!   lost session reports `must_emit_stream_gap` so the supervisor emits the one
//!   durable `STREAM_GAP`; the coordinator never mutates the projection itself.
//! - [`ReconnectSnapshot`] is the durable cursor a reconnect must describe. A
//!   stale cursor never clears a stale surface and never rewinds the cursor.
//! - [`LastKnownGoodPreview`] is the durable rollback target; a failed candidate
//!   cannot overwrite or delete it (TA §73.7).
//! - [`PreviewPromotionGate`] alone admits promotion, and the coordinator only
//!   offers it candidates that are current against the committed launch and the
//!   active frame binding.
//!
//! The coordinator holds no authority of its own beyond the sequencing TA §73.3
//! grants it: it proposes, and the gate, the reducer, the evidence authority,
//! and the completion evaluator decide.

use std::fmt;

use nirman_evidence::EvidenceGraph;

use crate::PreviewRequest;
use crate::currentness::{
    CandidateCurrentness, CandidateIdentity, IdentityMismatch, Paintability, ReconnectOutcome,
    ReconnectSnapshot, assess_candidate_currentness,
};
use crate::frame::{FrameBinding, FrameStamp};
use crate::label::PreviewLabel;
use crate::launch::LaunchSession;
use crate::lkg::{LastKnownGoodPreview, RollbackOutcome};
use crate::promotion::{
    PreviewPromotionGate, PromotionBlockers, PromotionCandidate, PromotionDecision,
    RequiredEvidenceProfile, VerifiedPromotion,
};
use crate::reducer::{
    ApplyOutcome, FrameAcceptance, PreviewEvent, PreviewEventType, PreviewProjection,
    PreviewProjectionReducer, StreamStatus,
};
use crate::ring::FrameRing;
use crate::session::{LivenessTransition, SessionLiveness};

/// Default number of slots in the transport ring (TA §10.7).
pub const DEFAULT_FRAME_RING_CAPACITY: usize = 4;

/// The durable preview authority status of one `PreviewRevision`
/// (`nirman-schemas.md` §1.35, build spec §69.4).
///
/// The variants and their tokens are exactly the schema enumeration; this type
/// adds nothing to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreviewAuthorityState {
    /// `REQUESTED`.
    Requested,
    /// `BUILDING`.
    Building,
    /// `INSTALLING`.
    Installing,
    /// `LAUNCHING`.
    Launching,
    /// `OBSERVING`.
    Observing,
    /// `CONNECTED`.
    Connected,
    /// `STALE`.
    Stale,
    /// `INVALIDATED`.
    Invalidated,
    /// `LOST`.
    Lost,
    /// `BLOCKED`.
    Blocked,
}

impl PreviewAuthorityState {
    /// The canonical schema token for this state.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Requested => "REQUESTED",
            Self::Building => "BUILDING",
            Self::Installing => "INSTALLING",
            Self::Launching => "LAUNCHING",
            Self::Observing => "OBSERVING",
            Self::Connected => "CONNECTED",
            Self::Stale => "STALE",
            Self::Invalidated => "INVALIDATED",
            Self::Lost => "LOST",
            Self::Blocked => "BLOCKED",
        }
    }
}

/// The preview pipeline stage of TA §73.4.
///
/// The stage machine is finer than the durable authority state: several stages
/// project onto one authority value, exactly as the TA §73.4 and build spec
/// §69.4 mapping tables prescribe.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum PreviewStage {
    /// No preview request exists.
    #[default]
    NotRequested,
    /// The request was authorized against a committed project revision.
    RequestAuthorized,
    /// A build was started.
    Building,
    /// A build was observed.
    BuildObserved,
    /// An install was started.
    Installing,
    /// An install was observed.
    InstallObserved,
    /// A launch began or is in progress.
    Launching,
    /// A running application process was observed on the identified device.
    RunningObserved,
    /// A runtime interaction was observed.
    InteractionObserved,
    /// Validation evidence is being evaluated.
    Validating,
    /// The promotion gate admitted the candidate; it is current.
    PromotedCurrent,
    /// The candidate failed; it cannot replace last-known-good.
    FailedCandidate,
    /// The revision no longer represents a current, running application.
    Stale,
    /// The revision is terminally invalidated.
    Invalidated,
    /// Recovery is in progress for a lost or failed runtime.
    Recovering,
}

impl PreviewStage {
    /// The canonical TA §73.4 token for this stage.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotRequested => "NOT_REQUESTED",
            Self::RequestAuthorized => "REQUEST_AUTHORIZED",
            Self::Building => "BUILDING",
            Self::BuildObserved => "BUILD_OBSERVED",
            Self::Installing => "INSTALLING",
            Self::InstallObserved => "INSTALL_OBSERVED",
            Self::Launching => "LAUNCHING",
            Self::RunningObserved => "RUNNING_OBSERVED",
            Self::InteractionObserved => "INTERACTION_OBSERVED",
            Self::Validating => "VALIDATING",
            Self::PromotedCurrent => "PROMOTED_CURRENT",
            Self::FailedCandidate => "FAILED_CANDIDATE",
            Self::Stale => "STALE",
            Self::Invalidated => "INVALIDATED",
            Self::Recovering => "RECOVERING",
        }
    }

    /// The durable authority state this stage projects onto (TA §73.4, build
    /// spec §69.4).
    ///
    /// `NOT_REQUESTED` has no authority state: no preview request exists, so no
    /// `PreviewRevision` does either.
    #[must_use]
    pub const fn authority_state(self) -> Option<PreviewAuthorityState> {
        match self {
            Self::NotRequested => None,
            Self::RequestAuthorized => Some(PreviewAuthorityState::Requested),
            Self::Building | Self::BuildObserved => Some(PreviewAuthorityState::Building),
            Self::Installing | Self::InstallObserved => Some(PreviewAuthorityState::Installing),
            Self::Launching => Some(PreviewAuthorityState::Launching),
            Self::RunningObserved | Self::InteractionObserved | Self::Validating => {
                Some(PreviewAuthorityState::Observing)
            }
            Self::PromotedCurrent => Some(PreviewAuthorityState::Connected),
            Self::FailedCandidate => Some(PreviewAuthorityState::Blocked),
            Self::Stale => Some(PreviewAuthorityState::Stale),
            Self::Invalidated => Some(PreviewAuthorityState::Invalidated),
            Self::Recovering => Some(PreviewAuthorityState::Lost),
        }
    }

    /// The stages this stage may move to.
    ///
    /// The forward chain is the TA §73.4 diagram verbatim. The failure and
    /// recovery edges are the ones the specification states in prose:
    ///
    /// - `REQUEST_AUTHORIZED` → `RECOVERING`/`INVALIDATED` — once the preview
    ///   request is authorized the preview is bound to its emulator session, so
    ///   device or emulator-session loss invalidates the candidate before the
    ///   first observation (TA §73.4, §73.7; build spec §77.3, §77.4) and the
    ///   preview waits for a valid new emulator session.
    /// - `BUILDING`/`BUILD_OBSERVED`/`INSTALLING`/`INSTALL_OBSERVED` →
    ///   `FAILED_CANDIDATE`/`RECOVERING` — a build, install, launch, or runtime
    ///   failure keeps the candidate failed or recovering while last-known-good
    ///   stays available (build spec §69.8, §42.4).
    /// - `LAUNCHING`/`RUNNING_OBSERVED`/`INTERACTION_OBSERVED` →
    ///   `FAILED_CANDIDATE`/`RECOVERING` — a crash, a lost emulator session, or
    ///   a blank screen triggers the runtime sub-ladder (TA §73.5.2, §73.7).
    /// - `PROMOTED_CURRENT` → `STALE` — a changed project revision whose source,
    ///   asset, toolchain, device, contract, or artifact identity no longer
    ///   matches makes the previous preview stale (TA §73.7), and
    ///   `PROMOTED_CURRENT` → `INVALIDATED` is the terminal invalidation.
    /// - `FAILED_CANDIDATE` → `RECOVERING` → the ladder's `BUILDING`,
    ///   `INSTALL_OBSERVED`, or `LAUNCHING` re-entry (build spec §42.4,
    ///   TA §73.5.2 reload-or-relaunch).
    /// - `STALE` → `RECOVERING` — a stale revision is recovered before it can be
    ///   observed again (TA §73.7).
    /// - `INVALIDATED` has no successor: it is terminal for its revision
    ///   (the TA §73.4 machine draws no edge from `INVALIDATED`;
    ///   `PreviewLabel::Invalidated` is its truth label, TA §73.5).
    #[must_use]
    pub const fn legal_successors(self) -> &'static [Self] {
        match self {
            Self::NotRequested => &[Self::RequestAuthorized],
            Self::RequestAuthorized => &[Self::Building, Self::Recovering, Self::Invalidated],
            Self::Building => &[Self::BuildObserved, Self::FailedCandidate, Self::Recovering],
            Self::BuildObserved => &[Self::Installing, Self::FailedCandidate, Self::Recovering],
            Self::Installing => &[
                Self::InstallObserved,
                Self::FailedCandidate,
                Self::Recovering,
            ],
            Self::InstallObserved => &[Self::Launching, Self::FailedCandidate, Self::Recovering],
            Self::Launching => &[
                Self::RunningObserved,
                Self::FailedCandidate,
                Self::Recovering,
            ],
            Self::RunningObserved => &[
                Self::InteractionObserved,
                Self::FailedCandidate,
                Self::Recovering,
            ],
            Self::InteractionObserved => {
                &[Self::Validating, Self::FailedCandidate, Self::Recovering]
            }
            Self::Validating => &[
                Self::PromotedCurrent,
                Self::FailedCandidate,
                Self::Stale,
                Self::Invalidated,
                Self::Recovering,
            ],
            Self::PromotedCurrent => &[Self::Stale, Self::Invalidated],
            Self::FailedCandidate => &[Self::Recovering, Self::Invalidated],
            Self::Stale => &[Self::Recovering, Self::Invalidated],
            Self::Recovering => &[
                Self::Building,
                Self::InstallObserved,
                Self::Launching,
                Self::FailedCandidate,
                Self::Stale,
                Self::Invalidated,
            ],
            Self::Invalidated => &[],
        }
    }

    /// Whether this stage may move to `next`.
    #[must_use]
    pub fn may_advance_to(self, next: Self) -> bool {
        self.legal_successors().contains(&next)
    }
}

/// A pipeline transition the TA §73.4 machine does not allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewTransitionRefusal {
    /// The stage the coordinator held.
    pub from: PreviewStage,
    /// The stage the caller asked for.
    pub to: PreviewStage,
}

impl fmt::Display for PreviewTransitionRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "preview stage {} cannot advance to {}",
            self.from.as_str(),
            self.to.as_str()
        )
    }
}

impl std::error::Error for PreviewTransitionRefusal {}

/// The lifecycle of one durable [`LaunchSession`].
///
/// The lifecycle is coordinator state, not a `LaunchSession` field: the schema
/// record has no status field, and launch status derives from
/// `DeviceTransaction.observationState` and `PreviewRevision.previewAuthorityState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchLifecycle {
    /// The launch began; its external-effect record has not committed.
    Starting,
    /// The launch external-effect record committed.
    Committed,
    /// The application was stopped; the session identity stays durable.
    Stopped,
}

/// A launch operation the coordinator refuses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchRefusal {
    /// The pipeline stage does not allow this launch operation.
    Stage {
        /// The stage the coordinator held.
        stage: PreviewStage,
    },
    /// The frame binding disagrees with the launch identity, so no frame of
    /// this launch could ever be painted.
    IdentityMismatch {
        /// The canonical identity field that disagrees.
        field: &'static str,
        /// The value the launch session carries.
        expected: String,
        /// The value the frame binding carries.
        actual: String,
    },
    /// The requested transport generation does not supersede the current one.
    TransportGenerationNotRolled {
        /// The generation the coordinator holds.
        previous: u64,
        /// The generation the new binding declares.
        requested: u64,
    },
    /// No launch session is recorded.
    NoLaunchSession,
    /// The launch session being started is already committed.
    LaunchAlreadyCommitted {
        /// The commit time the session carries.
        committed_at: u64,
    },
    /// The launch external-effect record has not committed.
    LaunchNotCommitted {
        /// The uncommitted launch session identity.
        launch_session_id: String,
    },
    /// A new launch reused an existing launch session identity.
    LaunchSessionReused {
        /// The reused identity.
        launch_session_id: String,
    },
}

impl fmt::Display for LaunchRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stage { stage } => write!(f, "stage {} does not allow a launch", stage.as_str()),
            Self::IdentityMismatch {
                field,
                expected,
                actual,
            } => write!(
                f,
                "launch identity {field} is {expected} but the binding names {actual}"
            ),
            Self::TransportGenerationNotRolled {
                previous,
                requested,
            } => write!(
                f,
                "transport generation {requested} does not supersede {previous}"
            ),
            Self::NoLaunchSession => write!(f, "no launch session is recorded"),
            Self::LaunchAlreadyCommitted { committed_at } => {
                write!(f, "the launch already committed at {committed_at}")
            }
            Self::LaunchNotCommitted { launch_session_id } => {
                write!(f, "launch {launch_session_id} has not committed")
            }
            Self::LaunchSessionReused { launch_session_id } => {
                write!(f, "launch session {launch_session_id} is reused")
            }
        }
    }
}

impl std::error::Error for LaunchRefusal {}

/// The current launch and its lifecycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveLaunch {
    /// The durable launch identity.
    pub session: LaunchSession,
    /// The lifecycle the coordinator tracks for it.
    pub lifecycle: LaunchLifecycle,
    /// The runtime observation the launch's frames must support.
    pub runtime_observation_id: Option<String>,
}

/// A frame-sequence gap the transport skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameGap {
    /// The first sequence the coordinator expected.
    pub expected_sequence: u64,
    /// The sequence that arrived instead.
    pub received_sequence: u64,
    /// How many sequences are missing.
    pub missing: u64,
}

/// The result of publishing one frame onto the surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameDelivery {
    /// The stamp was complete and was published onto the ring.
    Published {
        /// The published frame sequence.
        frame_sequence: u64,
        /// The ring slot the frame occupied.
        ring_slot: usize,
        /// Frames the transport dropped since the ring was created.
        dropped_frame_count: u64,
        /// The reducer's verdict on the frame.
        acceptance: FrameAcceptance,
        /// The gap this frame revealed, when its sequence skipped ahead.
        gap: Option<FrameGap>,
    },
    /// The stamp was incomplete, so nothing was published and nothing can be
    /// painted from it (TA §10.7; build spec §69.4.1).
    IncompleteStamp {
        /// The canonical names of the fields the stamp does not carry.
        missing: Vec<&'static str>,
    },
}

/// The liveness observation of one `tick`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LivenessReport {
    /// The liveness transition the session monitor reported.
    pub transition: LivenessTransition,
    /// The pipeline stage after the observation.
    pub stage: PreviewStage,
    /// Whether the supervisor must emit exactly one durable `STREAM_GAP`
    /// (TA §10.7).
    pub must_emit_stream_gap: bool,
}

/// The coordinator's answer to a reconnect snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeOutcome {
    /// The reducer's verdict on the snapshot.
    pub reconnect: ReconnectOutcome,
    /// The durable cursor the coordinator now holds. It never regresses.
    pub cursor: u64,
    /// Whether an open frame gap was closed by this resume.
    pub gap_cleared: bool,
    /// Whether the stream is `CONNECTED` again.
    pub stream_resumed: bool,
}

/// What the preview panel may paint and the truth label it must carry.
///
/// The surface is display state only: it never advances the projection, the
/// authority state, or evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewSurface {
    /// The pipeline stage.
    pub stage: PreviewStage,
    /// The durable authority state the stage projects onto.
    pub authority_state: Option<PreviewAuthorityState>,
    /// The truth label the panel must show.
    pub truth: PreviewLabel,
    /// Whether the last frame may be painted as live.
    pub paintability: Paintability,
    /// The exact complete stamp backing the painted frame. `None` means the
    /// panel must not paint a frame.
    pub frame_stamp: Option<FrameStamp>,
    /// The open frame-sequence gap, when the surface is stale because frames
    /// were lost.
    pub gap: Option<FrameGap>,
    /// Session liveness.
    pub liveness: SessionLiveness,
    /// The durable last-known-good revision, when one is recorded.
    pub last_known_good_preview_revision_id: Option<String>,
}

/// A candidate offered to the promotion gate together with the identity and
/// evidence profile the gate must check.
#[derive(Debug, Clone, Copy)]
pub struct CandidatePromotion<'a> {
    /// The candidate preview identity the decision is about.
    pub candidate: &'a PromotionCandidate,
    /// The candidate's full revision identity.
    pub identity: &'a CandidateIdentity,
    /// The required evidence profile for the declared Android profile.
    pub profile: &'a RequiredEvidenceProfile,
    /// External conditions that block promotion.
    pub blockers: &'a PromotionBlockers,
}

/// The result of offering a candidate to the promotion gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromotionAttempt {
    /// The gate admitted the candidate; it is current, verified, and recorded
    /// as the last-known-good preview.
    Admitted {
        /// The gate's promotion token.
        promotion: VerifiedPromotion,
        /// The durable last-known-good record captured for it.
        last_known_good: Box<LastKnownGoodPreview>,
    },
    /// The pipeline is not at `VALIDATING`, so the candidate is not eligible.
    StageRefused {
        /// The stage the coordinator held.
        stage: PreviewStage,
    },
    /// The candidate identity is not current against the committed launch and
    /// the active frame binding.
    CandidateNotCurrent {
        /// The currentness assessment.
        currentness: CandidateCurrentness,
    },
    /// The gate refused the evidence (TA §73.5.1).
    GateRefused(PromotionDecision),
    /// The candidate is not the preview revision the reducer holds active.
    NotActiveRevision {
        /// The candidate revision.
        preview_revision_id: String,
    },
}

impl PromotionAttempt {
    /// Whether the attempt promoted the candidate.
    #[must_use]
    pub fn is_admitted(&self) -> bool {
        matches!(self, Self::Admitted { .. })
    }
}

/// The preview coordinator of TA §73.3.
#[derive(Debug, Clone)]
pub struct PreviewCoordinator {
    project_id: String,
    task_id: String,
    stage: PreviewStage,
    request: Option<PreviewRequest>,
    reducer: PreviewProjectionReducer,
    ring: FrameRing,
    launch: Option<LiveLaunch>,
    transport_generation: u64,
    last_delivered_frame_sequence: Option<u64>,
    painted_frame: Option<FrameStamp>,
    gap: Option<FrameGap>,
    reconnect_cursor: u64,
    last_known_good: Option<LastKnownGoodPreview>,
    invalidated_reason: Option<String>,
}

impl PreviewCoordinator {
    /// Create a coordinator for one project and task, with the default frame
    /// ring.
    #[must_use]
    pub fn new(project_id: impl Into<String>, task_id: impl Into<String>) -> Self {
        Self::with_ring_capacity(project_id, task_id, DEFAULT_FRAME_RING_CAPACITY)
    }

    /// Create a coordinator with a ring of `capacity` slots.
    ///
    /// # Panics
    ///
    /// Panics when `capacity` is zero; a ring with no slot can never deliver a
    /// frame.
    #[must_use]
    pub fn with_ring_capacity(
        project_id: impl Into<String>,
        task_id: impl Into<String>,
        capacity: usize,
    ) -> Self {
        let project_id = project_id.into();
        let task_id = task_id.into();
        Self {
            reducer: PreviewProjectionReducer::new(
                format!("preview-coordinator:{project_id}"),
                project_id.clone(),
                task_id.clone(),
            ),
            project_id,
            task_id,
            stage: PreviewStage::NotRequested,
            request: None,
            ring: FrameRing::new(capacity),
            launch: None,
            transport_generation: 0,
            last_delivered_frame_sequence: None,
            painted_frame: None,
            gap: None,
            reconnect_cursor: 0,
            last_known_good: None,
            invalidated_reason: None,
        }
    }

    /// The project the coordinator serves.
    #[must_use]
    pub fn project_id(&self) -> &str {
        &self.project_id
    }

    /// The task the coordinator serves.
    #[must_use]
    pub fn task_id(&self) -> &str {
        &self.task_id
    }

    /// The current pipeline stage.
    #[must_use]
    pub fn stage(&self) -> PreviewStage {
        self.stage
    }

    /// The durable authority state of the current stage.
    #[must_use]
    pub fn authority_state(&self) -> Option<PreviewAuthorityState> {
        self.stage.authority_state()
    }

    /// The accepted preview request of the current candidate pipeline.
    #[must_use]
    pub fn request(&self) -> Option<&PreviewRequest> {
        self.request.as_ref()
    }

    /// The reason the current revision was invalidated, when it was.
    #[must_use]
    pub fn invalidated_reason(&self) -> Option<&str> {
        self.invalidated_reason.as_deref()
    }

    /// The reducer's derived projection.
    #[must_use]
    pub fn projection(&self) -> &PreviewProjection {
        self.reducer.projection()
    }

    /// The preview revision the reducer holds active.
    #[must_use]
    pub fn active_preview_revision_id(&self) -> Option<&str> {
        self.reducer.active_preview_revision_id.as_deref()
    }

    /// The identity the active preview revision must bind.
    #[must_use]
    pub fn active_binding(&self) -> Option<&FrameBinding> {
        self.reducer.active_binding()
    }

    /// Register a device-bound evidence reference that loss or rollback must
    /// invalidate.
    pub fn register_evidence_ref(&mut self, evidence_ref: impl Into<String>) {
        self.reducer.register_evidence_ref(evidence_ref);
    }

    /// The preview truth label the reducer holds.
    #[must_use]
    pub fn execution_truth(&self) -> PreviewLabel {
        self.reducer.execution_truth
    }

    /// Begin a new candidate pipeline for a new `PreviewRevision` (TA §73.3).
    ///
    /// A new request starts a new revision, so this resets the stage to
    /// `REQUEST_AUTHORIZED` rather than transitioning the current revision.
    /// The durable last-known-good record, the invalidated-evidence history, and
    /// the reducer's event ledger are preserved: they belong to the project, not
    /// to the candidate.
    pub fn start_revision(&mut self, request: PreviewRequest) {
        self.request = Some(request);
        self.stage = PreviewStage::RequestAuthorized;
        self.launch = None;
        self.painted_frame = None;
        self.gap = None;
        self.last_delivered_frame_sequence = None;
        self.invalidated_reason = None;
    }

    /// Advance the pipeline to `to`.
    ///
    /// # Errors
    ///
    /// Returns a [`PreviewTransitionRefusal`] naming both stages when the
    /// TA §73.4 machine does not allow the move.
    pub fn advance(&mut self, to: PreviewStage) -> Result<(), PreviewTransitionRefusal> {
        if !self.stage.may_advance_to(to) {
            return Err(PreviewTransitionRefusal {
                from: self.stage,
                to,
            });
        }
        self.stage = to;
        if matches!(
            to,
            PreviewStage::FailedCandidate
                | PreviewStage::Stale
                | PreviewStage::Invalidated
                | PreviewStage::Recovering
        ) {
            self.painted_frame = None;
            self.gap = None;
        }
        Ok(())
    }

    /// Invalidate the current revision with a reason.
    ///
    /// # Errors
    ///
    /// Returns a [`PreviewTransitionRefusal`] when the current stage cannot
    /// reach `INVALIDATED`.
    pub fn invalidate(
        &mut self,
        reason: impl Into<String>,
    ) -> Result<(), PreviewTransitionRefusal> {
        self.advance(PreviewStage::Invalidated)?;
        self.invalidated_reason = Some(reason.into());
        Ok(())
    }

    /// The current launch session identity.
    #[must_use]
    pub fn launch_session(&self) -> Option<&LaunchSession> {
        self.launch.as_ref().map(|launch| &launch.session)
    }

    /// The current launch lifecycle.
    #[must_use]
    pub fn launch_lifecycle(&self) -> Option<LaunchLifecycle> {
        self.launch.as_ref().map(|launch| launch.lifecycle)
    }

    /// The runtime observation id the launch's frames must support.
    #[must_use]
    pub fn runtime_observation_id(&self) -> Option<&str> {
        self.launch
            .as_ref()
            .and_then(|launch| launch.runtime_observation_id.as_deref())
    }

    /// Begin a launch for an installed artifact (TA §73.4, build spec §69.4.1).
    ///
    /// The launch may begin only after an install was observed, or while the
    /// runtime is recovering. The frame binding must bind the launch identity
    /// and roll the transport generation, because a frame of an older process or
    /// generation must never be attributed to this launch.
    ///
    /// # Errors
    ///
    /// Returns a [`LaunchRefusal`] for a stage that cannot launch, an
    /// unconsumed commit, a reused identity, a binding that disagrees with the
    /// launch identity, or a transport generation that does not supersede the
    /// current one.
    pub fn start_launch(
        &mut self,
        session: LaunchSession,
        binding: FrameBinding,
    ) -> Result<(), LaunchRefusal> {
        if !matches!(
            self.stage,
            PreviewStage::InstallObserved | PreviewStage::Recovering
        ) {
            return Err(LaunchRefusal::Stage { stage: self.stage });
        }
        if let Some(committed_at) = session.committed_at {
            return Err(LaunchRefusal::LaunchAlreadyCommitted { committed_at });
        }
        if self
            .launch
            .as_ref()
            .is_some_and(|launch| launch.session.launch_session_id == session.launch_session_id)
        {
            return Err(LaunchRefusal::LaunchSessionReused {
                launch_session_id: session.launch_session_id,
            });
        }
        self.check_binding(&session, &binding)?;
        self.adopt_launch(session, binding);
        Ok(())
    }

    /// Commit the launch external-effect record and record the application
    /// process identity (build spec §69.4.1).
    ///
    /// The stage stays `LAUNCHING`: `RUNNING_OBSERVED` needs a supervised
    /// process or device observation, which [`Self::observe_running`] records.
    ///
    /// # Errors
    ///
    /// Returns a [`LaunchRefusal`] when no launch is in progress or the launch
    /// is not at `LAUNCHING`.
    pub fn commit_launch(
        &mut self,
        committed_at: u64,
        application_process_id: impl Into<String>,
    ) -> Result<(), LaunchRefusal> {
        if self.stage != PreviewStage::Launching {
            return Err(LaunchRefusal::Stage { stage: self.stage });
        }
        let Some(launch) = self.launch.as_mut() else {
            return Err(LaunchRefusal::NoLaunchSession);
        };
        if launch.lifecycle != LaunchLifecycle::Starting {
            return Err(LaunchRefusal::LaunchAlreadyCommitted {
                committed_at: launch.session.committed_at.unwrap_or(committed_at),
            });
        }
        launch.session.committed_at = Some(committed_at);
        launch.session.application_process_id = application_process_id.into();
        launch.lifecycle = LaunchLifecycle::Committed;
        Ok(())
    }

    /// Record a supervised running observation for the committed launch and
    /// advance to `RUNNING_OBSERVED` (TA §73.4).
    ///
    /// # Errors
    ///
    /// Returns a [`LaunchRefusal`] when the launch has not committed, when the
    /// stage is not `LAUNCHING`, or when the observation does not match the
    /// runtime observation the active frame binding names.
    pub fn observe_running(
        &mut self,
        runtime_observation_id: impl Into<String>,
    ) -> Result<(), LaunchRefusal> {
        if self.stage != PreviewStage::Launching {
            return Err(LaunchRefusal::Stage { stage: self.stage });
        }
        let Some(launch) = self.launch.as_ref() else {
            return Err(LaunchRefusal::NoLaunchSession);
        };
        if launch.lifecycle != LaunchLifecycle::Committed {
            return Err(LaunchRefusal::LaunchNotCommitted {
                launch_session_id: launch.session.launch_session_id.clone(),
            });
        }
        let runtime_observation_id = runtime_observation_id.into();
        let binding_observation = self
            .reducer
            .active_binding()
            .map(|binding| binding.runtime_observation_id.clone())
            .unwrap_or_default();
        if binding_observation != runtime_observation_id {
            return Err(LaunchRefusal::IdentityMismatch {
                field: "runtimeObservationId",
                expected: binding_observation,
                actual: runtime_observation_id,
            });
        }
        if let Some(launch) = self.launch.as_mut() {
            launch.runtime_observation_id = Some(runtime_observation_id);
        }
        self.advance(PreviewStage::RunningObserved)
            .map_err(|_| LaunchRefusal::Stage { stage: self.stage })
    }

    /// Reload the running application in the same revision (BS §69.5 controls,
    /// TA §73.7 repair ladder).
    ///
    /// A reload keeps the preview revision, artifact, device, and emulator
    /// session, but it must mint a new launch identity and roll the transport
    /// generation: the previous process's frames can never be attributed to the
    /// new one.
    ///
    /// # Errors
    ///
    /// Returns a [`LaunchRefusal`] when no launch exists, the stage cannot
    /// reload, the launch identity is reused, the revision identity changed, or
    /// the binding disagrees with the launch identity.
    pub fn reload(
        &mut self,
        session: LaunchSession,
        binding: FrameBinding,
    ) -> Result<(), LaunchRefusal> {
        let Some(current) = self.launch.as_ref() else {
            return Err(LaunchRefusal::NoLaunchSession);
        };
        if !matches!(
            self.stage,
            PreviewStage::Launching
                | PreviewStage::RunningObserved
                | PreviewStage::InteractionObserved
                | PreviewStage::Validating
                | PreviewStage::PromotedCurrent
                | PreviewStage::FailedCandidate
                | PreviewStage::Stale
                | PreviewStage::Recovering
        ) {
            return Err(LaunchRefusal::Stage { stage: self.stage });
        }
        if current.session.launch_session_id == session.launch_session_id {
            return Err(LaunchRefusal::LaunchSessionReused {
                launch_session_id: session.launch_session_id,
            });
        }
        self.check_same_revision(&current.session, &session)?;
        self.check_binding(&session, &binding)?;

        let path: &[PreviewStage] = match self.stage {
            PreviewStage::Launching => &[],
            PreviewStage::RunningObserved
            | PreviewStage::InteractionObserved
            | PreviewStage::Validating
            | PreviewStage::FailedCandidate
            | PreviewStage::Recovering => &[PreviewStage::Recovering, PreviewStage::Launching],
            PreviewStage::PromotedCurrent => &[
                PreviewStage::Stale,
                PreviewStage::Recovering,
                PreviewStage::Launching,
            ],
            PreviewStage::Stale => &[PreviewStage::Recovering, PreviewStage::Launching],
            _ => return Err(LaunchRefusal::Stage { stage: self.stage }),
        };
        for &stage in path {
            self.advance(stage)
                .map_err(|_| LaunchRefusal::Stage { stage: self.stage })?;
        }
        self.adopt_launch(session, binding);
        Ok(())
    }

    /// Stop the running application (BS §69.5 controls).
    ///
    /// The durable launch identity is kept for evidence lineage; the pipeline
    /// moves to `STALE` because the preview no longer represents a running
    /// application. An `INVALIDATED` revision stays invalidated.
    ///
    /// # Errors
    ///
    /// Returns [`LaunchRefusal::NoLaunchSession`] when nothing was launched.
    pub fn stop_launch(&mut self) -> Result<LaunchSession, LaunchRefusal> {
        let Some(launch) = self.launch.as_mut() else {
            return Err(LaunchRefusal::NoLaunchSession);
        };
        launch.lifecycle = LaunchLifecycle::Stopped;
        let session = launch.session.clone();
        self.painted_frame = None;
        self.gap = None;
        if self.stage != PreviewStage::Invalidated {
            self.stage = PreviewStage::Stale;
        }
        Ok(session)
    }

    /// Publish one frame onto the surface.
    ///
    /// Only a complete stamp is published, and only a frame the reducer accepts
    /// while no gap is open is painted. A sequence gap is reported and leaves the
    /// surface stale; the coordinator never invents the missing frames.
    pub fn deliver_frame(&mut self, stamp: FrameStamp) -> FrameDelivery {
        let missing = stamp.missing_fields();
        if !missing.is_empty() {
            return FrameDelivery::IncompleteStamp { missing };
        }
        let frame_sequence = stamp.frame_sequence;
        let push = self.ring.push(stamp);
        let mut published = None;
        while let Some(frame) = self.ring.pop() {
            let sequence = frame.frame_stamp.frame_sequence;
            let gap = match self.last_delivered_frame_sequence {
                Some(last) if sequence > last + 1 => Some(FrameGap {
                    expected_sequence: last + 1,
                    received_sequence: sequence,
                    missing: sequence - last - 1,
                }),
                _ => None,
            };
            self.last_delivered_frame_sequence = Some(sequence);
            if let Some(gap) = gap {
                self.gap = Some(gap);
            }
            let acceptance = self.reducer.on_frame(frame.frame_stamp.clone());
            if acceptance == FrameAcceptance::Accepted && self.gap.is_none() {
                self.painted_frame = Some(frame.frame_stamp);
            }
            if sequence == frame_sequence {
                published = Some((acceptance, gap));
            }
        }
        let (acceptance, gap) = published.unwrap_or((FrameAcceptance::Stale, None));
        FrameDelivery::Published {
            frame_sequence,
            ring_slot: push.ring_slot,
            dropped_frame_count: push.dropped_frame_count,
            acceptance,
            gap,
        }
    }

    /// The frame the coordinator most recently painted.
    #[must_use]
    pub fn last_frame(&self) -> Option<&FrameStamp> {
        self.painted_frame.as_ref()
    }

    /// The open frame-sequence gap, if any.
    #[must_use]
    pub fn gap(&self) -> Option<FrameGap> {
        self.gap
    }

    /// Evaluate session liveness at monotonic time `now_ms`.
    ///
    /// A lost session moves a live pipeline to `RECOVERING` (authority `LOST`)
    /// and obliges the supervisor to emit exactly one durable `STREAM_GAP`.
    pub fn tick(&mut self, now_ms: u64, heartbeat_ok: bool) -> LivenessReport {
        let transition = self.reducer.tick(now_ms, heartbeat_ok);
        self.observe_liveness(transition)
    }

    /// Mark the transport disconnected or fenced.
    pub fn on_transport_lost(&mut self) -> LivenessReport {
        let transition = self.reducer.on_fence();
        self.observe_liveness(transition)
    }

    /// Admit a reconnect snapshot and decide how the stream resumes.
    ///
    /// Only an accepted snapshot with the durable position clears an open frame
    /// gap. A stale cursor or a mismatched projection revision leaves the
    /// surface stale and never rewinds the cursor.
    pub fn resume(&mut self, snapshot: ReconnectSnapshot) -> ResumeOutcome {
        let reconnect = self.reducer.reconnect(snapshot);
        let stream_resumed = matches!(reconnect, ReconnectOutcome::Accepted { .. });
        let mut gap_cleared = false;
        match &reconnect {
            ReconnectOutcome::Accepted { .. } => {
                self.reconnect_cursor = snapshot.snapshot_cursor;
                gap_cleared = self.gap.take().is_some();
                if gap_cleared {
                    self.painted_frame = None;
                    self.last_delivered_frame_sequence = None;
                }
            }
            ReconnectOutcome::ReplayRequired { .. } => {
                self.reconnect_cursor = self.reducer.last_applied_event_sequence;
            }
            ReconnectOutcome::ProjectionRevisionMismatch { .. }
            | ReconnectOutcome::StaleSnapshotCursor { .. } => {}
        }
        ResumeOutcome {
            reconnect,
            cursor: self.reconnect_cursor,
            gap_cleared,
            stream_resumed,
        }
    }

    /// The durable cursor the coordinator holds.
    #[must_use]
    pub fn reconnect_cursor(&self) -> u64 {
        self.reconnect_cursor
    }

    /// Assess whether `identity` is current against the committed launch and the
    /// active frame binding (TA §73.5.1).
    #[must_use]
    pub fn candidate_currentness(&self, identity: &CandidateIdentity) -> CandidateCurrentness {
        let Some(launch) = self.launch.as_ref() else {
            return CandidateCurrentness::Stale {
                mismatches: vec![IdentityMismatch {
                    field: "launchSessionId",
                    expected: identity.preview_revision_id.clone(),
                    actual: None,
                }],
            };
        };
        let Some(binding) = self.reducer.active_binding() else {
            return CandidateCurrentness::Stale {
                mismatches: vec![IdentityMismatch {
                    field: "activePreviewRevisionId",
                    expected: identity.preview_revision_id.clone(),
                    actual: None,
                }],
            };
        };
        assess_candidate_currentness(identity, &launch.session, binding)
    }

    /// Offer a candidate to the canonical promotion gate (TA §73.5.1).
    ///
    /// The candidate is offered only from `VALIDATING`, only when its identity is
    /// current against the committed launch and the active binding, and only
    /// when it is the revision the reducer holds active. The gate alone decides;
    /// an admitted candidate is recorded as the new last-known-good preview and
    /// the pipeline becomes `PROMOTED_CURRENT` (authority `CONNECTED`).
    pub fn promote(
        &mut self,
        request: CandidatePromotion<'_>,
        authority: &EvidenceGraph,
    ) -> PromotionAttempt {
        if self.stage != PreviewStage::Validating {
            return PromotionAttempt::StageRefused { stage: self.stage };
        }
        let candidate_revision = request.candidate.preview_revision_id.as_str();
        if request.identity.preview_revision_id != candidate_revision {
            return PromotionAttempt::CandidateNotCurrent {
                currentness: CandidateCurrentness::Stale {
                    mismatches: vec![IdentityMismatch {
                        field: "previewRevisionId",
                        expected: candidate_revision.to_owned(),
                        actual: Some(request.identity.preview_revision_id.clone()),
                    }],
                },
            };
        }
        let currentness = self.candidate_currentness(request.identity);
        if !currentness.is_current() {
            return PromotionAttempt::CandidateNotCurrent { currentness };
        }
        if self.reducer.active_preview_revision_id.as_deref() != Some(candidate_revision) {
            return PromotionAttempt::NotActiveRevision {
                preview_revision_id: candidate_revision.to_owned(),
            };
        }
        let promotion = match PreviewPromotionGate.admit_profile(
            authority,
            request.candidate,
            request.profile,
            request.blockers,
        ) {
            Ok(promotion) => promotion,
            Err(decision) => return PromotionAttempt::GateRefused(decision),
        };
        if !self.reducer.apply_promotion(promotion.clone()) {
            return PromotionAttempt::NotActiveRevision {
                preview_revision_id: candidate_revision.to_owned(),
            };
        }
        let binding = self.reducer.active_binding().cloned().unwrap_or_default();
        let last_known_good = LastKnownGoodPreview::capture(
            &promotion,
            &binding,
            self.reducer.last_applied_event_sequence,
            self.reducer.projection_revision,
        );
        self.last_known_good = Some(last_known_good.clone());
        self.stage = PreviewStage::PromotedCurrent;
        PromotionAttempt::Admitted {
            promotion,
            last_known_good: Box::new(last_known_good),
        }
    }

    /// Roll the current candidate back to the last-known-good preview
    /// (TA §73.7, build spec §69.8).
    ///
    /// The known-good record and its evidence are preserved; only candidate
    /// evidence is invalidated, by reason. A restored rollback moves the
    /// pipeline to `RECOVERING` (authority `LOST`) because the known-good
    /// revision is no longer the observed running session until it is relaunched.
    pub fn rollback(&mut self, reason: &str) -> RollbackOutcome {
        let Some(last_known_good) = self.last_known_good.clone() else {
            return RollbackOutcome::NoLastKnownGood;
        };
        self.reducer.restore_last_known_good(last_known_good);
        let outcome = self.reducer.rollback(reason);
        if matches!(outcome, RollbackOutcome::Restored { .. }) {
            self.stage = PreviewStage::Recovering;
            self.painted_frame = None;
            self.gap = None;
            self.launch = None;
        }
        outcome
    }

    /// The durable last-known-good record, for the storage authority to persist.
    #[must_use]
    pub fn last_known_good(&self) -> Option<&LastKnownGoodPreview> {
        self.last_known_good.as_ref()
    }

    /// Restore the durable last-known-good record after a restart.
    ///
    /// This reloads saved durable data; it confers no verification and does not
    /// change the stage, the active revision, or the truth label.
    pub fn restore_last_known_good(&mut self, last_known_good: LastKnownGoodPreview) {
        self.reducer
            .restore_last_known_good(last_known_good.clone());
        self.last_known_good = Some(last_known_good);
    }

    /// Apply one durable preview event.
    ///
    /// The reducer stays the single place that derives the projection. A
    /// gate-admitted `PREVIEW_PROMOTED` event adopts its last-known-good record,
    /// a `PREVIEW_INVALIDATED` event makes the revision terminal, and a
    /// `STREAM_GAP` event marks a lost session as recovering.
    pub fn apply_event(&mut self, event: PreviewEvent) -> ApplyOutcome {
        let event_type = event.event_type;
        let outcome = self.reducer.apply(event);
        if !matches!(outcome, ApplyOutcome::Applied { .. }) {
            return outcome;
        }
        match event_type {
            PreviewEventType::PreviewPromoted => {
                if let Some(last_known_good) = self.reducer.last_known_good().cloned() {
                    self.last_known_good = Some(last_known_good);
                }
                self.stage = PreviewStage::PromotedCurrent;
            }
            PreviewEventType::PreviewInvalidated => {
                self.stage = PreviewStage::Invalidated;
                self.painted_frame = None;
            }
            PreviewEventType::StreamGap => {
                if matches!(
                    self.stage,
                    PreviewStage::Launching
                        | PreviewStage::RunningObserved
                        | PreviewStage::InteractionObserved
                        | PreviewStage::Validating
                        | PreviewStage::PromotedCurrent
                ) {
                    self.stage = PreviewStage::Recovering;
                }
                self.painted_frame = None;
            }
            _ => {}
        }
        outcome
    }

    /// What the preview panel may paint at `now_ms`, and the truth label it must
    /// carry.
    #[must_use]
    pub fn surface(&self, now_ms: u64) -> PreviewSurface {
        let paintability = self.paintability(now_ms);
        let liveness = self.reducer.session_liveness();
        let truth = if self.stage == PreviewStage::Invalidated {
            PreviewLabel::Invalidated
        } else if self.stage == PreviewStage::Stale
            || self.stage == PreviewStage::Recovering
            || self.gap.is_some()
            || liveness == SessionLiveness::Lost
        {
            PreviewLabel::Stale
        } else {
            self.reducer.execution_truth
        };
        PreviewSurface {
            stage: self.stage,
            authority_state: self.stage.authority_state(),
            truth,
            paintability,
            frame_stamp: if paintability.is_paintable() {
                self.painted_frame.clone()
            } else {
                None
            },
            gap: self.gap,
            liveness,
            last_known_good_preview_revision_id: self
                .last_known_good
                .as_ref()
                .map(|record| record.preview_revision_id.clone()),
        }
    }

    fn paintability(&self, now_ms: u64) -> Paintability {
        if let Some(gap) = self.gap {
            return Paintability::FrameGap {
                missing_sequences: gap.missing,
            };
        }
        if matches!(
            self.stage,
            PreviewStage::NotRequested
                | PreviewStage::Stale
                | PreviewStage::Invalidated
                | PreviewStage::Recovering
        ) {
            return Paintability::StreamNotConnected {
                status: StreamStatus::StaleStream,
            };
        }
        if self.painted_frame.is_none() {
            return Paintability::NoFrame;
        }
        self.reducer.paintability(now_ms)
    }

    fn observe_liveness(&mut self, transition: LivenessTransition) -> LivenessReport {
        let mut must_emit_stream_gap = false;
        if transition == LivenessTransition::BecameLost {
            must_emit_stream_gap = true;
            self.painted_frame = None;
            if matches!(
                self.stage,
                PreviewStage::Launching
                    | PreviewStage::RunningObserved
                    | PreviewStage::InteractionObserved
                    | PreviewStage::Validating
                    | PreviewStage::PromotedCurrent
            ) {
                self.stage = PreviewStage::Recovering;
            }
        }
        LivenessReport {
            transition,
            stage: self.stage,
            must_emit_stream_gap,
        }
    }

    fn adopt_launch(&mut self, session: LaunchSession, binding: FrameBinding) {
        self.transport_generation = binding.render_transport_generation;
        self.gap = None;
        self.painted_frame = None;
        self.last_delivered_frame_sequence = None;
        self.reducer.bind(binding);
        self.launch = Some(LiveLaunch {
            session,
            lifecycle: LaunchLifecycle::Starting,
            runtime_observation_id: None,
        });
        self.stage = PreviewStage::Launching;
    }

    fn check_binding(
        &self,
        session: &LaunchSession,
        binding: &FrameBinding,
    ) -> Result<(), LaunchRefusal> {
        if binding.render_transport_generation <= self.transport_generation {
            return Err(LaunchRefusal::TransportGenerationNotRolled {
                previous: self.transport_generation,
                requested: binding.render_transport_generation,
            });
        }
        for (field, expected, actual) in [
            (
                "previewRevisionId",
                session.preview_revision_id.as_str(),
                binding.preview_revision_id.as_str(),
            ),
            (
                "artifactFingerprint",
                session.artifact_fingerprint.as_str(),
                binding.artifact_fingerprint.as_str(),
            ),
            (
                "deviceId",
                session.device_id.as_str(),
                binding.device_id.as_str(),
            ),
            (
                "emulatorSessionId",
                session.emulator_session_id.as_str(),
                binding.emulator_session_id.as_str(),
            ),
        ] {
            if expected != actual {
                return Err(LaunchRefusal::IdentityMismatch {
                    field,
                    expected: expected.to_owned(),
                    actual: actual.to_owned(),
                });
            }
        }
        Ok(())
    }

    fn check_same_revision(
        &self,
        current: &LaunchSession,
        next: &LaunchSession,
    ) -> Result<(), LaunchRefusal> {
        for (field, expected, actual) in [
            (
                "previewRevisionId",
                current.preview_revision_id.as_str(),
                next.preview_revision_id.as_str(),
            ),
            (
                "artifactFingerprint",
                current.artifact_fingerprint.as_str(),
                next.artifact_fingerprint.as_str(),
            ),
            (
                "deviceId",
                current.device_id.as_str(),
                next.device_id.as_str(),
            ),
            (
                "emulatorSessionId",
                current.emulator_session_id.as_str(),
                next.emulator_session_id.as_str(),
            ),
        ] {
            if expected != actual {
                return Err(LaunchRefusal::IdentityMismatch {
                    field,
                    expected: expected.to_owned(),
                    actual: actual.to_owned(),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CandidatePromotion, FrameDelivery, LaunchLifecycle, LaunchRefusal, PreviewAuthorityState,
        PreviewCoordinator, PreviewStage, PreviewTransitionRefusal, PromotionAttempt,
    };
    use nirman_domain::ids::{ArtifactId, CheckpointId, EvidenceId, PreviewId, TaskId};
    use nirman_evidence::{
        CommandOrSource, EvidenceCaptureContext, EvidenceGraph, EvidenceRecord, EvidenceResult,
        EvidenceType, ReproducibilityStatus,
    };

    use crate::PreviewRequest;
    use crate::currentness::{
        CandidateCurrentness, CandidateIdentity, Paintability, ReconnectOutcome, ReconnectSnapshot,
    };
    use crate::frame::{FrameBinding, FrameStamp};
    use crate::label::PreviewLabel;
    use crate::launch::LaunchSession;
    use crate::lkg::RollbackOutcome;
    use crate::promotion::{
        PromotionBlockers, PromotionCandidate, PromotionDecision, PromotionEvidenceKind,
        RequiredEvidenceProfile,
    };
    use crate::reducer::{
        ApplyOutcome, FrameAcceptance, PreviewEvent, PreviewEventType, StreamStatus,
    };
    use crate::session::SessionLiveness;

    const ALL_STAGES: [PreviewStage; 15] = [
        PreviewStage::NotRequested,
        PreviewStage::RequestAuthorized,
        PreviewStage::Building,
        PreviewStage::BuildObserved,
        PreviewStage::Installing,
        PreviewStage::InstallObserved,
        PreviewStage::Launching,
        PreviewStage::RunningObserved,
        PreviewStage::InteractionObserved,
        PreviewStage::Validating,
        PreviewStage::PromotedCurrent,
        PreviewStage::FailedCandidate,
        PreviewStage::Stale,
        PreviewStage::Invalidated,
        PreviewStage::Recovering,
    ];

    fn request(project_revision_id: &str) -> PreviewRequest {
        PreviewRequest {
            project_id: "project-1".to_owned(),
            project_revision_id: project_revision_id.to_owned(),
            request_id: format!("request-{project_revision_id}"),
            ..PreviewRequest::default()
        }
    }

    fn launch(preview_revision_id: &str) -> LaunchSession {
        LaunchSession {
            launch_session_id: format!("launch-{preview_revision_id}"),
            preview_revision_id: preview_revision_id.to_owned(),
            project_revision_id: "project-rev-1".to_owned(),
            artifact_id: "artifact-1".to_owned(),
            artifact_fingerprint: "artifact-1".to_owned(),
            emulator_session_id: "emulator-session-1".to_owned(),
            device_id: "device-1".to_owned(),
            application_process_id: String::new(),
            device_session_id: "device-session-1".to_owned(),
            external_effect_id: "effect-1".to_owned(),
            started_at: 10,
            committed_at: None,
        }
    }

    fn binding(generation: u64, runtime_observation_id: &str) -> FrameBinding {
        FrameBinding {
            project_revision_id: "project-rev-1".to_owned(),
            preview_revision_id: "preview-rev-1".to_owned(),
            artifact_fingerprint: "artifact-1".to_owned(),
            device_id: "device-1".to_owned(),
            emulator_session_id: "emulator-session-1".to_owned(),
            device_state_fingerprint: "device-state-1".to_owned(),
            application_state_fingerprint: "app-state-1".to_owned(),
            runtime_observation_id: runtime_observation_id.to_owned(),
            render_transport_generation: generation,
            interaction_causality_id: None,
        }
    }

    fn stamp(sequence: u64, monotonic_timestamp: u64) -> FrameStamp {
        FrameStamp {
            frame_sequence: sequence,
            captured_at: monotonic_timestamp,
            monotonic_timestamp,
            device_id: "device-1".to_owned(),
            emulator_session_id: "emulator-session-1".to_owned(),
            runtime_session_id: "runtime-session-1".to_owned(),
            render_transport_generation: 1,
            preview_revision_id: "preview-rev-1".to_owned(),
            project_revision_id: "project-rev-1".to_owned(),
            artifact_fingerprint: "artifact-1".to_owned(),
            device_state_fingerprint: "device-state-1".to_owned(),
            application_state_fingerprint: "app-state-1".to_owned(),
            runtime_observation_id: "observation-1".to_owned(),
            interaction_causality_id: None,
            width: 1080,
            height: 1920,
            pixel_format: "RGBA8888".to_owned(),
            pixel_buffer_generation: 1,
        }
    }

    fn identity(preview_revision_id: &str) -> CandidateIdentity {
        CandidateIdentity {
            preview_revision_id: preview_revision_id.to_owned(),
            project_revision_id: "project-rev-1".to_owned(),
            source_fingerprint: "source-1".to_owned(),
            asset_manifest_fingerprint: "assets-1".to_owned(),
            toolchain_lock_id: "toolchain-1".to_owned(),
            checkpoint_id: "checkpoint-1".to_owned(),
            artifact_fingerprint: "artifact-1".to_owned(),
            device_id: "device-1".to_owned(),
            emulator_session_id: "emulator-session-1".to_owned(),
            android_profile: "phone-api-35".to_owned(),
        }
    }

    fn promotion_candidate(preview_revision_id: &str) -> PromotionCandidate {
        PromotionCandidate::new(
            PreviewId::new(preview_revision_id),
            CheckpointId::new("checkpoint-1"),
            "device-1",
            "emulator-session-1",
        )
        .with_project_revision_id("project-rev-1")
        .with_artifact_fingerprint("artifact-1")
    }

    fn profile_record(evidence_id: &str, evidence_type: EvidenceType) -> EvidenceRecord {
        let mut record = EvidenceRecord::from_observation(
            EvidenceId::new(evidence_id),
            TaskId::new("task-1"),
            "node-1",
            evidence_type,
            CommandOrSource::command("observed operation"),
            EvidenceResult::Passed,
            EvidenceCaptureContext::new(
                format!("event-{evidence_id}"),
                "operation-1",
                "emulator-session-1",
                "project-rev-1",
                "policy-1",
                "inputs-hash-1",
            ),
        )
        .expect("a real observation captures");
        record.checkpoint_id = Some(CheckpointId::new("checkpoint-1"));
        record.preview_revision_id = Some(PreviewId::new("preview-rev-1"));
        record.device_identity = Some("device-1".to_owned());
        record.toolchain_lock_id = Some("toolchain-1".to_owned());
        record.environment_identity_id = Some("environment-1".to_owned());
        record.validation_policy_version = "policy-1".to_owned();
        record.reproducibility_status = ReproducibilityStatus::RebuildMatched;
        if evidence_type == EvidenceType::BuildArtifact {
            record.artifact_id = Some(ArtifactId::new("artifact-1"));
            record.artifact_references = vec!["artifact-1".to_owned()];
        }
        record
    }

    fn complete_profile() -> RequiredEvidenceProfile {
        let mut profile = RequiredEvidenceProfile::default();
        for (kind, evidence_id) in [
            (
                PromotionEvidenceKind::SourceAndAssetIdentity,
                "evidence-source",
            ),
            (
                PromotionEvidenceKind::BuildAndArtifactHash,
                "evidence-build",
            ),
            (PromotionEvidenceKind::InstallAndLaunch, "evidence-launch"),
            (
                PromotionEvidenceKind::InteractionsAndTests,
                "evidence-tests",
            ),
            (
                PromotionEvidenceKind::VisualAccessibilityDiagnostics,
                "evidence-visual",
            ),
        ] {
            profile.require(kind, EvidenceId::new(evidence_id));
        }
        profile
    }

    fn complete_authority() -> EvidenceGraph {
        let mut graph = EvidenceGraph::new();
        for (evidence_id, evidence_type) in [
            ("evidence-source", EvidenceType::CommandResult),
            ("evidence-build", EvidenceType::BuildArtifact),
            ("evidence-launch", EvidenceType::DeviceResult),
            ("evidence-tests", EvidenceType::TestReport),
            ("evidence-visual", EvidenceType::Screenshot),
        ] {
            graph
                .insert(profile_record(evidence_id, evidence_type))
                .expect("record inserts");
        }
        graph
    }

    fn admit(coordinator: &mut PreviewCoordinator) -> PromotionAttempt {
        let candidate = promotion_candidate("preview-rev-1");
        let identity = identity("preview-rev-1");
        let profile = complete_profile();
        let blockers = PromotionBlockers::default();
        coordinator.promote(
            CandidatePromotion {
                candidate: &candidate,
                identity: &identity,
                profile: &profile,
                blockers: &blockers,
            },
            &complete_authority(),
        )
    }

    fn validated() -> PreviewCoordinator {
        let mut coordinator = PreviewCoordinator::new("project-1", "task-1");
        coordinator.start_revision(request("project-rev-1"));
        coordinator
            .advance(PreviewStage::Building)
            .expect("REQUEST_AUTHORIZED may build");
        coordinator
            .advance(PreviewStage::BuildObserved)
            .expect("BUILDING may observe its build");
        coordinator
            .advance(PreviewStage::Installing)
            .expect("BUILD_OBSERVED may install");
        coordinator
            .advance(PreviewStage::InstallObserved)
            .expect("INSTALLING may observe its install");
        coordinator
            .start_launch(launch("preview-rev-1"), binding(1, "observation-1"))
            .expect("an observed install may launch");
        coordinator
            .commit_launch(20, "process-1")
            .expect("a started launch may commit");
        coordinator
            .observe_running("observation-1")
            .expect("a committed launch may be observed running");
        coordinator
            .advance(PreviewStage::InteractionObserved)
            .expect("a running app may be interacted with");
        coordinator
            .advance(PreviewStage::Validating)
            .expect("an observed interaction may be validated");
        coordinator
    }

    fn reach(stage: PreviewStage) -> PreviewCoordinator {
        let mut coordinator = PreviewCoordinator::new("project-1", "task-1");
        for next in [
            PreviewStage::RequestAuthorized,
            PreviewStage::Building,
            PreviewStage::BuildObserved,
            PreviewStage::Installing,
            PreviewStage::InstallObserved,
            PreviewStage::Launching,
        ] {
            if coordinator.stage() == stage {
                return coordinator;
            }
            if next == PreviewStage::RequestAuthorized {
                coordinator.start_revision(request("project-rev-1"));
            } else if next == PreviewStage::Launching {
                coordinator
                    .start_launch(launch("preview-rev-1"), binding(1, "observation-1"))
                    .expect("the fixture installs before it launches");
            } else {
                coordinator
                    .advance(next)
                    .expect("the forward chain is legal");
            }
        }
        if coordinator.stage() == stage {
            return coordinator;
        }
        for next in [
            PreviewStage::RunningObserved,
            PreviewStage::InteractionObserved,
            PreviewStage::Validating,
        ] {
            match next {
                PreviewStage::RunningObserved => {
                    coordinator.commit_launch(20, "process-1").expect("commit");
                    coordinator
                        .observe_running("observation-1")
                        .expect("observe");
                }
                other => coordinator.advance(other).expect("forward chain"),
            }
            if coordinator.stage() == stage {
                return coordinator;
            }
        }
        match stage {
            PreviewStage::PromotedCurrent => {
                assert!(admit(&mut coordinator).is_admitted());
            }
            PreviewStage::FailedCandidate
            | PreviewStage::Stale
            | PreviewStage::Invalidated
            | PreviewStage::Recovering => {
                coordinator
                    .advance(stage)
                    .expect("VALIDATING may fail, stale, invalidate, or recover");
            }
            _ => {}
        }
        assert_eq!(coordinator.stage(), stage, "the fixture reaches its stage");
        coordinator
    }

    #[test]
    fn the_forward_chain_walks_every_stage_and_projects_its_authority_state() {
        let mut coordinator = PreviewCoordinator::new("project-1", "task-1");
        assert_eq!(coordinator.stage(), PreviewStage::NotRequested);
        assert_eq!(coordinator.authority_state(), None);

        coordinator.start_revision(request("project-rev-1"));
        assert_eq!(coordinator.stage(), PreviewStage::RequestAuthorized);
        assert_eq!(
            coordinator.authority_state(),
            Some(PreviewAuthorityState::Requested)
        );

        for stage in [PreviewStage::Building, PreviewStage::BuildObserved] {
            coordinator
                .advance(stage)
                .expect("the forward chain is legal");
            assert_eq!(
                coordinator.authority_state(),
                Some(PreviewAuthorityState::Building)
            );
        }
        for stage in [PreviewStage::Installing, PreviewStage::InstallObserved] {
            coordinator
                .advance(stage)
                .expect("the forward chain is legal");
            assert_eq!(
                coordinator.authority_state(),
                Some(PreviewAuthorityState::Installing)
            );
        }
        coordinator
            .start_launch(launch("preview-rev-1"), binding(1, "observation-1"))
            .expect("an observed install may launch");
        assert_eq!(coordinator.stage(), PreviewStage::Launching);
        assert_eq!(
            coordinator.authority_state(),
            Some(PreviewAuthorityState::Launching)
        );

        coordinator.commit_launch(20, "process-1").expect("commit");
        coordinator
            .observe_running("observation-1")
            .expect("observe running");
        assert_eq!(coordinator.stage(), PreviewStage::RunningObserved);
        assert_eq!(
            coordinator.authority_state(),
            Some(PreviewAuthorityState::Observing)
        );

        for stage in [PreviewStage::InteractionObserved, PreviewStage::Validating] {
            coordinator.advance(stage).expect("forward chain");
            assert_eq!(
                coordinator.authority_state(),
                Some(PreviewAuthorityState::Observing)
            );
        }

        assert!(admit(&mut coordinator).is_admitted());
        assert_eq!(coordinator.stage(), PreviewStage::PromotedCurrent);
        assert_eq!(
            coordinator.authority_state(),
            Some(PreviewAuthorityState::Connected)
        );
    }

    #[test]
    fn every_edge_outside_the_legal_table_is_refused_with_typed_errors() {
        for from in ALL_STAGES {
            for to in ALL_STAGES {
                let legal = from.legal_successors().contains(&to);
                assert_eq!(
                    from.may_advance_to(to),
                    legal,
                    "{} -> {}",
                    from.as_str(),
                    to.as_str()
                );
                if legal {
                    continue;
                }
                let mut coordinator = reach(from);
                assert_eq!(coordinator.stage(), from);
                assert_eq!(
                    coordinator.advance(to),
                    Err(PreviewTransitionRefusal { from, to })
                );
                assert_eq!(coordinator.stage(), from, "a refused move changes nothing");
            }
        }
    }

    #[test]
    fn a_build_cannot_be_running_and_cannot_skip_the_launch_observation() {
        let mut coordinator = PreviewCoordinator::new("project-1", "task-1");
        coordinator.start_revision(request("project-rev-1"));
        coordinator.advance(PreviewStage::Building).expect("build");
        coordinator
            .advance(PreviewStage::BuildObserved)
            .expect("observe");

        assert_eq!(
            coordinator.advance(PreviewStage::RunningObserved),
            Err(PreviewTransitionRefusal {
                from: PreviewStage::BuildObserved,
                to: PreviewStage::RunningObserved,
            })
        );
        assert_eq!(
            coordinator.advance(PreviewStage::Launching),
            Err(PreviewTransitionRefusal {
                from: PreviewStage::BuildObserved,
                to: PreviewStage::Launching,
            })
        );
        assert_eq!(
            coordinator.start_launch(launch("preview-rev-1"), binding(1, "observation-1")),
            Err(LaunchRefusal::Stage {
                stage: PreviewStage::BuildObserved
            })
        );
        assert_eq!(
            coordinator.authority_state(),
            Some(PreviewAuthorityState::Building)
        );
    }

    #[test]
    fn invalidated_is_terminal_for_its_revision() {
        let mut coordinator = validated();
        coordinator
            .invalidate("artifact fingerprint changed")
            .expect("invalidate");
        assert_eq!(coordinator.stage(), PreviewStage::Invalidated);
        assert_eq!(
            coordinator.invalidated_reason(),
            Some("artifact fingerprint changed")
        );
        for to in ALL_STAGES {
            if coordinator.advance(to).is_ok() {
                panic!("INVALIDATED moved to {}", to.as_str());
            }
        }
        assert_eq!(coordinator.stage(), PreviewStage::Invalidated);
        assert_eq!(
            coordinator.authority_state(),
            Some(PreviewAuthorityState::Invalidated)
        );
    }

    #[test]
    fn launch_lifecycle_requires_an_observed_install_and_a_fresh_generation() {
        let mut coordinator = PreviewCoordinator::new("project-1", "task-1");
        coordinator.start_revision(request("project-rev-1"));
        for stage in [
            PreviewStage::Building,
            PreviewStage::BuildObserved,
            PreviewStage::Installing,
            PreviewStage::InstallObserved,
        ] {
            coordinator.advance(stage).expect("forward chain");
        }

        let mut committed = launch("preview-rev-1");
        committed.committed_at = Some(12);
        assert_eq!(
            coordinator.start_launch(committed, binding(1, "observation-1")),
            Err(LaunchRefusal::LaunchAlreadyCommitted { committed_at: 12 })
        );
        assert_eq!(
            coordinator.start_launch(launch("preview-rev-1"), binding(0, "observation-1")),
            Err(LaunchRefusal::TransportGenerationNotRolled {
                previous: 0,
                requested: 0,
            })
        );

        coordinator
            .start_launch(launch("preview-rev-1"), binding(1, "observation-1"))
            .expect("an observed install may launch");
        assert_eq!(coordinator.stage(), PreviewStage::Launching);
        assert_eq!(
            coordinator.launch_lifecycle(),
            Some(LaunchLifecycle::Starting)
        );
        assert_eq!(
            coordinator
                .launch_session()
                .map(|session| session.launch_session_id.as_str()),
            Some("launch-preview-rev-1")
        );

        coordinator.commit_launch(30, "process-1").expect("commit");
        assert_eq!(
            coordinator.launch_lifecycle(),
            Some(LaunchLifecycle::Committed)
        );
        assert_eq!(
            coordinator
                .launch_session()
                .and_then(|session| session.committed_at),
            Some(30)
        );
        assert_eq!(
            coordinator
                .launch_session()
                .map(|session| session.application_process_id.as_str()),
            Some("process-1")
        );
        assert_eq!(coordinator.stage(), PreviewStage::Launching);

        coordinator
            .observe_running("observation-1")
            .expect("a committed launch may be observed running");
        assert_eq!(coordinator.stage(), PreviewStage::RunningObserved);
        assert_eq!(coordinator.runtime_observation_id(), Some("observation-1"));
    }

    #[test]
    fn a_launch_binding_must_bind_the_launch_identity() {
        let mut coordinator = PreviewCoordinator::new("project-1", "task-1");
        coordinator.start_revision(request("project-rev-1"));
        for stage in [
            PreviewStage::Building,
            PreviewStage::BuildObserved,
            PreviewStage::Installing,
            PreviewStage::InstallObserved,
        ] {
            coordinator.advance(stage).expect("forward chain");
        }

        let mut wrong = binding(1, "observation-1");
        wrong.artifact_fingerprint = "artifact-9".to_owned();
        assert_eq!(
            coordinator.start_launch(launch("preview-rev-1"), wrong),
            Err(LaunchRefusal::IdentityMismatch {
                field: "artifactFingerprint",
                expected: "artifact-1".to_owned(),
                actual: "artifact-9".to_owned(),
            })
        );
        assert_eq!(coordinator.launch_session(), None);
        assert_eq!(coordinator.stage(), PreviewStage::InstallObserved);
    }

    #[test]
    fn running_observation_must_match_the_bound_runtime_observation() {
        let mut coordinator = PreviewCoordinator::new("project-1", "task-1");
        coordinator.start_revision(request("project-rev-1"));
        for stage in [
            PreviewStage::Building,
            PreviewStage::BuildObserved,
            PreviewStage::Installing,
            PreviewStage::InstallObserved,
        ] {
            coordinator.advance(stage).expect("forward chain");
        }
        coordinator
            .start_launch(launch("preview-rev-1"), binding(1, "observation-1"))
            .expect("launch");

        assert_eq!(
            coordinator.observe_running("observation-1"),
            Err(LaunchRefusal::LaunchNotCommitted {
                launch_session_id: "launch-preview-rev-1".to_owned(),
            })
        );
        coordinator.commit_launch(30, "process-1").expect("commit");
        assert_eq!(
            coordinator.observe_running("observation-2"),
            Err(LaunchRefusal::IdentityMismatch {
                field: "runtimeObservationId",
                expected: "observation-1".to_owned(),
                actual: "observation-2".to_owned(),
            })
        );
        assert_eq!(coordinator.stage(), PreviewStage::Launching);
    }

    #[test]
    fn reload_mints_a_new_launch_identity_and_rolls_the_generation() {
        let mut coordinator = validated();
        let mut same_generation = launch("preview-rev-1");
        same_generation.launch_session_id = "launch-same-generation".to_owned();
        assert_eq!(
            coordinator.reload(same_generation, binding(1, "observation-2")),
            Err(LaunchRefusal::TransportGenerationNotRolled {
                previous: 1,
                requested: 1,
            })
        );
        let mut reused = launch("preview-rev-1");
        reused.launch_session_id = "launch-preview-rev-1".to_owned();
        assert_eq!(
            coordinator.reload(reused, binding(2, "observation-2")),
            Err(LaunchRefusal::LaunchSessionReused {
                launch_session_id: "launch-preview-rev-1".to_owned(),
            })
        );
        let mut other_artifact = launch("preview-rev-1");
        other_artifact.launch_session_id = "launch-reload-1".to_owned();
        other_artifact.artifact_fingerprint = "artifact-9".to_owned();
        assert_eq!(
            coordinator.reload(other_artifact, binding(2, "observation-2")),
            Err(LaunchRefusal::IdentityMismatch {
                field: "artifactFingerprint",
                expected: "artifact-1".to_owned(),
                actual: "artifact-9".to_owned(),
            })
        );

        let mut reloaded = launch("preview-rev-1");
        reloaded.launch_session_id = "launch-reload-1".to_owned();
        coordinator
            .reload(reloaded, binding(2, "observation-2"))
            .expect("a reload mints a new launch identity");
        assert_eq!(coordinator.stage(), PreviewStage::Launching);
        assert_eq!(
            coordinator
                .launch_session()
                .map(|session| session.launch_session_id.as_str()),
            Some("launch-reload-1")
        );
        coordinator
            .commit_launch(40, "process-2")
            .expect("the reloaded launch commits");
        coordinator
            .observe_running("observation-2")
            .expect("the reloaded launch is observed");
        assert_eq!(coordinator.stage(), PreviewStage::RunningObserved);

        let mut next_stamp = stamp(1, 100);
        next_stamp.render_transport_generation = 2;
        next_stamp.runtime_observation_id = "observation-2".to_owned();
        let delivery = coordinator.deliver_frame(next_stamp);
        assert!(
            matches!(
                delivery,
                FrameDelivery::Published {
                    acceptance: FrameAcceptance::Accepted,
                    ..
                }
            ),
            "a frame of the reloaded process is accepted: {delivery:?}"
        );
    }

    #[test]
    fn stop_keeps_the_durable_session_and_stales_the_surface() {
        let mut coordinator = validated();
        assert!(matches!(
            coordinator.deliver_frame(stamp(1, 100)),
            FrameDelivery::Published { .. }
        ));
        let stopped = coordinator.stop_launch().expect("a launched app can stop");
        assert_eq!(stopped.launch_session_id, "launch-preview-rev-1");
        assert_eq!(
            coordinator.launch_lifecycle(),
            Some(LaunchLifecycle::Stopped)
        );
        assert_eq!(coordinator.stage(), PreviewStage::Stale);
        assert_eq!(coordinator.last_frame(), None);
        assert_eq!(
            coordinator.surface(120).paintability,
            Paintability::StreamNotConnected {
                status: StreamStatus::StaleStream
            }
        );
        assert_eq!(
            PreviewCoordinator::new("project-1", "task-1").stop_launch(),
            Err(LaunchRefusal::NoLaunchSession)
        );
    }

    #[test]
    fn an_incomplete_stamp_is_never_published_or_painted() {
        let mut coordinator = validated();
        let mut incomplete = stamp(1, 100);
        incomplete.pixel_format.clear();
        incomplete.width = 0;
        assert_eq!(
            coordinator.deliver_frame(incomplete),
            FrameDelivery::IncompleteStamp {
                missing: vec!["pixelFormat", "width"]
            }
        );
        assert_eq!(coordinator.last_frame(), None);
        assert_eq!(coordinator.surface(100).paintability, Paintability::NoFrame);

        let mut other_generation = stamp(1, 100);
        other_generation.render_transport_generation = 2;
        let delivery = coordinator.deliver_frame(other_generation);
        assert!(
            matches!(
                delivery,
                FrameDelivery::Published {
                    acceptance: FrameAcceptance::Fenced,
                    ..
                }
            ),
            "a frame of another generation is fenced: {delivery:?}"
        );
        assert_eq!(coordinator.last_frame(), None);
    }

    #[test]
    fn a_delivered_bound_frame_is_the_only_paintable_surface() {
        let mut coordinator = validated();
        assert_eq!(coordinator.surface(100).paintability, Paintability::NoFrame);
        assert_eq!(coordinator.surface(100).frame_stamp, None);

        let delivery = coordinator.deliver_frame(stamp(1, 100));
        assert_eq!(
            delivery,
            FrameDelivery::Published {
                frame_sequence: 1,
                ring_slot: 0,
                dropped_frame_count: 0,
                acceptance: FrameAcceptance::Accepted,
                gap: None,
            }
        );
        let surface = coordinator.surface(1_500);
        assert_eq!(surface.paintability, Paintability::Paintable);
        assert_eq!(
            surface.frame_stamp.map(|frame| frame.frame_sequence),
            Some(1)
        );
        assert_eq!(surface.truth, PreviewLabel::Predicted);
        assert_eq!(
            surface.authority_state,
            Some(PreviewAuthorityState::Observing)
        );

        let stale = coordinator.surface(9_000);
        assert_eq!(
            stale.paintability,
            Paintability::StaleFrame {
                frame_age_ms: 8_900,
                stale_after_ms: 2_000,
            }
        );
        assert_eq!(stale.frame_stamp, None);
    }

    #[test]
    fn a_frame_gap_labels_the_surface_stale_and_fabricates_nothing() {
        let mut coordinator = validated();
        assert!(matches!(
            coordinator.deliver_frame(stamp(1, 100)),
            FrameDelivery::Published { gap: None, .. }
        ));
        let delivery = coordinator.deliver_frame(stamp(5, 200));
        let FrameDelivery::Published {
            gap: Some(gap),
            acceptance,
            ..
        } = delivery
        else {
            panic!("a skipped sequence is a reported gap");
        };
        assert_eq!(gap.expected_sequence, 2);
        assert_eq!(gap.received_sequence, 5);
        assert_eq!(gap.missing, 3);
        assert_eq!(acceptance, FrameAcceptance::Accepted);

        let surface = coordinator.surface(250);
        assert_eq!(surface.truth, PreviewLabel::Stale);
        assert_eq!(surface.gap, Some(gap));
        assert_eq!(
            surface.paintability,
            Paintability::FrameGap {
                missing_sequences: 3
            }
        );
        assert_eq!(surface.frame_stamp, None, "a gap is never painted over");
    }

    #[test]
    fn a_stale_cursor_never_clears_a_gap_or_rewinds_the_cursor() {
        let mut coordinator = validated();
        for sequence in 1..=3 {
            assert!(
                matches!(
                    coordinator.apply_event(PreviewEvent::new(
                        format!("event-{sequence}"),
                        sequence,
                        PreviewEventType::StreamReconnected,
                    )),
                    ApplyOutcome::Applied { .. }
                ),
                "a transport event without identity is applied"
            );
        }
        let resumed = coordinator.resume(ReconnectSnapshot {
            snapshot_cursor: 3,
            projection_revision: 3,
        });
        assert!(resumed.stream_resumed);
        assert_eq!(resumed.cursor, 3);

        coordinator.deliver_frame(stamp(1, 100));
        coordinator.deliver_frame(stamp(9, 200));
        assert!(coordinator.gap().is_some());

        let stale = coordinator.resume(ReconnectSnapshot {
            snapshot_cursor: 1,
            projection_revision: 3,
        });
        assert!(matches!(
            stale.reconnect,
            ReconnectOutcome::StaleSnapshotCursor {
                expected_at_least: 3,
                snapshot: 1
            }
        ));
        assert!(!stale.gap_cleared);
        assert!(!stale.stream_resumed);
        assert_eq!(stale.cursor, 3, "the cursor never rewinds");
        assert_eq!(coordinator.surface(250).truth, PreviewLabel::Stale);

        let mismatched = coordinator.resume(ReconnectSnapshot {
            snapshot_cursor: 3,
            projection_revision: 2,
        });
        assert!(matches!(
            mismatched.reconnect,
            ReconnectOutcome::ProjectionRevisionMismatch {
                expected: 3,
                snapshot: 2
            }
        ));
        assert!(coordinator.gap().is_some());

        let accepted = coordinator.resume(ReconnectSnapshot {
            snapshot_cursor: 3,
            projection_revision: 3,
        });
        assert!(accepted.stream_resumed);
        assert!(accepted.gap_cleared);
        assert_eq!(coordinator.gap(), None);
        assert_eq!(coordinator.reconnect_cursor(), 3);
        assert_eq!(
            coordinator.surface(250).paintability,
            Paintability::NoFrame,
            "the surface waits for a fresh, complete frame"
        );

        let delivery = coordinator.deliver_frame(stamp(10, 300));
        assert!(
            matches!(
                delivery,
                FrameDelivery::Published {
                    frame_sequence: 10,
                    acceptance: FrameAcceptance::Accepted,
                    gap: None,
                    ..
                }
            ),
            "the recovered stream repaints on the next complete frame: {delivery:?}"
        );
    }

    #[test]
    fn a_lost_session_moves_to_recovering_and_asks_for_one_stream_gap() {
        let mut coordinator = validated();
        coordinator.deliver_frame(stamp(1, 1_000));
        let live = coordinator.tick(1_500, true);
        assert_eq!(live.stage, PreviewStage::Validating);
        assert!(!live.must_emit_stream_gap);

        let lost = coordinator.tick(6_000, false);
        assert!(lost.must_emit_stream_gap);
        assert_eq!(lost.stage, PreviewStage::Recovering);
        assert_eq!(
            coordinator.authority_state(),
            Some(PreviewAuthorityState::Lost)
        );
        assert_eq!(coordinator.last_frame(), None);

        let surface = coordinator.surface(6_000);
        assert_eq!(surface.truth, PreviewLabel::Stale);
        assert_eq!(surface.liveness, SessionLiveness::Lost);
        assert_eq!(surface.frame_stamp, None);

        let fenced = PreviewCoordinator::new("project-1", "task-1").on_transport_lost();
        assert!(fenced.must_emit_stream_gap);
        assert_eq!(fenced.stage, PreviewStage::NotRequested);
    }

    #[test]
    fn an_idle_gap_does_not_emit_a_stream_gap_or_change_the_truth() {
        let mut coordinator = validated();
        coordinator.deliver_frame(stamp(1, 1_000));
        let idle = coordinator.tick(6_000, true);
        assert!(!idle.must_emit_stream_gap);
        assert_eq!(idle.stage, PreviewStage::Validating);
        // Idle keeps the last painted frame under a stale-age paintability
        // verdict, not under a lost-session label.
        assert_eq!(coordinator.surface(6_000).truth, PreviewLabel::Predicted);
        assert_eq!(
            coordinator.surface(6_000).paintability,
            Paintability::StaleFrame {
                frame_age_ms: 5_000,
                stale_after_ms: 2_000,
            }
        );
    }

    #[test]
    fn promotion_admits_a_current_candidate_and_records_last_known_good() {
        let mut coordinator = validated();
        let attempt = admit(&mut coordinator);
        let PromotionAttempt::Admitted { promotion, .. } = &attempt else {
            panic!("a current, fully evidenced candidate promotes: {attempt:?}");
        };
        assert_eq!(promotion.preview_revision_id(), "preview-rev-1");
        assert_eq!(coordinator.stage(), PreviewStage::PromotedCurrent);
        assert_eq!(coordinator.execution_truth(), PreviewLabel::Verified);
        let last_known_good = coordinator
            .last_known_good()
            .expect("last-known-good recorded");
        assert_eq!(last_known_good.preview_revision_id, "preview-rev-1");
        assert_eq!(last_known_good.checkpoint_id, "checkpoint-1");
        assert_eq!(last_known_good.artifact_fingerprint, "artifact-1");
        assert_eq!(last_known_good.device_id, "device-1");
        assert_eq!(last_known_good.evidence_ids.len(), 5);
        assert_eq!(
            coordinator.surface(100).last_known_good_preview_revision_id,
            Some("preview-rev-1".to_owned())
        );
    }

    #[test]
    fn promotion_is_refused_outside_validation() {
        let mut coordinator = PreviewCoordinator::new("project-1", "task-1");
        coordinator.start_revision(request("project-rev-1"));
        assert_eq!(
            admit(&mut coordinator),
            PromotionAttempt::StageRefused {
                stage: PreviewStage::RequestAuthorized
            }
        );

        let mut failed = validated();
        failed
            .advance(PreviewStage::FailedCandidate)
            .expect("a candidate may fail");
        assert_eq!(
            admit(&mut failed),
            PromotionAttempt::StageRefused {
                stage: PreviewStage::FailedCandidate
            }
        );
        assert_eq!(failed.execution_truth(), PreviewLabel::Predicted);
    }

    #[test]
    fn promotion_is_refused_for_a_non_current_candidate() {
        let mut coordinator = validated();
        let candidate = promotion_candidate("preview-rev-1");
        let profile = complete_profile();
        let blockers = PromotionBlockers::default();

        let stale_identity = CandidateIdentity {
            artifact_fingerprint: "artifact-9".to_owned(),
            ..identity("preview-rev-1")
        };
        let attempt = coordinator.promote(
            CandidatePromotion {
                candidate: &candidate,
                identity: &stale_identity,
                profile: &profile,
                blockers: &blockers,
            },
            &complete_authority(),
        );
        let PromotionAttempt::CandidateNotCurrent { currentness } = attempt else {
            panic!("a stale artifact identity is not a current candidate");
        };
        let CandidateCurrentness::Stale { mismatches } = currentness else {
            panic!("the identity is recorded but disagrees");
        };
        assert!(mismatches.iter().any(|m| m.field == "artifactFingerprint"));
        assert_eq!(coordinator.stage(), PreviewStage::Validating);
        assert_eq!(coordinator.last_known_good(), None);
        assert_eq!(coordinator.execution_truth(), PreviewLabel::Predicted);

        let other_revision = CandidateIdentity {
            preview_revision_id: "preview-rev-2".to_owned(),
            ..identity("preview-rev-1")
        };
        assert!(matches!(
            coordinator.promote(
                CandidatePromotion {
                    candidate: &candidate,
                    identity: &other_revision,
                    profile: &profile,
                    blockers: &blockers,
                },
                &complete_authority(),
            ),
            PromotionAttempt::CandidateNotCurrent { .. }
        ));

        let empty_profile = RequiredEvidenceProfile::default();
        assert!(matches!(
            coordinator.promote(
                CandidatePromotion {
                    candidate: &candidate,
                    identity: &identity("preview-rev-1"),
                    profile: &empty_profile,
                    blockers: &blockers,
                },
                &complete_authority(),
            ),
            PromotionAttempt::GateRefused(PromotionDecision::MissingEvidence { .. })
        ));
        assert_eq!(coordinator.stage(), PreviewStage::Validating);
    }

    #[test]
    fn rollback_restores_the_exact_last_known_good_state() {
        let mut coordinator = validated();
        assert!(admit(&mut coordinator).is_admitted());
        let last_known_good = coordinator
            .last_known_good()
            .cloned()
            .expect("last-known-good recorded");
        let restored_binding = last_known_good.binding.clone();

        // A new candidate revision fails after launch and observation.
        coordinator.start_revision(request("project-rev-2"));
        coordinator.advance(PreviewStage::Building).expect("build");
        coordinator
            .advance(PreviewStage::BuildObserved)
            .expect("observe");
        coordinator
            .advance(PreviewStage::Installing)
            .expect("install");
        coordinator
            .advance(PreviewStage::InstallObserved)
            .expect("observe");
        let mut next_launch = launch("preview-rev-2");
        let mut next_binding = binding(2, "observation-2");
        next_binding.preview_revision_id = "preview-rev-2".to_owned();
        next_binding.project_revision_id = "project-rev-2".to_owned();
        next_launch.preview_revision_id = "preview-rev-2".to_owned();
        next_launch.project_revision_id = "project-rev-2".to_owned();
        coordinator
            .start_launch(next_launch, next_binding)
            .expect("the new candidate launches");
        coordinator.commit_launch(50, "process-3").expect("commit");
        coordinator
            .observe_running("observation-2")
            .expect("observe");
        coordinator.register_evidence_ref("evidence-candidate");
        coordinator
            .advance(PreviewStage::InteractionObserved)
            .expect("interact");
        coordinator
            .advance(PreviewStage::Validating)
            .expect("validate");
        coordinator
            .advance(PreviewStage::FailedCandidate)
            .expect("the candidate fails");

        let outcome = coordinator.rollback("validation failed");
        let RollbackOutcome::Restored {
            preview_revision_id,
            invalidated_evidence,
        } = outcome
        else {
            panic!("a failed candidate rolls back to last-known-good: {outcome:?}");
        };
        assert_eq!(preview_revision_id, "preview-rev-1");
        assert!(invalidated_evidence.contains("evidence-candidate"));
        assert_eq!(
            coordinator.active_preview_revision_id(),
            Some("preview-rev-1")
        );
        assert_eq!(
            coordinator.active_binding(),
            Some(&restored_binding),
            "the exact promoted binding is restored"
        );
        assert_eq!(coordinator.execution_truth(), PreviewLabel::Verified);
        assert_eq!(coordinator.stage(), PreviewStage::Recovering);
        assert_eq!(
            coordinator.last_known_good(),
            Some(&last_known_good),
            "a failed candidate never rewrites last-known-good"
        );
        assert!(
            coordinator
                .projection()
                .recovery_state
                .as_deref()
                .is_some_and(|state| state.starts_with("ROLLED_BACK:"))
        );
    }

    #[test]
    fn rollback_without_last_known_good_is_refused() {
        let mut coordinator = validated();
        assert_eq!(
            coordinator.rollback("nothing to restore"),
            RollbackOutcome::NoLastKnownGood
        );
        assert_eq!(coordinator.stage(), PreviewStage::Validating);
    }

    #[test]
    fn last_known_good_survives_a_new_revision_and_a_restart() {
        let mut coordinator = validated();
        assert!(admit(&mut coordinator).is_admitted());
        let last_known_good = coordinator
            .last_known_good()
            .cloned()
            .expect("last-known-good recorded");

        coordinator.start_revision(request("project-rev-2"));
        assert_eq!(coordinator.last_known_good(), Some(&last_known_good));
        assert_eq!(coordinator.stage(), PreviewStage::RequestAuthorized);

        let mut restarted = PreviewCoordinator::new("project-1", "task-1");
        restarted.restore_last_known_good(last_known_good.clone());
        assert_eq!(restarted.last_known_good(), Some(&last_known_good));
        assert_eq!(restarted.stage(), PreviewStage::NotRequested);
        assert_eq!(restarted.execution_truth(), PreviewLabel::Predicted);
    }
}
