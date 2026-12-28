//! M2 exit-gate coverage: a task is created, persisted, streamed, paused,
//! resumed, cancelled, and recovered after the control plane restarts.

use nirman_control_plane::{
    Ledger, LedgerError, SessionReducer, SessionTransitionProposal, SkillEvent, TaskScheduler,
    TransitionActor,
};
use nirman_domain::ids::EvidenceId;
use nirman_domain::lifecycle::{ProductLifecycleState, TaskExecutionState};
use nirman_domain::validation::ValidationPlan;
use nirman_evidence::{BuildGateRecord, GateStage, ValidationOutcome};

fn temp_db(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("nirman-m2-tests");
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir.join(format!("{name}-{}.db", std::process::id()))
}

#[test]
fn a_task_walks_the_admission_path_and_streams_events() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let scheduler = TaskScheduler::new(&ledger);

    let task = scheduler
        .start("project-1", "task-1", "build a notes app")
        .expect("start");

    assert_eq!(task.state, TaskExecutionState::Running);
    assert_eq!(task.revision, 4);
    let events = ledger.events_after("project-1", 0).expect("events");
    assert_eq!(events.len(), 4);
    assert_eq!(events[0].event_type, "task.created");
    assert_eq!(events[3].event_type, "task.state_changed");
    assert_eq!(events[3].payload["to"], "RUNNING");
    assert_eq!(
        ledger.projection_revision("project-1").expect("revision"),
        4
    );
}

#[test]
fn pause_resume_and_cancel_are_durable_transitions() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let scheduler = TaskScheduler::new(&ledger);
    scheduler.start("p", "t", "goal").expect("start");

    assert_eq!(
        scheduler.pause("t").expect("pause").state,
        TaskExecutionState::Paused
    );
    assert_eq!(
        scheduler.resume("t").expect("resume").state,
        TaskExecutionState::Running
    );
    assert_eq!(
        scheduler.cancel("t").expect("cancel").state,
        TaskExecutionState::CancelRequested
    );
    assert_eq!(
        ledger.task("t").expect("read").expect("exists").state,
        TaskExecutionState::CancelRequested
    );
}

#[test]
fn an_illegal_transition_is_rejected() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let scheduler = TaskScheduler::new(&ledger);
    scheduler.start("p", "t", "goal").expect("start");
    scheduler.cancel("t").expect("cancel");

    let error = scheduler
        .resume("t")
        .expect_err("cancelled task cannot resume");
    assert!(matches!(error, LedgerError::InvalidTransition { .. }));
}

#[test]
fn a_cancel_request_from_a_queued_claimed_task_is_committed_and_releases_the_claim() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let scheduler = TaskScheduler::new(&ledger);
    scheduler.admit("p", "t", "goal").expect("admit");
    assert!(
        scheduler.claim("t", "worker-a").expect("claim").is_some(),
        "the queued task is claimed before it starts"
    );

    // D4: cancellation is admitted from QUEUED, not only from RUNNING.
    let task = scheduler.cancel("t").expect("cancel from QUEUED");
    assert_eq!(task.state, TaskExecutionState::CancelRequested);
    assert_eq!(
        ledger.task("t").expect("read").expect("exists").state,
        TaskExecutionState::CancelRequested
    );
    // Teardown released the claim, so the cancelled task is not ready work.
    assert!(ledger.task_claim("t").expect("claim read").is_none());
    assert!(scheduler.ready_tasks("p").expect("ready").is_empty());
    assert!(
        scheduler.begin_execution("t", "worker-a").is_err(),
        "a cancelled task never starts"
    );
}

