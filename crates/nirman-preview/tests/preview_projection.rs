//! Behavioural coverage of the M9 preview projection data path.

use nirman_domain::ids::{CheckpointId, EvidenceId, PreviewId, TaskId};
use nirman_evidence::{
    CommandOrSource, EvidenceCaptureContext, EvidenceGraph, EvidenceRecord, EvidenceResult,
    EvidenceType, ReproducibilityStatus,
};
use nirman_preview::{
    ApplyOutcome, EventDisposition, FrameAcceptance, FrameBinding, FrameRing, FrameStamp,
    LivenessTransition, Paintability, PreviewEvent, PreviewEventType, PreviewLabel,
    PreviewProjectionReducer, PreviewPromotionGate, PromotionCandidate, QuarantineReason,
    ReconnectOutcome, ReconnectSnapshot, RejectReason, RollbackOutcome, SessionLiveness,
    StreamStatus,
};

fn reducer() -> PreviewProjectionReducer {
    PreviewProjectionReducer::new("reducer-1", "project-1", "task-1")
}

fn event(sequence: u64) -> PreviewEvent {
    PreviewEvent::new(
        format!("event-{sequence}"),
        sequence,
        PreviewEventType::BuildObserved,
    )
}

fn binding() -> FrameBinding {
    FrameBinding {
        project_revision_id: "project-rev-1".to_owned(),
        preview_revision_id: "preview-rev-1".to_owned(),
        artifact_fingerprint: "artifact-1".to_owned(),
        device_id: "device-1".to_owned(),
        emulator_session_id: "emulator-session-1".to_owned(),
        device_state_fingerprint: "device-state-1".to_owned(),
        application_state_fingerprint: "app-state-1".to_owned(),
        runtime_observation_id: "observation-1".to_owned(),
        render_transport_generation: 1,
        interaction_causality_id: None,
    }
}

fn stamp(sequence: u64, monotonic_timestamp: u64) -> FrameStamp {
    let binding = binding();
    FrameStamp {
        frame_sequence: sequence,
        monotonic_timestamp,
        project_revision_id: binding.project_revision_id,
        preview_revision_id: binding.preview_revision_id,
        artifact_fingerprint: binding.artifact_fingerprint,
        device_id: binding.device_id,
        emulator_session_id: binding.emulator_session_id,
        device_state_fingerprint: binding.device_state_fingerprint,
        application_state_fingerprint: binding.application_state_fingerprint,
        runtime_observation_id: binding.runtime_observation_id,
        render_transport_generation: binding.render_transport_generation,
        ..FrameStamp::default()
    }
}

fn bound_event(sequence: u64, event_type: PreviewEventType) -> PreviewEvent {
    let mut event = PreviewEvent::new(format!("bound-event-{sequence}"), sequence, event_type)
        .with_project_revision_id("project-rev-1")
        .with_artifact_fingerprint("artifact-1")
        .with_device_id("device-1");
    event.device_state_fingerprint = Some("device-state-1".to_owned());
    event.application_state_fingerprint = Some("app-state-1".to_owned());
    event
}

fn admitted_promotion(
    gate: &PreviewPromotionGate,
    preview_revision_id: &str,
) -> nirman_preview::VerifiedPromotion {
    let mut record = EvidenceRecord::from_observation(
        EvidenceId::new("evidence-1"),
        TaskId::new("task-1"),
        "node-1",
        EvidenceType::DeviceResult,
        CommandOrSource::command("adb shell am instrument"),
        EvidenceResult::Passed,
        EvidenceCaptureContext::new(
            "event-1",
            "operation-1",
            "emulator-session-1",
            "project-rev-1",
            "validation-policy-1",
            "inputs-hash-1",
        ),
    )
    .expect("a real observation captures");
    record.session_id = "emulator-session-1".to_owned();
    record.checkpoint_id = Some(CheckpointId::new("checkpoint-1"));
    record.preview_revision_id = Some(PreviewId::new(preview_revision_id));
    record.device_identity = Some("device-1".to_owned());
    record.reproducibility_status = ReproducibilityStatus::RebuildMatched;

    let mut graph = EvidenceGraph::new();
    graph.insert(record.clone()).expect("record inserts");
    let candidate = PromotionCandidate::new(
        PreviewId::new(preview_revision_id),
        CheckpointId::new("checkpoint-1"),
        "device-1",
        "emulator-session-1",
    );
    gate.admit(&record, &graph, &candidate)
        .expect("current observed passing evidence admits")
}

