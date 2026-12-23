//! Volatile frame transport metadata (TA §10.7; `nirman-schemas.md` §2.137).
//!
//! [`FrameStamp`] exists per delivered frame and transport generation only. It
//! is never persisted as durable product state or evidence, and is superseded
//! by each new frame and by transport-generation rollover. The type therefore
//! carries no serialization, no event sequence, and no durability marker: it is
//! transport metadata that a durable [`crate::PreviewEvent`] may reference, but
//! that can never itself update a [`crate::PreviewProjection`].

/// The identity fields every delivered frame must bind (TA §10.7).
///
/// A frame whose stamp does not bind the currently promoted revision, device,
/// transport generation, and artifact is unbound and must be labelled stale.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FrameBinding {
    /// The project revision the frame was produced from.
    pub project_revision_id: String,
    /// The preview revision the frame belongs to.
    pub preview_revision_id: String,
    /// The built artifact fingerprint.
    pub artifact_fingerprint: String,
    /// The emulator device identity.
    pub device_id: String,
    /// The emulator session identity.
    pub emulator_session_id: String,
    /// The fingerprint of the observed device state.
    pub device_state_fingerprint: String,
    /// The fingerprint of the observed application state.
    pub application_state_fingerprint: String,
    /// The runtime observation this frame supports.
    pub runtime_observation_id: String,
    /// The render transport generation.
    pub render_transport_generation: u64,
    /// The interaction identity when the frame answers an input, else `None`.
    pub interaction_causality_id: Option<String>,
}

/// Volatile metadata stamped onto one delivered emulator frame.
///
/// Canonical field list: `nirman-schemas.md` §2.137 (`FrameStamp`), owned by
/// TA §10.7. Fields use the schema's camel-case names in snake case.
///
/// This record is transport metadata, never durable state: it is not stored in
/// the event log, is not replayed, and cannot independently update a preview
/// projection or promote a preview.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FrameStamp {
    /// Monotonic sequence of the frame on its transport.
    pub frame_sequence: u64,
    /// Wall-clock capture time in milliseconds since the Unix epoch.
    pub captured_at: u64,
    /// Monotonic clock reading at capture, in milliseconds.
    pub monotonic_timestamp: u64,
    /// The emulator device identity.
    pub device_id: String,
    /// The emulator session identity.
    pub emulator_session_id: String,
    /// The runtime session identity.
    pub runtime_session_id: String,
    /// The render transport generation that produced the frame.
    pub render_transport_generation: u64,
    /// The preview revision the frame belongs to.
    pub preview_revision_id: String,
    /// The project revision the frame was produced from.
    pub project_revision_id: String,
    /// The built artifact fingerprint.
    pub artifact_fingerprint: String,
    /// The fingerprint of the observed device state.
    pub device_state_fingerprint: String,
    /// The fingerprint of the observed application state.
    pub application_state_fingerprint: String,
    /// The runtime observation this frame supports.
    pub runtime_observation_id: String,
    /// The interaction identity when the frame answers an input, else `None`.
    pub interaction_causality_id: Option<String>,
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Pixel format of the frame buffer (for example `RGBA8888`).
    pub pixel_format: String,
    /// Generation of the pixel buffer this frame was read from.
    pub pixel_buffer_generation: u64,
}

impl FrameStamp {
    /// The canonical identity fields this stamp does not carry.
    ///
    /// A stamp is complete only when the identity fields of
    /// `nirman-schemas.md` §2.137 are present and the frame dimensions are
    /// positive. A frame without a runtime observation is non-authoritative
    /// (build spec §69.4.1), and a stamp without a revision, artifact, device, or
    /// session cannot bind any surface, so an incomplete stamp is never painted.
    #[must_use]
    pub fn missing_fields(&self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        for (name, value) in [
            ("previewRevisionId", self.preview_revision_id.as_str()),
            ("projectRevisionId", self.project_revision_id.as_str()),
            ("artifactFingerprint", self.artifact_fingerprint.as_str()),
            ("deviceId", self.device_id.as_str()),
            ("emulatorSessionId", self.emulator_session_id.as_str()),
            ("runtimeSessionId", self.runtime_session_id.as_str()),
            ("runtimeObservationId", self.runtime_observation_id.as_str()),
            (
                "deviceStateFingerprint",
                self.device_state_fingerprint.as_str(),
            ),
            (
                "applicationStateFingerprint",
                self.application_state_fingerprint.as_str(),
            ),
            ("pixelFormat", self.pixel_format.as_str()),
        ] {
            if value.trim().is_empty() {
                missing.push(name);
            }
        }
        if self.width == 0 {
            missing.push("width");
        }
        if self.height == 0 {
            missing.push("height");
        }
        missing
    }

