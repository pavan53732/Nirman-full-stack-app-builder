//! M110 exit-gate coverage: event-driven autonomous continuation and the
//! specialist gates (build spec §27.11; technical architecture §76).
//!
//! Each test drives the durable ledger only: no chat click, no UI message, and
//! no model or worker statement ever continues a task. Every continuation is
//! replayed from the project event stream after the ledger is reopened.

use nirman_control_plane::{
    ContinuationAttempt, ContinuationBasis, ContinuationDecision, ContinuationError,
    ContinuationRequest, ContinuationSource, ContinuationSubject, ContinuationTrigger,
    ContinuationTriggerStatus, Ledger, ProjectCheckPolicy, PromotionScope, RecoveryOutcome,
    SpecialistGate, SpecialistHandoff, SpecialistReconciliationRequest,
};

fn temp_db(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("nirman-m110-tests");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{name}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

fn request(trigger: ContinuationTrigger, subject: ContinuationSubject) -> ContinuationRequest {
    ContinuationRequest {
        project_id: "p".to_owned(),
        task_id: Some("t".to_owned()),
        trigger,
        subject,
        source: ContinuationSource::DurableEvent,
        source_event_sequence: 9,
        project_revision: 21,
        checkpoint_id: Some("cp-9".to_owned()),
        worker_run_id: Some("wr-3".to_owned()),
        operation_capability: "CAP.WORKSPACE.VERIFY".to_owned(),
        policy_decision: "ALLOW".to_owned(),
        correlation_id: "corr-9".to_owned(),
        causation_id: "event:9".to_owned(),
        attempt_history: Vec::new(),
        evidence_refs: vec!["ev-build-9".to_owned()],
        basis: ContinuationBasis::NewEvidence {
            evidence_refs: vec!["ev-build-9".to_owned()],
        },
        continuation_decision: None,
        check_policy: ProjectCheckPolicy::all_enabled(),
        recovery_attempt_policy: 3,
    }
}

fn subject(trigger: ContinuationTrigger) -> ContinuationSubject {
    match trigger {
        ContinuationTrigger::WorkspaceFileSaved => ContinuationSubject::WorkspaceRevision {
            changed_file_scope: vec!["app/src/main/java/MainActivity.kt".to_owned()],
        },
        ContinuationTrigger::BuildCompleted => ContinuationSubject::BuildObservation {
            artifact_fingerprint: "sha256:app-debug-9".to_owned(),
            build_stage: "ASSEMBLE_DEBUG".to_owned(),
        },
        ContinuationTrigger::FailureObserved => ContinuationSubject::FailureObservation {
            failure_fingerprint: "fp-gradle-9".to_owned(),
            failure_family: "BUILD".to_owned(),
        },
        ContinuationTrigger::DependencyChanged => ContinuationSubject::DependencyChange {
            dependency_id: "androidx.core:core-ktx".to_owned(),
            dependency_type: "GRADLE".to_owned(),
        },
        ContinuationTrigger::PromotionOrExportRequested => ContinuationSubject::PromotionRequest {
            scope: PromotionScope::DeclaredApkExport,
            candidate_revision: "candidate-21".to_owned(),
        },
        ContinuationTrigger::StreamReconnected => ContinuationSubject::StreamReconnect {
            last_consumed_sequence: 8,
            projection_cursor: "cursor-8".to_owned(),
        },
    }
}

#[test]
fn every_section_27_11_trigger_continues_a_task_without_a_chat_click() {
    let path = temp_db("all-triggers");
    {
        let ledger = Ledger::open(&path).expect("open");
        for (index, trigger) in ContinuationTrigger::ALL.into_iter().enumerate() {
            let mut request = request(trigger, subject(trigger));
            request.source_event_sequence = 9 + index as u64;
            if trigger.may_omit_task() {
                request.task_id = None;
            }
            if trigger == ContinuationTrigger::FailureObserved {
                request.continuation_decision = Some(ContinuationDecision::Continue);
            }
            let record = ledger
                .schedule_continuation(&request, 100 + index as u64)
                .expect("schedules");
            assert_eq!(record.trigger(), trigger);
            assert_eq!(record.required_gate(), trigger.required_gate());
            assert_eq!(record.status, ContinuationTriggerStatus::Scheduled);
            assert!(!record.scheduled_actions.is_empty());
            assert!(
                record
                    .scheduled_actions
                    .iter()
                    .all(|action| action.required_gate == trigger.required_gate()),
                "{trigger:?} schedules only its own gate"
            );
            // Scheduling a continuation never moves task state: the gate
            // decides, not the scheduler.
            assert!(ledger.task("t").expect("task read").is_none());
        }
        assert_eq!(
            ledger
                .scheduled_continuations("p")
                .expect("scheduled")
                .len(),
            6
        );
    }
    // Reopen: every trigger is still there, replayable from the durable rows.
    let ledger = Ledger::open(&path).expect("reopen");
    let records = ledger.continuation_triggers_for_project("p").expect("rows");
    assert_eq!(records.len(), 6);
    let gates: std::collections::BTreeSet<&str> = records
        .iter()
        .map(|record| record.required_gate().as_str())
        .collect();
    assert_eq!(gates.len(), 6);
    let events = ledger.events_after("p", 0).expect("events");
    let scheduled = events
        .iter()
        .filter(|event| event.event_type == "continuation.trigger_scheduled")
        .count();
    assert_eq!(scheduled, 6);
    assert!(
        events
            .iter()
            .filter(|event| event.event_type == "continuation.trigger_scheduled")
            .all(|event| event.payload["requiredGate"].is_string()
                && event.payload["correlationId"] == "corr-9"
                && event.payload["causationId"] == "event:9")
    );
}

#[test]
fn a_disconnected_ui_does_not_stop_authorized_background_continuation() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let mut file_save = request(
        ContinuationTrigger::WorkspaceFileSaved,
        subject(ContinuationTrigger::WorkspaceFileSaved),
    );
    let record = ledger
        .schedule_continuation(&file_save, 50)
        .expect("schedules");
    // The UI never reconnects; the durable event alone schedules and the
    // runtime consumes the continuation.
    let consumed = ledger
        .consume_continuation(&record.trigger_id, 60)
        .expect("consumes");
    assert_eq!(consumed.status, ContinuationTriggerStatus::Consumed);

    // A reconnected stream then replays what the UI missed from the same
    // durable stream: no chat click produced any of it.
    let mut reconnect = request(
        ContinuationTrigger::StreamReconnected,
        subject(ContinuationTrigger::StreamReconnected),
    );
    reconnect.source_event_sequence = 10;
    reconnect.task_id = None;
    let reconnect = ledger
        .schedule_continuation(&reconnect, 70)
        .expect("schedules");
    let checks = reconnect.scheduled_checks();
    assert_eq!(checks, vec!["replay_missing_events", "rebuild_projections"]);
    let events = ledger.events_after("p", 0).expect("events");
    let types: Vec<&str> = events
        .iter()
        .map(|event| event.event_type.as_str())
        .collect();
    assert_eq!(
        types,
        vec![
            "continuation.trigger_scheduled",
            "continuation.trigger_consumed",
            "continuation.trigger_scheduled",
        ]
    );

    // The file save is consumed; the request cannot be replayed as a new
    // trigger under the same source event.
    file_save.check_policy = ProjectCheckPolicy::none();
    let conflict = ledger.schedule_continuation(&file_save, 80);
    assert!(matches!(
        conflict,
        Err(ContinuationError::Ledger(_)) | Err(ContinuationError::Rejected(_))
    ));
}