#[test]
fn ring_drops_oldest_and_preserves_delivery_order() {
    let mut ring = FrameRing::new(2);
    ring.push(stamp(1, 10));
    ring.push(stamp(2, 20));
    let third = ring.push(stamp(3, 30));

    assert_eq!(third.dropped_sequence, Some(1));
    assert_eq!(third.dropped_frame_count, 1);
    assert_eq!(ring.last_delivered_sequence(), Some(3));

    let delivered: Vec<u64> = std::iter::from_fn(|| ring.pop())
        .map(|frame| frame.frame_stamp.frame_sequence)
        .collect();
    assert_eq!(delivered, vec![2, 3]);
}

#[test]
fn same_id_same_payload_replay_is_idempotent() {
    let mut reducer = reducer();
    let first = event(1);
    assert!(matches!(
        reducer.apply(first.clone()),
        ApplyOutcome::Applied {
            projection_revision: 1,
            ..
        }
    ));

    let replay = reducer.apply(first);
    assert!(matches!(replay, ApplyOutcome::DuplicateIgnored { .. }));
    assert_eq!(reducer.projection_revision, 1);
    assert_eq!(reducer.last_applied_event_sequence, 1);
}

#[test]
fn conflicting_duplicate_is_quarantined() {
    let mut reducer = reducer();
    reducer.apply(event(1));

    let conflicting = event(1).with_payload_fingerprint("different-payload");
    let outcome = reducer.apply(conflicting);
    assert!(matches!(
        outcome,
        ApplyOutcome::Quarantined {
            reason: QuarantineReason::ConflictingDuplicate,
            ..
        }
    ));
    assert_eq!(reducer.quarantined_events().len(), 1);
    assert_eq!(reducer.last_applied_event_sequence, 1);
    assert_eq!(reducer.projection_revision, 1);
}

#[test]
fn gap_freezes_advancement_and_requests_replay() {
    let mut reducer = reducer();
    reducer.apply(event(1));

    let blocked = reducer.apply(event(3));
    let ApplyOutcome::GapBlocked { replay_request, .. } = blocked else {
        panic!("sequence 3 must be blocked behind the missing sequence 2");
    };
    assert_eq!(replay_request.expected_sequence, 2);
    assert_eq!(replay_request.received_sequence, 3);
    assert_eq!(replay_request.missing_sequences, vec![2]);
    assert_eq!(reducer.stream_status, StreamStatus::GapBlocked);
    assert_eq!(reducer.pending_event_sequences, vec![3]);
    assert_eq!(reducer.last_applied_event_sequence, 1);

    // Replaying the missing sequence releases the buffered event.
    assert!(matches!(
        reducer.apply(event(2)),
        ApplyOutcome::Applied { .. }
    ));
    assert_eq!(reducer.last_applied_event_sequence, 3);
    assert!(reducer.pending_event_sequences.is_empty());
    assert_eq!(reducer.stream_status, StreamStatus::Connected);
    assert!(reducer.replay_request().is_none());
}

#[test]
fn stale_sequence_cannot_overwrite_a_newer_projection() {
    let mut reducer = reducer();
    reducer.apply(event(1));
    reducer.apply(event(2));
    let revision = reducer.projection_revision;

    let stale = PreviewEvent::new("late-event", 1, PreviewEventType::ValidationObserved)
        .with_event_truth(PreviewLabel::Verified);
    assert!(matches!(
        reducer.apply(stale),
        ApplyOutcome::Rejected {
            reason: RejectReason::StaleSequence,
            ..
        }
    ));
    assert_eq!(reducer.last_applied_event_sequence, 2);
    assert_eq!(reducer.projection_revision, revision);
    assert_ne!(reducer.execution_truth, PreviewLabel::Verified);
}

