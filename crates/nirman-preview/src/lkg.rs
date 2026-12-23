//! Durable last-known-good preview protection (TA §73.7).
//!
//! Before a candidate preview is installed or promoted, the coordinator stores
//! the active last-known-good `PreviewRevision`, checkpoint, artifact
//! fingerprint, emulator identity, and evidence set. A candidate failure
//! cannot overwrite or delete this record, and a rollback restores it while
//! invalidating candidate evidence by reason.
//!
//! The record is plain durable data: the reducer exposes it for the storage
//! authority to persist and accepts it back on reconnect or UI restart. It is
//! not an authority and it never promotes anything by itself.

use std::collections::BTreeSet;

use nirman_domain::ids::EvidenceId;

use crate::frame::FrameBinding;
use crate::label::PreviewLabel;
use crate::promotion::VerifiedPromotion;

/// The durable record of the last preview that passed the promotion gate
/// (TA §73.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastKnownGoodPreview {
    /// The promoted preview revision.
    pub preview_revision_id: String,
    /// The checkpoint the promoted revision was built from.
    pub checkpoint_id: String,
    /// The promoted artifact fingerprint.
    pub artifact_fingerprint: String,
    /// The emulator device identity.
    pub device_id: String,
    /// The emulator session identity.
    pub emulator_session_id: String,
    /// The evidence set that supported the promotion.
    pub evidence_ids: BTreeSet<EvidenceId>,
    /// The truth label the record was captured with.
    pub truth: PreviewLabel,
    /// The full frame binding of the promoted revision, so a rollback can
    /// restore the exact identity rather than a guess.
    pub binding: FrameBinding,
    /// The durable event sequence that recorded the promotion.
    pub recorded_event_sequence: u64,
    /// The projection revision at capture.
    pub recorded_projection_revision: u64,
}

impl LastKnownGoodPreview {
    /// Capture the record from a gate-admitted promotion and its binding.
    #[must_use]
    pub fn capture(
        promotion: &VerifiedPromotion,
        binding: &FrameBinding,
        recorded_event_sequence: u64,
        recorded_projection_revision: u64,
    ) -> Self {
        Self {
            preview_revision_id: promotion.preview_revision_id().to_owned(),
            checkpoint_id: promotion.checkpoint_id().as_str().to_owned(),
            artifact_fingerprint: binding.artifact_fingerprint.clone(),
            device_id: binding.device_id.clone(),
            emulator_session_id: binding.emulator_session_id.clone(),
            evidence_ids: promotion.evidence_ids().clone(),
            truth: PreviewLabel::Verified,
            binding: binding.clone(),
            recorded_event_sequence,
            recorded_projection_revision,
        }
    }

    /// Whether this record still describes the given preview revision,
    /// checkpoint, and artifact.
    #[must_use]
    pub fn identifies(
        &self,
        preview_revision_id: &str,
        checkpoint_id: &str,
        artifact_fingerprint: &str,
    ) -> bool {
        self.preview_revision_id == preview_revision_id
            && self.checkpoint_id == checkpoint_id
            && self.artifact_fingerprint == artifact_fingerprint
    }

    /// Whether the record's emulator identity agrees with a binding.
    #[must_use]
    pub fn binds(&self, binding: &FrameBinding) -> bool {
        self.preview_revision_id == binding.preview_revision_id
            && self.artifact_fingerprint == binding.artifact_fingerprint
            && self.device_id == binding.device_id
            && self.emulator_session_id == binding.emulator_session_id
    }
}

/// The result of rolling a failed candidate back to the last-known-good
/// preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RollbackOutcome {
    /// The last-known-good preview was restored and candidate evidence was
    /// invalidated by reason.
    Restored {
        /// The restored preview revision.
        preview_revision_id: String,
        /// The candidate evidence invalidated by the rollback.
        invalidated_evidence: BTreeSet<String>,
    },
    /// No last-known-good preview is recorded yet.
    NoLastKnownGood,
    /// The last-known-good preview is already the active one.
    AlreadyActive {
        /// The active preview revision.
        preview_revision_id: String,
    },
}
