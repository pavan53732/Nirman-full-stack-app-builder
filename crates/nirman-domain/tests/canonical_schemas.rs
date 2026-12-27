//! Pins `nirman_domain::CANONICAL_SCHEMAS` to the canonical schema document.
//!
//! The registry is only trustworthy when every entry names a schema block that
//! exists in `nirman-schemas.md` and carries that block's owning section. These
//! tests parse the document at test time rather than embedding a copy, so a
//! renamed block, a changed owner line, or a stale registry entry fails here.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use nirman_domain::CANONICAL_SCHEMAS;

/// A schema block discovered in `nirman-schemas.md`.
#[derive(Debug)]
struct DocumentSchema {
    name: String,
    owner_section: String,
}

/// Locate the repository-root schema document from this crate's manifest.
fn schemas_document_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("nirman-schemas.md")
}

/// Parse the group 1 (Build Spec) and group 2 (Technical Architecture) schema
/// blocks from the canonical document.
///
/// A block is a `### <section> <Name>` heading followed by an owner line such as
/// `**Owner:** BS §5.7.3 · **Contract:** ... · **Projected at:** ...`.
/// Group 3 (`### 3.1 CanonicalSchemaRegistry`) is the registry list, not a
/// field block, so it is excluded.
fn parse_document(text: &str) -> Vec<DocumentSchema> {
    let lines: Vec<&str> = text.lines().collect();
    let mut schemas = Vec::new();

    for (index, line) in lines.iter().enumerate() {
        let Some(heading) = line.trim().strip_prefix("### ") else {
            continue;
        };
        let mut pieces = heading.splitn(2, char::is_whitespace);
        let Some(section) = pieces.next() else {
            continue;
        };
        let Some(name) = pieces.next().map(str::trim) else {
            continue;
        };
        if !(section.starts_with("1.") || section.starts_with("2.")) || name.is_empty() {
            continue;
        }

        let owner_line = lines[index + 1..]
            .iter()
            .map(|candidate| candidate.trim())
            .find(|candidate| !candidate.is_empty())
            .unwrap_or_else(|| panic!("schema `{name}` has no owner line"));
        let owner = owner_line.strip_prefix("**Owner:**").unwrap_or_else(|| {
            panic!("schema `{name}` is not immediately followed by an owner line: {owner_line}")
        });
        let owner_section = owner
            .split('·')
            .next()
            .expect("split always yields one piece")
            .trim();

        schemas.push(DocumentSchema {
            name: name.to_owned(),
            owner_section: owner_section.to_owned(),
        });
    }

    schemas
}

/// The canonical schema document with CRLF line endings normalized to `\n`.
///
/// A Windows checkout with `core.autocrlf=true` and no `.gitattributes` rule
/// delivers CRLF bytes; every reader of the document goes through here so the
/// normalization rule is stated once.
fn schemas_document_text() -> String {
    let path = schemas_document_path();
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} is readable: {error}", path.display()));
    text.replace("\r\n", "\n")
}

fn document_schemas() -> Vec<DocumentSchema> {
    let path = schemas_document_path();
    let text = schemas_document_text();
    let schemas = parse_document(&text);
    assert!(
        !schemas.is_empty(),
        "{} contained no canonical schema blocks",
        path.display()
    );
    schemas
}

/// The field names a schema block carries, in document order.
fn block_fields(name: &str) -> Vec<String> {
    let text = schemas_document_text();
    let opening = format!("```text\n{name}\n");
    let start = text
        .find(&opening)
        .unwrap_or_else(|| panic!("nirman-schemas.md has no `{name}` field block"));
    let body = &text[start + opening.len()..];
    let end = body
        .find("```")
        .unwrap_or_else(|| panic!("the `{name}` field block is never closed"));
    body[..end]
        .lines()
        .filter_map(|line| line.strip_prefix("- "))
        .map(|line| line.split([':', ' ']).next().unwrap_or(line).to_owned())
        .collect()
}

/// A canonical block describes a field list; the Rust record that implements it
/// must carry exactly those fields under those names (BS §67.11).
#[test]
fn task_node_rust_record_carries_the_documented_fields() {
    let documented: BTreeSet<String> = block_fields("TaskNode").into_iter().collect();
    assert!(
        documented.contains("quorumCount"),
        "the TaskNode block lost its node-level join threshold (ADR-268)"
    );
    let record = serde_json::to_value(nirman_domain::task_graph::TaskNode::default())
        .expect("TaskNode serializes");
    let implemented: BTreeSet<String> = record
        .as_object()
        .expect("TaskNode serializes to an object")
        .keys()
        .cloned()
        .collect();
    assert_eq!(
        documented, implemented,
        "the TaskNode record and the canonical block disagree on their field set"
    );
}

#[test]
fn registry_entries_match_document_blocks() {
    let document = document_schemas();
    let by_name: BTreeMap<&str, &DocumentSchema> = document
        .iter()
        .map(|schema| (schema.name.as_str(), schema))
        .collect();

    for entry in CANONICAL_SCHEMAS {
        let block = by_name.get(entry.name).unwrap_or_else(|| {
            panic!(
                "registry entry `{}` has no `### 1.x`/`### 2.x` block in nirman-schemas.md",
                entry.name
            )
        });
        assert_eq!(
            block.owner_section, entry.owner_section,
            "registry owner for `{}` differs from its document owner line",
            entry.name
        );
    }
}