#[test]
fn fenced_and_cancelled_events_cannot_overwrite() {
    let mut reducer = reducer();
    reducer.apply(event(1).with_event_truth(PreviewLabel::Observed));
    assert_eq!(reducer.execution_truth, PreviewLabel::Observed);

    let fenced = event(2)
        .with_event_truth(PreviewLabel::Invalidated)
        .with_disposition(EventDisposition::Fenced);
    assert!(matches!(
        reducer.apply(fenced),
        ApplyOutcome::Rejected {
            reason: RejectReason::Fenced,
            ..
        }
    ));
    assert_eq!(reducer.execution_truth, PreviewLabel::Observed);

    let cancelled = event(3)
        .with_event_truth(PreviewLabel::Invalidated)
        .with_disposition(EventDisposition::Cancelled);
    assert!(matches!(
        reducer.apply(cancelled),
        ApplyOutcome::Rejected {
            reason: RejectReason::Cancelled,
            ..
        }
    ));
    assert_eq!(reducer.execution_truth, PreviewLabel::Observed);
}

#[test]
fn identity_mismatch_is_rejected_against_the_active_revision() {
    let mut reducer = reducer();
    reducer.bind(binding());

    let mismatched = event(1).with_project_revision_id("other-project-revision");
    assert!(matches!(
        reducer.apply(mismatched),
        ApplyOutcome::Rejected {
            reason: RejectReason::IdentityMismatch,
            ..
        }
    ));
    assert_eq!(reducer.projection_revision, 0);
}

#[test]
fn idle_then_lost_invalidates_evidence() {
    let mut reducer = reducer();
    reducer.bind(binding());
    reducer.register_evidence_ref("evidence-1");

    assert_eq!(reducer.on_frame(stamp(1, 1_000)), FrameAcceptance::Accepted);
    assert_eq!(
        reducer.tick(2_500, true),
        LivenessTransition::Unchanged(SessionLiveness::Live)
    );
    assert_eq!(reducer.tick(3_001, true), LivenessTransition::BecameIdle);
    // IDLE keeps the last frame and does not touch the projection.
    assert_eq!(reducer.session_liveness(), SessionLiveness::Idle);
    assert_eq!(reducer.execution_truth, PreviewLabel::Predicted);
    assert!(reducer.last_frame().is_some());

    assert_eq!(reducer.tick(3_002, false), LivenessTransition::BecameLost);
    assert_eq!(reducer.session_liveness(), SessionLiveness::Lost);

    // The supervisor turns the LOST transition into one durable STREAM_GAP.
    let outcome = reducer.apply(PreviewEvent::new(
        "stream-gap",
        1,
        PreviewEventType::StreamGap,
    ));
    assert!(matches!(outcome, ApplyOutcome::Applied { .. }));
    assert_eq!(reducer.stream_status, StreamStatus::StaleStream);
    assert_eq!(reducer.execution_truth, PreviewLabel::Invalidated);
    assert!(reducer.invalidated_evidence_refs().contains("evidence-1"));
}

#[test]
fn frames_must_bind_the_active_revision_and_generation() {
    let mut reducer = reducer();
    assert_eq!(
        reducer.on_frame(stamp(1, 1_000)),
        FrameAcceptance::IdentityMismatch
    );

    reducer.bind(binding());
    assert_eq!(reducer.on_frame(stamp(1, 1_000)), FrameAcceptance::Accepted);

    let mut old_generation = stamp(2, 1_100);
    old_generation.render_transport_generation = 0;
    assert_eq!(reducer.on_frame(old_generation), FrameAcceptance::Fenced);

    let mut wrong_artifact = stamp(3, 1_200);
    wrong_artifact.artifact_fingerprint = "artifact-2".to_owned();
    assert_eq!(
        reducer.on_frame(wrong_artifact),
        FrameAcceptance::IdentityMismatch
    );
    assert_eq!(
        reducer.last_frame().map(|frame| frame.frame_sequence),
        Some(1)
    );
}

