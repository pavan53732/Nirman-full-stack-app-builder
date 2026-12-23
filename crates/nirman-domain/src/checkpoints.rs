//! Checkpoint tiers and strategy history for M16 (build spec §11.5,
//! technical architecture §18).
//!
//! `Checkpoint` itself (the canonical two-tier record) is realised by the
//! checkpoint manager; these are the per-tier projections and the recovery
//! strategy history that technical architecture §18 defines. The records are
//! field lists: the storage authority writes checkpoints and the recovery
//! authority decides restores and continuation.

use serde::{Deserialize, Serialize};

token_enum! {
    /// The outcome of one recovery attempt (schema §2.14).
    pub enum RecoveryOutcome {
        /// The attempt restored progress.
        Success => "SUCCESS",
        /// The attempt produced some but not all required progress.
        Partial => "PARTIAL",
        /// The attempt did not restore progress.
        Failure => "FAILURE",
        /// The attempt was escalated to a higher rung or the user.
        Escalated => "ESCALATED",
    }
}

token_enum! {
    /// The closed continuation decision of schema §2.14 (technical
    /// architecture §18). Each value has exactly one legal precondition set.
    pub enum ContinuationDecision {
        /// New evidence or a materially different strategy lets the
        /// requirement advance.
        Continue => "CONTINUE",
        /// Technical architecture §28.1 level 6: a different review or
        /// specialist role is required.
        Delegate => "DELEGATE",
        /// Technical architecture §28.1 level 4: a known-good checkpoint
        /// exists in the task lineage.
        Backtrack => "BACKTRACK",
        /// Technical architecture §28.1 level 7: the workspace permits an
        /// isolated alternative.
        Branch => "BRANCH",
        /// Technical architecture §28.1 level 8 or 9: a requirement-level
        /// decision is recorded while independent work continues.
        Escalate => "ESCALATE",
        /// One of the five goal-level terminal conditions of build spec §27.10
        /// holds, and only that.
        Terminate => "TERMINATE",
    }
}

/// The file-level projection of `Checkpoint` (schema §2.12; TA §18).
///
/// `parentRevision` is `Checkpoint.revisionReference`; the record is a view of
/// the canonical checkpoint, not a second schema.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileCheckpoint {
    /// `checkpointId` field of the canonical record.
    pub checkpoint_id: String,
    /// `taskId` field of the canonical record.
    pub task_id: String,
    /// `filePaths` field of the canonical record.
    pub file_paths: Vec<String>,
    /// `contentHashes` field of the canonical record.
    pub content_hashes: Vec<String>,
    /// `parentRevision` field of the canonical record.
    pub parent_revision: String,
    /// `createdAt` field of the canonical record.
    pub created_at: String,
}

/// The task-level projection of `Checkpoint` (schema §2.13; TA §18).
///
/// `projectRevision` is `Checkpoint.revisionReference`, `previewRevision` is
/// `previewRevisionId`, `validationSnapshot` is `validationSnapshotId`, and
/// `workerWorkspaces`/`metadataSnapshot` resolve through `workspaceId` and
/// `restoreReference`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskCheckpoint {
    /// `checkpointId` field of the canonical record.
    pub checkpoint_id: String,
    /// `taskId` field of the canonical record.
    pub task_id: String,
    /// `projectRevision` field of the canonical record.
    pub project_revision: String,
    /// `workerWorkspaces` field of the canonical record.
    pub worker_workspaces: Vec<String>,
    /// `metadataSnapshot` field of the canonical record.
    pub metadata_snapshot: String,
    /// `previewRevision` field of the canonical record.
    pub preview_revision: Option<String>,
    /// `validationSnapshot` field of the canonical record.
    pub validation_snapshot: Option<String>,
    /// `createdAt` field of the canonical record.
    pub created_at: String,
}

