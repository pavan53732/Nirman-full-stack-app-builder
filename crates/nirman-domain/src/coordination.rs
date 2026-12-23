//! Runtime-supervisor and swarm-coordination records for M25 (schemas
//! §2.117–§2.123; technical architecture §58.5.1, §58.11, §58.12, §58.13,
//! §58.14, §45.3).
//!
//! These records are durable coordination state. The supervisor, its lease
//! manager, and the recovery authority remain the deciders; a worker can only
//! propose, and a stale handoff is rejected by the runtime rather than
//! re-anchored by the worker.

use serde::{Deserialize, Serialize};

use crate::task_graph::JoinPolicy;

token_enum! {
    /// `ExecutionEpoch.sealedState` (schema §2.119).
    pub enum ExecutionEpochState {
        /// The epoch is active.
        Open => "OPEN",
        /// The epoch's continuation snapshot is durably sealed.
        Sealed => "SEALED",
        /// The epoch's work continued in a successor epoch.
        RolledForward => "ROLLED_FORWARD",
    }
}

token_enum! {
    /// `AwaitCondition.state` (schema §2.120).
    pub enum AwaitConditionState {
        /// The predicate is not yet satisfiable.
        Waiting => "WAITING",
        /// The wake condition satisfied the predicate.
        Satisfied => "SATISFIED",
        /// The waiter was cancelled.
        Cancelled => "CANCELLED",
        /// A newer condition replaced it.
        Superseded => "SUPERSEDED",
    }
}

token_enum! {
    /// `JoinBarrierState.state` (schema §2.121).
    pub enum JoinBarrierLifecycle {
        /// Children are still outstanding.
        Open => "OPEN",
        /// The join contract is satisfiable.
        Satisfied => "SATISFIED",
        /// The join was cancelled.
        Cancelled => "CANCELLED",
        /// A newer revision superseded the join.
        Superseded => "SUPERSEDED",
    }
}

token_enum! {
    /// `PremiseInvalidationRecord.marking` (schema §2.123).
    pub enum InvalidationMarking {
        /// The dependent assignment is invalidated.
        Invalidated => "INVALIDATED",
        /// The dependent assignment may continue only after revalidation.
        RevalidationRequired => "REVALIDATION_REQUIRED",
    }
}

token_enum! {
    /// `PremiseInvalidationRecord.dissemination` (schema §2.123).
    pub enum Dissemination {
        /// Push notification.
        Push => "PUSH",
        /// Checkpoint/epoch reconciliation.
        Reconciliation => "RECONCILIATION",
        /// Both mandatory paths.
        Both => "BOTH",
    }
}

token_enum! {
    /// `PremiseInvalidationRecord.state` (schema §2.123).
    pub enum PremiseInvalidationState {
        /// Proposed by evidence, not yet admitted.
        Proposed => "PROPOSED",
        /// Admitted by the authority path.
        Admitted => "ADMITTED",
        /// Propagated to dependents.
        Propagated => "PROPAGATED",
        /// Resolved.
        Resolved => "RESOLVED",
        /// Replaced by a newer record.
        Superseded => "SUPERSEDED",
    }
}

token_enum! {
    /// `PremiseInvalidationRecord.resolution` (schema §2.123), required once
    /// `state = RESOLVED`.
    pub enum PremiseResolution {
        /// Revalidated as compatible.
        RevalidatedCompatible => "REVALIDATED_COMPATIBLE",
        /// The plan was replanned.
        Replanned => "REPLANNED",
        /// Discarded on proof that the output cannot be safely revalidated.
        DiscardedOnProof => "DISCARDED_ON_PROOF",
    }
}

token_enum! {
    /// `CoordinationStallRecord.response` (schema §2.118): the recovery ladder
    /// order.
    pub enum StallResponse {
        /// Replan.
        Replan => "REPLAN",
        /// Repartition.
        Repartition => "REPARTITION",
        /// Serialize.
        Serialize => "SERIALIZE",
        /// Replace.
        Replace => "REPLACE",
        /// Backtrack.
        Backtrack => "BACKTRACK",
        /// Escalate.
        Escalate => "ESCALATE",
    }
}