#[test]
fn late_or_reordered_frames_are_stale_and_do_not_move_the_clock() {
    let mut reducer = reducer();
    reducer.bind(binding());

    assert_eq!(reducer.on_frame(stamp(2, 2_000)), FrameAcceptance::Accepted);
    // A reordered frame and a duplicate frame both fail to advance the
    // sequence, so neither replaces the last frame nor rewinds the clock.
    assert_eq!(reducer.on_frame(stamp(1, 1_000)), FrameAcceptance::Stale);
    assert_eq!(reducer.on_frame(stamp(2, 2_500)), FrameAcceptance::Stale);

    let last = reducer.last_frame().expect("the accepted frame remains");
    assert_eq!((last.frame_sequence, last.monotonic_timestamp), (2, 2_000));
    assert_eq!(
        reducer.tick(3_000, true),
        LivenessTransition::Unchanged(SessionLiveness::Live)
    );

    // A genuinely newer frame is still accepted.
    assert_eq!(reducer.on_frame(stamp(3, 3_000)), FrameAcceptance::Accepted);
}

#[test]
fn promotion_event_cannot_replace_last_known_good_without_gate_admission() {
    let gate = PreviewPromotionGate;
    let mut reducer = reducer();
    reducer.bind(binding());

    let unadmitted = bound_event(1, PreviewEventType::PreviewPromoted)
        .with_candidate_preview_revision_id("preview-rev-1");
    assert!(matches!(
        reducer.apply(unadmitted),
        ApplyOutcome::Rejected {
            reason: RejectReason::PromotionNotAdmitted,
            ..
        }
    ));
    assert_eq!(reducer.last_known_good_preview_revision_id, None);

    // A promotion event that names no candidate is equally refused.
    let anonymous = bound_event(2, PreviewEventType::PreviewPromoted);
    assert!(matches!(
        reducer.apply(anonymous),
        ApplyOutcome::Rejected {
            reason: RejectReason::PromotionNotAdmitted,
            ..
        }
    ));

    // Only after the gate admits the revision may the durable event promote.
    assert!(reducer.apply_promotion(admitted_promotion(&gate, "preview-rev-1")));
    let admitted = bound_event(3, PreviewEventType::PreviewPromoted)
        .with_candidate_preview_revision_id("preview-rev-1");
    assert!(matches!(
        reducer.apply(admitted),
        ApplyOutcome::Applied { .. }
    ));
    assert_eq!(
        reducer.last_known_good_preview_revision_id.as_deref(),
        Some("preview-rev-1")
    );
    assert_eq!(
        reducer.active_preview_revision_id.as_deref(),
        Some("preview-rev-1")
    );
}

#[test]
fn a_late_event_for_an_older_candidate_cannot_replace_a_newer_active_revision() {
    let gate = PreviewPromotionGate;
    let mut reducer = reducer();
    reducer.bind(binding());
    assert!(reducer.apply_promotion(admitted_promotion(&gate, "preview-rev-1")));
    reducer.apply(
        bound_event(1, PreviewEventType::PreviewPromoted)
            .with_candidate_preview_revision_id("preview-rev-1"),
    );
    assert_eq!(
        reducer.last_known_good_preview_revision_id.as_deref(),
        Some("preview-rev-1")
    );

    let mut next = binding();
    next.preview_revision_id = "preview-rev-2".to_owned();
    reducer.bind(next);

    // A late event for the older candidate is historical (BS §71.3): it
    // cannot overwrite the active preview or its stage tokens.
    let late = bound_event(2, PreviewEventType::BuildObserved)
        .with_candidate_preview_revision_id("preview-rev-1");
    assert!(matches!(
        reducer.apply(late),
        ApplyOutcome::Rejected {
            reason: RejectReason::IdentityMismatch,
            ..
        }
    ));
    assert_eq!(
        reducer.active_preview_revision_id.as_deref(),
        Some("preview-rev-2")
    );
    assert_eq!(
        reducer.last_known_good_preview_revision_id.as_deref(),
        Some("preview-rev-1")
    );

    // Returning to the last-known-good revision does not revive the older
    // gate admission: a promotion event must be admitted for this lineage.
    reducer.bind(binding());
    let late_promotion = bound_event(3, PreviewEventType::PreviewPromoted)
        .with_candidate_preview_revision_id("preview-rev-1");
    assert!(matches!(
        reducer.apply(late_promotion),
        ApplyOutcome::Rejected {
            reason: RejectReason::PromotionNotAdmitted,
            ..
        }
    ));
}

