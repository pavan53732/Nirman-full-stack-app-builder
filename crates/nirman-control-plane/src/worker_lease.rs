//! Durable worker launch intents, leases, and process records
//! (TA §27.3–§27.4; `WorkerLease` SCHEMAS §2.116).
//!
//! The scheduler persists a launch intent before any worker process exists, so
//! a supervisor restart between the database commit and the spawn cannot launch
//! a second worker for the same attempt (TA §27.3). Every attempt carries a
//! monotonically increasing `lease_epoch`; a later epoch fences an earlier one,
//! so a stale process can never heartbeat, record a terminal outcome, or touch
//! its old attempt once the lease has been reclaimed.
//!
//! These are records and their canonical tokens only. The ledger operations
//! that write them live in [`crate::ledger`], and no record here grants
//! authority: a lease is a reservation of a worker slot, not a permission.

use serde::{Deserialize, Serialize};

/// The worker process states of TA §5.2.
///
/// The tokens are the canonical ones of the worker lifecycle table; the
/// internal 13-state reasoning loop of a worker (TA §71.4) is a different
/// machine and is not represented here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WorkerState {
    /// Lease granted and launch intent committed; no process yet.
    Created,
    /// `NirmanWorker.exe` spawned; awaiting the handshake.
    Starting,
    /// Handshake admitted and the connection is live.
    Active,
    /// A tool call is submitted to the `ToolBroker`.
    WaitingTool,
    /// Policy requires an interactive approval.
    WaitingApproval,
    /// A cross-worker dependency is pending.
    WaitingDependency,
    /// Paused by user directive or resource backpressure.
    Paused,
    /// The worker returned its final valid result.
    Completed,
    /// The process crashed, errored, or breached its limits.
    Failed,
    /// The heartbeat went stale past the threshold and the process was terminated.
    TimedOut,
    /// The cancellation directive was propagated.
    Cancelled,
}

impl WorkerState {
    /// Every state, in TA §5.2 order.
    pub const ALL: [Self; 11] = [
        Self::Created,
        Self::Starting,
        Self::Active,
        Self::WaitingTool,
        Self::WaitingApproval,
        Self::WaitingDependency,
        Self::Paused,
        Self::Completed,
        Self::Failed,
        Self::TimedOut,
        Self::Cancelled,
    ];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Created => "CREATED",
            Self::Starting => "STARTING",
            Self::Active => "ACTIVE",
            Self::WaitingTool => "WAITING_TOOL",
            Self::WaitingApproval => "WAITING_APPROVAL",
            Self::WaitingDependency => "WAITING_DEPENDENCY",
            Self::Paused => "PAUSED",
            Self::Completed => "COMPLETED",
            Self::Failed => "FAILED",
            Self::TimedOut => "TIMED_OUT",
            Self::Cancelled => "CANCELLED",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == token)
    }

    /// True for the four states a worker attempt never leaves.
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::TimedOut | Self::Cancelled
        )
    }

    /// True while a live process may still send heartbeats.
    pub fn can_heartbeat(self) -> bool {
        matches!(
            self,
            Self::Starting
                | Self::Active
                | Self::WaitingTool
                | Self::WaitingApproval
                | Self::WaitingDependency
                | Self::Paused
        )
    }
}

/// `WorkerAssignment.status` (SCHEMAS §1.61).
///
/// A lease row carries the assignment status of its attempt so that a
/// completed, failed, or released lease frees the task for the next attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkerAssignmentStatus {
    /// Created by the scheduler, not yet claimed by the worker.
    Assigned,
    /// Claimed by the worker and started on its lease.
    Active,
    /// Terminal: the worker completed.
    Completed,
    /// Terminal: the worker failed or timed out.
    Failed,
    /// The lease was returned without worker terminality: cancellation,
    /// scale-down, pre-start revocation, or a reclaim after expiry.
    Released,
}

impl WorkerAssignmentStatus {
    /// Every status.
    pub const ALL: [Self; 5] = [
        Self::Assigned,
        Self::Active,
        Self::Completed,
        Self::Failed,
        Self::Released,
    ];

