//! The preview frame stream, end to end (TA §10.7; BS §69.4.1): an incomplete
//! `FrameStamp` is refused before it reaches the ring, a complete stamp of the
//! bound generation advances the preview surface, and a skipped sequence yields
//! a `STALE` truth instead of a painted frame.
//!
//! The coordinator under test is the real `nirman_preview::PreviewCoordinator`
//! the supervisor drives; only the emulator itself is absent from this host, so
//! the frames are real `FrameStamp` values rather than a fake transport.

use nirman_preview::{
    FrameAcceptance, FrameBinding, FrameDelivery, FrameStamp, LaunchSession, Paintability,
    PreviewAuthorityState, PreviewCoordinator, PreviewLabel, PreviewRequest, PreviewStage,
};

/// The binding a launched candidate publishes.
fn binding() -> FrameBinding {
    FrameBinding {
        project_revision_id: "project-rev-1".to_owned(),
        preview_revision_id: "preview-rev-1".to_owned(),
        artifact_fingerprint: "artifact-1".to_owned(),
        device_id: "emulator-1".to_owned(),
        emulator_session_id: "emulator-session-1".to_owned(),
        device_state_fingerprint: "device-state-1".to_owned(),
        application_state_fingerprint: "app-state-1".to_owned(),
        runtime_observation_id: "observation-1".to_owned(),
        render_transport_generation: 1,
        interaction_causality_id: None,
    }
}