#[test]
fn unknown_identity_never_matches_the_active_binding() {
    let mut reducer = reducer();
    reducer.bind(binding());

    // No artifact, device, or state identity: unknown, therefore rejected.
    assert!(matches!(
        reducer.apply(event(1)),
        ApplyOutcome::Rejected {
            reason: RejectReason::IdentityMismatch,
            ..
        }
    ));

    // A fully identified event for the same binding is applied.
    assert!(matches!(
        reducer.apply(bound_event(2, PreviewEventType::BuildObserved)),
        ApplyOutcome::Applied { .. }
    ));

    // A single absent identity is enough to reject.
    let mut missing_application_state = bound_event(3, PreviewEventType::BuildObserved);
    missing_application_state.application_state_fingerprint = None;
    assert!(matches!(
        reducer.apply(missing_application_state),
        ApplyOutcome::Rejected {
            reason: RejectReason::IdentityMismatch,
            ..
        }
    ));
}

#[test]
fn labels_only_move_forward_and_never_self_promote() {
    let mut reducer = reducer();
    reducer.apply(event(1).with_event_truth(PreviewLabel::Observed));
    assert_eq!(reducer.execution_truth, PreviewLabel::Observed);

    reducer.apply(event(2).with_event_truth(PreviewLabel::Requested));
    assert_eq!(reducer.execution_truth, PreviewLabel::Observed);

    reducer.apply(event(3).with_event_truth(PreviewLabel::Verified));
    assert_eq!(reducer.execution_truth, PreviewLabel::Observed);

    reducer.bind(binding());
    let gate = PreviewPromotionGate;
    assert!(reducer.apply_promotion(admitted_promotion(&gate, "preview-rev-1")));
    assert_eq!(reducer.execution_truth, PreviewLabel::Verified);

    // A promotion for a different revision is refused.
    assert!(!reducer.apply_promotion(admitted_promotion(&gate, "preview-rev-2")));
}

#[test]
fn invalidated_label_is_absorbing_for_the_same_revision() {
    let mut reducer = reducer();
    reducer.apply(event(1).with_event_truth(PreviewLabel::Observed));
    reducer.apply(PreviewEvent::new(
        "invalidate",
        2,
        PreviewEventType::PreviewInvalidated,
    ));
    assert_eq!(reducer.execution_truth, PreviewLabel::Invalidated);

    reducer.apply(event(3).with_event_truth(PreviewLabel::Observed));
    assert_eq!(reducer.execution_truth, PreviewLabel::Invalidated);
}

#[test]
fn frames_are_not_paintable_while_the_stream_is_not_connected() {
    let mut reducer = reducer();
    reducer.bind(binding());
    assert_eq!(reducer.on_frame(stamp(1, 1_000)), FrameAcceptance::Accepted);

    reducer.apply(PreviewEvent::new(
        "stream-gap",
        1,
        PreviewEventType::StreamGap,
    ));
    assert_eq!(reducer.stream_status, StreamStatus::StaleStream);
    // TA §10.7: a frame may be painted as live only when the reduced
    // projection's stream status is CONNECTED, even when it binds perfectly.
    assert_eq!(reducer.on_frame(stamp(2, 1_100)), FrameAcceptance::Stale);
    assert_eq!(
        reducer.last_frame().map(|frame| frame.frame_sequence),
        Some(1)
    );

    reducer.apply(PreviewEvent::new(
        "stream-reconnected",
        2,
        PreviewEventType::StreamReconnected,
    ));
    assert_eq!(reducer.stream_status, StreamStatus::Connected);
    assert_eq!(reducer.on_frame(stamp(2, 1_100)), FrameAcceptance::Accepted);
}

