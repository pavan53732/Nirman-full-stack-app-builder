//! Two-tier checkpoints and known-good backtracking (TA §18; milestone M16).
//!
//! Both tiers are the canonical `Checkpoint` record of build spec §11.5
//! (`tier: FILE | TASK`). [`FileCheckpoint`] (SCHEMAS §2.12) and
//! [`TaskCheckpoint`] (SCHEMAS §2.13) are the per-tier projections the
//! checkpoint manager exposes; every field maps onto a `Checkpoint` field, as
//! TA §18 fixes: `parentRevision` and `projectRevision` are
//! `revisionReference`, `previewRevision` is `previewRevisionId`,
//! `validationSnapshot` is `validationSnapshotId`, and `workerWorkspaces` and
//! `metadataSnapshot` resolve through `workspaceId` and `restoreReference`.
//!
//! Last known-good is always the newest checkpoint with `knownGood = true` and
//! `validity = VALID` for the task, never a checkpoint chosen by recency or by
//! a model's recommendation (TA §18). Backtracking restores it before a
//! materially different strategy is tried, and the preview built from the
//! abandoned lineage is invalidated in the same durable step.

use crate::ledger::{CheckpointRecord, KnownGoodEvidence, Ledger, LedgerError, now_epoch};
use serde::{Deserialize, Serialize};

/// The file-tier checkpoint token (`Checkpoint.tier`).
pub const TIER_FILE: &str = "FILE";
/// The task-tier checkpoint token (`Checkpoint.tier`).
pub const TIER_TASK: &str = "TASK";
/// Retention class of the last known-good checkpoint.
pub const RETENTION_LAST_KNOWN_GOOD: &str = "LAST_KNOWN_GOOD";
/// A checkpoint whose restore target still resolves (BS §11.5).
const CHECKPOINT_VALIDITY_VALID: &str = "VALID";

/// `FileCheckpoint` (SCHEMAS §2.12): the file-tier projection of a
/// `Checkpoint`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileCheckpoint {
    /// `Checkpoint.id`.
    pub checkpoint_id: String,
    /// `Checkpoint.taskId`.
    pub task_id: String,
    /// Files captured by this checkpoint.
    pub file_paths: Vec<String>,
    /// Content hashes of [`Self::file_paths`], position for position.
    pub content_hashes: Vec<String>,
    /// `Checkpoint.revisionReference`: the revision the files were read at.
    pub parent_revision: Option<String>,
    /// Creation time, epoch seconds.
    pub created_at: u64,
}

impl FileCheckpoint {
    /// Project a canonical checkpoint record, or `None` when it is not the
    /// file tier or does not carry a complete file list.
    pub fn from_record(record: &CheckpointRecord) -> Option<Self> {
        if record.tier != TIER_FILE {
            return None;
        }
        let file_paths = string_list(&record.body, "filePaths");
        let content_hashes = string_list(&record.body, "contentHashes");
        if file_paths.len() != content_hashes.len() {
            return None;
        }
        Some(Self {
            checkpoint_id: record.checkpoint_id.clone(),
            task_id: record.task_id.clone(),
            file_paths,
            content_hashes,
            parent_revision: record.revision_reference.clone(),
            created_at: record.created_at,
        })
    }
}

/// `TaskCheckpoint` (SCHEMAS §2.13): the task-tier projection of a
/// `Checkpoint`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskCheckpoint {
    /// `Checkpoint.id`.
    pub checkpoint_id: String,
    /// `Checkpoint.taskId`.
    pub task_id: String,
    /// `Checkpoint.revisionReference`.
    pub project_revision: String,
    /// `Checkpoint.workspaceId`, as the worker workspaces the record resolves.
    pub worker_workspaces: Vec<String>,
    /// `Checkpoint.restoreReference`, decoded when it is JSON.
    pub metadata_snapshot: serde_json::Value,
    /// `Checkpoint.previewRevisionId`.
    pub preview_revision: Option<String>,
    /// `Checkpoint.validationSnapshotId`.
    pub validation_snapshot: Option<String>,
    /// Creation time, epoch seconds.
    pub created_at: u64,
}

