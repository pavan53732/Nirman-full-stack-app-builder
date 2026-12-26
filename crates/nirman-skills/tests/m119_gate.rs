//! M119 exit-gate checks over the shipped built-in skill packages.
//!
//! The expected host load set is recomputed from the manifests on disk, never
//! from a hardcoded prose count, so adding or removing a shipped skill moves
//! the expectation with it.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use nirman_skills::{
    AdmissionDecision, CapabilityState, EnvironmentCapabilityRecord, SkillInvocationError,
    SkillInvocationRecord, SkillLedger, SkillManifest, SkillPackage, SkillScope,
    SkillSelectionRequest, SkillSelector, SkillsRegistry,
};

fn manifest_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(nirman_skills::MANIFEST_ROOT)
}

/// Every `skill.json` below `root`, in deterministic order.
fn manifest_files(root: &Path) -> Vec<PathBuf> {
    fn walk(directory: &Path, out: &mut Vec<PathBuf>) {
        let mut entries: Vec<PathBuf> = fs::read_dir(directory)
            .expect("read skills directory")
            .map(|entry| entry.expect("read skills entry").path())
            .collect();
        entries.sort();
        for entry in entries {
            if entry.is_dir() {
                walk(&entry, out);
            } else if entry.file_name().is_some_and(|name| name == "skill.json") {
                out.push(entry);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, &mut out);
    out
}

/// The host load set derived from the shipped manifests.
fn derived_load_set() -> BTreeSet<String> {
    manifest_files(&manifest_root())
        .iter()
        .map(|path| {
            let text = fs::read_to_string(path).expect("read manifest");
            let manifest: SkillManifest = serde_json::from_str(&text).expect("parse manifest");
            manifest.skill_id
        })
        .collect()
}

fn environment(fingerprint: &str, capabilities: &[(&str, CapabilityState)]) -> EnvironmentCapabilityRecord {
    EnvironmentCapabilityRecord {
        environment_id: "env-1".to_owned(),
        host_platform: "windows".to_owned(),
        host_architecture: "X64".to_owned(),
        target_platform: "android".to_owned(),
        environment_fingerprint: fingerprint.to_owned(),
        capability_results: capabilities
            .iter()
            .map(|(capability, state)| ((*capability).to_owned(), *state))
            .collect(),
        ..EnvironmentCapabilityRecord::default()
    }
}

fn select(
    registry: &SkillsRegistry,
    ledger: &SkillLedger,
    environment: &EnvironmentCapabilityRecord,
    skill_id: &str,
) -> nirman_skills::SkillAdmission {
    SkillSelector::select(
        registry,
        ledger,
        environment,
        &SkillSelectionRequest::new(
            "admission-000001",
            skill_id,
            "session-1",
            "task-1",
            "2026-01-01T00:00:00Z",
        ),
    )
}

#[test]
fn built_in_skill_set_loads_exactly_the_manifest_derived_host_load_set() {
    let root = manifest_root();
    let expected = derived_load_set();
    assert!(expected.contains("environment-preflight"));
    assert!(expected.contains("windows-runtime-validation"));

    let registry = SkillsRegistry::discover(&root).expect("built-in tree indexes");
    let loaded: BTreeSet<String> = registry.ids().map(str::to_owned).collect();
    assert_eq!(loaded, expected);

    let mut ledger = SkillLedger::new();
    let report = ledger.rescan(&registry, "t0");
    let added: BTreeSet<String> = report.added.iter().cloned().collect();
    assert_eq!(added, expected);
    assert!(report.updated.is_empty());
    for skill_id in &expected {
        let package = ledger
            .active_package(skill_id)
            .unwrap_or_else(|| panic!("{skill_id} has an active package"));
        assert_eq!(package.scope, SkillScope::BuiltIn);
        assert!(package.is_scan_completed());
        assert_eq!(package.trust_status, SkillPackage::TRUST_ADMITTED);
        assert!(package.enabled);
    }
}

#[test]
fn host_without_windows_validation_lease_admits_preflight_and_blocks_runtime_validation() {
    let registry = SkillsRegistry::discover(manifest_root()).expect("built-in tree indexes");
    let mut ledger = SkillLedger::new();
    ledger.rescan(&registry, "t0");
    let host = environment(
        "fingerprint-no-lease",
        &[("WINDOWS_NATIVE_EXECUTION", CapabilityState::Unavailable)],
    );

    let preflight = select(&registry, &ledger, &host, "environment-preflight");
    assert_eq!(preflight.decision, AdmissionDecision::Admitted);
    assert_eq!(preflight.environment_fingerprint, "fingerprint-no-lease");
    assert!(!preflight.skill_version.is_empty());

    let runtime = select(&registry, &ledger, &host, "windows-runtime-validation");
    assert_eq!(runtime.decision, AdmissionDecision::Blocked);
    assert!(
        runtime
            .decision_reason
            .contains("WINDOWS_NATIVE_EXECUTION=UNAVAILABLE")
    );
    assert!(matches!(
        SkillInvocationRecord::begin("invocation-x", &runtime, "w", "r", None, "t"),
        Err(SkillInvocationError::NotAdmitted { .. })
    ));
}

#[test]
fn revoked_and_unscanned_built_in_packages_are_not_invocable() {
    let registry = SkillsRegistry::discover(manifest_root()).expect("built-in tree indexes");
    let mut ledger = SkillLedger::new();
    ledger.rescan(&registry, "t0");
    let host = environment("fingerprint-a", &[]);
    assert_eq!(
        select(&registry, &ledger, &host, "environment-preflight").decision,
        AdmissionDecision::Admitted
    );

    let manifest = registry
        .get("environment-preflight")
        .expect("built-in skill present")
        .manifest();
    ledger.install(SkillPackage::from_manifest(
        manifest,
        "SCANNED",
        "REVOKED",
        true,
        "t1",
    ));
    assert_eq!(
        select(&registry, &ledger, &host, "environment-preflight").decision,
        AdmissionDecision::NotInvocable
    );

    ledger.install(SkillPackage::from_manifest(
        manifest,
        "DISCOVERED",
        "ADMITTED",
        true,
        "t2",
    ));
    assert_eq!(
        select(&registry, &ledger, &host, "environment-preflight").decision,
        AdmissionDecision::NotInvocable
    );
}

#[test]
fn invocation_records_survive_reload_and_fingerprint_change_invalidates_them() {
    let registry = SkillsRegistry::discover(manifest_root()).expect("built-in tree indexes");
    let mut ledger = SkillLedger::new();
    ledger.rescan(&registry, "t0");
    let host = environment("fingerprint-a", &[]);
    let admission = select(&registry, &ledger, &host, "environment-preflight");
    assert_eq!(admission.decision, AdmissionDecision::Admitted);
    ledger
        .record_admission(admission.clone())
        .expect("admission records");

    let invocation_id = ledger.next_invocation_id();
    let invocation = SkillInvocationRecord::begin(
        &invocation_id,
        &admission,
        "worker-1",
        "revision-1",
        None,
        "t0",
    )
    .expect("admitted skill begins");
    assert_eq!(invocation.skill_version, admission.skill_version);
    ledger
        .record_invocation(invocation)
        .expect("invocation records");

    let path = std::env::temp_dir().join(format!(
        "nirman-m119-gate-{}.json",
        std::process::id()
    ));
    let _ = fs::remove_file(&path);
    ledger.save(&path).expect("ledger saves");
    let mut reloaded = SkillLedger::load(&path).expect("ledger loads");
    let stored = reloaded
        .invocation(&invocation_id)
        .expect("invocation survives restart");
    assert_eq!(stored.skill_id, "environment-preflight");
    assert_eq!(stored.skill_version, admission.skill_version);
    assert_eq!(stored.environment_fingerprint, "fingerprint-a");
    assert!(stored.is_valid());

    let invalidated =
        reloaded.invalidate_dependent_invocations(Some("fingerprint-b"), None, "environment fingerprint changed");
    assert_eq!(invalidated, vec![invocation_id.clone()]);
    reloaded.save(&path).expect("ledger saves invalidated");
    let after = SkillLedger::load(&path).expect("ledger loads invalidated");
    let stored = after.invocation(&invocation_id).expect("invocation kept");
    assert!(!stored.is_valid());
    assert!(
        stored
            .invalidated_by
            .as_deref()
            .is_some_and(|reason| reason.contains("environment fingerprint changed"))
    );
    let _ = fs::remove_file(&path);
}
