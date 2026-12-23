//! Durable guarantees the control plane must not lose: worker admission,
//! heartbeat interruption, launch capacity, known-good binding, transition
//! premises, and the durable approval store.
//!
//! Each test names the defect it covers:
//! * CP-5 worker activation requires the verified handshake (TA §5.2, BS §33.3)
//! * CP-6 a heartbeat timeout records `TIMED_OUT` (TA §5.2, §27.4)
//! * CP-7 no task is selected for launch without a durable reservation
//!   (BS §26.3, TA §27.3)
//! * CP-8 a launch intent enforces runnable state, claim ownership, and
//!   concurrency limits (BS §26.3)
//! * CP-9 known-good requires bound evidence (BS §11.5)
//! * CP-10 a transition verifies its premises and a rejection is durable
//!   (TA §5.1, §45.1)

use nirman_control_plane::{
    ApprovalChoice, ApprovalContext, ApprovalRequest, ApprovalRequestInput, ApprovalRequestRecord,
    ApprovalRequestState, ApprovalResolution, DecisionOutcome, DecisionScope, FairShareConfig,
    KnownGoodEvidence, Ledger, LedgerError, RuntimeCapacityPolicy, RuntimeLoop, RuntimeTickInput,
    SessionReducer, SessionTransitionProposal, TaskScheduler, TransitionActor, TransitionFence,
    TransitionProposal, WorkerLaunchCapacity, WorkerLaunchIntentRecord, WorkerState, choice_token,
    derive_launch_handshake_digest,
};
use nirman_domain::lifecycle::{ProductLifecycleState, TaskExecutionState};
use nirman_policy::{ApprovalBinding, PolicyOutcome, RiskClass};

fn temp_db(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("nirman-control-plane-durable-tests");
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir.join(format!("{name}-{}.db", std::process::id()))
}

fn intent(run: &str, task: &str, duration: u64) -> WorkerLaunchIntentRecord {
    WorkerLaunchIntentRecord {
        worker_run_id: run.to_owned(),
        task_id: task.to_owned(),
        node_id: "node-1".to_owned(),
        workspace: "C:/workspace".to_owned(),
        role: "coder".to_owned(),
        execution_profile: "default".to_owned(),
        model_profile_id: "profile-1".to_owned(),
        pipe_name: format!(r"\\.\pipe\nirman-{run}"),
        executable_path: "NirmanWorker.exe".to_owned(),
        executable_version: "0.1.0".to_owned(),
        lease_duration_seconds: duration,
        resource_snapshot: None,
    }
}

fn tick_input(key: &str, now: u64, max_launches: usize) -> RuntimeTickInput {
    RuntimeTickInput {
        tick_key: key.to_owned(),
        project_id: None,
        event_watermark: 1,
        scheduler_config_version: 1,
        max_launches,
        stale_claim_before: now,
        now,
    }
}

// ---------------------------------------------------------------- CP-5

#[test]
fn a_heartbeat_cannot_activate_a_worker_without_the_handshake() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    TaskScheduler::new(&ledger)
        .admit("p", "t", "goal")
        .expect("task");
    let lease = ledger
        .persist_worker_launch_intent_at(&intent("run-1", "t", 60), 1_000)
        .expect("intent");
    ledger
        .record_worker_process_started("run-1", 4242, 1_010)
        .expect("process");

    ledger
        .record_worker_heartbeat(&lease.lease_id, 1, 1_020)
        .expect("heartbeat");
    assert_eq!(
        ledger
            .worker_run("run-1")
            .expect("run")
            .expect("exists")
            .state,
        WorkerState::Starting,
        "CP-5: renewal must not admit the worker"
    );

    // A digest that is not the launch record's digest admits nothing.
    let error = ledger
        .record_worker_handshake_verified("run-1", "0000000000000000", 1_021)
        .expect_err("a forged handshake is refused");
    assert!(
        matches!(error, LedgerError::WorkerHandshakeDigestMismatch { .. }),
        "{error:?}"
    );
    assert_eq!(
        ledger
            .worker_run("run-1")
            .expect("run")
            .expect("exists")
            .state,
        WorkerState::Starting
    );

    let run = ledger.worker_run("run-1").expect("run").expect("exists");
    let digest = derive_launch_handshake_digest(&run);
    ledger
        .record_worker_handshake_verified("run-1", &digest, 1_022)
        .expect("verified handshake");
    assert_eq!(
        ledger
            .worker_run("run-1")
            .expect("run")
            .expect("exists")
            .state,
        WorkerState::Active
    );
    let events = ledger.events_after("p", 0).expect("events");
    let handshake = events
        .iter()
        .find(|event| event.event_type == "worker.handshake_verified")
        .expect("handshake event");
    assert_eq!(handshake.payload["connectionState"], "ACTIVE");
}

#[test]
fn a_handshake_needs_a_running_attempt_on_a_live_lease() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    TaskScheduler::new(&ledger)
        .admit("p", "t", "goal")
        .expect("task");
    ledger
        .persist_worker_launch_intent_at(&intent("run-1", "t", 60), 1_000)
        .expect("intent");
    let run = ledger.worker_run("run-1").expect("run").expect("exists");
    let digest = derive_launch_handshake_digest(&run);

    // CREATED means no process was recorded: nothing can handshake yet.
    let error = ledger
        .record_worker_handshake_verified("run-1", &digest, 1_005)
        .expect_err("CREATED awaits no handshake");
    assert!(
        matches!(
            error,
            LedgerError::WorkerNotAwaitingHandshake {
                state: WorkerState::Created,
                ..
            }
        ),
        "{error:?}"
    );

    ledger
        .record_worker_process_started("run-1", 4242, 1_010)
        .expect("process");
    // BS §33.3: a lease is renewed only while it is still valid, so a handshake
    // at or after expiry admits nothing.
    let error = ledger
        .record_worker_handshake_verified("run-1", &digest, 1_060)
        .expect_err("an expired lease cannot admit a worker");
    assert!(
        matches!(error, LedgerError::WorkerLeaseExpired { .. }),
        "{error:?}"
    );
}