impl TaskCheckpoint {
    /// Project a canonical checkpoint record, or `None` when it is not the
    /// task tier.
    pub fn from_record(record: &CheckpointRecord) -> Option<Self> {
        if record.tier != TIER_TASK {
            return None;
        }
        let workspace_id = record.workspace_id.clone();
        Some(Self {
            checkpoint_id: record.checkpoint_id.clone(),
            task_id: record.task_id.clone(),
            project_revision: record.revision_reference.clone().unwrap_or_default(),
            worker_workspaces: workspace_id.into_iter().collect(),
            metadata_snapshot: record
                .body
                .get("restoreReference")
                .and_then(|value| {
                    value
                        .as_str()
                        .and_then(|text| serde_json::from_str(text).ok())
                        .or_else(|| Some(value.clone()))
                })
                .unwrap_or(serde_json::Value::Null),
            preview_revision: record
                .body
                .get("previewRevisionId")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            validation_snapshot: record
                .body
                .get("validationSnapshotId")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            created_at: record.created_at,
        })
    }
}

/// The checkpoint manager over the durable ledger.
pub struct CheckpointManager<'a> {
    ledger: &'a Ledger,
}

impl<'a> CheckpointManager<'a> {
    /// Create a checkpoint manager over `ledger`.
    pub fn new(ledger: &'a Ledger) -> Self {
        Self { ledger }
    }

    /// Capture a file-tier checkpoint of `file_paths` at `parent_revision`.
    ///
    /// `content_hashes` must name one hash per file: a file checkpoint whose
    /// lists disagree cannot be restored and is rejected.
    pub fn capture_file_checkpoint(
        &self,
        project_id: &str,
        task_id: &str,
        file_paths: &[String],
        content_hashes: &[String],
        parent_revision: Option<&str>,
        label: &str,
    ) -> Result<FileCheckpoint, LedgerError> {
        if file_paths.is_empty() {
            return Err(LedgerError::MalformedCheckpoint(
                "a file checkpoint names no file".into(),
            ));
        }
        if file_paths.len() != content_hashes.len() {
            return Err(LedgerError::MalformedCheckpoint(format!(
                "{} file paths but {} content hashes",
                file_paths.len(),
                content_hashes.len()
            )));
        }
        if file_paths.iter().any(|path| path.is_empty())
            || content_hashes.iter().any(|hash| hash.is_empty())
        {
            return Err(LedgerError::MalformedCheckpoint(
                "a file path or content hash is empty".into(),
            ));
        }
        let now = now_epoch();
        let checkpoint_id = mint_checkpoint_id("file", task_id, now);
        let source_fingerprint = fingerprint(file_paths, content_hashes);
        let record = serde_json::json!({
            "id": checkpoint_id,
            "projectId": project_id,
            "taskId": task_id,
            "tier": TIER_FILE,
            "parentCheckpointId": serde_json::Value::Null,
            "workspaceId": serde_json::Value::Null,
            "leaseId": serde_json::Value::Null,
            "revisionReference": parent_revision,
            "sourceFingerprint": source_fingerprint,
            "filePaths": file_paths,
            "contentHashes": content_hashes,
            "previewRevisionId": serde_json::Value::Null,
            "validationSnapshotId": serde_json::Value::Null,
            "restoreReference": serde_json::Value::Null,
            "validity": "VALID",
            "knownGood": false,
            "retentionClass": "RECENT",
            "evidenceIds": [],
            "description": label,
            "createdAt": now,
        });
        let stored = self
            .ledger
            .persist_checkpoint(project_id, &record, task_id, label)?;
        FileCheckpoint::from_record(&stored).ok_or_else(|| {
            LedgerError::MalformedCheckpoint("stored file checkpoint did not round-trip".into())
        })
    }

