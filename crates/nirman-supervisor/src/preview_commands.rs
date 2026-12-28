//! `preview.start`, `preview.stop`, and `preview.promote`: the durable preview
//! session behind the device-domain command family (build spec §76.1, §69.4,
//! §69.8; technical architecture §73.3–§73.7).
//!
//! Every preview command drives one [`PreviewCoordinator`] — the sole service
//! the technical architecture lets sequence a preview — through the TA §73.4
//! state machine, and every mutation is committed as a durable event before the
//! response returns. The coordinator is a value, not a record, so the durable
//! thing this module owns is the *session registry*: for each project and task,
//! the preview revision identity, the launch identity, the pipeline stage, the
//! authority state, the reconnect cursor, and the last-known-good record. A
//! restart rebuilds the coordinator from that record by replaying the
//! coordinator's own legal transitions, so a restored session is never a
//! fabricated one: a stage the state machine cannot reach from the recorded
//! identity is a corrupt record, not a shortcut.
//!
//! Two facts are deliberately not inputs:
//!
//! - *the managed emulator session* is read from the durable device-session
//!   records the device authority writes (TA §73.12), never from the caller.
//!   This build registers no session, so `preview.start` refuses with the typed
//!   capability error of BS §79.1 rather than pretending a preview is running;
//! - *the evidence a promotion rests on* is read from the durable evidence
//!   projection (see `crate::evidence_projection`), never from the caller. The
//!   promotion gate alone decides, and a candidate that is not current against
//!   the committed launch is refused before the gate is asked.

use std::collections::VecDeque;

use nirman_android::build::StdProcessRunner;
use nirman_android::device::{
    AndroidDeviceAdapter, DeviceAdapterConfig, DeviceDescriptor, EmulatorDeviceAdapter, SystemClock,
};
use nirman_control_plane::{Ledger, LedgerError};
use nirman_domain::ids::{CheckpointId, EvidenceId, PreviewId, TaskId};
use nirman_evidence::{
    BuildGateRecord, CommandOrSource, EvidenceCaptureContext, EvidenceProvenance, EvidenceRecord,
    EvidenceResult, EvidenceType, GateStage, ValidationOutcome,
};
use nirman_preview::{
    CandidateCurrentness, CandidateIdentity, CandidatePromotion, FrameBinding, LaunchLifecycle,
    LaunchRefusal, LaunchSession, PreviewAuthorityState, PreviewCoordinator, PreviewLabel,
    PreviewRequest, PreviewStage, PromotionAttempt, PromotionBlockers, PromotionCandidate,
    PromotionEvidenceKind, RequiredEvidenceProfile,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::evidence_projection::{EvidenceProjectionError, evidence_graph, record_evidence};
use crate::orchestration::{
    CoordinationError, now_epoch_seconds, optional_number, optional_text, text, text_list,
};

/// The event a started preview commits (BS §76.1 registry).
pub const PREVIEW_START_EVENT: &str = "event.preview_start";
/// The event a stopped preview commits.
pub const PREVIEW_STOP_EVENT: &str = "event.preview_stop";
/// The event a promotion decision commits.
pub const PREVIEW_PROMOTE_EVENT: &str = "event.preview_promote";
/// The event one observed device-pipeline stage commits.
pub const PREVIEW_OBSERVATION_EVENT: &str = "event.preview_observation";
/// The event the device authority commits when a managed emulator session
/// becomes available (TA §73.12).
pub const DEVICE_SESSION_STARTED_EVENT: &str = "device.session_started";
/// The event the device authority commits when that session ends.
pub const DEVICE_SESSION_ENDED_EVENT: &str = "device.session_ended";
/// The event one displayed preview stage commits its sync evidence in
/// (`PreviewSyncEvidenceRecord`, BS §71.4).
pub const PREVIEW_SYNC_EVIDENCE_EVENT: &str = "event.preview_sync_evidence";

/// A durable managed-emulator session (the `DeviceSession` of TA §73.12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedDeviceSession {
    /// Owning project.
    pub project_id: String,
    /// The emulator device identity.
    pub device_id: String,
    /// The emulator session identity.
    pub emulator_session_id: String,
    /// The Android API level the image runs.
    pub api_level: u32,
    /// Session start, epoch seconds.
    pub started_at: u64,
    /// Session end, epoch seconds, once the session ended.
    pub ended_at: Option<u64>,
}

impl ManagedDeviceSession {
    /// Whether the session is still live at `now`.
    #[must_use]
    pub fn is_live_at(&self, now: u64) -> bool {
        self.ended_at.is_none_or(|ended_at| ended_at > now)
    }
}

/// Record a managed emulator session the device authority opened.
pub fn record_managed_device_session(
    ledger: &Ledger,
    session: &ManagedDeviceSession,
) -> Result<u64, LedgerError> {
    ledger.record_event(
        &session.project_id,
        DEVICE_SESSION_STARTED_EVENT,
        None,
        serde_json::to_value(session).unwrap_or(Value::Null),
    )
}

/// Record that a managed emulator session ended.
///
/// The session identity stays durable; only its liveness changes, so a preview
/// bound to it becomes stale rather than unaccounted for.
pub fn end_managed_device_session(
    ledger: &Ledger,
    project_id: &str,
    emulator_session_id: &str,
    ended_at: u64,
) -> Result<u64, LedgerError> {
    ledger.record_event(
        project_id,
        DEVICE_SESSION_ENDED_EVENT,
        None,
        json!({
            "projectId": project_id,
            "emulatorSessionId": emulator_session_id,
            "endedAt": ended_at,
        }),
    )
}

/// Every managed emulator session the project recorded, in open order.
pub fn managed_device_sessions(
    ledger: &Ledger,
    project_id: &str,
) -> Result<Vec<ManagedDeviceSession>, LedgerError> {
    let mut sessions: Vec<ManagedDeviceSession> = Vec::new();
    for event in ledger.events_after(project_id, 0)? {
        match event.event_type.as_str() {
            DEVICE_SESSION_STARTED_EVENT => {
                if let Ok(session) = serde_json::from_value::<ManagedDeviceSession>(event.payload) {
                    sessions.push(session);
                }
            }
            DEVICE_SESSION_ENDED_EVENT => {
                let Some(emulator_session_id) = event
                    .payload
                    .get("emulatorSessionId")
                    .and_then(Value::as_str)
                else {
                    continue;
                };
                let ended_at = event
                    .payload
                    .get("endedAt")
                    .and_then(Value::as_u64)
                    .unwrap_or(event.recorded_at);
                for session in &mut sessions {
                    if session.emulator_session_id == emulator_session_id
                        && session.ended_at.is_none()
                    {
                        session.ended_at = Some(ended_at);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(sessions)
}

/// The live managed emulator session a preview may target, if one exists.
///
/// A caller that names a device must name the managed one; a session the device
/// authority never recorded cannot be previewed on.
pub fn live_managed_device_session(
    ledger: &Ledger,
    project_id: &str,
    device_id: Option<&str>,
    now: u64,
) -> Result<Option<ManagedDeviceSession>, LedgerError> {
    Ok(managed_device_sessions(ledger, project_id)?
        .into_iter()
        .find(|session| {
            session.is_live_at(now) && device_id.is_none_or(|device| session.device_id == device)
        }))
}

/// The frame binding of one launch, in the transport's identity field order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredBinding {
    /// The project revision the frames were produced from.
    pub project_revision_id: String,
    /// The preview revision the frames belong to.
    pub preview_revision_id: String,
    /// The built artifact fingerprint.
    pub artifact_fingerprint: String,
    /// The emulator device identity.
    pub device_id: String,
    /// The emulator session identity.
    pub emulator_session_id: String,
    /// The observed device state fingerprint.
    pub device_state_fingerprint: String,
    /// The observed application state fingerprint.
    pub application_state_fingerprint: String,
    /// The runtime observation the frames support.
    pub runtime_observation_id: String,
    /// The render transport generation.
    pub render_transport_generation: u64,
    /// The interaction the frame answers, when it answers one.
    pub interaction_causality_id: Option<String>,
}

impl StoredBinding {
    /// The transport binding this record describes.
    #[must_use]
    pub fn to_binding(&self) -> FrameBinding {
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

    /// The durable form of a transport binding.
    #[must_use]
    pub fn from_binding(binding: &FrameBinding) -> Self {
        Self {
            project_revision_id: binding.project_revision_id.clone(),
            preview_revision_id: binding.preview_revision_id.clone(),
            artifact_fingerprint: binding.artifact_fingerprint.clone(),
            device_id: binding.device_id.clone(),
            emulator_session_id: binding.emulator_session_id.clone(),
            device_state_fingerprint: binding.device_state_fingerprint.clone(),
            application_state_fingerprint: binding.application_state_fingerprint.clone(),
            runtime_observation_id: binding.runtime_observation_id.clone(),
            render_transport_generation: binding.render_transport_generation,
            interaction_causality_id: binding.interaction_causality_id.clone(),
        }
    }
}

/// The durable identity of the launch a session is running
/// (`nirman-schemas.md` §2.136).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredLaunch {
    /// `launchSessionId`.
    pub launch_session_id: String,
    /// `previewRevisionId`.
    pub preview_revision_id: String,
    /// `projectRevisionId`.
    pub project_revision_id: String,
    /// `artifactId`.
    pub artifact_id: String,
    /// `artifactFingerprint`.
    pub artifact_fingerprint: String,
    /// `emulatorSessionId`.
    pub emulator_session_id: String,
    /// `deviceId`.
    pub device_id: String,
    /// `applicationProcessId`.
    pub application_process_id: String,
    /// `deviceSessionId`.
    pub device_session_id: String,
    /// `externalEffectId`.
    pub external_effect_id: String,
    /// `startedAt`, epoch milliseconds.
    pub started_at: u64,
    /// `committedAt`, epoch milliseconds, once the launch effect committed.
    pub committed_at: Option<u64>,
    /// The coordinator's launch lifecycle token.
    pub lifecycle: String,
    /// The runtime observation the launch's frames must support.
    pub runtime_observation_id: Option<String>,
    /// The frame binding of this launch.
    pub binding: StoredBinding,
}

impl StoredLaunch {
    /// The canonical launch identity, without its commit.
    #[must_use]
    pub fn to_session(&self) -> LaunchSession {
        LaunchSession {
            launch_session_id: self.launch_session_id.clone(),
            preview_revision_id: self.preview_revision_id.clone(),
            project_revision_id: self.project_revision_id.clone(),
            artifact_id: self.artifact_id.clone(),
            artifact_fingerprint: self.artifact_fingerprint.clone(),
            emulator_session_id: self.emulator_session_id.clone(),
            device_id: self.device_id.clone(),
            application_process_id: self.application_process_id.clone(),
            device_session_id: self.device_session_id.clone(),
            external_effect_id: self.external_effect_id.clone(),
            started_at: self.started_at,
            committed_at: None,
        }
    }

    /// The launch lifecycle token of this record.
    #[must_use]
    pub fn lifecycle(&self) -> Option<LaunchLifecycle> {
        match self.lifecycle.as_str() {
            "STARTING" => Some(LaunchLifecycle::Starting),
            "COMMITTED" => Some(LaunchLifecycle::Committed),
            "STOPPED" => Some(LaunchLifecycle::Stopped),
            _ => None,
        }
    }
}

/// The durable last-known-good preview (technical architecture §73.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredLastKnownGood {
    /// The promoted preview revision.
    pub preview_revision_id: String,
    /// The checkpoint it was built from.
    pub checkpoint_id: String,
    /// The promoted artifact fingerprint.
    pub artifact_fingerprint: String,
    /// The emulator device identity.
    pub device_id: String,
    /// The emulator session identity.
    pub emulator_session_id: String,
    /// The evidence that supported the promotion.
    pub evidence_ids: Vec<String>,
    /// The frame binding of the promoted revision.
    pub binding: StoredBinding,
    /// The durable event sequence that recorded the promotion.
    pub recorded_event_sequence: u64,
    /// The projection revision at capture.
    pub recorded_projection_revision: u64,
}

impl StoredLastKnownGood {
    /// The last-known-good record this identity describes.
    #[must_use]
    pub fn to_last_known_good(&self) -> nirman_preview::LastKnownGoodPreview {
        nirman_preview::LastKnownGoodPreview {
            preview_revision_id: self.preview_revision_id.clone(),
            checkpoint_id: self.checkpoint_id.clone(),
            artifact_fingerprint: self.artifact_fingerprint.clone(),
            device_id: self.device_id.clone(),
            emulator_session_id: self.emulator_session_id.clone(),
            evidence_ids: self
                .evidence_ids
                .iter()
                .map(|id| EvidenceId::new(id.clone()))
                .collect(),
            truth: nirman_preview::PreviewLabel::Verified,
            binding: self.binding.to_binding(),
            recorded_event_sequence: self.recorded_event_sequence,
            recorded_projection_revision: self.recorded_projection_revision,
        }
    }
}

/// The accepted preview request of one session, in the canonical
/// `PreviewRequest` field list (`nirman-schemas.md` §2.63).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredPreviewRequest {
    /// `requestId`.
    pub request_id: String,
    /// `projectId`.
    pub project_id: String,
    /// `taskId`.
    pub task_id: String,
    /// `projectRevisionId`.
    pub project_revision_id: String,
    /// `checkpointId`.
    pub checkpoint_id: String,
    /// The branch the previewed revision belongs to.
    #[serde(default)]
    pub branch_id: String,
    /// `buildIdentity`.
    pub build_identity: String,
    /// `buildVariant`.
    pub build_variant: String,
    /// `sourceFingerprint`.
    pub source_fingerprint: String,
    /// `assetManifestVersion`.
    pub asset_manifest_version: String,
    /// `technologyPlanVersion`.
    pub technology_plan_version: String,
    /// `deviceId`.
    pub device_id: String,
    /// `androidApiLevel`.
    pub android_api_level: u32,
    /// `contractVersion`.
    pub contract_version: String,
    /// `requestedMode`.
    pub requested_mode: String,
    /// `selectedLanguage`.
    pub selected_language: String,
    /// `selectedUiFramework`.
    pub selected_ui_framework: String,
    /// `workspaceRoot`.
    pub workspace_root: String,
    /// `changedPaths`.
    pub changed_paths: Vec<String>,
    /// `requiredEvidenceKinds`.
    pub required_evidence_kinds: Vec<String>,
    /// `policyDecisionId`.
    pub policy_decision_id: String,
    /// `schemaVersion`.
    pub schema_version: u32,
}

impl StoredPreviewRequest {
    /// The coordinator's request record.
    #[must_use]
    pub fn to_request(&self) -> PreviewRequest {
        PreviewRequest {
            android_api_level: self.android_api_level,
            asset_manifest_version: self.asset_manifest_version.clone(),
            build_identity: self.build_identity.clone(),
            build_variant: self.build_variant.clone(),
            changed_paths: self.changed_paths.clone(),
            checkpoint_id: self.checkpoint_id.clone(),
            contract_version: self.contract_version.clone(),
            device_id: self.device_id.clone(),
            policy_decision_id: self.policy_decision_id.clone(),
            project_id: self.project_id.clone(),
            project_revision_id: self.project_revision_id.clone(),
            request_id: self.request_id.clone(),
            requested_mode: self.requested_mode.clone(),
            required_evidence_kinds: self.required_evidence_kinds.clone(),
            schema_version: self.schema_version,
            selected_language: self.selected_language.clone(),
            selected_ui_framework: self.selected_ui_framework.clone(),
            source_fingerprint: self.source_fingerprint.clone(),
            task_id: self.task_id.clone(),
            technology_plan_version: self.technology_plan_version.clone(),
            workspace_root: self.workspace_root.clone(),
        }
    }
}

/// The durable state of one task's preview session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewSessionRecord {
    /// Owning project.
    pub project_id: String,
    /// The task the preview belongs to.
    pub task_id: String,
    /// The preview revision identity.
    pub preview_revision_id: String,
    /// The accepted preview request.
    pub request: StoredPreviewRequest,
    /// The artifact identity the revision was built into.
    pub artifact_id: String,
    /// The artifact fingerprint.
    pub artifact_fingerprint: String,
    /// The declared Android profile the candidate is validated against.
    pub android_profile: String,
    /// The selected toolchain lock.
    pub toolchain_lock_id: String,
    /// The managed device the preview targets.
    pub device_id: String,
    /// The managed emulator session identity.
    pub emulator_session_id: String,
    /// The TA §73.4 pipeline stage token.
    pub stage: String,
    /// The `previewAuthorityState` token of that stage.
    pub authority_state: Option<String>,
    /// The launch identity, once a launch began.
    pub launch: Option<StoredLaunch>,
    /// The transport generation rolled for the current launch.
    pub transport_generation: u64,
    /// The durable reconnect cursor the session holds.
    pub cursor: u64,
    /// The durable last-known-good record, once a promotion passed.
    pub last_known_good: Option<StoredLastKnownGood>,
    /// The reason the revision was invalidated, when it was.
    pub invalidated_reason: Option<String>,
    /// The last update, epoch seconds.
    pub updated_at: u64,
}

impl PreviewSessionRecord {
    /// The candidate identity a promotion is assessed against (TA §73.5.1).
    #[must_use]
    pub fn candidate_identity(&self) -> CandidateIdentity {
        CandidateIdentity {
            preview_revision_id: self.preview_revision_id.clone(),
            project_revision_id: self.request.project_revision_id.clone(),
            source_fingerprint: self.request.source_fingerprint.clone(),
            asset_manifest_fingerprint: self.request.asset_manifest_version.clone(),
            toolchain_lock_id: self.toolchain_lock_id.clone(),
            checkpoint_id: self.request.checkpoint_id.clone(),
            artifact_fingerprint: self.artifact_fingerprint.clone(),
            device_id: self.device_id.clone(),
            emulator_session_id: self.emulator_session_id.clone(),
            android_profile: self.android_profile.clone(),
        }
    }

    /// The promotion candidate this session describes.
    #[must_use]
    pub fn promotion_candidate(&self) -> PromotionCandidate {
        PromotionCandidate::new(
            PreviewId::new(self.preview_revision_id.clone()),
            CheckpointId::new(self.request.checkpoint_id.clone()),
            self.device_id.clone(),
            self.emulator_session_id.clone(),
        )
        .with_project_revision_id(self.request.project_revision_id.clone())
        .with_artifact_fingerprint(self.artifact_fingerprint.clone())
    }

    /// The pipeline stage of this session.
    #[must_use]
    pub fn pipeline_stage(&self) -> Option<PreviewStage> {
        parse_stage(&self.stage)
    }

    /// The preview projection this session contributes to the preview
    /// projection (TA §81.1, `nirman-schemas.md` §1.38).
    ///
    /// Every member is a value the durable record holds or the restored
    /// coordinator reports: nothing is computed for display. The accepted
    /// preview identity is carried flat — the twelve identity fields a
    /// `preview.start` or a `preview.promote` binds, the authority state, and
    /// the truth label — so a projection fed from the committed event can bind
    /// the next command without re-reading the session record.
    #[must_use]
    pub fn view(&self, truth: PreviewLabel) -> Value {
        json!({
            "taskId": self.task_id,
            "previewId": self.preview_revision_id,
            "previewRevisionId": self.preview_revision_id,
            "requestId": self.request.request_id,
            "projectRevisionId": self.request.project_revision_id,
            "checkpointId": self.request.checkpoint_id,
            "sourceFingerprint": self.request.source_fingerprint,
            "assetManifestVersion": self.request.asset_manifest_version,
            "technologyPlanVersion": self.request.technology_plan_version,
            "androidProfile": self.android_profile,
            "buildIdentity": self.request.build_identity,
            "buildVariant": self.request.build_variant,
            "androidApiLevel": self.request.android_api_level,
            "toolchainLockId": self.toolchain_lock_id,
            "artifactId": self.artifact_id,
            "artifactFingerprint": self.artifact_fingerprint,
            "deviceId": self.device_id,
            "emulatorSessionId": self.emulator_session_id,
            "stage": self.stage,
            "previewAuthorityState": self.authority_state,
            "authorityState": self.authority_state,
            "truthLabel": truth_token(truth),
            "launch": self.launch.as_ref().map(|launch| json!({
                "launchSessionId": launch.launch_session_id,
                "lifecycle": launch.lifecycle,
                "committedAt": launch.committed_at,
                "applicationProcessId": launch.application_process_id,
                "runtimeObservationId": launch.runtime_observation_id,
            })),
            "transportGeneration": self.transport_generation,
            "cursor": self.cursor,
            "lastKnownGood": self.last_known_good.as_ref().map(|record| json!({
                "previewRevisionId": record.preview_revision_id,
                "checkpointId": record.checkpoint_id,
                "artifactFingerprint": record.artifact_fingerprint,
                "deviceId": record.device_id,
                "emulatorSessionId": record.emulator_session_id,
                "evidenceIds": record.evidence_ids,
                "recordedEventSequence": record.recorded_event_sequence,
                "recordedProjectionRevision": record.recorded_projection_revision,
            })),
            "lastKnownGoodPreviewRevisionId": self
                .last_known_good
                .as_ref()
                .map(|record| record.preview_revision_id.clone()),
            "evidenceIds": self
                .last_known_good
                .as_ref()
                .map(|record| record.evidence_ids.clone())
                .unwrap_or_default(),
            "invalidatedReason": self.invalidated_reason,
            "updatedAt": self.updated_at,
        })
    }
}

/// The durable session of one task, replayed from its committed events.
pub fn preview_session(
    ledger: &Ledger,
    project_id: &str,
    task_id: &str,
) -> Result<Option<PreviewSessionRecord>, LedgerError> {
    let mut session: Option<PreviewSessionRecord> = None;
    for event in ledger.events_after(project_id, 0)? {
        if !matches!(
            event.event_type.as_str(),
            PREVIEW_START_EVENT
                | PREVIEW_STOP_EVENT
                | PREVIEW_PROMOTE_EVENT
                | PREVIEW_OBSERVATION_EVENT
        ) {
            continue;
        }
        let Some(record) = event.payload.get("session") else {
            continue;
        };
        let Ok(record) = serde_json::from_value::<PreviewSessionRecord>(record.clone()) else {
            continue;
        };
        if record.project_id == project_id && record.task_id == task_id {
            session = Some(record);
        }
    }
    Ok(session)
}

/// A booted local managed emulator a preview session can bind to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvisionedEmulator {
    /// The device identity the device authority records for the session.
    pub device_id: String,
    /// The Android API level of the booted image.
    pub api_level: u32,
}