token_enum! {
    /// `CoordinationStallRecord.detectionKind` (schema §2.118).
    pub enum StallDetectionKind {
        /// No qualifying progress in the window.
        Stall => "STALL",
        /// The same coordination signature repeated.
        Livelock => "LIVELOCK",
    }
}

/// A workspace lease (schema §2.117; build spec §52.8).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspaceLease {
    /// `workspaceId` field of the canonical record.
    pub workspace_id: String,
    /// `ownerWorker` field of the canonical record.
    pub owner_worker: String,
    /// `taskId` field of the canonical record.
    pub task_id: String,
    /// `parentCheckpoint` field of the canonical record.
    pub parent_checkpoint: Option<String>,
    /// `leaseState` field of the canonical record.
    pub lease_state: String,
    /// `acquisitionTime` field of the canonical record.
    pub acquisition_time: String,
    /// `heartbeat` field of the canonical record.
    pub heartbeat: String,
    /// `expiration` field of the canonical record.
    pub expiration: String,
    /// `cleanupPolicy` field of the canonical record.
    pub cleanup_policy: String,
    /// `recoveryPolicy` field of the canonical record.
    pub recovery_policy: String,
    /// `currentRevision` field of the canonical record.
    pub current_revision: String,
    /// `staleOwnerHandling` field of the canonical record.
    pub stale_owner_handling: String,
}

/// A semantic continuation boundary, not a new task (schema §2.119; TA §58.14).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExecutionEpoch {
    /// `epochId` field of the canonical record.
    pub epoch_id: String,
    /// `taskId` field of the canonical record.
    pub task_id: String,
    /// `parentEpochId` field of the canonical record.
    pub parent_epoch_id: Option<String>,
    /// `graphRevision` field of the canonical record.
    pub graph_revision: String,
    /// `planRevision` field of the canonical record.
    pub plan_revision: String,
    /// `projectRevision` field of the canonical record.
    pub project_revision: String,
    /// `checkpointId` field of the canonical record.
    pub checkpoint_id: String,
    /// `startEventId` field of the canonical record.
    pub start_event_id: String,
    /// `endEventId` field of the canonical record.
    pub end_event_id: Option<String>,
    /// `sealedState` field of the canonical record.
    pub sealed_state: ExecutionEpochState,
    /// `continuationSnapshotHash` field of the canonical record.
    pub continuation_snapshot_hash: String,
    /// `eventWatermark` field of the canonical record.
    pub event_watermark: String,
    /// `activeWorkerIds` field of the canonical record.
    pub active_worker_ids: Vec<String>,
    /// `activeLeaseIds` field of the canonical record.
    pub active_lease_ids: Vec<String>,
    /// `pendingMessageIds` field of the canonical record.
    pub pending_message_ids: Vec<String>,
    /// `unresolvedEffectIds` field of the canonical record.
    pub unresolved_effect_ids: Vec<String>,
    /// `requiredEvidenceIds` field of the canonical record.
    pub required_evidence_ids: Vec<String>,
    /// `inFlightMessageIds` field of the canonical record.
    pub in_flight_message_ids: Vec<String>,
    /// `deliveredUnappliedMessageIds` field of the canonical record.
    pub delivered_unapplied_message_ids: Vec<String>,
    /// `mailboxWatermarks` field of the canonical record: per scope/stream last
    /// durably applied sequence (GAP: element shape not field-specified).
    pub mailbox_watermarks: Vec<String>,
    /// `orderWatermarks` field of the canonical record: per ordering stream
    /// next expected sequence (GAP: element shape not field-specified).
    pub order_watermarks: Vec<String>,
}

impl ExecutionEpoch {
    /// A successor epoch may open only after its predecessor is sealed.
    pub fn predecessor_is_sealed(predecessor: &Self) -> bool {
        predecessor.sealed_state != ExecutionEpochState::Open
    }
}

