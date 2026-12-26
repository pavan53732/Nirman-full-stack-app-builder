//! M2 exit-gate coverage: a task is created, persisted, streamed, paused,
//! resumed, cancelled, and recovered after the control plane restarts.

use nirman_control_plane::{
    Ledger, LedgerError, SessionReducer, SessionTransitionProposal, TaskScheduler, TransitionActor,
};
use nirman_domain::lifecycle::{ProductLifecycleState, TaskExecutionState};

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
    // TA §58.9). Migrations are additive; no earlier version is rewritten.
    assert_eq!(ledger.schema_version().expect("version"), 13);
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
