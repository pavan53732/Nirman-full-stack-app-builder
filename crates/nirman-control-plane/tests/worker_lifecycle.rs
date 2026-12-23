//! Worker launch-intent, lease, and process records (TA §27.3, §27.4), and
//! external-effect reconciliation (TA §36.4).

use nirman_control_plane::{
    Ledger, LedgerError, TaskScheduler, WorkerAssignmentStatus, WorkerLaunchIntentRecord,
    WorkerState,
};
use nirman_domain::attempt::{AttemptState, ProviderRequestAttempt, RetryReason};
use nirman_domain::effects::{ExternalEffectRecord, ReconciliationState, RequestState};

fn temp_db(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("nirman-worker-lease-tests");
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
        resource_snapshot: Some(serde_json::json!({ "memoryBytes": 1024 })),
    }
}

fn unknown_effect(effect_id: &str) -> (ProviderRequestAttempt, ExternalEffectRecord) {
    let effect = ExternalEffectRecord {
        effect_id: effect_id.to_owned(),
        operation_type: "provider_request".to_owned(),
        target_identity: "provider:test".to_owned(),
        request_fingerprint: "fingerprint-1".to_owned(),
        authority_grant_id: None,
        idempotency_key: Some(format!("idem-{effect_id}")),
        request_state: RequestState::Unknown,
        response_reference: None,
        compensation_plan: None,
        compensation_state: None,
        local_transaction_id: None,
        reconciliation_state: ReconciliationState::Unknown,
    };
    let attempt = ProviderRequestAttempt {
        attempt_id: format!("attempt-{effect_id}"),
        provenance_id: format!("provenance-{effect_id}"),
        logical_request_id: format!("request-{effect_id}"),
        attempt_number: 1,
        retry_reason: RetryReason::Initial,
        provider_profile_id: "profile-1".to_owned(),
        model_id: "model-1".to_owned(),
        external_effect_id: effect_id.to_owned(),
        model_request_id: format!("model-request-{effect_id}"),
        provider_request_id: None,
        background_operation_id: None,
        usage_record_ids: vec![],
        response_id: None,
        attempt_state: AttemptState::Unknown,
        terminal_model_event_ref: None,
        reconciliation_evidence_refs: vec![],
        started_at: 100,
        completed_at: None,
    };
    (attempt, effect)
}