// ---------------------------------------------------------------- CP-6

#[test]
fn a_heartbeat_timeout_records_timed_out_and_a_lost_process_records_failed() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let scheduler = TaskScheduler::new(&ledger);
    scheduler.admit("p", "t1", "goal").expect("task");
    scheduler.admit("p", "t2", "goal").expect("task");

    let timed_out = ledger
        .persist_worker_launch_intent_at(&intent("run-1", "t1", 60), 1_000)
        .expect("intent");
    ledger
        .record_worker_process_started("run-1", 4242, 1_010)
        .expect("process");
    // A longer window keeps the second attempt out of the expiry sweep below.
    let lost = ledger
        .persist_worker_launch_intent_at(&intent("run-2", "t2", 600), 1_000)
        .expect("intent");
    ledger
        .record_worker_process_started("run-2", 4343, 1_010)
        .expect("process");

    // The threshold passed without a heartbeat: TIMED_OUT, the recoverable
    // interruption of TA §5.2, not FAILED.
    let reclaims = ledger
        .reclaim_expired_worker_leases(1_060)
        .expect("reclaim");
    assert_eq!(reclaims.len(), 1);
    assert_eq!(reclaims[0].lease.lease_id, timed_out.lease_id);
    let run = ledger.worker_run("run-1").expect("run").expect("exists");
    assert_eq!(run.state, WorkerState::TimedOut);
    let events = ledger.events_after("p", 0).expect("events");
    let reclaim_event = events
        .iter()
        .find(|event| event.event_type == "worker.lease_reclaimed")
        .expect("reclaim event");
    assert_eq!(reclaim_event.payload["recordedState"], "TIMED_OUT");
    assert_eq!(reclaim_event.payload["disposition"], "REQUEUE");

    // Liveness inspection that found the process gone is a crash: FAILED.
    ledger
        .reclaim_worker_lease("run-2", 1_020)
        .expect("lost worker reclaim");
    assert_eq!(
        ledger
            .worker_run("run-2")
            .expect("run")
            .expect("exists")
            .state,
        WorkerState::Failed
    );
    assert_ne!(lost.lease_id, timed_out.lease_id);
}

// ---------------------------------------------------------------- CP-7

#[test]
fn no_task_is_selected_for_launch_without_a_durable_reservation() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let scheduler = TaskScheduler::new(&ledger);
    for task in ["t1", "t2", "t3"] {
        scheduler.admit("p", task, "goal").expect("task");
    }
    let runtime = RuntimeLoop::new(&ledger, FairShareConfig::default());
    let decision = runtime.tick(&tick_input("tick-1", 1_000, 2)).expect("tick");

    assert_eq!(decision.selected_tasks.len(), 2);
    assert_eq!(
        decision.reservations.len(),
        decision.selected_tasks.len(),
        "CP-7: every selected task carries its reservation"
    );
    for (task_id, reservation) in decision
        .selected_tasks
        .iter()
        .zip(decision.reservations.iter())
    {
        assert_eq!(&reservation.task_id, task_id);
        let stored = ledger
            .launch_reservation(&reservation.reservation_id)
            .expect("read")
            .expect("the reservation is durable before the decision");
        assert_eq!(stored.task_id, *task_id);
        assert!(stored.is_live_at(1_000));
        assert_eq!(stored.tick_key, "tick-1");
        assert!(!stored.workspace.is_empty());
    }
    // The reservation is what the tick event names, so a reconnecting UI can
    // read the same decision the runtime committed.
    let events = ledger.events_after("p", 0).expect("events");
    let tick_event = events
        .iter()
        .find(|event| event.event_type == "runtime.tick")
        .expect("tick event");
    assert_eq!(
        tick_event.payload["reservations"]
            .as_array()
            .expect("ids")
            .len(),
        2
    );

    // A replay of the same tick returns the stored decision and books no second
    // reservation.
    let replay = runtime
        .tick(&tick_input("tick-1", 1_000, 2))
        .expect("replay");
    assert!(replay.replayed);
    assert_eq!(
        ledger.live_launch_reservations(1_000).expect("live").len(),
        2
    );
}

#[test]
fn the_tick_defers_work_the_capacity_envelope_refuses() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let scheduler = TaskScheduler::new(&ledger);
    for task in ["t1", "t2"] {
        scheduler.admit("p", task, "goal").expect("task");
    }
    let policy = RuntimeCapacityPolicy {
        capacity: WorkerLaunchCapacity {
            max_active_workers: 1,
            ..WorkerLaunchCapacity::default()
        },
        ..RuntimeCapacityPolicy::default()
    };
    let runtime = RuntimeLoop::new(&ledger, FairShareConfig::default()).with_capacity(policy);
    let decision = runtime.tick(&tick_input("tick-1", 1_000, 2)).expect("tick");

    assert_eq!(
        decision.selected_tasks.len(),
        1,
        "the worker envelope binds"
    );
    assert_eq!(decision.deferred_tasks.len(), 1);
    assert!(
        decision
            .reason_codes
            .contains(&"WORKER_CAPACITY_EXHAUSTED".to_owned())
    );
    assert_eq!(
        ledger.live_launch_reservations(1_000).expect("live").len(),
        1
    );

    // Provider concurrency binds on its own: the slot is reserved before the
    // task is selected, so only one launch can draw on it.
    let provider = RuntimeCapacityPolicy {
        capacity: WorkerLaunchCapacity {
            provider_concurrency: 1,
            ..WorkerLaunchCapacity::default()
        },
        provider_slot: Some("profile-1".to_owned()),
        ..RuntimeCapacityPolicy::default()
    };
    let ledger = Ledger::open_in_memory().expect("ledger");
    let scheduler = TaskScheduler::new(&ledger);
    for task in ["t1", "t2"] {
        scheduler.admit("p", task, "goal").expect("task");
    }
    let runtime = RuntimeLoop::new(&ledger, FairShareConfig::default()).with_capacity(provider);
    let decision = runtime.tick(&tick_input("tick-1", 1_000, 2)).expect("tick");
    assert_eq!(decision.selected_tasks.len(), 1);
    assert!(
        decision
            .reason_codes
            .contains(&"PROVIDER_CAPACITY_EXHAUSTED".to_owned())
    );
}