#[test]
fn reconnection_does_not_clear_a_real_gap() {
    let mut reducer = reducer();
    reducer.apply(event(1));
    assert!(matches!(
        reducer.apply(event(4)),
        ApplyOutcome::GapBlocked { .. }
    ));
    assert_eq!(reducer.stream_status, StreamStatus::GapBlocked);

    // Event continuity does not hold yet: sequences 2 and 3 are missing and
    // sequence 4 is buffered, so a reconnect at sequence 2 cannot report
    // CONNECTED (build spec §71.3).
    assert!(matches!(
        reducer.apply(PreviewEvent::new(
            "reconnect",
            2,
            PreviewEventType::StreamReconnected
        )),
        ApplyOutcome::Applied { .. }
    ));
    assert_eq!(reducer.stream_status, StreamStatus::GapBlocked);
    assert_eq!(reducer.pending_event_sequences, vec![4]);

    // Filling the gap drains the buffered event and only then reconnects.
    reducer.apply(event(3));
    assert_eq!(reducer.last_applied_event_sequence, 4);
    assert_eq!(reducer.stream_status, StreamStatus::Connected);
    assert!(reducer.replay_request().is_none());
}

#[test]
fn binding_a_new_preview_revision_starts_its_own_truth_state() {
    let gate = PreviewPromotionGate;
    let mut reducer = reducer();
    reducer.bind(binding());
    reducer.apply(bound_event(1, PreviewEventType::PreviewInvalidated));
    assert_eq!(reducer.execution_truth, PreviewLabel::Invalidated);
    assert!(!reducer.apply_promotion(admitted_promotion(&gate, "preview-rev-1")));

    // STALE/INVALIDATED are terminal for their own revision only (BS §69.8):
    // a new candidate must be able to reach the gate.
    let mut next = binding();
    next.preview_revision_id = "preview-rev-2".to_owned();
    reducer.bind(next);
    assert_eq!(reducer.execution_truth, PreviewLabel::Predicted);
    assert_eq!(
        reducer.active_preview_revision_id.as_deref(),
        Some("preview-rev-2")
    );
    assert!(reducer.apply_promotion(admitted_promotion(&gate, "preview-rev-2")));
    assert_eq!(reducer.execution_truth, PreviewLabel::Verified);
}

#[test]
fn paintability_requires_a_fresh_bound_frame() {
    let mut reducer = reducer();
    assert_eq!(reducer.paintability(0), Paintability::NoBoundRevision);

    reducer.bind(binding());
    assert_eq!(reducer.paintability(0), Paintability::NoFrame);

    assert_eq!(reducer.on_frame(stamp(1, 1_000)), FrameAcceptance::Accepted);
    assert_eq!(reducer.paintability(1_500), Paintability::Paintable);
    assert_eq!(
        reducer.paintability(3_001),
        Paintability::StaleFrame {
            frame_age_ms: 2_001,
            stale_after_ms: 2_000,
        }
    );

    reducer.apply(PreviewEvent::new(
        "stream-gap",
        1,
        PreviewEventType::StreamGap,
    ));
    assert!(matches!(
        reducer.paintability(1_100),
        Paintability::StreamNotConnected {
            status: StreamStatus::StaleStream
        }
    ));
}