/// Opens a managed local emulator when `preview.start` finds no live device
/// session and the payload asks for one (`provisionManagedEmulator: true`).
/// Injected so the provisioning path is testable and the default host path
/// keeps its deterministic `NO_MANAGED_EMULATOR` refusal.
pub trait ManagedEmulatorProvisioner {
    /// Ensure the AVD exists and boot it headless, returning its device identity.
    ///
    /// # Errors
    /// The message explains why the emulator could not be provisioned.
    fn provision(
        &mut self,
        project_id: &str,
        api_level: u32,
    ) -> Result<ProvisionedEmulator, String>;
    /// Release a managed emulator this provisioner booted for `project_id`,
    /// returning whether one was actually released.
    fn release(&mut self, project_id: &str) -> bool;
}

/// The default provisioner: provisions nothing, preserving the deterministic
/// `NO_MANAGED_EMULATOR` refusal for hosts without an emulator.
#[derive(Debug, Default)]
pub struct NoManagedEmulatorProvisioner;

impl ManagedEmulatorProvisioner for NoManagedEmulatorProvisioner {
    fn provision(
        &mut self,
        _project_id: &str,
        _api_level: u32,
    ) -> Result<ProvisionedEmulator, String> {
        Err("this host has no managed Android emulator provisioner".to_owned())
    }

    fn release(&mut self, _project_id: &str) -> bool {
        false
    }
}

/// The host provisioner: boots a `ManagedAvd` from the local Android SDK
/// (TA §49.4) and keeps the handle alive for the preview session so the
/// emulator process is owned by the supervisor until `preview.stop`.
#[derive(Debug, Default)]
pub struct LocalManagedAvdProvisioner {
    booted: std::collections::HashMap<String, nirman_android::managed_avd::ManagedAvd>,
}

impl ManagedEmulatorProvisioner for LocalManagedAvdProvisioner {
    fn provision(
        &mut self,
        project_id: &str,
        api_level: u32,
    ) -> Result<ProvisionedEmulator, String> {
        if let Some(existing) = self.booted.get(project_id)
            && let Some(serial) = existing.serial()
        {
            return Ok(ProvisionedEmulator {
                device_id: serial.to_owned(),
                api_level,
            });
        }
        let sdk_root = local_android_sdk_root().ok_or_else(|| {
            "no Android SDK found: set ANDROID_HOME or ANDROID_SDK_ROOT".to_owned()
        })?;
        let profile = nirman_android::managed_avd::AvdProfile::managed(
            format!("android-{api_level}"),
            "google_apis",
            "x86_64",
        );
        let mut avd = nirman_android::managed_avd::ManagedAvd::from_sdk(
            &sdk_root,
            &local_avd_home(),
            profile,
        )
        .map_err(|error| error.to_string())?;
        avd.ensure_avd().map_err(|error| error.to_string())?;
        let serial = avd
            .boot(std::time::Duration::from_secs(300))
            .map_err(|error| error.to_string())?
            .to_owned();
        self.booted.insert(project_id.to_owned(), avd);
        Ok(ProvisionedEmulator {
            device_id: serial,
            api_level,
        })
    }

    fn release(&mut self, project_id: &str) -> bool {
        self.booted.remove(project_id).is_some()
    }
}

fn local_android_sdk_root() -> Option<std::path::PathBuf> {
    ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(std::path::PathBuf::from)
        .find(|path| !path.as_os_str().is_empty() && path.is_dir())
}

fn local_avd_home() -> std::path::PathBuf {
    if let Some(explicit) = std::env::var_os("ANDROID_AVD_HOME") {
        return std::path::PathBuf::from(explicit);
    }
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|home| std::path::PathBuf::from(home).join(".android").join("avd"))
        .unwrap_or_else(|| std::path::PathBuf::from(".android").join("avd"))
}

fn local_managed_avd_registry() -> &'static std::sync::Mutex<LocalManagedAvdProvisioner> {
    static REGISTRY: std::sync::OnceLock<std::sync::Mutex<LocalManagedAvdProvisioner>> =
        std::sync::OnceLock::new();
    REGISTRY.get_or_init(|| std::sync::Mutex::new(LocalManagedAvdProvisioner::default()))
}

/// Serve `preview.start` (BS §76.1, TA §73.3).
pub fn start(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
) -> Result<Value, CoordinationError> {
    let mut registry = local_managed_avd_registry()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    start_at_with(
        ledger,
        project_id,
        payload,
        now_epoch_seconds(),
        &mut *registry,
    )
}

/// Serve `preview.start` at `now` (epoch seconds) without provisioning.
pub fn start_at(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
    now: u64,
) -> Result<Value, CoordinationError> {
    start_at_with(
        ledger,
        project_id,
        payload,
        now,
        &mut NoManagedEmulatorProvisioner,
    )
}

/// Serve `preview.start` at `now` with an explicit emulator provisioner.
pub fn start_at_with<P: ManagedEmulatorProvisioner>(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
    now: u64,
    provisioner: &mut P,
) -> Result<Value, CoordinationError> {
    let task_id = text(payload, "taskId")?.to_owned();
    let preview_revision_id = text(payload, "previewRevisionId")?.to_owned();
    let request_id = text(payload, "requestId")?.to_owned();
    let project_revision_id = text(payload, "projectRevisionId")?.to_owned();
    let checkpoint_id = text(payload, "checkpointId")?.to_owned();
    let source_fingerprint = text(payload, "sourceFingerprint")?.to_owned();
    let asset_manifest_version = text(payload, "assetManifestVersion")?.to_owned();
    let technology_plan_version = text(payload, "technologyPlanVersion")?.to_owned();
    let android_profile = text(payload, "androidProfile")?.to_owned();
    let artifact_id = text(payload, "artifactId")?.to_owned();
    let artifact_fingerprint = text(payload, "artifactFingerprint")?.to_owned();
    let build_identity = text(payload, "buildIdentity")?.to_owned();
    // The previewed artifact is built inside and served from an authorized
    // workspace. A missing workspace is refused rather than substituted with a
    // temporary directory the workspace authority never approved (BS §71.0).
    let workspace_root = text(payload, "workspaceRoot")?.to_owned();
    if workspace_root.trim().is_empty() {
        return Err(CoordinationError::Conflict {
            code: "WORKSPACE_REQUIRED",
            message: format!(
                "preview.start for task '{task_id}' requires the authorized workspaceRoot"
            ),
        });
    }

    if let Some(existing) = preview_session(ledger, project_id, &task_id)?
        && !restartable(existing.pipeline_stage())
    {
        return Err(CoordinationError::Conflict {
            code: "PREVIEW_ALREADY_ACTIVE",
            message: format!(
                "task '{task_id}' already has preview '{}' at {}, so a second preview cannot start on it",
                existing.preview_revision_id, existing.stage
            ),
        });
    }

    // The preview targets the managed emulator the device authority recorded.
    // With no such session this host cannot run a preview, and a false success
    // would present a preview that does not exist (BS §79.1).
    let device_id = optional_text(payload, "deviceId");
    let mut session = live_managed_device_session(ledger, project_id, device_id, now)?;
    let wants_provision = payload
        .get("provisionManagedEmulator")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if session.is_none() && wants_provision {
        let api_level: u32 = optional_number(payload, "androidApiLevel")
            .unwrap_or(34)
            .try_into()
            .unwrap_or(34);
        let provisioned = provisioner
            .provision(project_id, api_level)
            .map_err(|message| CoordinationError::Capability {
                code: "MANAGED_EMULATOR_UNAVAILABLE",
                message: format!(
                    "the managed Android emulator could not be provisioned: {message}"
                ),
            })?;
        let record_session = ManagedDeviceSession {
            project_id: project_id.to_owned(),
            emulator_session_id: format!("managed-emulator-{}-{now}", provisioned.device_id),
            device_id: provisioned.device_id,
            api_level: provisioned.api_level,
            started_at: now,
            ended_at: None,
        };
        record_managed_device_session(ledger, &record_session)
            .map_err(CoordinationError::Ledger)?;
        session = Some(record_session);
    }
    let session = session.ok_or_else(|| CoordinationError::Capability {
        code: "NO_MANAGED_EMULATOR",
        message: match device_id {
            Some(device) => format!(
                "the host has no live managed Android emulator session for device '{device}'"
            ),
            None => "the host has no live managed Android emulator session".to_owned(),
        },
    })?;
    if session.emulator_session_id.trim().is_empty() {
        return Err(CoordinationError::Capability {
            code: "NO_MANAGED_EMULATOR",
            message: "the recorded managed emulator session has no session identity".to_owned(),
        });
    }

    let request = StoredPreviewRequest {
        request_id: request_id.clone(),
        project_id: project_id.to_owned(),
        task_id: task_id.clone(),
        project_revision_id,
        checkpoint_id,
        // An absent branchId stays absent (empty): the request names no branch,
        // so no default branch is asserted on its behalf (BS §71.1).
        branch_id: optional_text(payload, "branchId")
            .unwrap_or_default()
            .to_owned(),
        build_identity,
        build_variant: optional_text(payload, "buildVariant")
            .unwrap_or("debug")
            .to_owned(),
        source_fingerprint,
        asset_manifest_version,
        technology_plan_version: technology_plan_version.clone(),
        device_id: session.device_id.clone(),
        android_api_level: optional_number(payload, "androidApiLevel")
            .unwrap_or(u64::from(session.api_level))
            .try_into()
            .unwrap_or(session.api_level),
        contract_version: optional_text(payload, "contractVersion")
            .unwrap_or("1")
            .to_owned(),
        requested_mode: optional_text(payload, "requestedMode")
            .unwrap_or("INTERACTIVE")
            .to_owned(),
        selected_language: optional_text(payload, "selectedLanguage")
            .unwrap_or("KOTLIN")
            .to_owned(),
        selected_ui_framework: optional_text(payload, "selectedUiFramework")
            .unwrap_or("COMPOSE")
            .to_owned(),
        workspace_root: workspace_root.clone(),
        changed_paths: text_list(payload, "changedPaths"),
        required_evidence_kinds: text_list(payload, "requiredEvidenceKinds"),
        policy_decision_id: optional_text(payload, "policyDecisionId")
            .unwrap_or("")
            .to_owned(),
        schema_version: optional_number(payload, "schemaVersion")
            .unwrap_or(1)
            .try_into()
            .unwrap_or(1),
    };

    let mut coordinator = PreviewCoordinator::new(project_id, &task_id);
    coordinator.start_revision(request.to_request());
    let mut record = PreviewSessionRecord {
        project_id: project_id.to_owned(),
        task_id: task_id.clone(),
        preview_revision_id: preview_revision_id.clone(),
        request,
        artifact_id,
        artifact_fingerprint,
        android_profile,
        toolchain_lock_id: technology_plan_version,
        device_id: session.device_id.clone(),
        emulator_session_id: session.emulator_session_id.clone(),
        stage: PreviewStage::RequestAuthorized.as_str().to_owned(),
        authority_state: coordinator.authority_state().map(state_token),
        launch: None,
        transport_generation: 0,
        cursor: coordinator.reconnect_cursor(),
        last_known_good: None,
        invalidated_reason: None,
        updated_at: now,
    };
    let start_sequence = commit(
        ledger,
        &record,
        PREVIEW_START_EVENT,
        coordinator.execution_truth(),
        now,
    )?;
    record_sync_evidence(
        ledger,
        &record,
        coordinator.execution_truth(),
        start_sequence,
        now,
        Vec::new(),
        Vec::new(),
    )?;

    if let (Some(apk_path), Some(package_id), Some(activity), Some(adb_path)) = (
        optional_text(payload, "apkPath"),
        optional_text(payload, "packageId"),
        optional_text(payload, "activity"),
        optional_text(payload, "adbPath"),
    ) {
        let workspace_dir = std::path::PathBuf::from(&workspace_root);
        let adapter_record = nirman_android::device::AndroidDeviceAdapterRecord::emulator(
            "nirman-emulator-adapter",
            "1.0.0",
        );
        let config = DeviceAdapterConfig::new(
            adapter_record,
            std::path::PathBuf::from(adb_path),
            workspace_dir,
            format!("api-{}", session.api_level),
            record.toolchain_lock_id.clone(),
            package_id,
        )
        .map_err(|error| CoordinationError::Conflict {
            code: "DEVICE_ADAPTER_CONFIG_INVALID",
            message: format!("invalid device adapter config: {error}"),
        })?;
        let mut adapter =
            EmulatorDeviceAdapter::new(StdProcessRunner, Box::new(SystemClock), config);
        let descriptor = DeviceDescriptor {
            device_id: session.device_id.clone(),
            kind: nirman_android::device::DeviceKind::Emulator,
            api_level: Some(session.api_level),
            abi_family: Some(nirman_android::device::AbiFamily::X86_64),
            form_factor: "phone".to_owned(),
        };
        record = execute_device_pipeline_with(
            ledger,
            project_id,
            &task_id,
            &preview_revision_id,
            &mut adapter,
            descriptor,
            apk_path,
            package_id,
            activity,
            now,
        )?;
    }

    let truth = restore(&record)?.execution_truth();
    Ok(json!({ "preview": record.view(truth) }))
}

/// Serve `preview.stop` (BS §76.1, §69.5).
pub fn stop(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
) -> Result<Value, CoordinationError> {
    let mut registry = local_managed_avd_registry()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    stop_at_with(
        ledger,
        project_id,
        payload,
        now_epoch_seconds(),
        &mut *registry,
    )
}

/// Serve `preview.stop` at `now` (epoch seconds) without releasing emulators.
pub fn stop_at(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
    now: u64,
) -> Result<Value, CoordinationError> {
    stop_at_with(
        ledger,
        project_id,
        payload,
        now,
        &mut NoManagedEmulatorProvisioner,
    )
}

/// Serve `preview.stop` at `now` with an explicit emulator provisioner.
pub fn stop_at_with<P: ManagedEmulatorProvisioner>(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
    now: u64,
    provisioner: &mut P,
) -> Result<Value, CoordinationError> {
    let task_id = text(payload, "taskId")?.to_owned();
    let mut record = preview_session(ledger, project_id, &task_id)?.ok_or_else(|| {
        CoordinationError::Conflict {
            code: "NO_PREVIEW_SESSION",
            message: format!("task '{task_id}' has no preview session to stop"),
        }
    })?;
    if let Some(named) = optional_text(payload, "previewRevisionId")
        && named != record.preview_revision_id
    {
        return Err(CoordinationError::Conflict {
            code: "PREVIEW_REVISION_CHANGED",
            message: format!(
                "task '{task_id}' is previewing '{}', not '{named}'",
                record.preview_revision_id
            ),
        });
    }
    let launch = record
        .launch
        .clone()
        .ok_or_else(|| CoordinationError::Conflict {
            code: "PREVIEW_NOT_LAUNCHED",
            message: format!(
                "preview '{}' has not launched, so there is nothing to stop",
                record.preview_revision_id
            ),
        })?;
    if launch.lifecycle() == Some(LaunchLifecycle::Stopped) {
        return Err(CoordinationError::Conflict {
            code: "PREVIEW_ALREADY_STOPPED",
            message: format!(
                "the launch of preview '{}' is already stopped",
                record.preview_revision_id
            ),
        });
    }

    let mut coordinator = restore(&record)?;
    let stopped = coordinator.stop_launch().map_err(launch_refusal)?;
    record.stage = stage_token(coordinator.stage()).to_owned();
    record.authority_state = coordinator.authority_state().map(state_token);
    record.cursor = coordinator.reconnect_cursor();
    record.updated_at = now;
    if let Some(stored) = record.launch.as_mut() {
        stored.lifecycle = launch_token(LaunchLifecycle::Stopped).to_owned();
        stored.application_process_id = stopped.application_process_id.clone();
    }
    commit(
        ledger,
        &record,
        PREVIEW_STOP_EVENT,
        coordinator.execution_truth(),
        now,
    )?;
    if provisioner.release(project_id) {
        end_managed_device_session(ledger, project_id, &record.emulator_session_id, now)
            .map_err(CoordinationError::Ledger)?;
    }
    Ok(json!({
        "preview": record.view(coordinator.execution_truth()),
        "stoppedLaunchSessionId": stopped.launch_session_id,
    }))
}