#[test]
fn a_failure_continuation_carries_the_fingerprint_attempts_and_decides_without_blind_retry() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let mut failure = request(
        ContinuationTrigger::FailureObserved,
        subject(ContinuationTrigger::FailureObserved),
    );
    failure.continuation_decision = Some(ContinuationDecision::Backtrack);
    failure.attempt_history = vec![
        ContinuationAttempt {
            attempt_id: "att-1".to_owned(),
            failure_fingerprint: "fp-gradle-9".to_owned(),
            strategy_fingerprint: "strategy-a".to_owned(),
            recovery_level: 2,
            outcome: RecoveryOutcome::Failure,
        },
        ContinuationAttempt {
            attempt_id: "att-2".to_owned(),
            failure_fingerprint: "fp-gradle-9".to_owned(),
            strategy_fingerprint: "strategy-a".to_owned(),
            recovery_level: 2,
            outcome: RecoveryOutcome::Failure,
        },
    ];
    assert_eq!(failure.material_attempts("fp-gradle-9"), vec!["strategy-a"]);
    let record = ledger
        .schedule_continuation(&failure, 30)
        .expect("schedules");
    // A backtrack is a strategy transformation, not another repair attempt.
    assert_eq!(record.scheduled_checks(), vec!["strategy_transformation"]);
    let events = ledger.events_after("p", 0).expect("events");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].payload["trigger"], "failure_observed");
    assert_eq!(events[0].payload["attemptCount"], 2);
    assert_eq!(events[0].payload["basisKind"], "new_evidence");
    assert_eq!(events[0].payload["continuationDecision"], "BACKTRACK");
    assert_eq!(
        events[0].payload["requiredGate"],
        "recovery_authority_and_checkpoint_lineage"
    );
}

