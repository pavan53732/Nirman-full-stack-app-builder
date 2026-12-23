//! The single preview projection reducer (build spec §71.1; TA §10.7).
//!
//! Every durable preview update is admitted as a [`PreviewEvent`] and applied
//! here by durable sequence and compatible identity, never by arrival time.
//! The reducer is the only component that derives the panel's preview state:
//!
//! - same event id with the same payload is an idempotent replay;
//! - the same event id with a different payload is quarantined;
//! - a sequence gap freezes advancement and issues a [`ReplayRequest`];
//! - a stale, fenced, or cancelled event cannot overwrite a newer projection;
//! - frames update transport liveness only, never the projection, and only a
//!   promotion token admitted by [`PreviewPromotionGate`] can confer
//!   [`PreviewLabel::Verified`].

use std::collections::{BTreeMap, BTreeSet};

use nirman_domain::ids::EvidenceId;

use crate::currentness::{
    CandidateCurrentness, CandidateIdentity, Paintability, ReconnectOutcome, ReconnectSnapshot,
    assess_candidate_currentness,
};
use crate::frame::{FrameBinding, FrameStamp};
use crate::label::PreviewLabel;
use crate::launch::LaunchSession;
use crate::lkg::{LastKnownGoodPreview, RollbackOutcome};
use crate::promotion::VerifiedPromotion;
use crate::session::{LivenessTransition, SessionLiveness, SessionMonitor};

/// Stream state of the preview projection.
///
/// Canonical values: `CONNECTED | REPLAYING | STALE_STREAM | GAP_BLOCKED`
/// (`PreviewProjectionReducer.streamStatus`, `nirman-schemas.md` §1.39).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StreamStatus {
    /// The frame stream is connected.
    #[default]
    Connected,
    /// Events are being replayed to close a gap.
    Replaying,
    /// The stream is stale: a heartbeat failed or the transport was lost.
    StaleStream,
    /// A sequence gap blocks advancement until replayed.
    GapBlocked,
}

/// The canonical durable preview event types (build spec §71.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum PreviewEventType {
    /// The user intent was accepted.
    #[default]
    IntentAccepted,
    /// The task contract was validated.
    ContractValidated,
    /// A plan was recorded.
    PlanRecorded,
    /// A checkpoint was created.
    CheckpointCreated,
    /// A source revision was committed.
    SourceRevisionCommitted,
    /// A build was requested.
    BuildRequested,
    /// A build was observed.
    BuildObserved,
    /// An artifact was observed.
    ArtifactObserved,
    /// An install was requested.
    InstallRequested,
    /// An install was observed.
    InstallObserved,
    /// A launch was observed.
    LaunchObserved,
    /// An interaction was observed.
    InteractionObserved,
    /// An observation was captured as evidence.
    ObservationCaptured,
    /// A validation was observed.
    ValidationObserved,
    /// Recovery started.
    RecoveryStarted,
    /// The candidate failed.
    CandidateFailed,
    /// The preview was invalidated.
    PreviewInvalidated,
    /// The preview was promoted.
    PreviewPromoted,
    /// The frame stream gapped.
    StreamGap,
    /// The frame stream reconnected.
    StreamReconnected,
}

impl PreviewEventType {
    /// The canonical schema token for this event type.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::IntentAccepted => "INTENT_ACCEPTED",
            Self::ContractValidated => "CONTRACT_VALIDATED",
            Self::PlanRecorded => "PLAN_RECORDED",
            Self::CheckpointCreated => "CHECKPOINT_CREATED",
            Self::SourceRevisionCommitted => "SOURCE_REVISION_COMMITTED",
            Self::BuildRequested => "BUILD_REQUESTED",
            Self::BuildObserved => "BUILD_OBSERVED",
            Self::ArtifactObserved => "ARTIFACT_OBSERVED",
            Self::InstallRequested => "INSTALL_REQUESTED",
            Self::InstallObserved => "INSTALL_OBSERVED",
            Self::LaunchObserved => "LAUNCH_OBSERVED",
            Self::InteractionObserved => "INTERACTION_OBSERVED",
            Self::ObservationCaptured => "OBSERVATION_CAPTURED",
            Self::ValidationObserved => "VALIDATION_OBSERVED",
            Self::RecoveryStarted => "RECOVERY_STARTED",
            Self::CandidateFailed => "CANDIDATE_FAILED",
            Self::PreviewInvalidated => "PREVIEW_INVALIDATED",
            Self::PreviewPromoted => "PREVIEW_PROMOTED",
            Self::StreamGap => "STREAM_GAP",
            Self::StreamReconnected => "STREAM_RECONNECTED",
        }
    }
}

/// Whether an event may update the projection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EventDisposition {
    /// The event is current and may be applied.
    #[default]
    Active,
    /// A newer lease or revision fenced the event.
    Fenced,
    /// The work that produced the event was cancelled.
    Cancelled,
}