/// A complete stamp of the bound generation.
fn stamp(sequence: u64, monotonic_timestamp: u64) -> FrameStamp {
    FrameStamp {
        frame_sequence: sequence,
        captured_at: monotonic_timestamp,
        monotonic_timestamp,
        device_id: "emulator-1".to_owned(),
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

/// A coordinator whose candidate is installed, launched, running, and observed.
fn running() -> PreviewCoordinator {
    let mut coordinator = PreviewCoordinator::new("project-1", "task-1");
    coordinator.start_revision(PreviewRequest {
        project_id: "project-1".to_owned(),
        project_revision_id: "project-rev-1".to_owned(),
        request_id: "request-1".to_owned(),
        ..PreviewRequest::default()
    });
    for stage in [
        PreviewStage::Building,
        PreviewStage::BuildObserved,
        PreviewStage::Installing,
        PreviewStage::InstallObserved,
    ] {
        coordinator
            .advance(stage)
            .expect("the build and install progress");
    }
    coordinator
        .start_launch(
            LaunchSession {
                launch_session_id: "launch-preview-rev-1".to_owned(),
                preview_revision_id: "preview-rev-1".to_owned(),
                project_revision_id: "project-rev-1".to_owned(),
                artifact_id: "artifact-1".to_owned(),
                artifact_fingerprint: "artifact-1".to_owned(),
                emulator_session_id: "emulator-session-1".to_owned(),
                device_id: "emulator-1".to_owned(),
                application_process_id: String::new(),
                device_session_id: "device-session-1".to_owned(),
                external_effect_id: "effect-1".to_owned(),
                started_at: 10,
                committed_at: None,
            },
            binding(),
        )
        .expect("an observed install may launch");
    coordinator
        .commit_launch(20, "process-1")
        .expect("the launch commits");
    coordinator
        .observe_running("observation-1")
        .expect("the running process is observed");
    coordinator
}

/// BS §69.4.1: an incomplete stamp is refused at the door, so nothing is
/// published and the surface stays unpaintable.
#[test]
fn an_incomplete_frame_stamp_is_refused_before_it_can_be_painted() {
    let mut coordinator = running();
    let mut incomplete = stamp(1, 100);
    incomplete.preview_revision_id.clear();
    incomplete.runtime_observation_id.clear();
    incomplete.height = 0;

    let delivery = coordinator.deliver_frame(incomplete.clone());
    println!("incomplete delivery: {delivery:?}");
    let FrameDelivery::IncompleteStamp { missing } = delivery else {
        panic!("an incomplete stamp is never published: {delivery:?}");
    };
    assert_eq!(
        missing,
        vec!["previewRevisionId", "runtimeObservationId", "height"]
    );
    assert!(coordinator.last_frame().is_none(), "no frame was painted");
    assert_eq!(coordinator.gap(), None, "a refused frame opens no gap");
    let surface = coordinator.surface(150);
    assert_eq!(surface.paintability, Paintability::NoFrame);
    assert_eq!(surface.frame_stamp, None);
    assert_ne!(surface.truth, PreviewLabel::Verified);
    println!(
        "surface after the refusal: truth={:?} paintability={:?}",
        surface.truth, surface.paintability
    );

    // The same coordinator still accepts the complete frame that follows, so
    // the refusal removed nothing from the pipeline.
    let delivery = coordinator.deliver_frame(stamp(1, 200));
    println!("complete delivery: {delivery:?}");
    assert!(matches!(
        delivery,
        FrameDelivery::Published {
            acceptance: FrameAcceptance::Accepted,
            gap: None,
            ..
        }
    ));
    let surface = coordinator.surface(300);
    assert_eq!(surface.paintability, Paintability::Paintable);
    assert_eq!(
        surface
            .frame_stamp
            .as_ref()
            .map(|frame| frame.frame_sequence),
        Some(1)
    );
    assert_eq!(surface.truth, PreviewLabel::Predicted);
    assert_eq!(
        surface.authority_state,
        Some(PreviewAuthorityState::Observing),
        "a painted frame never claims a verified promotion"
    );
}

/// TA §10.7: a skipped frame sequence is reported, the surface turns `STALE`,
/// and no frame is painted over the gap — the coordinator invents nothing.
#[test]
fn a_frame_gap_yields_a_stale_truth_rather_than_a_painted_frame() {
    let mut coordinator = running();
    assert!(matches!(
        coordinator.deliver_frame(stamp(1, 100)),
        FrameDelivery::Published { gap: None, .. }
    ));
    let painted = coordinator
        .last_frame()
        .cloned()
        .expect("a frame is painted");

    let delivery = coordinator.deliver_frame(stamp(5, 200));
    println!("gap delivery: {delivery:?}");
    let FrameDelivery::Published {
        gap: Some(gap),
        acceptance,
        ..
    } = delivery
    else {
        panic!("a skipped sequence is a reported gap: {delivery:?}");
    };
    assert_eq!(gap.expected_sequence, 2);
    assert_eq!(gap.received_sequence, 5);
    assert_eq!(gap.missing, 3);
    assert_eq!(acceptance, FrameAcceptance::Accepted);

    let surface = coordinator.surface(250);
    println!(
        "surface after the gap: truth={:?} paintability={:?} gap={:?} stamp={:?}",
        surface.truth,
        surface.paintability,
        surface.gap,
        surface
            .frame_stamp
            .as_ref()
            .map(|frame| frame.frame_sequence)
    );
    assert_eq!(surface.truth, PreviewLabel::Stale, "a gap is a STALE truth");
    assert_eq!(surface.gap, Some(gap));
    assert_eq!(
        surface.paintability,
        Paintability::FrameGap {
            missing_sequences: 3
        }
    );
    assert_eq!(surface.frame_stamp, None, "a gap is never painted over");
    assert_eq!(
        coordinator.last_frame(),
        Some(&painted),
        "the last painted frame is unchanged; the gap frames nothing"
    );
}

/// TA §10.7: a frame of another transport generation is fenced, not painted, and
/// the surface never treats a fenced frame as current.
#[test]
fn a_frame_of_another_transport_generation_is_fenced() {
    let mut coordinator = running();
    let mut other = stamp(1, 100);
    other.render_transport_generation = 2;
    let delivery = coordinator.deliver_frame(other);
    println!("fenced delivery: {delivery:?}");
    assert!(matches!(
        delivery,
        FrameDelivery::Published {
            acceptance: FrameAcceptance::Fenced,
            ..
        }
    ));
    assert_eq!(coordinator.last_frame(), None);
    assert_eq!(coordinator.surface(150).paintability, Paintability::NoFrame);
}
