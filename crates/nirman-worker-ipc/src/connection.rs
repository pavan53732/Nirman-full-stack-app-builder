//! The `WorkerConnection` record and its transport lifecycle
//! (`nirman-schemas.md` §2.90; TA §57.11).
//!
//! Timestamps are epoch milliseconds (`u64`) so that state transitions are
//! deterministic and testable without a clock dependency; the schema fixes the
//! field names, not their timestamp encoding.

use serde::{Deserialize, Serialize};

use crate::error::WorkerIpcError;
use crate::kind::{ControlLaneKind, SupervisorToWorkerKind, WorkerToSupervisorKind};

/// The handshake protocol version (TA §57.11).
pub const HANDSHAKE_VERSION: u32 = 1;

/// The capability-declaration version this crate speaks.
pub const CAPS_VERSION: u32 = 1;

/// The heartbeat interval: 10 seconds (TA §57.11).
pub const HEARTBEAT_INTERVAL_MS: u64 = 10_000;

/// The stale threshold: 60 seconds without a heartbeat (TA §57.11).
pub const STALE_THRESHOLD_MS: u64 = 60_000;

/// Validate a peer's capability-declaration version against this build's.
///
/// A mismatched `capsVersion` is a typed protocol rejection: the connection
/// cannot interpret the peer's capability declarations.
pub fn ensure_caps_version(peer_caps_version: u32) -> Result<(), WorkerIpcError> {
    if peer_caps_version == CAPS_VERSION {
        Ok(())
    } else {
        Err(WorkerIpcError::CapsVersionMismatch {
            expected: CAPS_VERSION,
            received: peer_caps_version,
        })
    }
}

/// The transport lifecycle of one `WorkerConnection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WorkerConnectionState {
    /// The pipe is open but the handshake has not been admitted.
    Connecting,
    /// The handshake was admitted and the connection is live.
    Active,
    /// No heartbeat arrived within [`STALE_THRESHOLD_MS`].
    Stale,
    /// The connection is closed and will not be reused.
    Ended,
}

impl WorkerConnectionState {
    /// The canonical wire token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Connecting => "CONNECTING",
            Self::Active => "ACTIVE",
            Self::Stale => "STALE",
            Self::Ended => "ENDED",
        }
    }
}

/// How a broken connection may be re-established.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReconnectPolicy {
    /// The worker can resume from `resumeCursor`.
    Resumable,
    /// A reconnect starts a fresh worker incarnation.
    Fresh,
}

/// The durable record of one worker-to-supervisor connection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerConnection {
    /// Connection identity.
    pub connection_id: String,
    /// The worker run this connection serves.
    pub worker_run_id: String,
    /// The lease the worker holds.
    pub lease_id: String,
    /// The OS process identity of the worker.
    pub worker_process_id: u32,
    /// The per-lease named pipe.
    pub pipe_path: String,
    /// The handshake protocol version.
    pub handshake_version: u32,
    /// The capability-declaration version the worker presented.
    pub caps_version: u32,
    /// A digest of the one-time launch token, never the token itself.
    pub launch_token_digest: String,
    /// The worker-to-supervisor kinds this connection admits.
    pub worker_message_kinds: Vec<WorkerToSupervisorKind>,
    /// The supervisor-to-worker kinds this connection admits.
    pub supervisor_message_kinds: Vec<SupervisorToWorkerKind>,
    /// When the handshake was admitted, epoch milliseconds.
    pub admitted_at: Option<u64>,
    /// The negotiated heartbeat interval.
    pub heartbeat_interval_ms: u64,
    /// The last heartbeat observed, epoch milliseconds.
    pub last_heartbeat_at: Option<u64>,
    /// The transport lifecycle state.
    pub state: WorkerConnectionState,
    /// Why the connection ended.
    pub ended_reason: Option<String>,
    /// The worker process exit code, once known.
    pub exit_code: Option<i32>,
    /// When the pipe was opened, epoch milliseconds.
    pub opened_at: u64,
    /// When the connection closed, epoch milliseconds.
    pub closed_at: Option<u64>,
    /// Whether a broken connection may resume.
    pub reconnect_policy: ReconnectPolicy,
    /// The last durably applied sequence per ordering stream at disconnect.
    pub resume_cursor: Option<String>,
    /// Whether the control lane is reserved capacity, not merely priority.
    pub reserved_control_lane: bool,
    /// The kinds the reserved control lane carries.
    pub control_message_kinds: Vec<ControlLaneKind>,
    /// The highest durable sequence the worker observed applied.
    pub last_ack_applied_sequence: u64,
}

