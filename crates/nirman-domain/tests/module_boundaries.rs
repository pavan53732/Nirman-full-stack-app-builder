//! M0 module-boundary check (development plan M0, "Repository layout";
//! TA §57.1, §3.5, ADR-222).
//!
//! The check reads the workspace manifests directly, so it fails the local
//! `cargo test --workspace` gate on a forbidden dependency edge, a missing or
//! extra crate, or a binary that links outside its row. It holds no authority;
//! it is a repository-hygiene test.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Every crate of TA §57.1, mapped to the crates it may depend on.
const ALLOWED: &[(&str, &[&str])] = &[
    ("nirman-domain", &[]),
    ("nirman-ipc", &["nirman-domain"]),
    ("nirman-policy", &["nirman-domain"]),
    (
        "nirman-control-plane",
        &[
            "nirman-domain",
            "nirman-ipc",
            "nirman-policy",
            "nirman-evidence",
        ],
    ),
    ("nirman-evidence", &["nirman-domain"]),
    ("nirman-provider", &["nirman-domain", "nirman-policy"]),
    (
        "nirman-context",
        &["nirman-domain", "nirman-control-plane", "nirman-evidence"],
    ),
    ("nirman-worker-ipc", &["nirman-domain"]),
    (
        "nirman-kernel",
        &[
            "nirman-domain",
            "nirman-policy",
            "nirman-control-plane",
            "nirman-worker-ipc",
            "nirman-provider",
            "nirman-context",
            "nirman-evidence",
        ],
    ),
    ("nirman-agents", &["nirman-domain", "nirman-worker-ipc"]),
    (
        "nirman-android",
        &["nirman-domain", "nirman-policy", "nirman-evidence"],
    ),
    (
        "nirman-preview",
        &["nirman-domain", "nirman-android", "nirman-evidence"],
    ),
    (
        "nirman-artifacts",
        &["nirman-domain", "nirman-evidence", "nirman-policy"],
    ),
    ("nirman-skills", &["nirman-domain", "nirman-policy"]),
    (
        "nirman-supervisor",
        &[
            "nirman-domain",
            "nirman-ipc",
            "nirman-policy",
            "nirman-control-plane",
            "nirman-evidence",
            "nirman-provider",
            "nirman-context",
            "nirman-worker-ipc",
            "nirman-kernel",
            "nirman-android",
            "nirman-preview",
            "nirman-artifacts",
            "nirman-skills",
        ],
    ),
    (
        "nirman-worker",
        &["nirman-domain", "nirman-worker-ipc", "nirman-agents"],
    ),
];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("workspace root resolves")
}

/// Return the crate names listed in the workspace `members` array.
fn workspace_members(manifest: &str) -> BTreeSet<String> {
    let mut members = BTreeSet::new();
    let mut in_members = false;
    for raw in manifest.lines() {
        let line = raw.trim();
        if !in_members {
            if line.starts_with("members =") {
                in_members = true;
                // Members may also be written on the same line.
                if let Some(rest) = line.split_once('[').map(|(_, r)| r) {
                    collect_quoted(rest, &mut members);
                }
            }
            continue;
        }
        if line.starts_with(']') {
            break;
        }
        collect_quoted(line, &mut members);
    }
    members
        .into_iter()
        .map(|path| path.rsplit('/').next().unwrap_or(path.as_str()).to_owned())
        .collect()
}

fn collect_quoted(line: &str, out: &mut BTreeSet<String>) {
    for part in line.split('"').skip(1).step_by(2) {
        let name = part.trim();
        if !name.is_empty() {
            out.insert(name.to_owned());
        }
    }
}

/// Return the dependency names declared in the `[dependencies]` table.
fn declared_dependencies(manifest: &str) -> BTreeSet<String> {
    let mut deps = BTreeSet::new();
    let mut in_deps = false;
    for raw in manifest.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_deps = line == "[dependencies]";
            continue;
        }
        if !in_deps || line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, _)) = line.split_once('=') {
            deps.insert(key.trim().to_owned());
        }
    }
    deps
}

#[test]
fn workspace_declares_exactly_the_canonical_crates() {
    let root = workspace_root();
    let manifest = fs::read_to_string(root.join("Cargo.toml")).expect("workspace manifest exists");
    let declared: BTreeSet<String> = workspace_members(&manifest);
    let expected: BTreeSet<String> = ALLOWED.iter().map(|(n, _)| (*n).to_owned()).collect();

    let mut missing = Vec::new();
    for name in &expected {
        if !declared.contains(name) {
            missing.push(name.clone());
        }
    }
    assert!(
        missing.is_empty(),
        "crates missing from workspace: {missing:?}"
    );

    let unknown: Vec<_> = declared.difference(&expected).cloned().collect();
    assert!(unknown.is_empty(), "crates outside TA §57.1: {unknown:?}");
}

#[test]
fn dependency_edges_respect_the_authority_table() {
    let root = workspace_root();
    for (name, allowed) in ALLOWED {
        let manifest_path = root.join("crates").join(name).join("Cargo.toml");
        let manifest = fs::read_to_string(&manifest_path)
            .unwrap_or_else(|e| panic!("{} is readable: {e}", manifest_path.display()));
        for dep in declared_dependencies(&manifest) {
            if dep.starts_with("nirman-") {
                assert!(
                    allowed.contains(&dep.as_str()),
                    "{name} must not depend on {dep} (TA §57.1)"
                );
            }
        }
    }
}

#[test]
fn exactly_two_binaries_exist_with_the_canonical_names() {
    let root = workspace_root();
    let mut binaries = Vec::new();
    for entry in fs::read_dir(root.join("crates")).expect("crates/ exists") {
        let dir = entry.expect("dir entry").path();
        if !dir.is_dir() {
            continue;
        }
        let manifest = fs::read_to_string(dir.join("Cargo.toml")).unwrap_or_default();
        if manifest.contains("[[bin]]") {
            let name = manifest
                .lines()
                .skip_while(|l| !l.trim().starts_with("[[bin]]"))
                .find_map(|l| l.trim().strip_prefix("name = "))
                .map(|v| v.trim().trim_matches('"').to_owned())
                .unwrap_or_default();
            binaries.push(name);
        }
    }
    binaries.sort();
    assert_eq!(
        binaries,
        vec!["NirmanSupervisor".to_owned(), "NirmanWorker".to_owned()],
        "TA §57.1 fixes exactly two binaries"
    );
}