/// Serve `preview.promote` (BS §76.1, TA §73.5.1).
pub fn promote(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
) -> Result<Value, CoordinationError> {
    promote_at(ledger, project_id, payload, now_epoch_seconds())
}

/// Serve `preview.promote` at `now` (epoch seconds).
pub fn promote_at(
    ledger: &Ledger,
    project_id: &str,
    payload: &Value,
    now: u64,
) -> Result<Value, CoordinationError> {
    let task_id = text(payload, "taskId")?.to_owned();
    let preview_revision_id = text(payload, "previewRevisionId")?.to_owned();
    let mut record = preview_session(ledger, project_id, &task_id)?.ok_or_else(|| {
        CoordinationError::Conflict {
            code: "NO_PREVIEW_SESSION",
            message: format!("task '{task_id}' has no preview session to promote"),
        }
    })?;
    if record.preview_revision_id != preview_revision_id {
        return Err(CoordinationError::Conflict {
            code: "PREVIEW_REVISION_CHANGED",
            message: format!(
                "task '{task_id}' is previewing '{}', not '{preview_revision_id}'",
                record.preview_revision_id
            ),
        });
    }
    if record.pipeline_stage() != Some(PreviewStage::Validating) {
        return Err(CoordinationError::Conflict {
            code: "PREVIEW_NOT_VALIDATING",
            message: format!(
                "preview '{}' is at {}, so a candidate cannot be offered to the promotion gate",
                record.preview_revision_id, record.stage
            ),
        });
    }

    let mut coordinator = restore(&record)?;
    let identity = record.candidate_identity();
    let candidate = record.promotion_candidate();
    let profile = required_evidence(payload)?;
    let blockers = PromotionBlockers::default();
    let graph = evidence_graph(ledger, project_id).map_err(|error| match error {
        EvidenceProjectionError::Ledger(error) => CoordinationError::Ledger(error),
        EvidenceProjectionError::Corrupt { sequence, detail } => CoordinationError::Conflict {
            code: "EVIDENCE_PROJECTION_CORRUPT",
            message: format!("evidence event {sequence} cannot be restored: {detail}"),
        },
    })?;
    let attempt = coordinator.promote(
        CandidatePromotion {
            candidate: &candidate,
            identity: &identity,
            profile: &profile,
            blockers: &blockers,
        },
        &graph,
    );
    match attempt {
        PromotionAttempt::Admitted {
            promotion,
            last_known_good,
        } => {
            record.stage = stage_token(coordinator.stage()).to_owned();
            record.authority_state = coordinator.authority_state().map(state_token);
            record.cursor = coordinator.reconnect_cursor();
            record.updated_at = now;
            let sequence = ledger.projection_revision(project_id)?.saturating_add(1);
            record.last_known_good = Some(StoredLastKnownGood {
                preview_revision_id: last_known_good.preview_revision_id.clone(),
                checkpoint_id: last_known_good.checkpoint_id.clone(),
                artifact_fingerprint: last_known_good.artifact_fingerprint.clone(),
                device_id: last_known_good.device_id.clone(),
                emulator_session_id: last_known_good.emulator_session_id.clone(),
                evidence_ids: last_known_good
                    .evidence_ids
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect(),
                binding: StoredBinding::from_binding(&last_known_good.binding),
                recorded_event_sequence: sequence,
                recorded_projection_revision: ledger.projection_revision(project_id)?,
            });
            let sequence = commit(
                ledger,
                &record,
                PREVIEW_PROMOTE_EVENT,
                coordinator.execution_truth(),
                now,
            )?;
            if let Some(good) = record.last_known_good.as_mut() {
                good.recorded_event_sequence = sequence;
            }
            record_sync_evidence(
                ledger,
                &record,
                coordinator.execution_truth(),
                sequence,
                now,
                Vec::new(),
                Vec::new(),
            )?;
            Ok(json!({
                "preview": record.view(coordinator.execution_truth()),
                "decision": {
                    "outcome": "PASS",
                    "evidenceIds": last_known_good.evidence_ids
                        .iter()
                        .map(|id| id.as_str().to_owned())
                        .collect::<Vec<_>>(),
                    "lastKnownGood": record.last_known_good.as_ref().map(|good| json!({
                        "previewRevisionId": good.preview_revision_id,
                        "checkpointId": good.checkpoint_id,
                        "artifactFingerprint": good.artifact_fingerprint,
                        "deviceId": good.device_id,
                        "emulatorSessionId": good.emulator_session_id,
                        "recordedEventSequence": good.recorded_event_sequence,
                    })),
                    "promotion": {
                        "previewRevisionId": promotion.preview_revision_id(),
                        "checkpointId": promotion.checkpoint_id().as_str(),
                        "deviceId": promotion.device_id(),
                        "emulatorSessionId": promotion.emulator_session_id(),
                    },
                },
            }))
        }
        PromotionAttempt::StageRefused { stage } => Err(CoordinationError::Conflict {
            code: "PREVIEW_NOT_VALIDATING",
            message: format!(
                "preview '{}' is at {}, so the gate is not offered a candidate",
                record.preview_revision_id,
                stage.as_str()
            ),
        }),
        PromotionAttempt::CandidateNotCurrent { currentness } => Err(CoordinationError::Conflict {
            code: "CANDIDATE_NOT_CURRENT",
            message: format!(
                "preview '{}' is not current against its committed launch: {}",
                record.preview_revision_id,
                currentness_summary(&currentness)
            ),
        }),
        PromotionAttempt::NotActiveRevision {
            preview_revision_id,
        } => Err(CoordinationError::Conflict {
            code: "NOT_ACTIVE_REVISION",
            message: format!("'{preview_revision_id}' is not the active preview revision"),
        }),
        PromotionAttempt::GateRefused(decision) => Err(CoordinationError::Conflict {
            code: decision.as_str(),
            message: format!(
                "the promotion gate refused preview '{}': {decision:?}",
                record.preview_revision_id
            ),
        }),
    }
}

/// Drive an authorized preview session through `AndroidDeviceAdapter`
/// (`acquire` -> `wait_ready` -> `install` -> `launch`), recording bound
/// `EvidenceRecord`s, `BuildGateRecord`s, and `PreviewStage::RunningObserved`.
#[allow(clippy::too_many_arguments)]
pub fn execute_device_pipeline_with<A: AndroidDeviceAdapter>(
    ledger: &Ledger,
    project_id: &str,
    task_id: &str,
    preview_revision_id: &str,
    adapter: &mut A,
    descriptor: DeviceDescriptor,
    apk_path: &str,
    package_id: &str,
    activity: &str,
    now: u64,
) -> Result<PreviewSessionRecord, CoordinationError> {
    let current = preview_session(ledger, project_id, task_id)?.ok_or_else(|| {
        CoordinationError::Conflict {
            code: "NO_PREVIEW_SESSION",
            message: format!("task '{task_id}' has no preview session"),
        }
    })?;
    if current.preview_revision_id != preview_revision_id {
        return Err(CoordinationError::Conflict {
            code: "PREVIEW_REVISION_CHANGED",
            message: format!(
                "task '{task_id}' is previewing '{}', not '{preview_revision_id}'",
                current.preview_revision_id
            ),
        });
    }
    let session = live_managed_device_session(ledger, project_id, Some(&current.device_id), now)?
        .ok_or_else(|| CoordinationError::Capability {
        code: "DEVICE_SESSION_LOST",
        message: format!(
            "managed emulator session '{}' is no longer live",
            current.emulator_session_id
        ),
    })?;
    if session.emulator_session_id != current.emulator_session_id {
        return Err(CoordinationError::Capability {
            code: "DEVICE_SESSION_CHANGED",
            message: format!(
                "live session '{}' does not match preview session '{}'",
                session.emulator_session_id, current.emulator_session_id
            ),
        });
    }

    if let Err(error) = adapter.acquire(descriptor) {
        let reason = format!("device acquisition failed: {error}");
        return Err(device_step_failure(
            ledger,
            project_id,
            task_id,
            &current.emulator_session_id,
            "DEVICE_ACQUISITION_FAILED",
            reason,
            now,
        ));
    }
    if let Err(error) = adapter.wait_ready(30_000) {
        let reason = format!("device did not become ready: {error}");
        return Err(device_step_failure(
            ledger,
            project_id,
            task_id,
            &current.emulator_session_id,
            "DEVICE_NOT_READY",
            reason,
            now,
        ));
    }

    let install = match adapter.install(apk_path) {
        Ok(install) => install,
        Err(error) => {
            let reason = format!("apk install failed: {error}");
            return Err(device_step_failure(
                ledger,
                project_id,
                task_id,
                &current.emulator_session_id,
                "DEVICE_INSTALL_FAILED",
                reason,
                now,
            ));
        }
    };
    let install_obs = adapter.observation().clone();
    let install_mint = ledger.projection_revision(project_id)?;
    let install_evidence_id = format!("evidence-install-{task_id}-{install_mint}");
    let mut install_evidence = EvidenceRecord::from_observation(
        EvidenceId::new(install_evidence_id.clone()),
        TaskId::new(task_id),
        task_id,
        EvidenceType::DeviceResult,
        CommandOrSource::command(format!("adb install {apk_path}")),
        if install.installed {
            EvidenceResult::Passed
        } else {
            EvidenceResult::Failed
        },
        EvidenceCaptureContext::new(
            format!("device.install:{now}"),
            format!("preview.install:{preview_revision_id}"),
            current.emulator_session_id.clone(),
            current.request.project_revision_id.clone(),
            "nirman-preview-device-1",
            current.artifact_fingerprint.clone(),
        ),
    )
    .map_err(|error| CoordinationError::Conflict {
        code: "EVIDENCE_CAPTURE_REFUSED",
        message: error.to_string(),
    })?;
    install_evidence.environment_identity_id = Some(current.device_id.clone());
    install_evidence.captured_at = install.install_timestamp;
    record_evidence(
        ledger,
        project_id,
        &install_evidence,
        EvidenceProvenance::Observed,
    )
    .map_err(|error| CoordinationError::Conflict {
        code: "EVIDENCE_RECORD_FAILED",
        message: error.to_string(),
    })?;
    let install_gate_mint = ledger.projection_revision(project_id)?;
    ledger.record_build_gate(
        project_id,
        task_id,
        &BuildGateRecord {
            gate_id: format!("gate-install-{task_id}-{install_gate_mint}"),
            stage: GateStage::Install,
            platform: "android".to_owned(),
            environment_id: current.device_id.clone(),
            revision: current.request.project_revision_id.clone(),
            command_or_operation_ref: format!("adb install {apk_path}"),
            evidence_ids: vec![install_evidence.evidence_id.clone()],
            result: if install.installed {
                ValidationOutcome::Verified
            } else {
                ValidationOutcome::Failed
            },
            recorded_at: install.install_timestamp.max(1),
        },
    )?;

    if current.pipeline_stage() == Some(PreviewStage::RequestAuthorized) {
        record_device_observation(
            ledger,
            project_id,
            task_id,
            &DeviceObservation::BuildObserved,
            now,
        )?;
    }
    let launch_mint = ledger.projection_revision(project_id)?;
    let after_install = record_device_observation(
        ledger,
        project_id,
        task_id,
        &DeviceObservation::InstallObserved {
            launch_session_id: format!("launch-{task_id}-{launch_mint}"),
            external_effect_id: format!("effect-install-{task_id}-{launch_mint}"),
            runtime_observation_id: install_obs.runtime_session_id,
            device_state_fingerprint: install_obs.application_state_fingerprint,
        },
        now,
    )?;

    let launch = match adapter.launch(package_id, activity) {
        Ok(launch) => launch,
        Err(error) => {
            let reason = format!("app launch failed: {error}");
            return Err(device_step_failure(
                ledger,
                project_id,
                task_id,
                &after_install.emulator_session_id,
                "DEVICE_LAUNCH_FAILED",
                reason,
                now,
            ));
        }
    };
    let launch_obs = adapter.observation().clone();
    let launch_mint = ledger.projection_revision(project_id)?;
    let launch_evidence_id = format!("evidence-launch-{task_id}-{launch_mint}");
    let mut launch_evidence = EvidenceRecord::from_observation(
        EvidenceId::new(launch_evidence_id.clone()),
        TaskId::new(task_id),
        task_id,
        EvidenceType::DeviceResult,
        CommandOrSource::command(format!("adb shell am start -n {package_id}/{activity}")),
        if launch.launched {
            EvidenceResult::Passed
        } else {
            EvidenceResult::Failed
        },
        EvidenceCaptureContext::new(
            format!("device.launch:{now}"),
            format!("preview.launch:{preview_revision_id}"),
            after_install.emulator_session_id.clone(),
            after_install.request.project_revision_id.clone(),
            "nirman-preview-device-1",
            after_install.artifact_fingerprint.clone(),
        ),
    )
    .map_err(|error| CoordinationError::Conflict {
        code: "EVIDENCE_CAPTURE_REFUSED",
        message: error.to_string(),
    })?;
    launch_evidence.environment_identity_id = Some(after_install.device_id.clone());
    launch_evidence.captured_at = launch.launch_timestamp;
    record_evidence(
        ledger,
        project_id,
        &launch_evidence,
        EvidenceProvenance::Observed,
    )
    .map_err(|error| CoordinationError::Conflict {
        code: "EVIDENCE_RECORD_FAILED",
        message: error.to_string(),
    })?;
    let launch_gate_mint = ledger.projection_revision(project_id)?;
    ledger.record_build_gate(
        project_id,
        task_id,
        &BuildGateRecord {
            gate_id: format!("gate-launch-{task_id}-{launch_gate_mint}"),
            stage: GateStage::Launch,
            platform: "android".to_owned(),
            environment_id: after_install.device_id.clone(),
            revision: after_install.request.project_revision_id.clone(),
            command_or_operation_ref: format!("adb shell am start -n {package_id}/{activity}"),
            evidence_ids: vec![launch_evidence.evidence_id.clone()],
            result: if launch.launched {
                ValidationOutcome::Verified
            } else {
                ValidationOutcome::Failed
            },
            recorded_at: launch.launch_timestamp.max(1),
        },
    )?;

    let running = record_device_observation(
        ledger,
        project_id,
        task_id,
        &DeviceObservation::RunningObserved {
            application_process_id: format!("pid-{}", launch.process_id),
            runtime_observation_id: launch_obs.runtime_session_id,
            application_state_fingerprint: launch_obs.application_state_fingerprint,
        },
        now,
    )?;
    record_runtime_validation_gates(
        ledger,
        project_id,
        task_id,
        preview_revision_id,
        package_id,
        &running,
        adapter,
    )?;
    Ok(running)
}