#[test]
fn a_restart_rehydrates_a_running_task_into_recovering() {
    let path = temp_db("restart");
    let _ = std::fs::remove_file(&path);

    {
        let ledger = Ledger::open(&path).expect("open");
        TaskScheduler::new(&ledger)
            .start("p", "t", "goal")
            .expect("start");
    }

    let ledger = Ledger::open(&path).expect("reopen");
    let recovered = ledger.recover_interrupted().expect("recover");
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].state, TaskExecutionState::Recovering);
    assert_eq!(recovered[0].task_id, "t");

    let events = ledger.events_after("p", 0).expect("events");
    assert_eq!(
        events.last().expect("last").event_type,
        "task.state_changed"
    );
    assert_eq!(
        events.last().expect("last").payload["actor"],
        "RecoveryAuthority"
    );
    let transitions = ledger.task_transitions("t").expect("transitions");
    assert_eq!(
        transitions.last().expect("last").actor,
        TransitionActor::RecoveryAuthority
    );
    assert_eq!(
        transitions.last().expect("last").to,
        TaskExecutionState::Recovering
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_paused_task_survives_a_restart_unchanged() {
    let path = temp_db("paused");
    let _ = std::fs::remove_file(&path);
    {
        let ledger = Ledger::open(&path).expect("open");
        let scheduler = TaskScheduler::new(&ledger);
        scheduler.start("p", "t", "goal").expect("start");
        scheduler.pause("t").expect("pause");
    }
    let ledger = Ledger::open(&path).expect("reopen");
    let recovered = ledger.recover_interrupted().expect("recover");
    assert_eq!(recovered[0].state, TaskExecutionState::Paused);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn idempotency_returns_the_prior_response_and_rejects_a_conflict() {
    let ledger = Ledger::open_in_memory().expect("ledger");

    assert!(
        ledger
            .lookup_idempotent("k", "fp-1")
            .expect("first")
            .is_none()
    );
    ledger
        .store_idempotent("k", "fp-1", "response-1")
        .expect("store");
    assert_eq!(
        ledger.lookup_idempotent("k", "fp-1").expect("duplicate"),
        Some("response-1".to_owned())
    );
    let error = ledger.lookup_idempotent("k", "fp-2").expect_err("conflict");
    assert!(matches!(error, LedgerError::IdempotencyConflict(_)));
}

#[test]
fn checkpoints_are_recorded_against_the_task_revision() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    TaskScheduler::new(&ledger)
        .start("p", "t", "goal")
        .expect("start");

    let checkpoint = ledger
        .create_checkpoint("t", "before mutation")
        .expect("checkpoint");

    assert_eq!(checkpoint.revision, 4);
    assert_eq!(ledger.checkpoints_for_task("t").expect("list").len(), 1);
    let events = ledger.events_after("p", 0).expect("events");
    assert_eq!(
        events.last().expect("last").event_type,
        "checkpoint.created"
    );
}

#[test]
fn the_ledger_schema_is_versioned() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    // v1 is the M2 task ledger; v2 (M3) adds the provider profile, attempt,
    // external-effect, and usage tables; v3 (M4) adds the checkpoint tier,
    // validity, retention class, revision reference, and body; v4 (M7/M8) adds
    // the derived continuity projection, dependency edges, atomic claims, and
    // claim epochs; v5 adds the session-lifecycle rows committed by the
    // `SessionReducer`; v6 adds worker launch intents, leases, lease epochs,
    // process records, and the external-effect event stream; v7 (M16, M18,
    // M25, M34, M123) adds strategy history, durable task-graph nodes and
    // edges, idempotent runtime-tick decisions, and per-project fair-share
    // state; v8 (M21, M25, M31) adds the launch-capacity reservations a tick
    // commits before selecting work (TA §27.3) and the durable approval store
    // of BS §26.13; v9 (M121) adds the durable conversation store of BS §82 and
    // TA §86 — the aggregate, its messages, proposals, task links, rebase
    // records, continuation commits, and task instructions; v10 (M21) adds the
    // approval card's operation kind, policy reason, and owning authority to
    // the durable approval request; v11 adds terminal sessions and sequenced
    // terminal output; v12 adds durable revision-bound build_gate_records
    // (TA §84.2); v13 adds durable declared validation_plans (schema §2.49,
    // TA §58.9); v14 adds durable skill_admissions and skill_invocation_records
    // (TA §19.1, §57.5, milestone M119); v15 (M110) adds durable continuation
    // triggers (BS §27.11; TA §76.1) and specialist gate handoffs (TA §76.3);
    // v16 (M122) adds committed_change_units and change_report_records
    // (schema §1.74, BS §83, TA §87.5).
    // Migrations are additive; no earlier version is rewritten.
    assert_eq!(ledger.schema_version().expect("version"), 16);
}
/// A checkpoint record as the workspace writes it.
fn checkpoint_body(id: &str, revision: &str, retention: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "tier": "TASK",
        "validity": "VALID",
        "retentionClass": retention,
        "revisionReference": revision,
        "sourceFingerprint": "f".repeat(64),
    })
}

#[test]
fn a_persisted_checkpoint_is_durable_and_supersedes_an_older_revision() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    TaskScheduler::new(&ledger)
        .start("p", "t", "goal")
        .expect("start");

    let first = ledger
        .persist_checkpoint(
            "p",
            &checkpoint_body("cp-1", "source:aaa:1", "INITIAL"),
            "t",
            "first",
        )
        .expect("the first checkpoint persists");
    assert_eq!(first.tier, "TASK");
    assert_eq!(first.validity, "VALID");
    assert_eq!(first.retention_class, "INITIAL");
    assert_eq!(first.revision_reference.as_deref(), Some("source:aaa:1"));
    assert!(
        !first.known_good,
        "no validation snapshot, so not known good"
    );

    ledger
        .persist_checkpoint(
            "p",
            &checkpoint_body("cp-2", "source:bbb:2", "RECENT"),
            "t",
            "second",
        )
        .expect("the second checkpoint persists");
    assert_eq!(
        ledger
            .active_checkpoint("p")
            .expect("the active checkpoint reads")
            .expect("one is valid")
            .checkpoint_id,
        "cp-2",
        "the newest valid checkpoint is the active one"
    );

    // The mutation the scaffold performed moved the revision, so every
    // checkpoint that described the old revision is stale.
    assert_eq!(
        ledger
            .stale_checkpoints_except("p", "source:bbb:2")
            .expect("stale marking succeeds"),
        1
    );
    let rows = ledger.checkpoints_for_task("t").expect("the rows read");
    assert_eq!(rows.len(), 2);
    let stale: Vec<&str> = rows
        .iter()
        .filter(|row| row.validity == "STALE")
        .map(|row| row.checkpoint_id.as_str())
        .collect();
    assert_eq!(stale, vec!["cp-1"], "only the superseded revision is stale");
    assert_eq!(
        ledger
            .active_checkpoint("p")
            .expect("the active checkpoint reads")
            .expect("one is still valid")
            .checkpoint_id,
        "cp-2"
    );
}

