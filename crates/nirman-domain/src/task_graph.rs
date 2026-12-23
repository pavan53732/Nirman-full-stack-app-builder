//! The durable task graph of M18 (build spec §80.5.4; schemas §1.58–§1.61).
//!
//! `TaskGraph`, `TaskPhase`, `TaskNode`, and `WorkerAssignment` are the
//! canonical records of the task execution tree. They are field lists: the
//! scheduler and `LifecycleAuthority` own scheduling, admission, and
//! transitions. Join semantics, revisions, and fencing fields are binding
//! coordination inputs, never worker-settable state.

use serde::{Deserialize, Serialize};

token_enum! {
    /// Graph-level dependency mode of `TaskGraph.dependencySemantics`.
    pub enum DependencyMode {
        /// Every incoming dependency must satisfy.
        All => "ALL",
        /// One incoming dependency must satisfy.
        Any => "ANY",
        /// `quorumCount` incoming dependencies must satisfy.
        Quorum => "QUORUM",
    }
}

token_enum! {
    /// Graph-level failure policy of `TaskGraph.dependencySemantics`.
    pub enum FailurePolicy {
        /// An unsatisfied dependency blocks the dependent phase.
        Hard => "HARD",
        /// A failure is recorded without being inherently blocking.
        Soft => "SOFT",
        /// A failure never blocks the dependent phase.
        Independent => "INDEPENDENT",
    }
}

token_enum! {
    /// `TaskPhase.status` (schema §1.59).
    pub enum TaskPhaseStatus {
        /// Not yet admitted.
        Pending => "pending",
        /// Currently executing.
        Active => "active",
        /// Finished successfully.
        Completed => "completed",
        /// Finished unsuccessfully.
        Failed => "failed",
        /// Cannot proceed.
        Blocked => "blocked",
    }
}

token_enum! {
    /// `TaskNode.kind` (schema §1.60): the ten named element kinds of the
    /// durable graph collapse onto these eight node kinds.
    pub enum TaskNodeKind {
        /// Root goal.
        Goal => "goal",
        /// Extracted requirement.
        Requirement => "requirement",
        /// Implementation phase or worker task.
        WorkerTask => "worker_task",
        /// Validation node.
        Validation => "validation",
        /// Checkpoint node.
        Checkpoint => "checkpoint",
        /// Approval node.
        Approval => "approval",
        /// Recovery attempt node.
        RecoveryAttempt => "recovery_attempt",
        /// Final evidence node.
        Evidence => "evidence",
    }
}

token_enum! {
    /// `TaskNode.status` (schema §1.60).
    pub enum TaskNodeStatus {
        /// Not yet eligible.
        Pending => "pending",
        /// Eligible to run.
        Ready => "ready",
        /// Running on a worker.
        Running => "running",
        /// Waiting for an approval decision.
        WaitingApproval => "waiting_approval",
        /// Waiting for a physical resource.
        WaitingResource => "waiting_resource",
        /// Finished successfully.
        Completed => "completed",
        /// Finished unsuccessfully.
        Failed => "failed",
        /// Cannot proceed.
        Blocked => "blocked",
        /// Deliberately not run.
        Skipped => "skipped",
        /// Cancelled.
        Cancelled => "cancelled",
    }
}

token_enum! {
    /// Node-level join policy (`TaskNode.joinPolicy`, `JoinBarrierState`).
    pub enum JoinPolicy {
        /// Every dependency must complete.
        All => "ALL",
        /// One dependency must complete.
        Any => "ANY",
        /// A quorum of dependencies must complete.
        Quorum => "QUORUM",
        /// Completion is not required.
        Optional => "OPTIONAL",
    }
}

token_enum! {
    /// `TaskNode.dependencyFailurePolicy` (schema §1.60).
    pub enum DependencyFailurePolicy {
        /// A dependency failure fails the node.
        Propagate => "PROPAGATE",
        /// A dependency failure is isolated from the node.
        Isolate => "ISOLATE",
        /// A dependency failure escalates the node.
        Escalate => "ESCALATE",
    }
}

token_enum! {
    /// `TaskNode.staleOutcomePolicy` (schema §1.60).
    pub enum StaleOutcomePolicy {
        /// A stale outcome is rejected.
        Reject => "REJECT",
        /// A stale outcome is revalidated before use.
        Revalidate => "REVALIDATE",
    }
}

token_enum! {
    /// `WorkerAssignment.status` (schema §1.61).
    pub enum WorkerAssignmentStatus {
        /// Created, not yet claimed.
        Assigned => "assigned",
        /// Claimed on a lease.
        Active => "active",
        /// Finished successfully; terminal and immutable.
        Completed => "completed",
        /// Finished unsuccessfully; terminal and immutable.
        Failed => "failed",
        /// Lease returned without worker terminality.
        Released => "released",
    }
}