/// The caller-supplied identity of a new connection.
///
/// Grouped so the constructor stays readable; it carries no protocol meaning
/// beyond the `WorkerConnection` fields it fills.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionIdentity {
    /// Connection identity.
    pub connection_id: String,
    /// The worker run this connection serves.
    pub worker_run_id: String,
    /// The lease the worker holds.
    pub lease_id: String,
    /// The OS process identity of the worker.
    pub worker_process_id: u32,
    /// The per-lease named pipe.
    pub pipe_path: String,
    /// A digest of the one-time launch token, never the token itself.
    pub launch_token_digest: String,
    /// Whether a broken connection may resume.
    pub reconnect_policy: ReconnectPolicy,
}

impl ConnectionIdentity {
    /// Build an identity with the resumable reconnect policy.
    pub fn new(
        connection_id: impl Into<String>,
        worker_run_id: impl Into<String>,
        lease_id: impl Into<String>,
        worker_process_id: u32,
        pipe_path: impl Into<String>,
        launch_token_digest: impl Into<String>,
    ) -> Self {
        Self {
            connection_id: connection_id.into(),
            worker_run_id: worker_run_id.into(),
            lease_id: lease_id.into(),
            worker_process_id,
            pipe_path: pipe_path.into(),
            launch_token_digest: launch_token_digest.into(),
            reconnect_policy: ReconnectPolicy::Resumable,
        }
    }
}

impl WorkerConnection {
    /// Start a connection in `CONNECTING`.
    ///
    /// The identity fields are the caller's; every negotiated field starts at
    /// its protocol default and is filled in by [`WorkerConnection::admit`].
    pub fn connecting(identity: ConnectionIdentity, opened_at_ms: u64) -> Self {
        let ConnectionIdentity {
            connection_id,
            worker_run_id,
            lease_id,
            worker_process_id,
            pipe_path,
            launch_token_digest,
            reconnect_policy,
        } = identity;
        Self {
            connection_id,
            worker_run_id,
            lease_id,
            worker_process_id,
            pipe_path,
            handshake_version: HANDSHAKE_VERSION,
            caps_version: CAPS_VERSION,
            launch_token_digest,
            worker_message_kinds: WorkerToSupervisorKind::ALL.to_vec(),
            supervisor_message_kinds: SupervisorToWorkerKind::ALL.to_vec(),
            admitted_at: None,
            heartbeat_interval_ms: HEARTBEAT_INTERVAL_MS,
            last_heartbeat_at: None,
            state: WorkerConnectionState::Connecting,
            ended_reason: None,
            exit_code: None,
            opened_at: opened_at_ms,
            closed_at: None,
            reconnect_policy,
            resume_cursor: None,
            reserved_control_lane: true,
            control_message_kinds: ControlLaneKind::ALL.to_vec(),
            last_ack_applied_sequence: 0,
        }
    }

    /// Validate the capability-declaration version a peer presented.
    pub fn validate_caps_version(&self, peer_caps_version: u32) -> Result<(), WorkerIpcError> {
        ensure_caps_version(peer_caps_version)
    }

    /// Admit a handshake after validating the peer's `capsVersion`.
    ///
    /// A mismatch is rejected before any state transition, so a refused
    /// connection stays `CONNECTING`; on success the negotiated version is
    /// recorded in [`WorkerConnection::caps_version`].
    pub fn admit_with_caps(
        &mut self,
        now_ms: u64,
        peer_caps_version: u32,
    ) -> Result<(), WorkerIpcError> {
        self.validate_caps_version(peer_caps_version)?;
        self.admit(now_ms)?;
        self.caps_version = peer_caps_version;
        Ok(())
    }

    /// Admit the handshake: `CONNECTING` becomes `ACTIVE`.
    pub fn admit(&mut self, now_ms: u64) -> Result<(), WorkerIpcError> {
        if self.state != WorkerConnectionState::Connecting {
            return Err(WorkerIpcError::InvalidConnectionTransition {
                from: self.state,
                to: WorkerConnectionState::Active,
            });
        }
        self.state = WorkerConnectionState::Active;
        self.admitted_at = Some(now_ms);
        self.last_heartbeat_at = Some(now_ms);
        Ok(())
    }

