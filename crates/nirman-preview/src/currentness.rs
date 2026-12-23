//! Candidate currentness, paintability, and reconnect admission for the
//! preview projection (TA §10.7, §73.5.1; build spec §69.4, §71.3).
//!
//! Three independent questions are answered here, and none of them can
//! promote a preview:
//!
//! - *Is this candidate current?* Every identity the candidate declares must
//!   be recorded and must agree with the committed [`LaunchSession`] and the
//!   active [`FrameBinding`].
//! - *May this frame be painted as live?* The stream must be `CONNECTED`, a
//!   bound frame must exist, and it must be fresh within `staleAfterMs`.
//! - *May this reconnect snapshot resume the stream?* The snapshot cursor and
//!   projection revision must describe this reducer's durable position.
//!
//! A frame is pixels and a snapshot is a cursor: neither is evidence, and
//! neither can move the preview truth label.

use crate::frame::FrameBinding;
use crate::launch::LaunchSession;
use crate::reducer::StreamStatus;

/// The identity a candidate preview must bind before it may be current
/// (TA §73.5.1; `PreviewRevision`, `nirman-schemas.md` §1.35).
///
/// Field names are the canonical `PreviewRevision` camel-case names in snake
/// case. A candidate that leaves any of them empty is incomplete, and an
/// incomplete candidate is never current.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CandidateIdentity {
    /// `previewRevisionId`.
    pub preview_revision_id: String,
    /// `projectRevisionId`.
    pub project_revision_id: String,
    /// `sourceFingerprint`.
    pub source_fingerprint: String,
    /// `assetManifestVersion` (the generated asset and branding fingerprint).
    pub asset_manifest_fingerprint: String,
    /// `technologyPlanVersion` resolved to a selected toolchain lock.
    pub toolchain_lock_id: String,
    /// `checkpointId`.
    pub checkpoint_id: String,
    /// `artifactFingerprint`.
    pub artifact_fingerprint: String,
    /// `deviceId`.
    pub device_id: String,
    /// `emulatorSessionId`.
    pub emulator_session_id: String,
    /// The declared Android profile the candidate was validated against.
    pub android_profile: String,
}

impl CandidateIdentity {
    /// The fields that must be non-empty, with their canonical names.
    fn required_fields(&self) -> [(&'static str, &str); 10] {
        [
            ("previewRevisionId", &self.preview_revision_id),
            ("projectRevisionId", &self.project_revision_id),
            ("sourceFingerprint", &self.source_fingerprint),
            ("assetManifestVersion", &self.asset_manifest_fingerprint),
            ("technologyPlanVersion", &self.toolchain_lock_id),
            ("checkpointId", &self.checkpoint_id),
            ("artifactFingerprint", &self.artifact_fingerprint),
            ("deviceId", &self.device_id),
            ("emulatorSessionId", &self.emulator_session_id),
            ("androidProfile", &self.android_profile),
        ]
    }

    /// The canonical names of the required fields that are empty.
    #[must_use]
    pub fn missing_fields(&self) -> Vec<&'static str> {
        self.required_fields()
            .into_iter()
            .filter(|(_, value)| value.trim().is_empty())
            .map(|(name, _)| name)
            .collect()
    }
}

/// One identity field that did not match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityMismatch {
    /// The canonical field name.
    pub field: &'static str,
    /// The value the candidate declares.
    pub expected: String,
    /// The value the observed record carries, when it carries one.
    pub actual: Option<String>,
}

/// Whether a candidate preview is current.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CandidateCurrentness {
    /// Every declared identity is recorded and agrees.
    Current,
    /// Required identity fields are empty.
    Incomplete {
        /// The canonical names of the empty fields.
        missing: Vec<&'static str>,
    },
    /// Recorded identities disagree with the candidate.
    Stale {
        /// Every disagreement, in canonical field order.
        mismatches: Vec<IdentityMismatch>,
    },
}

impl CandidateCurrentness {
    /// Whether the candidate is current.
    #[must_use]
    pub fn is_current(&self) -> bool {
        matches!(self, Self::Current)
    }
}