/// A durable cross-worker wait (schema §2.120; TA §58.11.1).
///
/// No agent waits on an agent: the producer emits its result and the
/// supervisor wakes the waiter only when the predicate becomes satisfiable.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AwaitCondition {
    /// `conditionId` field of the canonical record.
    pub condition_id: String,
    /// `ownerWorkerId` field of the canonical record: the waiting worker.
    pub owner_worker_id: String,
    /// `taskId` field of the canonical record.
    pub task_id: String,
    /// `scopeId` field of the canonical record.
    pub scope_id: String,
    /// `predicate` field of the canonical record: a durable, evaluatable wait
    /// predicate.
    pub predicate: String,
    /// `wakeCondition` field of the canonical record: the event/result
    /// identity that satisfies the predicate.
    pub wake_condition: String,
    /// `cancellationLineage` field of the canonical record.
    pub cancellation_lineage: String,
    /// `graphRevision` field of the canonical record.
    pub graph_revision: String,
    /// `taskRevisionId` field of the canonical record.
    pub task_revision_id: String,
    /// `planRevision` field of the canonical record.
    pub plan_revision: String,
    /// `executionEpochId` field of the canonical record.
    pub execution_epoch_id: String,
    /// `createdEventId` field of the canonical record.
    pub created_event_id: String,
    /// `state` field of the canonical record.
    pub state: AwaitConditionState,
    /// `satisfiedByMessageId` field of the canonical record.
    pub satisfied_by_message_id: Option<String>,
    /// `satisfiedAtEventId` field of the canonical record.
    pub satisfied_at_event_id: Option<String>,
}

impl AwaitCondition {
    /// `CANCELLED` and `SUPERSEDED` wake deterministically with their reason.
    pub fn wakes(&self) -> bool {
        self.state != AwaitConditionState::Waiting
    }
}

/// Durable fan-in state (schema §2.121; TA §58.5.1; BS §80.5.4).
///
/// Wake conditions are never inferred from transport traffic: a parent wakes
/// only when its join contract becomes satisfiable.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JoinBarrierState {
    /// `barrierId` field of the canonical record.
    pub barrier_id: String,
    /// `taskId` field of the canonical record: the parent fan-in node.
    pub task_id: String,
    /// `graphId` field of the canonical record.
    pub graph_id: String,
    /// `graphRevision` field of the canonical record.
    pub graph_revision: String,
    /// `taskRevisionId` field of the canonical record.
    pub task_revision_id: String,
    /// `planRevision` field of the canonical record.
    pub plan_revision: String,
    /// `executionEpochId` field of the canonical record.
    pub execution_epoch_id: String,
    /// `expectedChildren` field of the canonical record.
    pub expected_children: Vec<String>,
    /// `completedChildren` field of the canonical record.
    pub completed_children: Vec<String>,
    /// `failedChildren` field of the canonical record.
    pub failed_children: Vec<String>,
    /// `acceptedResults` field of the canonical record: result/message IDs.
    pub accepted_results: Vec<String>,
    /// `quorumCount` field of the canonical record; required for `QUORUM`.
    pub quorum_count: Option<u32>,
    /// `joinPolicy` field of the canonical record.
    pub join_policy: JoinPolicy,
    /// `joinRevision` field of the canonical record.
    pub join_revision: String,
    /// `state` field of the canonical record.
    pub state: JoinBarrierLifecycle,
    /// `satisfiedAtEventId` field of the canonical record.
    pub satisfied_at_event_id: Option<String>,
}

impl JoinBarrierState {
    /// Whether the join contract is satisfiable from the recorded children.
    pub fn is_satisfiable(&self) -> bool {
        let completed = self.completed_children.len();
        match self.join_policy {
            JoinPolicy::All => completed == self.expected_children.len(),
            JoinPolicy::Any => completed >= 1,
            JoinPolicy::Quorum => completed as u32 >= self.quorum_count.unwrap_or(u32::MAX),
            JoinPolicy::Optional => true,
        }
    }
}

/// The immutable identity of a task's authoritative semantic contract
/// (schema §2.122; TA §45.3; ADR-248).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskRevision {
    /// `taskRevisionId` field of the canonical record.
    pub task_revision_id: String,
    /// `taskId` field of the canonical record.
    pub task_id: String,
    /// `parentTaskRevisionId` field of the canonical record.
    pub parent_task_revision_id: Option<String>,
    /// `graphRevision` field of the canonical record.
    pub graph_revision: String,
    /// `createdByTransactionId` field of the canonical record.
    pub created_by_transaction_id: String,
    /// `createdAt` field of the canonical record.
    pub created_at: String,
    /// `contractFingerprint` field of the canonical record.
    pub contract_fingerprint: String,
}

