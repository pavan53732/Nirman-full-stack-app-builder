//! M7/M8 coverage: the derived continuity projection and dependency-aware,
//! atomically claimed task scheduling in the SQLite ledger.

use nirman_control_plane::{
    AggregateContinuityState, BackgroundContinuityRecord, ContinuityDimensions,
    DeviceAvailabilityState, HostState, Ledger, LedgerError, SessionReducer, TaskScheduler,
    TransitionActor, TransitionProposal, UiConnectionState,
};
use nirman_domain::lifecycle::{ProductLifecycleState, TaskExecutionState};
use std::sync::{Arc, Barrier};

fn temp_db(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("nirman-m7-m8-tests");
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir.join(format!("{name}-{}.db", std::process::id()))
}

fn queued_task(ledger: &Ledger, project: &str, task: &str) {
    ledger
        .create_task(project, task, "queued for scheduling")
        .expect("task");
}

#[test]
fn a_continuity_projection_is_derived_durable_and_non_authoritative() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    queued_task(&ledger, "p", "t");
    let before = ledger.task("t").expect("read").expect("exists");

    let mut record =
        BackgroundContinuityRecord::new("c-1", "p", "t", "sup-1", "host-1", "lifecycle:1", 10);
    record.continuity_dimensions = ContinuityDimensions {
        ui_connection_state: UiConnectionState::Disconnected,
        host_state: HostState::Suspended,
        device_availability_state: DeviceAvailabilityState::Unavailable,
        ..ContinuityDimensions::default()
    };
    record.recompute(ProductLifecycleState::Implementing, false, 11);
    assert_eq!(
        record.aggregate_state,
        AggregateContinuityState::HostSuspended
    );
    assert!(ledger.save_continuity_projection(&record).expect("save"));

    let stored = ledger
        .continuity_projection("c-1")
        .expect("read")
        .expect("stored");
    assert_eq!(stored, record);
    assert_eq!(stored.state_version, 2);

    // The projection carries no authority over task state.
    let after = ledger.task("t").expect("read").expect("exists");
    assert_eq!(after.state, before.state);
    assert_eq!(after.revision, before.revision);

    let events = ledger.events_after("p", 0).expect("events");
    assert_eq!(
        events.last().expect("last").event_type,
        "continuity.projected"
    );
    assert_eq!(
        events.last().expect("last").payload["aggregateState"],
        "HOST_SUSPENDED"
    );
}

#[test]
fn a_stale_continuity_projection_never_overwrites_a_newer_one() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let mut record =
        BackgroundContinuityRecord::new("c-1", "p", "t", "sup-1", "host-1", "lifecycle:1", 10);
    record.recompute(ProductLifecycleState::Implementing, false, 11);
    assert!(ledger.save_continuity_projection(&record).expect("v2"));

    record.aggregate_state = AggregateContinuityState::ActiveBackground;
    record.state_version = 1;
    assert!(
        !ledger
            .save_continuity_projection(&record)
            .expect("stale save"),
        "an older state version is refused"
    );
    let stored = ledger
        .continuity_projection("c-1")
        .expect("read")
        .expect("stored");
    assert_eq!(stored.state_version, 2);
}

#[test]
fn a_continuity_projection_survives_a_restart() {
    let path = temp_db("continuity");
    let _ = std::fs::remove_file(&path);
    {
        let ledger = Ledger::open(&path).expect("open");
        let record =
            BackgroundContinuityRecord::new("c-1", "p", "t", "sup-1", "host-1", "lifecycle:1", 10);
        assert!(ledger.save_continuity_projection(&record).expect("save"));
    }
    let ledger = Ledger::open(&path).expect("reopen");
    let stored = ledger
        .continuity_projection("c-1")
        .expect("read")
        .expect("stored");
    assert_eq!(stored.continuity_id, "c-1");
    assert_eq!(
        ledger
            .continuity_projections_for_task("p", "t")
            .expect("list")
            .len(),
        1
    );
    let _ = std::fs::remove_file(&path);
}

fn complete(ledger: &Ledger, task: &str) {
    let reducer = SessionReducer::new(ledger);
    for state in [
        TaskExecutionState::Planning,
        TaskExecutionState::Ready,
        TaskExecutionState::Running,
        TaskExecutionState::Validating,
        TaskExecutionState::Reconciling,
        TaskExecutionState::Completed,
    ] {
        let proposal = TransitionProposal::new(
            task,
            state,
            "test: walk to completion",
            TransitionActor::LifecycleAuthority,
        );
        // COMPLETED is admitted only with an evidence reference (TA §45.1).
        let proposal = if state == TaskExecutionState::Completed {
            proposal.with_evidence_ref("evidence:acceptance-1")
        } else {
            proposal
        };
        reducer.commit_task(&proposal).expect("legal transition");
    }
}