    /// The canonical token of SCHEMAS §1.61.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Assigned => "assigned",
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Released => "released",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|status| status.as_str() == token)
    }

    /// True while the lease still reserves the task.
    pub fn is_live(self) -> bool {
        matches!(self, Self::Assigned | Self::Active)
    }
}

/// The durable launch intent of one worker attempt (TA §27.3).
///
/// The ledger mints the attempt, the lease identity, and the fencing epoch from
/// it; the caller supplies only what the kernel's `WorkerLaunchIntent` binds.
/// It carries no secret: the one-time launch token is derived from the committed
/// record and delivered on the worker's standard input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerLaunchIntentRecord {
    /// The worker run identity (`WorkerLease.workerId`).
    pub worker_run_id: String,
    /// The task the worker executes.
    pub task_id: String,
    /// The task-graph node, when the work is graph-scoped.
    pub node_id: String,
    /// The workspace the worker is confined to.
    pub workspace: String,
    /// The worker role.
    pub role: String,
    /// The declared execution profile.
    pub execution_profile: String,
    /// The model profile the supervisor resolves for this worker.
    pub model_profile_id: String,
    /// The per-lease pipe name.
    pub pipe_name: String,
    /// The `NirmanWorker.exe` image path.
    pub executable_path: String,
    /// The application version the image belongs to.
    pub executable_version: String,
    /// How long the lease lasts from its start, in seconds.
    pub lease_duration_seconds: u64,
    /// The resource snapshot the lease is granted under, when one is known.
    pub resource_snapshot: Option<serde_json::Value>,
}

/// A durable worker run: one launch intent and the state of its attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerRunRecord {
    /// The worker run identity (`WorkerLease.workerId`).
    pub worker_run_id: String,
    /// The lease the run executes under.
    pub lease_id: String,
    /// Owning project.
    pub project_id: String,
    /// The task the worker executes.
    pub task_id: String,
    /// The task-graph node.
    pub node_id: String,
    /// The workspace the worker is confined to.
    pub workspace: String,
    /// The worker role.
    pub role: String,
    /// The execution profile.
    pub execution_profile: String,
    /// The resolved model profile.
    pub model_profile_id: String,
    /// The per-lease pipe name.
    pub pipe_name: String,
    /// The executable image path.
    pub executable_path: String,
    /// The executable version.
    pub executable_version: String,
    /// Monotonic per-task attempt counter (`WorkerAssignment.attemptId`).
    pub attempt_id: u64,
    /// The fencing epoch of this attempt.
    pub lease_epoch: u64,
    /// Current worker state (TA §5.2).
    pub state: WorkerState,
    /// Creation time, epoch seconds.
    pub created_at: u64,
    /// Last update time, epoch seconds.
    pub updated_at: u64,
}

/// `WorkerLease` (SCHEMAS §2.116) as the ledger stores it, plus the identity and
/// fencing fields the projection leaves to the runtime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerLease {
    /// Lease identity.
    pub lease_id: String,
    /// The worker run the lease belongs to (`workerId`).
    ///
    /// The Rust field keeps the ledger's `worker_run_id` spelling; the
    /// serialized record uses the canonical schema field name of
    /// SCHEMAS §2.116.
    #[serde(rename = "workerId")]
    pub worker_run_id: String,
    /// Owning project.
    pub project_id: String,
    /// The task the lease reserves.
    pub task_id: String,
    /// The task-graph node.
    pub node_id: String,
    /// The workspace the worker is confined to.
    pub workspace: String,
    /// The OS process the lease was granted to, once spawned.
    pub process_id: Option<u32>,
    /// Monotonic per-task attempt counter (`WorkerAssignment.attemptId`).
    pub attempt_id: u64,
    /// Fencing epoch: a higher epoch voids every lower one.
    pub lease_epoch: u64,
    /// Lease start, epoch seconds.
    pub lease_start: u64,
    /// Lease expiry, epoch seconds.
    pub lease_expiry: u64,
    /// The last persisted heartbeat sequence.
    pub heartbeat_sequence: u64,
    /// The resource snapshot the lease was granted under.
    pub resource_snapshot: Option<serde_json::Value>,
    /// The propagated cancellation state, when cancellation was requested.
    pub cancellation_state: Option<String>,
    /// The assignment status of the attempt (SCHEMAS §1.61).
    pub assignment_status: WorkerAssignmentStatus,
    /// The epoch that fenced this lease when it was reclaimed.
    pub reclaimed_by_epoch: Option<u64>,
    /// Last update time, epoch seconds.
    pub updated_at: u64,
}