/// A falsified premise as durable authoritative state (schema §2.123;
/// TA §58.12.1; ADR-249).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PremiseInvalidationRecord {
    /// `invalidationId` field of the canonical record.
    pub invalidation_id: String,
    /// `factId` field of the canonical record.
    pub fact_id: String,
    /// `contradictingEvidenceId` field of the canonical record.
    pub contradicting_evidence_id: String,
    /// `proposedByWorkerId` field of the canonical record.
    pub proposed_by_worker_id: Option<String>,
    /// `dependentNodeIds` field of the canonical record.
    pub dependent_node_ids: Vec<String>,
    /// `affectedTaskRevisionIds` field of the canonical record.
    pub affected_task_revision_ids: Vec<String>,
    /// `affectedAssignmentIds` field of the canonical record.
    pub affected_assignment_ids: Vec<String>,
    /// `marking` field of the canonical record.
    pub marking: InvalidationMarking,
    /// `quarantinedEvidenceIds` field of the canonical record.
    pub quarantined_evidence_ids: Vec<String>,
    /// `quarantinedArtifactIds` field of the canonical record.
    pub quarantined_artifact_ids: Vec<String>,
    /// `dissemination` field of the canonical record.
    pub dissemination: Dissemination,
    /// `graphRevision` field of the canonical record.
    pub graph_revision: String,
    /// `planRevision` field of the canonical record.
    pub plan_revision: String,
    /// `executionEpochId` field of the canonical record.
    pub execution_epoch_id: String,
    /// `state` field of the canonical record.
    pub state: PremiseInvalidationState,
    /// `resolution` field of the canonical record: required once
    /// `state = RESOLVED`.
    pub resolution: Option<PremiseResolution>,
    /// `createdByEventId` field of the canonical record.
    pub created_by_event_id: String,
    /// `createdAt` field of the canonical record.
    pub created_at: String,
}

impl PremiseInvalidationRecord {
    /// A resolved record carries its resolution; an unresolved one does not.
    pub fn resolution_is_consistent(&self) -> bool {
        match self.state {
            PremiseInvalidationState::Resolved => self.resolution.is_some(),
            _ => self.resolution.is_none(),
        }
    }
}

/// A coordination stall or livelock (schema §2.118; TA §58.13; ADR-247).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CoordinationStallRecord {
    /// `recordId` field of the canonical record.
    pub record_id: String,
    /// `taskId` field of the canonical record.
    pub task_id: String,
    /// `graphRevision` field of the canonical record.
    pub graph_revision: String,
    /// `planRevision` field of the canonical record.
    pub plan_revision: String,
    /// `executionEpochId` field of the canonical record.
    pub execution_epoch_id: String,
    /// `observedAtEventId` field of the canonical record.
    pub observed_at_event_id: String,
    /// `observationWindowStartEventId` field of the canonical record.
    pub observation_window_start_event_id: String,
    /// `observationWindowEndEventId` field of the canonical record.
    pub observation_window_end_event_id: String,
    /// `activeWorkerIds` field of the canonical record.
    pub active_worker_ids: Vec<String>,
    /// `activeLeaseIds` field of the canonical record.
    pub active_lease_ids: Vec<String>,
    /// `frontierBefore` field of the canonical record.
    pub frontier_before: Vec<String>,
    /// `frontierAfter` field of the canonical record.
    pub frontier_after: Vec<String>,
    /// `dependencyResolutions` field of the canonical record (inferred count).
    pub dependency_resolutions: u32,
    /// `validatedEvidenceDelta` field of the canonical record (inferred count).
    pub validated_evidence_delta: u32,
    /// `revisionAdvance` field of the canonical record (inferred flag).
    pub revision_advance: bool,
    /// `integrationAdvance` field of the canonical record (inferred flag).
    pub integration_advance: bool,
    /// `messageActivity` field of the canonical record (inferred count).
    pub message_activity: u32,
    /// `heartbeatActivity` field of the canonical record (inferred count).
    pub heartbeat_activity: u32,
    /// `stallFingerprint` field of the canonical record.
    pub stall_fingerprint: String,
    /// `response` field of the canonical record.
    pub response: StallResponse,
    /// `recoveryRecordId` field of the canonical record.
    pub recovery_record_id: Option<String>,
    /// `detectionKind` field of the canonical record.
    pub detection_kind: StallDetectionKind,
    /// `repeatedSignature` field of the canonical record: graph state, plan
    /// revision, frontier, evidence watermark, failure fingerprint, strategy.
    pub repeated_signature: String,
    /// `repeatCount` field of the canonical record.
    pub repeat_count: u32,
    /// `repeatThreshold` field of the canonical record.
    pub repeat_threshold: u32,
}