#[test]
fn registry_names_are_unique_sorted_and_non_empty() {
    assert!(
        !CANONICAL_SCHEMAS.is_empty(),
        "the canonical schema registry must not be empty"
    );

    let names: Vec<&str> = CANONICAL_SCHEMAS.iter().map(|entry| entry.name).collect();
    let unique: BTreeSet<&str> = names.iter().copied().collect();
    assert_eq!(
        unique.len(),
        names.len(),
        "canonical schema names must be unique: {names:?}"
    );

    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(
        names, sorted,
        "canonical schema registry must be sorted by name"
    );
}

/// The repository root, two levels above this crate's manifest.
fn repository_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// Every `pub struct`/`pub enum` name declared under `dir`, with the file that
/// declares it. Only the first declaration of a name is kept.
fn public_type_names(dir: &Path) -> BTreeMap<String, PathBuf> {
    let mut types = BTreeMap::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            if path.extension().and_then(|extension| extension.to_str()) != Some("rs") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            for line in text.lines() {
                let line = line.trim_start();
                let Some(rest) = line
                    .strip_prefix("pub struct ")
                    .or_else(|| line.strip_prefix("pub enum "))
                else {
                    continue;
                };
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if !name.is_empty() {
                    types.entry(name).or_insert_with(|| path.clone());
                }
            }
        }
    }
    types
}

/// Canonical schema names whose Rust type merely shares the name: it implements
/// a different concept, so registering it would claim an implementation that
/// does not exist.
const NAME_COLLISIONS: &[&str] = &[
    // The Gradle task result of `nirman-android`, not the skill TaskResult
    // (BS §23.9).
    "TaskResult",
    // The internal adapter-variant enum of `nirman-domain`, not the
    // AndroidTechnologyAdapter record (TA §73.10).
    "AndroidTechnologyAdapter",
    // The worker IPC envelope of `nirman-worker-ipc`, not the canonical
    // WorkerMessage (BS §26.2).
    "WorkerMessage",
    // The preview pipeline stage projection of `nirman-preview` — stage, truth
    // label, paintability, and the backing frame stamp — not the durable
    // PreviewSurface record of SCHEMAS §2.6 (TA §10.8).
    "PreviewSurface",
];

#[test]
fn every_canonical_schema_with_a_rust_type_is_registered() {
    let document = document_schemas();
    let document_names: BTreeSet<&str> =
        document.iter().map(|schema| schema.name.as_str()).collect();
    let registry_names: BTreeSet<&str> = CANONICAL_SCHEMAS.iter().map(|entry| entry.name).collect();
    let types = public_type_names(&repository_root().join("crates"));
    assert!(
        !types.is_empty(),
        "no Rust types were found under the repository's crates"
    );

    let mut missing = Vec::new();
    for (name, path) in &types {
        if document_names.contains(name.as_str())
            && !registry_names.contains(name.as_str())
            && !NAME_COLLISIONS.contains(&name.as_str())
        {
            missing.push(format!("{name} ({})", path.display()));
        }
    }
    assert!(
        missing.is_empty(),
        "canonical schemas with a Rust type but no CANONICAL_SCHEMAS entry: {missing:?}"
    );
}

#[test]
fn the_documented_name_collisions_are_real() {
    let document = document_schemas();
    let document_names: BTreeSet<&str> =
        document.iter().map(|schema| schema.name.as_str()).collect();
    let registry_names: BTreeSet<&str> = CANONICAL_SCHEMAS.iter().map(|entry| entry.name).collect();
    let types = public_type_names(&repository_root().join("crates"));

    for name in NAME_COLLISIONS {
        assert!(
            document_names.contains(name),
            "collision `{name}` is no longer a canonical schema"
        );
        assert!(
            types.contains_key(*name),
            "collision `{name}` no longer has a Rust type"
        );
        assert!(
            !registry_names.contains(name),
            "collision `{name}` must not be registered"
        );
    }
}

#[test]
fn registry_contains_the_expected_core_schemas() {
    // Every name here has both a Rust record in this crate and a canonical
    // block in nirman-schemas.md.
    const REQUIRED: &[&str] = &[
        "AndroidConstructionContract",
        "AndroidTechnologyPlan",
        "EnvironmentCapabilityRecord",
        "ExternalEffectRecord",
        "ProviderProfile",
        "ProviderRequestAttempt",
        "UsageRecord",
    ];

    let document = document_schemas();
    let document_names: BTreeSet<&str> =
        document.iter().map(|schema| schema.name.as_str()).collect();
    let registry_names: BTreeSet<&str> = CANONICAL_SCHEMAS.iter().map(|entry| entry.name).collect();

    for name in REQUIRED {
        assert!(
            document_names.contains(name),
            "required schema `{name}` is missing from nirman-schemas.md"
        );
        assert!(
            registry_names.contains(name),
            "required schema `{name}` is missing from CANONICAL_SCHEMAS"
        );
    }
}