    /// Record a heartbeat, returning a `STALE` connection to `ACTIVE`.
    pub fn record_heartbeat(
        &mut self,
        now_ms: u64,
        last_ack_applied_sequence: u64,
    ) -> Result<(), WorkerIpcError> {
        match self.state {
            WorkerConnectionState::Active | WorkerConnectionState::Stale => {}
            from => {
                return Err(WorkerIpcError::InvalidConnectionTransition {
                    from,
                    to: WorkerConnectionState::Active,
                });
            }
        }
        self.state = WorkerConnectionState::Active;
        self.last_heartbeat_at = Some(now_ms);
        self.last_ack_applied_sequence = self
            .last_ack_applied_sequence
            .max(last_ack_applied_sequence);
        Ok(())
    }

    /// Mark an overdue `ACTIVE` connection `STALE`.
    ///
    /// Returns whether the state changed. A connection that is not active is
    /// left untouched.
    pub fn mark_stale(&mut self, now_ms: u64) -> bool {
        if self.state != WorkerConnectionState::Active {
            return false;
        }
        let overdue = self
            .last_heartbeat_at
            .is_some_and(|last| now_ms.saturating_sub(last) >= STALE_THRESHOLD_MS);
        if overdue {
            self.state = WorkerConnectionState::Stale;
        }
        overdue
    }

    /// Whether the heartbeat is overdue at `now_ms`.
    pub fn heartbeat_overdue(&self, now_ms: u64) -> bool {
        self.last_heartbeat_at
            .is_none_or(|last| now_ms.saturating_sub(last) >= STALE_THRESHOLD_MS)
    }

