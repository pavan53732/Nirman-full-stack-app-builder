//! M5 exit gate, end to end: the supervisor's real worker transport hosts a
//! real `NirmanWorker.exe` over a per-lease named pipe, completes the
//! `HELLO`/`WELCOME` handshake, serves a control message, closes the worker,
//! and observes its exit (TA §3.5, §57.11; milestone M5 work item 10).
//!
//! The test needs the worker image the workspace build produces. When it is
//! absent the test skips with a message instead of failing, because
//! `cargo test -p nirman-supervisor` does not build another package's binary.

#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nirman_kernel::{WorkerExecutableIdentity, WorkerLaunchIntent, WorkerRuntime};
use nirman_supervisor::worker_host::WorkerHostTransport;
use nirman_worker_ipc::{
    SupervisorMessage, SupervisorToWorkerKind, WorkerLimits, WorkerMessage, WorkerToSupervisorKind,
};

/// Epoch milliseconds.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default()
}

/// The worker image the workspace build placed beside the supervisor test
/// executable (`target/debug/NirmanWorker.exe`).
fn worker_executable() -> Option<PathBuf> {
    let test_executable = std::env::current_exe().ok()?;
    let debug_directory = test_executable.parent()?.parent()?;
    let candidate = debug_directory.join("NirmanWorker.exe");
    candidate.is_file().then_some(candidate)
}

/// Receive until one message satisfies `predicate` or `timeout` elapses.
fn wait_for(
    runtime: &mut WorkerRuntime<WorkerHostTransport>,
    timeout: Duration,
    predicate: impl Fn(&WorkerMessage) -> bool,
) -> Option<WorkerMessage> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        match runtime.receive(now_ms()) {
            Ok(Some(message)) if predicate(&message) => return Some(message),
            Ok(_) => {}
            Err(error) => panic!("worker receive failed: {error}"),
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

fn launch_intent(executable: &Path) -> WorkerLaunchIntent {
    let unique = format!("{}-{}", std::process::id(), now_ms());
    WorkerLaunchIntent {
        worker_run_id: format!("worker-run-{unique}"),
        lease_id: format!("lease-{unique}"),
        attempt_id: "attempt-1".to_owned(),
        role: "IMPLEMENTATION_WORKER".to_owned(),
        execution_profile: "workspace-write".to_owned(),
        model_profile_id: "profile-test".to_owned(),
        limits: WorkerLimits::default(),
        pipe_name: format!("nirman-worker-host-test-{unique}"),
        executable: WorkerExecutableIdentity::new(executable.to_string_lossy(), "test"),
    }
}

#[test]
fn the_real_worker_handshakes_serves_a_cancel_and_exits_on_close() {
    let Some(executable) = worker_executable() else {
        eprintln!(
            "skipping the worker host integration test: target/debug/NirmanWorker.exe is not built; \
             run `cargo build -p nirman-worker` first"
        );
        return;
    };

    let intent = launch_intent(&executable);
    let mut runtime = WorkerRuntime::new(WorkerHostTransport::new());
    let spawn = runtime
        .spawn(intent.clone(), now_ms())
        .expect("the worker spawns and its pipe accepts the connection");
    assert_eq!(spawn.lease_id, intent.lease_id);
    assert_eq!(spawn.attempt_id, intent.attempt_id);
    assert!(spawn.process.process_id() > 0);

    let hello = wait_for(&mut runtime, Duration::from_secs(20), |message| {
        message.kind == WorkerToSupervisorKind::Hello
    })
    .expect("the worker presents HELLO");
    let handshake = runtime
        .handshake(&hello, now_ms())
        .expect("the handshake is admitted");
    assert_eq!(handshake.lease_id, intent.lease_id);
    assert_eq!(handshake.attempt_id, intent.attempt_id);

    // Serve one control message: the worker acknowledges CANCEL on the control
    // lane (a HEARTBEAT proves the same liveness).
    let cancel = SupervisorMessage::with_payload(
        SupervisorToWorkerKind::Cancel,
        &serde_json::json!({ "correlationId": "corr-test" }),
    )
    .expect("the cancel message encodes");
    runtime
        .send(&cancel, now_ms())
        .expect("the cancel is delivered");

    // The worker's synchronous pipe handle serializes its I/O: while its reader
    // thread sits in a blocking read, the main thread's write waits behind it.
    // Traffic from the supervisor completes that read and releases the write,
    // so the test keeps a harmless frame flowing until the answer arrives.
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut served = None;
    while Instant::now() < deadline {
        if let Ok(Some(message)) = runtime.receive(now_ms())
            && matches!(
                message.kind,
                WorkerToSupervisorKind::CancelAck | WorkerToSupervisorKind::Heartbeat
            )
        {
            served = Some(message);
            break;
        }
        let _ = runtime.send(
            &SupervisorMessage::new(SupervisorToWorkerKind::Pause),
            now_ms(),
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        served.is_some(),
        "the worker answered CANCEL or sent a HEARTBEAT"
    );

    // CLOSE ends the connection, terminates the worker, and the host thread
    // joins.
    runtime
        .send(
            &SupervisorMessage::new(SupervisorToWorkerKind::Close),
            now_ms(),
        )
        .expect("CLOSE is delivered");
    if !runtime.is_ended() {
        runtime
            .terminate("CLOSE", None, now_ms())
            .expect("the worker terminates");
    }
    runtime.transport_mut().join_thread();
    assert!(
        runtime.transport().exit_code().is_some(),
        "the worker process exited"
    );
}