    /// Capture a task-tier checkpoint at `project_revision`.
    #[allow(clippy::too_many_arguments)]
    pub fn capture_task_checkpoint(
        &self,
        project_id: &str,
        task_id: &str,
        project_revision: &str,
        worker_workspaces: &[String],
        metadata_snapshot: serde_json::Value,
        preview_revision: Option<&str>,
        validation_snapshot: Option<&str>,
        label: &str,
    ) -> Result<TaskCheckpoint, LedgerError> {
        if project_revision.is_empty() {
            return Err(LedgerError::MalformedCheckpoint(
                "a task checkpoint names no project revision".into(),
            ));
        }
        let now = now_epoch();
        let checkpoint_id = mint_checkpoint_id("task", task_id, now);
        let record = serde_json::json!({
            "id": checkpoint_id,
            "projectId": project_id,
            "taskId": task_id,
            "tier": TIER_TASK,
            "parentCheckpointId": serde_json::Value::Null,
            "workspaceId": worker_workspaces.first(),
            "leaseId": serde_json::Value::Null,
            "revisionReference": project_revision,
            "sourceFingerprint": serde_json::Value::Null,
            "filePaths": [],
            "contentHashes": [],
            "previewRevisionId": preview_revision,
            "validationSnapshotId": validation_snapshot,
            "restoreReference": metadata_snapshot.to_string(),
            "validity": "VALID",
            "knownGood": false,
            "retentionClass": "RECENT",
            "evidenceIds": [],
            "description": label,
            "createdAt": now,
            "workerWorkspaces": worker_workspaces,
        });
        let stored = self
            .ledger
            .persist_checkpoint(project_id, &record, task_id, label)?;
        TaskCheckpoint::from_record(&stored).ok_or_else(|| {
            LedgerError::MalformedCheckpoint("stored task checkpoint did not round-trip".into())
        })
    }

    /// The newest known-good, VALID checkpoint of a task (TA §18).
    pub fn last_known_good(&self, task_id: &str) -> Result<Option<CheckpointRecord>, LedgerError> {
        self.ledger.last_known_good_checkpoint(task_id)
    }

    /// Promote a validated checkpoint to known-good.
    ///
    /// The evidence must have passed against this checkpoint's own
    /// `revisionReference` and `sourceFingerprint`; an unbound claim is refused
    /// rather than recorded (BS §11.5).
    pub fn mark_known_good(
        &self,
        checkpoint_id: &str,
        evidence: &KnownGoodEvidence,
    ) -> Result<CheckpointRecord, LedgerError> {
        self.ledger
            .mark_checkpoint_known_good(checkpoint_id, evidence)
    }

    /// Restore the last known-good checkpoint of a task.
    ///
    /// The checkpoint must still be `VALID`; a known-good checkpoint that is no
    /// longer VALID is refused with [`LedgerError::CheckpointNotValid`] rather
    /// than silently skipped. The restore honours the checkpoint's
    /// `restoreReference`, executes the tier-specific restore for both the FILE
    /// and TASK tiers, emits the `checkpoint_restored` event, and invalidates
    /// every newer VALID checkpoint of the task together with its preview
    /// revision. `None` means the task has no known-good checkpoint, in which
    /// case nothing is touched: a backtrack never invents a restore target.
    pub fn restore_last_known_good(
        &self,
        task_id: &str,
    ) -> Result<Option<CheckpointRecord>, LedgerError> {
        let Some(checkpoint) = self.last_known_good(task_id)? else {
            if let Some(invalid) = self
                .ledger
                .checkpoints_for_task(task_id)?
                .into_iter()
                .find(|candidate| candidate.known_good)
            {
                return Err(LedgerError::CheckpointNotValid {
                    checkpoint_id: invalid.checkpoint_id,
                    validity: invalid.validity,
                });
            }
            return Ok(None);
        };
        if checkpoint.validity != CHECKPOINT_VALIDITY_VALID {
            return Err(LedgerError::CheckpointNotValid {
                checkpoint_id: checkpoint.checkpoint_id.clone(),
                validity: checkpoint.validity.clone(),
            });
        }
        let restored = restore_payload(&checkpoint)?;
        self.ledger.record_event(
            &checkpoint.project_id,
            "checkpoint_restored",
            Some(task_id),
            restored,
        )?;
        self.ledger
            .invalidate_checkpoints_after(task_id, &checkpoint.checkpoint_id)?;
        Ok(Some(checkpoint))
    }
}