/// The three post-launch gate stages of TA §84.1 that only an observation of
/// the running app can satisfy. Each probe drives the device adapter and
/// records the true outcome as an `EvidenceRecord` and a `BuildGateRecord`;
/// a failed probe is recorded FAILED, never skipped or reported VERIFIED.
fn record_runtime_validation_gates<A: AndroidDeviceAdapter>(
    ledger: &Ledger,
    project_id: &str,
    task_id: &str,
    preview_revision_id: &str,
    package_id: &str,
    running: &PreviewSessionRecord,
    adapter: &mut A,
) -> Result<(), CoordinationError> {
    let stamp = now_epoch_seconds().saturating_mul(1000).max(1);
    let (runtime_passed, runtime_operation) = match adapter.capture_screenshot() {
        Ok(shot) => (
            !shot.screenshot_ref.trim().is_empty(),
            format!("device.screenshot:{preview_revision_id}"),
        ),
        Err(_) => (false, format!("device.screenshot:{preview_revision_id}")),
    };
    record_runtime_gate(
        ledger,
        project_id,
        task_id,
        running,
        GateStage::RuntimeValidation,
        runtime_passed,
        &runtime_operation,
        stamp,
    )?;

    let (platform_passed, platform_operation) = match adapter.send_to_background(package_id, 500) {
        Ok(result) => (
            result.process_survived,
            format!("device.background:{package_id}"),
        ),
        Err(_) => (false, format!("device.background:{package_id}")),
    };
    record_runtime_gate(
        ledger,
        project_id,
        task_id,
        running,
        GateStage::PlatformSpecificValidation,
        platform_passed,
        &platform_operation,
        stamp,
    )?;

    let (recovery_passed, recovery_operation) = match adapter.reload() {
        Ok(result) => (result.reloaded, format!("device.reload:{package_id}")),
        Err(_) => (false, format!("device.reload:{package_id}")),
    };
    record_runtime_gate(
        ledger,
        project_id,
        task_id,
        running,
        GateStage::RecoveryValidation,
        recovery_passed,
        &recovery_operation,
        stamp,
    )?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn record_runtime_gate(
    ledger: &Ledger,
    project_id: &str,
    task_id: &str,
    running: &PreviewSessionRecord,
    stage: GateStage,
    passed: bool,
    operation: &str,
    stamp: u64,
) -> Result<(), CoordinationError> {
    let mint = ledger.projection_revision(project_id)?;
    let evidence_id = format!("evidence-{}-{task_id}-{mint}", stage.as_str());
    let mut evidence = EvidenceRecord::from_observation(
        EvidenceId::new(evidence_id),
        TaskId::new(task_id),
        task_id,
        EvidenceType::DeviceResult,
        CommandOrSource::command(operation.to_owned()),
        if passed {
            EvidenceResult::Passed
        } else {
            EvidenceResult::Failed
        },
        EvidenceCaptureContext::new(
            format!("device.{}:{stamp}", stage.as_str()),
            format!("preview.{}:{}", stage.as_str(), running.preview_revision_id),
            running.emulator_session_id.clone(),
            running.request.project_revision_id.clone(),
            "nirman-preview-device-1",
            running.artifact_fingerprint.clone(),
        ),
    )
    .map_err(|error| CoordinationError::Conflict {
        code: "EVIDENCE_CAPTURE_REFUSED",
        message: error.to_string(),
    })?;
    evidence.environment_identity_id = Some(running.device_id.clone());
    evidence.captured_at = stamp;
    record_evidence(ledger, project_id, &evidence, EvidenceProvenance::Observed).map_err(
        |error| CoordinationError::Conflict {
            code: "EVIDENCE_RECORD_FAILED",
            message: error.to_string(),
        },
    )?;
    let gate_mint = ledger.projection_revision(project_id)?;
    ledger.record_build_gate(
        project_id,
        task_id,
        &BuildGateRecord {
            gate_id: format!("gate-{}-{task_id}-{gate_mint}", stage.as_str()),
            stage,
            platform: "android".to_owned(),
            environment_id: running.device_id.clone(),
            revision: running.request.project_revision_id.clone(),
            command_or_operation_ref: operation.to_owned(),
            evidence_ids: vec![evidence.evidence_id.clone()],
            result: if passed {
                ValidationOutcome::Verified
            } else {
                ValidationOutcome::Failed
            },
            recorded_at: stamp,
        },
    )?;
    Ok(())
}

/// The safe text of a coordination error, `CODE: message`.
fn coordination_message(error: &CoordinationError) -> String {
    match error {
        CoordinationError::Invalid { code, message }
        | CoordinationError::Conflict { code, message }
        | CoordinationError::Capability { code, message } => format!("{code}: {message}"),
        CoordinationError::Ledger(error) => error.to_string(),
    }
}

/// Return the error for a failed device step after invalidating the lost
/// bound preview.
///
/// The device failure stays the returned error: its `DEVICE_*` code and the
/// device's own reason are kept, so the cause of the loss stays visible. The
/// bound preview is invalidated through `invalidate_on_device_loss` first
/// (TA §73.4; build spec §77.3, §77.4). An invalidation that itself fails is a
/// defensive path: its outcome is appended to the message rather than
/// replacing the device failure.
fn device_step_failure(
    ledger: &Ledger,
    project_id: &str,
    task_id: &str,
    emulator_session_id: &str,
    code: &'static str,
    reason: String,
    now: u64,
) -> CoordinationError {
    match invalidate_on_device_loss(
        ledger,
        project_id,
        task_id,
        emulator_session_id,
        &reason,
        now,
    ) {
        Ok(()) => CoordinationError::Capability {
            code,
            message: reason,
        },
        Err(refusal) => {
            let outcome = match &refusal {
                CoordinationError::Conflict {
                    code: "PREVIEW_TRANSITION_REFUSED",
                    ..
                } => "preview invalidation refused",
                _ => "preview invalidation failed",
            };
            CoordinationError::Capability {
                code,
                message: format!("{reason}; {outcome}: {}", coordination_message(&refusal)),
            }
        }
    }
}

/// End a lost managed emulator session, invalidate any preview bound to it, and
/// invalidate device-bound `BuildGateRecord`s.
///
/// Device loss invalidates device-bound observations (build spec §77.3) and
/// emulator session loss invalidates device-bound preview and evidence (build
/// spec §77.4). Every stage a bound preview can hold reaches `INVALIDATED`
/// through the TA §73.4 machine — directly, or after `RECOVERING` — so
/// `REQUEST_AUTHORIZED`, `STALE`, and `FAILED_CANDIDATE` previews are
/// invalidated too, and `INVALIDATED` stays restartable (TA §73.7) so a new
/// candidate can still start. A preview that is already `INVALIDATED` has no
/// successor; its device-bound gates are invalidated below all the same.
pub fn invalidate_on_device_loss(
    ledger: &Ledger,
    project_id: &str,
    task_id: &str,
    emulator_session_id: &str,
    reason: &str,
    now: u64,
) -> Result<(), CoordinationError> {
    end_managed_device_session(ledger, project_id, emulator_session_id, now)?;
    if let Some(mut record) = preview_session(ledger, project_id, task_id)?
        && record.emulator_session_id == emulator_session_id
        && !matches!(record.pipeline_stage(), Some(PreviewStage::Invalidated))
    {
        let mut coordinator = restore(&record)?;
        if coordinator.invalidate(reason).is_err() {
            // A stage without a direct edge to INVALIDATED recovers first. The
            // record is persisted only when the coordinator actually reached
            // INVALIDATED.
            let mut invalidated = coordinator.advance(PreviewStage::Recovering).is_ok()
                && coordinator.invalidate(reason).is_ok();
            if !invalidated && coordinator.advance(PreviewStage::Stale).is_ok() {
                invalidated = coordinator.invalidate(reason).is_ok();
            }
            if !invalidated {
                // Every stage a persisted preview can hold reaches INVALIDATED
                // for device loss (TA §73.4; build spec §77.3, §77.4):
                // REQUEST_AUTHORIZED, VALIDATING, PROMOTED_CURRENT,
                // FAILED_CANDIDATE, STALE, and RECOVERING invalidate directly,
                // and the remaining pipeline stages reach it after RECOVERING.
                // This refusal is therefore defensive: if the state machine
                // ever refuses a stage, the device-bound gates are invalidated
                // and the session keeps the stage it actually holds, so no
                // record claims an invalidation the state machine refused.
                ledger.invalidate_build_gates(project_id, task_id, None, reason)?;
                return Err(CoordinationError::Conflict {
                    code: "PREVIEW_TRANSITION_REFUSED",
                    message: format!(
                        "preview '{}' at {} cannot reach INVALIDATED for device loss",
                        record.preview_revision_id, record.stage
                    ),
                });
            }
        }
        record.stage = stage_token(coordinator.stage()).to_owned();
        record.authority_state = coordinator.authority_state().map(state_token);
        record.cursor = coordinator.reconnect_cursor();
        record.invalidated_reason = Some(reason.to_owned());
        record.updated_at = now;
        // The coordinator reached INVALIDATED above, so the committed event and
        // the sync evidence record both carry the truth the state machine holds.
        let truth = PreviewLabel::Invalidated;
        let sequence = commit(ledger, &record, PREVIEW_OBSERVATION_EVENT, truth, now)?;
        let mut invalidated = evidence_ids_for_task(ledger, project_id, task_id)?;
        invalidated.extend(
            preview_sync_evidence_records(ledger, project_id, task_id)?
                .into_iter()
                .map(|evidence| evidence.evidence_id),
        );
        record_sync_evidence(
            ledger,
            &record,
            truth,
            sequence,
            now,
            invalidated,
            Vec::new(),
        )?;
    }
    ledger.invalidate_build_gates(project_id, task_id, None, reason)?;
    Ok(())
}

/// One observed device-pipeline stage the device authority reports
/// (TA §73.4, §73.14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceObservation {
    /// The candidate built into an installable artifact.
    BuildObserved,
    /// The artifact installed on the bound emulator session and the launch
    /// external effect committed.
    InstallObserved {
        /// The launch identity the device adapter minted.
        launch_session_id: String,
        /// The external effect coordinating the launch.
        external_effect_id: String,
        /// The runtime observation the launch's frames will support.
        runtime_observation_id: String,
        /// The device state fingerprint the install observed.
        device_state_fingerprint: String,
    },
    /// The application process was observed running.
    RunningObserved {
        /// The launched application process identity.
        application_process_id: String,
        /// The runtime observation that names this process.
        runtime_observation_id: String,
        /// The application state fingerprint the observation captured.
        application_state_fingerprint: String,
    },
    /// A synthetic interaction was observed on the running application.
    InteractionObserved {
        /// The interaction identity an answering frame carries.
        interaction_causality_id: String,
    },
    /// The declared checks are being evaluated, so a candidate may be offered
    /// to the promotion gate.
    Validating,
    /// The candidate failed a check or a runtime observation (TA §73.4
    /// `FAILED_CANDIDATE`).
    FailedCandidate,
    /// The revision no longer matches the project revision it was built from,
    /// so it is stale rather than silently representing the new source
    /// (TA §73.7).
    Stale,
}

/// Record one device-pipeline observation against a task's preview session.
///
/// This is the intake the Android device adapter calls (TA §73.12, §73.14): the
/// observation is durable, and the coordinator — not the caller — decides
/// whether the pipeline may advance. A stage the TA §73.4 machine does not
/// allow from the session's current stage is a typed refusal.
pub fn record_device_observation(
    ledger: &Ledger,
    project_id: &str,
    task_id: &str,
    observation: &DeviceObservation,
    now: u64,
) -> Result<PreviewSessionRecord, CoordinationError> {
    let now_ms = crate::orchestration::now_epoch_millis();
    let mut record = preview_session(ledger, project_id, task_id)?.ok_or_else(|| {
        CoordinationError::Conflict {
            code: "NO_PREVIEW_SESSION",
            message: format!("task '{task_id}' has no preview session to observe"),
        }
    })?;
    let mut coordinator = restore(&record)?;
    match observation {
        DeviceObservation::BuildObserved => {
            coordinator
                .advance(PreviewStage::Building)
                .map_err(refusal)?;
            coordinator
                .advance(PreviewStage::BuildObserved)
                .map_err(refusal)?;
        }
        DeviceObservation::InstallObserved {
            launch_session_id,
            external_effect_id,
            runtime_observation_id,
            device_state_fingerprint,
        } => {
            coordinator
                .advance(PreviewStage::Installing)
                .map_err(refusal)?;
            coordinator
                .advance(PreviewStage::InstallObserved)
                .map_err(refusal)?;
            let generation = record.transport_generation.saturating_add(1);
            let binding = StoredBinding {
                project_revision_id: record.request.project_revision_id.clone(),
                preview_revision_id: record.preview_revision_id.clone(),
                artifact_fingerprint: record.artifact_fingerprint.clone(),
                device_id: record.device_id.clone(),
                emulator_session_id: record.emulator_session_id.clone(),
                device_state_fingerprint: device_state_fingerprint.clone(),
                application_state_fingerprint: String::new(),
                runtime_observation_id: runtime_observation_id.clone(),
                render_transport_generation: generation,
                interaction_causality_id: None,
            };
            let session = LaunchSession {
                launch_session_id: launch_session_id.clone(),
                preview_revision_id: record.preview_revision_id.clone(),
                project_revision_id: record.request.project_revision_id.clone(),
                artifact_id: record.artifact_id.clone(),
                artifact_fingerprint: record.artifact_fingerprint.clone(),
                emulator_session_id: record.emulator_session_id.clone(),
                device_id: record.device_id.clone(),
                application_process_id: String::new(),
                device_session_id: record.emulator_session_id.clone(),
                external_effect_id: external_effect_id.clone(),
                started_at: now_ms,
                committed_at: None,
            };
            coordinator
                .start_launch(session, binding.to_binding())
                .map_err(launch_refusal)?;
            record.transport_generation = generation;
            record.launch = Some(StoredLaunch {
                launch_session_id: launch_session_id.clone(),
                preview_revision_id: record.preview_revision_id.clone(),
                project_revision_id: record.request.project_revision_id.clone(),
                artifact_id: record.artifact_id.clone(),
                artifact_fingerprint: record.artifact_fingerprint.clone(),
                emulator_session_id: record.emulator_session_id.clone(),
                device_id: record.device_id.clone(),
                application_process_id: String::new(),
                device_session_id: record.emulator_session_id.clone(),
                external_effect_id: external_effect_id.clone(),
                started_at: now_ms,
                committed_at: None,
                lifecycle: launch_token(LaunchLifecycle::Starting).to_owned(),
                runtime_observation_id: Some(runtime_observation_id.clone()),
                binding,
            });
        }
        DeviceObservation::RunningObserved {
            application_process_id,
            runtime_observation_id,
            application_state_fingerprint,
        } => {
            coordinator
                .commit_launch(now_ms, application_process_id.clone())
                .map_err(launch_refusal)?;
            coordinator
                .observe_running(runtime_observation_id.clone())
                .map_err(launch_refusal)?;
            if let Some(launch) = record.launch.as_mut() {
                launch.application_process_id = application_process_id.clone();
                launch.runtime_observation_id = Some(runtime_observation_id.clone());
                launch.committed_at = Some(now_ms);
                launch.lifecycle = launch_token(LaunchLifecycle::Committed).to_owned();
                launch.binding.application_state_fingerprint =
                    application_state_fingerprint.clone();
            }
        }
        DeviceObservation::InteractionObserved {
            interaction_causality_id,
        } => {
            coordinator
                .advance(PreviewStage::InteractionObserved)
                .map_err(refusal)?;
            if let Some(launch) = record.launch.as_mut() {
                launch.binding.interaction_causality_id = Some(interaction_causality_id.clone());
            }
        }
        DeviceObservation::Validating => {
            coordinator
                .advance(PreviewStage::Validating)
                .map_err(refusal)?;
        }
        DeviceObservation::FailedCandidate => {
            coordinator
                .advance(PreviewStage::FailedCandidate)
                .map_err(refusal)?;
        }
        DeviceObservation::Stale => {
            coordinator.advance(PreviewStage::Stale).map_err(refusal)?;
        }
    }
    record.stage = stage_token(coordinator.stage()).to_owned();
    record.authority_state = coordinator.authority_state().map(state_token);
    record.cursor = coordinator.reconnect_cursor();
    record.updated_at = now;
    let sequence = commit(
        ledger,
        &record,
        PREVIEW_OBSERVATION_EVENT,
        coordinator.execution_truth(),
        now,
    )?;
    record_sync_evidence(
        ledger,
        &record,
        coordinator.execution_truth(),
        sequence,
        now,
        Vec::new(),
        Vec::new(),
    )?;
    Ok(record)
}

/// Commit one session record and return its event sequence.
///
/// The payload carries the session record the replay reads back *and* the
/// preview projection of that same record at the top level, so a projection
/// built from the durable event stream reports the identity the command
/// accepted rather than only the identity's nested form.
fn commit(
    ledger: &Ledger,
    record: &PreviewSessionRecord,
    event_type: &str,
    truth: PreviewLabel,
    now: u64,
) -> Result<u64, CoordinationError> {
    let mut payload = json!({ "session": record, "recordedAt": now });
    if let (Some(target), Value::Object(projection)) = (payload.as_object_mut(), record.view(truth))
    {
        for (field, value) in projection {
            target.insert(field, value);
        }
    }
    Ok(ledger.record_event(
        &record.project_id,
        event_type,
        Some(&record.task_id),
        payload,
    )?)
}

/// Durable evidence for one displayed preview stage
/// (`PreviewSyncEvidenceRecord`, `nirman-schemas.md` §1.40; BS §71.1, §71.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PreviewSyncEvidenceRecord {
    /// `evidenceId`.
    pub evidence_id: String,
    /// `projectId`.
    pub project_id: String,
    /// `taskId`.
    pub task_id: String,
    /// `eventSequenceStart`: first durable event this evidence covers.
    pub event_sequence_start: u64,
    /// `eventSequenceEnd`: the displayed stage's event sequence.
    pub event_sequence_end: u64,
    /// `projectionRevision` at capture.
    pub projection_revision: u64,
    /// `previewRevisionId`.
    pub preview_revision_id: String,
    /// `projectRevisionId`.
    pub project_revision_id: String,
    /// `checkpointId`.
    pub checkpoint_id: String,
    /// `branchId` the preview request named; empty when the request named none.
    pub branch_id: String,
    /// `deviceId`.
    pub device_id: String,
    /// `runtimeSessionId` the launch/runtime observation bound; `null` until a
    /// runtime observation exists (the field is always present so the persisted
    /// record keeps the canonical §1.40 field set).
    pub runtime_session_id: Option<String>,
    /// `artifactFingerprint`.
    pub artifact_fingerprint: String,
    /// `stateFingerprints` the observation captured.
    pub state_fingerprints: Vec<String>,
    /// `eventIds` covered by this evidence, each `event-{sequence}` (see
    /// [`event_ref`]).
    pub event_ids: Vec<String>,
    /// `observationRefs` (runtime observations and launch identities).
    pub observation_refs: Vec<String>,
    /// `evidenceRefs` (`EvidenceRecord` ids recorded inside this record's
    /// covered sequence window).
    pub evidence_refs: Vec<String>,
    /// `validationRefs` (gate ids for this revision whose evidence was produced
    /// inside this record's covered sequence window).
    pub validation_refs: Vec<String>,
    /// `invalidatedEvidenceIds` this record invalidates.
    pub invalidated_evidence_ids: Vec<String>,
    /// `recoveryEventIds` that led to this record.
    pub recovery_event_ids: Vec<String>,
    /// `promotionRecordRef`, once a promotion admitted the revision: the
    /// promotion event named as `event-{sequence}` (see [`event_ref`]).
    pub promotion_record_ref: Option<String>,
    /// `certificationDecisionRef` (absent rather than invented).
    pub certification_decision_ref: Option<String>,
    /// `completionDecisionRef` (absent rather than invented).
    pub completion_decision_ref: Option<String>,
    /// `truth` token at capture (BS §69.3).
    pub truth: String,
    /// `capturedAt`, epoch seconds.
    pub captured_at: u64,
}

/// Every preview-sync evidence record a project recorded for `task_id`, in
/// commit order: a deterministic replay of the append-only ledger.
pub(crate) fn preview_sync_evidence_records(
    ledger: &Ledger,
    project_id: &str,
    task_id: &str,
) -> Result<Vec<PreviewSyncEvidenceRecord>, LedgerError> {
    let mut records = Vec::new();
    for event in ledger.events_after(project_id, 0)? {
        if event.event_type != PREVIEW_SYNC_EVIDENCE_EVENT {
            continue;
        }
        if let Ok(record) = serde_json::from_value::<PreviewSyncEvidenceRecord>(event.payload)
            && record.project_id == project_id
            && record.task_id == task_id
        {
            records.push(record);
        }
    }
    Ok(records)
}

/// The `EvidenceRecord` ids the project recorded for `task_id` so far.
fn evidence_ids_for_task(
    ledger: &Ledger,
    project_id: &str,
    task_id: &str,
) -> Result<Vec<String>, LedgerError> {
    let mut ids = Vec::new();
    for event in ledger.events_after(project_id, 0)? {
        if event.event_type == crate::evidence_projection::EVIDENCE_RECORDED_EVENT
            && event.task_id.as_deref() == Some(task_id)
            && let Some(id) = event.payload.get("evidenceId").and_then(Value::as_str)
        {
            ids.push(id.to_owned());
        }
    }
    Ok(ids)
}

/// The reference this module writes for a durable ledger event: the event's
/// per-project sequence in the append-only log, resolvable by reading the
/// project's events and selecting `sequence`.
///
/// `eventIds`, `recoveryEventIds`, and `promotionRecordRef` (the
/// `event.preview_promote` event) all use this one `event-{sequence}` form, so
/// one resolver resolves every event reference a sync evidence record carries.
fn event_ref(sequence: u64) -> String {
    format!("event-{sequence}")
}

/// The durable `evidenceId` of one `PreviewSyncEvidenceRecord`:
/// `preview-sync-evidence-{taskId}-{eventSequenceEnd}`. It is resolvable as the
/// `event.preview_sync_evidence` event whose payload carries that record.
fn sync_evidence_id(task_id: &str, event_sequence_end: u64) -> String {
    format!("preview-sync-evidence-{task_id}-{event_sequence_end}")
}