/// One entry of the recovery strategy history (schema §2.14; TA §18).
///
/// `recoveryLevel` is the technical architecture §28.1 rung the attempt ran at.
/// The record is history, not authority: `RecoveryAuthority` decides the next
/// attempt and the continuation.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecoveryAttempt {
    /// `attemptId` field of the canonical record.
    pub attempt_id: String,
    /// `taskId` field of the canonical record.
    pub task_id: String,
    /// `failureFingerprint` field of the canonical record.
    pub failure_fingerprint: String,
    /// `strategyFingerprint` field of the canonical record; a new attempt
    /// substantially identical to a failed one is rejected.
    pub strategy_fingerprint: String,
    /// `recoveryLevel` field of the canonical record: the TA §28.1 rung.
    pub recovery_level: u8,
    /// `checkpointId` field of the canonical record.
    pub checkpoint_id: Option<String>,
    /// `checkpointRestored` field of the canonical record.
    pub checkpoint_restored: bool,
    /// `strategyDescription` field of the canonical record.
    pub strategy_description: String,
    /// `workerRole` field of the canonical record.
    pub worker_role: String,
    /// `modelProfile` field of the canonical record.
    pub model_profile: String,
    /// `actionsTaken` field of the canonical record.
    pub actions_taken: Vec<String>,
    /// `evidenceBefore` field of the canonical record.
    pub evidence_before: Vec<String>,
    /// `evidenceAfter` field of the canonical record.
    pub evidence_after: Vec<String>,
    /// `outcome` field of the canonical record.
    pub outcome: RecoveryOutcome,
    /// `nextStrategy` field of the canonical record.
    pub next_strategy: String,
    /// `continuationDecision` field of the canonical record.
    pub continuation_decision: ContinuationDecision,
    /// `validationResult` field of the canonical record.
    pub validation_result: String,
    /// `createdAt` field of the canonical record.
    pub created_at: String,
}

impl RecoveryAttempt {
    /// A materially different follow-up is required when the strategy
    /// fingerprint repeats a failed one (TA §18).
    pub fn repeats_failed_strategy(&self, previous: &Self) -> bool {
        self.strategy_fingerprint == previous.strategy_fingerprint
            && previous.outcome != RecoveryOutcome::Success
    }

    /// `TERMINATE` is legal only for one of the five goal-level terminal
    /// conditions of build spec §27.10; this record does not carry the
    /// condition, so the caller must supply it (schema §2.14).
    pub fn terminates(&self) -> bool {
        self.continuation_decision == ContinuationDecision::Terminate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_tokens_are_exact() {
        assert_eq!(RecoveryOutcome::Escalated.as_str(), "ESCALATED");
        assert_eq!(ContinuationDecision::Backtrack.as_str(), "BACKTRACK");
        assert_eq!(
            ContinuationDecision::parse("TERMINATE"),
            Some(ContinuationDecision::Terminate)
        );
        assert_eq!(ContinuationDecision::parse("terminate"), None);
    }

    #[test]
    fn a_repeated_failed_strategy_is_rejected() {
        let previous = RecoveryAttempt {
            strategy_fingerprint: "same".into(),
            outcome: RecoveryOutcome::Failure,
            ..RecoveryAttempt::default()
        };
        let next = RecoveryAttempt {
            strategy_fingerprint: "same".into(),
            ..RecoveryAttempt::default()
        };
        assert!(next.repeats_failed_strategy(&previous));
    }

    #[test]
    fn file_and_task_checkpoints_serialize_canonically() {
        let file = FileCheckpoint {
            checkpoint_id: "c1".into(),
            task_id: "t1".into(),
            file_paths: vec!["src/Main.kt".into()],
            content_hashes: vec!["abc".into()],
            parent_revision: "r1".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
        };
        let json = serde_json::to_value(&file).unwrap();
        assert_eq!(json["checkpointId"], "c1");
        assert_eq!(json["parentRevision"], "r1");
        assert_eq!(json["filePaths"][0], "src/Main.kt");

        let task = TaskCheckpoint {
            checkpoint_id: "c2".into(),
            task_id: "t1".into(),
            project_revision: "r2".into(),
            worker_workspaces: vec!["w1".into()],
            metadata_snapshot: "m".into(),
            preview_revision: None,
            validation_snapshot: Some("v1".into()),
            created_at: "2026-01-01T00:00:00Z".into(),
        };
        let json = serde_json::to_value(&task).unwrap();
        assert_eq!(json["projectRevision"], "r2");
        assert_eq!(json["validationSnapshot"], "v1");
        assert!(json["previewRevision"].is_null());
    }
}
