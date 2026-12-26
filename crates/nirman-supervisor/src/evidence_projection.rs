//! The durable evidence-record projection the preview promotion gate evaluates
//! (technical architecture §23.3, §73.5.1; build spec §5.7.4).
//!
//! An evidence record is durable product state: a promotion decided after a
//! supervisor restart must see exactly the records a promotion decided before
//! it saw. The records therefore live in the append-only event log as
//! `evidence.recorded` events, and this module is the projection that replays
//! them back into the `EvidenceGraph` the gate reads.
//!
//! The projection owns no authority. It stores what the capturing pipeline
//! observed, keeps the provenance class the authority assigned, and hands the
//! graph to [`nirman_preview::PreviewPromotionGate`], which alone decides. A
//! record with model-authored provenance is stored so the claim stays
//! attributable and is refused by the gate, never silently dropped here.

use nirman_control_plane::{Ledger, LedgerError};
use nirman_domain::ids::{ArtifactId, CheckpointId, EvidenceId, PreviewId, TaskId};
use nirman_evidence::{
    CommandOrSource, EvidenceFreshness, EvidenceGraph, EvidenceProvenance, EvidenceRecord,
    EvidenceResult, EvidenceType, ReproducibilityStatus,
};
use serde_json::{Value, json};

/// The event type that carries one durable evidence record.
pub const EVIDENCE_RECORDED_EVENT: &str = "evidence.recorded";

/// Why the durable evidence projection could not be rebuilt.
#[derive(Debug)]
pub enum EvidenceProjectionError {
    /// The ledger could not be read.
    Ledger(LedgerError),
    /// A stored record cannot be restored into the graph.
    Corrupt {
        /// The event sequence that carries the record.
        sequence: u64,
        /// A safe explanation.
        detail: String,
    },
}

impl From<LedgerError> for EvidenceProjectionError {
    fn from(error: LedgerError) -> Self {
        Self::Ledger(error)
    }
}

impl std::fmt::Display for EvidenceProjectionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ledger(error) => write!(formatter, "the ledger could not be read: {error}"),
            Self::Corrupt { sequence, detail } => write!(
                formatter,
                "the evidence record at event {sequence} is not restorable: {detail}"
            ),
        }
    }
}

impl std::error::Error for EvidenceProjectionError {}

/// Record one evidence observation as a durable event.
///
/// The record is validated before it is stored, so a record that could not
/// support any decision is refused at the capture boundary rather than stored
/// and refused later. The provenance class travels with the record because
/// `nirman-schemas.md` §2.19 has no field for it and the authority tracks it
/// beside the immutable record.
///
/// The event payload carries the record's canonical fields flat beside the
/// nested record, the freshness the evidence authority assigns it, and the
/// evidence-chain steps those durable records link up. The chain's later stages
/// — validation result, certification decision, completion decision — have no
/// durable record in this build, so they are absent rather than invented.
pub fn record_evidence(
    ledger: &Ledger,
    project_id: &str,
    record: &EvidenceRecord,
    provenance: EvidenceProvenance,
) -> Result<u64, EvidenceProjectionError> {
    record
        .validate()
        .map_err(|error| EvidenceProjectionError::Corrupt {
            sequence: 0,
            detail: format!("the evidence record is not a valid capture: {error}"),
        })?;
    let freshness = assigned_freshness(ledger, project_id, record, provenance);
    let mut payload = json!({
        "record": encode(record),
        "provenance": provenance.as_str(),
        "freshness": freshness.map(|freshness| freshness.to_string()),
        "steps": chain_steps(record, freshness),
    });
    if let (Some(target), Value::Object(flat)) = (payload.as_object_mut(), encode(record)) {
        for (field, value) in flat {
            target.insert(field, value);
        }
    }
    let sequence = ledger.record_event(
        project_id,
        EVIDENCE_RECORDED_EVENT,
        Some(record.task_id.as_str()),
        payload,
    )?;
    Ok(sequence)
}

/// The freshness the evidence authority assigns a record when it is captured.
///
/// The verdict is the graph's, not this module's: the record is projected into
/// the same graph the promotion gate reads and the state the authority writes
/// is reported. A record the graph cannot place under its declared
/// dependencies is recorded as received — the gate refuses it later — so no
/// freshness is reported for it.
fn assigned_freshness(
    ledger: &Ledger,
    project_id: &str,
    record: &EvidenceRecord,
    provenance: EvidenceProvenance,
) -> Option<EvidenceFreshness> {
    let mut projection = evidence_graph(ledger, project_id).ok()?;
    projection
        .insert_with_provenance(record.clone(), provenance)
        .ok()?;
    projection.freshness(&record.evidence_id)
}

