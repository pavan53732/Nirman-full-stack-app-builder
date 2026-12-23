//! `WorkerRuntime`: the lease and process orchestration state machine for
//! `NirmanWorker.exe` supervision (TA §3.5, §57.11; milestone M5 work item 10).
//!
//! The runtime is a pure state machine over an abstract [`WorkerTransport`].
//! It never opens a pipe, spawns a process, or touches a provider: the
//! supervisor supplies the real transport (per-lease named pipe plus process
//! spawn under a Job Object) and acts on the typed [`WorkerRuntimeEvent`]s this
//! module emits. It holds no authority. It decides no policy, writes no ledger
//! row, commits no lifecycle state, and calls no provider; `LifecycleAuthority`
//! (§45.1) and `RecoveryAuthority` remain the only committers of what it
//! observes.
//!
//! One `WorkerRuntime` supervises one lease attempt at a time. A worker is
//! spawned from a committed [`WorkerLaunchIntent`], becomes `ACTIVE` only after
//! a `HELLO`/`WELCOME` handshake whose version, lease, and attempt match the
//! intent, is declared `STALE` after [`STALE_THRESHOLD_MS`] without a
//! heartbeat, and is `ENDED` by `FENCE`, `REPLACE`, `CLOSE`, an `EXIT`, a
//! forced termination, or process death. Process death produces a
//! [`WorkerRequeue`] so the supervisor can lease a fresh attempt that resumes
//! from durable state; nothing is resumed from the dead process's memory.

use std::collections::VecDeque;
use std::error::Error;
use std::fmt;

use nirman_worker_ipc::{
    Channel, ConnectionIdentity, HANDSHAKE_VERSION, HEARTBEAT_INTERVAL_MS, Hello, LaunchToken,
    STALE_THRESHOLD_MS, SupervisorMessage, SupervisorToWorkerKind, WorkerConnection,
    WorkerConnectionState, WorkerIpcError, WorkerLimits, WorkerMessage, WorkerToSupervisorKind,
    encode_launch_nonce,
};
use nirman_worker_ipc::{LanePush as WorkerLanePush, LaneQueues as WorkerLaneQueues};

pub use nirman_worker_ipc::{
    BULK_HIGH_WATER_BYTES, BULK_LOW_WATER_BYTES, CONTROL_LANE_CAPACITY, LanePressure,
};

/// One of the two `WorkerConnection` lanes (TA §57.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkerLane {
    /// `0x00` — the reserved-capacity control lane.
    Control,
    /// `0x01` — the bulk data lane.
    Bulk,
}

impl WorkerLane {
    /// Classify a wire channel.
    pub fn from_channel(channel: Channel) -> Self {
        match channel {
            Channel::Control => Self::Control,
            Channel::Bulk => Self::Bulk,
        }
    }

    /// The wire channel of this lane.
    pub fn channel(self) -> Channel {
        match self {
            Self::Control => Channel::Control,
            Self::Bulk => Channel::Bulk,
        }
    }

    /// The canonical lane name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Control => "CONTROL",
            Self::Bulk => "BULK",
        }
    }
}

/// The supervisor-side handle of one spawned worker process.
///
/// It is an opaque identity, not an OS handle: the transport owns the real
/// process and Job Object, and this runtime only passes the identity back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WorkerProcessHandle(u32);

impl WorkerProcessHandle {
    /// Wrap an OS process identifier recorded by the transport.
    pub const fn from_process_id(process_id: u32) -> Self {
        Self(process_id)
    }

    /// The OS process identifier.
    pub const fn process_id(self) -> u32 {
        self.0
    }
}

/// The executable identity a worker is launched from.
///
/// It carries the image path and version only. It never carries a provider
/// credential, a signing secret, or a workspace handle: a worker process holds
/// none of those (TA §3.5, ADR-222).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerExecutableIdentity {
    /// The `NirmanWorker.exe` image path.
    pub executable_path: String,
    /// The application version the image belongs to.
    pub version: String,
}

impl WorkerExecutableIdentity {
    /// Build an executable identity.
    pub fn new(executable_path: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            executable_path: executable_path.into(),
            version: version.into(),
        }
    }

    fn validate(&self) -> Result<(), WorkerRuntimeError> {
        if self.executable_path.trim().is_empty() {
            return Err(WorkerRuntimeError::InvalidLaunchIntent {
                field: "executablePath".to_owned(),
            });
        }
        Ok(())
    }
}

/// The identities a worker launch binds (TA §57.11 handshake fields).
///
/// This is the kernel-side launch intent persisted by the scheduler before the
/// process is created (TA §27.3). It contains no secret: the one-time launch
/// token is derived from it by [`WorkerLaunchIntent::launch_token`] and written
/// to the worker's standard input by the transport.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerLaunchIntent {
    /// The worker run identity.
    pub worker_run_id: String,
    /// The lease the worker runs under.
    pub lease_id: String,
    /// The attempt within the lease.
    pub attempt_id: String,
    /// The worker role.
    pub role: String,
    /// The declared execution profile.
    pub execution_profile: String,
    /// The model profile the supervisor resolves for this worker.
    pub model_profile_id: String,
    /// The physical limits the Job Object enforces.
    pub limits: WorkerLimits,
    /// The per-lease pipe name.
    pub pipe_name: String,
    /// The executable identity to launch.
    pub executable: WorkerExecutableIdentity,
}

impl WorkerLaunchIntent {
    /// The one-time launch token the transport writes to standard input.
    ///
    /// The token carries no launch nonce here: [`WorkerRuntime::spawn`]
    /// generates the nonce first and attaches it before the transport writes
    /// the token, so the worker can echo it in `HELLO`.
    pub fn launch_token(&self) -> LaunchToken {
        LaunchToken {
            pipe_path: self.pipe_name.clone(),
            worker_id: self.worker_run_id.clone(),
            lease_id: self.lease_id.clone(),
            attempt_id: self.attempt_id.clone(),
            role: self.role.clone(),
            execution_profile: self.execution_profile.clone(),
            model_profile_id: self.model_profile_id.clone(),
            limits: self.limits,
            launch_nonce: None,
        }
    }

    /// Reject an intent that omits a field the handshake binds.
    pub fn validate(&self) -> Result<(), WorkerRuntimeError> {
        let fields = [
            ("workerRunId", &self.worker_run_id),
            ("leaseId", &self.lease_id),
            ("attemptId", &self.attempt_id),
            ("role", &self.role),
            ("executionProfile", &self.execution_profile),
            ("modelProfileId", &self.model_profile_id),
            ("pipeName", &self.pipe_name),
        ];
        for (field, value) in fields {
            if value.trim().is_empty() {
                return Err(WorkerRuntimeError::InvalidLaunchIntent {
                    field: field.to_owned(),
                });
            }
        }
        self.executable.validate()
    }
}

/// The transport the runtime orchestrates.
///
/// The supervisor implements it with the real per-lease pipe and process
/// spawn. Tests implement it with [`FakeTransport`]. Every method is fallible
/// with the transport's own error type, which the runtime maps into
/// [`WorkerRuntimeError::Transport`].
pub trait WorkerTransport {
    /// The transport's failure type.
    type Error: Error + Send + Sync + 'static;

    /// Spawn the worker process and deliver the launch token on stdin.
    fn spawn(
        &mut self,
        executable: &WorkerExecutableIdentity,
        launch_token: &LaunchToken,
    ) -> Result<WorkerProcessHandle, Self::Error>;

    /// Open the per-lease connection to the spawned worker.
    fn open_connection(
        &mut self,
        process: WorkerProcessHandle,
        intent: &WorkerLaunchIntent,
    ) -> Result<(), Self::Error>;

    /// Send one supervisor message to the worker.
    fn send(
        &mut self,
        process: WorkerProcessHandle,
        message: &SupervisorMessage,
    ) -> Result<(), Self::Error>;

    /// Receive the next worker message, or `None` when none is pending.
    fn receive(
        &mut self,
        process: WorkerProcessHandle,
    ) -> Result<Option<WorkerMessage>, Self::Error>;

    /// Terminate the worker process and its Job Object.
    fn terminate(&mut self, process: WorkerProcessHandle) -> Result<(), Self::Error>;
}

/// A typed runtime failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerRuntimeError {
    /// The transport failed an operation.
    Transport {
        /// The operation that failed.
        operation: &'static str,
        /// The transport's reason.
        reason: String,
    },
    /// No worker has been spawned, or its connection was already ended.
    NoConnection,
    /// The connection is `ENDED`; no message is accepted.
    AlreadyEnded,
    /// A spawn was requested while a lease attempt is still live.
    DuplicateSpawn {
        /// The live lease.
        lease_id: String,
    },
    /// The launch intent omits a required field.
    InvalidLaunchIntent {
        /// The missing field.
        field: String,
    },
    /// The derived launch token is not valid.
    InvalidLaunchToken {
        /// Why the token is invalid.
        reason: String,
    },
    /// A message kind arrived where another was required.
    UnexpectedMessage {
        /// The expected kind.
        expected: &'static str,
        /// The received kind.
        actual: &'static str,
    },
    /// The `HELLO` handshake version differs from the protocol version.
    HandshakeVersionMismatch {
        /// The protocol version.
        expected: u32,
        /// The version the worker presented.
        actual: u32,
    },
    /// The `HELLO` lease differs from the launch intent.
    HandshakeLeaseMismatch {
        /// The intent's lease.
        expected: String,
        /// The lease the worker presented.
        actual: String,
    },
    /// The `HELLO` attempt differs from the launch intent.
    HandshakeAttemptMismatch {
        /// The intent's attempt.
        expected: String,
        /// The attempt the worker presented.
        actual: String,
    },
    /// A `HELLO` field differs from the launch intent (TA §57.11).
    HandshakeFieldMismatch {
        /// The envelope or payload field.
        field: &'static str,
        /// The intent's value.
        expected: String,
        /// The value the worker presented.
        actual: String,
    },
    /// The `HELLO` capability-declaration version differs from this build's.
    CapsVersionMismatch {
        /// The capability-declaration version this build speaks.
        expected: u32,
        /// The version the worker presented.
        received: u32,
    },
    /// The `HELLO` launch nonce does not reproduce the retained launch-binding
    /// digest.
    LaunchBindingMismatch {
        /// The digest retained when the worker was spawned.
        expected: String,
        /// The digest recomputed from the presented `HELLO`.
        actual: String,
    },
    /// The one-time launch token was presented more than once, or after the
    /// connection left `CONNECTING`.
    HandshakeAlreadyConsumed {
        /// The connection state at the second presentation.
        state: WorkerConnectionState,
    },
    /// The per-launch nonce could not be generated from OS entropy.
    LaunchNonceUnavailable {
        /// Why entropy was unavailable.
        reason: String,
    },
    /// A worker message's envelope disagrees with the launch intent.
    EnvelopeMismatch {
        /// The envelope field.
        field: &'static str,
        /// The intent's value.
        expected: String,
        /// The message's value.
        actual: String,
    },
    /// A message payload is missing a field or has the wrong shape.
    InvalidPayload {
        /// The message kind.
        message: &'static str,
        /// What is wrong.
        reason: String,
    },
    /// A heartbeat repeated or regressed its sequence.
    StaleHeartbeat {
        /// The received sequence.
        sequence: u64,
        /// The highest sequence already observed.
        last_sequence: u64,
    },
    /// The control lane is full and cannot accept another message.
    LaneSaturated {
        /// The saturated lane.
        lane: WorkerLane,
    },
    /// A `WorkerConnection` transition was rejected.
    Connection {
        /// Why the transition was rejected.
        reason: String,
    },
}