/// The durable process identity of one worker attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerProcessRecord {
    /// The worker run identity.
    pub worker_run_id: String,
    /// The lease the process executes under.
    pub lease_id: String,
    /// The attempt.
    pub attempt_id: u64,
    /// The fencing epoch of the attempt.
    pub lease_epoch: u64,
    /// The OS process identifier.
    pub process_id: u32,
    /// Spawn time, epoch seconds.
    pub started_at: u64,
    /// Exit time, epoch seconds; absent while the process may still be alive.
    pub ended_at: Option<u64>,
    /// The terminal worker state, once recorded.
    pub outcome: Option<WorkerState>,
    /// The process exit code, when the OS reported one.
    pub exit_code: Option<i32>,
}

/// What a lease reclaim produced: the fenced lease, and the attempt and epoch
/// the requeued work is minted from (TA §27.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerLeaseReclaim {
    /// The lease as it stood when it was reclaimed.
    pub lease: WorkerLease,
    /// The worker state the interrupted attempt was recorded in.
    pub interrupted_state: WorkerState,
    /// The attempt the requeued work is minted with.
    pub next_attempt_id: u64,
    /// The fencing epoch that voids the reclaimed attempt.
    pub fenced_lease_epoch: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lease() -> WorkerLease {
        WorkerLease {
            lease_id: "lease-1".to_owned(),
            worker_run_id: "run-1".to_owned(),
            project_id: "p".to_owned(),
            task_id: "t".to_owned(),
            node_id: "n".to_owned(),
            workspace: "C:/workspace".to_owned(),
            process_id: Some(4242),
            attempt_id: 1,
            lease_epoch: 1,
            lease_start: 1_000,
            lease_expiry: 1_060,
            heartbeat_sequence: 0,
            resource_snapshot: Some(serde_json::json!({ "memoryBytes": 1024 })),
            cancellation_state: None,
            assignment_status: WorkerAssignmentStatus::Assigned,
            reclaimed_by_epoch: None,
            updated_at: 1_000,
        }
    }

    #[test]
    fn the_worker_lease_uses_the_canonical_schema_field_names() {
        let lease = lease();
        let value = serde_json::to_value(&lease).expect("serialize");
        assert_eq!(value["workerId"], "run-1");
        assert!(
            value.get("workerRunId").is_none(),
            "SCHEMAS §2.116 names the field workerId"
        );
        for field in [
            "taskId",
            "nodeId",
            "workspace",
            "processId",
            "attemptId",
            "leaseStart",
            "leaseExpiry",
            "heartbeatSequence",
            "resourceSnapshot",
            "cancellationState",
        ] {
            assert!(value.get(field).is_some(), "{field} is missing");
        }
        let round_trip: WorkerLease =
            serde_json::from_value(value).expect("deserialize the canonical form");
        assert_eq!(round_trip, lease);
    }

    #[test]
    fn worker_states_partition_into_terminal_and_heartbeating() {
        for state in WorkerState::ALL {
            assert!(
                !(state.is_terminal() && state.can_heartbeat()),
                "{state:?} cannot be both terminal and live"
            );
            if state != WorkerState::Created {
                assert!(
                    state.is_terminal() || state.can_heartbeat(),
                    "{state:?} is neither terminal nor live"
                );
            }
        }
        for state in WorkerState::ALL {
            assert_eq!(WorkerState::parse(state.as_str()), Some(state));
        }
        for status in WorkerAssignmentStatus::ALL {
            assert_eq!(WorkerAssignmentStatus::parse(status.as_str()), Some(status));
            assert_eq!(
                status.is_live(),
                matches!(
                    status,
                    WorkerAssignmentStatus::Assigned | WorkerAssignmentStatus::Active
                )
            );
        }
    }
}