#[test]
fn a_restart_releases_reservations_whose_window_closed() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    TaskScheduler::new(&ledger)
        .admit("p", "t", "goal")
        .expect("task");
    let runtime = RuntimeLoop::new(&ledger, FairShareConfig::default());
    let decision = runtime.tick(&tick_input("tick-1", 1_000, 1)).expect("tick");
    assert_eq!(decision.reservations.len(), 1);
    assert_eq!(
        ledger.live_launch_reservations(1_000).expect("live").len(),
        1
    );

    // Past the reservation window the restart scan releases the capacity the
    // launch never used.
    let outcome = runtime
        .resume_after_restart(10_000, 9_000)
        .expect("restart");
    assert_eq!(outcome.released_reservations, 1);
    assert!(
        ledger
            .live_launch_reservations(10_000)
            .expect("live")
            .is_empty()
    );
}

// ---------------------------------------------------------------- CP-8

#[test]
fn a_launch_intent_is_refused_for_a_task_that_cannot_host_a_worker() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let scheduler = TaskScheduler::new(&ledger);
    scheduler.admit("p", "t", "goal").expect("task");
    scheduler.cancel("t").expect("cancel");

    let error = ledger
        .persist_worker_launch_intent_at(&intent("run-1", "t", 60), 1_000)
        .expect_err("a cancelled task hosts no worker");
    assert!(
        matches!(
            error,
            LedgerError::TaskNotRunnableForLaunch {
                state: TaskExecutionState::CancelRequested,
                ..
            }
        ),
        "{error:?}"
    );
    assert!(
        ledger.worker_runs_for_task("t").expect("runs").is_empty(),
        "nothing is written for a refused launch"
    );
}

#[test]
fn a_launch_intent_cannot_take_work_from_the_holder_of_the_claim() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let scheduler = TaskScheduler::new(&ledger);
    scheduler.admit("p", "t", "goal").expect("task");
    assert!(scheduler.claim("t", "worker-a").expect("claim").is_some());

    let error = ledger
        .persist_worker_launch_intent_at(&intent("worker-b", "t", 60), 1_000)
        .expect_err("the claim fences the launch");
    assert!(
        matches!(
            error,
            LedgerError::ClaimNotHeld { ref worker_id, .. } if worker_id == "worker-a"
        ),
        "{error:?}"
    );

    // The claim holder launches; the task-execution state is not changed.
    let lease = ledger
        .persist_worker_launch_intent_at(&intent("worker-a", "t", 60), 1_000)
        .expect("the claim holder launches");
    assert_eq!(lease.task_id, "t");
}

#[test]
fn the_global_worker_envelope_refuses_another_launch() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let scheduler = TaskScheduler::new(&ledger);
    for task in ["t1", "t2"] {
        scheduler.admit("p", task, "goal").expect("task");
    }
    let capacity = WorkerLaunchCapacity {
        max_active_workers: 1,
        ..WorkerLaunchCapacity::default()
    };
    ledger
        .persist_worker_launch_intent_within_capacity(&intent("run-1", "t1", 60), 1_000, &capacity)
        .expect("first launch");

    let error = ledger
        .persist_worker_launch_intent_within_capacity(&intent("run-2", "t2", 60), 1_000, &capacity)
        .expect_err("the global envelope is full");
    assert!(
        matches!(
            error,
            LedgerError::CapacityExhausted {
                scope: "global",
                limit: 1
            }
        ),
        "{error:?}"
    );
    assert_eq!(ledger.worker_runs_for_task("t2").expect("runs").len(), 0);
}

// ---------------------------------------------------------------- CP-9

fn checkpoint_record(id: &str, known_good: bool, evidence: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "projectId": "p",
        "taskId": "t",
        "tier": "FILE",
        "revisionReference": "revision-1",
        "sourceFingerprint": "fnv1a64:0123456789abcdef",
        "filePaths": ["src/Main.kt"],
        "contentHashes": ["sha256:aaa"],
        "validationSnapshotId": "validation-1",
        "restoreReference": "snapshot:file-1",
        "validity": "VALID",
        "knownGood": known_good,
        "retentionClass": "RECENT",
        "evidenceIds": evidence,
        "description": id,
        "createdAt": 1_000,
    })
}