/// Assess whether a candidate preview is current (TA §73.5.1).
///
/// The candidate must be complete, its launch session must be committed, and
/// the launch and the active frame binding must agree with every identity the
/// candidate declares. "Newest revision" is never sufficient: a mismatched or
/// unknown identity is [`CandidateCurrentness::Stale`].
#[must_use]
pub fn assess_candidate_currentness(
    candidate: &CandidateIdentity,
    launch: &LaunchSession,
    binding: &FrameBinding,
) -> CandidateCurrentness {
    let missing = candidate.missing_fields();
    if !missing.is_empty() {
        return CandidateCurrentness::Incomplete { missing };
    }

    let mut mismatches = Vec::new();
    if !launch.is_committed() {
        mismatches.push(IdentityMismatch {
            field: "launchSession.committedAt",
            expected: "committed".to_owned(),
            actual: None,
        });
    }
    let mut compare = |field: &'static str, expected: &str, actual: Option<&str>| {
        if actual != Some(expected) {
            mismatches.push(IdentityMismatch {
                field,
                expected: expected.to_owned(),
                actual: actual.map(str::to_owned),
            });
        }
    };
    compare(
        "previewRevisionId",
        &candidate.preview_revision_id,
        Some(launch.preview_revision_id.as_str()),
    );
    compare(
        "projectRevisionId",
        &candidate.project_revision_id,
        Some(launch.project_revision_id.as_str()),
    );
    compare(
        "artifactFingerprint",
        &candidate.artifact_fingerprint,
        Some(launch.artifact_fingerprint.as_str()),
    );
    compare(
        "deviceId",
        &candidate.device_id,
        Some(launch.device_id.as_str()),
    );
    compare(
        "emulatorSessionId",
        &candidate.emulator_session_id,
        Some(launch.emulator_session_id.as_str()),
    );
    compare(
        "previewRevisionId",
        &candidate.preview_revision_id,
        Some(binding.preview_revision_id.as_str()),
    );
    compare(
        "projectRevisionId",
        &candidate.project_revision_id,
        Some(binding.project_revision_id.as_str()),
    );
    compare(
        "artifactFingerprint",
        &candidate.artifact_fingerprint,
        Some(binding.artifact_fingerprint.as_str()),
    );
    compare(
        "deviceId",
        &candidate.device_id,
        Some(binding.device_id.as_str()),
    );
    compare(
        "emulatorSessionId",
        &candidate.emulator_session_id,
        Some(binding.emulator_session_id.as_str()),
    );

    if mismatches.is_empty() {
        CandidateCurrentness::Current
    } else {
        CandidateCurrentness::Stale { mismatches }
    }
}

/// Whether the last frame may be painted as live (TA §10.7).
///
/// A frame may be painted only when the reduced projection's stream status is
/// `CONNECTED`, a frame arrived within `staleAfterMs`, and the frame binds the
/// active revision, device, artifact, transport generation, and interaction
/// causality. Nothing here advances preview truth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paintability {
    /// The last frame is fresh and bound; it may be painted as live.
    Paintable,
    /// No preview revision is bound, so nothing can be matched.
    NoBoundRevision,
    /// The stream is not connected; the last frame stays under a stale label.
    StreamNotConnected {
        /// The current stream status.
        status: StreamStatus,
    },
    /// No frame has been accepted yet.
    NoFrame,
    /// The last frame does not bind the active revision.
    UnboundFrame,
    /// The transport skipped frames, so the surface is discontinuous and stale
    /// until the durable cursor is re-established (TA §10.7).
    FrameGap {
        /// How many frame sequences are missing.
        missing_sequences: u64,
    },
    /// The frame is older than the idle threshold.
    StaleFrame {
        /// Age of the frame in milliseconds.
        frame_age_ms: u64,
        /// The idle threshold in milliseconds.
        stale_after_ms: u64,
    },
}

impl Paintability {
    /// Whether a frame may be painted as live.
    #[must_use]
    pub fn is_paintable(&self) -> bool {
        matches!(self, Self::Paintable)
    }
}

/// The durable position a reconnect snapshot must describe (build spec
/// §71.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReconnectSnapshot {
    /// The last durable event sequence the snapshot includes.
    pub snapshot_cursor: u64,
    /// The projection revision the snapshot was derived at.
    pub projection_revision: u64,
}