impl fmt::Display for WorkerRuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport { operation, reason } => {
                write!(f, "worker transport {operation} failed: {reason}")
            }
            Self::NoConnection => f.write_str("no worker connection is established"),
            Self::AlreadyEnded => f.write_str("the worker connection is ENDED"),
            Self::DuplicateSpawn { lease_id } => {
                write!(f, "lease {lease_id} already has a live worker attempt")
            }
            Self::InvalidLaunchIntent { field } => {
                write!(f, "launch intent field {field} is empty")
            }
            Self::InvalidLaunchToken { reason } => write!(f, "invalid launch token: {reason}"),
            Self::UnexpectedMessage { expected, actual } => {
                write!(f, "expected {expected}, received {actual}")
            }
            Self::HandshakeVersionMismatch { expected, actual } => write!(
                f,
                "handshake version {actual} does not match protocol version {expected}"
            ),
            Self::HandshakeLeaseMismatch { expected, actual } => {
                write!(
                    f,
                    "handshake lease {actual} does not match intent lease {expected}"
                )
            }
            Self::HandshakeAttemptMismatch { expected, actual } => write!(
                f,
                "handshake attempt {actual} does not match intent attempt {expected}"
            ),
            Self::HandshakeFieldMismatch {
                field,
                expected,
                actual,
            } => write!(
                f,
                "handshake field {field} {actual} does not match intent {expected}"
            ),
            Self::CapsVersionMismatch { expected, received } => write!(
                f,
                "capsVersion {received} does not match the supported version {expected}"
            ),
            Self::LaunchBindingMismatch { expected, actual } => write!(
                f,
                "the launch nonce binds {actual}, not the retained {expected}"
            ),
            Self::HandshakeAlreadyConsumed { state } => write!(
                f,
                "the launch token was already consumed; the connection is {}",
                state.as_str()
            ),
            Self::LaunchNonceUnavailable { reason } => {
                write!(f, "the per-launch nonce could not be generated: {reason}")
            }
            Self::EnvelopeMismatch {
                field,
                expected,
                actual,
            } => write!(
                f,
                "message {field} {actual} does not match intent {expected}"
            ),
            Self::InvalidPayload { message, reason } => {
                write!(f, "{message} payload is invalid: {reason}")
            }
            Self::StaleHeartbeat {
                sequence,
                last_sequence,
            } => write!(
                f,
                "heartbeat sequence {sequence} does not advance past {last_sequence}"
            ),
            Self::LaneSaturated { lane } => {
                write!(f, "the {} lane is saturated", lane.as_str())
            }
            Self::Connection { reason } => write!(f, "WorkerConnection rejected: {reason}"),
        }
    }
}

impl Error for WorkerRuntimeError {}

/// The outcome of pushing one message into a lane queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanePush {
    /// The message was queued on this lane.
    Queued(WorkerLane),
    /// The bulk lane was under backpressure and the message was dropped.
    Dropped(WorkerLane),
}

/// The bounded pending-message queues, backed by the byte-accounted
/// `WorkerConnection` lane queues (TA §57.11).
///
/// A message is framed onto its kind's lane and handed to
/// [`nirman_worker_ipc::LaneQueues`], so the bulk lane is bounded by queued
/// bytes with 64 MiB/16 MiB hysteresis and the control lane keeps its reserved
/// capacity. The control lane is never dropped; the bulk lane drops its newest
/// message under backpressure and counts both the message and its bytes.
/// Draining always yields the control lane first.
#[derive(Debug, Clone)]
pub struct LaneQueues {
    inner: WorkerLaneQueues,
    discarded_frames: u64,
}

impl LaneQueues {
    /// Build queues with the TA §57.11 marks: 64 MiB high-water, 16 MiB
    /// low-water, and 64 reserved control messages.
    pub fn new() -> Self {
        Self {
            inner: WorkerLaneQueues::new(),
            discarded_frames: 0,
        }
    }

    /// Build queues with explicit limits, for tests and tunable deployments.
    ///
    /// The low-water mark must be strictly below the high-water mark, and both
    /// the high-water mark and the control capacity must be non-zero.
    pub fn with_limits(
        high_water_bytes: usize,
        low_water_bytes: usize,
        control_capacity: usize,
    ) -> Result<Self, WorkerIpcError> {
        Ok(Self {
            inner: WorkerLaneQueues::with_limits(
                high_water_bytes,
                low_water_bytes,
                control_capacity,
            )?,
            discarded_frames: 0,
        })
    }

    /// The configured bulk high-water mark in bytes.
    pub fn high_water_bytes(&self) -> usize {
        self.inner.high_water_bytes()
    }

    /// The configured bulk low-water mark in bytes.
    pub fn low_water_bytes(&self) -> usize {
        self.inner.low_water_bytes()
    }

    /// The configured control lane capacity in messages.
    pub fn control_capacity(&self) -> usize {
        self.inner.control_capacity()
    }

    /// The bytes currently queued on the bulk lane.
    pub fn bulk_bytes(&self) -> usize {
        self.inner.bulk_bytes()
    }

    /// The current bulk-lane pressure.
    pub fn pressure(&self) -> LanePressure {
        self.inner.pressure()
    }

    /// Whether the bulk lane is applying backpressure.
    pub fn is_backpressured(&self) -> bool {
        self.inner.is_backpressured()
    }

    /// The number of queued messages on one lane.
    pub fn len(&self, lane: WorkerLane) -> usize {
        self.inner.len(lane.channel())
    }

    /// Whether both lanes are empty.
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// The total number of queued messages.
    pub fn total(&self) -> usize {
        self.inner.total()
    }

    /// How many bulk messages were dropped under backpressure.
    pub fn bulk_dropped(&self) -> u64 {
        self.inner.dropped_bulk_messages()
    }

    /// How many bulk payload bytes were dropped under backpressure.
    pub fn bulk_dropped_bytes(&self) -> u64 {
        self.inner.dropped_bulk_bytes()
    }

    /// How many queued frames did not decode back to a message.
    ///
    /// A queued frame is always one this queue produced, so a non-zero count
    /// indicates corruption rather than a protocol condition.
    pub fn discarded_frames(&self) -> u64 {
        self.discarded_frames
    }

    /// Queue one message on the lane its kind belongs to.
    ///
    /// A control message is refused with
    /// [`WorkerIpcError::ControlLaneSaturated`] when the reserved lane is full;
    /// it is never dropped silently. A message that cannot be framed is
    /// refused with the framing error.
    pub fn push(&mut self, message: WorkerMessage) -> Result<LanePush, WorkerIpcError> {
        let lane = WorkerLane::from_channel(message.kind.lane());
        match self.inner.push(message.to_frame()?) {
            Ok(WorkerLanePush::Queued(_)) => Ok(LanePush::Queued(lane)),
            Ok(WorkerLanePush::Dropped(_)) => Ok(LanePush::Dropped(lane)),
            Err(error) => Err(error),
        }
    }

    /// Pop the next message, control lane first.
    pub fn pop(&mut self) -> Option<WorkerMessage> {
        loop {
            let frame = self.inner.pop()?;
            match WorkerMessage::from_frame(frame) {
                Ok(message) => return Some(message),
                Err(_) => self.discarded_frames += 1,
            }
        }
    }

    /// Discard every queued message.
    ///
    /// The cumulative drop and discard counters are telemetry and are
    /// retained.
    pub fn clear(&mut self) {
        self.inner.clear();
    }
}

impl Default for LaneQueues {
    fn default() -> Self {
        Self::new()
    }
}

/// The reason a lease attempt is requeued for a fresh worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RequeueReason {
    /// The worker process exited.
    ProcessExit,
    /// The heartbeat passed the stale threshold.
    Stale,
    /// The lease was fenced.
    Fenced,
    /// The worker incarnation was replaced.
    Replaced,
    /// The connection was closed.
    Closed,
}

impl RequeueReason {
    /// The canonical reason token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProcessExit => "PROCESS_EXIT",
            Self::Stale => "STALE",
            Self::Fenced => "FENCED",
            Self::Replaced => "REPLACED",
            Self::Closed => "CLOSED",
        }
    }
}

/// The durable-state handoff a dead worker leaves for its replacement.
///
/// The runtime never resumes a process: every artifact the dead worker
/// produced is already committed, so the replacement starts from the ledger
/// (TA §3.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerRequeue {
    /// The lease to re-issue.
    pub lease_id: String,
    /// The attempt that ended.
    pub failed_attempt_id: String,
    /// Why the attempt ended.
    pub reason: RequeueReason,
    /// Whether the replacement resumes from durable state. Always `true`.
    pub resume_from_durable_state: bool,
    /// The dead process's exit code, when known.
    pub exit_code: Option<i32>,
}

/// A successful spawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerSpawn {
    /// The spawned process identity.
    pub process: WorkerProcessHandle,
    /// The lease.
    pub lease_id: String,
    /// The attempt.
    pub attempt_id: String,
}

/// An admitted handshake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerHandshake {
    /// The worker run identity.
    pub worker_run_id: String,
    /// The lease.
    pub lease_id: String,
    /// The attempt.
    pub attempt_id: String,
    /// The negotiated protocol version.
    pub handshake_version: u32,
    /// When the handshake was admitted, epoch milliseconds.
    pub admitted_at_ms: u64,
}