#[test]
fn known_good_requires_evidence_bound_to_the_checkpoint() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    ledger.create_task("p", "t", "goal").expect("task");

    // CP-9: a known-good claim with no evidence is refused, not downgraded.
    let error = ledger
        .persist_checkpoint("p", &checkpoint_record("cp-1", true, &[]), "t", "unbound")
        .expect_err("known-good without evidence");
    assert!(
        matches!(
            error,
            LedgerError::CheckpointKnownGoodWithoutEvidence { .. }
        ),
        "{error:?}"
    );
    assert!(ledger.checkpoints_for_task("t").expect("rows").is_empty());

    let stored = ledger
        .persist_checkpoint(
            "p",
            &checkpoint_record("cp-2", true, &["evidence-1"]),
            "t",
            "bound",
        )
        .expect("bound evidence");
    assert!(stored.known_good);
    assert_eq!(stored.body["evidenceIds"][0], "evidence-1");

    // A promotion bound to another revision or fingerprint is refused.
    let unbound = ledger
        .persist_checkpoint("p", &checkpoint_record("cp-3", false, &[]), "t", "plain")
        .expect("plain checkpoint");
    assert!(!unbound.known_good);
    let error = ledger
        .mark_checkpoint_known_good(
            "cp-3",
            &KnownGoodEvidence {
                validation_snapshot_id: "validation-1".to_owned(),
                evidence_ids: vec!["evidence-1".to_owned()],
                revision_reference: "revision-9".to_owned(),
                source_fingerprint: unbound.source_fingerprint.clone(),
            },
        )
        .expect_err("another revision's evidence proves nothing");
    assert!(
        matches!(
            error,
            LedgerError::CheckpointKnownGoodWithoutEvidence { .. }
        ),
        "{error:?}"
    );
    let error = ledger
        .mark_checkpoint_known_good(
            "cp-3",
            &KnownGoodEvidence {
                validation_snapshot_id: "validation-1".to_owned(),
                evidence_ids: vec!["evidence-1".to_owned()],
                revision_reference: "revision-1".to_owned(),
                source_fingerprint: Some("fnv1a64:ffffffffffffffff".to_owned()),
            },
        )
        .expect_err("another fingerprint is a different source");
    assert!(
        matches!(
            error,
            LedgerError::CheckpointKnownGoodWithoutEvidence { .. }
        ),
        "{error:?}"
    );

    let promoted = ledger
        .mark_checkpoint_known_good(
            "cp-3",
            &KnownGoodEvidence {
                validation_snapshot_id: "validation-1".to_owned(),
                evidence_ids: vec!["evidence-1".to_owned()],
                revision_reference: "revision-1".to_owned(),
                source_fingerprint: unbound.source_fingerprint.clone(),
            },
        )
        .expect("bound promotion");
    assert!(promoted.known_good);
    assert_eq!(promoted.retention_class, "LAST_KNOWN_GOOD");
    assert_eq!(
        ledger
            .last_known_good_checkpoint("t")
            .expect("lookup")
            .expect("one is known-good")
            .checkpoint_id,
        promoted.checkpoint_id
    );
}

// ---------------------------------------------------------------- CP-10

#[test]
fn a_proposal_from_a_stale_revision_is_rejected_and_recorded() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    TaskScheduler::new(&ledger)
        .start("p", "t", "goal")
        .expect("start");
    let before = ledger.task("t").expect("read").expect("exists");
    assert_eq!(before.revision, 4);
    let events_before = ledger.events_after("p", 0).expect("events").len();

    let error = SessionReducer::new(&ledger)
        .commit_task(
            &TransitionProposal::new(
                "t",
                TaskExecutionState::Validating,
                "test: stale premise",
                TransitionActor::AgentLoopReducer,
            )
            .with_expected_revision(1),
        )
        .expect_err("a stale revision is refused");
    assert!(
        matches!(
            error,
            LedgerError::StaleTransitionRevision {
                expected: 1,
                observed: 4,
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(
        ledger.task("t").expect("read").expect("exists"),
        before,
        "a refused proposal changes no state"
    );

    let events = ledger.events_after("p", 0).expect("events");
    assert_eq!(events.len(), events_before + 1, "the rejection is durable");
    let rejection = events.last().expect("last");
    assert_eq!(rejection.event_type, "task.transition_rejected");
    assert_eq!(rejection.payload["code"], "STALE_REVISION");
    assert_eq!(rejection.payload["expectedRevision"], 1);
    assert_eq!(rejection.payload["observedRevision"], 4);
    assert_eq!(rejection.payload["requestedState"], "VALIDATING");
}

#[test]
fn a_fenced_lease_cannot_commit_a_transition() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    TaskScheduler::new(&ledger)
        .admit("p", "t", "goal")
        .expect("task");
    let lease = ledger
        .persist_worker_launch_intent_at(&intent("run-1", "t", 60), 1_000)
        .expect("intent");
    let reducer = SessionReducer::new(&ledger);
    let fence = TransitionFence::new(lease.lease_id.clone(), lease.lease_epoch);

    let planned = reducer
        .commit_task(
            &TransitionProposal::new(
                "t",
                TaskExecutionState::Planning,
                "worker: plan requested",
                TransitionActor::AgentLoopReducer,
            )
            .with_fence(fence.clone())
            .with_expected_revision(1),
        )
        .expect("the live lease may commit");
    assert_eq!(planned.state, TaskExecutionState::Planning);

    // The attempt is reclaimed, which mints a higher epoch and fences the old
    // lease. The stale attempt can never commit again.
    ledger
        .reclaim_worker_lease("run-1", 1_010)
        .expect("reclaim");
    let error = reducer
        .commit_task(
            &TransitionProposal::new(
                "t",
                TaskExecutionState::Ready,
                "stale worker: plan accepted",
                TransitionActor::AgentLoopReducer,
            )
            .with_fence(fence),
        )
        .expect_err("a fenced attempt commits nothing");
    assert!(
        matches!(
            error,
            LedgerError::StaleWorkerLease { .. } | LedgerError::TransitionFenceRejected { .. }
        ),
        "{error:?}"
    );
    assert_eq!(
        ledger.task("t").expect("read").expect("exists").state,
        TaskExecutionState::Planning
    );
    assert!(
        ledger
            .events_after("p", 0)
            .expect("events")
            .iter()
            .any(|event| event.event_type == "task.transition_rejected")
    );
}

#[test]
fn a_completion_without_an_evidence_reference_is_rejected() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    TaskScheduler::new(&ledger)
        .start("p", "t", "goal")
        .expect("start");
    let reducer = SessionReducer::new(&ledger);
    for state in [
        TaskExecutionState::Validating,
        TaskExecutionState::Reconciling,
    ] {
        reducer
            .commit_task(&TransitionProposal::new(
                "t",
                state,
                "test: walk to the completion edge",
                TransitionActor::LifecycleAuthority,
            ))
            .expect("legal transition");
    }

    let error = reducer
        .commit_task(&TransitionProposal::new(
            "t",
            TaskExecutionState::Completed,
            "test: evidence-free completion",
            TransitionActor::LifecycleAuthority,
        ))
        .expect_err("completion needs evidence");
    assert!(
        matches!(error, LedgerError::TransitionWithoutEvidence { .. }),
        "{error:?}"
    );
    assert_eq!(
        ledger.task("t").expect("read").expect("exists").state,
        TaskExecutionState::Reconciling
    );

    let completed = reducer
        .commit_task(
            &TransitionProposal::new(
                "t",
                TaskExecutionState::Completed,
                "test: evidence-bearing completion",
                TransitionActor::LifecycleAuthority,
            )
            .with_evidence_ref("evidence:acceptance-1"),
        )
        .expect("completion with evidence");
    assert_eq!(completed.state, TaskExecutionState::Completed);
    let events = ledger.events_after("p", 0).expect("events");
    let changed = events
        .iter()
        .rfind(|event| event.event_type == "task.state_changed")
        .expect("state change");
    assert_eq!(changed.payload["evidenceRef"], "evidence:acceptance-1");
}