#[test]
fn the_launch_intent_is_durable_before_any_process_identity() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    TaskScheduler::new(&ledger)
        .admit("p", "t", "goal")
        .expect("task");

    // No intent, no process: a process identity cannot precede its intent.
    let error = ledger
        .record_worker_process_started("run-1", 4242, 1_000)
        .expect_err("a process needs a committed intent");
    assert!(
        matches!(error, LedgerError::WorkerRunNotFound(_)),
        "{error:?}"
    );

    let lease = ledger
        .persist_worker_launch_intent_at(&intent("run-1", "t", 60), 1_000)
        .expect("intent");
    assert_eq!(lease.attempt_id, 1);
    assert_eq!(lease.lease_epoch, 1);
    assert_eq!(lease.lease_expiry, 1_060);
    assert_eq!(lease.assignment_status, WorkerAssignmentStatus::Assigned);
    assert_eq!(lease.process_id, None);
    assert_eq!(
        lease.resource_snapshot,
        Some(serde_json::json!({ "memoryBytes": 1024 }))
    );

    let pending = ledger.pending_worker_launches().expect("pending");
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].worker_run_id, "run-1");
    assert_eq!(pending[0].state, WorkerState::Created);
    assert!(
        ledger
            .worker_process("run-1", 1)
            .expect("process read")
            .is_none(),
        "the intent carries no process yet"
    );

    let events = ledger.events_after("p", 0).expect("events");
    assert_eq!(
        events.last().expect("last").event_type,
        "worker.launch_intent_persisted"
    );

    let process = ledger
        .record_worker_process_started("run-1", 4242, 1_010)
        .expect("process record");
    assert_eq!(process.process_id, 4242);
    assert_eq!(process.attempt_id, 1);
    assert_eq!(process.lease_epoch, 1);
    assert_eq!(process.ended_at, None);

    let lease = ledger
        .worker_lease(&lease.lease_id)
        .expect("read")
        .expect("exists");
    assert_eq!(lease.process_id, Some(4242));
    assert_eq!(lease.assignment_status, WorkerAssignmentStatus::Active);
    assert_eq!(
        ledger
            .worker_run("run-1")
            .expect("run")
            .expect("exists")
            .state,
        WorkerState::Starting
    );

    // A second process for the same attempt is a duplicate launch.
    let error = ledger
        .record_worker_process_started("run-1", 4343, 1_011)
        .expect_err("one process per attempt");
    assert!(
        matches!(error, LedgerError::WorkerAttemptNotLive { .. }),
        "{error:?}"
    );

    // Heartbeats advance monotonically but never promote STARTING to ACTIVE:
    // activation is the verified handshake's decision (TA §5.2).
    let lease = ledger
        .record_worker_heartbeat(&lease.lease_id, 1, 1_020)
        .expect("heartbeat");
    assert_eq!(lease.heartbeat_sequence, 1);
    assert_eq!(
        ledger
            .worker_run("run-1")
            .expect("run")
            .expect("exists")
            .state,
        WorkerState::Starting,
        "a renewal is not an admission"
    );

    // The handshake that presents the digest of the committed launch record
    // admits the attempt, and activating twice is idempotent.
    let pending = ledger.worker_run("run-1").expect("run").expect("exists");
    let digest = nirman_control_plane::derive_launch_handshake_digest(&pending);
    ledger
        .record_worker_handshake_verified("run-1", &digest, 1_025)
        .expect("handshake");
    assert_eq!(
        ledger
            .worker_run("run-1")
            .expect("run")
            .expect("exists")
            .state,
        WorkerState::Active
    );
    ledger
        .record_worker_handshake_verified("run-1", &digest, 1_026)
        .expect("a repeated handshake records nothing new");
    let error = ledger
        .record_worker_heartbeat(&lease.lease_id, 1, 1_030)
        .expect_err("a sequence must advance");
    assert!(
        matches!(error, LedgerError::HeartbeatOutOfOrder { .. }),
        "{error:?}"
    );

    let lease = ledger
        .record_worker_terminal("run-1", WorkerState::Completed, Some(0), 1_040)
        .expect("terminal");
    assert_eq!(lease.assignment_status, WorkerAssignmentStatus::Completed);
    let process = ledger
        .worker_process("run-1", 1)
        .expect("process read")
        .expect("exists");
    assert_eq!(process.outcome, Some(WorkerState::Completed));
    assert_eq!(process.exit_code, Some(0));
    assert_eq!(process.ended_at, Some(1_040));

    let error = ledger
        .record_worker_terminal("run-1", WorkerState::Failed, Some(1), 1_050)
        .expect_err("a terminal attempt stays terminal");
    assert!(
        matches!(error, LedgerError::WorkerAttemptNotLive { .. }),
        "{error:?}"
    );
}