/// A typed observation the supervisor acts on.
///
/// The runtime emits these; it never acts on them itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerRuntimeEvent {
    /// A worker process was spawned and its connection opened.
    WorkerSpawned {
        /// The lease.
        lease_id: String,
        /// The attempt.
        attempt_id: String,
        /// The OS process identity.
        process_id: u32,
    },
    /// The `HELLO` handshake was admitted and `WELCOME` sent.
    HandshakeAdmitted {
        /// The lease.
        lease_id: String,
        /// The attempt.
        attempt_id: String,
        /// When admission happened, epoch milliseconds.
        admitted_at_ms: u64,
    },
    /// The `HELLO` handshake was rejected and the connection closed.
    HandshakeRejected {
        /// The lease.
        lease_id: String,
        /// The attempt.
        attempt_id: String,
        /// Why it was rejected.
        reason: String,
    },
    /// A heartbeat advanced the worker's liveness.
    HeartbeatObserved {
        /// The heartbeat sequence.
        sequence: u64,
        /// The highest durable sequence the worker observed applied.
        last_ack_applied_sequence: u64,
        /// When it arrived, epoch milliseconds.
        at_ms: u64,
    },
    /// The heartbeat passed the stale threshold.
    StaleDetected {
        /// The lease.
        lease_id: String,
        /// The attempt.
        attempt_id: String,
        /// When staleness was detected, epoch milliseconds.
        at_ms: u64,
    },
    /// A worker message was queued for the supervisor.
    MessageQueued {
        /// The message kind token.
        kind: &'static str,
        /// The lane it was queued on.
        lane: WorkerLane,
    },
    /// A bulk message was dropped because its lane was saturated.
    BulkMessageDropped {
        /// The message kind token.
        kind: &'static str,
    },
    /// A terminating control message was sent to the worker.
    TerminationSent {
        /// The message kind token.
        kind: &'static str,
    },
    /// The worker process was terminated or has died.
    ProcessTerminated {
        /// Why it ended.
        reason: String,
        /// The exit code, when known.
        exit_code: Option<i32>,
    },
    /// The lease attempt was requeued for a fresh worker.
    Requeued {
        /// The lease.
        lease_id: String,
        /// The attempt that ended.
        failed_attempt_id: String,
        /// Why it ended.
        reason: RequeueReason,
    },
}

/// The supervisor-side record of one launch-token presentation.
///
/// Only the digest of the launch binding is retained, never the token or the
/// nonce that went into it, and the record is consumed by the first admitted
/// `HELLO` so a second presentation is rejected (TA §57.11).
#[derive(Debug, Clone, PartialEq, Eq)]
struct LaunchBinding {
    /// The FNV-1a digest of the intent identity and the per-launch nonce.
    digest: String,
    /// Whether the handshake already consumed this binding.
    consumed: bool,
}

/// The supervisor-side state machine for one lease attempt.
///
/// Construct with [`WorkerRuntime::new`], spawn with
/// [`WorkerRuntime::spawn`], admit the handshake with
/// [`WorkerRuntime::handshake`], and then pump messages with
/// [`WorkerRuntime::receive`], [`WorkerRuntime::heartbeat`], and
/// [`WorkerRuntime::check_stale`]. It owns no durable state and writes
/// nothing: every transition is reported through [`WorkerRuntime::events`].
#[derive(Debug)]
pub struct WorkerRuntime<T: WorkerTransport> {
    transport: T,
    connection: Option<WorkerConnection>,
    intent: Option<WorkerLaunchIntent>,
    process: Option<WorkerProcessHandle>,
    pending: LaneQueues,
    events: Vec<WorkerRuntimeEvent>,
    requeue: Option<WorkerRequeue>,
    last_heartbeat_sequence: u64,
    launch_binding: Option<LaunchBinding>,
}