#[test]
fn dependencies_gate_the_ready_set_and_claims() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let scheduler = TaskScheduler::new(&ledger);
    queued_task(&ledger, "p", "t1");
    queued_task(&ledger, "p", "t2");

    scheduler
        .add_dependency("p", "t2", "t1")
        .expect("dependency edge");
    assert_eq!(scheduler.ready_tasks("p").expect("ready"), vec!["t1"]);
    assert!(
        scheduler.claim("t2", "worker-a").expect("claim").is_none(),
        "a task with an incomplete dependency cannot be claimed"
    );

    let claim = scheduler
        .claim("t1", "worker-a")
        .expect("claim")
        .expect("t1 is claimable");
    assert_eq!(claim.worker_id, "worker-a");
    assert_eq!(claim.lease_epoch, 1);
    // Claiming does not change the task-execution state.
    assert_eq!(
        ledger.task("t1").expect("read").expect("exists").state,
        TaskExecutionState::Queued
    );
    assert!(
        scheduler.claim("t1", "worker-b").expect("claim").is_none(),
        "a claimed task is not claimable again"
    );
    assert!(scheduler.ready_tasks("p").expect("ready").is_empty());

    assert!(scheduler.release("t1", "worker-a").expect("release"));
    assert!(
        !scheduler.release("t1", "worker-a").expect("release"),
        "a released claim is gone"
    );
    assert_eq!(scheduler.ready_tasks("p").expect("ready"), vec!["t1"]);

    complete(&ledger, "t1");
    assert_eq!(scheduler.ready_tasks("p").expect("ready"), vec!["t2"]);
    assert!(scheduler.claim("t2", "worker-a").expect("claim").is_some());
}

#[test]
fn two_concurrent_claims_have_exactly_one_winner() {
    let ledger = Arc::new(Ledger::open_in_memory().expect("ledger"));
    queued_task(&ledger, "p", "t");

    let workers = 8;
    let barrier = Arc::new(Barrier::new(workers));
    let mut handles = Vec::new();
    for index in 0..workers {
        let ledger = Arc::clone(&ledger);
        let barrier = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            ledger
                .claim_task("t", &format!("worker-{index}"))
                .expect("claim")
        }));
    }
    let winners: Vec<_> = handles
        .into_iter()
        .filter_map(|handle| handle.join().expect("thread"))
        .collect();
    assert_eq!(winners.len(), 1, "exactly one worker wins the claim");
    let claim_events = ledger
        .events_after("p", 0)
        .expect("events")
        .into_iter()
        .filter(|event| event.event_type == "task.claimed")
        .count();
    assert_eq!(claim_events, 1, "only the winner records an event");
}

#[test]
fn dependency_cycles_and_cross_project_edges_are_rejected() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    queued_task(&ledger, "p", "t1");
    queued_task(&ledger, "p", "t2");
    queued_task(&ledger, "other", "t3");
    ledger
        .add_task_dependency("p", "t1", "t2")
        .expect("first edge");

    let error = ledger
        .add_task_dependency("p", "t2", "t1")
        .expect_err("cycle");
    assert!(matches!(error, LedgerError::DependencyCycle { .. }));

    let error = ledger
        .add_task_dependency("p", "t1", "t1")
        .expect_err("self dependency");
    assert!(matches!(error, LedgerError::DependencyCycle { .. }));

    let error = ledger
        .add_task_dependency("p", "t1", "t3")
        .expect_err("cross project");
    assert!(matches!(
        error,
        LedgerError::DependencyProjectMismatch { .. }
    ));

    let error = ledger
        .add_task_dependency("p", "t1", "missing")
        .expect_err("unknown dependency");
    assert!(matches!(error, LedgerError::TaskNotFound(_)));

    // Re-recording an edge is idempotent.
    ledger
        .add_task_dependency("p", "t1", "t2")
        .expect("idempotent");
    assert_eq!(
        ledger.dependencies_of("t1").expect("dependencies"),
        vec!["t2"]
    );
}

#[test]
fn a_stale_claim_is_reclaimed_with_the_previous_owner_recorded() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    queued_task(&ledger, "p", "t");
    let first = ledger
        .claim_task_at("t", "worker-old", 100)
        .expect("claim")
        .expect("claimed");
    assert_eq!(first.lease_epoch, 1);
    assert!(
        ledger
            .reclaim_stale_claims(100)
            .expect("reclaim")
            .is_empty(),
        "a claim at the threshold is not stale"
    );

    let reclaimed = ledger.reclaim_stale_claims(150).expect("reclaim");
    assert_eq!(reclaimed.len(), 1);
    assert_eq!(reclaimed[0].worker_id, "worker-old");
    assert!(ledger.task_claim("t").expect("read").is_none());

    let events = ledger.events_after("p", 0).expect("events");
    let event = events.last().expect("last");
    assert_eq!(event.event_type, "task.claim_reclaimed");
    assert_eq!(event.payload["previousWorkerId"], "worker-old");

    let second = ledger
        .claim_task_at("t", "worker-new", 300)
        .expect("claim")
        .expect("claimed again");
    assert_eq!(
        second.lease_epoch, 2,
        "the replacement lease has a higher fencing epoch"
    );
}

#[test]
fn claiming_an_unknown_task_is_an_error() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let error = ledger.claim_task("missing", "worker").expect_err("unknown");
    assert!(matches!(error, LedgerError::TaskNotFound(_)));
}