/// A durable preview event offered to the reducer.
///
/// This is the reducer's input projection of the canonical `PreviewSyncEvent`
/// (`nirman-schemas.md` §1.37): it carries the sequence, identity, truth label,
/// and admission fields the reducer needs, without redefining the canonical
/// schema.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreviewEvent {
    /// Stable event identity.
    pub event_id: String,
    /// Durable sequence number of the event.
    pub event_sequence: u64,
    /// The canonical event type.
    pub event_type: PreviewEventType,
    /// The truth label the event claims.
    pub event_truth: PreviewLabel,
    /// Whether the event is active, fenced, or cancelled.
    pub disposition: EventDisposition,
    /// A fingerprint of the event payload, used to detect conflicting
    /// duplicates of one event id.
    pub payload_fingerprint: String,
    /// The candidate preview revision the event is about.
    pub candidate_preview_revision_id: Option<String>,
    /// The project revision the event is bound to.
    pub project_revision_id: Option<String>,
    /// The artifact fingerprint the event is bound to.
    pub artifact_fingerprint: Option<String>,
    /// The device identity the event is bound to.
    pub device_id: Option<String>,
    /// The runtime session identity the event is bound to.
    pub runtime_session_id: Option<String>,
    /// The device state fingerprint the event is bound to.
    pub device_state_fingerprint: Option<String>,
    /// The application state fingerprint the event is bound to.
    pub application_state_fingerprint: Option<String>,
}

impl PreviewEvent {
    /// Create an active event with the requested truth label.
    ///
    /// The payload fingerprint defaults to the event id, so replaying the same
    /// event is recognized as an idempotent duplicate unless a different
    /// payload is supplied with [`Self::with_payload_fingerprint`].
    #[must_use]
    pub fn new(
        event_id: impl Into<String>,
        event_sequence: u64,
        event_type: PreviewEventType,
    ) -> Self {
        let event_id = event_id.into();
        Self {
            payload_fingerprint: event_id.clone(),
            event_id,
            event_sequence,
            event_type,
            event_truth: PreviewLabel::Requested,
            disposition: EventDisposition::Active,
            candidate_preview_revision_id: None,
            project_revision_id: None,
            artifact_fingerprint: None,
            device_id: None,
            runtime_session_id: None,
            device_state_fingerprint: None,
            application_state_fingerprint: None,
        }
    }

    /// Set the truth label the event claims.
    #[must_use]
    pub fn with_event_truth(mut self, event_truth: PreviewLabel) -> Self {
        self.event_truth = event_truth;
        self
    }

    /// Set the payload fingerprint.
    #[must_use]
    pub fn with_payload_fingerprint(mut self, payload_fingerprint: impl Into<String>) -> Self {
        self.payload_fingerprint = payload_fingerprint.into();
        self
    }

    /// Set the event disposition.
    #[must_use]
    pub fn with_disposition(mut self, disposition: EventDisposition) -> Self {
        self.disposition = disposition;
        self
    }

    /// Bind the event to a candidate preview revision.
    #[must_use]
    pub fn with_candidate_preview_revision_id(
        mut self,
        candidate_preview_revision_id: impl Into<String>,
    ) -> Self {
        self.candidate_preview_revision_id = Some(candidate_preview_revision_id.into());
        self
    }

    /// Bind the event to a project revision.
    #[must_use]
    pub fn with_project_revision_id(mut self, project_revision_id: impl Into<String>) -> Self {
        self.project_revision_id = Some(project_revision_id.into());
        self
    }

    /// Bind the event to an artifact fingerprint.
    #[must_use]
    pub fn with_artifact_fingerprint(mut self, artifact_fingerprint: impl Into<String>) -> Self {
        self.artifact_fingerprint = Some(artifact_fingerprint.into());
        self
    }

    /// Bind the event to a device identity.
    #[must_use]
    pub fn with_device_id(mut self, device_id: impl Into<String>) -> Self {
        self.device_id = Some(device_id.into());
        self
    }
}

/// Why an event was quarantined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuarantineReason {
    /// An event id was reused with a different payload or sequence.
    ConflictingDuplicate,
}

/// A quarantined event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuarantinedEvent {
    /// The quarantined event id.
    pub event_id: String,
    /// The sequence the event claimed.
    pub event_sequence: u64,
    /// Why the event was quarantined.
    pub reason: QuarantineReason,
}

/// Why an event was rejected without updating the projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejectReason {
    /// The sequence was already applied.
    StaleSequence,
    /// The event was fenced.
    Fenced,
    /// The event was cancelled.
    Cancelled,
    /// The event's identity did not match the active preview revision.
    IdentityMismatch,
    /// A `PREVIEW_PROMOTED` event was not admitted by [`PreviewPromotionGate`].
    PromotionNotAdmitted,
}

/// A request to replay a missing sequence range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayRequest {
    /// The first missing sequence.
    pub expected_sequence: u64,
    /// The sequence that revealed the gap.
    pub received_sequence: u64,
    /// The missing sequences, in order.
    pub missing_sequences: Vec<u64>,
}

impl ReplayRequest {
    /// Build the replay request for the gap between two sequences.
    #[must_use]
    pub fn between(expected_sequence: u64, received_sequence: u64) -> Self {
        Self {
            expected_sequence,
            received_sequence,
            missing_sequences: (expected_sequence..received_sequence).collect(),
        }
    }
}