impl<T: WorkerTransport> WorkerRuntime<T> {
    /// Build a runtime over a transport, with no worker spawned.
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            connection: None,
            intent: None,
            process: None,
            pending: LaneQueues::new(),
            events: Vec::new(),
            requeue: None,
            last_heartbeat_sequence: 0,
            launch_binding: None,
        }
    }

    /// The transport, for inspection.
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// The transport, mutably.
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// The spawned process identity, if any.
    pub fn process(&self) -> Option<WorkerProcessHandle> {
        self.process
    }

    /// The active launch intent, if any.
    pub fn intent(&self) -> Option<&WorkerLaunchIntent> {
        self.intent.as_ref()
    }

    /// The `WorkerConnection` record, if any.
    pub fn connection(&self) -> Option<&WorkerConnection> {
        self.connection.as_ref()
    }

    /// The connection lifecycle state, if a worker was spawned.
    pub fn connection_state(&self) -> Option<WorkerConnectionState> {
        self.connection.as_ref().map(|connection| connection.state)
    }

    /// The pending lane queues.
    pub fn pending(&self) -> &LaneQueues {
        &self.pending
    }

    /// Every event emitted so far.
    pub fn events(&self) -> &[WorkerRuntimeEvent] {
        &self.events
    }

    /// Take every event emitted so far, leaving the log empty.
    pub fn take_events(&mut self) -> Vec<WorkerRuntimeEvent> {
        std::mem::take(&mut self.events)
    }

    /// The requeue request left by the last dead attempt, if any.
    pub fn requeue(&self) -> Option<&WorkerRequeue> {
        self.requeue.as_ref()
    }

    /// Whether the connection is `ENDED`.
    pub fn is_ended(&self) -> bool {
        self.connection
            .as_ref()
            .is_some_and(|connection| connection.state == WorkerConnectionState::Ended)
    }

    /// The highest heartbeat sequence observed.
    pub fn last_heartbeat_sequence(&self) -> u64 {
        self.last_heartbeat_sequence
    }

    /// The negotiated heartbeat interval: 10 seconds (TA §57.11).
    pub fn heartbeat_interval_ms(&self) -> u64 {
        HEARTBEAT_INTERVAL_MS
    }

    /// The stale threshold: 60 seconds without a heartbeat (TA §57.11).
    pub fn stale_threshold_ms(&self) -> u64 {
        STALE_THRESHOLD_MS
    }

    /// Spawn the worker for a committed launch intent.
    ///
    /// Rejects a second spawn while the previous attempt is still live, and
    /// rejects an intent that omits a handshake identity. The connection starts
    /// `CONNECTING`; it becomes `ACTIVE` only through
    /// [`WorkerRuntime::handshake`].
    pub fn spawn(
        &mut self,
        intent: WorkerLaunchIntent,
        now_ms: u64,
    ) -> Result<WorkerSpawn, WorkerRuntimeError> {
        if self
            .connection
            .as_ref()
            .is_some_and(|connection| connection.state != WorkerConnectionState::Ended)
        {
            return Err(WorkerRuntimeError::DuplicateSpawn {
                lease_id: intent.lease_id,
            });
        }
        intent.validate()?;
        // A fresh nonce per launch makes the retained digest unique to this
        // attempt even when every clear-text identity repeats. It is generated
        // before the token so the worker receives it and can echo it in
        // `HELLO`, where the handshake recomputes the same digest.
        let nonce = launch_nonce()?;
        let mut token = intent.launch_token();
        token.launch_nonce = Some(encode_launch_nonce(&nonce));
        token
            .validate()
            .map_err(|error| WorkerRuntimeError::InvalidLaunchToken {
                reason: error.to_string(),
            })?;
        let digest = launch_binding_digest(&intent, Some(&nonce));

        let process = self
            .transport
            .spawn(&intent.executable, &token)
            .map_err(|error| transport_error("spawn", error))?;
        if let Err(error) = self.transport.open_connection(process, &intent) {
            // The process exists as soon as `spawn` returns. A worker lives for
            // exactly one lease attempt (TA §3.5), so when the connection
            // cannot be opened the attempt is over: terminate the process
            // instead of leaving an unowned worker running.
            let _ = self.transport.terminate(process);
            return Err(transport_error("open_connection", error));
        }

        let identity = ConnectionIdentity::new(
            format!("{}:{}", intent.lease_id, intent.attempt_id),
            intent.worker_run_id.clone(),
            intent.lease_id.clone(),
            process.process_id(),
            intent.pipe_name.clone(),
            digest.clone(),
        );
        self.connection = Some(WorkerConnection::connecting(identity, now_ms));
        self.launch_binding = Some(LaunchBinding {
            digest,
            consumed: false,
        });
        self.process = Some(process);
        self.pending.clear();
        self.requeue = None;
        self.last_heartbeat_sequence = 0;
        let spawn = WorkerSpawn {
            process,
            lease_id: intent.lease_id.clone(),
            attempt_id: intent.attempt_id.clone(),
        };
        self.events.push(WorkerRuntimeEvent::WorkerSpawned {
            lease_id: intent.lease_id.clone(),
            attempt_id: intent.attempt_id.clone(),
            process_id: process.process_id(),
        });
        self.intent = Some(intent);
        Ok(spawn)
    }

    /// Validate the `HELLO` handshake and answer it with `WELCOME`.
    ///
    /// The handshake binds protocol version, lease, and attempt (TA §57.11). A
    /// mismatch terminates the worker and ends the connection, because a token
    /// presented for the wrong lease or attempt must not stay connected.
    pub fn handshake(
        &mut self,
        hello: &WorkerMessage,
        now_ms: u64,
    ) -> Result<WorkerHandshake, WorkerRuntimeError> {
        self.ensure_live()?;
        if hello.kind != WorkerToSupervisorKind::Hello {
            return Err(WorkerRuntimeError::UnexpectedMessage {
                expected: "HELLO",
                actual: hello.kind.as_str(),
            });
        }
        let intent = self
            .intent
            .clone()
            .ok_or(WorkerRuntimeError::NoConnection)?;

        // The launch token is presented once, for the connection that is
        // still waiting for its handshake. A replay, or a `HELLO` for a lease
        // that is no longer `CONNECTING`, closes the pipe (TA §57.11).
        let consumed = self
            .launch_binding
            .as_ref()
            .is_none_or(|binding| binding.consumed);
        if consumed || self.connection_state() != Some(WorkerConnectionState::Connecting) {
            let state = self
                .connection_state()
                .unwrap_or(WorkerConnectionState::Ended);
            let error = WorkerRuntimeError::HandshakeAlreadyConsumed { state };
            return Err(self.reject_handshake(error, now_ms));
        }

        let version = hello
            .payload
            .get("handshakeVersion")
            .and_then(|value| value.as_u64())
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| WorkerRuntimeError::InvalidPayload {
                message: "HELLO",
                reason: "missing or invalid handshakeVersion".to_owned(),
            })?;
        if version != HANDSHAKE_VERSION {
            let error = WorkerRuntimeError::HandshakeVersionMismatch {
                expected: HANDSHAKE_VERSION,
                actual: version,
            };
            return Err(self.reject_handshake(error, now_ms));
        }
        if hello.lease_id != intent.lease_id {
            let error = WorkerRuntimeError::HandshakeLeaseMismatch {
                expected: intent.lease_id.clone(),
                actual: hello.lease_id.clone(),
            };
            return Err(self.reject_handshake(error, now_ms));
        }
        if hello.attempt_id != intent.attempt_id {
            let error = WorkerRuntimeError::HandshakeAttemptMismatch {
                expected: intent.attempt_id.clone(),
                actual: hello.attempt_id.clone(),
            };
            return Err(self.reject_handshake(error, now_ms));
        }

        // Every remaining field the `HELLO` payload carries in clear must
        // equal the launch intent it was issued from (TA §57.11).
        let presented: Hello = serde_json::from_value(hello.payload.clone()).map_err(|error| {
            WorkerRuntimeError::InvalidPayload {
                message: "HELLO",
                reason: error.to_string(),
            }
        })?;
        self.ensure_hello_field(
            "workerId",
            &intent.worker_run_id,
            &presented.worker_id,
            now_ms,
        )?;
        self.ensure_hello_field("role", &intent.role, &presented.role, now_ms)?;
        self.ensure_hello_field(
            "executionProfile",
            &intent.execution_profile,
            &presented.execution_profile,
            now_ms,
        )?;
        self.ensure_hello_field(
            "modelProfileId",
            &intent.model_profile_id,
            &presented.model_profile_id,
            now_ms,
        )?;
        if presented.limits != intent.limits {
            let error = WorkerRuntimeError::HandshakeFieldMismatch {
                field: "limits",
                expected: limits_label(intent.limits),
                actual: limits_label(presented.limits),
            };
            return Err(self.reject_handshake(error, now_ms));
        }

        // The capability-declaration version must match before admission: a
        // peer whose declarations this build cannot interpret is a typed
        // protocol rejection, not a negotiated downgrade (TA §57.11).
        if let Err(error) = presented.validate_caps_version() {
            let error = match error {
                WorkerIpcError::CapsVersionMismatch { expected, received } => {
                    WorkerRuntimeError::CapsVersionMismatch { expected, received }
                }
                other => WorkerRuntimeError::InvalidPayload {
                    message: "HELLO",
                    reason: other.to_string(),
                },
            };
            return Err(self.reject_handshake(error, now_ms));
        }

        // The nonce travels in clear, but only the nonce this launch issued
        // reproduces the retained digest; a replayed or altered one does not.
        let presented_nonce = match presented.launch_nonce_bytes() {
            Ok(nonce) => nonce,
            Err(error) => {
                let error = WorkerRuntimeError::InvalidPayload {
                    message: "HELLO",
                    reason: error.to_string(),
                };
                return Err(self.reject_handshake(error, now_ms));
            }
        };
        let retained = self
            .launch_binding
            .as_ref()
            .ok_or(WorkerRuntimeError::NoConnection)?
            .digest
            .clone();
        let recomputed = launch_binding_digest(&intent, presented_nonce.as_ref());
        if recomputed != retained {
            let error = WorkerRuntimeError::LaunchBindingMismatch {
                expected: retained,
                actual: recomputed,
            };
            return Err(self.reject_handshake(error, now_ms));
        }

        self.connection
            .as_mut()
            .ok_or(WorkerRuntimeError::NoConnection)?
            .admit_with_caps(now_ms, presented.caps_version)
            .map_err(|error| WorkerRuntimeError::Connection {
                reason: error.to_string(),
            })?;
        if let Some(binding) = self.launch_binding.as_mut() {
            binding.consumed = true;
        }
        let process = self.process.ok_or(WorkerRuntimeError::NoConnection)?;
        let welcome = SupervisorMessage::new(SupervisorToWorkerKind::Welcome);
        self.transport
            .send(process, &welcome)
            .map_err(|error| transport_error("send", error))?;

        self.events.push(WorkerRuntimeEvent::HandshakeAdmitted {
            lease_id: intent.lease_id.clone(),
            attempt_id: intent.attempt_id.clone(),
            admitted_at_ms: now_ms,
        });
        Ok(WorkerHandshake {
            worker_run_id: intent.worker_run_id,
            lease_id: intent.lease_id,
            attempt_id: intent.attempt_id,
            handshake_version: version,
            admitted_at_ms: now_ms,
        })
    }

    /// Record one `HEARTBEAT`, returning its sequence.
    ///
    /// A heartbeat revives a `STALE` connection. The sequence must strictly
    /// advance; a repeat is rejected as [`WorkerRuntimeError::StaleHeartbeat`].
    pub fn heartbeat(
        &mut self,
        message: &WorkerMessage,
        now_ms: u64,
    ) -> Result<u64, WorkerRuntimeError> {
        self.ensure_live()?;
        if message.kind != WorkerToSupervisorKind::Heartbeat {
            return Err(WorkerRuntimeError::UnexpectedMessage {
                expected: "HEARTBEAT",
                actual: message.kind.as_str(),
            });
        }
        self.ensure_envelope(message)?;
        self.record_heartbeat(message, now_ms)
    }

    /// Mark an overdue `ACTIVE` connection `STALE`, returning whether the state
    /// changed. The worker process is not terminated here: the supervisor
    /// decides between `RECOVER` and forced termination from this event.
    pub fn check_stale(&mut self, now_ms: u64) -> bool {
        let changed = self
            .connection
            .as_mut()
            .is_some_and(|connection| connection.mark_stale(now_ms));
        if changed && let Some(intent) = &self.intent {
            self.events.push(WorkerRuntimeEvent::StaleDetected {
                lease_id: intent.lease_id.clone(),
                attempt_id: intent.attempt_id.clone(),
                at_ms: now_ms,
            });
        }
        changed
    }

    /// Send one supervisor message.
    ///
    /// `FENCE`, `REPLACE`, and `CLOSE` terminate the worker after delivery
    /// (TA §5.2 worker lease table).
    pub fn send(
        &mut self,
        message: &SupervisorMessage,
        now_ms: u64,
    ) -> Result<(), WorkerRuntimeError> {
        self.ensure_live()?;
        let process = self.process.ok_or(WorkerRuntimeError::NoConnection)?;
        self.transport
            .send(process, message)
            .map_err(|error| transport_error("send", error))?;
        if matches!(
            message.kind,
            SupervisorToWorkerKind::Fence
                | SupervisorToWorkerKind::Replace
                | SupervisorToWorkerKind::Close
        ) {
            self.events.push(WorkerRuntimeEvent::TerminationSent {
                kind: message.kind.as_str(),
            });
            self.terminate(message.kind.as_str(), None, now_ms)?;
        }
        Ok(())
    }

    /// Receive and classify the next worker message.
    ///
    /// `HELLO` is the handshake and is returned to the caller without being
    /// queued; a replayed one closes the pipe. `HEARTBEAT` updates liveness,
    /// `EXIT` ends the connection, and every other kind is queued on its lane.
    /// Messages after `ENDED` are rejected.
    pub fn receive(&mut self, now_ms: u64) -> Result<Option<WorkerMessage>, WorkerRuntimeError> {
        self.ensure_live()?;
        let process = self.process.ok_or(WorkerRuntimeError::NoConnection)?;
        let Some(message) = self
            .transport
            .receive(process)
            .map_err(|error| transport_error("receive", error))?
        else {
            return Ok(None);
        };
        if let Err(error) = self.ensure_envelope(&message) {
            // A HELLO for the wrong lease or attempt is a mismatched attempt:
            // the pipe closes (TA §57.11). Other kinds are merely rejected.
            if message.kind == WorkerToSupervisorKind::Hello {
                return Err(self.reject_handshake(error, now_ms));
            }
            return Err(error);
        }
        match message.kind {
            WorkerToSupervisorKind::Hello => {
                // A token is presented once, for the connection still waiting
                // for its handshake. A replay over the ordinary receive path
                // closes the pipe exactly as a second `handshake` call does
                // (TA §57.11).
                let consumed = self
                    .launch_binding
                    .as_ref()
                    .is_none_or(|binding| binding.consumed);
                if consumed || self.connection_state() != Some(WorkerConnectionState::Connecting) {
                    let state = self
                        .connection_state()
                        .unwrap_or(WorkerConnectionState::Ended);
                    let error = WorkerRuntimeError::HandshakeAlreadyConsumed { state };
                    return Err(self.reject_handshake(error, now_ms));
                }
                // The handshake is the one consumer of a HELLO, so it is
                // returned to the caller rather than queued: a second HELLO
                // stays on the wire and is rejected as a replay once the first
                // is admitted.
            }
            WorkerToSupervisorKind::Heartbeat => {
                self.record_heartbeat(&message, now_ms)?;
            }
            WorkerToSupervisorKind::Exit => {
                self.enqueue(&message)?;
                let reason = message
                    .payload
                    .get("reason")
                    .and_then(|value| value.as_str())
                    .unwrap_or("EXIT")
                    .to_owned();
                let exit_code = message
                    .payload
                    .get("exitCode")
                    .and_then(|value| value.as_i64())
                    .and_then(|value| i32::try_from(value).ok());
                self.terminate(reason, exit_code, now_ms)?;
            }
            _ => self.enqueue(&message)?,
        }
        Ok(Some(message))
    }

    /// Pop the next queued message, control lane first.
    pub fn next_pending(&mut self) -> Option<WorkerMessage> {
        self.pending.pop()
    }

    /// Terminate the worker process and end the connection.
    ///
    /// Idempotent once the connection is `ENDED`.
    pub fn terminate(
        &mut self,
        reason: impl Into<String>,
        exit_code: Option<i32>,
        now_ms: u64,
    ) -> Result<(), WorkerRuntimeError> {
        let reason = reason.into();
        if self.is_ended() {
            return Ok(());
        }
        let connection = self
            .connection
            .as_mut()
            .ok_or(WorkerRuntimeError::NoConnection)?;
        connection
            .end(reason.clone(), exit_code, now_ms)
            .map_err(|error| WorkerRuntimeError::Connection {
                reason: error.to_string(),
            })?;
        if let Some(process) = self.process {
            self.transport
                .terminate(process)
                .map_err(|error| transport_error("terminate", error))?;
        }
        self.events
            .push(WorkerRuntimeEvent::ProcessTerminated { reason, exit_code });
        Ok(())
    }

    /// End the attempt after the worker process died and produce the requeue.
    ///
    /// The replacement resumes from durable state; nothing is recovered from
    /// the dead process.
    pub fn handle_process_death(
        &mut self,
        reason: RequeueReason,
        exit_code: Option<i32>,
        now_ms: u64,
    ) -> Result<WorkerRequeue, WorkerRuntimeError> {
        self.ensure_live()?;
        let intent = self
            .intent
            .clone()
            .ok_or(WorkerRuntimeError::NoConnection)?;
        self.connection
            .as_mut()
            .ok_or(WorkerRuntimeError::NoConnection)?
            .end(reason.as_str(), exit_code, now_ms)
            .map_err(|error| WorkerRuntimeError::Connection {
                reason: error.to_string(),
            })?;
        self.events.push(WorkerRuntimeEvent::ProcessTerminated {
            reason: reason.as_str().to_owned(),
            exit_code,
        });
        let requeue = WorkerRequeue {
            lease_id: intent.lease_id.clone(),
            failed_attempt_id: intent.attempt_id.clone(),
            reason,
            resume_from_durable_state: true,
            exit_code,
        };
        self.events.push(WorkerRuntimeEvent::Requeued {
            lease_id: intent.lease_id,
            failed_attempt_id: intent.attempt_id,
            reason,
        });
        self.requeue = Some(requeue.clone());
        Ok(requeue)
    }

    fn ensure_live(&self) -> Result<(), WorkerRuntimeError> {
        match &self.connection {
            None => Err(WorkerRuntimeError::NoConnection),
            Some(connection) if connection.state == WorkerConnectionState::Ended => {
                Err(WorkerRuntimeError::AlreadyEnded)
            }
            Some(_) => Ok(()),
        }
    }

    fn ensure_envelope(&self, message: &WorkerMessage) -> Result<(), WorkerRuntimeError> {
        let intent = self
            .intent
            .as_ref()
            .ok_or(WorkerRuntimeError::NoConnection)?;
        if message.lease_id != intent.lease_id {
            return Err(WorkerRuntimeError::EnvelopeMismatch {
                field: "leaseId",
                expected: intent.lease_id.clone(),
                actual: message.lease_id.clone(),
            });
        }
        if message.attempt_id != intent.attempt_id {
            return Err(WorkerRuntimeError::EnvelopeMismatch {
                field: "attemptId",
                expected: intent.attempt_id.clone(),
                actual: message.attempt_id.clone(),
            });
        }
        Ok(())
    }

    fn record_heartbeat(
        &mut self,
        message: &WorkerMessage,
        now_ms: u64,
    ) -> Result<u64, WorkerRuntimeError> {
        let sequence = message
            .payload
            .get("sequence")
            .and_then(|value| value.as_u64())
            .ok_or_else(|| WorkerRuntimeError::InvalidPayload {
                message: "HEARTBEAT",
                reason: "missing sequence".to_owned(),
            })?;
        if sequence <= self.last_heartbeat_sequence {
            return Err(WorkerRuntimeError::StaleHeartbeat {
                sequence,
                last_sequence: self.last_heartbeat_sequence,
            });
        }
        let ack = message
            .payload
            .get("lastAckAppliedSequence")
            .and_then(|value| value.as_u64())
            .unwrap_or(0);
        self.connection
            .as_mut()
            .ok_or(WorkerRuntimeError::NoConnection)?
            .record_heartbeat(now_ms, ack)
            .map_err(|error| WorkerRuntimeError::Connection {
                reason: error.to_string(),
            })?;
        self.last_heartbeat_sequence = sequence;
        self.events.push(WorkerRuntimeEvent::HeartbeatObserved {
            sequence,
            last_ack_applied_sequence: ack,
            at_ms: now_ms,
        });
        Ok(sequence)
    }

    fn enqueue(&mut self, message: &WorkerMessage) -> Result<(), WorkerRuntimeError> {
        match self.pending.push(message.clone()) {
            Ok(LanePush::Queued(lane)) => {
                self.events.push(WorkerRuntimeEvent::MessageQueued {
                    kind: message.kind.as_str(),
                    lane,
                });
                Ok(())
            }
            Ok(LanePush::Dropped(_)) => {
                self.events.push(WorkerRuntimeEvent::BulkMessageDropped {
                    kind: message.kind.as_str(),
                });
                Ok(())
            }
            Err(WorkerIpcError::ControlLaneSaturated { .. }) => {
                Err(WorkerRuntimeError::LaneSaturated {
                    lane: WorkerLane::Control,
                })
            }
            Err(error) => Err(WorkerRuntimeError::InvalidPayload {
                message: message.kind.as_str(),
                reason: error.to_string(),
            }),
        }
    }

    /// Compare one `HELLO` field against the launch intent, closing the pipe
    /// on a mismatch.
    fn ensure_hello_field(
        &mut self,
        field: &'static str,
        expected: &str,
        actual: &str,
        now_ms: u64,
    ) -> Result<(), WorkerRuntimeError> {
        if expected == actual {
            return Ok(());
        }
        let error = WorkerRuntimeError::HandshakeFieldMismatch {
            field,
            expected: expected.to_owned(),
            actual: actual.to_owned(),
        };
        Err(self.reject_handshake(error, now_ms))
    }

    fn reject_handshake(&mut self, error: WorkerRuntimeError, now_ms: u64) -> WorkerRuntimeError {
        if let Some(process) = self.process {
            let _ = self.transport.terminate(process);
        }
        if let Some(connection) = self.connection.as_mut() {
            let _ = connection.end("HANDSHAKE_REJECTED", None, now_ms);
        }
        if let Some(intent) = &self.intent {
            self.events.push(WorkerRuntimeEvent::HandshakeRejected {
                lease_id: intent.lease_id.clone(),
                attempt_id: intent.attempt_id.clone(),
                reason: error.to_string(),
            });
        }
        error
    }
}