#[test]
fn a_checkpoint_without_an_identity_is_refused_before_it_is_written() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    TaskScheduler::new(&ledger)
        .start("p", "t", "goal")
        .expect("start");
    let error = ledger
        .persist_checkpoint("p", &serde_json::json!({ "tier": "TASK" }), "t", "nameless")
        .expect_err("a checkpoint needs an identity");
    assert!(
        matches!(error, LedgerError::MalformedCheckpoint(_)),
        "{error:?}"
    );
    assert_eq!(
        ledger
            .checkpoints_for_task("t")
            .expect("the rows read")
            .len(),
        0
    );
}

#[test]
fn transition_actors_are_a_closed_canonical_set() {
    for actor in TransitionActor::ALL {
        assert_eq!(
            TransitionActor::parse(actor.as_str()).expect("canonical"),
            actor
        );
    }
    for label in [
        "SessionReducer",
        "Worker",
        "lifecycleauthority",
        "",
        " LifecycleAuthority",
    ] {
        let error = TransitionActor::parse(label).expect_err("non-canonical label");
        assert!(
            matches!(error, LedgerError::UnknownTransitionActor(ref token) if token == label),
            "{label}: {error:?}"
        );
    }
}

#[test]
fn admission_stays_queued_and_a_claimed_task_begins_execution() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let scheduler = TaskScheduler::new(&ledger);

    let admitted = scheduler.admit("p", "t1", "goal").expect("admit");
    assert_eq!(admitted.state, TaskExecutionState::Queued);
    assert_eq!(scheduler.ready_tasks("p").expect("ready"), vec!["t1"]);

    let claim = scheduler
        .claim("t1", "worker-a")
        .expect("claim")
        .expect("claimable");
    assert_eq!(claim.worker_id, "worker-a");

    let error = scheduler
        .begin_execution("t1", "worker-b")
        .expect_err("a worker without the claim cannot start");
    assert!(matches!(error, LedgerError::ClaimNotHeld { .. }));

    let running = scheduler
        .begin_execution("t1", "worker-a")
        .expect("begin execution");
    assert_eq!(running.state, TaskExecutionState::Running);
    assert!(
        scheduler.ready_tasks("p").expect("ready").is_empty(),
        "a running task is not in the ready set"
    );

    assert!(scheduler.release("t1", "worker-a").expect("release"));
    assert_eq!(
        ledger.task("t1").expect("read").expect("exists").state,
        TaskExecutionState::Running
    );

    // A claim released before execution returns the task to the ready set.
    scheduler.admit("p", "t2", "goal").expect("admit");
    assert!(scheduler.claim("t2", "worker-a").expect("claim").is_some());
    assert!(scheduler.release("t2", "worker-a").expect("release"));
    assert_eq!(scheduler.ready_tasks("p").expect("ready"), vec!["t2"]);
}

#[test]
fn session_lifecycle_is_committed_only_through_the_reducer() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let reducer = SessionReducer::new(&ledger);

    let session = reducer
        .admit_session(
            "p",
            "s1",
            "session opened",
            TransitionActor::LifecycleAuthority,
        )
        .expect("admit");
    assert_eq!(session.state, ProductLifecycleState::Created);
    assert_eq!(session.revision, 1);

    let planned = reducer
        .commit_session(&SessionTransitionProposal::new(
            "s1",
            ProductLifecycleState::Planning,
            "planning started",
            TransitionActor::LifecycleAuthority,
        ))
        .expect("legal session transition");
    assert_eq!(planned.state, ProductLifecycleState::Planning);
    assert_eq!(planned.revision, 2);

    let error = reducer
        .commit_session(&SessionTransitionProposal::new(
            "s1",
            ProductLifecycleState::Completed,
            "skip the work",
            TransitionActor::LifecycleAuthority,
        ))
        .expect_err("PLANNING cannot jump to COMPLETED");
    assert!(matches!(
        error,
        LedgerError::InvalidSessionTransition { .. }
    ));
    assert_eq!(
        reducer.session("s1").expect("read").expect("exists").state,
        ProductLifecycleState::Planning,
        "a rejected proposal changes no state"
    );

    let error = reducer
        .commit_session(&SessionTransitionProposal::new(
            "missing",
            ProductLifecycleState::Planning,
            "unknown session",
            TransitionActor::LifecycleAuthority,
        ))
        .expect_err("unknown session");
    assert!(matches!(error, LedgerError::SessionNotFound(_)));

    let events = ledger.events_after("p", 0).expect("events");
    let kinds: Vec<&str> = events
        .iter()
        .map(|event| event.event_type.as_str())
        .collect();
    // TA §45.1: the refused session transition is persisted as an integrity
    // event, so no rejection is silent.
    assert_eq!(
        kinds,
        vec![
            "session.created",
            "session.state_changed",
            "session.transition_rejected"
        ]
    );
    assert_eq!(events[1].payload["committedBy"], "LifecycleAuthority");
    assert_eq!(events[2].payload["code"], "INVALID_TRANSITION");
    assert_eq!(events[2].payload["requestedState"], "COMPLETED");
}

#[test]
fn recovery_only_proposes_and_the_reducer_commits() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    TaskScheduler::new(&ledger)
        .start("p", "t", "goal")
        .expect("start");

    let proposals = nirman_control_plane::RecoveryAuthority::new(&ledger)
        .propose_interrupted()
        .expect("propose");
    assert_eq!(proposals.len(), 1);
    assert_eq!(
        ledger.task("t").expect("read").expect("exists").state,
        TaskExecutionState::Running,
        "proposing changes no state"
    );

    let nirman_control_plane::RecoveryProposal::Transition(proposal) = &proposals[0] else {
        panic!("a running task should be proposed for recovery");
    };
    assert_eq!(proposal.proposed_by, TransitionActor::RecoveryAuthority);
    SessionReducer::new(&ledger)
        .commit_task(proposal)
        .expect("commit");
    assert_eq!(
        ledger.task("t").expect("read").expect("exists").state,
        TaskExecutionState::Recovering
    );
}