token_enum! {
    /// `WorkerAssignment.assignmentValidity` (schema §1.61).
    pub enum AssignmentValidity {
        /// The assignment is valid.
        Current => "CURRENT",
        /// A premise invalidation or revision change invalidated it.
        Invalidated => "INVALIDATED",
        /// It may continue only after revalidation.
        RevalidationRequired => "REVALIDATION_REQUIRED",
    }
}

/// One graph dependency edge (`TaskGraph.dependencies`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskGraphDependency {
    /// `fromPhase` field of the canonical record.
    pub from_phase: String,
    /// `toPhase` field of the canonical record.
    pub to_phase: String,
}

/// One per-dependent-phase semantics entry (`TaskGraph.dependencySemantics`,
/// glossary identity `DependencySemantics`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DependencySemantics {
    /// `toPhase` field of the canonical record; the entry is keyed by it.
    pub to_phase: String,
    /// `dependencyMode` field of the canonical record.
    pub dependency_mode: DependencyMode,
    /// `quorumCount` field of the canonical record; required for `QUORUM`.
    pub quorum_count: Option<u32>,
    /// `failurePolicy` field of the canonical record.
    pub failure_policy: FailurePolicy,
}

/// The durable task graph (schema §1.58; BS §80.5.4).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskGraph {
    /// `graphId` field of the canonical record.
    pub graph_id: String,
    /// `projectId` field of the canonical record.
    pub project_id: String,
    /// `sessionId` field of the canonical record.
    pub session_id: String,
    /// `goalContractId` field of the canonical record.
    pub goal_contract_id: String,
    /// `revision` field of the canonical record: the graph-wide snapshot
    /// revision, distinct from an individual task-contract revision.
    pub revision: String,
    /// `phases` field of the canonical record.
    pub phases: Vec<TaskPhase>,
    /// `dependencies` field of the canonical record.
    pub dependencies: Vec<TaskGraphDependency>,
    /// `workers` field of the canonical record.
    pub workers: Vec<WorkerAssignment>,
    /// `completionConditions` field of the canonical record.
    pub completion_conditions: Vec<String>,
    /// `lastValidatedCheckpoint` field of the canonical record.
    pub last_validated_checkpoint: Option<String>,
    /// `completionEvaluation` field of the canonical record.
    pub completion_evaluation: Option<String>,
    /// `createdAt` field of the canonical record.
    pub created_at: String,
    /// `updatedAt` field of the canonical record.
    pub updated_at: String,
    /// `lockedAt` field of the canonical record.
    pub locked_at: String,
    /// `lockedBy` field of the canonical record.
    pub locked_by: String,
    /// `dependencySemantics` field of the canonical record.
    pub dependency_semantics: Vec<DependencySemantics>,
    /// `cancellationPolicy` field of the canonical record.
    pub cancellation_policy: String,
    /// `planRevision` field of the canonical record.
    pub plan_revision: String,
    /// `graphFence` field of the canonical record.
    pub graph_fence: String,
}

impl TaskGraph {
    /// Exactly one semantics entry applies to each dependent phase with
    /// incoming graph dependencies (BS §80.5.4).
    pub fn semantics_for(&self, phase_id: &str) -> Option<&DependencySemantics> {
        self.dependency_semantics
            .iter()
            .find(|entry| entry.to_phase == phase_id)
    }
}

/// One phase of the task graph (schema §1.59).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskPhase {
    /// `phaseId` field of the canonical record.
    pub phase_id: String,
    /// `name` field of the canonical record.
    pub name: String,
    /// `description` field of the canonical record.
    pub description: String,
    /// `order` field of the canonical record.
    pub order: u32,
    /// `status` field of the canonical record.
    pub status: TaskPhaseStatus,
    /// `tasks` field of the canonical record.
    pub tasks: Vec<TaskNode>,
    /// `entryCriteria` field of the canonical record.
    pub entry_criteria: Vec<String>,
    /// `exitCriteria` field of the canonical record.
    pub exit_criteria: Vec<String>,
}

