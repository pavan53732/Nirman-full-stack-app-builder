//! The durable launch identity of one application launch (TA §10.7;
//! `nirman-schemas.md` §2.136).

/// Durable identity of one application launch.
///
/// Canonical field list: `nirman-schemas.md` §2.136 (`LaunchSession`), owned by
/// TA §10.7. The record carries no status field of its own: launch state
/// derives from `DeviceTransaction.observationState` and
/// `PreviewRevision.previewAuthorityState`. It is persisted by the storage
/// authority within the launch transaction family, with `started_at` written at
/// launch begin and `committed_at` written when the launch external-effect
/// record commits.
///
/// A `LaunchSession` is invalidated by a newer `preview_revision_id`, by
/// emulator-session or device loss, or by an artifact-fingerprint mismatch. It
/// is never evidence by itself; runtime observations bind to it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchSession {
    /// Identity of this launch session.
    pub launch_session_id: String,
    /// The preview revision this launch belongs to.
    pub preview_revision_id: String,
    /// The project revision this launch belongs to.
    pub project_revision_id: String,
    /// The installed artifact identity.
    pub artifact_id: String,
    /// The installed artifact fingerprint.
    pub artifact_fingerprint: String,
    /// The emulator session identity.
    pub emulator_session_id: String,
    /// The emulator device identity.
    pub device_id: String,
    /// The launched application process identity.
    pub application_process_id: String,
    /// The device session identity.
    pub device_session_id: String,
    /// The external-effect record coordinating this launch.
    pub external_effect_id: String,
    /// Launch begin time in milliseconds since the Unix epoch.
    pub started_at: u64,
    /// Launch commit time in milliseconds since the Unix epoch, written only
    /// when the launch external-effect record commits.
    pub committed_at: Option<u64>,
}

impl LaunchSession {
    /// Whether this launch has committed its external-effect record.
    #[must_use]
    pub fn is_committed(&self) -> bool {
        self.committed_at.is_some()
    }

    /// Whether `other` invalidates this session by naming a newer preview
    /// revision, a different emulator session, a different device, or a
    /// different artifact fingerprint.
    #[must_use]
    pub fn is_invalidated_by(&self, other: &LaunchSession) -> bool {
        self.preview_revision_id != other.preview_revision_id
            || self.emulator_session_id != other.emulator_session_id
            || self.device_id != other.device_id
            || self.artifact_fingerprint != other.artifact_fingerprint
    }
}

#[cfg(test)]
mod tests {
    use super::LaunchSession;

    fn session() -> LaunchSession {
        LaunchSession {
            launch_session_id: "launch-1".to_owned(),
            preview_revision_id: "preview-rev-1".to_owned(),
            project_revision_id: "project-rev-1".to_owned(),
            artifact_id: "artifact-1".to_owned(),
            artifact_fingerprint: "fingerprint-1".to_owned(),
            emulator_session_id: "emulator-session-1".to_owned(),
            device_id: "device-1".to_owned(),
            application_process_id: "process-1".to_owned(),
            device_session_id: "device-session-1".to_owned(),
            external_effect_id: "effect-1".to_owned(),
            started_at: 10,
            committed_at: None,
        }
    }

    #[test]
    fn commit_is_explicit() {
        let mut launch = session();
        assert!(!launch.is_committed());
        launch.committed_at = Some(20);
        assert!(launch.is_committed());
    }

    #[test]
    fn newer_revision_or_session_invalidates() {
        let launch = session();
        let same = launch.clone();
        assert!(!launch.is_invalidated_by(&same));

        let mut newer_revision = launch.clone();
        newer_revision.preview_revision_id = "preview-rev-2".to_owned();
        assert!(launch.is_invalidated_by(&newer_revision));

        let mut lost_emulator = launch.clone();
        lost_emulator.emulator_session_id = "emulator-session-2".to_owned();
        assert!(launch.is_invalidated_by(&lost_emulator));

        let mut new_artifact = launch;
        new_artifact.artifact_fingerprint = "fingerprint-2".to_owned();
        assert!(session().is_invalidated_by(&new_artifact));
    }
}