impl CoordinationStallRecord {
    /// Heartbeats and message traffic alone are not coordination progress
    /// (TA §58.13).
    pub fn has_coordination_progress(&self) -> bool {
        self.revision_advance
            || self.integration_advance
            || self.dependency_resolutions > 0
            || self.validated_evidence_delta > 0
            || self.frontier_after != self.frontier_before
    }

    /// Whether the repeated signature reached the livelock threshold.
    pub fn is_livelock(&self) -> bool {
        self.detection_kind == StallDetectionKind::Livelock
            && self.repeat_count >= self.repeat_threshold
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordination_tokens_are_exact() {
        assert_eq!(
            ExecutionEpochState::RolledForward.as_str(),
            "ROLLED_FORWARD"
        );
        assert_eq!(AwaitConditionState::Superseded.as_str(), "SUPERSEDED");
        assert_eq!(JoinBarrierLifecycle::Cancelled.as_str(), "CANCELLED");
        assert_eq!(
            InvalidationMarking::RevalidationRequired.as_str(),
            "REVALIDATION_REQUIRED"
        );
        assert_eq!(Dissemination::Both.as_str(), "BOTH");
        assert_eq!(
            PremiseResolution::DiscardedOnProof.as_str(),
            "DISCARDED_ON_PROOF"
        );
        assert_eq!(StallResponse::Repartition.as_str(), "REPARTITION");
        assert_eq!(StallDetectionKind::Livelock.as_str(), "LIVELOCK");
    }

    #[test]
    fn a_resolved_premise_record_carries_its_resolution() {
        let mut record = PremiseInvalidationRecord::default();
        assert!(record.resolution_is_consistent());
        record.state = PremiseInvalidationState::Resolved;
        assert!(!record.resolution_is_consistent());
        record.resolution = Some(PremiseResolution::Replanned);
        assert!(record.resolution_is_consistent());
    }

    #[test]
    fn heartbeats_alone_are_not_progress() {
        let record = CoordinationStallRecord {
            heartbeat_activity: 12,
            message_activity: 30,
            ..CoordinationStallRecord::default()
        };
        assert!(!record.has_coordination_progress());
    }

    #[test]
    fn join_barrier_satisfiability_follows_the_join_policy() {
        let barrier = JoinBarrierState {
            expected_children: vec!["a".into(), "b".into()],
            completed_children: vec!["a".into()],
            join_policy: JoinPolicy::All,
            ..JoinBarrierState::default()
        };
        assert!(!barrier.is_satisfiable());
        let any = JoinBarrierState {
            join_policy: JoinPolicy::Any,
            ..barrier.clone()
        };
        assert!(any.is_satisfiable());
        let quorum = JoinBarrierState {
            join_policy: JoinPolicy::Quorum,
            quorum_count: Some(2),
            ..barrier
        };
        assert!(!quorum.is_satisfiable());
    }

    #[test]
    fn an_epoch_seals_before_a_successor_opens() {
        let open = ExecutionEpoch::default();
        assert!(!ExecutionEpoch::predecessor_is_sealed(&open));
        let sealed = ExecutionEpoch {
            sealed_state: ExecutionEpochState::Sealed,
            ..ExecutionEpoch::default()
        };
        assert!(ExecutionEpoch::predecessor_is_sealed(&sealed));
    }

    #[test]
    fn livelock_requires_the_threshold() {
        let mut record = CoordinationStallRecord {
            detection_kind: StallDetectionKind::Livelock,
            repeat_count: 2,
            repeat_threshold: 3,
            ..CoordinationStallRecord::default()
        };
        assert!(!record.is_livelock());
        record.repeat_count = 3;
        assert!(record.is_livelock());
    }
}
