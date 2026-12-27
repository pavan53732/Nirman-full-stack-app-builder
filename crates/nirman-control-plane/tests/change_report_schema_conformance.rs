//! The durable `ChangeReportRecord` row must carry exactly the fields the
//! canonical block declares (schemas §1.74; BS §83.1; AGENTS.md §1.1).
//!
//! `registry_entries_match_document_blocks` in `nirman-domain` only checks that
//! a schema's name and owner section agree, so a column added to the row
//! without a matching field in the block drifts silently — which is how
//! `project_id` and `project_revision_before` were persisted before the block
//! named them. This test closes that gap at field granularity.

use std::path::PathBuf;

use nirman_control_plane::change_intelligence::ChangeReportRecordRow;

/// The canonical schema document, two directories above the crate.
fn schemas_document_text() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("nirman-schemas.md");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

/// The ` - field: type` lines of the `ChangeReportRecord` fenced block, reduced
/// to their camelCase names.
fn documented_fields() -> Vec<String> {
    // The canonical document is checked out with CRLF line endings; normalise
    // them so the block markers below are line-ending independent.
    let text = schemas_document_text().replace("\r\n", "\n");
    let opening = "```text\nChangeReportRecord\n";
    let start = text
        .find(opening)
        .unwrap_or_else(|| {
            panic!("nirman-schemas.md has no `ChangeReportRecord` field block")
        })
        + opening.len();
    let body = &text[start..];
    let end = body
        .find("```")
        .expect("the `ChangeReportRecord` block is not closed");
    body[..end]
        .lines()
        .filter_map(|line| line.strip_prefix("- "))
        .map(|line| {
            line.split(':')
                .next()
                .unwrap_or(line)
                .trim()
                .trim_end_matches(',')
                .to_owned()
        })
        .filter(|name| !name.is_empty())
        .collect()
}

/// camelCase to the snake_case the Rust record uses.
fn snake_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for (index, character) in name.chars().enumerate() {
        if character.is_uppercase() {
            if index > 0 {
                out.push('_');
            }
            out.extend(character.to_lowercase());
        } else {
            out.push(character);
        }
    }
    out
}

/// Every field of the record, in declaration order.
fn implemented_fields() -> Vec<String> {
    let record = ChangeReportRecordRow::default();
    let ChangeReportRecordRow {
        record_id,
        transaction_id,
        project_id,
        project_revision_before,
        project_revision_after,
        status,
        report_json,
        failure_diagnostics,
        created_at,
        updated_at,
    } = record;
    // Naming each field makes this test fail to compile when one is added,
    // removed, or renamed, rather than silently widening what it accepts.
    let _ = (
        &record_id,
        &transaction_id,
        &project_id,
        &project_revision_before,
        &project_revision_after,
        &status,
        &report_json,
        &failure_diagnostics,
        &created_at,
        &updated_at,
    );
    vec![
        "record_id".to_owned(),
        "transaction_id".to_owned(),
        "project_id".to_owned(),
        "project_revision_before".to_owned(),
        "project_revision_after".to_owned(),
        "status".to_owned(),
        "report".to_owned(),
        "failure_diagnostics".to_owned(),
        "created_at".to_owned(),
        "updated_at".to_owned(),
    ]
}

#[test]
fn change_report_record_row_matches_the_schema_block() {
    let documented: Vec<String> = documented_fields().iter().map(|n| snake_case(n)).collect();
    let implemented = implemented_fields();

    assert_eq!(
        documented, implemented,
        "the `ChangeReportRecord` block and the durable row disagree on their field set"
    );
}