/// The result of applying one event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyOutcome {
    /// The event updated the projection.
    Applied {
        /// The applied event id.
        event_id: String,
        /// The applied sequence.
        event_sequence: u64,
        /// The projection revision after the update.
        projection_revision: u64,
    },
    /// The event was an idempotent replay.
    DuplicateIgnored {
        /// The replayed event id.
        event_id: String,
        /// The replayed sequence.
        event_sequence: u64,
    },
    /// The event was quarantined.
    Quarantined {
        /// The quarantined event id.
        event_id: String,
        /// The sequence the event claimed.
        event_sequence: u64,
        /// Why the event was quarantined.
        reason: QuarantineReason,
    },
    /// The event was rejected without updating the projection.
    Rejected {
        /// The rejected event id.
        event_id: String,
        /// The rejected sequence.
        event_sequence: u64,
        /// Why the event was rejected.
        reason: RejectReason,
    },
    /// A gap blocks the event until earlier sequences are replayed.
    GapBlocked {
        /// The buffered event id.
        event_id: String,
        /// The buffered sequence.
        event_sequence: u64,
        /// The replay request for the missing range.
        replay_request: ReplayRequest,
    },
}

/// The canonical preview projection (`nirman-schemas.md` §1.38).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreviewProjection {
    /// Revision of this projection.
    pub projection_revision: u64,
    /// Goal state token.
    pub goal_state: Option<String>,
    /// Execution state token.
    pub execution_state: Option<String>,
    /// Source state token.
    pub source_state: Option<String>,
    /// Build state token.
    pub build_state: Option<String>,
    /// Artifact state token.
    pub artifact_state: Option<String>,
    /// Installation state token.
    pub installation_state: Option<String>,
    /// Runtime state token.
    pub runtime_state: Option<String>,
    /// Device state token.
    pub device_state: Option<String>,
    /// Interaction state token.
    pub interaction_state: Option<String>,
    /// Validation state token.
    pub validation_state: Option<String>,
    /// Evidence state token.
    pub evidence_state: Option<String>,
    /// Recovery state token.
    pub recovery_state: Option<String>,
    /// Promotion state token.
    pub promotion_state: Option<String>,
    /// Display state token.
    pub display_state: Option<String>,
}

/// Whether a frame may be presented.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameAcceptance {
    /// The frame binds the active revision and may be painted.
    Accepted,
    /// The frame belongs to another transport generation.
    Fenced,
    /// The frame does not bind the active revision, or no revision is active.
    IdentityMismatch,
    /// The frame cannot be painted as live: the stream is not `CONNECTED`, or
    /// the frame is late or reordered and its sequence does not advance past
    /// the last accepted frame. It does not update the liveness clock.
    Stale,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AppliedEvent {
    sequence: u64,
    payload_fingerprint: String,
}

/// The single deterministic preview projection reducer.
///
/// Canonical field list: `nirman-schemas.md` §1.39
/// (`PreviewProjectionReducer`), owned by build spec §71.1.
#[derive(Debug, Clone)]
pub struct PreviewProjectionReducer {
    /// Identity of this reducer.
    pub reducer_id: String,
    /// Version of the reducer rules.
    pub reducer_version: u32,
    /// The project the reducer serves.
    pub project_id: String,
    /// The task the reducer serves.
    pub task_id: String,
    /// The last durable sequence applied.
    pub last_applied_event_sequence: u64,
    /// Revision of the derived projection.
    pub projection_revision: u64,
    /// The preview revision currently active.
    pub active_preview_revision_id: Option<String>,
    /// The last preview revision known to be good.
    pub last_known_good_preview_revision_id: Option<String>,
    /// The candidate preview revision under evaluation.
    pub candidate_preview_revision_id: Option<String>,
    /// Lifecycle stage token supplied by the originating event.
    pub lifecycle_stage: Option<String>,
    /// The preview truth label.
    pub execution_truth: PreviewLabel,
    /// Build status token supplied by the originating event.
    pub build_status: Option<String>,
    /// Install status token supplied by the originating event.
    pub install_status: Option<String>,
    /// Launch status token supplied by the originating event.
    pub launch_status: Option<String>,
    /// Runtime status token supplied by the originating event.
    pub runtime_status: Option<String>,
    /// Validation status token supplied by the originating event.
    pub validation_status: Option<String>,
    /// Stream state.
    pub stream_status: StreamStatus,
    /// Sequences buffered behind a gap.
    pub pending_event_sequences: Vec<u64>,
    /// Event ids rejected since the reducer was created.
    pub rejected_event_ids: Vec<String>,
    projection: PreviewProjection,
    applied_by_id: BTreeMap<String, AppliedEvent>,
    pending: BTreeMap<u64, PreviewEvent>,
    quarantined: Vec<QuarantinedEvent>,
    replay_request: Option<ReplayRequest>,
    monitor: SessionMonitor,
    last_frame: Option<FrameStamp>,
    active_binding: Option<FrameBinding>,
    admitted_promotions: BTreeMap<String, VerifiedPromotion>,
    last_known_good: Option<LastKnownGoodPreview>,
    evidence_refs: BTreeSet<String>,
    invalidated_evidence_refs: BTreeSet<String>,
}