#[test]
fn a_rejected_session_transition_is_recorded_rather_than_silent() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let reducer = SessionReducer::new(&ledger);
    reducer
        .admit_session(
            "p",
            "s1",
            "session opened",
            TransitionActor::LifecycleAuthority,
        )
        .expect("admit");

    let error = reducer
        .commit_session(
            &SessionTransitionProposal::new(
                "s1",
                ProductLifecycleState::Planning,
                "stale premise",
                TransitionActor::LifecycleAuthority,
            )
            .with_expected_revision(9),
        )
        .expect_err("a stale session revision is refused");
    assert!(
        matches!(error, LedgerError::StaleTransitionRevision { .. }),
        "{error:?}"
    );
    assert_eq!(
        reducer.session("s1").expect("read").expect("exists").state,
        ProductLifecycleState::Created
    );
    let events = ledger.events_after("p", 0).expect("events");
    let rejection = events
        .iter()
        .find(|event| event.event_type == "session.transition_rejected")
        .expect("session rejection event");
    assert_eq!(rejection.payload["code"], "STALE_REVISION");
    assert_eq!(rejection.payload["subject"], "session");
}

// ------------------------------------------------------------ approvals

fn approval_request(id: &str, task_revision: u64) -> ApprovalRequest {
    ApprovalRequest {
        request_id: id.to_owned(),
        task_id: "t".to_owned(),
        binding: ApprovalBinding {
            action: "execute command gradle assembleDebug".to_owned(),
            worker_role: "Android Platform Worker".to_owned(),
            workspace_id: "C:/workspace".to_owned(),
            path_or_destination: Some("C:/workspace/app/build.gradle.kts".to_owned()),
            policy_rule: "risk.privileged_approval".to_owned(),
        },
        task_revision,
        policy_revision: 3,
        risk_class: RiskClass::PRIVILEGED,
        risk_explanation: "the RiskClassifier assigned risk class PRIVILEGED".to_owned(),
        requested_data: vec!["C:/workspace/app/build.gradle.kts".to_owned()],
        predicted_side_effect: "runs a child process inside the policy-bound workspace".to_owned(),
        choices: ApprovalChoice::ALL.to_vec(),
        policy_outcome: PolicyOutcome::Ask,
    }
}

fn raise(ledger: &Ledger, id: &str, now: u64) -> ApprovalRequestRecord {
    ledger
        .request_approval(&ApprovalRequestInput {
            project_id: "p".to_owned(),
            request: approval_request(id, 7),
            operation: "ExecuteCommand".to_owned(),
            policy_reason: "risk.privileged_approval requires approval".to_owned(),
            owning_authority: "PolicyAuthority".to_owned(),
            session_id: Some("s-1".to_owned()),
            policy_context_ref: Some("policy-context-1".to_owned()),
            credential_reference: Some("credential-ref-1".to_owned()),
            projection_revision: 12,
            expiry_seconds: 24 * 60 * 60,
            created_at: now,
        })
        .expect("approval request")
}

/// The action-center card fields every approval event must carry, as the
/// durable request recorded them.
fn assert_card_payload(payload: &serde_json::Value, expires_at: u64) {
    assert_eq!(payload["operation"], "ExecuteCommand");
    assert_eq!(
        payload["policyReason"],
        "risk.privileged_approval requires approval"
    );
    assert_eq!(payload["owningAuthority"], "PolicyAuthority");
    assert_eq!(
        payload["consequence"],
        "runs a child process inside the policy-bound workspace"
    );
    let choices: Vec<&str> = payload["choices"]
        .as_array()
        .expect("the offered choices")
        .iter()
        .map(|choice| choice.as_str().expect("a choice token"))
        .collect();
    let expected: Vec<&str> = ApprovalChoice::ALL
        .iter()
        .map(|choice| choice_token(*choice))
        .collect();
    assert_eq!(
        choices, expected,
        "the offered choices are the answerable set"
    );
    assert_eq!(payload["expiresAt"], expires_at);
    let text = payload.to_string();
    for sensitive in ["policy-context-1", "credential-ref-1", "build.gradle.kts"] {
        assert!(
            !text.contains(sensitive),
            "the event must not carry {sensitive}"
        );
    }
}

fn resolution(
    id: &str,
    choice: ApprovalChoice,
    session: Option<&str>,
    now: u64,
) -> ApprovalResolution {
    ApprovalResolution {
        project_id: "p".to_owned(),
        request_id: id.to_owned(),
        choice,
        session_id: session.map(str::to_owned),
        expected_projection_revision: 12,
        current_context: approval_request(id, 7).context(),
        now,
    }
}