/// One node of the execution tree (schema §1.60).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskNode {
    /// `taskId` field of the canonical record.
    pub task_id: String,
    /// `phaseId` field of the canonical record.
    pub phase_id: String,
    /// `kind` field of the canonical record.
    pub kind: TaskNodeKind,
    /// `name` field of the canonical record.
    pub name: String,
    /// `description` field of the canonical record.
    pub description: String,
    /// `role` field of the canonical record: a worker role.
    pub role: String,
    /// `status` field of the canonical record.
    pub status: TaskNodeStatus,
    /// `dependencies` field of the canonical record: task IDs.
    pub dependencies: Vec<String>,
    /// `inputRefs` field of the canonical record.
    pub input_refs: Vec<String>,
    /// `outputRefs` field of the canonical record.
    pub output_refs: Vec<String>,
    /// `validationPlan` field of the canonical record.
    pub validation_plan: Option<String>,
    /// `attemptCount` field of the canonical record.
    pub attempt_count: u32,
    /// `maxAttempts` field of the canonical record.
    pub max_attempts: u32,
    /// `failureFingerprint` field of the canonical record.
    pub failure_fingerprint: Option<String>,
    /// `assignedWorker` field of the canonical record.
    pub assigned_worker: Option<String>,
    /// `startedAt` field of the canonical record.
    pub started_at: Option<String>,
    /// `completedAt` field of the canonical record.
    pub completed_at: Option<String>,
    /// `joinPolicy` field of the canonical record.
    pub join_policy: JoinPolicy,
    /// `quorumCount` field of the canonical record; required for `QUORUM`.
    pub quorum_count: Option<u32>,
    /// `dependencyFailurePolicy` field of the canonical record.
    pub dependency_failure_policy: DependencyFailurePolicy,
    /// `deliveryAttemptPolicy` field of the canonical record (glossary
    /// identity `DeliveryAttemptPolicy`): transport redelivery only, 1–8,
    /// default 3. It never increments `attemptCount` and never consumes the
    /// recovery-attempt policy.
    pub delivery_attempt_policy: u8,
    /// `planRevision` field of the canonical record.
    pub plan_revision: String,
    /// `executionEpochId` field of the canonical record.
    pub execution_epoch_id: String,
    /// `staleOutcomePolicy` field of the canonical record.
    pub stale_outcome_policy: StaleOutcomePolicy,
}

impl TaskNode {
    /// The documented delivery-attempt bounds are 1–8 with a default of 3.
    pub const MIN_DELIVERY_ATTEMPTS: u8 = 1;
    /// Upper delivery-attempt bound.
    pub const MAX_DELIVERY_ATTEMPTS: u8 = 8;
    /// Default delivery-attempt count.
    pub const DEFAULT_DELIVERY_ATTEMPTS: u8 = 3;

    /// Whether the delivery-attempt policy is inside its documented range.
    pub fn delivery_attempt_policy_is_valid(&self) -> bool {
        (Self::MIN_DELIVERY_ATTEMPTS..=Self::MAX_DELIVERY_ATTEMPTS)
            .contains(&self.delivery_attempt_policy)
    }

    /// Whether the node-level join threshold matches its join policy
    /// (BS §80.5.4; ADR-268).
    ///
    /// `QUORUM` requires `quorumCount` between 1 and the dependency count
    /// inclusive; every other policy requires the field to be absent.
    pub fn join_threshold_is_valid(&self) -> bool {
        match self.join_policy {
            JoinPolicy::Quorum => self.quorum_count.is_some_and(|count| {
                count >= 1
                    && usize::try_from(count).is_ok_and(|count| count <= self.dependencies.len())
            }),
            JoinPolicy::All | JoinPolicy::Any | JoinPolicy::Optional => self.quorum_count.is_none(),
        }
    }
}

/// One worker assignment (schema §1.61).
///
/// `attemptId` is the same identity as `WorkerLease.attemptId`; a re-lease
/// mints a new assignment with the next attempt rather than mutating this one.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerAssignment {
    /// `assignmentId` field of the canonical record.
    pub assignment_id: String,
    /// `workerId` field of the canonical record.
    pub worker_id: String,
    /// `taskId` field of the canonical record.
    pub task_id: String,
    /// `role` field of the canonical record.
    pub role: String,
    /// `workspaceLease` field of the canonical record: a lease ID.
    pub workspace_lease: String,
    /// `modelProfile` field of the canonical record: a profile ID.
    pub model_profile: String,
    /// `status` field of the canonical record.
    pub status: WorkerAssignmentStatus,
    /// `attemptId` field of the canonical record: monotonic assignment
    /// attempt, 1 for the first assignment, incremented on re-lease.
    pub attempt_id: u32,
    /// `planRevision` field of the canonical record.
    pub plan_revision: String,
    /// `taskGraphRevision` field of the canonical record.
    pub task_graph_revision: String,
    /// `taskRevisionId` field of the canonical record.
    pub task_revision_id: String,
    /// `assignmentValidity` field of the canonical record.
    pub assignment_validity: AssignmentValidity,
    /// `invalidatedByRecordId` field of the canonical record.
    pub invalidated_by_record_id: Option<String>,
    /// `fencingEpoch` field of the canonical record.
    pub fencing_epoch: u64,
}