impl PreviewProjectionReducer {
    /// Create a reducer for one project and task.
    #[must_use]
    pub fn new(
        reducer_id: impl Into<String>,
        project_id: impl Into<String>,
        task_id: impl Into<String>,
    ) -> Self {
        Self {
            reducer_id: reducer_id.into(),
            reducer_version: 1,
            project_id: project_id.into(),
            task_id: task_id.into(),
            last_applied_event_sequence: 0,
            projection_revision: 0,
            active_preview_revision_id: None,
            last_known_good_preview_revision_id: None,
            candidate_preview_revision_id: None,
            lifecycle_stage: None,
            execution_truth: PreviewLabel::Predicted,
            build_status: None,
            install_status: None,
            launch_status: None,
            runtime_status: None,
            validation_status: None,
            stream_status: StreamStatus::Connected,
            pending_event_sequences: Vec::new(),
            rejected_event_ids: Vec::new(),
            projection: PreviewProjection::default(),
            applied_by_id: BTreeMap::new(),
            pending: BTreeMap::new(),
            quarantined: Vec::new(),
            replay_request: None,
            monitor: SessionMonitor::new(2000),
            last_frame: None,
            active_binding: None,
            admitted_promotions: BTreeMap::new(),
            last_known_good: None,
            evidence_refs: BTreeSet::new(),
            invalidated_evidence_refs: BTreeSet::new(),
        }
    }

    /// The derived projection.
    #[must_use]
    pub fn projection(&self) -> &PreviewProjection {
        &self.projection
    }

    /// The quarantined events.
    #[must_use]
    pub fn quarantined_events(&self) -> &[QuarantinedEvent] {
        &self.quarantined
    }

    /// The outstanding replay request, if a gap is blocking advancement.
    #[must_use]
    pub fn replay_request(&self) -> Option<&ReplayRequest> {
        self.replay_request.as_ref()
    }

    /// Take the outstanding replay request.
    pub fn take_replay_request(&mut self) -> Option<ReplayRequest> {
        self.replay_request.take()
    }

    /// The current session liveness.
    #[must_use]
    pub fn session_liveness(&self) -> SessionLiveness {
        self.monitor.state()
    }

    /// The most recently accepted frame.
    #[must_use]
    pub fn last_frame(&self) -> Option<&FrameStamp> {
        self.last_frame.as_ref()
    }

    /// The identity the active preview revision must bind.
    #[must_use]
    pub fn active_binding(&self) -> Option<&FrameBinding> {
        self.active_binding.as_ref()
    }

    /// The durable last-known-good record, for the storage authority to
    /// persist across UI restart or reconnect (TA §73.7).
    #[must_use]
    pub fn last_known_good(&self) -> Option<&LastKnownGoodPreview> {
        self.last_known_good.as_ref()
    }

    /// Restore the durable last-known-good record after a restart.
    ///
    /// This reloads saved durable data; it confers no verification and does
    /// not change the active revision or the truth label.
    pub fn restore_last_known_good(&mut self, last_known_good: LastKnownGoodPreview) {
        self.last_known_good_preview_revision_id =
            Some(last_known_good.preview_revision_id.clone());
        self.last_known_good = Some(last_known_good);
    }

    /// Whether the last frame may be painted as live at `now_ms` (TA §10.7).
    ///
    /// Paintability is a display question only: it never advances the
    /// projection, the truth label, or evidence.
    #[must_use]
    pub fn paintability(&self, now_ms: u64) -> Paintability {
        let Some(binding) = &self.active_binding else {
            return Paintability::NoBoundRevision;
        };
        if self.stream_status != StreamStatus::Connected {
            return Paintability::StreamNotConnected {
                status: self.stream_status,
            };
        }
        let Some(frame) = &self.last_frame else {
            return Paintability::NoFrame;
        };
        if !frame.binds(binding) {
            return Paintability::UnboundFrame;
        }
        let frame_age_ms = now_ms.saturating_sub(frame.monotonic_timestamp);
        let stale_after_ms = self.monitor.stale_after_ms();
        if frame_age_ms > stale_after_ms {
            return Paintability::StaleFrame {
                frame_age_ms,
                stale_after_ms,
            };
        }
        Paintability::Paintable
    }

    /// Assess whether a candidate is current against the active binding and
    /// the committed launch session (TA §73.5.1).
    ///
    /// Without an active binding nothing can match, so every declared
    /// identity is reported stale.
    #[must_use]
    pub fn candidate_currentness(
        &self,
        candidate: &CandidateIdentity,
        launch: &LaunchSession,
    ) -> CandidateCurrentness {
        match &self.active_binding {
            Some(binding) => assess_candidate_currentness(candidate, launch, binding),
            None => CandidateCurrentness::Stale {
                mismatches: vec![crate::currentness::IdentityMismatch {
                    field: "activePreviewRevisionId",
                    expected: candidate.preview_revision_id.clone(),
                    actual: None,
                }],
            },
        }
    }