#[test]
fn an_approval_request_is_durable_and_bound_to_its_context() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let record = raise(&ledger, "req-1", 1_000);
    assert_eq!(record.state, ApprovalRequestState::Pending);
    assert_eq!(record.expires_at, 1_000 + 24 * 60 * 60);
    assert_eq!(
        record.bound_action_hash,
        approval_request("req-1", 7).fingerprint()
    );
    assert_eq!(
        record.policy_context_ref.as_deref(),
        Some("policy-context-1")
    );
    assert_eq!(
        record.credential_reference.as_deref(),
        Some("credential-ref-1")
    );
    assert_eq!(record.choices.len(), ApprovalChoice::ALL.len());
    assert_eq!(record.operation, "ExecuteCommand");
    assert_eq!(
        record.policy_reason,
        "risk.privileged_approval requires approval"
    );
    assert_eq!(record.owning_authority, "PolicyAuthority");
    assert_eq!(
        record.consequence(),
        "runs a child process inside the policy-bound workspace"
    );

    // The event carries no sensitive field.
    let events = ledger.events_after("p", 0).expect("events");
    assert_eq!(events[0].event_type, "approval_requested");
    let payload = events[0].payload.to_string();
    for sensitive in ["policy-context-1", "credential-ref-1", "build.gradle.kts"] {
        assert!(
            !payload.contains(sensitive),
            "the event must not carry {sensitive}"
        );
    }
    assert_card_payload(&events[0].payload, record.expires_at);

    // Re-raising the same identity with the same binding replays; a different
    // binding is a conflict.
    let replay = raise(&ledger, "req-1", 1_000);
    assert_eq!(replay, record);
    let error = ledger
        .request_approval(&ApprovalRequestInput {
            project_id: "p".to_owned(),
            request: ApprovalRequest {
                binding: ApprovalBinding {
                    action: "execute command gradle clean".to_owned(),
                    ..approval_request("req-1", 7).binding
                },
                ..approval_request("req-1", 7)
            },
            operation: "ExecuteCommand".to_owned(),
            policy_reason: "risk.privileged_approval requires approval".to_owned(),
            owning_authority: "PolicyAuthority".to_owned(),
            session_id: Some("s-1".to_owned()),
            policy_context_ref: None,
            credential_reference: None,
            projection_revision: 12,
            expiry_seconds: 24 * 60 * 60,
            created_at: 1_001,
        })
        .expect_err("one identity, one bound action");
    assert!(
        matches!(error, LedgerError::IdempotencyConflict(_)),
        "{error:?}"
    );
}

#[test]
fn the_approval_card_fields_are_durable_and_required() {
    let path = temp_db("approval-card");
    let _ = std::fs::remove_file(&path);
    let raised = {
        let ledger = Ledger::open(&path).expect("open");
        raise(&ledger, "req-1", 1_000)
    };

    // The three card fields the request was created with survive a reopen, and
    // the consequence is the durable predicted side effect.
    let ledger = Ledger::open(&path).expect("reopen");
    let stored = ledger
        .approval_request("req-1")
        .expect("read")
        .expect("exists");
    assert_eq!(stored, raised);
    assert_eq!(stored.operation, "ExecuteCommand");
    assert_eq!(
        stored.policy_reason,
        "risk.privileged_approval requires approval"
    );
    assert_eq!(stored.owning_authority, "PolicyAuthority");
    assert_eq!(
        stored.consequence(),
        "runs a child process inside the policy-bound workspace"
    );
    assert_eq!(stored.expires_at, 1_000 + 24 * 60 * 60);

    // A request missing a card field is refused rather than stored blank, so a
    // card is never unrenderable.
    let mut input = ApprovalRequestInput {
        project_id: "p".to_owned(),
        request: approval_request("req-2", 7),
        operation: "ExecuteCommand".to_owned(),
        policy_reason: "risk.privileged_approval requires approval".to_owned(),
        owning_authority: "PolicyAuthority".to_owned(),
        session_id: None,
        policy_context_ref: None,
        credential_reference: None,
        projection_revision: 12,
        expiry_seconds: 60,
        created_at: 1_000,
    };
    for field in 0..3 {
        let mut broken = input.clone();
        match field {
            0 => broken.operation = "  ".to_owned(),
            1 => broken.policy_reason = String::new(),
            _ => broken.owning_authority = String::new(),
        }
        let error = ledger
            .request_approval(&broken)
            .expect_err("a card field is required");
        assert!(
            matches!(error, LedgerError::MalformedApprovalRequest(_)),
            "{error:?}"
        );
    }
    let error = ledger
        .request_approval(&ApprovalRequestInput {
            request: ApprovalRequest {
                choices: Vec::new(),
                ..approval_request("req-3", 7)
            },
            ..input.clone()
        })
        .expect_err("a request must offer a choice");
    assert!(
        matches!(error, LedgerError::MalformedApprovalRequest(_)),
        "{error:?}"
    );
    input.created_at = 1_010;
    assert_eq!(
        ledger
            .request_approval(&input)
            .expect("a complete card")
            .state,
        ApprovalRequestState::Pending
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn approve_once_grants_exactly_one_action() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    raise(&ledger, "req-1", 1_000);
    let outcome = ledger
        .resolve_approval(&resolution(
            "req-1",
            ApprovalChoice::ApproveOnce,
            None,
            1_010,
        ))
        .expect("approve once");
    assert_eq!(outcome.outcome, DecisionOutcome::Allow);
    assert_eq!(outcome.scope, DecisionScope::Once);
    assert_eq!(outcome.request.state, ApprovalRequestState::Granted);
    let grant = outcome.grant.expect("a granting choice records a grant");
    assert!(grant.authorizes(&approval_request("req-1", 7).context(), None, 1_010));
    assert!(
        ledger
            .approval_authorizes(&approval_request("req-1", 7), None, 1_010)
            .expect("authorizes")
    );

    assert!(
        ledger
            .consume_approval_grant(&grant.grant_id, 1_011)
            .expect("consume")
    );
    assert!(
        !ledger
            .approval_authorizes(&approval_request("req-1", 7), None, 1_012)
            .expect("spent"),
        "a one-shot grant authorizes once"
    );
    assert!(
        !ledger
            .consume_approval_grant(&grant.grant_id, 1_013)
            .expect("second consume"),
        "a grant is spent once"
    );

    let events = ledger.events_after("p", 0).expect("events");
    let kinds: Vec<&str> = events
        .iter()
        .map(|event| event.event_type.as_str())
        .collect();
    assert!(kinds.contains(&"approval_granted"));
    assert!(kinds.contains(&"event.decision_resolve"));
    let granted = events
        .iter()
        .find(|event| event.event_type == "approval_granted")
        .expect("approval_granted");
    assert_eq!(granted.payload["state"], "GRANTED");
    assert_card_payload(&granted.payload, 1_000 + 24 * 60 * 60);
}

#[test]
fn approve_for_session_reuses_one_grant_within_its_session() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    raise(&ledger, "req-1", 1_000);
    let outcome = ledger
        .resolve_approval(&resolution(
            "req-1",
            ApprovalChoice::ApproveForSession,
            Some("s-1"),
            1_010,
        ))
        .expect("approve for session");
    assert_eq!(outcome.scope, DecisionScope::Session);
    let grant = outcome.grant.expect("session grant");
    assert_eq!(grant.session_id.as_deref(), Some("s-1"));

    assert!(
        ledger
            .approval_authorizes(&approval_request("req-1", 7), Some("s-1"), 1_020)
            .expect("same session")
    );
    assert!(
        !ledger
            .approval_authorizes(&approval_request("req-1", 7), Some("s-2"), 1_020)
            .expect("other session"),
        "a session grant ends with its session"
    );
    // A grant never outlives its context.
    assert!(
        !ledger
            .approval_authorizes(&approval_request("req-1", 8), Some("s-1"), 1_020)
            .expect("moved revision")
    );

    // A session grant is not spent by one use.
    assert!(
        !ledger
            .consume_approval_grant(&grant.grant_id, 1_030)
            .expect("consume"),
        "a session grant is not one-shot"
    );
    assert!(
        ledger
            .approval_authorizes(&approval_request("req-1", 7), Some("s-1"), 1_040)
            .expect("still valid")
    );

    // Without a session the same choice is refused rather than widened.
    raise(&ledger, "req-2", 1_000);
    let error = ledger
        .resolve_approval(&resolution(
            "req-2",
            ApprovalChoice::ApproveForSession,
            None,
            1_010,
        ))
        .expect_err("a session grant needs a session");
    assert!(
        matches!(error, LedgerError::MalformedApprovalRequest(_)),
        "{error:?}"
    );
}