/// Build the `checkpoint_restored` event payload by executing the restore for
/// the checkpoint's tier.
fn restore_payload(checkpoint: &CheckpointRecord) -> Result<serde_json::Value, LedgerError> {
    if checkpoint.validity != CHECKPOINT_VALIDITY_VALID {
        return Err(LedgerError::CheckpointNotValid {
            checkpoint_id: checkpoint.checkpoint_id.clone(),
            validity: checkpoint.validity.clone(),
        });
    }
    match checkpoint.tier.as_str() {
        TIER_FILE => {
            let file = FileCheckpoint::from_record(checkpoint).ok_or_else(|| {
                LedgerError::MalformedCheckpoint(format!(
                    "checkpoint {} carries no complete file list",
                    checkpoint.checkpoint_id
                ))
            })?;
            if file.file_paths.is_empty() {
                return Err(LedgerError::MalformedCheckpoint(format!(
                    "file checkpoint {} restores no file",
                    checkpoint.checkpoint_id
                )));
            }
            let restore_reference =
                resolve_restore_reference(checkpoint, file.parent_revision.as_deref(), true)?;
            Ok(serde_json::json!({
                "checkpointId": checkpoint.checkpoint_id,
                "taskId": checkpoint.task_id,
                "tier": checkpoint.tier,
                "revisionReference": checkpoint.revision_reference,
                "restoreReference": restore_reference,
                "filePaths": file.file_paths,
                "contentHashes": file.content_hashes,
                "parentRevision": file.parent_revision,
                "createdAt": file.created_at,
            }))
        }
        TIER_TASK => {
            let task = TaskCheckpoint::from_record(checkpoint).ok_or_else(|| {
                LedgerError::MalformedCheckpoint(format!(
                    "checkpoint {} is not a task checkpoint",
                    checkpoint.checkpoint_id
                ))
            })?;
            if task.project_revision.is_empty() {
                return Err(LedgerError::MalformedCheckpoint(format!(
                    "task checkpoint {} names no project revision",
                    checkpoint.checkpoint_id
                )));
            }
            let restore_reference =
                resolve_restore_reference(checkpoint, Some(task.project_revision.as_str()), false)?;
            Ok(serde_json::json!({
                "checkpointId": checkpoint.checkpoint_id,
                "taskId": checkpoint.task_id,
                "tier": checkpoint.tier,
                "revisionReference": checkpoint.revision_reference,
                "restoreReference": restore_reference,
                "projectRevision": task.project_revision,
                "workerWorkspaces": task.worker_workspaces,
                "metadataSnapshot": task.metadata_snapshot,
                "previewRevision": task.preview_revision,
                "validationSnapshot": task.validation_snapshot,
                "createdAt": task.created_at,
            }))
        }
        other => Err(LedgerError::MalformedCheckpoint(format!(
            "checkpoint {} has unknown tier {other}",
            checkpoint.checkpoint_id
        ))),
    }
}

/// Resolve the checkpoint's canonical `restoreReference` target.
///
/// A non-null reference is used verbatim and must not be empty. A null or
/// absent file-tier reference resolves through the tier's captured identity;
/// a task-tier reference without a `restoreReference` resolves through the
/// project revision it recorded.
fn resolve_restore_reference(
    checkpoint: &CheckpointRecord,
    fallback: Option<&str>,
    allow_file_tier_null: bool,
) -> Result<serde_json::Value, LedgerError> {
    let unresolved = |reference: String| LedgerError::CheckpointRestoreReferenceUnresolved {
        checkpoint_id: checkpoint.checkpoint_id.clone(),
        restore_reference: reference,
    };
    match checkpoint.body.get("restoreReference") {
        Some(serde_json::Value::String(reference)) => {
            if reference.trim().is_empty() {
                Err(unresolved(reference.clone()))
            } else {
                Ok(serde_json::Value::String(reference.clone()))
            }
        }
        Some(serde_json::Value::Null) => {
            if !allow_file_tier_null {
                return Err(unresolved("null".to_owned()));
            }
            let target = fallback
                .filter(|value| !value.is_empty())
                .or(checkpoint.source_fingerprint.as_deref())
                .unwrap_or_default();
            if target.is_empty() {
                Err(unresolved("null".to_owned()))
            } else {
                Ok(serde_json::Value::String(target.to_owned()))
            }
        }
        None => {
            if allow_file_tier_null {
                let target = fallback
                    .filter(|value| !value.is_empty())
                    .or(checkpoint.source_fingerprint.as_deref())
                    .unwrap_or_default();
                if target.is_empty() {
                    Err(unresolved("missing".to_owned()))
                } else {
                    Ok(serde_json::Value::String(target.to_owned()))
                }
            } else {
                match fallback.filter(|value| !value.is_empty()) {
                    Some(revision) => Ok(serde_json::Value::String(revision.to_owned())),
                    None => Ok(serde_json::Value::String(format!(
                        "revision:{}",
                        checkpoint.revision
                    ))),
                }
            }
        }
        Some(other) => {
            let rendered = other.to_string();
            if rendered.trim().is_empty() {
                Err(unresolved(rendered))
            } else {
                Ok(other.clone())
            }
        }
    }
}