#[test]
fn build_gate_records_survive_a_restart_and_rerecording_preserves_invalidation() {
    // F-09 (v12) + F-06: `build_gate_records` (TA §84.2) are durable across a
    // restart, and re-recording an existing gate_id refreshes the observation
    // fields without clearing the recorded invalidation.
    let path = temp_db("build-gates");
    let _ = std::fs::remove_file(&path);
    let mut compile = BuildGateRecord::new(
        "gate-compile-1",
        GateStage::Compile,
        "android",
        "env-1",
        "rev-1",
    )
    .with_result(
        "op-compile-1",
        vec![EvidenceId::new("EV-1")],
        ValidationOutcome::Verified,
    );
    compile.recorded_at = 1_000;
    let mut target_build = BuildGateRecord::new(
        "gate-target-build-1",
        GateStage::TargetBuild,
        "android",
        "env-1",
        "rev-1",
    )
    .with_result(
        "op-target-build-1",
        vec![EvidenceId::new("EV-2")],
        ValidationOutcome::Verified,
    );
    target_build.recorded_at = 1_001;

    {
        let ledger = Ledger::open(&path).expect("open");
        ledger
            .record_build_gate("p", "t", &compile)
            .expect("compile gate");
        ledger
            .record_build_gate("p", "t", &target_build)
            .expect("target build gate");
    }

    let ledger = Ledger::open(&path).expect("reopen");
    let active = ledger
        .list_build_gates("p", "t", Some("rev-1"))
        .expect("list");
    assert_eq!(active.len(), 2, "both gate records survive the restart");
    assert_eq!(active[0].gate_id, "gate-compile-1");
    assert_eq!(active[0].stage, GateStage::Compile);
    assert_eq!(active[0].evidence_ids, vec![EvidenceId::new("EV-1")]);
    assert_eq!(active[0].result, ValidationOutcome::Verified);
    assert_eq!(active[0].recorded_at, 1_000);
    assert_eq!(active[1].gate_id, "gate-target-build-1");
    assert_eq!(active[1].stage, GateStage::TargetBuild);

    let invalidated = ledger
        .invalidate_build_gates("p", "t", Some("rev-1"), "source changed under the gate")
        .expect("invalidate");
    assert_eq!(invalidated, 2);
    assert!(
        ledger
            .list_build_gates("p", "t", None)
            .expect("list")
            .is_empty(),
        "an invalidated gate is no longer an active gate"
    );

    let mut refreshed = compile.clone();
    refreshed.recorded_at = 2_000;
    ledger
        .record_build_gate("p", "t", &refreshed)
        .expect("re-record");
    assert!(
        ledger
            .list_build_gates("p", "t", Some("rev-1"))
            .expect("list")
            .is_empty(),
        "a re-recorded gate stays invalidated; invalidation history is preserved"
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn validation_plans_survive_a_restart_and_invalidate_by_revision() {
    // F-09 (v13): `validation_plans` (BS §52.10.1, TA §58.9) are durable across
    // a restart and invalidate per project revision.
    let path = temp_db("validation-plans");
    let _ = std::fs::remove_file(&path);
    let plan = |plan_id: &str, revision: &str| ValidationPlan {
        plan_id: plan_id.to_owned(),
        task_id: "t".to_owned(),
        project_revision: revision.to_owned(),
        affected_nodes: vec!["node-1".to_owned()],
        required_checks: vec!["check-1".to_owned()],
        focused_checks: Vec::new(),
        expanded_checks: Vec::new(),
        risk_score: 0.25,
        device_matrix: Vec::new(),
        resource_reservations: Vec::new(),
        stop_conditions: Vec::new(),
        evidence_requirements: vec!["build".to_owned()],
        program: String::new(),
        args: Vec::new(),
        expected_outcome: String::new(),
        owner: String::new(),
        check_bindings: Vec::new(),
        unresolved_mandatory_checks: Vec::new(),
    };

    {
        let ledger = Ledger::open(&path).expect("open");
        ledger
            .record_validation_plan("p", &plan("plan-1", "rev-1"))
            .expect("plan-1");
        ledger
            .record_validation_plan("p", &plan("plan-2", "rev-2"))
            .expect("plan-2");
    }

    let ledger = Ledger::open(&path).expect("reopen");
    assert_eq!(
        ledger.validation_plan("p", "plan-1").expect("load"),
        Some(plan("plan-1", "rev-1"))
    );
    assert_eq!(
        ledger
            .list_validation_plans("p", "t", None)
            .expect("list")
            .len(),
        2
    );
    assert_eq!(
        ledger
            .list_validation_plans("p", "t", Some("rev-1"))
            .expect("list"),
        vec![plan("plan-1", "rev-1")]
    );

    // Re-recording the same plan is idempotent; a changed record under an
    // existing plan_id is rejected.
    ledger
        .record_validation_plan("p", &plan("plan-1", "rev-1"))
        .expect("identical re-record is idempotent");
    let mut changed = plan("plan-1", "rev-1");
    changed.risk_score = 0.5;
    assert!(matches!(
        ledger.record_validation_plan("p", &changed),
        Err(LedgerError::InvalidValidationPlan(_))
    ));

    let invalidated = ledger
        .invalidate_validation_plans("p", "t", Some("rev-1"), "dependency changed")
        .expect("invalidate");
    assert_eq!(invalidated, 1);
    assert_eq!(ledger.validation_plan("p", "plan-1").expect("load"), None);
    assert_eq!(
        ledger.list_validation_plans("p", "t", None).expect("list"),
        vec![plan("plan-2", "rev-2")],
        "only the invalidated revision leaves the active plans"
    );
    let _ = std::fs::remove_file(&path);
}

fn skill_admission(id: &str, decision: &str) -> serde_json::Value {
    serde_json::json!({
        "admissionId": id,
        "skillId": "demo-skill",
        "skillVersion": "1.0.0",
        "sessionId": "session-1",
        "taskId": "t",
        "environmentFingerprint": "fp-1",
        "environmentCapabilityRecordId": "env-1",
        "requiredCapabilities": ["HOST_TOOL_OBSERVATION"],
        "capabilityResolution": { "HOST_TOOL_OBSERVATION": "AVAILABLE" },
        "decision": decision,
        "decisionReason": "every requirement is satisfied",
        "scanStatus": "SCANNED",
        "trustStatus": "ADMITTED",
        "policyDecisionId": "policy-1",
        "decidedAt": "2026-12-26T00:00:00Z"
    })
}

fn skill_invocation(id: &str, admission_id: &str) -> serde_json::Value {
    serde_json::json!({
        "invocationId": id,
        "admissionId": admission_id,
        "skillId": "demo-skill",
        "skillVersion": "1.0.0",
        "sessionId": "session-1",
        "taskId": "t",
        "workerId": "worker-1",
        "projectRevision": "rev-1",
        "environmentFingerprint": "fp-1",
        "inputRef": null,
        "outputRef": null,
        "toolCallIds": [],
        "evidenceIds": [],
        "outcome": null,
        "invalidatedBy": null,
        "startedAt": "2026-12-26T00:00:01Z",
        "completedAt": null
    })
}

fn skill_event(event_type: &str) -> SkillEvent<'_> {
    SkillEvent {
        event_type,
        task_id: Some("t"),
        payload: serde_json::json!({}),
    }
}

/// `skill_admissions` and `skill_invocation_records` are durable ledger rows
/// (TA §19.1, §57.5; milestone M119): an admission decision is immutable, an
/// invocation survives a restart with its pinned identity, and invalidation
/// names the bound identity that changed. Each row is committed with its
/// event in one transaction, so a row never exists without its event.
#[test]
fn skill_admission_and_invocation_records_are_durable_and_immutable() {
    let path = temp_db("skill-records");
    let _ = std::fs::remove_file(&path);
    let ledger = Ledger::open(&path).expect("ledger");
    ledger
        .create_task("p", "t", "invoke a skill")
        .expect("task");

    let admission = skill_admission("admission-1", "ADMITTED");
    ledger
        .record_skill_admission("p", &admission, &skill_event("skill.admission.decided"))
        .expect("admission");

    // An admission decision is immutable: re-recording it is refused, so a
    // skill recorded as NOT_INVOCABLE or BLOCKED can never be rewritten as
    // ADMITTED (TA §19.1).
    let mut rewritten = admission.clone();
    rewritten["decision"] = serde_json::json!("BLOCKED");
    assert!(matches!(
        ledger.record_skill_admission("p", &rewritten, &skill_event("skill.admission.decided")),
        Err(LedgerError::InvalidSkillRecord(_))
    ));

    let invocation = skill_invocation("invocation-1", "admission-1");
    ledger
        .record_skill_invocation("p", &invocation, &skill_event("skill.invoked"))
        .expect("invocation")
        .expect("a new invocation appends one event");

    let events = ledger.events_after("p", 0).expect("events");
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "skill.admission.decided")
            .count(),
        1,
        "the refused rewrite appended no event"
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "skill.invoked")
            .count(),
        1
    );

    let reopened = Ledger::open(&path).expect("reopen");
    assert_eq!(
        reopened.skill_admissions("p", "t").expect("admissions"),
        vec![admission]
    );
    assert_eq!(
        reopened.skill_invocations("p", "t").expect("invocations"),
        vec![invocation]
    );

    let invalidated = reopened
        .invalidate_skill_invocations("p", "t", "SKILL_VERSION_CHANGED")
        .expect("invalidate");
    assert_eq!(invalidated, 1);
    let records = reopened.skill_invocations("p", "t").expect("invocations");
    assert_eq!(records[0]["invalidatedBy"], "SKILL_VERSION_CHANGED");
    assert_eq!(
        reopened
            .invalidate_skill_invocations("p", "t", "SKILL_VERSION_CHANGED")
            .expect("second invalidation"),
        0,
        "an invalidated invocation is not invalidated twice"
    );
    assert_eq!(
        reopened
            .events_after("p", 0)
            .expect("events")
            .iter()
            .filter(|event| event.event_type == "skill.invocations.invalidated")
            .count(),
        1,
        "only the invalidating write appended an event"
    );
    let _ = std::fs::remove_file(&path);
}