#[test]
fn a_restart_does_not_duplicate_a_committed_launch() {
    let path = temp_db("restart");
    let _ = std::fs::remove_file(&path);
    {
        let ledger = Ledger::open(&path).expect("open");
        TaskScheduler::new(&ledger)
            .admit("p", "t", "goal")
            .expect("task");
        ledger
            .persist_worker_launch_intent_at(&intent("run-1", "t", 60), 1_000)
            .expect("intent");
    }

    // The supervisor restarts between the commit and the spawn.
    let ledger = Ledger::open(&path).expect("reopen");
    let pending = ledger.pending_worker_launches().expect("pending");
    assert_eq!(
        pending.len(),
        1,
        "the committed intent survives the restart"
    );
    assert_eq!(pending[0].worker_run_id, "run-1");

    let error = ledger
        .persist_worker_launch_intent_at(&intent("run-2", "t", 60), 1_001)
        .expect_err("a live lease refuses a second worker");
    assert!(
        matches!(error, LedgerError::WorkerLaunchAlreadyPending { ref task_id, .. } if task_id == "t"),
        "{error:?}"
    );
    assert_eq!(
        ledger.worker_runs_for_task("t").expect("runs").len(),
        1,
        "exactly one run exists for the task"
    );
    assert_eq!(
        ledger
            .active_worker_lease("t")
            .expect("live lease")
            .expect("exists")
            .worker_run_id,
        "run-1"
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_heartbeat_before_expiry_renews_the_lease_and_a_late_one_cannot() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    TaskScheduler::new(&ledger)
        .admit("p", "t", "goal")
        .expect("task");
    let lease = ledger
        .persist_worker_launch_intent_at(&intent("run-1", "t", 60), 1_000)
        .expect("intent");
    assert_eq!(lease.lease_expiry, 1_060);
    ledger
        .record_worker_process_started("run-1", 4242, 1_010)
        .expect("process");

    // A heartbeat at 1_030 renews the minted 60-second window to 1_090,
    // without touching the fencing epoch.
    let renewed = ledger
        .record_worker_heartbeat(&lease.lease_id, 1, 1_030)
        .expect("heartbeat");
    assert_eq!(renewed.lease_expiry, 1_090);
    assert_eq!(renewed.lease_epoch, lease.lease_epoch);
    let stored = ledger
        .worker_lease(&lease.lease_id)
        .expect("read")
        .expect("exists");
    assert_eq!(stored.lease_expiry, 1_090, "the renewal is durable");

    // The original expiry no longer reclaims a worker that renewed.
    assert!(
        ledger
            .reclaim_expired_worker_leases(1_060)
            .expect("scan")
            .is_empty()
    );

    // A heartbeat at or after expiry is refused: it cannot resurrect the
    // attempt that liveness inspection must now reclaim (TA §27.4).
    let error = ledger
        .record_worker_heartbeat(&lease.lease_id, 2, 1_090)
        .expect_err("an expired heartbeat cannot renew");
    assert!(
        matches!(error, LedgerError::WorkerLeaseExpired { .. }),
        "{error:?}"
    );
}

#[test]
fn an_expired_lease_is_reclaimed_with_a_higher_fencing_epoch() {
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

    assert!(
        ledger
            .reclaim_expired_worker_leases(1_059)
            .expect("not yet expired")
            .is_empty()
    );

    let reclaims = ledger
        .reclaim_expired_worker_leases(1_060)
        .expect("reclaim");
    assert_eq!(reclaims.len(), 1);
    let reclaim = &reclaims[0];
    assert_eq!(reclaim.lease.lease_id, lease.lease_id);
    assert_eq!(reclaim.interrupted_state, WorkerState::Starting);
    assert_eq!(reclaim.next_attempt_id, 2);
    assert_eq!(reclaim.fenced_lease_epoch, 2);
    assert!(reclaim.fenced_lease_epoch > reclaim.lease.lease_epoch);

    let reclaimed = ledger
        .worker_lease(&lease.lease_id)
        .expect("read")
        .expect("exists");
    assert_eq!(
        reclaimed.assignment_status,
        WorkerAssignmentStatus::Released
    );
    assert_eq!(reclaimed.reclaimed_by_epoch, Some(2));
    assert_eq!(
        ledger
            .worker_run("run-1")
            .expect("run")
            .expect("exists")
            .state,
        WorkerState::TimedOut,
        "a missed heartbeat is TIMED_OUT, not FAILED (TA §5.2)"
    );

    // The stale attempt is fenced: it can no longer act on its old lease.
    let error = ledger
        .record_worker_process_started("run-1", 5252, 1_070)
        .expect_err("stale attempt cannot start");
    assert!(
        matches!(error, LedgerError::StaleWorkerLease { .. }),
        "{error:?}"
    );
    let error = ledger
        .record_worker_heartbeat(&lease.lease_id, 1, 1_070)
        .expect_err("stale attempt cannot heartbeat");
    assert!(
        matches!(error, LedgerError::StaleWorkerLease { .. }),
        "{error:?}"
    );
    let error = ledger
        .record_worker_terminal("run-1", WorkerState::Completed, Some(0), 1_070)
        .expect_err("stale attempt cannot claim success");
    assert!(
        matches!(error, LedgerError::StaleWorkerLease { .. }),
        "{error:?}"
    );

    // The supervisor's forced termination of the reclaimed process is
    // recorded, but never as a success.
    let error = ledger
        .record_reclaimed_process_termination("run-1", WorkerState::Completed, Some(0), 1_075)
        .expect_err("a reclaimed attempt is never completed");
    assert!(
        matches!(error, LedgerError::ReclaimedAttemptCannotComplete(_)),
        "{error:?}"
    );
    let terminated = ledger
        .record_reclaimed_process_termination("run-1", WorkerState::TimedOut, Some(1), 1_075)
        .expect("forced termination");
    assert_eq!(terminated.process_id, 4242);
    assert_eq!(terminated.outcome, Some(WorkerState::TimedOut));
    assert_eq!(terminated.ended_at, Some(1_075));
    let error = ledger
        .record_reclaimed_process_termination("run-1", WorkerState::Failed, Some(1), 1_076)
        .expect_err("the process record closes once");
    assert!(
        matches!(error, LedgerError::WorkerAttemptNotLive { .. }),
        "{error:?}"
    );

    // The requeued attempt is minted with the next attempt and epoch.
    let next = ledger
        .persist_worker_launch_intent_at(&intent("run-2", "t", 60), 1_070)
        .expect("requeue");
    assert_eq!(next.attempt_id, 2);
    assert_eq!(next.lease_epoch, 2);
    assert_eq!(next.lease_start, 1_070);
}

#[test]
fn an_unknown_external_effect_moves_to_reconciling_and_never_to_success() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let (attempt, effect) = unknown_effect("effect-1");
    ledger
        .record_provider_request(&attempt, &effect, &[])
        .expect("record");

    let moved = ledger
        .scan_external_effects_for_reconciliation()
        .expect("scan");
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].effect_id, "effect-1");
    assert_eq!(
        moved[0].reconciliation_state,
        ReconciliationState::Reconciling
    );

    let stored = ledger
        .external_effect("effect-1")
        .expect("read")
        .expect("exists");
    assert_eq!(
        stored.reconciliation_state,
        ReconciliationState::Reconciling
    );
    assert_eq!(
        stored.request_state,
        RequestState::Unknown,
        "the unknown request outcome is preserved, not reinterpreted"
    );
    assert!(
        !stored.retry_permitted(),
        "an effect being reconciled is never retried"
    );

    let events = ledger
        .external_effect_events("effect-1")
        .expect("effect events");
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].event_type,
        "external_effect.reconciliation_started"
    );
    assert_eq!(events[0].payload["fromReconciliationState"], "UNKNOWN");
    assert_eq!(events[0].payload["toReconciliationState"], "RECONCILING");

    // A second scan selects nothing: the effect is no longer UNKNOWN.
    assert!(
        ledger
            .scan_external_effects_for_reconciliation()
            .expect("rescan")
            .is_empty()
    );

    // The recovery scan reconciles unknown outcomes too.
    let (attempt, effect) = unknown_effect("effect-2");
    ledger
        .record_provider_request(&attempt, &effect, &[])
        .expect("record");
    ledger.recover_interrupted().expect("recovery scan");
    let stored = ledger
        .external_effect("effect-2")
        .expect("read")
        .expect("exists");
    assert_eq!(
        stored.reconciliation_state,
        ReconciliationState::Reconciling
    );
    assert_eq!(
        stored.request_state,
        RequestState::Unknown,
        "recovery never converts an unknown outcome into success"
    );
}