#[test]
fn reconnect_snapshot_must_describe_the_durable_position() {
    let mut reducer = reducer();
    reducer.apply(event(1));
    reducer.apply(event(2));
    let revision = reducer.projection_revision;

    assert_eq!(
        reducer.reconnect(ReconnectSnapshot {
            snapshot_cursor: 2,
            projection_revision: revision,
        }),
        ReconnectOutcome::Accepted { replay_from: 3 }
    );
    assert!(matches!(
        reducer.reconnect(ReconnectSnapshot {
            snapshot_cursor: 1,
            projection_revision: revision,
        }),
        ReconnectOutcome::StaleSnapshotCursor { .. }
    ));
    assert!(matches!(
        reducer.reconnect(ReconnectSnapshot {
            snapshot_cursor: 2,
            projection_revision: revision + 1,
        }),
        ReconnectOutcome::ProjectionRevisionMismatch { .. }
    ));
    assert_eq!(
        reducer.reconnect(ReconnectSnapshot {
            snapshot_cursor: 5,
            projection_revision: revision,
        }),
        ReconnectOutcome::ReplayRequired {
            replay_from: 3,
            snapshot_cursor: 5,
        }
    );
    assert_eq!(reducer.stream_status, StreamStatus::Replaying);
}

#[test]
fn rollback_restores_last_known_good_and_keeps_its_evidence() {
    let gate = PreviewPromotionGate;
    let mut reducer = reducer();
    reducer.bind(binding());
    assert!(reducer.apply_promotion(admitted_promotion(&gate, "preview-rev-1")));
    reducer.apply(
        bound_event(1, PreviewEventType::PreviewPromoted)
            .with_candidate_preview_revision_id("preview-rev-1"),
    );
    let last_known_good = reducer
        .last_known_good()
        .expect("the durable promotion records the last-known-good preview")
        .clone();
    assert_eq!(last_known_good.preview_revision_id, "preview-rev-1");
    assert_eq!(last_known_good.checkpoint_id, "checkpoint-1");

    let mut next = binding();
    next.preview_revision_id = "preview-rev-2".to_owned();
    reducer.bind(next);
    reducer.register_evidence_ref("evidence-1");
    reducer.register_evidence_ref("candidate-evidence");

    match reducer.rollback("candidate failed") {
        RollbackOutcome::Restored {
            preview_revision_id,
            invalidated_evidence,
        } => {
            assert_eq!(preview_revision_id, "preview-rev-1");
            assert!(invalidated_evidence.contains("candidate-evidence"));
            assert!(!invalidated_evidence.contains("evidence-1"));
        }
        other => panic!("expected a restore, got {other:?}"),
    }
    assert_eq!(
        reducer.active_preview_revision_id.as_deref(),
        Some("preview-rev-1")
    );
    assert_eq!(
        reducer.last_known_good_preview_revision_id.as_deref(),
        Some("preview-rev-1")
    );
    assert_eq!(reducer.execution_truth, PreviewLabel::Verified);
    assert!(reducer.last_known_good().is_some());
    assert!(
        reducer
            .invalidated_evidence_refs()
            .contains("candidate-evidence")
    );
    assert!(!reducer.invalidated_evidence_refs().contains("evidence-1"));
}

#[test]
fn rollback_without_a_last_known_good_is_refused() {
    let mut reducer = reducer();
    reducer.bind(binding());
    assert_eq!(
        reducer.rollback("nothing to restore"),
        RollbackOutcome::NoLastKnownGood
    );
}

#[test]
fn last_known_good_survives_a_reducer_restart() {
    let gate = PreviewPromotionGate;
    let mut first = reducer();
    first.bind(binding());
    assert!(first.apply_promotion(admitted_promotion(&gate, "preview-rev-1")));
    first.apply(
        bound_event(1, PreviewEventType::PreviewPromoted)
            .with_candidate_preview_revision_id("preview-rev-1"),
    );
    let durable = first.last_known_good().expect("recorded").clone();

    let mut restarted = reducer();
    restarted.restore_last_known_good(durable.clone());
    assert_eq!(restarted.last_known_good(), Some(&durable));
    assert_eq!(
        restarted.last_known_good_preview_revision_id.as_deref(),
        Some("preview-rev-1")
    );
}