    /// Admit a reconnect snapshot and decide how to resume the stream
    /// (build spec §71.3).
    ///
    /// The snapshot cursor, projection revision, and pending gap are checked
    /// before the stream may return to `CONNECTED`; a stale or mismatched
    /// snapshot leaves the panel stale rather than advancing locally.
    pub fn reconnect(&mut self, snapshot: ReconnectSnapshot) -> ReconnectOutcome {
        if snapshot.projection_revision != self.projection_revision {
            self.stream_status = StreamStatus::StaleStream;
            return ReconnectOutcome::ProjectionRevisionMismatch {
                expected: self.projection_revision,
                snapshot: snapshot.projection_revision,
            };
        }
        if snapshot.snapshot_cursor < self.last_applied_event_sequence {
            self.stream_status = StreamStatus::StaleStream;
            return ReconnectOutcome::StaleSnapshotCursor {
                expected_at_least: self.last_applied_event_sequence,
                snapshot: snapshot.snapshot_cursor,
            };
        }
        if snapshot.snapshot_cursor > self.last_applied_event_sequence {
            let replay_from = self.last_applied_event_sequence + 1;
            self.stream_status = StreamStatus::Replaying;
            self.replay_request = Some(ReplayRequest::between(
                replay_from,
                snapshot.snapshot_cursor + 1,
            ));
            return ReconnectOutcome::ReplayRequired {
                replay_from,
                snapshot_cursor: snapshot.snapshot_cursor,
            };
        }
        if self.pending.is_empty() {
            self.stream_status = StreamStatus::Connected;
            self.replay_request = None;
        } else {
            self.stream_status = StreamStatus::GapBlocked;
        }
        ReconnectOutcome::Accepted {
            replay_from: snapshot.snapshot_cursor + 1,
        }
    }

    /// Roll a failed or incomplete candidate back to the last-known-good
    /// preview (TA §73.7).
    ///
    /// The last-known-good record is never deleted or overwritten here, and
    /// its evidence set is preserved. Candidate evidence is invalidated by
    /// reason and recorded, never silently dropped.
    pub fn rollback(&mut self, reason: &str) -> RollbackOutcome {
        let Some(last_known_good) = self.last_known_good.clone() else {
            return RollbackOutcome::NoLastKnownGood;
        };
        if self.active_preview_revision_id.as_deref()
            == Some(last_known_good.preview_revision_id.as_str())
        {
            return RollbackOutcome::AlreadyActive {
                preview_revision_id: last_known_good.preview_revision_id,
            };
        }
        let known_good_refs: BTreeSet<&str> = last_known_good
            .evidence_ids
            .iter()
            .map(EvidenceId::as_str)
            .collect();
        let candidate_refs: Vec<String> = self
            .evidence_refs
            .iter()
            .filter(|evidence_ref| !known_good_refs.contains(evidence_ref.as_str()))
            .cloned()
            .collect();
        let mut invalidated_evidence = BTreeSet::new();
        for evidence_ref in candidate_refs {
            self.evidence_refs.remove(&evidence_ref);
            self.invalidated_evidence_refs.insert(evidence_ref.clone());
            invalidated_evidence.insert(evidence_ref);
        }

        self.active_preview_revision_id = Some(last_known_good.preview_revision_id.clone());
        self.active_binding = Some(last_known_good.binding.clone());
        self.candidate_preview_revision_id = None;
        self.execution_truth = last_known_good.truth;
        self.build_status = None;
        self.install_status = None;
        self.launch_status = None;
        self.runtime_status = None;
        self.validation_status = None;
        self.last_frame = None;
        self.projection.recovery_state = Some(format!("ROLLED_BACK:{reason}"));
        self.projection.promotion_state = Some("LAST_KNOWN_GOOD".to_owned());
        self.projection.display_state = Some("ROLLBACK".to_owned());
        self.projection_revision += 1;
        self.projection.projection_revision = self.projection_revision;

        RollbackOutcome::Restored {
            preview_revision_id: last_known_good.preview_revision_id,
            invalidated_evidence,
        }
    }

    /// Evidence references invalidated by loss or explicit invalidation.
    #[must_use]
    pub fn invalidated_evidence_refs(&self) -> &BTreeSet<String> {
        &self.invalidated_evidence_refs
    }

    /// Register a device-bound evidence reference that loss must invalidate.
    pub fn register_evidence_ref(&mut self, evidence_ref: impl Into<String>) {
        self.evidence_refs.insert(evidence_ref.into());
    }

