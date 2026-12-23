//! Multi-worker coordination records: atomic task claims and dependency edges
//! (TA §6.3, milestone M8).
//!
//! Claims live in the SQLite execution ledger (ADR-110), so the atomic claim is
//! a single ledger transaction: exactly one worker can hold a task at a time.
//! A claim never changes the task-execution state; it only reserves a `QUEUED`
//! task whose dependencies are complete, so the canonical lifecycle machine
//! (TA §5.1) stays the only owner of task state.

use serde::{Deserialize, Serialize};

/// A durable claim on a queued task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskClaim {
    /// Claimed task.
    pub task_id: String,
    /// Owning project.
    pub project_id: String,
    /// Worker holding the claim.
    pub worker_id: String,
    /// Unique claim identity, minted once per successful claim.
    pub claim_token: String,
    /// Monotonic per-task lease epoch; a higher epoch fences a lower one.
    pub lease_epoch: u64,
    /// Claim time, epoch seconds.
    pub claimed_at: u64,
}

/// A dependency edge: `task_id` may not be claimed until
/// `depends_on_task_id` is `COMPLETED`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DependencyEdge {
    /// Owning project.
    pub project_id: String,
    /// Dependent task.
    pub task_id: String,
    /// Task that must complete first.
    pub depends_on_task_id: String,
}