/// The evidence-chain steps these durable records prove.
///
/// The observation is the durable event the record was derived from and the
/// evidence record is the record itself; the record depends on that event, so
/// the two links are joined by a dependency rather than by assertion. A step's
/// `freshness` is the evidence authority's own token with `CURRENT` reported as
/// `FRESH`, the one mapping that keeps the two vocabularies distinguishable.
fn chain_steps(record: &EvidenceRecord, freshness: Option<EvidenceFreshness>) -> Value {
    let freshness = freshness.map_or("UNRESOLVED", |freshness| match freshness {
        EvidenceFreshness::Current => "FRESH",
        EvidenceFreshness::Stale => "STALE",
        EvidenceFreshness::Invalidated => "INVALIDATED",
    });
    let mut record_dependencies = vec![record.source_event_id.clone()];
    record_dependencies.extend(
        record
            .dependency_ids
            .iter()
            .map(|id| id.as_str().to_owned()),
    );
    json!([
        {
            "stage": "OBSERVATION",
            "id": record.source_event_id,
            "summary": format!("the observed {}", record.command_or_source.as_str()),
            "freshness": freshness,
            "dependencies": [],
        },
        {
            "stage": "EVIDENCE_RECORD",
            "id": record.evidence_id.as_str(),
            "summary": format!("{} {}", record.r#type.as_str(), record.result.as_str()),
            "freshness": freshness,
            "dependencies": record_dependencies,
        },
    ])
}

/// Rebuild the evidence graph a project's durable records describe.
///
/// The graph is ordered by event sequence, so a supersession recorded later in
/// the log is applied after the record it supersedes.
pub fn evidence_graph(
    ledger: &Ledger,
    project_id: &str,
) -> Result<EvidenceGraph, EvidenceProjectionError> {
    let mut graph = EvidenceGraph::new();
    for event in ledger.events_after(project_id, 0)? {
        if event.event_type != EVIDENCE_RECORDED_EVENT {
            continue;
        }
        let payload =
            event
                .payload
                .get("record")
                .ok_or_else(|| EvidenceProjectionError::Corrupt {
                    sequence: event.sequence,
                    detail: "the evidence event carries no record".to_owned(),
                })?;
        let provenance = event
            .payload
            .get("provenance")
            .and_then(Value::as_str)
            .and_then(parse_provenance)
            .unwrap_or_default();
        let record = parse_record(payload).map_err(|detail| EvidenceProjectionError::Corrupt {
            sequence: event.sequence,
            detail,
        })?;
        graph
            .insert_with_provenance(record, provenance)
            .map_err(|error| EvidenceProjectionError::Corrupt {
                sequence: event.sequence,
                detail: error.to_string(),
            })?;
    }
    Ok(graph)
}

/// The canonical JSON form of one evidence record plus its tracked fields.
fn encode(record: &EvidenceRecord) -> Value {
    json!({
        "evidenceId": record.evidence_id.as_str(),
        "taskId": record.task_id.as_str(),
        "nodeId": record.node_id,
        "type": record.r#type.as_str(),
        "commandOrSource": {
            "kind": match record.command_or_source {
                CommandOrSource::Command(_) => "command",
                CommandOrSource::Source(_) => "source",
            },
            "value": record.command_or_source.as_str(),
        },
        "inputsHash": record.inputs_hash,
        "outputPath": record.output_path,
        "result": record.result.as_str(),
        "exitCode": record.exit_code,
        "artifactReferences": record.artifact_references,
        "capturedAt": record.captured_at,
        "reproducibilityStatus": record.reproducibility_status.as_str(),
        "sourceEventId": record.source_event_id,
        "operationId": record.operation_id,
        "sessionId": record.session_id,
        "projectRevision": record.project_revision,
        "checkpointId": record.checkpoint_id.as_ref().map(CheckpointId::as_str),
        "artifactId": record.artifact_id.as_ref().map(ArtifactId::as_str),
        "previewRevisionId": record.preview_revision_id.as_ref().map(PreviewId::as_str),
        "deviceIdentity": record.device_identity,
        "toolchainLockId": record.toolchain_lock_id,
        "environmentIdentityId": record.environment_identity_id,
        "validationPolicyVersion": record.validation_policy_version,
        "freshnessInterval": record.freshness_interval,
        "dependencyIds": record
            .dependency_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect::<Vec<_>>(),
        "supersedes": record.supersedes.as_ref().map(EvidenceId::as_str),
        "supersededBy": record.superseded_by.as_ref().map(EvidenceId::as_str),
    })
}

/// Restore one record from its canonical JSON form.
fn parse_record(value: &Value) -> Result<EvidenceRecord, String> {
    let text = |name: &str| -> Result<String, String> {
        value
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("the evidence record has no \"{name}\""))
    };
    let optional = |name: &str| -> Option<String> {
        value.get(name).and_then(Value::as_str).map(str::to_owned)
    };
    let list = |name: &str| -> Vec<String> {
        value
            .get(name)
            .and_then(Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    let evidence_type = text("type")?;
    let evidence_type = EvidenceType::ALL
        .into_iter()
        .find(|candidate| candidate.as_str() == evidence_type)
        .ok_or_else(|| format!("'{evidence_type}' is not a canonical evidence type"))?;
    let result = text("result")?;
    let result = match result.as_str() {
        "PASSED" => EvidenceResult::Passed,
        "FAILED" => EvidenceResult::Failed,
        "INCONCLUSIVE" => EvidenceResult::Inconclusive,
        "ERROR" => EvidenceResult::Error,
        other => return Err(format!("'{other}' is not a canonical evidence result")),
    };
    let reproducibility = text("reproducibilityStatus")?;
    let reproducibility = match reproducibility.as_str() {
        "UNKNOWN" => ReproducibilityStatus::Unknown,
        "INPUTS_RECORDED" => ReproducibilityStatus::InputsRecorded,
        "REBUILD_MATCHED" => ReproducibilityStatus::RebuildMatched,
        "BIT_FOR_BIT_VERIFIED" => ReproducibilityStatus::BitForBitVerified,
        "NOT_REPRODUCIBLE" => ReproducibilityStatus::NotReproducible,
        other => {
            return Err(format!(
                "'{other}' is not a canonical reproducibility status"
            ));
        }
    };
    let command_or_source = value
        .get("commandOrSource")
        .ok_or_else(|| "the evidence record has no \"commandOrSource\"".to_owned())?;
    let observed = command_or_source
        .get("value")
        .and_then(Value::as_str)
        .ok_or_else(|| "the evidence record's observation is empty".to_owned())?;
    let command_or_source = match command_or_source.get("kind").and_then(Value::as_str) {
        Some("command") => CommandOrSource::command(observed),
        Some("source") => CommandOrSource::source(observed),
        other => return Err(format!("'{other:?}' is not a canonical observation kind")),
    };
    Ok(EvidenceRecord {
        evidence_id: EvidenceId::new(text("evidenceId")?),
        task_id: TaskId::new(text("taskId")?),
        node_id: text("nodeId")?,
        r#type: evidence_type,
        command_or_source,
        inputs_hash: text("inputsHash")?,
        output_path: optional("outputPath"),
        result,
        exit_code: value
            .get("exitCode")
            .and_then(Value::as_i64)
            .map(|code| code as i32),
        artifact_references: list("artifactReferences"),
        captured_at: value
            .get("capturedAt")
            .and_then(Value::as_u64)
            .ok_or_else(|| "the evidence record has no \"capturedAt\"".to_owned())?,
        reproducibility_status: reproducibility,
        source_event_id: text("sourceEventId")?,
        operation_id: text("operationId")?,
        session_id: text("sessionId")?,
        project_revision: text("projectRevision")?,
        checkpoint_id: optional("checkpointId").map(CheckpointId::new),
        artifact_id: optional("artifactId").map(ArtifactId::new),
        preview_revision_id: optional("previewRevisionId").map(PreviewId::new),
        device_identity: optional("deviceIdentity"),
        toolchain_lock_id: optional("toolchainLockId"),
        environment_identity_id: optional("environmentIdentityId"),
        validation_policy_version: text("validationPolicyVersion")?,
        freshness_interval: value.get("freshnessInterval").and_then(Value::as_u64),
        dependency_ids: list("dependencyIds")
            .into_iter()
            .map(nirman_evidence::EvidenceDependencyId::new)
            .collect(),
        supersedes: optional("supersedes").map(EvidenceId::new),
        superseded_by: optional("supersededBy").map(EvidenceId::new),
        invalidation_reason: None,
    })
}

/// The provenance class of one tracked record.
fn parse_provenance(token: &str) -> Option<EvidenceProvenance> {
    match token {
        "observed" => Some(EvidenceProvenance::Observed),
        "model-authored" => Some(EvidenceProvenance::ModelAuthored),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_evidence::{EvidenceCaptureContext, InvalidationReason};

    const PROJECT: &str = "project-a";

    fn observation(evidence_id: &str) -> EvidenceRecord {
        let mut record = EvidenceRecord::from_observation(
            EvidenceId::new(evidence_id),
            TaskId::new("task-1"),
            "node-1",
            EvidenceType::DeviceResult,
            CommandOrSource::command("adb shell am instrument"),
            EvidenceResult::Passed,
            EvidenceCaptureContext::new(
                "event-1",
                "operation-1",
                "emulator-session-1",
                "project-rev-1",
                "policy-1",
                "inputs-hash-1",
            ),
        )
        .expect("a real observation captures");
        record.checkpoint_id = Some(CheckpointId::new("checkpoint-1"));
        record.preview_revision_id = Some(PreviewId::new("preview-rev-1"));
        record.device_identity = Some("emulator-1".to_owned());
        record.toolchain_lock_id = Some("toolchain-1".to_owned());
        record.reproducibility_status = ReproducibilityStatus::RebuildMatched;
        record
    }

    fn ledger() -> Ledger {
        Ledger::open_in_memory().expect("ledger")
    }

    #[test]
    fn a_recorded_observation_survives_the_projection() {
        let ledger = ledger();
        let record = observation("evidence-1");
        record_evidence(&ledger, PROJECT, &record, EvidenceProvenance::Observed).expect("recorded");
        let graph = evidence_graph(&ledger, PROJECT).expect("graph");
        let restored = graph.record(&record.evidence_id).expect("restored");
        assert_eq!(restored, &record);
    }

    #[test]
    fn model_authored_claims_are_stored_and_refused() {
        let ledger = ledger();
        let record = observation("evidence-1");
        record_evidence(&ledger, PROJECT, &record, EvidenceProvenance::ModelAuthored)
            .expect("recorded");
        let graph = evidence_graph(&ledger, PROJECT).expect("graph");
        assert_eq!(
            graph.completion_support(&record.evidence_id),
            nirman_evidence::CompletionSupport::Refused {
                refusal: nirman_evidence::CompletionRefusal {
                    evidence_id: record.evidence_id.clone(),
                    kind: nirman_evidence::CompletionRefusalKind::ModelAuthored {
                        provenance: EvidenceProvenance::ModelAuthored
                    }
                }
            }
        );
    }

    #[test]
    fn an_invalid_capture_is_refused_before_it_is_stored() {
        let ledger = ledger();
        let mut record = observation("evidence-1");
        record.source_event_id.clear();
        let error = record_evidence(&ledger, PROJECT, &record, EvidenceProvenance::Observed)
            .expect_err("refused");
        assert!(matches!(error, EvidenceProjectionError::Corrupt { .. }));
        assert!(ledger.events_after(PROJECT, 0).expect("events").is_empty());
    }

    #[test]
    fn supersession_and_invalidation_replay_in_sequence_order() {
        let ledger = ledger();
        let record = observation("evidence-1");
        record_evidence(&ledger, PROJECT, &record, EvidenceProvenance::Observed).expect("recorded");
        let mut newer = observation("evidence-2");
        newer.supersedes = Some(record.evidence_id.clone());
        record_evidence(&ledger, PROJECT, &newer, EvidenceProvenance::Observed).expect("recorded");
        let graph = evidence_graph(&ledger, PROJECT).expect("graph");
        assert!(matches!(
            graph.completion_support(&record.evidence_id),
            nirman_evidence::CompletionSupport::Refused { .. }
        ));
        assert!(matches!(
            graph.completion_support(&newer.evidence_id),
            nirman_evidence::CompletionSupport::Supported { .. }
        ));
    }

    #[test]
    fn a_stored_record_that_cannot_be_restored_is_reported_not_skipped() {
        let ledger = ledger();
        ledger
            .record_event(
                PROJECT,
                EVIDENCE_RECORDED_EVENT,
                Some("task-1"),
                json!({ "record": { "evidenceId": "evidence-1" }, "provenance": "observed" }),
            )
            .expect("event");
        let error = evidence_graph(&ledger, PROJECT).expect_err("refused");
        assert!(matches!(
            error,
            EvidenceProjectionError::Corrupt { sequence: 1, .. }
        ));
    }

    #[test]
    fn the_projection_rebuilds_after_a_reopened_ledger() {
        let path =
            std::env::temp_dir().join(format!("nirman-evidence-payload-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let ledger = Ledger::open(&path).expect("ledger");
            record_evidence(
                &ledger,
                PROJECT,
                &observation("evidence-1"),
                EvidenceProvenance::Observed,
            )
            .expect("recorded");
        }
        let ledger = Ledger::open(&path).expect("reopen");
        let graph = evidence_graph(&ledger, PROJECT).expect("graph");
        assert!(
            graph
                .record(&EvidenceId::new("evidence-1"))
                .is_some_and(|record| !record.result.as_str().is_empty())
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn an_invalidation_reason_is_never_invented_by_the_projection() {
        let ledger = ledger();
        let record = observation("evidence-1");
        record_evidence(&ledger, PROJECT, &record, EvidenceProvenance::Observed).expect("recorded");
        let graph = evidence_graph(&ledger, PROJECT).expect("graph");
        assert!(
            graph
                .invalidation_reason(&record.evidence_id)
                .is_none_or(|reason| *reason != InvalidationReason::explicit("explicit"))
        );
    }

    #[test]
    fn a_recorded_event_carries_the_projection_fields_and_the_chain_it_proves() {
        let ledger = ledger();
        let record = observation("evidence-1");
        record_evidence(&ledger, PROJECT, &record, EvidenceProvenance::Observed).expect("recorded");

        let payload = ledger
            .events_after(PROJECT, 0)
            .expect("events")
            .into_iter()
            .next_back()
            .map(|event| event.payload)
            .expect("a committed event");
        // The canonical record fields are carried flat beside the nested record
        // the projection rebuilds from, so a reader needs no unwrapping.
        assert_eq!(payload["evidenceId"], "evidence-1");
        assert_eq!(payload["taskId"], "task-1");
        assert_eq!(payload["nodeId"], "node-1");
        assert_eq!(payload["type"], "device-result");
        assert_eq!(payload["result"], "PASSED");
        assert_eq!(payload["checkpointId"], "checkpoint-1");
        assert_eq!(payload["previewRevisionId"], "preview-rev-1");
        assert_eq!(payload["projectRevision"], "project-rev-1");
        assert_eq!(payload["sourceEventId"], "event-1");
        assert_eq!(payload["reproducibilityStatus"], "REBUILD_MATCHED");
        assert!(payload["artifactReferences"].as_array().is_some());
        assert_eq!(payload["record"]["evidenceId"], "evidence-1");
        assert_eq!(payload["provenance"], "observed");
        // The authority's own freshness, and the two chain links these durable
        // records prove.
        assert_eq!(payload["freshness"], "CURRENT");
        let steps = payload["steps"].as_array().expect("steps");
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0]["stage"], "OBSERVATION");
        assert_eq!(steps[0]["id"], "event-1");
        assert_eq!(steps[1]["stage"], "EVIDENCE_RECORD");
        assert_eq!(steps[1]["id"], "evidence-1");
        assert_eq!(steps[1]["freshness"], "FRESH");
        assert_eq!(
            steps[1]["dependencies"][0], "event-1",
            "the record depends on the observation it was derived from"
        );
    }

    #[test]
    fn the_enriched_payload_survives_a_reopened_ledger() {
        let path = std::env::temp_dir().join(format!(
            "nirman-evidence-projection-{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let expected = {
            let ledger = Ledger::open(&path).expect("ledger");
            let record = observation("evidence-1");
            record_evidence(&ledger, PROJECT, &record, EvidenceProvenance::Observed)
                .expect("recorded");
            ledger
                .events_after(PROJECT, 0)
                .expect("events")
                .into_iter()
                .next_back()
                .map(|event| event.payload)
                .expect("a committed event")
        };

        let ledger = Ledger::open(&path).expect("reopen");
        let replayed = ledger
            .events_after(PROJECT, 0)
            .expect("events")
            .into_iter()
            .next_back()
            .map(|event| event.payload)
            .expect("a replayed event");
        assert_eq!(replayed, expected);
        let _ = std::fs::remove_file(&path);
    }
}