    /// Bind the active preview revision that frames must match.
    ///
    /// Binding a different revision than the active one starts that
    /// revision's own state: `STALE` and `INVALIDATED` are terminal for the
    /// revision that carries them (build spec §69.8), so a new candidate must
    /// not inherit a previous revision's terminal label or stage tokens. The
    /// last-known-good revision, the invalidated-evidence history, and the
    /// durable event stream are deliberately preserved.
    pub fn bind(&mut self, binding: FrameBinding) {
        let is_new_revision = self
            .active_preview_revision_id
            .as_deref()
            .is_some_and(|active| active != binding.preview_revision_id);
        // TA §10.7: a transport-generation rollover supersedes every frame of
        // the previous generation. A frame of an older process can never be
        // painted against the new one, so the retained frame is dropped.
        let generation_rolled = self.active_binding.as_ref().is_some_and(|active| {
            active.render_transport_generation != binding.render_transport_generation
        });
        if generation_rolled {
            self.last_frame = None;
        }
        if is_new_revision {
            self.execution_truth = PreviewLabel::Predicted;
            self.projection = PreviewProjection {
                projection_revision: self.projection_revision,
                ..PreviewProjection::default()
            };
            self.build_status = None;
            self.install_status = None;
            self.launch_status = None;
            self.runtime_status = None;
            self.validation_status = None;
            self.last_frame = None;
            self.evidence_refs.clear();
        }
        self.active_preview_revision_id = Some(binding.preview_revision_id.clone());
        self.active_binding = Some(binding);
    }

    /// Offer a stamped frame to the session.
    ///
    /// Frames never update the projection: an accepted frame refreshes session
    /// liveness only. A frame is accepted only when the stream is `CONNECTED`
    /// (TA §10.7: a frame may be painted as live only when the reduced
    /// projection's stream status is connected), it binds the active revision
    /// and transport generation, and its sequence advances past the last
    /// accepted frame. A frame that fails any of those is
    /// [`FrameAcceptance::Stale`] or otherwise refused, and leaves both the
    /// last frame and the liveness clock untouched.
    pub fn on_frame(&mut self, frame_stamp: FrameStamp) -> FrameAcceptance {
        let Some(binding) = &self.active_binding else {
            return FrameAcceptance::IdentityMismatch;
        };
        if frame_stamp.render_transport_generation != binding.render_transport_generation {
            return FrameAcceptance::Fenced;
        }
        if !frame_stamp.binds(binding) {
            return FrameAcceptance::IdentityMismatch;
        }
        if self.stream_status != StreamStatus::Connected {
            return FrameAcceptance::Stale;
        }
        if let Some(last_frame) = &self.last_frame
            && frame_stamp.frame_sequence <= last_frame.frame_sequence
        {
            return FrameAcceptance::Stale;
        }
        self.monitor.on_frame(&frame_stamp);
        self.last_frame = Some(frame_stamp);
        FrameAcceptance::Accepted
    }

    /// Evaluate session liveness at monotonic time `now_ms`.
    ///
    /// A `BecameLost` transition obliges the supervisor to emit one durable
    /// `STREAM_GAP`; this method never mutates the projection itself.
    pub fn tick(&mut self, now_ms: u64, heartbeat_ok: bool) -> LivenessTransition {
        self.monitor.tick(now_ms, heartbeat_ok)
    }

    /// Mark the transport disconnected or fenced.
    pub fn on_fence(&mut self) -> LivenessTransition {
        self.monitor.disconnect()
    }

    /// Apply a gate-admitted verification.
    ///
    /// Returns `false` when the promotion names a revision that is not active
    /// or the projection is already terminal or verified.
    ///
    /// An admitted promotion records the verified revision so that a later
    /// durable `PREVIEW_PROMOTED` event for that revision can replace the
    /// active last-known-good preview. A promotion event the gate never
    /// admitted is rejected by [`Self::apply`].
    pub fn apply_promotion(&mut self, promotion: VerifiedPromotion) -> bool {
        if self.active_preview_revision_id.as_deref() != Some(promotion.preview_revision_id()) {
            return false;
        }
        if self.execution_truth.is_terminal() || self.execution_truth == PreviewLabel::Verified {
            return false;
        }
        self.admitted_promotions
            .insert(promotion.preview_revision_id().to_owned(), promotion);
        self.execution_truth = PreviewLabel::Verified;
        self.projection.promotion_state = Some("VERIFIED".to_owned());
        self.projection_revision += 1;
        self.projection.projection_revision = self.projection_revision;
        true
    }

    /// Apply one durable event.
    pub fn apply(&mut self, event: PreviewEvent) -> ApplyOutcome {
        if let Some(prior) = self.applied_by_id.get(&event.event_id) {
            if prior.sequence == event.event_sequence
                && prior.payload_fingerprint == event.payload_fingerprint
            {
                return ApplyOutcome::DuplicateIgnored {
                    event_id: event.event_id,
                    event_sequence: event.event_sequence,
                };
            }
            return self.quarantine(event, QuarantineReason::ConflictingDuplicate);
        }
        if let Some(pending) = self.pending.get(&event.event_sequence) {
            if pending.event_id == event.event_id
                && pending.payload_fingerprint == event.payload_fingerprint
            {
                return ApplyOutcome::DuplicateIgnored {
                    event_id: event.event_id,
                    event_sequence: event.event_sequence,
                };
            }
            return self.quarantine(event, QuarantineReason::ConflictingDuplicate);
        }
        if event.event_sequence <= self.last_applied_event_sequence {
            let event_id = event.event_id;
            let event_sequence = event.event_sequence;
            self.rejected_event_ids.push(event_id.clone());
            return ApplyOutcome::Rejected {
                event_id,
                event_sequence,
                reason: RejectReason::StaleSequence,
            };
        }
        let expected = self.last_applied_event_sequence + 1;
        if event.event_sequence > expected {
            let replay_request = ReplayRequest::between(expected, event.event_sequence);
            let event_id = event.event_id.clone();
            let event_sequence = event.event_sequence;
            self.pending.insert(event_sequence, event);
            self.refresh_pending_sequences();
            self.stream_status = StreamStatus::GapBlocked;
            self.replay_request = Some(replay_request.clone());
            return ApplyOutcome::GapBlocked {
                event_id,
                event_sequence,
                replay_request,
            };
        }

        let outcome = self.consume(event);
        self.drain_pending();
        outcome
    }