/// N1 (TA §19.1): an invocation requires a recorded admission for the same
/// project that is ADMITTED and pins the same skill, version, session, task,
/// and environment fingerprint. Nothing is persisted otherwise.
#[test]
fn a_skill_invocation_requires_a_recorded_matching_admitted_admission() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    ledger
        .create_task("p", "t", "invoke a skill")
        .expect("task");

    assert!(matches!(
        ledger.record_skill_invocation(
            "p",
            &skill_invocation("invocation-1", "admission-missing"),
            &skill_event("skill.invoked")
        ),
        Err(LedgerError::InvalidSkillRecord(_))
    ));

    ledger
        .record_skill_admission(
            "p",
            &skill_admission("admission-blocked", "BLOCKED"),
            &skill_event("skill.admission.decided"),
        )
        .expect("blocked admission is recordable");
    assert!(matches!(
        ledger.record_skill_invocation(
            "p",
            &skill_invocation("invocation-2", "admission-blocked"),
            &skill_event("skill.invoked")
        ),
        Err(LedgerError::InvalidSkillRecord(_))
    ));

    ledger
        .record_skill_admission(
            "p",
            &skill_admission("admission-1", "ADMITTED"),
            &skill_event("skill.admission.decided"),
        )
        .expect("admitted admission");
    let mut wrong_fingerprint = skill_invocation("invocation-3", "admission-1");
    wrong_fingerprint["environmentFingerprint"] = serde_json::json!("fp-other");
    assert!(matches!(
        ledger.record_skill_invocation("p", &wrong_fingerprint, &skill_event("skill.invoked")),
        Err(LedgerError::InvalidSkillRecord(_))
    ));
    let mut wrong_version = skill_invocation("invocation-4", "admission-1");
    wrong_version["skillVersion"] = serde_json::json!("2.0.0");
    assert!(matches!(
        ledger.record_skill_invocation("p", &wrong_version, &skill_event("skill.invoked")),
        Err(LedgerError::InvalidSkillRecord(_))
    ));
    let mut wrong_task = skill_invocation("invocation-5", "admission-1");
    wrong_task["taskId"] = serde_json::json!("t-other");
    assert!(matches!(
        ledger.record_skill_invocation("p", &wrong_task, &skill_event("skill.invoked")),
        Err(LedgerError::InvalidSkillRecord(_))
    ));

    assert!(
        ledger
            .skill_invocations("p", "t")
            .expect("invocations")
            .is_empty()
    );
    assert!(
        !ledger
            .events_after("p", 0)
            .expect("events")
            .iter()
            .any(|event| event.event_type == "skill.invoked"),
        "a refused invocation appends no event"
    );

    // Allocations derive from committed rows, so they survive a restart and
    // never take an identity an immutable admission holds.
    assert_eq!(
        ledger.next_skill_admission_id("p").expect("next admission"),
        "admission-000002",
        "admission-1 is committed, so the next allocation cannot repeat its number"
    );
    assert_eq!(
        ledger
            .next_skill_invocation_id("p")
            .expect("next invocation"),
        "invocation-000001"
    );
}

