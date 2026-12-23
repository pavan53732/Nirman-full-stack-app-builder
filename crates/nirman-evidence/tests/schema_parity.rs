//! Field-for-field parity with the canonical schema blocks.
//!
//! The schema document is parsed at test time, so a field added to, removed
//! from, or renamed in either side fails this test. The exhaustive
//! destructuring assertions additionally fail to compile when the Rust
//! structs stop matching the field list.

use nirman_evidence::{EvidenceDependency, EvidenceRecord};

const EVIDENCE_RECORD_FIELDS: &[&str] = &[
    "evidence_id",
    "task_id",
    "node_id",
    "type",
    "command_or_source",
    "inputs_hash",
    "output_path",
    "result",
    "exit_code",
    "artifact_references",
    "captured_at",
    "reproducibility_status",
    "source_event_id",
    "operation_id",
    "session_id",
    "project_revision",
    "checkpoint_id",
    "artifact_id",
    "preview_revision_id",
    "device_identity",
    "toolchain_lock_id",
    "environment_identity_id",
    "validation_policy_version",
    "freshness_interval",
    "dependency_ids",
    "supersedes",
    "superseded_by",
    "invalidation_reason",
];

const EVIDENCE_DEPENDENCY_FIELDS: &[&str] = &[
    "dependency_id",
    "evidence_id",
    "dependency_type",
    "dependency_identity",
    "valid_from_event_id",
    "invalidated_by_event_id",
    "invalidation_reason",
];

fn canonical_fields(schema_name: &str) -> Vec<String> {
    // The document may be checked out with CRLF line endings.
    let document = include_str!("../../../nirman-schemas.md").replace("\r\n", "\n");
    let marker = format!("```text\n{schema_name}\n");
    let start = document
        .find(&marker)
        .unwrap_or_else(|| panic!("{schema_name} schema block"))
        + marker.len();
    let end = start
        + document[start..]
            .find("```")
            .unwrap_or_else(|| panic!("{schema_name} closing fence"));
    document[start..end]
        .lines()
        .filter_map(|line| line.strip_prefix("- "))
        .map(canonical_field_name)
        .collect()
}

fn canonical_field_name(field: &str) -> String {
    let head = field.split(':').next().unwrap_or(field).trim();
    let spaced = head.replace(' ', "_");
    let mut name = String::new();
    for character in spaced.chars() {
        if character.is_ascii_uppercase() {
            if !name.is_empty() && !name.ends_with('_') {
                name.push('_');
            }
            name.push(character.to_ascii_lowercase());
        } else {
            name.push(character);
        }
    }
    name
}

fn assert_record_shape(record: EvidenceRecord) {
    let EvidenceRecord {
        evidence_id: _,
        task_id: _,
        node_id: _,
        r#type: _,
        command_or_source: _,
        inputs_hash: _,
        output_path: _,
        result: _,
        exit_code: _,
        artifact_references: _,
        captured_at: _,
        reproducibility_status: _,
        source_event_id: _,
        operation_id: _,
        session_id: _,
        project_revision: _,
        checkpoint_id: _,
        artifact_id: _,
        preview_revision_id: _,
        device_identity: _,
        toolchain_lock_id: _,
        environment_identity_id: _,
        validation_policy_version: _,
        freshness_interval: _,
        dependency_ids: _,
        supersedes: _,
        superseded_by: _,
        invalidation_reason: _,
    } = record;
}

fn assert_dependency_shape(dependency: EvidenceDependency) {
    let EvidenceDependency {
        dependency_id: _,
        evidence_id: _,
        dependency_type: _,
        dependency_identity: _,
        valid_from_event_id: _,
        invalidated_by_event_id: _,
        invalidation_reason: _,
    } = dependency;
}

#[test]
fn evidence_record_matches_the_canonical_schema() {
    let canonical = canonical_fields("EvidenceRecord");
    assert_eq!(canonical.len(), 28);
    assert_eq!(
        canonical,
        EVIDENCE_RECORD_FIELDS
            .iter()
            .map(|field| (*field).to_string())
            .collect::<Vec<_>>()
    );

    let record = EvidenceRecord::from_observation(
        nirman_domain::ids::EvidenceId::new("a"),
        nirman_domain::ids::TaskId::new("task-1"),
        "node-1",
        nirman_evidence::EvidenceType::CommandResult,
        nirman_evidence::CommandOrSource::command("cargo test"),
        nirman_evidence::EvidenceResult::Passed,
        nirman_evidence::EvidenceCaptureContext::new(
            "event-a",
            "operation-1",
            "session-1",
            "revision-1",
            "policy-1",
            "inputs-hash-1",
        ),
    )
    .expect("valid record");
    assert_record_shape(record);
}

#[test]
fn evidence_dependency_matches_the_canonical_schema() {
    let canonical = canonical_fields("EvidenceDependency");
    assert_eq!(
        canonical,
        EVIDENCE_DEPENDENCY_FIELDS
            .iter()
            .map(|field| (*field).to_string())
            .collect::<Vec<_>>()
    );

    let dependency = EvidenceDependency::new(
        nirman_evidence::EvidenceDependencyId::new("dep-a"),
        nirman_domain::ids::EvidenceId::new("a"),
        nirman_evidence::DependencyType::Source,
        "rev-1",
        "event-1",
    );
    assert_dependency_shape(dependency);
}