    fn consume(&mut self, event: PreviewEvent) -> ApplyOutcome {
        self.last_applied_event_sequence = event.event_sequence;
        self.applied_by_id.insert(
            event.event_id.clone(),
            AppliedEvent {
                sequence: event.event_sequence,
                payload_fingerprint: event.payload_fingerprint.clone(),
            },
        );

        let reason = match event.disposition {
            EventDisposition::Fenced => Some(RejectReason::Fenced),
            EventDisposition::Cancelled => Some(RejectReason::Cancelled),
            EventDisposition::Active if !self.identity_compatible(&event) => {
                Some(RejectReason::IdentityMismatch)
            }
            EventDisposition::Active if !self.promotion_admitted(&event) => {
                Some(RejectReason::PromotionNotAdmitted)
            }
            EventDisposition::Active => None,
        };
        if let Some(reason) = reason {
            self.rejected_event_ids.push(event.event_id.clone());
            return ApplyOutcome::Rejected {
                event_id: event.event_id,
                event_sequence: event.event_sequence,
                reason,
            };
        }

        self.apply_payload(&event);
        self.projection_revision += 1;
        self.projection.projection_revision = self.projection_revision;
        ApplyOutcome::Applied {
            event_id: event.event_id,
            event_sequence: event.event_sequence,
            projection_revision: self.projection_revision,
        }
    }

    fn drain_pending(&mut self) {
        while let Some(event) = self.pending.remove(&(self.last_applied_event_sequence + 1)) {
            self.refresh_pending_sequences();
            let _outcome = self.consume(event);
        }
        if self.pending.is_empty() && self.stream_status == StreamStatus::GapBlocked {
            self.stream_status = StreamStatus::Connected;
            self.replay_request = None;
        }
    }

    fn quarantine(&mut self, event: PreviewEvent, reason: QuarantineReason) -> ApplyOutcome {
        self.quarantined.push(QuarantinedEvent {
            event_id: event.event_id.clone(),
            event_sequence: event.event_sequence,
            reason,
        });
        ApplyOutcome::Quarantined {
            event_id: event.event_id,
            event_sequence: event.event_sequence,
            reason,
        }
    }

    fn refresh_pending_sequences(&mut self) {
        self.pending_event_sequences = self.pending.keys().copied().collect();
    }

    fn identity_compatible(&self, event: &PreviewEvent) -> bool {
        let Some(binding) = &self.active_binding else {
            return true;
        };
        // An absent identity is unknown, and an unknown identity never
        // matches (build spec §69.4). `STREAM_GAP` and `STREAM_RECONNECTED`
        // are frame-transport stream-state events (build spec §71.1) rather
        // than revision-bound preview events, so they may omit the lineage
        // that build spec §71.3 requires of build, install, launch,
        // interaction, observation, validation, and promotion events; any
        // identity they do carry must still match exactly.
        let transport_event = matches!(
            event.event_type,
            PreviewEventType::StreamGap | PreviewEventType::StreamReconnected
        );
        let field_matches = |value: &Option<String>, expected: &str| match value.as_deref() {
            Some(value) => value == expected,
            None => transport_event,
        };
        // A named candidate must be the active one: a late event for an older
        // candidate is historical and cannot replace the active preview
        // (build spec §71.3). An event that names no candidate is filtered by
        // the revision identities below.
        let candidate_matches = event
            .candidate_preview_revision_id
            .as_deref()
            .is_none_or(|candidate| candidate == binding.preview_revision_id);
        candidate_matches
            && field_matches(&event.project_revision_id, &binding.project_revision_id)
            && field_matches(&event.artifact_fingerprint, &binding.artifact_fingerprint)
            && field_matches(&event.device_id, &binding.device_id)
            && field_matches(
                &event.device_state_fingerprint,
                &binding.device_state_fingerprint,
            )
            && field_matches(
                &event.application_state_fingerprint,
                &binding.application_state_fingerprint,
            )
    }