fn transport_error(operation: &'static str, error: impl Error) -> WorkerRuntimeError {
    WorkerRuntimeError::Transport {
        operation,
        reason: error.to_string(),
    }
}

/// A fresh per-launch nonce from OS entropy.
///
/// The nonce is not secret: it travels to the worker in the launch token and
/// back in `HELLO`. Only its digest is retained, so nothing reusable is kept.
fn launch_nonce() -> Result<[u8; 16], WorkerRuntimeError> {
    let mut nonce = [0u8; 16];
    getrandom::getrandom(&mut nonce).map_err(|error| {
        WorkerRuntimeError::LaunchNonceUnavailable {
            reason: error.to_string(),
        }
    })?;
    Ok(nonce)
}

/// A stable non-secret fingerprint of the launch binding.
///
/// The token itself is never retained, only this FNV-1a digest of every
/// handshake-bound intent field and the per-launch nonce. The handshake
/// recomputes it from the nonce the worker echoes; an absent nonce hashes no
/// bytes and therefore cannot reproduce a digest that bound one.
fn launch_binding_digest(intent: &WorkerLaunchIntent, nonce: Option<&[u8; 16]>) -> String {
    let limits = limits_label(intent.limits);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for field in [
        &intent.worker_run_id,
        &intent.lease_id,
        &intent.attempt_id,
        &intent.pipe_name,
        &intent.role,
        &intent.execution_profile,
        &intent.model_profile_id,
        &limits,
    ] {
        for byte in field.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    if let Some(nonce) = nonce {
        for byte in nonce {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("fnv1a64:{hash:016x}")
}

/// A stable, comparable rendering of the Job Object limits.
fn limits_label(limits: WorkerLimits) -> String {
    format!(
        "memoryLimitBytes={},activeProcessLimit={}",
        limits.memory_limit_bytes, limits.active_process_limit
    )
}

/// A scripted in-memory [`WorkerTransport`] for tests.
///
/// It simulates a worker process: `spawn` and `terminate` are recorded and
/// observable, `receive` yields a scripted inbox, and `send` records every
/// supervisor message.
#[derive(Debug, Default)]
pub struct FakeTransport {
    spawns: Vec<FakeSpawn>,
    terminations: Vec<WorkerProcessHandle>,
    sent: Vec<SupervisorMessage>,
    inbox: VecDeque<WorkerMessage>,
    opens: u32,
    next_process_id: u32,
    spawn_failure: Option<String>,
    open_failure: Option<String>,
}

/// One recorded fake spawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeSpawn {
    /// The executable identity requested.
    pub executable: WorkerExecutableIdentity,
    /// The launch token delivered on stdin.
    pub launch_token: LaunchToken,
    /// The process identity handed back.
    pub process: WorkerProcessHandle,
}

impl FakeTransport {
    /// Build an empty fake transport.
    pub fn new() -> Self {
        Self::default()
    }

    /// Every recorded spawn, in order.
    pub fn spawns(&self) -> &[FakeSpawn] {
        &self.spawns
    }

    /// Every terminated process, in order.
    pub fn terminations(&self) -> &[WorkerProcessHandle] {
        &self.terminations
    }

    /// Every supervisor message sent, in order.
    pub fn sent(&self) -> &[SupervisorMessage] {
        &self.sent
    }

    /// How many connections were opened.
    pub fn opens(&self) -> u32 {
        self.opens
    }

    /// Script one incoming worker message.
    pub fn push_incoming(&mut self, message: WorkerMessage) {
        self.inbox.push_back(message);
    }

    /// Make the next spawn fail with `reason`.
    pub fn fail_next_spawn(&mut self, reason: impl Into<String>) {
        self.spawn_failure = Some(reason.into());
    }

    /// Make the next connection open fail with `reason`.
    pub fn fail_next_open(&mut self, reason: impl Into<String>) {
        self.open_failure = Some(reason.into());
    }
}

impl WorkerTransport for FakeTransport {
    type Error = std::io::Error;

    fn spawn(
        &mut self,
        executable: &WorkerExecutableIdentity,
        launch_token: &LaunchToken,
    ) -> Result<WorkerProcessHandle, Self::Error> {
        if let Some(reason) = self.spawn_failure.take() {
            return Err(std::io::Error::other(reason));
        }
        self.next_process_id += 1;
        let process = WorkerProcessHandle::from_process_id(1_000 + self.next_process_id);
        self.spawns.push(FakeSpawn {
            executable: executable.clone(),
            launch_token: launch_token.clone(),
            process,
        });
        Ok(process)
    }

    fn open_connection(
        &mut self,
        _process: WorkerProcessHandle,
        _intent: &WorkerLaunchIntent,
    ) -> Result<(), Self::Error> {
        if let Some(reason) = self.open_failure.take() {
            return Err(std::io::Error::other(reason));
        }
        self.opens += 1;
        Ok(())
    }

    fn send(
        &mut self,
        _process: WorkerProcessHandle,
        message: &SupervisorMessage,
    ) -> Result<(), Self::Error> {
        self.sent.push(message.clone());
        Ok(())
    }

    fn receive(
        &mut self,
        _process: WorkerProcessHandle,
    ) -> Result<Option<WorkerMessage>, Self::Error> {
        Ok(self.inbox.pop_front())
    }

    fn terminate(&mut self, process: WorkerProcessHandle) -> Result<(), Self::Error> {
        self.terminations.push(process);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_worker_ipc::{CAPS_VERSION, Hello};

    const NOW: u64 = 1_000;

    fn intent(attempt: &str) -> WorkerLaunchIntent {
        WorkerLaunchIntent {
            worker_run_id: format!("worker-run-{attempt}"),
            lease_id: "lease-1".to_owned(),
            attempt_id: attempt.to_owned(),
            role: "IMPLEMENTATION_WORKER".to_owned(),
            execution_profile: "workspace-write".to_owned(),
            model_profile_id: "profile-a".to_owned(),
            limits: WorkerLimits::default(),
            pipe_name: "nirman-worker-lease-1".to_owned(),
            executable: WorkerExecutableIdentity::new(r"C:\Nirman\NirmanWorker.exe", "0.1.0"),
        }
    }

    /// The launch token the runtime handed its transport, nonce included.
    fn issued_token(runtime: &WorkerRuntime<FakeTransport>) -> LaunchToken {
        runtime
            .transport()
            .spawns()
            .last()
            .expect("a spawned worker")
            .launch_token
            .clone()
    }

    fn hello(runtime: &WorkerRuntime<FakeTransport>) -> WorkerMessage {
        WorkerMessage::hello(&issued_token(runtime)).expect("hello")
    }

    fn hello_with(
        runtime: &WorkerRuntime<FakeTransport>,
        mutate: impl FnOnce(&mut Hello),
    ) -> WorkerMessage {
        let token = issued_token(runtime);
        let mut payload = Hello::from_token(&token);
        mutate(&mut payload);
        WorkerMessage::with_payload(
            WorkerToSupervisorKind::Hello,
            &token.lease_id,
            &token.attempt_id,
            &payload,
        )
        .expect("hello payload")
    }

    /// Spawn a worker, hand it the `HELLO` the closure builds from the issued
    /// token, and assert the handshake is rejected for the expected reason.
    fn reject_handshake(
        build: impl FnOnce(&WorkerRuntime<FakeTransport>) -> WorkerMessage,
        matches_error: fn(&WorkerRuntimeError) -> bool,
    ) {
        let mut runtime = WorkerRuntime::new(FakeTransport::new());
        runtime.spawn(intent("attempt-1"), NOW).expect("spawn");
        let message = build(&runtime);
        let error = runtime
            .handshake(&message, NOW + 1)
            .expect_err("handshake must be rejected");
        assert!(matches_error(&error), "unexpected error: {error}");
        assert!(runtime.is_ended());
        assert_eq!(runtime.transport().terminations().len(), 1);
        assert!(
            runtime
                .events()
                .iter()
                .any(|event| matches!(event, WorkerRuntimeEvent::HandshakeRejected { .. }))
        );
    }

    fn active_runtime(attempt: &str) -> WorkerRuntime<FakeTransport> {
        let mut runtime = WorkerRuntime::new(FakeTransport::new());
        runtime.spawn(intent(attempt), NOW).expect("spawn");
        let message = hello(&runtime);
        runtime.handshake(&message, NOW).expect("handshake");
        runtime
    }

    #[test]
    fn spawn_handshake_heartbeat_lifecycle() {
        let mut runtime = WorkerRuntime::new(FakeTransport::new());
        let spawn = runtime.spawn(intent("attempt-1"), NOW).expect("spawn");
        assert_eq!(spawn.process.process_id(), 1_001);
        assert_eq!(
            runtime.connection_state(),
            Some(WorkerConnectionState::Connecting)
        );
        assert_eq!(runtime.transport().spawns().len(), 1);
        assert_eq!(runtime.transport().opens(), 1);
        let token = &runtime.transport().spawns()[0].launch_token;
        assert_eq!(token.lease_id, "lease-1");
        assert_eq!(token.attempt_id, "attempt-1");
        assert_eq!(token.pipe_path, "nirman-worker-lease-1");

        let message = hello(&runtime);
        let admitted = runtime.handshake(&message, NOW + 10).expect("handshake");
        assert_eq!(admitted.handshake_version, HANDSHAKE_VERSION);
        assert_eq!(admitted.lease_id, "lease-1");
        assert_eq!(admitted.attempt_id, "attempt-1");
        assert_eq!(
            runtime.connection_state(),
            Some(WorkerConnectionState::Active)
        );
        assert_eq!(
            runtime.transport().sent()[0].kind,
            SupervisorToWorkerKind::Welcome
        );

        let heartbeat = WorkerMessage::heartbeat("lease-1", "attempt-1", 1, 4);
        assert_eq!(
            runtime.heartbeat(&heartbeat, NOW + 20).expect("heartbeat"),
            1
        );
        assert_eq!(runtime.last_heartbeat_sequence(), 1);
        assert_eq!(
            runtime
                .connection()
                .expect("connection")
                .last_ack_applied_sequence,
            4
        );
        assert!(runtime.events().iter().any(|event| matches!(
            event,
            WorkerRuntimeEvent::HeartbeatObserved {
                sequence: 1,
                last_ack_applied_sequence: 4,
                ..
            }
        )));

        runtime
            .send(
                &SupervisorMessage::new(SupervisorToWorkerKind::Close),
                NOW + 30,
            )
            .expect("close");
        assert!(runtime.is_ended());
        assert_eq!(runtime.transport().terminations().len(), 1);
        assert!(
            runtime.events().iter().any(|event| matches!(
                event,
                WorkerRuntimeEvent::TerminationSent { kind: "CLOSE" }
            ))
        );
    }

    #[test]
    fn stale_detection_after_the_threshold() {
        let mut runtime = active_runtime("attempt-1");
        assert!(runtime.stale_threshold_ms() == STALE_THRESHOLD_MS);
        assert!(runtime.heartbeat_interval_ms() == HEARTBEAT_INTERVAL_MS);
        assert_eq!(runtime.stale_threshold_ms(), 60_000);
        assert_eq!(runtime.heartbeat_interval_ms(), 10_000);

        assert!(!runtime.check_stale(NOW + STALE_THRESHOLD_MS - 1));
        assert_eq!(
            runtime.connection_state(),
            Some(WorkerConnectionState::Active)
        );
        assert!(runtime.check_stale(NOW + STALE_THRESHOLD_MS));
        assert_eq!(
            runtime.connection_state(),
            Some(WorkerConnectionState::Stale)
        );
        assert!(runtime.events().iter().any(|event| matches!(
            event,
            WorkerRuntimeEvent::StaleDetected { at_ms, .. } if *at_ms == NOW + STALE_THRESHOLD_MS
        )));
        // A stale connection is not ended, and a heartbeat revives it.
        assert!(!runtime.is_ended());
        let revive = WorkerMessage::heartbeat("lease-1", "attempt-1", 1, 0);
        runtime
            .heartbeat(&revive, NOW + STALE_THRESHOLD_MS + 5)
            .expect("revive");
        assert_eq!(
            runtime.connection_state(),
            Some(WorkerConnectionState::Active)
        );
    }

    #[test]
    fn mismatched_handshake_identity_is_rejected() {
        reject_handshake(
            |runtime| WorkerMessage {
                lease_id: "lease-other".to_owned(),
                ..hello(runtime)
            },
            |error| matches!(error, WorkerRuntimeError::HandshakeLeaseMismatch { .. }),
        );
        reject_handshake(
            |runtime| WorkerMessage {
                attempt_id: "attempt-other".to_owned(),
                ..hello(runtime)
            },
            |error| matches!(error, WorkerRuntimeError::HandshakeAttemptMismatch { .. }),
        );
        reject_handshake(
            |runtime| {
                let token = issued_token(runtime);
                WorkerMessage::with_payload(
                    WorkerToSupervisorKind::Hello,
                    &token.lease_id,
                    &token.attempt_id,
                    &Hello {
                        handshake_version: HANDSHAKE_VERSION + 1,
                        ..Hello::from_token(&token)
                    },
                )
                .expect("hello payload")
            },
            |error| matches!(error, WorkerRuntimeError::HandshakeVersionMismatch { .. }),
        );
    }

    #[test]
    fn every_mismatched_hello_field_is_rejected() {
        type FieldCase = (&'static str, fn(&mut Hello));
        let cases: Vec<FieldCase> = vec![
            ("workerId", |hello| {
                hello.worker_id = "worker-other".to_owned();
            }),
            ("role", |hello| hello.role = "OTHER_ROLE".to_owned()),
            ("executionProfile", |hello| {
                hello.execution_profile = "read-only".to_owned();
            }),
            ("modelProfileId", |hello| {
                hello.model_profile_id = "profile-other".to_owned();
            }),
            ("limits", |hello| hello.limits.memory_limit_bytes = 1),
        ];

        for (field, mutate) in cases {
            let mut runtime = WorkerRuntime::new(FakeTransport::new());
            runtime.spawn(intent("attempt-1"), NOW).expect("spawn");
            let message = hello_with(&runtime, mutate);
            let error = runtime
                .handshake(&message, NOW + 1)
                .expect_err("handshake must be rejected");
            match &error {
                WorkerRuntimeError::HandshakeFieldMismatch { field: named, .. } => {
                    assert_eq!(*named, field);
                }
                other => panic!("unexpected error for {field}: {other}"),
            }
            assert!(runtime.is_ended(), "{field} must close the pipe");
            assert_eq!(runtime.transport().terminations().len(), 1, "{field}");
            assert!(
                runtime
                    .events()
                    .iter()
                    .any(|event| matches!(event, WorkerRuntimeEvent::HandshakeRejected { .. }))
            );
        }
    }

    #[test]
    fn mismatched_caps_version_is_rejected_before_admission() {
        let mut runtime = WorkerRuntime::new(FakeTransport::new());
        runtime.spawn(intent("attempt-1"), NOW).expect("spawn");
        let message = hello_with(&runtime, |hello| hello.caps_version = CAPS_VERSION + 1);
        let error = runtime
            .handshake(&message, NOW + 1)
            .expect_err("a caps mismatch is rejected");
        assert_eq!(
            error,
            WorkerRuntimeError::CapsVersionMismatch {
                expected: CAPS_VERSION,
                received: CAPS_VERSION + 1,
            }
        );
        assert!(runtime.is_ended());
        assert_eq!(runtime.transport().terminations().len(), 1);
        // Nothing was admitted, so no WELCOME reached the worker.
        assert!(runtime.transport().sent().is_empty());
        assert!(
            runtime
                .events()
                .iter()
                .any(|event| matches!(event, WorkerRuntimeEvent::HandshakeRejected { .. }))
        );
    }

    #[test]
    fn a_hello_omitting_caps_version_is_rejected() {
        let mut runtime = WorkerRuntime::new(FakeTransport::new());
        runtime.spawn(intent("attempt-1"), NOW).expect("spawn");
        let mut message = hello(&runtime);
        message
            .payload
            .as_object_mut()
            .expect("hello payload object")
            .remove("capsVersion");
        let error = runtime
            .handshake(&message, NOW + 1)
            .expect_err("an omitted capsVersion is rejected");
        // An omitted field deserializes as 0, which is a typed mismatch.
        assert_eq!(
            error,
            WorkerRuntimeError::CapsVersionMismatch {
                expected: CAPS_VERSION,
                received: 0,
            }
        );
        assert!(runtime.is_ended());
    }

    #[test]
    fn the_launch_nonce_is_issued_and_bound_into_the_handshake() {
        let mut runtime = WorkerRuntime::new(FakeTransport::new());
        runtime.spawn(intent("attempt-1"), NOW).expect("spawn");
        let issued = issued_token(&runtime)
            .launch_nonce_bytes()
            .expect("nonce")
            .expect("a launch nonce");
        let message = hello(&runtime);
        runtime.handshake(&message, NOW + 1).expect("handshake");
        assert_eq!(
            runtime.connection().expect("connection").caps_version,
            CAPS_VERSION
        );
        let presented: Hello = serde_json::from_value(message.payload).expect("hello");
        assert_eq!(presented.launch_nonce_bytes().expect("bytes"), Some(issued));
    }

    #[test]
    fn a_foreign_or_absent_launch_nonce_is_rejected() {
        for present in [true, false] {
            let mut runtime = WorkerRuntime::new(FakeTransport::new());
            runtime.spawn(intent("attempt-1"), NOW).expect("spawn");
            let mut foreign = issued_token(&runtime)
                .launch_nonce_bytes()
                .expect("nonce")
                .expect("a launch nonce");
            foreign[0] ^= 0xff;
            let foreign = encode_launch_nonce(&foreign);
            let message = hello_with(&runtime, |hello| {
                hello.launch_nonce = present.then(|| foreign.clone());
            });
            let error = runtime
                .handshake(&message, NOW + 1)
                .expect_err("a nonce mismatch is rejected");
            assert!(
                matches!(error, WorkerRuntimeError::LaunchBindingMismatch { .. }),
                "unexpected error: {error}"
            );
            assert!(runtime.is_ended());
            assert_eq!(runtime.transport().terminations().len(), 1);
        }
    }

    #[test]
    fn a_malformed_launch_nonce_is_a_payload_error() {
        let mut runtime = WorkerRuntime::new(FakeTransport::new());
        runtime.spawn(intent("attempt-1"), NOW).expect("spawn");
        let message = hello_with(&runtime, |hello| {
            hello.launch_nonce = Some("not-a-nonce".to_owned());
        });
        let error = runtime
            .handshake(&message, NOW + 1)
            .expect_err("a malformed nonce is rejected");
        assert!(
            matches!(
                error,
                WorkerRuntimeError::InvalidPayload {
                    message: "HELLO",
                    ..
                }
            ),
            "unexpected error: {error}"
        );
        assert!(runtime.is_ended());
    }

    #[test]
    fn a_hello_missing_a_bound_field_is_rejected() {
        let mut runtime = WorkerRuntime::new(FakeTransport::new());
        runtime.spawn(intent("attempt-1"), NOW).expect("spawn");
        let payload = serde_json::json!({
            "handshakeVersion": HANDSHAKE_VERSION,
            "role": "IMPLEMENTATION_WORKER",
            "executionProfile": "workspace-write",
            "modelProfileId": "profile-a",
            "limits": { "memoryLimitBytes": 2147483648u64, "activeProcessLimit": 1 }
        });
        let message = WorkerMessage::with_payload(
            WorkerToSupervisorKind::Hello,
            "lease-1",
            "attempt-1",
            &payload,
        )
        .expect("hello payload");
        let error = runtime
            .handshake(&message, NOW + 1)
            .expect_err("a HELLO without workerId is rejected");
        assert!(matches!(
            error,
            WorkerRuntimeError::InvalidPayload {
                message: "HELLO",
                ..
            }
        ));
    }

    #[test]
    fn a_second_hello_presentation_is_rejected() {
        let mut runtime = active_runtime("attempt-1");
        let message = hello(&runtime);
        let error = runtime
            .handshake(&message, NOW + 10)
            .expect_err("a replayed token is rejected");
        assert_eq!(
            error,
            WorkerRuntimeError::HandshakeAlreadyConsumed {
                state: WorkerConnectionState::Active,
            }
        );
        assert!(runtime.is_ended());
        assert_eq!(runtime.transport().terminations().len(), 1);
        assert!(
            runtime
                .events()
                .iter()
                .any(|event| matches!(event, WorkerRuntimeEvent::HandshakeRejected { .. }))
        );
    }

    #[test]
    fn a_matching_hello_admits_the_connection() {
        let mut runtime = WorkerRuntime::new(FakeTransport::new());
        runtime.spawn(intent("attempt-1"), NOW).expect("spawn");
        let message = hello(&runtime);
        let admitted = runtime
            .handshake(&message, NOW + 1)
            .expect("matching handshake is admitted");
        assert_eq!(admitted.worker_run_id, "worker-run-attempt-1");
        assert_eq!(admitted.lease_id, "lease-1");
        assert_eq!(admitted.attempt_id, "attempt-1");
        assert_eq!(
            runtime.connection_state(),
            Some(WorkerConnectionState::Active)
        );
        assert_eq!(
            runtime.connection().expect("connection").caps_version,
            CAPS_VERSION
        );
        assert_eq!(
            runtime.transport().sent()[0].kind,
            SupervisorToWorkerKind::Welcome
        );
    }

    #[test]
    fn identical_intents_retain_distinct_launch_digests() {
        let mut runtime = WorkerRuntime::new(FakeTransport::new());
        runtime.spawn(intent("attempt-1"), NOW).expect("spawn");
        let first = runtime
            .connection()
            .expect("connection")
            .launch_token_digest
            .clone();
        runtime
            .terminate("RESET", None, NOW + 1)
            .expect("terminate");
        runtime
            .spawn(intent("attempt-1"), NOW + 2)
            .expect("respawn");
        let second = runtime
            .connection()
            .expect("connection")
            .launch_token_digest
            .clone();
        // The per-launch nonce makes the retained digest unique per attempt,
        // even though no identity differs between the two launches.
        assert_ne!(first, second);
        assert!(first.starts_with("fnv1a64:"));
        assert!(second.starts_with("fnv1a64:"));
    }

    #[test]
    fn duplicate_spawn_for_a_live_lease_is_rejected() {
        let mut runtime = WorkerRuntime::new(FakeTransport::new());
        runtime.spawn(intent("attempt-1"), NOW).expect("spawn");
        let error = runtime
            .spawn(intent("attempt-1"), NOW + 1)
            .expect_err("second spawn must be rejected");
        assert_eq!(
            error,
            WorkerRuntimeError::DuplicateSpawn {
                lease_id: "lease-1".to_owned()
            }
        );
        assert_eq!(runtime.transport().spawns().len(), 1);
    }

    #[test]
    fn forced_death_requeues_and_a_replacement_starts() {
        let mut runtime = active_runtime("attempt-1");
        let requeue = runtime
            .handle_process_death(RequeueReason::ProcessExit, Some(1), NOW + 100)
            .expect("requeue");
        assert_eq!(requeue.lease_id, "lease-1");
        assert_eq!(requeue.failed_attempt_id, "attempt-1");
        assert!(requeue.resume_from_durable_state);
        assert_eq!(requeue.exit_code, Some(1));
        assert!(runtime.is_ended());
        assert_eq!(runtime.requeue(), Some(&requeue));

        // The replacement attempt is a fresh worker, not the dead one.
        runtime
            .spawn(intent("attempt-2"), NOW + 200)
            .expect("replacement spawn");
        assert_eq!(runtime.transport().spawns().len(), 2);
        let message = hello(&runtime);
        runtime
            .handshake(&message, NOW + 210)
            .expect("replacement handshake");
        assert_eq!(
            runtime.connection_state(),
            Some(WorkerConnectionState::Active)
        );
        assert_eq!(runtime.intent().expect("intent").attempt_id, "attempt-2");
    }

    #[test]
    fn control_lane_drains_before_bulk() {
        let mut runtime = active_runtime("attempt-1");
        runtime.transport_mut().push_incoming(WorkerMessage::new(
            WorkerToSupervisorKind::Proposal,
            "lease-1",
            "attempt-1",
        ));
        runtime
            .transport_mut()
            .push_incoming(WorkerMessage::cancel_ack(
                "lease-1",
                "attempt-1",
                Some("corr-1".to_owned()),
            ));
        assert!(
            runtime
                .receive(NOW + 1)
                .expect("receive proposal")
                .is_some()
        );
        assert!(runtime.receive(NOW + 2).expect("receive ack").is_some());
        assert_eq!(runtime.pending().len(WorkerLane::Bulk), 1);
        assert_eq!(runtime.pending().len(WorkerLane::Control), 1);
        assert_eq!(
            runtime.next_pending().expect("control first").kind,
            WorkerToSupervisorKind::CancelAck
        );
        assert_eq!(
            runtime.next_pending().expect("bulk second").kind,
            WorkerToSupervisorKind::Proposal
        );
        assert!(runtime.next_pending().is_none());
    }

    #[test]
    fn messages_after_end_are_rejected() {
        let mut runtime = active_runtime("attempt-1");
        runtime
            .terminate("CLOSE", Some(0), NOW + 10)
            .expect("terminate");
        assert!(runtime.is_ended());

        let heartbeat = WorkerMessage::heartbeat("lease-1", "attempt-1", 1, 0);
        assert_eq!(
            runtime.heartbeat(&heartbeat, NOW + 11),
            Err(WorkerRuntimeError::AlreadyEnded)
        );
        assert_eq!(
            runtime.receive(NOW + 12),
            Err(WorkerRuntimeError::AlreadyEnded)
        );
        assert_eq!(
            runtime.send(
                &SupervisorMessage::new(SupervisorToWorkerKind::Pause),
                NOW + 13
            ),
            Err(WorkerRuntimeError::AlreadyEnded)
        );
        // Terminating an ended connection is an idempotent no-op.
        runtime
            .terminate("CLOSE", Some(0), NOW + 14)
            .expect("idempotent");
        assert_eq!(runtime.transport().terminations().len(), 1);
    }

    #[test]
    fn exit_message_ends_the_connection() {
        let mut runtime = active_runtime("attempt-1");
        runtime.transport_mut().push_incoming(WorkerMessage::exit(
            "lease-1",
            "attempt-1",
            "DONE",
            0,
        ));
        let message = runtime.receive(NOW + 5).expect("receive").expect("exit");
        assert_eq!(message.kind, WorkerToSupervisorKind::Exit);
        assert!(runtime.is_ended());
        assert_eq!(
            runtime.next_pending().expect("exit queued").kind,
            WorkerToSupervisorKind::Exit
        );
    }

    #[test]
    fn envelope_mismatch_is_rejected() {
        let mut runtime = active_runtime("attempt-1");
        runtime.transport_mut().push_incoming(WorkerMessage::new(
            WorkerToSupervisorKind::Proposal,
            "lease-other",
            "attempt-1",
        ));
        let error = runtime.receive(NOW + 1).expect_err("envelope mismatch");
        assert!(matches!(
            error,
            WorkerRuntimeError::EnvelopeMismatch {
                field: "leaseId",
                ..
            }
        ));
    }

    #[test]
    fn heartbeat_sequence_must_advance() {
        let mut runtime = active_runtime("attempt-1");
        let first = WorkerMessage::heartbeat("lease-1", "attempt-1", 2, 0);
        runtime.heartbeat(&first, NOW + 1).expect("first");
        let repeat = WorkerMessage::heartbeat("lease-1", "attempt-1", 2, 0);
        assert_eq!(
            runtime.heartbeat(&repeat, NOW + 2),
            Err(WorkerRuntimeError::StaleHeartbeat {
                sequence: 2,
                last_sequence: 2,
            })
        );
    }

    fn bulk_message(blob_bytes: usize) -> WorkerMessage {
        let mut message =
            WorkerMessage::new(WorkerToSupervisorKind::Proposal, "lease-1", "attempt-1");
        message.payload = serde_json::json!({ "blob": "x".repeat(blob_bytes) });
        message
    }

    #[test]
    fn lane_queues_are_byte_accounted_and_keep_control_priority() {
        let mut queues = LaneQueues::with_limits(100, 25, 1).expect("limits");
        assert_eq!(queues.high_water_bytes(), 100);
        assert_eq!(queues.low_water_bytes(), 25);
        assert_eq!(queues.control_capacity(), 1);

        // Control keeps reserved capacity and is refused, never dropped.
        assert_eq!(
            queues
                .push(WorkerMessage::cancel_ack("lease-1", "attempt-1", None))
                .expect("push"),
            LanePush::Queued(WorkerLane::Control)
        );
        assert!(matches!(
            queues.push(WorkerMessage::cancel_ack("lease-1", "attempt-1", None)),
            Err(WorkerIpcError::ControlLaneSaturated { capacity: 1 })
        ));

        // The bulk lane is bounded by queued bytes, not by message count.
        let big = bulk_message(120);
        let big_len = big.encode().expect("encode").len();
        assert_eq!(
            queues.push(big).expect("push"),
            LanePush::Queued(WorkerLane::Bulk)
        );
        assert_eq!(queues.bulk_bytes(), big_len);
        assert!(queues.is_backpressured());

        // A bulk message offered under backpressure is dropped and counted.
        let dropped = bulk_message(10);
        let dropped_len = dropped.encode().expect("encode").len();
        assert_eq!(
            queues.push(dropped).expect("push"),
            LanePush::Dropped(WorkerLane::Bulk)
        );
        assert_eq!(queues.bulk_dropped(), 1);
        assert_eq!(queues.bulk_dropped_bytes(), dropped_len as u64);
        assert_eq!(queues.total(), 2);

        // Control drains first even while bulk is queued.
        assert_eq!(
            queues.pop().expect("control first").kind,
            WorkerToSupervisorKind::CancelAck
        );
        assert_eq!(
            queues.pop().expect("bulk second").kind,
            WorkerToSupervisorKind::Proposal
        );
        assert!(queues.is_empty());
        assert!(!queues.is_backpressured());
        assert_eq!(queues.discarded_frames(), 0);
    }

    #[test]
    fn byte_backpressure_hysteresis_holds_between_the_marks() {
        let mut queues = LaneQueues::with_limits(1_000, 100, 4).expect("limits");
        let first = bulk_message(10);
        let first_len = first.encode().expect("encode").len();
        let second = bulk_message(500);
        let second_len = second.encode().expect("encode").len();
        let third = bulk_message(500);
        let third_len = third.encode().expect("encode").len();
        for message in [first, second, third] {
            queues.push(message).expect("push");
        }
        assert!(queues.is_backpressured());
        assert_eq!(queues.bulk_bytes(), first_len + second_len + third_len);

        // Draining to well above the low-water mark keeps backpressure on.
        queues.pop().expect("first");
        assert!(queues.bulk_bytes() > queues.low_water_bytes());
        assert!(queues.is_backpressured());

        // Still above the low-water mark: hysteresis holds the pressure.
        queues.pop().expect("second");
        assert!(queues.bulk_bytes() > queues.low_water_bytes());
        assert!(queues.is_backpressured());

        // At or below the low-water mark the pressure is released.
        queues.pop().expect("third");
        assert_eq!(queues.bulk_bytes(), 0);
        assert!(!queues.is_backpressured());
        assert_eq!(
            queues.push(bulk_message(1)).expect("push"),
            LanePush::Queued(WorkerLane::Bulk)
        );
    }

    #[test]
    fn spawn_validates_the_intent_and_transport_failures_are_typed() {
        let mut runtime = WorkerRuntime::new(FakeTransport::new());
        let mut invalid = intent("attempt-1");
        invalid.lease_id = "  ".to_owned();
        assert_eq!(
            runtime.spawn(invalid, NOW),
            Err(WorkerRuntimeError::InvalidLaunchIntent {
                field: "leaseId".to_owned()
            })
        );

        runtime.transport_mut().fail_next_spawn("image missing");
        let error = runtime
            .spawn(intent("attempt-1"), NOW)
            .expect_err("spawn fails");
        assert!(matches!(
            error,
            WorkerRuntimeError::Transport {
                operation: "spawn",
                ..
            }
        ));
        assert!(runtime.connection().is_none());
    }

    #[test]
    fn handshake_requires_a_spawned_worker() {
        let mut runtime = WorkerRuntime::new(FakeTransport::new());
        let message = WorkerMessage::hello(&intent("attempt-1").launch_token()).expect("hello");
        assert_eq!(
            runtime.handshake(&message, NOW),
            Err(WorkerRuntimeError::NoConnection)
        );
        assert_eq!(
            runtime.handle_process_death(RequeueReason::ProcessExit, None, NOW),
            Err(WorkerRuntimeError::NoConnection)
        );
    }

    #[test]
    fn a_failed_connection_open_terminates_the_spawned_worker() {
        let mut runtime = WorkerRuntime::new(FakeTransport::new());
        runtime.transport_mut().fail_next_open("pipe unavailable");
        let error = runtime
            .spawn(intent("attempt-1"), NOW)
            .expect_err("the open fails");
        assert!(matches!(
            error,
            WorkerRuntimeError::Transport {
                operation: "open_connection",
                ..
            }
        ));
        // The process was created, so the attempt cleans it up rather than
        // leaving an unowned worker running (TA §3.5).
        assert_eq!(runtime.transport().spawns().len(), 1);
        let spawned = runtime.transport().spawns()[0].process;
        assert_eq!(runtime.transport().terminations(), &[spawned]);
        assert!(runtime.process().is_none());
        assert!(runtime.connection().is_none());

        // The runtime is unchanged and can launch the next attempt.
        runtime
            .spawn(intent("attempt-1"), NOW + 1)
            .expect("a fresh attempt after cleanup");
        assert_eq!(
            runtime.connection_state(),
            Some(WorkerConnectionState::Connecting)
        );
    }

    #[test]
    fn the_first_hello_over_receive_is_delivered_while_connecting() {
        let mut runtime = WorkerRuntime::new(FakeTransport::new());
        runtime.spawn(intent("attempt-1"), NOW).expect("spawn");
        let message = hello(&runtime);
        runtime.transport_mut().push_incoming(message.clone());
        let received = runtime.receive(NOW + 1).expect("receive").expect("hello");
        assert_eq!(received, message);
        assert_eq!(
            runtime.connection_state(),
            Some(WorkerConnectionState::Connecting)
        );
    }

    #[test]
    fn a_hello_with_a_mismatched_envelope_closes_the_pipe() {
        let mut runtime = WorkerRuntime::new(FakeTransport::new());
        runtime.spawn(intent("attempt-1"), NOW).expect("spawn");
        let mut message = hello(&runtime);
        message.attempt_id = "attempt-other".to_owned();
        runtime.transport_mut().push_incoming(message);
        let error = runtime
            .receive(NOW + 1)
            .expect_err("a mismatched attempt is rejected");
        assert!(matches!(
            error,
            WorkerRuntimeError::EnvelopeMismatch {
                field: "attemptId",
                ..
            }
        ));
        assert!(runtime.is_ended());
        assert_eq!(runtime.transport().terminations().len(), 1);
    }

    #[test]
    fn a_replayed_hello_over_receive_closes_the_pipe() {
        let mut runtime = active_runtime("attempt-1");
        let replay = hello(&runtime);
        runtime.transport_mut().push_incoming(replay);
        let error = runtime
            .receive(NOW + 10)
            .expect_err("a replayed HELLO is rejected");
        assert_eq!(
            error,
            WorkerRuntimeError::HandshakeAlreadyConsumed {
                state: WorkerConnectionState::Active,
            }
        );
        assert!(runtime.is_ended());
        assert_eq!(runtime.transport().terminations().len(), 1);
        assert!(
            runtime
                .events()
                .iter()
                .any(|event| matches!(event, WorkerRuntimeEvent::HandshakeRejected { .. }))
        );
    }
}