fn handoff(
    gate: SpecialistGate,
    role: &str,
    handoff_id: &str,
    revision: u64,
    unresolved: &[&str],
) -> SpecialistHandoff {
    SpecialistHandoff {
        handoff_id: handoff_id.to_owned(),
        project_id: "p".to_owned(),
        task_id: "t".to_owned(),
        gate,
        worker_role: role.to_owned(),
        contract_id: "contract-1".to_owned(),
        project_revision: revision,
        evidence_references: vec![format!("ev-{handoff_id}")],
        recommended_next_action: "proceed".to_owned(),
        unresolved_issues: unresolved.iter().map(|issue| (*issue).to_owned()).collect(),
    }
}

#[test]
fn a_security_or_dependency_finding_holds_the_scope_until_evidence_resolves_it() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let security = handoff(
        SpecialistGate::SecurityScanning,
        "Security Worker",
        "h-sec-1",
        21,
        &["secrets in BuildConfig: API key committed"],
    );
    ledger
        .record_specialist_handoff(&security, 10)
        .expect("records");
    let request = SpecialistReconciliationRequest {
        project_id: "p".to_owned(),
        contract_id: "contract-1".to_owned(),
        current_project_revision: 21,
        required_gates: vec![
            SpecialistGate::SecurityScanning,
            SpecialistGate::Validation,
            SpecialistGate::ReleasePreparation,
        ],
    };
    let first = ledger
        .reconcile_specialist_handoffs(&request, 20)
        .expect("reconciles");
    // The blocking security finding holds the contract; validation and
    // release preparation have no current-revision handoff yet.
    assert!(first.holds_progress());
    assert_eq!(first.blocking_gates, vec![SpecialistGate::SecurityScanning]);
    assert_eq!(
        first.missing_gates,
        vec![
            SpecialistGate::Validation,
            SpecialistGate::ReleasePreparation
        ]
    );
    assert_eq!(first.reconciled.len(), 1);

    // A stale handoff (older revision) is never re-anchored silently.
    let stale = handoff(
        SpecialistGate::ReleasePreparation,
        "Release Worker",
        "h-rel-stale",
        20,
        &[],
    );
    ledger
        .record_specialist_handoff(&stale, 25)
        .expect("records");
    let second = ledger
        .reconcile_specialist_handoffs(&request, 30)
        .expect("reconciles");
    assert_eq!(second.stale.len(), 1);
    assert!(
        second
            .missing_gates
            .contains(&SpecialistGate::ReleasePreparation)
    );

    // Evidence at the current revision clears the gate; the reconciliation
    // only reports it, and never marks the task complete.
    let cleared = handoff(
        SpecialistGate::SecurityScanning,
        "Security Worker",
        "h-sec-2",
        21,
        &[],
    );
    ledger
        .record_specialist_handoff(&cleared, 35)
        .expect("records");
    let third = ledger
        .reconcile_specialist_handoffs(
            &SpecialistReconciliationRequest {
                required_gates: vec![SpecialistGate::SecurityScanning],
                ..request
            },
            40,
        )
        .expect("reconciles");
    assert!(third.blocking_gates.is_empty());
    assert!(!third.holds_progress());
    assert!(ledger.task("t").expect("task read").is_none());
}