    /// Whether every canonical identity field is present.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.missing_fields().is_empty()
    }

    /// Project this stamp's identity fields into a [`FrameBinding`].
    #[must_use]
    pub fn binding(&self) -> FrameBinding {
        FrameBinding {
            project_revision_id: self.project_revision_id.clone(),
            preview_revision_id: self.preview_revision_id.clone(),
            artifact_fingerprint: self.artifact_fingerprint.clone(),
            device_id: self.device_id.clone(),
            emulator_session_id: self.emulator_session_id.clone(),
            device_state_fingerprint: self.device_state_fingerprint.clone(),
            application_state_fingerprint: self.application_state_fingerprint.clone(),
            runtime_observation_id: self.runtime_observation_id.clone(),
            render_transport_generation: self.render_transport_generation,
            interaction_causality_id: self.interaction_causality_id.clone(),
        }
    }

    /// Whether this stamp binds every identity field of `binding`.
    ///
    /// Interaction causality is only required when the binding names an
    /// interaction the frame is expected to answer.
    #[must_use]
    pub fn binds(&self, binding: &FrameBinding) -> bool {
        self.project_revision_id == binding.project_revision_id
            && self.preview_revision_id == binding.preview_revision_id
            && self.artifact_fingerprint == binding.artifact_fingerprint
            && self.device_id == binding.device_id
            && self.emulator_session_id == binding.emulator_session_id
            && self.device_state_fingerprint == binding.device_state_fingerprint
            && self.application_state_fingerprint == binding.application_state_fingerprint
            && self.runtime_observation_id == binding.runtime_observation_id
            && self.render_transport_generation == binding.render_transport_generation
            && match binding.interaction_causality_id.as_deref() {
                Some(expected) => self.interaction_causality_id.as_deref() == Some(expected),
                None => true,
            }
    }
}

#[cfg(test)]
mod tests {
    use super::{FrameBinding, FrameStamp};

    fn bound_stamp() -> FrameStamp {
        FrameStamp {
            frame_sequence: 7,
            project_revision_id: "project-rev-1".to_owned(),
            preview_revision_id: "preview-rev-1".to_owned(),
            artifact_fingerprint: "artifact-1".to_owned(),
            device_id: "emulator-1".to_owned(),
            emulator_session_id: "session-1".to_owned(),
            device_state_fingerprint: "device-state-1".to_owned(),
            application_state_fingerprint: "app-state-1".to_owned(),
            runtime_observation_id: "observation-1".to_owned(),
            render_transport_generation: 3,
            ..FrameStamp::default()
        }
    }

    #[test]
    fn binds_every_identity_field() {
        let stamp = bound_stamp();
        let binding = stamp.binding();
        assert!(stamp.binds(&binding));

        let mut mismatched = binding.clone();
        mismatched.artifact_fingerprint = "artifact-2".to_owned();
        assert!(!stamp.binds(&mismatched));

        let mut generation = binding;
        generation.render_transport_generation = 4;
        assert!(!stamp.binds(&generation));
    }

    #[test]
    fn interaction_is_required_only_when_expected() {
        let stamp = bound_stamp();
        let mut binding = stamp.binding();
        binding.interaction_causality_id = Some("interaction-1".to_owned());
        assert!(!stamp.binds(&binding));

        let answering = FrameStamp {
            interaction_causality_id: Some("interaction-1".to_owned()),
            ..stamp
        };
        assert!(answering.binds(&binding));
    }

    #[test]
    fn binding_is_pure_identity_not_frame_sequence() {
        let stamp = bound_stamp();
        let binding = stamp.binding();
        let later = FrameStamp {
            frame_sequence: 99,
            ..stamp
        };
        assert!(later.binds(&binding));
    }

    #[test]
    fn empty_binding_matches_only_fully_empty_identity() {
        let binding = FrameBinding::default();
        assert!(FrameStamp::default().binds(&binding));
        assert!(!bound_stamp().binds(&binding));
    }
}