/// Persist one `PreviewSyncEvidenceRecord` for a displayed completed stage.
///
/// The record is derived only from durable records: the committed session,
/// the ledger event sequence, the bound launch/observation, the evidence ids
/// recorded inside the record's covered sequence window, and the build gates
/// for the same project revision whose evidence was produced in that window.
fn record_sync_evidence(
    ledger: &Ledger,
    record: &PreviewSessionRecord,
    truth: PreviewLabel,
    event_sequence_end: u64,
    now: u64,
    invalidated_evidence_ids: Vec<String>,
    recovery_event_ids: Vec<String>,
) -> Result<PreviewSyncEvidenceRecord, CoordinationError> {
    let events = ledger.events_after(&record.project_id, 0)?;
    let task_event_seqs: Vec<u64> = events
        .iter()
        .filter(|event| {
            event.task_id.as_deref() == Some(record.task_id.as_str())
                && matches!(
                    event.event_type.as_str(),
                    PREVIEW_START_EVENT
                        | PREVIEW_STOP_EVENT
                        | PREVIEW_PROMOTE_EVENT
                        | PREVIEW_OBSERVATION_EVENT
                )
        })
        .map(|event| event.sequence)
        .collect();
    let prior = preview_sync_evidence_records(ledger, &record.project_id, &record.task_id)?;
    let event_sequence_start = prior
        .last()
        .map(|evidence| evidence.event_sequence_end.saturating_add(1))
        .or_else(|| task_event_seqs.first().copied())
        .unwrap_or(event_sequence_end)
        .min(event_sequence_end);
    let event_ids = task_event_seqs
        .iter()
        .filter(|seq| **seq >= event_sequence_start && **seq <= event_sequence_end)
        .map(|seq| event_ref(*seq))
        .collect();
    let state_fingerprints = record
        .launch
        .as_ref()
        .map(|launch| {
            [
                launch.binding.device_state_fingerprint.clone(),
                launch.binding.application_state_fingerprint.clone(),
            ]
            .into_iter()
            .filter(|fingerprint| !fingerprint.is_empty())
            .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let mut observation_refs: Vec<String> = Vec::new();
    if let Some(launch) = &record.launch {
        observation_refs.push(launch.launch_session_id.clone());
        if let Some(runtime_observation_id) = &launch.runtime_observation_id {
            observation_refs.push(runtime_observation_id.clone());
        }
    }
    // Only a runtime observation binds `runtimeSessionId`; before one exists
    // the field is absent rather than reusing the emulator session identity.
    let runtime_session_id = record
        .launch
        .as_ref()
        .and_then(|launch| launch.runtime_observation_id.clone());
    let evidence_refs: Vec<String> = events
        .iter()
        .filter(|event| {
            event.event_type == crate::evidence_projection::EVIDENCE_RECORDED_EVENT
                && event.task_id.as_deref() == Some(record.task_id.as_str())
                && event.sequence >= event_sequence_start
                && event.sequence <= event_sequence_end
        })
        .filter_map(|event| {
            event
                .payload
                .get("evidenceId")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    let validation_refs: Vec<String> = ledger
        .list_build_gates(
            &record.project_id,
            &record.task_id,
            Some(&record.request.project_revision_id),
        )?
        .into_iter()
        .filter(|gate| {
            gate.evidence_ids.iter().any(|gate_evidence| {
                evidence_refs
                    .iter()
                    .any(|evidence| evidence == gate_evidence.as_str())
            })
        })
        .map(|gate| gate.gate_id)
        .collect();
    let evidence = PreviewSyncEvidenceRecord {
        evidence_id: sync_evidence_id(&record.task_id, event_sequence_end),
        project_id: record.project_id.clone(),
        task_id: record.task_id.clone(),
        event_sequence_start,
        event_sequence_end,
        projection_revision: ledger.projection_revision(&record.project_id)?,
        preview_revision_id: record.preview_revision_id.clone(),
        project_revision_id: record.request.project_revision_id.clone(),
        checkpoint_id: record.request.checkpoint_id.clone(),
        branch_id: record.request.branch_id.clone(),
        device_id: record.device_id.clone(),
        runtime_session_id,
        artifact_fingerprint: record.artifact_fingerprint.clone(),
        state_fingerprints,
        event_ids,
        observation_refs,
        evidence_refs,
        validation_refs,
        invalidated_evidence_ids,
        recovery_event_ids,
        promotion_record_ref: record
            .last_known_good
            .as_ref()
            .map(|good| event_ref(good.recorded_event_sequence)),
        certification_decision_ref: None,
        completion_decision_ref: None,
        truth: truth_token(truth).to_owned(),
        captured_at: now,
    };
    let payload = serde_json::to_value(&evidence).map_err(|error| CoordinationError::Conflict {
        code: "PREVIEW_SYNC_EVIDENCE_ENCODE_FAILED",
        message: error.to_string(),
    })?;
    ledger.record_event(
        &record.project_id,
        PREVIEW_SYNC_EVIDENCE_EVENT,
        Some(&record.task_id),
        payload,
    )?;
    Ok(evidence)
}

/// The canonical token of a preview truth label (build spec §69.3).
fn truth_token(label: PreviewLabel) -> &'static str {
    match label {
        PreviewLabel::Predicted => "PREDICTED",
        PreviewLabel::Simulated => "SIMULATED",
        PreviewLabel::Requested => "REQUESTED",
        PreviewLabel::Observed => "OBSERVED",
        PreviewLabel::Verified => "VERIFIED",
        PreviewLabel::Stale => "STALE",
        PreviewLabel::Invalidated => "INVALIDATED",
    }
}

/// Whether a session at `stage` admits a new candidate pipeline (TA §73.7).
fn restartable(stage: Option<PreviewStage>) -> bool {
    matches!(
        stage,
        None | Some(PreviewStage::Stale)
            | Some(PreviewStage::Invalidated)
            | Some(PreviewStage::FailedCandidate)
    )
}

/// Rebuild a coordinator from a durable session record.
///
/// The session is replayed through the coordinator's own transitions: the
/// request is re-accepted, the launch identity is re-adopted with the recorded
/// transport generation, and the pipeline is walked to the recorded stage along
/// the TA §73.4 edges. A record whose identity the machine cannot carry forward
/// is refused, never repaired by a shortcut.
fn restore(record: &PreviewSessionRecord) -> Result<PreviewCoordinator, CoordinationError> {
    let target = record
        .pipeline_stage()
        .ok_or_else(|| CoordinationError::Conflict {
            code: "PREVIEW_SESSION_CORRUPT",
            message: format!("'{}' is not a pipeline stage", record.stage),
        })?;
    let mut coordinator = PreviewCoordinator::new(&record.project_id, &record.task_id);
    coordinator.start_revision(record.request.to_request());
    if let Some(last_known_good) = &record.last_known_good {
        coordinator.restore_last_known_good(last_known_good.to_last_known_good());
    }
    if let Some(launch) = &record.launch {
        walk_to(&mut coordinator, PreviewStage::InstallObserved)?;
        coordinator
            .start_launch(launch.to_session(), launch.binding.to_binding())
            .map_err(launch_refusal)?;
        if let Some(committed_at) = launch.committed_at {
            coordinator
                .commit_launch(committed_at, launch.application_process_id.clone())
                .map_err(launch_refusal)?;
            if let Some(runtime_observation_id) = &launch.runtime_observation_id {
                coordinator
                    .observe_running(runtime_observation_id.clone())
                    .map_err(launch_refusal)?;
            }
        }
        if launch.lifecycle() == Some(LaunchLifecycle::Stopped) {
            coordinator.stop_launch().map_err(launch_refusal)?;
        }
    }
    walk_to(&mut coordinator, target)?;
    Ok(coordinator)
}

/// Advance a coordinator to `target` along the TA §73.4 legal edges.
fn walk_to(
    coordinator: &mut PreviewCoordinator,
    target: PreviewStage,
) -> Result<(), CoordinationError> {
    let from = coordinator.stage();
    if from == target {
        return Ok(());
    }
    let path = stage_path(from, target).ok_or_else(|| CoordinationError::Conflict {
        code: "PREVIEW_TRANSITION_REFUSED",
        message: format!(
            "preview stage {} cannot reach {}",
            from.as_str(),
            target.as_str()
        ),
    })?;
    for step in path {
        coordinator.advance(step).map_err(refusal)?;
    }
    Ok(())
}

/// The shortest legal path between two pipeline stages.
fn stage_path(from: PreviewStage, to: PreviewStage) -> Option<Vec<PreviewStage>> {
    let mut queue = VecDeque::from([(from, Vec::new())]);
    let mut seen = vec![from];
    while let Some((stage, path)) = queue.pop_front() {
        for &next in stage.legal_successors() {
            if seen.contains(&next) {
                continue;
            }
            let mut candidate = path.clone();
            candidate.push(next);
            if next == to {
                return Some(candidate);
            }
            seen.push(next);
            queue.push_back((next, candidate));
        }
    }
    None
}

/// The required evidence profile a promotion evaluates (TA §73.5.1).
///
/// The probe names the durable evidence records it requires per category. Naming
/// an id grants nothing: the gate resolves each one in the evidence authority's
/// graph and refuses anything unknown, stale, model-authored, or bound to a
/// different candidate.
fn required_evidence(payload: &Value) -> Result<RequiredEvidenceProfile, CoordinationError> {
    let field = payload
        .get("requiredEvidence")
        .ok_or_else(|| CoordinationError::Invalid {
            code: "MISSING_FIELD",
            message: "the payload requires a \"requiredEvidence\" object".to_owned(),
        })?;
    if !field.is_object() {
        return Err(CoordinationError::Invalid {
            code: "MISSING_FIELD",
            message: "\"requiredEvidence\" must be an object of the five profile categories"
                .to_owned(),
        });
    }
    let mut profile = RequiredEvidenceProfile {
        source_and_asset_identity: Vec::new(),
        build_and_artifact_hash: Vec::new(),
        install_and_launch: Vec::new(),
        interactions_and_tests: Vec::new(),
        visual_accessibility_diagnostics: Vec::new(),
    };
    for kind in PromotionEvidenceKind::ALL {
        let ids = profile_field(field, kind);
        for id in ids {
            profile.require(kind, EvidenceId::new(id));
        }
    }
    Ok(profile)
}

/// The evidence ids one profile category names.
fn profile_field(field: &Value, kind: PromotionEvidenceKind) -> Vec<String> {
    let name = match kind {
        PromotionEvidenceKind::SourceAndAssetIdentity => "sourceAndAssetIdentity",
        PromotionEvidenceKind::BuildAndArtifactHash => "buildAndArtifactHash",
        PromotionEvidenceKind::InstallAndLaunch => "installAndLaunch",
        PromotionEvidenceKind::InteractionsAndTests => "interactionsAndTests",
        PromotionEvidenceKind::VisualAccessibilityDiagnostics => "visualAccessibilityDiagnostics",
    };
    field
        .get(name)
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The typed refusal of a pipeline transition.
fn refusal(error: nirman_preview::PreviewTransitionRefusal) -> CoordinationError {
    CoordinationError::Conflict {
        code: "PREVIEW_TRANSITION_REFUSED",
        message: error.to_string(),
    }
}

/// The typed refusal of a launch operation.
fn launch_refusal(error: LaunchRefusal) -> CoordinationError {
    CoordinationError::Conflict {
        code: "PREVIEW_LAUNCH_REFUSED",
        message: error.to_string(),
    }
}

/// A short, safe summary of why a candidate is not current.
fn currentness_summary(currentness: &CandidateCurrentness) -> String {
    match currentness {
        CandidateCurrentness::Current => "current".to_owned(),
        CandidateCurrentness::Incomplete { missing } => {
            format!("the candidate declares no {}", missing.join(", "))
        }
        CandidateCurrentness::Stale { mismatches } => mismatches
            .iter()
            .map(|mismatch| mismatch.field)
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// The canonical token of a pipeline stage.
fn stage_token(stage: PreviewStage) -> &'static str {
    stage.as_str()
}

/// The canonical token of an authority state.
fn state_token(state: PreviewAuthorityState) -> String {
    state.as_str().to_owned()
}

/// The coordinator's launch lifecycle token.
fn launch_token(lifecycle: LaunchLifecycle) -> &'static str {
    match lifecycle {
        LaunchLifecycle::Starting => "STARTING",
        LaunchLifecycle::Committed => "COMMITTED",
        LaunchLifecycle::Stopped => "STOPPED",
    }
}

/// Parse a pipeline stage token.
fn parse_stage(token: &str) -> Option<PreviewStage> {
    ALL_STAGES.into_iter().find(|stage| stage.as_str() == token)
}

/// Every pipeline stage of the TA §73.4 machine.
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

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_control_plane::TaskScheduler;
    use nirman_domain::ids::{ArtifactId, TaskId};
    use nirman_evidence::{
        CommandOrSource, EvidenceCaptureContext, EvidenceProvenance, EvidenceRecord,
        EvidenceResult, EvidenceType, ReproducibilityStatus,
    };

    const PROJECT: &str = "project-a";
    const TASK: &str = "task-1";

    fn fixture() -> (Ledger, ManagedDeviceSession) {
        let ledger = Ledger::open_in_memory().expect("ledger");
        TaskScheduler::new(&ledger)
            .start(PROJECT, TASK, "build a notes app")
            .expect("task");
        let session = ManagedDeviceSession {
            project_id: PROJECT.to_owned(),
            device_id: "emulator-1".to_owned(),
            emulator_session_id: "emulator-session-1".to_owned(),
            api_level: 34,
            started_at: 1_000,
            ended_at: None,
        };
        record_managed_device_session(&ledger, &session).expect("device session");
        (ledger, session)
    }

    fn start_payload(revision: &str) -> Value {
        json!({
            "taskId": TASK,
            "requestId": format!("request-{revision}"),
            "previewRevisionId": revision,
            "projectRevisionId": "project-rev-1",
            "checkpointId": "checkpoint-1",
            "sourceFingerprint": "source-1",
            "assetManifestVersion": "assets-1",
            "technologyPlanVersion": "toolchain-1",
            "androidProfile": "API_34_PHONE",
            "artifactId": "artifact-1",
            "artifactFingerprint": "fingerprint-1",
            "buildIdentity": "build-1",
            "workspaceRoot": "/workspace/project-a",
        })
    }

    /// Drive a started session to `Validating` through real device observations.
    fn observe_to_validating(ledger: &Ledger) {
        record_device_observation(
            ledger,
            PROJECT,
            TASK,
            &DeviceObservation::BuildObserved,
            1_010,
        )
        .expect("build observed");
        record_device_observation(
            ledger,
            PROJECT,
            TASK,
            &DeviceObservation::InstallObserved {
                launch_session_id: "launch-1".to_owned(),
                external_effect_id: "effect-1".to_owned(),
                runtime_observation_id: "runtime-observation-1".to_owned(),
                device_state_fingerprint: "device-state-1".to_owned(),
            },
            1_011,
        )
        .expect("install observed");
        record_device_observation(
            ledger,
            PROJECT,
            TASK,
            &DeviceObservation::RunningObserved {
                application_process_id: "process-1".to_owned(),
                runtime_observation_id: "runtime-observation-1".to_owned(),
                application_state_fingerprint: "app-state-1".to_owned(),
            },
            1_012,
        )
        .expect("running observed");
        record_device_observation(
            ledger,
            PROJECT,
            TASK,
            &DeviceObservation::InteractionObserved {
                interaction_causality_id: "interaction-1".to_owned(),
            },
            1_013,
        )
        .expect("interaction observed");
        record_device_observation(ledger, PROJECT, TASK, &DeviceObservation::Validating, 1_014)
            .expect("validating");
    }

    fn observation(
        evidence_id: &str,
        kind: EvidenceType,
        device: &str,
        revision: &str,
    ) -> EvidenceRecord {
        let mut record = EvidenceRecord::from_observation(
            EvidenceId::new(evidence_id),
            TaskId::new(TASK),
            "node-1",
            kind,
            CommandOrSource::command("observed device operation"),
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
        record.preview_revision_id = Some(PreviewId::new(revision));
        record.device_identity = Some(device.to_owned());
        record.artifact_id = Some(ArtifactId::new("artifact-1"));
        record.artifact_references = vec!["fingerprint-1".to_owned()];
        record.toolchain_lock_id = Some("toolchain-1".to_owned());
        record.reproducibility_status = ReproducibilityStatus::RebuildMatched;
        record
    }

    /// Persist one record in every promotion profile category.
    fn record_profile(ledger: &Ledger, device: &str, revision: &str) -> Value {
        let profile = [
            (
                "evidence-source",
                EvidenceType::CommandResult,
                "sourceAndAssetIdentity",
            ),
            (
                "evidence-build",
                EvidenceType::BuildArtifact,
                "buildAndArtifactHash",
            ),
            (
                "evidence-install",
                EvidenceType::DeviceResult,
                "installAndLaunch",
            ),
            (
                "evidence-tests",
                EvidenceType::TestReport,
                "interactionsAndTests",
            ),
            (
                "evidence-visual",
                EvidenceType::Screenshot,
                "visualAccessibilityDiagnostics",
            ),
        ];
        let mut required = serde_json::Map::new();
        for (evidence_id, kind, slot) in profile {
            crate::evidence_projection::record_evidence(
                ledger,
                PROJECT,
                &observation(evidence_id, kind, device, revision),
                EvidenceProvenance::Observed,
            )
            .expect("evidence recorded");
            required.insert(slot.to_owned(), json!([evidence_id]));
        }
        Value::Object(required)
    }

    fn promote_payload(revision: &str, required: Value) -> Value {
        json!({
            "taskId": TASK,
            "previewRevisionId": revision,
            "requiredEvidence": required,
        })
    }

    #[test]
    fn start_commits_a_revision_bound_session() {
        let (ledger, session) = fixture();
        let response =
            start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        assert_eq!(response["preview"]["stage"], "REQUEST_AUTHORIZED");
        assert_eq!(response["preview"]["authorityState"], "REQUESTED");
        assert_eq!(response["preview"]["deviceId"], "emulator-1");
        assert_eq!(
            response["preview"]["emulatorSessionId"],
            session.emulator_session_id
        );
        assert_eq!(response["preview"]["launch"], Value::Null);

        // The session is replayed from its committed event, not from memory.
        let restored = preview_session(&ledger, PROJECT, TASK)
            .expect("session")
            .expect("present");
        assert_eq!(restored.preview_revision_id, "preview-rev-1");
        assert_eq!(restored.stage, "REQUEST_AUTHORIZED");
        assert_eq!(restored.request.checkpoint_id, "checkpoint-1");
    }

    #[test]
    fn start_without_a_managed_emulator_is_a_capability_refusal() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        TaskScheduler::new(&ledger)
            .start(PROJECT, TASK, "build a notes app")
            .expect("task");
        let error = start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010)
            .expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Capability {
                code: "NO_MANAGED_EMULATOR",
                ..
            }
        ));
        assert!(
            preview_session(&ledger, PROJECT, TASK)
                .expect("session")
                .is_none(),
            "a refused start commits no session"
        );

        // A session that ended cannot host a preview either.
        let (ledger, session) = fixture();
        end_managed_device_session(&ledger, PROJECT, &session.emulator_session_id, 1_005)
            .expect("ended");
        let error = start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010)
            .expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Capability {
                code: "NO_MANAGED_EMULATOR",
                ..
            }
        ));

        // A device the authority never recorded is not previewable either.
        let (ledger, _session) = fixture();
        let mut payload = start_payload("preview-rev-1");
        payload["deviceId"] = json!("emulator-2");
        let error = start_at(&ledger, PROJECT, &payload, 1_010).expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Capability {
                code: "NO_MANAGED_EMULATOR",
                ..
            }
        ));
    }

    #[test]
    fn a_second_start_is_a_conflict_and_a_stale_revision_restarts() {
        let (ledger, _session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        let error = start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_011)
            .expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Conflict {
                code: "PREVIEW_ALREADY_ACTIVE",
                ..
            }
        ));

        // A revision that went stale no longer blocks a new candidate (TA §73.7).
        observe_to_validating(&ledger);
        record_device_observation(&ledger, PROJECT, TASK, &DeviceObservation::Stale, 1_015)
            .expect("stale");
        let restarted =
            start_at(&ledger, PROJECT, &start_payload("preview-rev-2"), 1_020).expect("restarted");
        assert_eq!(restarted["preview"]["previewRevisionId"], "preview-rev-2");
        assert_eq!(restarted["preview"]["stage"], "REQUEST_AUTHORIZED");
    }

    #[test]
    fn stop_marks_the_launch_stopped_and_refuses_a_second_stop() {
        let (ledger, _session) = fixture();
        let error =
            stop_at(&ledger, PROJECT, &json!({ "taskId": TASK }), 1_010).expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Conflict {
                code: "NO_PREVIEW_SESSION",
                ..
            }
        ));

        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        let error =
            stop_at(&ledger, PROJECT, &json!({ "taskId": TASK }), 1_011).expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Conflict {
                code: "PREVIEW_NOT_LAUNCHED",
                ..
            }
        ));

        observe_to_validating(&ledger);
        let stopped =
            stop_at(&ledger, PROJECT, &json!({ "taskId": TASK }), 1_020).expect("stopped");
        assert_eq!(stopped["preview"]["stage"], "STALE");
        assert_eq!(stopped["preview"]["authorityState"], "STALE");
        assert_eq!(stopped["preview"]["launch"]["lifecycle"], "STOPPED");
        assert_eq!(stopped["stoppedLaunchSessionId"], "launch-1");

        let error =
            stop_at(&ledger, PROJECT, &json!({ "taskId": TASK }), 1_021).expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Conflict {
                code: "PREVIEW_ALREADY_STOPPED",
                ..
            }
        ));
    }

    #[test]
    fn promote_admits_a_current_candidate_through_the_gate() {
        let (ledger, _session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        observe_to_validating(&ledger);
        let required = record_profile(&ledger, "emulator-1", "preview-rev-1");

        let promoted = promote_at(
            &ledger,
            PROJECT,
            &promote_payload("preview-rev-1", required.clone()),
            1_020,
        )
        .expect("promoted");
        assert_eq!(promoted["preview"]["stage"], "PROMOTED_CURRENT");
        assert_eq!(promoted["preview"]["authorityState"], "CONNECTED");
        assert_eq!(promoted["decision"]["outcome"], "PASS");
        assert_eq!(
            promoted["preview"]["lastKnownGoodPreviewRevisionId"],
            "preview-rev-1"
        );
        assert_eq!(
            promoted["decision"]["evidenceIds"].as_array().map(Vec::len),
            Some(5)
        );

        // The promoted session refuses a second promotion: the candidate is
        // already current and connected.
        let error = promote_at(
            &ledger,
            PROJECT,
            &promote_payload("preview-rev-1", required),
            1_021,
        )
        .expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Conflict {
                code: "PREVIEW_NOT_VALIDATING",
                ..
            }
        ));
    }

    #[test]
    fn promote_never_promotes_a_non_current_candidate() {
        // A candidate whose evidence names another emulator device is stale.
        let (ledger, _session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        observe_to_validating(&ledger);
        let required = record_profile(&ledger, "emulator-2", "preview-rev-1");
        let error = promote_at(
            &ledger,
            PROJECT,
            &promote_payload("preview-rev-1", required),
            1_020,
        )
        .expect_err("refused");
        assert_eq!(error.code(), "STALE_IDENTITY");
        assert_eq!(
            preview_session(&ledger, PROJECT, TASK)
                .expect("session")
                .expect("present")
                .stage,
            "VALIDATING",
            "a refused promotion leaves the candidate where it was"
        );

        // A promotion that names another revision is refused before the gate.
        let (ledger, _session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        observe_to_validating(&ledger);
        let required = record_profile(&ledger, "emulator-1", "preview-rev-1");
        let error = promote_at(
            &ledger,
            PROJECT,
            &promote_payload("preview-rev-2", required),
            1_020,
        )
        .expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Conflict {
                code: "PREVIEW_REVISION_CHANGED",
                ..
            }
        ));
    }

    #[test]
    fn promote_without_evidence_is_refused_with_missing_evidence() {
        let (ledger, _session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        observe_to_validating(&ledger);
        let error = promote_at(
            &ledger,
            PROJECT,
            &promote_payload("preview-rev-1", json!({})),
            1_020,
        )
        .expect_err("refused");
        assert_eq!(error.code(), "MISSING_EVIDENCE");

        let error = promote_at(
            &ledger,
            PROJECT,
            &json!({ "taskId": TASK, "previewRevisionId": "preview-rev-1" }),
            1_020,
        )
        .expect_err("refused");
        assert_eq!(error.code(), "MISSING_FIELD");
    }

    #[test]
    fn promote_before_validation_is_refused() {
        let (ledger, _session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        let required = record_profile(&ledger, "emulator-1", "preview-rev-1");
        let error = promote_at(
            &ledger,
            PROJECT,
            &promote_payload("preview-rev-1", required),
            1_020,
        )
        .expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Conflict {
                code: "PREVIEW_NOT_VALIDATING",
                ..
            }
        ));
    }

    #[test]
    fn an_observation_the_state_machine_does_not_allow_is_a_typed_refusal() {
        let (ledger, _session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        record_device_observation(
            &ledger,
            PROJECT,
            TASK,
            &DeviceObservation::BuildObserved,
            1_011,
        )
        .expect("build observed");
        // A second build observation is not a legal edge.
        let error = record_device_observation(
            &ledger,
            PROJECT,
            TASK,
            &DeviceObservation::BuildObserved,
            1_012,
        )
        .expect_err("refused");
        assert_eq!(error.code(), "PREVIEW_TRANSITION_REFUSED");

        // And there is no session to observe before a start.
        let error = record_device_observation(
            &ledger,
            "project-b",
            TASK,
            &DeviceObservation::BuildObserved,
            1_013,
        )
        .expect_err("refused");
        assert_eq!(error.code(), "NO_PREVIEW_SESSION");
    }

    #[test]
    fn a_promoted_session_survives_a_reopened_ledger() {
        let path =
            std::env::temp_dir().join(format!("nirman-preview-session-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let ledger = Ledger::open(&path).expect("ledger");
            TaskScheduler::new(&ledger)
                .start(PROJECT, TASK, "build a notes app")
                .expect("task");
            record_managed_device_session(
                &ledger,
                &ManagedDeviceSession {
                    project_id: PROJECT.to_owned(),
                    device_id: "emulator-1".to_owned(),
                    emulator_session_id: "emulator-session-1".to_owned(),
                    api_level: 34,
                    started_at: 1_000,
                    ended_at: None,
                },
            )
            .expect("device session");
            start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
            observe_to_validating(&ledger);
            let required = record_profile(&ledger, "emulator-1", "preview-rev-1");
            promote_at(
                &ledger,
                PROJECT,
                &promote_payload("preview-rev-1", required),
                1_020,
            )
            .expect("promoted");
        }

        let ledger = Ledger::open(&path).expect("reopen");
        let restored = preview_session(&ledger, PROJECT, TASK)
            .expect("session")
            .expect("present");
        assert_eq!(restored.stage, "PROMOTED_CURRENT");
        assert_eq!(restored.authority_state.as_deref(), Some("CONNECTED"));
        let last_known_good = restored.last_known_good.clone().expect("last known good");
        assert_eq!(last_known_good.preview_revision_id, "preview-rev-1");
        assert_eq!(last_known_good.evidence_ids.len(), 5);
        // The evidence the promotion rests on is durable too.
        let graph = crate::evidence_projection::evidence_graph(&ledger, PROJECT).expect("graph");
        assert!(graph.record(&EvidenceId::new("evidence-install")).is_some());
        // Rebuilding the coordinator from the durable record must succeed: the
        // restored session is the one the machine can carry forward.
        assert_eq!(
            restore(&restored).expect("restored coordinator").stage(),
            PreviewStage::PromotedCurrent
        );
        let _ = std::fs::remove_file(&path);
    }

    /// The projected fields of the newest event of one type.
    fn last_event(ledger: &Ledger, event_type: &str) -> Value {
        ledger
            .events_after(PROJECT, 0)
            .expect("events")
            .into_iter()
            .rfind(|event| event.event_type == event_type)
            .map(|event| event.payload)
            .expect("a committed event")
    }

    #[test]
    fn a_start_event_carries_the_build_identity_a_projection_must_expose() {
        let (ledger, _session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");

        let payload = last_event(&ledger, PREVIEW_START_EVENT);
        // The accepted build identity is durable in the committed event, so a
        // later `preview.start` or `preview.promote` is bindable from it.
        assert_eq!(payload["taskId"], TASK);
        assert_eq!(payload["previewRevisionId"], "preview-rev-1");
        assert_eq!(payload["previewId"], "preview-rev-1");
        assert_eq!(payload["requestId"], "request-preview-rev-1");
        assert_eq!(payload["projectRevisionId"], "project-rev-1");
        assert_eq!(payload["checkpointId"], "checkpoint-1");
        assert_eq!(payload["sourceFingerprint"], "source-1");
        assert_eq!(payload["assetManifestVersion"], "assets-1");
        assert_eq!(payload["technologyPlanVersion"], "toolchain-1");
        assert_eq!(payload["androidProfile"], "API_34_PHONE");
        assert_eq!(payload["artifactId"], "artifact-1");
        assert_eq!(payload["artifactFingerprint"], "fingerprint-1");
        assert_eq!(payload["buildIdentity"], "build-1");
        assert_eq!(payload["previewAuthorityState"], "REQUESTED");
        assert_eq!(payload["truthLabel"], "PREDICTED");
        assert_eq!(payload["deviceId"], "emulator-1");
        assert_eq!(payload["emulatorSessionId"], "emulator-session-1");
        // The record the restart reads back is still there, unchanged.
        assert_eq!(payload["session"]["stage"], "REQUEST_AUTHORIZED");
        assert_eq!(payload["session"]["request"]["buildIdentity"], "build-1");
    }

    #[test]
    fn every_preview_event_reports_its_own_state_and_a_restart_replays_it() {
        let path = std::env::temp_dir().join(format!(
            "nirman-preview-projection-{}-{}.db",
            std::process::id(),
            now_epoch_seconds()
        ));
        let expected = {
            let ledger = Ledger::open(&path).expect("ledger");
            record_managed_device_session(
                &ledger,
                &ManagedDeviceSession {
                    project_id: PROJECT.to_owned(),
                    device_id: "emulator-1".to_owned(),
                    emulator_session_id: "emulator-session-1".to_owned(),
                    api_level: 34,
                    started_at: 1_000,
                    ended_at: None,
                },
            )
            .expect("device session");
            TaskScheduler::new(&ledger)
                .start(PROJECT, TASK, "build a notes app")
                .expect("task");
            start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
            observe_to_validating(&ledger);
            let required = record_profile(&ledger, "emulator-1", "preview-rev-1");
            promote_at(
                &ledger,
                PROJECT,
                &promote_payload("preview-rev-1", required),
                1_020,
            )
            .expect("promoted");

            let observation = last_event(&ledger, PREVIEW_OBSERVATION_EVENT);
            assert_eq!(observation["stage"], "VALIDATING");
            assert_eq!(observation["previewAuthorityState"], "OBSERVING");
            let promoted = last_event(&ledger, PREVIEW_PROMOTE_EVENT);
            assert_eq!(promoted["stage"], "PROMOTED_CURRENT");
            assert_eq!(promoted["previewAuthorityState"], "CONNECTED");
            assert_eq!(promoted["truthLabel"], "VERIFIED");
            assert_eq!(
                promoted["lastKnownGood"]["previewRevisionId"],
                "preview-rev-1"
            );
            assert_eq!(promoted["evidenceIds"].as_array().map(Vec::len), Some(5));
            promoted
        };

        // A restart replays the same projection from the durable events.
        let ledger = Ledger::open(&path).expect("reopen");
        let replayed = last_event(&ledger, PREVIEW_PROMOTE_EVENT);
        assert_eq!(replayed, expected);
        let _ = std::fs::remove_file(&path);
    }

    struct FakeDeviceAdapter {
        record: nirman_android::device::AndroidDeviceAdapterRecord,
        obs: nirman_android::device::DeviceOperationObservation,
        /// The step that fails and the device's own failure text, when set.
        failure: Option<(&'static str, &'static str)>,
    }

    impl FakeDeviceAdapter {
        fn new() -> Self {
            Self {
                record: nirman_android::device::AndroidDeviceAdapterRecord::emulator(
                    "fake-emulator",
                    "1.0.0",
                ),
                obs: nirman_android::device::DeviceOperationObservation {
                    adapter_id: "fake-emulator".to_owned(),
                    adapter_version: "1.0.0".to_owned(),
                    device_id: "emulator-1".to_owned(),
                    device_session_id: "emulator-session-1".to_owned(),
                    runtime_session_id: "runtime-1".to_owned(),
                    environment_fingerprint: "api-34".to_owned(),
                    application_state_fingerprint: "app-state-1".to_owned(),
                    evidence_references: Vec::new(),
                    failure_classification: String::new(),
                    invalidation_dependencies: Vec::new(),
                },
                failure: None,
            }
        }

        /// A test double whose `step` ("acquire", "ready", "install", or
        /// "launch") fails with the device adapter's own error text.
        fn failing_at(step: &'static str, message: &'static str) -> Self {
            Self {
                failure: Some((step, message)),
                ..Self::new()
            }
        }

        fn fails_at(&self, step: &str) -> Option<nirman_android::device::DeviceAdapterError> {
            match self.failure {
                Some((failed_step, message)) if failed_step == step => {
                    let kind = match step {
                        "acquire" => nirman_android::device::DeviceAdapterErrorKind::Acquisition,
                        "ready" => nirman_android::device::DeviceAdapterErrorKind::Unavailable,
                        "install" => nirman_android::device::DeviceAdapterErrorKind::Install,
                        _ => nirman_android::device::DeviceAdapterErrorKind::Launch,
                    };
                    Some(nirman_android::device::DeviceAdapterError::new(
                        kind, message,
                    ))
                }
                _ => None,
            }
        }
    }

    impl AndroidDeviceAdapter for FakeDeviceAdapter {
        fn record(&self) -> &nirman_android::device::AndroidDeviceAdapterRecord {
            &self.record
        }
        fn observation(&self) -> &nirman_android::device::DeviceOperationObservation {
            &self.obs
        }
        fn enumerate(
            &mut self,
        ) -> Result<
            nirman_android::device::DeviceEnumerationResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn acquire(
            &mut self,
            descriptor: DeviceDescriptor,
        ) -> Result<
            nirman_android::device::DeviceAcquisitionResult,
            nirman_android::device::DeviceAdapterError,
        > {
            if let Some(error) = self.fails_at("acquire") {
                return Err(error);
            }
            Ok(nirman_android::device::DeviceAcquisitionResult {
                observation: self.obs.clone(),
                device_id: descriptor.device_id,
                device_session_id: "emulator-session-1".to_owned(),
                runtime_session_id: "runtime-1".to_owned(),
                environment_fingerprint: "api-34".to_owned(),
                api_level: descriptor.api_level.unwrap_or(34),
                abi_family: nirman_android::device::AbiFamily::X86_64,
            })
        }
        fn prepare(
            &mut self,
        ) -> Result<
            nirman_android::device::DevicePreparationResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn boot(
            &mut self,
        ) -> Result<
            nirman_android::device::DeviceBootResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn wait_ready(
            &mut self,
            _timeout_ms: u64,
        ) -> Result<
            nirman_android::device::DeviceReadyResult,
            nirman_android::device::DeviceAdapterError,
        > {
            if let Some(error) = self.fails_at("ready") {
                return Err(error);
            }
            Ok(nirman_android::device::DeviceReadyResult {
                observation: self.obs.clone(),
                ready: true,
                ready_timestamp: 1_012_000,
                health_observation: "boot_completed=1".to_owned(),
            })
        }
        fn install(
            &mut self,
            _apk_path: &str,
        ) -> Result<
            nirman_android::device::DeviceInstallResult,
            nirman_android::device::DeviceAdapterError,
        > {
            if let Some(error) = self.fails_at("install") {
                return Err(error);
            }
            Ok(nirman_android::device::DeviceInstallResult {
                observation: self.obs.clone(),
                installed: true,
                install_timestamp: 1_015_000,
                package_id: "com.example.app".to_owned(),
            })
        }
        fn uninstall(
            &mut self,
            _package_id: &str,
        ) -> Result<
            nirman_android::device::DeviceUninstallResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn launch(
            &mut self,
            _package_id: &str,
            _activity: &str,
        ) -> Result<
            nirman_android::device::DeviceLaunchResult,
            nirman_android::device::DeviceAdapterError,
        > {
            if let Some(error) = self.fails_at("launch") {
                return Err(error);
            }
            Ok(nirman_android::device::DeviceLaunchResult {
                observation: self.obs.clone(),
                launched: true,
                launch_timestamp: 1_016_000,
                process_id: 4242,
            })
        }
        fn force_stop(
            &mut self,
            _package_id: &str,
        ) -> Result<
            nirman_android::device::DeviceForceStopResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn reload(
            &mut self,
        ) -> Result<
            nirman_android::device::DeviceReloadResult,
            nirman_android::device::DeviceAdapterError,
        > {
            Ok(nirman_android::device::DeviceReloadResult {
                observation: self.obs.clone(),
                reloaded: true,
                reload_timestamp: 1_017_000,
            })
        }
        fn interact(
            &mut self,
            _input: nirman_android::device::InteractionInput,
        ) -> Result<
            nirman_android::device::DeviceInteractionResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn set_orientation(
            &mut self,
            _orientation: nirman_android::device::ScreenOrientation,
        ) -> Result<
            nirman_android::device::DeviceOrientationResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn set_network_state(
            &mut self,
            _state: nirman_android::device::NetworkState,
        ) -> Result<
            nirman_android::device::DeviceNetworkStateResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn send_to_background(
            &mut self,
            _package_id: &str,
            _duration_ms: u64,
        ) -> Result<
            nirman_android::device::DeviceBackgroundResult,
            nirman_android::device::DeviceAdapterError,
        > {
            Ok(nirman_android::device::DeviceBackgroundResult {
                observation: self.obs.clone(),
                process_survived: true,
                resumed_activity: "com.example.app/.MainActivity".to_owned(),
                screenshot_ref: "screenshot-ref-1".to_owned(),
            })
        }
        fn seed_clock(
            &mut self,
            _iso_time: &str,
        ) -> Result<
            nirman_android::device::DeviceClockSeedResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn advance_clock(
            &mut self,
            _duration_ms: u64,
        ) -> Result<
            nirman_android::device::DeviceClockAdvanceResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn wait_for(
            &mut self,
            _condition: nirman_android::device::WaitCondition,
            _timeout_ms: u64,
        ) -> Result<
            nirman_android::device::DeviceWaitResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn run_instrumentation(
            &mut self,
            _package_id: &str,
            _test_package_id: &str,
        ) -> Result<
            nirman_android::device::InstrumentationResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn capture_screenshot(
            &mut self,
        ) -> Result<
            nirman_android::device::ScreenshotResult,
            nirman_android::device::DeviceAdapterError,
        > {
            Ok(nirman_android::device::ScreenshotResult {
                observation: self.obs.clone(),
                screenshot_id: "screenshot-1".to_owned(),
                screenshot_ref: "screenshot-ref-1".to_owned(),
                captured_at: 1_018_000,
                device_state_fingerprint: "device-fp-1".to_owned(),
            })
        }
        fn capture_ui_hierarchy(
            &mut self,
        ) -> Result<
            nirman_android::device::UiHierarchyResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn collect_logcat(
            &mut self,
            _filter: &str,
            _since: &str,
        ) -> Result<nirman_android::device::LogcatResult, nirman_android::device::DeviceAdapterError>
        {
            unreachable!()
        }
        fn collect_crash(
            &mut self,
        ) -> Result<nirman_android::device::CrashResult, nirman_android::device::DeviceAdapterError>
        {
            unreachable!()
        }
        fn collect_permission_state(
            &mut self,
        ) -> Result<
            nirman_android::device::PermissionStateResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn collect_notifications(
            &mut self,
            _package_id: &str,
        ) -> Result<
            nirman_android::device::NotificationCollectionResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn reset(
            &mut self,
        ) -> Result<
            nirman_android::device::DeviceResetResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn snapshot(
            &mut self,
        ) -> Result<
            nirman_android::device::DeviceSnapshotResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn restore(
            &mut self,
            _snapshot_id: &str,
        ) -> Result<
            nirman_android::device::DeviceRestoreResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
        fn release(
            &mut self,
        ) -> Result<
            nirman_android::device::DeviceReleaseResult,
            nirman_android::device::DeviceAdapterError,
        > {
            unreachable!()
        }
    }

    #[test]
    fn device_adapter_drives_preview_to_observed_with_evidence_and_gates() {
        let (ledger, session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        let mut adapter = FakeDeviceAdapter::new();
        let descriptor = DeviceDescriptor {
            device_id: session.device_id.clone(),
            kind: nirman_android::device::DeviceKind::Emulator,
            api_level: Some(34),
            abi_family: Some(nirman_android::device::AbiFamily::X86_64),
            form_factor: "phone".to_owned(),
        };
        let observed = execute_device_pipeline_with(
            &ledger,
            PROJECT,
            TASK,
            "preview-rev-1",
            &mut adapter,
            descriptor,
            "/tmp/app-debug.apk",
            "com.example.app",
            ".MainActivity",
            1_016,
        )
        .expect("device pipeline");

        assert_eq!(observed.stage, "RUNNING_OBSERVED");
        assert_eq!(observed.authority_state.as_deref(), Some("OBSERVING"));

        let gates = ledger
            .list_build_gates(PROJECT, TASK, Some("project-rev-1"))
            .expect("gates");
        assert!(
            gates
                .iter()
                .any(|g| g.stage == GateStage::Install && g.is_verified_with_evidence())
        );
        assert!(
            gates
                .iter()
                .any(|g| g.stage == GateStage::Launch && g.is_verified_with_evidence())
        );
    }

    struct FakeProvisioner {
        result: Result<ProvisionedEmulator, String>,
    }

    impl ManagedEmulatorProvisioner for FakeProvisioner {
        fn provision(
            &mut self,
            _project_id: &str,
            _api_level: u32,
        ) -> Result<ProvisionedEmulator, String> {
            self.result.clone()
        }

        fn release(&mut self, _project_id: &str) -> bool {
            false
        }
    }

    #[test]
    fn preview_start_provisions_a_managed_emulator_when_none_is_live() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        TaskScheduler::new(&ledger)
            .start(PROJECT, TASK, "build a notes app")
            .expect("task");
        let mut provisioner = FakeProvisioner {
            result: Ok(ProvisionedEmulator {
                device_id: "emulator-7".to_owned(),
                api_level: 34,
            }),
        };
        let mut payload = start_payload("preview-rev-1");
        payload["provisionManagedEmulator"] = json!(true);
        start_at_with(&ledger, PROJECT, &payload, 1_010, &mut provisioner)
            .expect("preview starts on the provisioned emulator");
        let sessions = managed_device_sessions(&ledger, PROJECT).expect("sessions");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].device_id, "emulator-7");
        assert_eq!(sessions[0].api_level, 34);
    }

    #[test]
    fn preview_start_reports_an_unprovisionable_emulator_as_unavailable() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        TaskScheduler::new(&ledger)
            .start(PROJECT, TASK, "build a notes app")
            .expect("task");
        let mut provisioner = FakeProvisioner {
            result: Err("no Android SDK found".to_owned()),
        };
        let mut payload = start_payload("preview-rev-1");
        payload["provisionManagedEmulator"] = json!(true);
        let error = start_at_with(&ledger, PROJECT, &payload, 1_010, &mut provisioner)
            .expect_err("no emulator means no preview");
        assert_eq!(error.code(), "MANAGED_EMULATOR_UNAVAILABLE");
    }

    #[test]
    fn post_launch_runtime_gates_are_recorded_verified_with_evidence() {
        let (ledger, session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        let mut adapter = FakeDeviceAdapter::new();
        let descriptor = DeviceDescriptor {
            device_id: session.device_id.clone(),
            kind: nirman_android::device::DeviceKind::Emulator,
            api_level: Some(34),
            abi_family: Some(nirman_android::device::AbiFamily::X86_64),
            form_factor: "phone".to_owned(),
        };
        execute_device_pipeline_with(
            &ledger,
            PROJECT,
            TASK,
            "preview-rev-1",
            &mut adapter,
            descriptor,
            "/tmp/app-debug.apk",
            "com.example.app",
            ".MainActivity",
            1_016,
        )
        .expect("device pipeline");

        let gates = ledger
            .list_build_gates(PROJECT, TASK, Some("project-rev-1"))
            .expect("gates");
        for stage in [
            GateStage::RuntimeValidation,
            GateStage::PlatformSpecificValidation,
            GateStage::RecoveryValidation,
        ] {
            assert!(
                gates
                    .iter()
                    .any(|g| g.stage == stage && g.is_verified_with_evidence()),
                "stage {} must be recorded VERIFIED with evidence",
                stage.as_str()
            );
        }
    }

    #[test]
    fn device_loss_invalidates_device_bound_preview_and_gates() {
        let (ledger, session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        let mut adapter = FakeDeviceAdapter::new();
        let descriptor = DeviceDescriptor {
            device_id: session.device_id.clone(),
            kind: nirman_android::device::DeviceKind::Emulator,
            api_level: Some(34),
            abi_family: Some(nirman_android::device::AbiFamily::X86_64),
            form_factor: "phone".to_owned(),
        };
        execute_device_pipeline_with(
            &ledger,
            PROJECT,
            TASK,
            "preview-rev-1",
            &mut adapter,
            descriptor.clone(),
            "/tmp/app-debug.apk",
            "com.example.app",
            ".MainActivity",
            1_016,
        )
        .expect("device pipeline");

        invalidate_on_device_loss(
            &ledger,
            PROJECT,
            TASK,
            &session.emulator_session_id,
            "emulator process terminated",
            1_020,
        )
        .expect("invalidate");

        let preview = preview_session(&ledger, PROJECT, TASK)
            .expect("session")
            .expect("exists");
        assert_eq!(preview.stage, "INVALIDATED");
        assert_eq!(
            preview.invalidated_reason.as_deref(),
            Some("emulator process terminated")
        );
        let gates = ledger
            .list_build_gates(PROJECT, TASK, Some("project-rev-1"))
            .expect("gates");
        assert!(gates.is_empty());

        let err = execute_device_pipeline_with(
            &ledger,
            PROJECT,
            TASK,
            "preview-rev-1",
            &mut adapter,
            descriptor,
            "/tmp/app-debug.apk",
            "com.example.app",
            ".MainActivity",
            1_025,
        )
        .expect_err("lost session must block device pipeline");
        assert!(matches!(
            err,
            CoordinationError::Capability {
                code: "DEVICE_SESSION_LOST",
                ..
            }
        ));
    }

    #[test]
    fn start_requires_an_authorized_workspace_root() {
        let (ledger, _session) = fixture();
        let mut missing = start_payload("preview-rev-1");
        missing
            .as_object_mut()
            .expect("object")
            .remove("workspaceRoot");
        let error = start_at(&ledger, PROJECT, &missing, 1_010).expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Invalid { .. } | CoordinationError::Conflict { .. }
        ));
        let mut blank = start_payload("preview-rev-1");
        blank["workspaceRoot"] = json!("  ");
        let error = start_at(&ledger, PROJECT, &blank, 1_010).expect_err("refused");
        assert!(matches!(
            error,
            CoordinationError::Invalid { .. } | CoordinationError::Conflict { .. }
        ));
        assert!(
            preview_session(&ledger, PROJECT, TASK)
                .expect("session")
                .is_none()
        );
    }

    #[test]
    fn duplicate_and_out_of_order_observations_are_refused_without_corrupting_the_session() {
        let (ledger, _session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        record_device_observation(
            &ledger,
            PROJECT,
            TASK,
            &DeviceObservation::BuildObserved,
            1_011,
        )
        .expect("build observed");
        let after_build = preview_session(&ledger, PROJECT, TASK)
            .expect("session")
            .expect("exists");

        // A duplicate delivery of the same event is a typed refusal, never a
        // second transition.
        let duplicate = record_device_observation(
            &ledger,
            PROJECT,
            TASK,
            &DeviceObservation::BuildObserved,
            1_012,
        )
        .expect_err("duplicate refused");
        assert!(matches!(
            duplicate,
            CoordinationError::Conflict {
                code: "PREVIEW_TRANSITION_REFUSED",
                ..
            }
        ));

        // Out-of-order delivery: a running observation before the install is
        // refused, and the recorded session continues from the same state.
        let early = record_device_observation(
            &ledger,
            PROJECT,
            TASK,
            &DeviceObservation::RunningObserved {
                application_process_id: "process-1".to_owned(),
                runtime_observation_id: "runtime-observation-1".to_owned(),
                application_state_fingerprint: "app-state-1".to_owned(),
            },
            1_013,
        )
        .expect_err("out-of-order refused");
        assert!(matches!(early, CoordinationError::Conflict { .. }));
        let unchanged = preview_session(&ledger, PROJECT, TASK)
            .expect("session")
            .expect("exists");
        assert_eq!(unchanged.stage, after_build.stage);
        assert_eq!(unchanged.cursor, after_build.cursor);

        record_device_observation(
            &ledger,
            PROJECT,
            TASK,
            &DeviceObservation::InstallObserved {
                launch_session_id: "launch-1".to_owned(),
                external_effect_id: "effect-1".to_owned(),
                runtime_observation_id: "runtime-observation-1".to_owned(),
                device_state_fingerprint: "device-state-1".to_owned(),
            },
            1_014,
        )
        .expect("install observed");
        // A conflicting duplicate at the same stage is refused and keeps the
        // first launch identity.
        let conflicting = record_device_observation(
            &ledger,
            PROJECT,
            TASK,
            &DeviceObservation::InstallObserved {
                launch_session_id: "launch-2".to_owned(),
                external_effect_id: "effect-2".to_owned(),
                runtime_observation_id: "runtime-observation-2".to_owned(),
                device_state_fingerprint: "device-state-2".to_owned(),
            },
            1_015,
        )
        .expect_err("conflicting duplicate refused");
        assert!(matches!(
            conflicting,
            CoordinationError::Conflict {
                code: "PREVIEW_TRANSITION_REFUSED",
                ..
            }
        ));
        let session = preview_session(&ledger, PROJECT, TASK)
            .expect("session")
            .expect("exists");
        // Accepting the install observation starts the launch, so the session is
        // at LAUNCHING with the first launch identity intact.
        assert_eq!(session.stage, "LAUNCHING");
        assert_eq!(
            session
                .launch
                .as_ref()
                .map(|launch| launch.launch_session_id.as_str()),
            Some("launch-1")
        );
    }

    #[test]
    fn stale_preview_revision_is_refused_before_the_device_pipeline_runs() {
        let (ledger, session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-2"), 1_010).expect("started");
        let mut adapter = FakeDeviceAdapter::new();
        let descriptor = DeviceDescriptor {
            device_id: session.device_id.clone(),
            kind: nirman_android::device::DeviceKind::Emulator,
            api_level: Some(34),
            abi_family: Some(nirman_android::device::AbiFamily::X86_64),
            form_factor: "phone".to_owned(),
        };
        let error = execute_device_pipeline_with(
            &ledger,
            PROJECT,
            TASK,
            "preview-rev-1",
            &mut adapter,
            descriptor,
            "/tmp/app-debug.apk",
            "com.example.app",
            ".MainActivity",
            1_016,
        )
        .expect_err("stale revision refused");
        assert!(matches!(
            error,
            CoordinationError::Conflict {
                code: "PREVIEW_REVISION_CHANGED",
                ..
            }
        ));
        let session = preview_session(&ledger, PROJECT, TASK)
            .expect("session")
            .expect("exists");
        assert_eq!(session.preview_revision_id, "preview-rev-2");
        assert_eq!(session.stage, "REQUEST_AUTHORIZED");
    }

    #[test]
    fn device_pipeline_evidence_and_gates_carry_unique_monotonic_ids_and_lineage() {
        let (ledger, session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        let mut adapter = FakeDeviceAdapter::new();
        let descriptor = DeviceDescriptor {
            device_id: session.device_id.clone(),
            kind: nirman_android::device::DeviceKind::Emulator,
            api_level: Some(34),
            abi_family: Some(nirman_android::device::AbiFamily::X86_64),
            form_factor: "phone".to_owned(),
        };
        execute_device_pipeline_with(
            &ledger,
            PROJECT,
            TASK,
            "preview-rev-1",
            &mut adapter,
            descriptor,
            "/tmp/app-debug.apk",
            "com.example.app",
            ".MainActivity",
            1_016,
        )
        .expect("device pipeline");

        let evidence = preview_sync_evidence_records(&ledger, PROJECT, TASK).expect("evidence");
        assert!(evidence.len() >= 4, "one record per displayed stage");
        for (index, record) in evidence.iter().enumerate() {
            assert_eq!(record.project_id, PROJECT);
            assert_eq!(record.task_id, TASK);
            assert_eq!(record.preview_revision_id, "preview-rev-1");
            assert_eq!(record.project_revision_id, "project-rev-1");
            assert_eq!(record.checkpoint_id, "checkpoint-1");
            assert!(
                record.branch_id.is_empty(),
                "an absent branchId is carried as absent, not asserted"
            );
            assert_eq!(record.device_id, session.device_id);
            assert_eq!(record.artifact_fingerprint, "fingerprint-1");
            assert!(record.event_sequence_start <= record.event_sequence_end);
            assert!(record.projection_revision > 0);
            assert!(!record.truth.is_empty());
            assert!(!record.evidence_id.is_empty());
            if index > 0 {
                assert!(record.event_sequence_end > evidence[index - 1].event_sequence_end);
                assert_eq!(
                    record.event_sequence_start,
                    evidence[index - 1].event_sequence_end + 1
                );
            }
        }
        let first = evidence.first().expect("first");
        assert!(
            first.evidence_refs.is_empty(),
            "no evidence precedes the start stage"
        );
        assert!(
            first.validation_refs.is_empty(),
            "no gate precedes the start stage"
        );
        assert!(
            first.runtime_session_id.is_none(),
            "no runtime observation exists at start"
        );
        let last = evidence.last().expect("last");
        assert!(
            last.evidence_refs
                .iter()
                .any(|id| id.starts_with("evidence-launch-")),
            "launch evidence is referenced: {:?}",
            last.evidence_refs
        );
        assert!(
            last.validation_refs
                .iter()
                .any(|id| id.starts_with("gate-launch-")),
            "launch gate is referenced: {:?}",
            last.validation_refs
        );
        // Install evidence and its gate stay in the record whose covered window
        // produced them; they are not copied into every later record.
        let install_record = evidence
            .iter()
            .find(|record| {
                record
                    .evidence_refs
                    .iter()
                    .any(|id| id.starts_with("evidence-install-"))
            })
            .expect("install evidence is referenced");
        assert!(
            install_record
                .validation_refs
                .iter()
                .any(|id| id.starts_with("gate-install-")),
            "install gate is referenced beside its evidence"
        );
        assert!(
            !last
                .evidence_refs
                .iter()
                .any(|id| id.starts_with("evidence-install-")),
            "install evidence is outside the last record's window"
        );
        assert!(
            !last
                .validation_refs
                .iter()
                .any(|id| id.starts_with("gate-install-")),
            "install gate is outside the last record's window"
        );
        assert!(!last.state_fingerprints.is_empty());
        assert!(!last.observation_refs.is_empty());
        assert!(
            last.runtime_session_id
                .as_deref()
                .is_some_and(|id| !id.is_empty()),
            "a runtime observation binds runtimeSessionId"
        );
        let mut ids = last.evidence_refs.clone();
        ids.extend(last.validation_refs.clone());
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), ids.len(), "ids collide: {ids:?}");
        assert!(
            [
                "PREDICTED",
                "SIMULATED",
                "REQUESTED",
                "OBSERVED",
                "VERIFIED",
                "STALE",
                "INVALIDATED"
            ]
            .contains(&last.truth.as_str()),
            "truth token is canonical: {}",
            last.truth
        );
    }

    #[test]
    fn device_loss_invalidates_sync_evidence_with_lineage_and_preserves_the_record_history() {
        let (ledger, session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        let mut adapter = FakeDeviceAdapter::new();
        let descriptor = DeviceDescriptor {
            device_id: session.device_id.clone(),
            kind: nirman_android::device::DeviceKind::Emulator,
            api_level: Some(34),
            abi_family: Some(nirman_android::device::AbiFamily::X86_64),
            form_factor: "phone".to_owned(),
        };
        execute_device_pipeline_with(
            &ledger,
            PROJECT,
            TASK,
            "preview-rev-1",
            &mut adapter,
            descriptor.clone(),
            "/tmp/app-debug.apk",
            "com.example.app",
            ".MainActivity",
            1_016,
        )
        .expect("device pipeline");
        let before = preview_sync_evidence_records(&ledger, PROJECT, TASK).expect("evidence");
        let prior_ids: Vec<String> = before.iter().map(|r| r.evidence_id.clone()).collect();

        invalidate_on_device_loss(
            &ledger,
            PROJECT,
            TASK,
            &session.emulator_session_id,
            "emulator process terminated",
            1_020,
        )
        .expect("invalidate");

        let after = preview_sync_evidence_records(&ledger, PROJECT, TASK).expect("evidence");
        assert_eq!(after.len(), before.len() + 1);
        let invalidation = after.last().expect("invalidation evidence");
        assert_eq!(invalidation.truth, "INVALIDATED");
        for id in &prior_ids {
            assert!(
                invalidation.invalidated_evidence_ids.contains(id),
                "prior evidence {id} is invalidated"
            );
        }
        assert!(
            invalidation
                .invalidated_evidence_ids
                .iter()
                .any(|id| id.starts_with("evidence-install-"))
        );

        // A late device observation after the loss cannot revive the session.
        let late = record_device_observation(
            &ledger,
            PROJECT,
            TASK,
            &DeviceObservation::Validating,
            1_021,
        )
        .expect_err("late observation refused");
        assert!(matches!(
            late,
            CoordinationError::Conflict {
                code: "PREVIEW_TRANSITION_REFUSED",
                ..
            }
        ));
        let session_after = preview_session(&ledger, PROJECT, TASK)
            .expect("session")
            .expect("exists");
        assert_eq!(session_after.stage, "INVALIDATED");
        assert_eq!(
            session_after.invalidated_reason.as_deref(),
            Some("emulator process terminated")
        );
        // The recorded history is append-only: the replay is deterministic.
        assert_eq!(
            preview_sync_evidence_records(&ledger, PROJECT, TASK).expect("replay"),
            after
        );
    }

    #[test]
    fn failed_candidate_is_restartable_and_sync_evidence_records_each_attempt() {
        let (ledger, _session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        observe_to_validating(&ledger);
        record_device_observation(
            &ledger,
            PROJECT,
            TASK,
            &DeviceObservation::FailedCandidate,
            1_020,
        )
        .expect("failed candidate");
        let failed = preview_session(&ledger, PROJECT, TASK)
            .expect("session")
            .expect("exists");
        assert_eq!(failed.stage, "FAILED_CANDIDATE");
        let evidence = preview_sync_evidence_records(&ledger, PROJECT, TASK).expect("evidence");
        assert!(evidence.len() >= 6);
        // The failed candidate is replaced by a new revision (restartable).
        let restarted =
            start_at(&ledger, PROJECT, &start_payload("preview-rev-2"), 1_030).expect("restarted");
        assert_eq!(restarted["preview"]["previewRevisionId"], "preview-rev-2");
        let after = preview_sync_evidence_records(&ledger, PROJECT, TASK).expect("evidence");
        assert!(after.len() > evidence.len());
        assert_eq!(
            after.last().expect("last").preview_revision_id,
            "preview-rev-2"
        );
    }

    #[test]
    fn promotion_records_promotion_ref_and_device_loss_keeps_last_known_good() {
        let (ledger, session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        observe_to_validating(&ledger);
        let required = record_profile(&ledger, &session.device_id, "preview-rev-1");
        promote_at(
            &ledger,
            PROJECT,
            &promote_payload("preview-rev-1", required),
            1_020,
        )
        .expect("promoted");
        let evidence = preview_sync_evidence_records(&ledger, PROJECT, TASK).expect("evidence");
        let last = evidence.last().expect("last");
        assert_eq!(last.truth, "VERIFIED");
        assert_eq!(
            last.promotion_record_ref.as_deref(),
            Some(format!("event-{}", last.event_sequence_end).as_str()),
            "the promotion ref names the promotion event in the event reference form"
        );
        assert_eq!(
            last.event_ids,
            vec![format!("event-{}", last.event_sequence_end)]
        );
        // The durable last-known-good survives a later device loss for rollback.
        let promoted = preview_session(&ledger, PROJECT, TASK)
            .expect("session")
            .expect("exists");
        assert!(promoted.last_known_good.is_some());
        invalidate_on_device_loss(
            &ledger,
            PROJECT,
            TASK,
            &session.emulator_session_id,
            "emulator lost after promotion",
            1_030,
        )
        .expect("invalidate");
        let after_loss = preview_session(&ledger, PROJECT, TASK)
            .expect("session")
            .expect("exists");
        assert!(
            after_loss.last_known_good.is_some(),
            "last-known-good survives device loss for rollback"
        );
    }

    #[test]
    fn supervisor_restart_replays_session_and_sync_evidence_deterministically() {
        let path =
            std::env::temp_dir().join(format!("nirman-preview-restart-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let before = {
            let ledger = Ledger::open(&path).expect("ledger");
            TaskScheduler::new(&ledger)
                .start(PROJECT, TASK, "build a notes app")
                .expect("task");
            let session = ManagedDeviceSession {
                project_id: PROJECT.to_owned(),
                device_id: "emulator-1".to_owned(),
                emulator_session_id: "emulator-session-1".to_owned(),
                api_level: 34,
                started_at: 1_000,
                ended_at: None,
            };
            record_managed_device_session(&ledger, &session).expect("device session");
            start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
            observe_to_validating(&ledger);
            (
                preview_session(&ledger, PROJECT, TASK)
                    .expect("session")
                    .expect("exists"),
                preview_sync_evidence_records(&ledger, PROJECT, TASK).expect("evidence"),
            )
        };
        let reopened = Ledger::open(&path).expect("reopen");
        let session = preview_session(&reopened, PROJECT, TASK)
            .expect("session")
            .expect("exists");
        let evidence =
            preview_sync_evidence_records(&reopened, PROJECT, TASK).expect("replayed evidence");
        assert_eq!(session, before.0);
        assert_eq!(evidence, before.1);
        assert!(evidence.len() >= 5);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn sync_evidence_refs_stay_inside_each_records_sequence_window() {
        let (ledger, session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        let mut adapter = FakeDeviceAdapter::new();
        let descriptor = DeviceDescriptor {
            device_id: session.device_id.clone(),
            kind: nirman_android::device::DeviceKind::Emulator,
            api_level: Some(34),
            abi_family: Some(nirman_android::device::AbiFamily::X86_64),
            form_factor: "phone".to_owned(),
        };
        execute_device_pipeline_with(
            &ledger,
            PROJECT,
            TASK,
            "preview-rev-1",
            &mut adapter,
            descriptor,
            "/tmp/app-debug.apk",
            "com.example.app",
            ".MainActivity",
            1_016,
        )
        .expect("device pipeline");

        let records = preview_sync_evidence_records(&ledger, PROJECT, TASK).expect("evidence");
        let events = ledger.events_after(PROJECT, 0).expect("events");
        for record in &records {
            assert!(record.event_sequence_start <= record.event_sequence_end);
            let expected: Vec<String> = events
                .iter()
                .filter(|event| {
                    event.event_type == crate::evidence_projection::EVIDENCE_RECORDED_EVENT
                        && event.task_id.as_deref() == Some(TASK)
                        && event.sequence >= record.event_sequence_start
                        && event.sequence <= record.event_sequence_end
                })
                .filter_map(|event| {
                    event
                        .payload
                        .get("evidenceId")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .collect();
            assert_eq!(
                record.evidence_refs, expected,
                "evidenceRefs are exactly the evidence recorded in the covered window"
            );
            let gates = ledger
                .list_build_gates(PROJECT, TASK, Some("project-rev-1"))
                .expect("gates");
            for gate_id in &record.validation_refs {
                let gate = gates
                    .iter()
                    .find(|gate| &gate.gate_id == gate_id)
                    .expect("a referenced gate exists for the revision");
                assert!(
                    gate.evidence_ids
                        .iter()
                        .any(|id| expected.iter().any(|evidence| evidence == id.as_str())),
                    "gate {gate_id} is backed by evidence inside the covered window"
                );
            }
            for reference in &record.event_ids {
                let sequence: u64 = reference
                    .strip_prefix("event-")
                    .expect("event reference form")
                    .parse()
                    .expect("sequence");
                assert!(sequence >= record.event_sequence_start);
                assert!(sequence <= record.event_sequence_end);
                assert!(
                    events.iter().any(|event| event.sequence == sequence),
                    "event reference {reference} resolves"
                );
            }
        }
    }

    #[test]
    fn sync_evidence_branch_is_the_named_branch_or_explicitly_absent() {
        let (named_ledger, _session) = fixture();
        let mut named = start_payload("preview-rev-1");
        named["branchId"] = json!("feature/preview-resilience");
        start_at(&named_ledger, PROJECT, &named, 1_010).expect("named branch start");
        let records =
            preview_sync_evidence_records(&named_ledger, PROJECT, TASK).expect("evidence");
        assert_eq!(
            records.last().expect("start evidence").branch_id,
            "feature/preview-resilience"
        );

        let (absent_ledger, _session) = fixture();
        start_at(
            &absent_ledger,
            PROJECT,
            &start_payload("preview-rev-1"),
            1_010,
        )
        .expect("absent branch start");
        let records =
            preview_sync_evidence_records(&absent_ledger, PROJECT, TASK).expect("evidence");
        assert!(
            records.last().expect("start evidence").branch_id.is_empty(),
            "an absent branchId is not replaced with a default branch"
        );
    }

    #[test]
    fn device_loss_before_the_first_observation_invalidates_the_bound_preview() {
        let (ledger, session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        let before = preview_sync_evidence_records(&ledger, PROJECT, TASK).expect("evidence");
        invalidate_on_device_loss(
            &ledger,
            PROJECT,
            TASK,
            &session.emulator_session_id,
            "emulator lost before install",
            1_020,
        )
        .expect("device loss invalidates the bound preview (TA §73.4; build spec §77.3)");
        let session_after = preview_session(&ledger, PROJECT, TASK)
            .expect("session")
            .expect("exists");
        assert_eq!(session_after.stage, "INVALIDATED");
        assert_eq!(
            session_after.invalidated_reason.as_deref(),
            Some("emulator lost before install")
        );
        let after = preview_sync_evidence_records(&ledger, PROJECT, TASK).expect("evidence");
        assert_eq!(after.len(), before.len() + 1);
        let invalidation = after.last().expect("invalidation evidence");
        assert_eq!(invalidation.truth, "INVALIDATED");
        for record in &before {
            assert!(
                invalidation
                    .invalidated_evidence_ids
                    .contains(&record.evidence_id),
                "prior evidence {} is invalidated",
                record.evidence_id
            );
        }
        assert!(
            live_managed_device_session(&ledger, PROJECT, None, 1_020)
                .expect("query")
                .is_none(),
            "the lost emulator session ended"
        );
    }

    #[test]
    fn a_device_step_failure_keeps_its_device_error_and_invalidates_the_bound_preview() {
        for (step, expected_code, device_message) in [
            (
                "acquire",
                "DEVICE_ACQUISITION_FAILED",
                "emulator 5554 refused the acquisition",
            ),
            ("ready", "DEVICE_NOT_READY", "boot_completed never arrived"),
            (
                "install",
                "DEVICE_INSTALL_FAILED",
                "adb install returned INSTALL_FAILED_INSUFFICIENT_STORAGE",
            ),
            (
                "launch",
                "DEVICE_LAUNCH_FAILED",
                "am start returned Error: Activity not started",
            ),
        ] {
            let (ledger, session) = fixture();
            start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
            let before = preview_sync_evidence_records(&ledger, PROJECT, TASK).expect("evidence");
            let mut adapter = FakeDeviceAdapter::failing_at(step, device_message);
            let descriptor = DeviceDescriptor {
                device_id: session.device_id.clone(),
                kind: nirman_android::device::DeviceKind::Emulator,
                api_level: Some(34),
                abi_family: Some(nirman_android::device::AbiFamily::X86_64),
                form_factor: "phone".to_owned(),
            };
            let error = execute_device_pipeline_with(
                &ledger,
                PROJECT,
                TASK,
                "preview-rev-1",
                &mut adapter,
                descriptor,
                "/tmp/app-debug.apk",
                "com.example.app",
                ".MainActivity",
                1_016,
            )
            .expect_err("the device step fails");

            // D-01: the device failure keeps its own code and reason.
            assert!(
                matches!(
                    &error,
                    CoordinationError::Capability { code, .. } if *code == expected_code
                ),
                "step {step} keeps the device error code: {error:?}"
            );
            let CoordinationError::Capability { message, .. } = &error else {
                unreachable!("checked above");
            };
            assert!(
                message.contains(device_message),
                "the device reason survives: {message}"
            );

            // G-01: the step failure loses the emulator session, so the bound
            // preview invalidates from the stage it holds and the invalidation
            // is recorded truthfully (TA §73.4; build spec §77.3, §77.4).
            let session_after = preview_session(&ledger, PROJECT, TASK)
                .expect("session")
                .expect("exists");
            assert_eq!(
                session_after.stage, "INVALIDATED",
                "step {step} invalidates the bound preview"
            );
            let reason = session_after
                .invalidated_reason
                .as_deref()
                .unwrap_or_else(|| panic!("step {step} records the invalidation reason"));
            assert!(
                reason.contains(device_message),
                "step {step}: the invalidation reason keeps the device cause: {reason}"
            );
            let after = preview_sync_evidence_records(&ledger, PROJECT, TASK).expect("evidence");
            assert!(
                after.len() > before.len(),
                "step {step}: the invalidation is recorded as sync evidence"
            );
            let invalidation = after.last().expect("invalidation evidence");
            assert_eq!(
                invalidation.truth, "INVALIDATED",
                "step {step}: the last sync evidence record is the invalidation"
            );
            for record in &after[..after.len() - 1] {
                assert!(
                    invalidation
                        .invalidated_evidence_ids
                        .contains(&record.evidence_id),
                    "step {step}: prior evidence {} is invalidated",
                    record.evidence_id
                );
            }
            assert!(
                live_managed_device_session(&ledger, PROJECT, None, 1_016)
                    .expect("query")
                    .is_none(),
                "step {step}: the lost emulator session ended"
            );
        }
    }

    #[test]
    fn device_loss_invalidates_a_stale_or_failed_candidate_and_it_stays_restartable() {
        // Case 1: a promoted preview that went STALE keeps its last-known-good
        // record and is still invalidated when the emulator bound to it is lost.
        let (ledger, session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        observe_to_validating(&ledger);
        let required = record_profile(&ledger, &session.device_id, "preview-rev-1");
        promote_at(
            &ledger,
            PROJECT,
            &promote_payload("preview-rev-1", required),
            1_020,
        )
        .expect("promoted");
        record_device_observation(&ledger, PROJECT, TASK, &DeviceObservation::Stale, 1_022)
            .expect("stale");
        assert_eq!(
            preview_session(&ledger, PROJECT, TASK)
                .expect("session")
                .expect("exists")
                .stage,
            "STALE"
        );
        invalidate_on_device_loss(
            &ledger,
            PROJECT,
            TASK,
            &session.emulator_session_id,
            "emulator lost while the preview was stale",
            1_024,
        )
        .expect("device loss invalidates the stale bound preview (TA §73.4; build spec §77.3)");
        let stale_after = preview_session(&ledger, PROJECT, TASK)
            .expect("session")
            .expect("exists");
        assert_eq!(stale_after.stage, "INVALIDATED");
        assert_eq!(
            stale_after.invalidated_reason.as_deref(),
            Some("emulator lost while the preview was stale")
        );
        assert!(
            stale_after.last_known_good.is_some(),
            "last-known-good survives the invalidation of a stale preview"
        );
        let evidence = preview_sync_evidence_records(&ledger, PROJECT, TASK).expect("evidence");
        assert_eq!(
            evidence.last().expect("last").truth,
            "INVALIDATED",
            "the stale candidate records its invalidation truthfully"
        );

        // Case 2: a FAILED_CANDIDATE is bound to the lost emulator too.
        let (ledger, session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        observe_to_validating(&ledger);
        record_device_observation(
            &ledger,
            PROJECT,
            TASK,
            &DeviceObservation::FailedCandidate,
            1_020,
        )
        .expect("failed candidate");
        invalidate_on_device_loss(
            &ledger,
            PROJECT,
            TASK,
            &session.emulator_session_id,
            "emulator lost after the candidate failed",
            1_026,
        )
        .expect("device loss invalidates the failed bound preview (TA §73.4; build spec §77.3)");
        let failed_after = preview_session(&ledger, PROJECT, TASK)
            .expect("session")
            .expect("exists");
        assert_eq!(failed_after.stage, "INVALIDATED");
        assert_eq!(
            failed_after.invalidated_reason.as_deref(),
            Some("emulator lost after the candidate failed")
        );

        // The invalidated stage stays restartable: a new candidate starts once
        // a new managed emulator session is live (TA §73.7).
        record_managed_device_session(
            &ledger,
            &ManagedDeviceSession {
                project_id: PROJECT.to_owned(),
                device_id: "emulator-1".to_owned(),
                emulator_session_id: "emulator-session-2".to_owned(),
                api_level: 34,
                started_at: 1_030,
                ended_at: None,
            },
        )
        .expect("a new managed emulator session");
        let restarted = start_at(&ledger, PROJECT, &start_payload("preview-rev-2"), 1_032)
            .expect("a new candidate starts after INVALIDATED");
        assert_eq!(restarted["preview"]["previewRevisionId"], "preview-rev-2");
        assert_eq!(restarted["preview"]["stage"], "REQUEST_AUTHORIZED");
    }

    #[test]
    fn persisted_sync_evidence_always_carries_runtime_session_id_and_its_sibling_option_fields() {
        let (ledger, _session) = fixture();
        start_at(&ledger, PROJECT, &start_payload("preview-rev-1"), 1_010).expect("started");
        let events = ledger.events_after(PROJECT, 0).expect("events");
        let start_evidence = events
            .iter()
            .find(|event| event.event_type == PREVIEW_SYNC_EVIDENCE_EVENT)
            .expect("start sync evidence event");
        let object = start_evidence
            .payload
            .as_object()
            .expect("sync evidence payload is an object");
        // `runtimeSessionId` is listed unconditionally by §1.40, so the persisted
        // record carries the key even when no runtime observation binds it, and
        // serializes it like its sibling option fields.
        for field in [
            "runtimeSessionId",
            "promotionRecordRef",
            "certificationDecisionRef",
            "completionDecisionRef",
        ] {
            assert!(
                object.contains_key(field),
                "the persisted record carries the {field} key"
            );
            assert!(
                start_evidence.payload[field].is_null(),
                "{field} is null when no record binds it"
            );
        }
    }
}