    /// Whether a `PREVIEW_PROMOTED` event names a revision the promotion gate
    /// admitted. Every other event type is unaffected.
    fn promotion_admitted(&self, event: &PreviewEvent) -> bool {
        if event.event_type != PreviewEventType::PreviewPromoted {
            return true;
        }
        event
            .candidate_preview_revision_id
            .as_deref()
            .is_some_and(|candidate| {
                self.admitted_promotions.contains_key(candidate)
                    // A revision already promoted is historical: a second
                    // promotion event cannot rewrite the active preview.
                    && self.last_known_good_preview_revision_id.as_deref() != Some(candidate)
            })
    }

    fn apply_payload(&mut self, event: &PreviewEvent) {
        let token = event.event_type.as_str();
        match event.event_type {
            PreviewEventType::StreamGap => {
                self.stream_status = StreamStatus::StaleStream;
                self.invalidate_truth_and_evidence();
                self.projection.display_state = Some(token.to_owned());
            }
            PreviewEventType::StreamReconnected => {
                // Reconnect restores `CONNECTED` only once event continuity
                // holds (build spec §71.3): while events remain buffered
                // behind a gap, the panel stays `GAP_BLOCKED` and keeps
                // requesting replay instead of presenting the stream as live.
                self.stream_status = if self.pending.is_empty() {
                    StreamStatus::Connected
                } else {
                    StreamStatus::GapBlocked
                };
                self.projection.display_state = Some(token.to_owned());
            }
            PreviewEventType::PreviewInvalidated => {
                self.stream_status = StreamStatus::StaleStream;
                self.invalidate_truth_and_evidence();
                self.projection.promotion_state = Some(token.to_owned());
            }
            PreviewEventType::PreviewPromoted => {
                // `consume` already rejected any promotion the gate did not
                // admit; the guard keeps this mutation gate-only even if a
                // future caller reaches the payload directly (TA §73.5.1).
                if let Some(candidate) = &event.candidate_preview_revision_id
                    && let Some(promotion) = self.admitted_promotions.get(candidate)
                {
                    self.active_preview_revision_id = Some(candidate.clone());
                    self.last_known_good_preview_revision_id = Some(candidate.clone());
                    // TA §73.7: the durable last-known-good record keeps the
                    // promoted revision, checkpoint, artifact, emulator
                    // identity, and evidence set.
                    if let Some(binding) = &self.active_binding {
                        self.last_known_good = Some(LastKnownGoodPreview::capture(
                            promotion,
                            binding,
                            event.event_sequence,
                            self.projection_revision,
                        ));
                    }
                }
                self.projection.promotion_state = Some(token.to_owned());
                self.advance_truth(event.event_truth);
            }
            _ => {
                self.advance_truth(event.event_truth);
                self.record_stage(event.event_type, token);
            }
        }
    }

    fn advance_truth(&mut self, next: PreviewLabel) {
        if next == PreviewLabel::Verified {
            return;
        }
        if self.execution_truth.can_advance_to(next) {
            self.execution_truth = next;
        }
    }

    fn invalidate_truth_and_evidence(&mut self) {
        if self
            .execution_truth
            .can_advance_to(PreviewLabel::Invalidated)
        {
            self.execution_truth = PreviewLabel::Invalidated;
        }
        let invalidated: Vec<String> = self.evidence_refs.iter().cloned().collect();
        for evidence_ref in invalidated {
            self.evidence_refs.remove(&evidence_ref);
            self.invalidated_evidence_refs.insert(evidence_ref);
        }
    }

    fn record_stage(&mut self, event_type: PreviewEventType, token: &str) {
        let value = token.to_owned();
        match event_type {
            PreviewEventType::IntentAccepted => self.projection.goal_state = Some(value),
            PreviewEventType::PlanRecorded => self.projection.execution_state = Some(value),
            PreviewEventType::CheckpointCreated | PreviewEventType::SourceRevisionCommitted => {
                self.projection.source_state = Some(value);
            }
            PreviewEventType::BuildRequested | PreviewEventType::BuildObserved => {
                self.build_status = Some(value.clone());
                self.projection.build_state = Some(value);
            }
            PreviewEventType::ArtifactObserved => self.projection.artifact_state = Some(value),
            PreviewEventType::InstallRequested | PreviewEventType::InstallObserved => {
                self.install_status = Some(value.clone());
                self.projection.installation_state = Some(value);
            }
            PreviewEventType::LaunchObserved => {
                self.launch_status = Some(value.clone());
                self.runtime_status = Some(value.clone());
                self.projection.runtime_state = Some(value);
            }
            PreviewEventType::InteractionObserved => {
                self.projection.interaction_state = Some(value);
            }
            PreviewEventType::ObservationCaptured => self.projection.evidence_state = Some(value),
            PreviewEventType::ContractValidated | PreviewEventType::ValidationObserved => {
                self.validation_status = Some(value.clone());
                self.projection.validation_state = Some(value);
            }
            PreviewEventType::RecoveryStarted | PreviewEventType::CandidateFailed => {
                self.projection.recovery_state = Some(value);
            }
            PreviewEventType::StreamGap
            | PreviewEventType::StreamReconnected
            | PreviewEventType::PreviewInvalidated
            | PreviewEventType::PreviewPromoted => {}
        }
    }
}