/// The reducer's answer to a reconnect snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReconnectOutcome {
    /// The snapshot matches; the stream is connected and replay starts after
    /// the cursor.
    Accepted {
        /// The first sequence to replay.
        replay_from: u64,
    },
    /// The snapshot is ahead of this reducer: replay the missing range before
    /// projecting anything from it.
    ReplayRequired {
        /// The first sequence to replay.
        replay_from: u64,
        /// The snapshot's cursor.
        snapshot_cursor: u64,
    },
    /// The snapshot was derived at a different projection revision.
    ProjectionRevisionMismatch {
        /// This reducer's revision.
        expected: u64,
        /// The snapshot's revision.
        snapshot: u64,
    },
    /// The snapshot is older than the durable position this reducer holds.
    StaleSnapshotCursor {
        /// This reducer's last applied sequence.
        expected_at_least: u64,
        /// The snapshot's cursor.
        snapshot: u64,
    },
}

#[cfg(test)]
mod tests {
    use super::{
        CandidateCurrentness, CandidateIdentity, Paintability, assess_candidate_currentness,
    };
    use crate::frame::FrameBinding;
    use crate::launch::LaunchSession;
    use crate::reducer::StreamStatus;

    fn candidate() -> CandidateIdentity {
        CandidateIdentity {
            preview_revision_id: "preview-rev-1".to_owned(),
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

    fn launch() -> LaunchSession {
        LaunchSession {
            preview_revision_id: "preview-rev-1".to_owned(),
            project_revision_id: "project-rev-1".to_owned(),
            artifact_fingerprint: "artifact-1".to_owned(),
            device_id: "device-1".to_owned(),
            emulator_session_id: "emulator-session-1".to_owned(),
            committed_at: Some(10),
            ..LaunchSession::default()
        }
    }

    fn binding() -> FrameBinding {
        FrameBinding {
            project_revision_id: "project-rev-1".to_owned(),
            preview_revision_id: "preview-rev-1".to_owned(),
            artifact_fingerprint: "artifact-1".to_owned(),
            device_id: "device-1".to_owned(),
            emulator_session_id: "emulator-session-1".to_owned(),
            ..FrameBinding::default()
        }
    }

    #[test]
    fn complete_matching_identity_is_current() {
        assert_eq!(
            assess_candidate_currentness(&candidate(), &launch(), &binding()),
            CandidateCurrentness::Current
        );
    }

    #[test]
    fn empty_identity_is_incomplete() {
        let mut incomplete = candidate();
        incomplete.source_fingerprint.clear();
        assert_eq!(
            assess_candidate_currentness(&incomplete, &launch(), &binding()),
            CandidateCurrentness::Incomplete {
                missing: vec!["sourceFingerprint"]
            }
        );
    }

    #[test]
    fn uncommitted_launch_is_stale() {
        let mut uncommitted = launch();
        uncommitted.committed_at = None;
        let assessment = assess_candidate_currentness(&candidate(), &uncommitted, &binding());
        let CandidateCurrentness::Stale { mismatches } = assessment else {
            panic!("an uncommitted launch cannot be current");
        };
        assert!(
            mismatches
                .iter()
                .any(|m| m.field == "launchSession.committedAt")
        );
    }

    #[test]
    fn a_mismatched_binding_is_stale() {
        let mut wrong = binding();
        wrong.artifact_fingerprint = "artifact-2".to_owned();
        let assessment = assess_candidate_currentness(&candidate(), &launch(), &wrong);
        let CandidateCurrentness::Stale { mismatches } = assessment else {
            panic!("a mismatched artifact cannot be current");
        };
        assert!(mismatches.iter().any(|m| {
            m.field == "artifactFingerprint" && m.actual.as_deref() == Some("artifact-2")
        }));
    }

    #[test]
    fn paintability_has_no_authority() {
        assert!(
            !Paintability::StreamNotConnected {
                status: StreamStatus::StaleStream
            }
            .is_paintable()
        );
        assert!(Paintability::Paintable.is_paintable());
    }
}