impl WorkerAssignment {
    /// Completed and failed are terminal and immutable; requeue and recovery
    /// mint a new assignment with the next `attemptId` (TA §27.4).
    pub fn is_terminal(&self) -> bool {
        matches!(
            self.status,
            WorkerAssignmentStatus::Completed | WorkerAssignmentStatus::Failed
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_and_assignment_tokens_are_exact() {
        assert_eq!(TaskNodeStatus::WaitingApproval.as_str(), "waiting_approval");
        assert_eq!(TaskNodeKind::RecoveryAttempt.as_str(), "recovery_attempt");
        assert_eq!(
            AssignmentValidity::RevalidationRequired.as_str(),
            "REVALIDATION_REQUIRED"
        );
        assert_eq!(
            WorkerAssignmentStatus::parse("released"),
            Some(WorkerAssignmentStatus::Released)
        );
        assert_eq!(WorkerAssignmentStatus::parse("RELEASED"), None);
    }

    #[test]
    fn delivery_attempt_policy_is_bounded_and_separate_from_attempts() {
        let mut node = TaskNode {
            delivery_attempt_policy: TaskNode::DEFAULT_DELIVERY_ATTEMPTS,
            attempt_count: 2,
            ..TaskNode::default()
        };
        assert!(node.delivery_attempt_policy_is_valid());
        node.delivery_attempt_policy = 9;
        assert!(!node.delivery_attempt_policy_is_valid());
        assert_eq!(node.attempt_count, 2);
    }

    #[test]
    fn quorum_join_requires_a_threshold_within_its_dependency_count() {
        let mut node = TaskNode {
            join_policy: JoinPolicy::Quorum,
            quorum_count: Some(2),
            dependencies: vec!["a".into(), "b".into(), "c".into()],
            ..TaskNode::default()
        };
        assert!(node.join_threshold_is_valid());
        node.quorum_count = Some(1);
        assert!(node.join_threshold_is_valid());
        node.quorum_count = Some(3);
        assert!(node.join_threshold_is_valid());
        node.quorum_count = Some(0);
        assert!(!node.join_threshold_is_valid());
        node.quorum_count = Some(4);
        assert!(!node.join_threshold_is_valid());
        node.quorum_count = None;
        assert!(!node.join_threshold_is_valid());
    }

    #[test]
    fn non_quorum_joins_refuse_a_threshold() {
        let mut node = TaskNode {
            dependencies: vec!["a".into()],
            ..TaskNode::default()
        };
        for policy in [JoinPolicy::All, JoinPolicy::Any, JoinPolicy::Optional] {
            node.join_policy = policy;
            node.quorum_count = None;
            assert!(
                node.join_threshold_is_valid(),
                "{policy} without a threshold"
            );
            node.quorum_count = Some(1);
            assert!(!node.join_threshold_is_valid(), "{policy} with a threshold");
        }
    }

    #[test]
    fn terminal_assignment_statuses_are_pinned() {
        let mut assignment = WorkerAssignment::default();
        assert!(!assignment.is_terminal());
        assignment.status = WorkerAssignmentStatus::Completed;
        assert!(assignment.is_terminal());
        assignment.status = WorkerAssignmentStatus::Released;
        assert!(!assignment.is_terminal());
    }

    #[test]
    fn dependency_semantics_is_keyed_by_to_phase() {
        let graph = TaskGraph {
            dependency_semantics: vec![DependencySemantics {
                to_phase: "phase-b".into(),
                dependency_mode: DependencyMode::Quorum,
                quorum_count: Some(2),
                failure_policy: FailurePolicy::Hard,
            }],
            ..TaskGraph::default()
        };
        let entry = graph.semantics_for("phase-b").unwrap();
        assert_eq!(entry.dependency_mode, DependencyMode::Quorum);
        assert_eq!(entry.quorum_count, Some(2));
        assert!(graph.semantics_for("phase-a").is_none());
    }

    #[test]
    fn graph_serializes_with_canonical_names() {
        let graph = TaskGraph {
            graph_id: "g".into(),
            dependency_semantics: vec![DependencySemantics {
                to_phase: "p".into(),
                ..DependencySemantics::default()
            }],
            ..TaskGraph::default()
        };
        let json = serde_json::to_value(&graph).unwrap();
        assert_eq!(json["graphId"], "g");
        assert_eq!(json["dependencySemantics"][0]["toPhase"], "p");
        assert_eq!(json["dependencySemantics"][0]["dependencyMode"], "ALL");
    }
}