/// N1 (TA §19.1): the admission decision vocabulary is closed and an ADMITTED
/// admission must carry the completed scan, the ADMITTED trust outcome, and a
/// usable classification for every required capability.
#[test]
fn skill_admission_decisions_and_admitted_invariants_are_validated() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    ledger
        .create_task("p", "t", "invoke a skill")
        .expect("task");

    let bad_decision = skill_admission("admission-1", "APPROVED");
    assert!(matches!(
        ledger.record_skill_admission("p", &bad_decision, &skill_event("skill.admission.decided")),
        Err(LedgerError::InvalidSkillRecord(_))
    ));

    let mut unscanned = skill_admission("admission-2", "ADMITTED");
    unscanned["scanStatus"] = serde_json::json!("DISCOVERED");
    assert!(matches!(
        ledger.record_skill_admission("p", &unscanned, &skill_event("skill.admission.decided")),
        Err(LedgerError::InvalidSkillRecord(_))
    ));

    let mut revoked = skill_admission("admission-3", "ADMITTED");
    revoked["trustStatus"] = serde_json::json!("REVOKED");
    assert!(matches!(
        ledger.record_skill_admission("p", &revoked, &skill_event("skill.admission.decided")),
        Err(LedgerError::InvalidSkillRecord(_))
    ));

    let mut unavailable = skill_admission("admission-4", "ADMITTED");
    unavailable["capabilityResolution"] =
        serde_json::json!({ "HOST_TOOL_OBSERVATION": "UNAVAILABLE" });
    assert!(matches!(
        ledger.record_skill_admission("p", &unavailable, &skill_event("skill.admission.decided")),
        Err(LedgerError::InvalidSkillRecord(_))
    ));

    let mut undeclared = skill_admission("admission-5", "ADMITTED");
    undeclared["requiredCapabilities"] = serde_json::json!([]);
    assert!(matches!(
        ledger.record_skill_admission("p", &undeclared, &skill_event("skill.admission.decided")),
        Err(LedgerError::InvalidSkillRecord(_))
    ));

    let not_an_object = serde_json::json!("admission");
    assert!(matches!(
        ledger.record_skill_admission("p", &not_an_object, &skill_event("skill.admission.decided")),
        Err(LedgerError::InvalidSkillRecord(_))
    ));

    assert!(
        ledger
            .skill_admissions("p", "t")
            .expect("admissions")
            .is_empty()
    );
    assert!(
        !ledger
            .events_after("p", 0)
            .expect("events")
            .iter()
            .any(|event| event.event_type == "skill.admission.decided"),
        "a refused admission appends no event"
    );
}