fn mint_checkpoint_id(tier: &str, task_id: &str, now: u64) -> String {
    static CHECKPOINT_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let ordinal = CHECKPOINT_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("cp-{tier}-{task_id}-{now}-{ordinal}")
}

fn string_list(body: &serde_json::Value, field: &str) -> Vec<String> {
    body.get(field)
        .and_then(serde_json::Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// A deterministic 64-bit FNV-1a digest of the captured file identity.
fn fingerprint(file_paths: &[String], content_hashes: &[String]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in file_paths.iter().chain(content_hashes.iter()) {
        for byte in part.as_bytes().iter().chain(b"\0".iter()) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("fnv1a64:{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::Ledger;

    /// Promote `checkpoint_id` to known-good with evidence bound to the
    /// checkpoint's own revision and source fingerprint (BS §11.5).
    fn promote(
        manager: &CheckpointManager<'_>,
        ledger: &Ledger,
        checkpoint_id: &str,
        validation_snapshot: &str,
    ) -> CheckpointRecord {
        let stored = ledger
            .checkpoints_for_task("t")
            .expect("rows")
            .into_iter()
            .find(|row| row.checkpoint_id == checkpoint_id)
            .expect("checkpoint");
        manager
            .mark_known_good(
                checkpoint_id,
                &KnownGoodEvidence {
                    validation_snapshot_id: validation_snapshot.to_owned(),
                    evidence_ids: vec!["evidence-1".to_owned()],
                    revision_reference: stored.revision_reference.unwrap_or_default(),
                    source_fingerprint: stored.source_fingerprint,
                },
            )
            .expect("promote")
    }

    fn file_checkpoint(manager: &CheckpointManager<'_>, revision: &str) -> FileCheckpoint {
        manager
            .capture_file_checkpoint(
                "p",
                "t",
                &["src/Main.kt".to_owned()],
                &["sha256:aaa".to_owned()],
                Some(revision),
                "before edit",
            )
            .expect("file checkpoint")
    }

    #[test]
    fn a_file_checkpoint_round_trips_through_the_canonical_record() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        let manager = CheckpointManager::new(&ledger);
        let checkpoint = file_checkpoint(&manager, "r-1");
        assert_eq!(checkpoint.file_paths, ["src/Main.kt"]);
        assert_eq!(checkpoint.content_hashes, ["sha256:aaa"]);
        assert_eq!(checkpoint.parent_revision.as_deref(), Some("r-1"));

        let stored = ledger
            .checkpoints_for_task("t")
            .expect("rows")
            .into_iter()
            .find(|row| row.checkpoint_id == checkpoint.checkpoint_id)
            .expect("stored");
        assert_eq!(stored.tier, TIER_FILE);
        assert_eq!(FileCheckpoint::from_record(&stored), Some(checkpoint));
    }

    #[test]
    fn mismatched_file_lists_are_rejected() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        let manager = CheckpointManager::new(&ledger);
        let error = manager
            .capture_file_checkpoint(
                "p",
                "t",
                &["a".to_owned(), "b".to_owned()],
                &["h".to_owned()],
                None,
                "bad",
            )
            .expect_err("mismatched lists cannot be restored");
        assert!(matches!(error, LedgerError::MalformedCheckpoint(_)));
        assert!(ledger.checkpoints_for_task("t").expect("rows").is_empty());
    }

    #[test]
    fn last_known_good_ignores_recency_and_only_counts_validated_checkpoints() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        let manager = CheckpointManager::new(&ledger);
        let older = file_checkpoint(&manager, "r-1");
        let newer = file_checkpoint(&manager, "r-2");
        // The newer checkpoint is never validated: it is not known-good.
        assert_eq!(manager.last_known_good("t").expect("lookup"), None);
        promote(&manager, &ledger, &older.checkpoint_id, "validation-1");
        let found = manager
            .last_known_good("t")
            .expect("lookup")
            .expect("found");
        assert_eq!(found.checkpoint_id, older.checkpoint_id);
        assert_ne!(found.checkpoint_id, newer.checkpoint_id);
        assert!(found.known_good);
        assert_eq!(found.retention_class, RETENTION_LAST_KNOWN_GOOD);
    }

    #[test]
    fn a_stale_checkpoint_cannot_become_known_good() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        let manager = CheckpointManager::new(&ledger);
        let checkpoint = file_checkpoint(&manager, "r-1");
        ledger.stale_checkpoints_except("p", "r-2").expect("stale");
        let stored = ledger
            .checkpoints_for_task("t")
            .expect("rows")
            .into_iter()
            .find(|row| row.checkpoint_id == checkpoint.checkpoint_id)
            .expect("checkpoint");
        let error = manager
            .mark_known_good(
                &checkpoint.checkpoint_id,
                &KnownGoodEvidence {
                    validation_snapshot_id: "validation-1".to_owned(),
                    evidence_ids: vec!["evidence-1".to_owned()],
                    revision_reference: stored.revision_reference.unwrap_or_default(),
                    source_fingerprint: stored.source_fingerprint,
                },
            )
            .expect_err("a stale checkpoint is not restorable");
        assert!(
            matches!(error, LedgerError::CheckpointNotValid { ref validity, .. } if validity == "STALE")
        );
    }

    #[test]
    fn restoring_known_good_invalidates_newer_lineage_and_its_preview() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        let manager = CheckpointManager::new(&ledger);
        let good = file_checkpoint(&manager, "r-1");
        promote(&manager, &ledger, &good.checkpoint_id, "validation-1");
        let abandoned = manager
            .capture_task_checkpoint(
                "p",
                "t",
                "r-2",
                &["ws".to_owned()],
                serde_json::json!({ "step": 2 }),
                Some("preview-2"),
                None,
                "abandoned",
            )
            .expect("task checkpoint");

        let restored = manager
            .restore_last_known_good("t")
            .expect("restore")
            .expect("known-good");
        assert_eq!(restored.checkpoint_id, good.checkpoint_id);

        let rows = ledger.checkpoints_for_task("t").expect("rows");
        let abandoned_row = rows
            .iter()
            .find(|row| row.checkpoint_id == abandoned.checkpoint_id)
            .expect("row");
        assert_eq!(abandoned_row.validity, "INVALIDATED");
        assert_eq!(abandoned_row.body["validity"], "INVALIDATED");

        let invalidations: Vec<_> = ledger
            .events_after("p", 0)
            .expect("events")
            .into_iter()
            .filter(|event| event.event_type == "checkpoint.invalidated")
            .collect();
        assert_eq!(invalidations.len(), 1);
        assert_eq!(invalidations[0].payload["previewInvalidated"], true);
        assert_eq!(invalidations[0].payload["previewRevisionId"], "preview-2");
    }

    #[test]
    fn restoring_without_a_known_good_checkpoint_changes_nothing() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        let manager = CheckpointManager::new(&ledger);
        file_checkpoint(&manager, "r-1");
        assert_eq!(manager.restore_last_known_good("t").expect("restore"), None);
        assert!(
            ledger
                .checkpoints_for_task("t")
                .expect("rows")
                .iter()
                .all(|row| row.validity == "VALID")
        );
    }

    #[test]
    fn restoring_a_non_valid_known_good_checkpoint_is_refused() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        let manager = CheckpointManager::new(&ledger);
        let good = file_checkpoint(&manager, "r-1");
        promote(&manager, &ledger, &good.checkpoint_id, "validation-1");
        ledger.stale_checkpoints_except("p", "r-2").expect("stale");

        let error = manager
            .restore_last_known_good("t")
            .expect_err("a non-VALID checkpoint is refused");
        assert!(matches!(
            error,
            LedgerError::CheckpointNotValid { ref validity, .. } if validity == "STALE"
        ));
        assert!(
            ledger
                .events_after("p", 0)
                .expect("events")
                .iter()
                .all(|event| event.event_type != "checkpoint_restored")
        );
    }

    #[test]
    fn restoring_file_tier_honours_restore_reference_and_emits_event() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        let now = now_epoch();
        let record = serde_json::json!({
            "id": "cp-file-custom",
            "projectId": "p",
            "taskId": "t",
            "tier": TIER_FILE,
            "parentCheckpointId": serde_json::Value::Null,
            "workspaceId": serde_json::Value::Null,
            "leaseId": serde_json::Value::Null,
            "revisionReference": "r-1",
            "sourceFingerprint": "fnv1a64:1111111111111111",
            "filePaths": ["src/Main.kt"],
            "contentHashes": ["sha256:aaa"],
            "previewRevisionId": serde_json::Value::Null,
            "validationSnapshotId": "validation-1",
            "restoreReference": "snapshot:file-7",
            "validity": "VALID",
            "knownGood": true,
            "retentionClass": RETENTION_LAST_KNOWN_GOOD,
            "evidenceIds": ["evidence-1"],
            "description": "file checkpoint with a restore reference",
            "createdAt": now,
        });
        ledger
            .persist_checkpoint("p", &record, "t", "file")
            .expect("persist");
        let manager = CheckpointManager::new(&ledger);

        let restored = manager
            .restore_last_known_good("t")
            .expect("restore")
            .expect("known-good");
        assert_eq!(restored.checkpoint_id, "cp-file-custom");

        let events = ledger.events_after("p", 0).expect("events");
        let restored_event = events
            .iter()
            .find(|event| event.event_type == "checkpoint_restored")
            .expect("checkpoint_restored event");
        assert_eq!(restored_event.payload["tier"], TIER_FILE);
        assert_eq!(
            restored_event.payload["restoreReference"],
            "snapshot:file-7"
        );
        assert_eq!(restored_event.payload["filePaths"][0], "src/Main.kt");
        assert_eq!(restored_event.payload["contentHashes"][0], "sha256:aaa");
    }

    #[test]
    fn restoring_task_tier_restores_project_revision_and_emits_event() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        let manager = CheckpointManager::new(&ledger);
        let metadata = serde_json::json!({ "step": 2, "target": "snap-2" });
        let checkpoint = manager
            .capture_task_checkpoint(
                "p",
                "t",
                "r-2",
                &["ws".to_owned()],
                metadata.clone(),
                Some("preview-2"),
                Some("validation-2"),
                "task checkpoint",
            )
            .expect("task checkpoint");
        promote(&manager, &ledger, &checkpoint.checkpoint_id, "validation-2");

        let restored = manager
            .restore_last_known_good("t")
            .expect("restore")
            .expect("known-good");
        assert_eq!(restored.checkpoint_id, checkpoint.checkpoint_id);

        let events = ledger.events_after("p", 0).expect("events");
        let restored_event = events
            .iter()
            .find(|event| event.event_type == "checkpoint_restored")
            .expect("checkpoint_restored event");
        assert_eq!(restored_event.payload["tier"], TIER_TASK);
        assert_eq!(
            restored_event.payload["restoreReference"],
            metadata.to_string()
        );
        assert_eq!(restored_event.payload["metadataSnapshot"]["step"], 2);
        assert_eq!(restored_event.payload["projectRevision"], "r-2");
        assert_eq!(restored_event.payload["workerWorkspaces"][0], "ws");
        assert_eq!(restored_event.payload["previewRevision"], "preview-2");
        assert_eq!(restored_event.payload["validationSnapshot"], "validation-2");
    }

    #[test]
    fn restoring_an_unresolved_restore_reference_is_refused() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        let now = now_epoch();
        let record = serde_json::json!({
            "id": "cp-task-unresolved",
            "projectId": "p",
            "taskId": "t",
            "tier": TIER_TASK,
            "parentCheckpointId": serde_json::Value::Null,
            "workspaceId": "ws",
            "leaseId": serde_json::Value::Null,
            "revisionReference": "r-9",
            "sourceFingerprint": serde_json::Value::Null,
            "filePaths": [],
            "contentHashes": [],
            "previewRevisionId": serde_json::Value::Null,
            "validationSnapshotId": "validation-9",
            "restoreReference": "",
            "validity": "VALID",
            "knownGood": true,
            "retentionClass": RETENTION_LAST_KNOWN_GOOD,
            "evidenceIds": ["evidence-9"],
            "description": "unresolved restore reference",
            "createdAt": now,
        });
        ledger
            .persist_checkpoint("p", &record, "t", "bad restore")
            .expect("persist");
        let manager = CheckpointManager::new(&ledger);
        let error = manager
            .restore_last_known_good("t")
            .expect_err("an empty restore reference does not resolve");
        assert!(matches!(
            error,
            LedgerError::CheckpointRestoreReferenceUnresolved { .. }
        ));
    }
}