    /// End the connection, recording why and the worker exit code.
    pub fn end(
        &mut self,
        reason: impl Into<String>,
        exit_code: Option<i32>,
        now_ms: u64,
    ) -> Result<(), WorkerIpcError> {
        if self.state == WorkerConnectionState::Ended {
            return Err(WorkerIpcError::InvalidConnectionTransition {
                from: WorkerConnectionState::Ended,
                to: WorkerConnectionState::Ended,
            });
        }
        self.state = WorkerConnectionState::Ended;
        self.ended_reason = Some(reason.into());
        self.exit_code = exit_code;
        self.closed_at = Some(now_ms);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connection(now: u64) -> WorkerConnection {
        WorkerConnection::connecting(
            ConnectionIdentity::new(
                "connection-1",
                "worker-run-1",
                "lease-1",
                4242,
                r"\\.\pipe\lease-1",
                "digest-abc",
            ),
            now,
        )
    }

    #[test]
    fn defaults_match_the_protocol_constants() {
        let conn = connection(1_000);
        assert_eq!(conn.state, WorkerConnectionState::Connecting);
        assert_eq!(conn.handshake_version, 1);
        assert_eq!(conn.heartbeat_interval_ms, 10_000);
        assert_eq!(conn.worker_message_kinds.len(), 9);
        assert_eq!(conn.supervisor_message_kinds.len(), 15);
        assert_eq!(conn.control_message_kinds.len(), 11);
        assert!(conn.reserved_control_lane);
        assert_eq!(conn.reconnect_policy, ReconnectPolicy::Resumable);
        assert_eq!(conn.last_ack_applied_sequence, 0);
        assert_eq!(conn.opened_at, 1_000);
        assert_eq!(conn.admitted_at, None);
        assert_eq!(conn.closed_at, None);
    }

    #[test]
    fn lifecycle_transitions_connecting_active_stale_active_ended() {
        let mut conn = connection(1_000);
        conn.admit(1_100).expect("admit");
        assert_eq!(conn.state, WorkerConnectionState::Active);
        assert_eq!(conn.admitted_at, Some(1_100));
        assert_eq!(conn.last_heartbeat_at, Some(1_100));

        assert!(!conn.mark_stale(1_100 + STALE_THRESHOLD_MS - 1));
        assert_eq!(conn.state, WorkerConnectionState::Active);
        assert!(conn.mark_stale(1_100 + STALE_THRESHOLD_MS));
        assert_eq!(conn.state, WorkerConnectionState::Stale);

        conn.record_heartbeat(1_200 + STALE_THRESHOLD_MS, 7)
            .expect("heartbeat revives");
        assert_eq!(conn.state, WorkerConnectionState::Active);
        assert_eq!(conn.last_ack_applied_sequence, 7);

        conn.end("CLOSE", Some(0), 9_000).expect("end");
        assert_eq!(conn.state, WorkerConnectionState::Ended);
        assert_eq!(conn.ended_reason.as_deref(), Some("CLOSE"));
        assert_eq!(conn.exit_code, Some(0));
        assert_eq!(conn.closed_at, Some(9_000));
    }

    #[test]
    fn ack_sequence_never_regresses() {
        let mut conn = connection(0);
        conn.admit(0).expect("admit");
        conn.record_heartbeat(10, 9).expect("heartbeat");
        conn.record_heartbeat(20, 4).expect("heartbeat");
        assert_eq!(conn.last_ack_applied_sequence, 9);
    }

    #[test]
    fn invalid_transitions_are_typed() {
        let mut conn = connection(0);
        assert!(matches!(
            conn.record_heartbeat(1, 0),
            Err(WorkerIpcError::InvalidConnectionTransition {
                from: WorkerConnectionState::Connecting,
                to: WorkerConnectionState::Active,
            })
        ));
        conn.admit(0).expect("admit");
        assert!(matches!(
            conn.admit(1),
            Err(WorkerIpcError::InvalidConnectionTransition { .. })
        ));
        conn.end("CLOSE", Some(0), 2).expect("end");
        assert!(matches!(
            conn.end("CLOSE", Some(0), 3),
            Err(WorkerIpcError::InvalidConnectionTransition {
                from: WorkerConnectionState::Ended,
                ..
            })
        ));
    }

    #[test]
    fn stale_is_not_applied_to_an_inactive_connection() {
        let mut conn = connection(0);
        assert!(!conn.mark_stale(STALE_THRESHOLD_MS * 10));
        assert_eq!(conn.state, WorkerConnectionState::Connecting);
    }

    #[test]
    fn caps_version_defaults_to_the_protocol_version() {
        let conn = connection(0);
        assert_eq!(conn.caps_version, CAPS_VERSION);
        assert!(conn.validate_caps_version(CAPS_VERSION).is_ok());
        assert!(ensure_caps_version(CAPS_VERSION).is_ok());
    }

    #[test]
    fn mismatched_caps_version_is_a_typed_rejection() {
        let conn = connection(0);
        assert!(matches!(
            conn.validate_caps_version(CAPS_VERSION + 1),
            Err(WorkerIpcError::CapsVersionMismatch {
                expected: CAPS_VERSION,
                received,
            }) if received == CAPS_VERSION + 1
        ));
        assert!(matches!(
            ensure_caps_version(0),
            Err(WorkerIpcError::CapsVersionMismatch { received: 0, .. })
        ));
    }

    #[test]
    fn a_caps_mismatch_is_rejected_before_admission() {
        let mut conn = connection(0);
        assert!(conn.admit_with_caps(10, CAPS_VERSION + 1).is_err());
        assert_eq!(conn.state, WorkerConnectionState::Connecting);
        assert_eq!(conn.admitted_at, None);
        assert_eq!(conn.caps_version, CAPS_VERSION);

        conn.admit_with_caps(10, CAPS_VERSION).expect("admit");
        assert_eq!(conn.state, WorkerConnectionState::Active);
        assert_eq!(conn.admitted_at, Some(10));
        assert_eq!(conn.caps_version, CAPS_VERSION);
    }

    #[test]
    fn record_serializes_with_camel_case_fields() {
        let conn = connection(5);
        let value = serde_json::to_value(&conn).expect("json");
        assert!(value.get("connectionId").is_some());
        assert!(value.get("lastAckAppliedSequence").is_some());
        assert!(value.get("reservedControlLane").is_some());
        assert!(value.get("controlMessageKinds").is_some());
        assert_eq!(value["state"], serde_json::json!("CONNECTING"));
        assert_eq!(value["reconnectPolicy"], serde_json::json!("RESUMABLE"));
        let back: WorkerConnection = serde_json::from_value(value).expect("round trip");
        assert_eq!(back, conn);
    }
}