/// B1/B2 (TA §19.1): the invocation lifecycle is monotonic and idempotent. The
/// pins are immutable, an identical resubmission is a no-op, a stale begin
/// never erases an outcome, completion, or invalidation, and every illegal or
/// conflicting transition is refused without touching the stored row.
#[test]
fn a_skill_invocation_lifecycle_is_monotonic_and_idempotent() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    ledger
        .create_task("p", "t", "invoke a skill")
        .expect("task");
    ledger
        .record_skill_admission(
            "p",
            &skill_admission("admission-1", "ADMITTED"),
            &skill_event("skill.admission.decided"),
        )
        .expect("admission");

    let count = |event_type: &str| {
        ledger
            .events_after("p", 0)
            .expect("events")
            .iter()
            .filter(|event| event.event_type == event_type)
            .count()
    };
    let begin = skill_invocation("invocation-1", "admission-1");
    let sequence = ledger
        .record_skill_invocation("p", &begin, &skill_event("skill.invoked"))
        .expect("begin")
        .expect("a new invocation appends one event");
    assert!(sequence >= 2);
    assert_eq!(count("skill.invoked"), 1);

    // An identical resubmission is a no-op that appends no event.
    assert_eq!(
        ledger
            .record_skill_invocation("p", &begin, &skill_event("skill.invoked"))
            .expect("identical resubmission"),
        None
    );
    assert_eq!(count("skill.invoked"), 1);

    // A changed pin is refused.
    let mut changed_pin = begin.clone();
    changed_pin["workerId"] = serde_json::json!("worker-2");
    assert!(matches!(
        ledger.record_skill_invocation("p", &changed_pin, &skill_event("skill.invoked")),
        Err(LedgerError::InvalidSkillRecord(_))
    ));

    // Outcome and completedAt are recorded together.
    let mut only_outcome = begin.clone();
    only_outcome["outcome"] = serde_json::json!("COMPLETED");
    assert!(matches!(
        ledger.record_skill_invocation(
            "p",
            &only_outcome,
            &skill_event("skill.invocation.completed")
        ),
        Err(LedgerError::InvalidSkillRecord(_))
    ));

    let mut completed = begin.clone();
    completed["outcome"] = serde_json::json!("COMPLETED");
    completed["completedAt"] = serde_json::json!("2026-12-26T00:01:00Z");
    completed["outputRef"] = serde_json::json!("artifact-1");
    ledger
        .record_skill_invocation("p", &completed, &skill_event("skill.invocation.completed"))
        .expect("complete")
        .expect("completion appends one event");
    assert_eq!(count("skill.invocation.completed"), 1);

    // A stale begin must not erase the recorded outcome, and a second outcome
    // or a changed completion is refused.
    assert!(matches!(
        ledger.record_skill_invocation("p", &begin, &skill_event("skill.invoked")),
        Err(LedgerError::InvalidSkillRecord(_))
    ));
    let mut changed_outcome = completed.clone();
    changed_outcome["outcome"] = serde_json::json!("FAILED");
    assert!(matches!(
        ledger.record_skill_invocation(
            "p",
            &changed_outcome,
            &skill_event("skill.invocation.completed")
        ),
        Err(LedgerError::InvalidSkillRecord(_))
    ));
    let stored = ledger.skill_invocations("p", "t").expect("invocations");
    assert_eq!(stored[0]["outcome"], "COMPLETED");
    assert_eq!(stored[0]["outputRef"], "artifact-1");
    assert_eq!(stored[0]["completedAt"], "2026-12-26T00:01:00Z");

    // A completed invocation is not invalidated by a later environment change.
    assert_eq!(
        ledger
            .invalidate_skill_invocations("p", "t", "ENVIRONMENT_FINGERPRINT_CHANGED")
            .expect("invalidate completed"),
        0
    );
    assert_eq!(
        ledger.skill_invocations("p", "t").expect("invocations")[0]["invalidatedBy"],
        serde_json::Value::Null
    );

    // Invalidating a pending invocation ends its lifecycle: a later completion
    // or begin is refused and a second invalidation changes nothing.
    ledger
        .record_skill_invocation(
            "p",
            &skill_invocation("invocation-2", "admission-1"),
            &skill_event("skill.invoked"),
        )
        .expect("begin second")
        .expect("event");
    assert_eq!(
        ledger
            .invalidate_skill_invocations("p", "t", "PROJECT_REVISION_CHANGED")
            .expect("invalidate"),
        1
    );
    let mut stale_completion = skill_invocation("invocation-2", "admission-1");
    stale_completion["outcome"] = serde_json::json!("COMPLETED");
    stale_completion["completedAt"] = serde_json::json!("2026-12-26T00:02:00Z");
    assert!(matches!(
        ledger.record_skill_invocation(
            "p",
            &stale_completion,
            &skill_event("skill.invocation.completed")
        ),
        Err(LedgerError::InvalidSkillRecord(_))
    ));
    assert!(matches!(
        ledger.record_skill_invocation(
            "p",
            &skill_invocation("invocation-2", "admission-1"),
            &skill_event("skill.invoked")
        ),
        Err(LedgerError::InvalidSkillRecord(_))
    ));
    let stored = ledger.skill_invocations("p", "t").expect("invocations");
    assert_eq!(stored[1]["invalidatedBy"], "PROJECT_REVISION_CHANGED");
    assert_eq!(stored[1]["outcome"], serde_json::Value::Null);
    assert_eq!(
        ledger
            .invalidate_skill_invocations("p", "t", "PROJECT_REVISION_CHANGED")
            .expect("second invalidation"),
        0
    );
    assert_eq!(count("skill.invocations.invalidated"), 1);
}