#[test]
fn denying_choices_deny_without_granting() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    raise(&ledger, "req-1", 1_000);
    raise(&ledger, "req-2", 1_000);

    let once = ledger
        .resolve_approval(&resolution("req-1", ApprovalChoice::DenyOnce, None, 1_010))
        .expect("deny once");
    assert_eq!(once.outcome, DecisionOutcome::Deny);
    assert_eq!(once.request.state, ApprovalRequestState::Denied);
    assert!(once.grant.is_none());

    let task = ledger
        .resolve_approval(&resolution("req-2", ApprovalChoice::DenyTask, None, 1_010))
        .expect("deny task");
    assert_eq!(task.scope, DecisionScope::DenyTask);
    assert_eq!(task.request.state, ApprovalRequestState::Denied);
    assert!(task.grant.is_none());
    assert!(
        !ledger
            .approval_authorizes(&approval_request("req-2", 7), None, 1_020)
            .expect("no grant")
    );

    let events = ledger.events_after("p", 0).expect("events");
    let denied: Vec<&serde_json::Value> = events
        .iter()
        .filter(|event| event.event_type == "approval_denied")
        .map(|event| &event.payload)
        .collect();
    assert_eq!(denied.len(), 2);
    for payload in denied {
        assert_eq!(payload["state"], "DENIED");
        assert_card_payload(payload, 1_000 + 24 * 60 * 60);
    }
}

#[test]
fn pausing_keeps_the_request_visible_and_answerable() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    raise(&ledger, "req-1", 1_000);
    let paused = ledger
        .resolve_approval(&resolution(
            "req-1",
            ApprovalChoice::PauseUntilLater,
            None,
            1_010,
        ))
        .expect("pause");
    assert_eq!(paused.outcome, DecisionOutcome::Ask);
    assert_eq!(paused.scope, DecisionScope::Pause);
    assert_eq!(paused.request.state, ApprovalRequestState::Paused);
    assert!(paused.grant.is_none());

    // The question stays visible in the action center until it is decided.
    assert_eq!(
        ledger
            .approval_requests_for_project("p")
            .expect("requests")
            .len(),
        1
    );
    assert!(
        ledger
            .pending_approvals("p", 1_020)
            .expect("pending")
            .is_empty()
    );

    // A paused request is not answerable twice: it must be re-raised.
    let error = ledger
        .resolve_approval(&resolution(
            "req-1",
            ApprovalChoice::ApproveOnce,
            None,
            1_030,
        ))
        .expect_err("a decided request is closed");
    assert!(
        matches!(error, LedgerError::ApprovalRequestResolved { .. }),
        "{error:?}"
    );
}

#[test]
fn a_changed_context_expires_the_request_and_emits_approval_expired() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    raise(&ledger, "req-1", 1_000);

    let mut moved = resolution("req-1", ApprovalChoice::ApproveOnce, None, 1_010);
    moved.current_context = ApprovalContext {
        task_revision: 8,
        ..moved.current_context
    };
    let error = ledger
        .resolve_approval(&moved)
        .expect_err("a changed context expires the request");
    assert!(
        matches!(error, LedgerError::ApprovalContextChanged(_)),
        "{error:?}"
    );

    let stored = ledger
        .approval_request("req-1")
        .expect("read")
        .expect("exists");
    assert_eq!(stored.state, ApprovalRequestState::Expired);
    assert_eq!(stored.expiry_reason.as_deref(), Some("context_expiry"));
    let events = ledger.events_after("p", 0).expect("events");
    let expired = events
        .iter()
        .find(|event| event.event_type == "approval_expired")
        .expect("approval_expired");
    assert_eq!(expired.payload["expiryReason"], "context_expiry");
    assert_eq!(expired.payload["state"], "EXPIRED");
    assert_card_payload(&expired.payload, 1_000 + 24 * 60 * 60);

    // Expired approvals are never reused.
    let error = ledger
        .resolve_approval(&resolution(
            "req-1",
            ApprovalChoice::ApproveOnce,
            None,
            1_020,
        ))
        .expect_err("an expired request is closed");
    assert!(
        matches!(error, LedgerError::ApprovalRequestResolved { .. }),
        "{error:?}"
    );
    assert!(
        !ledger
            .approval_authorizes(&approval_request("req-1", 7), None, 1_020)
            .expect("no grant")
    );
}

#[test]
fn the_expiry_clock_fires_approval_expired_at_the_limit() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    raise(&ledger, "req-1", 1_000);
    let limit = 1_000 + 24 * 60 * 60;

    // One second early the request is still answerable.
    assert_eq!(
        ledger
            .pending_approvals("p", limit - 1)
            .expect("pending")
            .len(),
        1
    );
    let error = ledger
        .resolve_approval(&resolution(
            "req-1",
            ApprovalChoice::ApproveOnce,
            None,
            limit,
        ))
        .expect_err("the clock ran out");
    assert!(
        matches!(error, LedgerError::ApprovalRequestExpired(_)),
        "{error:?}"
    );
    let stored = ledger
        .approval_request("req-1")
        .expect("read")
        .expect("exists");
    assert_eq!(stored.state, ApprovalRequestState::Expired);
    assert_eq!(stored.expiry_reason.as_deref(), Some("clock_expiry"));
    let events = ledger.events_after("p", 0).expect("events");
    let expired = events
        .iter()
        .find(|event| event.event_type == "approval_expired")
        .expect("approval_expired");
    assert_eq!(expired.payload["expiryReason"], "clock_expiry");
    assert_eq!(expired.payload["state"], "EXPIRED");
    assert_card_payload(&expired.payload, limit);
}

#[test]
fn the_expiry_sweep_expires_pending_requests_and_refuses_rebinding() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    raise(&ledger, "req-1", 1_000);
    raise(&ledger, "req-2", 1_000);

    let changed = ApprovalContext {
        policy_revision: 4,
        ..approval_request("req-1", 7).context()
    };
    let expired = ledger
        .expire_approvals("p", 1_010, &[("req-1".to_owned(), changed)])
        .expect("sweep");
    assert_eq!(expired.len(), 1);
    assert_eq!(expired[0].request_id, "req-1");
    assert_eq!(expired[0].expiry_reason.as_deref(), Some("context_expiry"));
    // The sweep emits the same card-bearing expiry event.
    let swept = ledger.events_after("p", 0).expect("events");
    let payload = swept
        .iter()
        .find(|event| event.event_type == "approval_expired")
        .map(|event| &event.payload)
        .expect("approval_expired");
    assert_card_payload(payload, 1_000 + 24 * 60 * 60);
    assert_eq!(
        ledger
            .approval_request("req-2")
            .expect("read")
            .expect("exists")
            .state,
        ApprovalRequestState::Pending,
        "an unchanged context is untouched"
    );

    // A stale projection revision is refused and recorded, and the request is
    // never re-bound to the newer projection.
    let mut stale = resolution("req-2", ApprovalChoice::ApproveOnce, None, 1_020);
    stale.expected_projection_revision = 11;
    let error = ledger
        .resolve_approval(&stale)
        .expect_err("a stale projection is refused");
    assert!(
        matches!(
            error,
            LedgerError::StaleProjectionRevision {
                expected: 11,
                observed: 12
            }
        ),
        "{error:?}"
    );
    assert_eq!(
        ledger
            .approval_request("req-2")
            .expect("read")
            .expect("exists")
            .state,
        ApprovalRequestState::Pending
    );
    let events = ledger.events_after("p", 0).expect("events");
    let refusal = events
        .iter()
        .filter(|event| event.event_type == "event.decision_resolve")
        .find(|event| event.payload["requestId"] == "req-2")
        .expect("refusal event");
    assert_eq!(refusal.payload["accepted"], false);
    assert_eq!(refusal.payload["reasonCode"], "STALE_PROJECTION");
}

#[test]
fn an_approval_request_survives_a_ledger_reopen() {
    let path = temp_db("approvals");
    let _ = std::fs::remove_file(&path);
    {
        let ledger = Ledger::open(&path).expect("open");
        raise(&ledger, "req-1", 1_000);
    }

    let ledger = Ledger::open(&path).expect("reopen");
    let pending = ledger.pending_approvals("p", 1_100).expect("pending");
    assert_eq!(pending.len(), 1, "the background approval survived");
    assert_eq!(pending[0].request_id, "req-1");
    assert_eq!(
        pending[0].bound_action_hash,
        approval_request("req-1", 7).fingerprint()
    );

    let outcome = ledger
        .resolve_approval(&resolution(
            "req-1",
            ApprovalChoice::ApproveOnce,
            None,
            1_200,
        ))
        .expect("resolve after restart");
    assert_eq!(outcome.request.state, ApprovalRequestState::Granted);
    assert_eq!(
        ledger.approval_grants("req-1").expect("grants").len(),
        1,
        "the grant is durable"
    );
    assert_eq!(
        choice_token(ApprovalChoice::ApproveOnce),
        "APPROVE_ONCE",
        "durable choice tokens are stable"
    );
    let _ = std::fs::remove_file(&path);
}