/// B3 (TA §19.1): invalidation is one transaction over pending rows only. A
/// malformed stored body fails the whole call and leaves every row untouched.
#[test]
fn invalidating_invocations_is_transactional_and_rejects_malformed_bodies() {
    let path = temp_db("skill-invalidate-atomic");
    let _ = std::fs::remove_file(&path);
    let ledger = Ledger::open(&path).expect("ledger");
    ledger
        .create_task("p", "t", "invoke a skill")
        .expect("task");
    ledger
        .record_skill_admission(
            "p",
            &skill_admission("admission-1", "ADMITTED"),
            &skill_event("skill.admission.decided"),
        )
        .expect("admission");
    for id in ["invocation-1", "invocation-2"] {
        ledger
            .record_skill_invocation(
                "p",
                &skill_invocation(id, "admission-1"),
                &skill_event("skill.invoked"),
            )
            .expect("begin")
            .expect("event");
    }

    {
        let connection = rusqlite::Connection::open(&path).expect("side connection");
        connection
            .execute(
                "UPDATE skill_invocation_records SET body = 'not json'
                 WHERE invocation_id = 'invocation-2'",
                [],
            )
            .expect("corrupt one stored body");
    }
    assert!(matches!(
        ledger.invalidate_skill_invocations("p", "t", "PROJECT_REVISION_CHANGED"),
        Err(LedgerError::InvalidSkillRecord(_))
    ));
    {
        let connection = rusqlite::Connection::open(&path).expect("side connection");
        let pending: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM skill_invocation_records
                 WHERE invalidated_by = '' AND outcome = ''",
                [],
                |row| row.get(0),
            )
            .expect("count pending");
        assert_eq!(pending, 2, "the failed invalidation updated no row");
        connection
            .execute(
                "UPDATE skill_invocation_records SET body = ?2
                 WHERE invocation_id = ?1",
                rusqlite::params![
                    "invocation-2",
                    skill_invocation("invocation-2", "admission-1").to_string()
                ],
            )
            .expect("restore the stored body");
    }
    assert!(
        !ledger
            .events_after("p", 0)
            .expect("events")
            .iter()
            .any(|event| event.event_type == "skill.invocations.invalidated"),
        "the failed invalidation appended no event"
    );
    assert_eq!(
        ledger
            .invalidate_skill_invocations("p", "t", "PROJECT_REVISION_CHANGED")
            .expect("invalidate after repair"),
        2
    );
    let _ = std::fs::remove_file(&path);
}

/// B4 (TA §19.1, §57.5): a skill row and its event commit in one SQLite
/// transaction. An injected event failure leaves neither a phantom row nor a
/// row without its event.
#[test]
fn a_skill_row_and_its_event_commit_in_one_transaction() {
    let path = temp_db("skill-event-atomic");
    let _ = std::fs::remove_file(&path);
    let ledger = Ledger::open(&path).expect("ledger");
    ledger
        .create_task("p", "t", "invoke a skill")
        .expect("task");

    let connection = rusqlite::Connection::open(&path).expect("side connection");
    connection
        .execute_batch(
            "CREATE TRIGGER fail_skill_event BEFORE INSERT ON events
             WHEN NEW.event_type = 'skill.admission.decided'
             BEGIN SELECT RAISE(ABORT, 'injected event failure'); END;",
        )
        .expect("trigger");
    assert!(
        ledger
            .record_skill_admission(
                "p",
                &skill_admission("admission-1", "ADMITTED"),
                &skill_event("skill.admission.decided")
            )
            .is_err(),
        "the injected event failure fails the admission write"
    );
    assert!(
        ledger
            .skill_admissions("p", "t")
            .expect("admissions")
            .is_empty(),
        "a failed event write leaves no phantom admission row"
    );
    assert!(
        !ledger
            .events_after("p", 0)
            .expect("events")
            .iter()
            .any(|event| event.event_type == "skill.admission.decided")
    );
    connection
        .execute_batch("DROP TRIGGER fail_skill_event;")
        .expect("drop trigger");

    ledger
        .record_skill_admission(
            "p",
            &skill_admission("admission-1", "ADMITTED"),
            &skill_event("skill.admission.decided"),
        )
        .expect("admission after the failure is cleared");

    connection
        .execute_batch(
            "CREATE TRIGGER fail_skill_invoked BEFORE INSERT ON events
             WHEN NEW.event_type = 'skill.invoked'
             BEGIN SELECT RAISE(ABORT, 'injected event failure'); END;",
        )
        .expect("trigger");
    assert!(
        ledger
            .record_skill_invocation(
                "p",
                &skill_invocation("invocation-1", "admission-1"),
                &skill_event("skill.invoked")
            )
            .is_err(),
        "the injected event failure fails the invocation write"
    );
    assert!(
        ledger
            .skill_invocations("p", "t")
            .expect("invocations")
            .is_empty(),
        "a failed event write leaves no phantom invocation row"
    );
    let _ = std::fs::remove_file(&path);
}
