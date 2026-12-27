//! M119 exit-gate checks over the shipped built-in skill packages.
//!
//! Evidence lineage: `CONTRACT.RUNTIME.SKILL`, ADR-154, milestone M119 —
//! `TEST-SKL-001` / `EV-SKL-001` (`nirman-milestones.md`).
//!
//! The expected host load set is recomputed from the manifests on disk, never
//! from a hardcoded prose count, so adding or removing a shipped skill moves
//! the expectation with it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use nirman_skills::{
    AdmissionDecision, CapabilityState, EnvironmentCapabilityRecord, InstallOutcome,
    SkillInvocationError, SkillInvocationRecord, SkillLedger, SkillManifest, SkillPackage,
    SkillScope, SkillSelectionRequest, SkillSelector, SkillsRegistry,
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

fn environment(
    fingerprint: &str,
    capabilities: &[(&str, CapabilityState)],
) -> EnvironmentCapabilityRecord {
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
        manifest, "SCANNED", "REVOKED", true, "t1",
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

    let path = std::env::temp_dir().join(format!("nirman-m119-gate-{}.json", std::process::id()));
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

    let invalidated = reloaded.invalidate_dependent_invocations(
        Some("fingerprint-b"),
        None,
        None,
        "environment fingerprint changed",
    );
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

#[test]
fn an_upgraded_skill_version_pins_the_stored_invocation_and_rolls_back() {
    // R-06 (TEST-SKL-001): an invocation pins the version admitted for its
    // session, a newer installed version is what new admissions resolve, and
    // an explicit rollback restores the older version (ADR-154, TA §19.1).
    let registry = SkillsRegistry::discover(manifest_root()).expect("built-in tree indexes");
    let mut ledger = SkillLedger::new();
    ledger.rescan(&registry, "t0");
    let host = environment("fingerprint-a", &[]);

    let manifest = registry
        .get("environment-preflight")
        .expect("built-in skill present")
        .manifest()
        .clone();
    let v1 = manifest.version.clone();

    let admission_v1 = select(&registry, &ledger, &host, "environment-preflight");
    assert_eq!(admission_v1.decision, AdmissionDecision::Admitted);
    assert_eq!(admission_v1.skill_version, v1);
    ledger
        .record_admission(admission_v1.clone())
        .expect("admission records");
    let invocation_id = ledger.next_invocation_id();
    let invocation = SkillInvocationRecord::begin(
        &invocation_id,
        &admission_v1,
        "worker-1",
        "revision-1",
        None,
        "t0",
    )
    .expect("admitted skill begins");
    ledger
        .record_invocation(invocation)
        .expect("invocation records");

    let newer = "99.0.0".to_owned();
    let mut upgraded = manifest.clone();
    upgraded.version = newer.clone();
    let installed = SkillPackage::from_manifest(&upgraded, "SCANNED", "ADMITTED", true, "t1");
    assert_eq!(ledger.install(installed), InstallOutcome::Added);
    ledger
        .activate("environment-preflight", &newer)
        .expect("newer version activates");

    let path =
        std::env::temp_dir().join(format!("nirman-m119-upgrade-{}.json", std::process::id()));
    let _ = fs::remove_file(&path);
    ledger.save(&path).expect("ledger saves");
    let mut reloaded = SkillLedger::load(&path).expect("ledger loads");

    let stored = reloaded
        .invocation(&invocation_id)
        .expect("invocation survives restart");
    assert_eq!(stored.skill_version, v1, "the stored invocation pins v1");
    assert!(stored.is_valid());

    let admission_v2 = select(&registry, &reloaded, &host, "environment-preflight");
    assert_eq!(admission_v2.decision, AdmissionDecision::Admitted);
    assert_eq!(
        admission_v2.skill_version, newer,
        "a new admission resolves the active version"
    );

    reloaded
        .rollback("environment-preflight", &v1)
        .expect("rollback to the older version succeeds");
    assert_eq!(
        reloaded.active_version("environment-preflight"),
        Some(v1.as_str())
    );
    let admission_after_rollback = select(&registry, &reloaded, &host, "environment-preflight");
    assert_eq!(admission_after_rollback.skill_version, v1);
    let _ = fs::remove_file(&path);
}

#[test]
fn a_required_capability_the_record_omits_blocks_as_unclassified() {
    // R-07 (TEST-SKL-001, BS §79.4/§79.5): absence of an observation is not an
    // observation of availability. Every required capability of a built-in
    // skill is classified AVAILABLE except one the record omits; the omitted
    // id blocks admission and the reason names it UNCLASSIFIED.
    let registry = SkillsRegistry::discover(manifest_root()).expect("built-in tree indexes");
    let mut ledger = SkillLedger::new();
    ledger.rescan(&registry, "t0");

    let (skill_id, required) = registry
        .ids()
        .filter_map(|id| {
            registry.get(id).map(|skill| {
                (
                    id.to_owned(),
                    skill.manifest().required_capabilities.clone(),
                )
            })
        })
        .find(|(_, required)| required.len() >= 2)
        .expect("some built-in skill declares at least two required capabilities");

    let (omitted, classified) = required.split_last().expect("at least two ids");
    let capabilities: Vec<(&str, CapabilityState)> = classified
        .iter()
        .map(|capability| (capability.as_str(), CapabilityState::Available))
        .collect();
    let host = environment("fingerprint-unclassified", &capabilities);

    let admission = select(&registry, &ledger, &host, &skill_id);
    assert_eq!(
        admission.decision,
        AdmissionDecision::Blocked,
        "skill `{skill_id}` must block on the unclassified id `{omitted}`: {}",
        admission.decision_reason
    );
    assert_eq!(
        admission.capability_resolution.get(omitted),
        Some(&CapabilityState::Unavailable),
        "an unclassified id is resolved UNAVAILABLE"
    );
    assert!(
        admission
            .decision_reason
            .contains(&format!("{omitted}=UNCLASSIFIED")),
        "the reason names the unclassified id: {}",
        admission.decision_reason
    );
}

#[test]
fn a_project_revision_change_invalidates_the_invocation_bound_to_the_old_revision() {
    // R-08 (TEST-SKL-001, TA §19.1): a live invocation is invalidated when the
    // project revision it was bound to changes, and survives an unchanged one.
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
    ledger
        .record_invocation(
            SkillInvocationRecord::begin(
                &invocation_id,
                &admission,
                "worker-1",
                "revision-1",
                None,
                "t0",
            )
            .expect("admitted skill begins"),
        )
        .expect("invocation records");

    assert!(
        ledger
            .invalidate_dependent_invocations(None, Some("revision-1"), None, "unchanged revision")
            .is_empty(),
        "the bound revision leaves the invocation live"
    );
    let invalidated = ledger.invalidate_dependent_invocations(
        None,
        Some("revision-2"),
        None,
        "project revision changed",
    );
    assert_eq!(invalidated, vec![invocation_id.clone()]);
    let stored = ledger.invocation(&invocation_id).expect("invocation kept");
    assert!(!stored.is_valid());
    assert!(
        stored
            .invalidated_by
            .as_deref()
            .is_some_and(|reason| reason.contains("project revision changed"))
    );
}

#[test]
fn a_skill_version_change_invalidates_the_invocation_pinned_to_the_older_version() {
    // R-09 (TEST-SKL-001, TA §19.1, ADR-154): a live invocation pinned to the
    // admitted version is invalidated when its skill resolves to another one.
    let registry = SkillsRegistry::discover(manifest_root()).expect("built-in tree indexes");
    let mut ledger = SkillLedger::new();
    ledger.rescan(&registry, "t0");
    let host = environment("fingerprint-a", &[]);
    let manifest = registry
        .get("environment-preflight")
        .expect("built-in skill present")
        .manifest()
        .clone();
    let v1 = manifest.version.clone();
    let admission = select(&registry, &ledger, &host, "environment-preflight");
    assert_eq!(admission.decision, AdmissionDecision::Admitted);
    ledger
        .record_admission(admission.clone())
        .expect("admission records");
    let invocation_id = ledger.next_invocation_id();
    ledger
        .record_invocation(
            SkillInvocationRecord::begin(
                &invocation_id,
                &admission,
                "worker-1",
                "revision-1",
                None,
                "t0",
            )
            .expect("admitted skill begins"),
        )
        .expect("invocation records");

    let mut same = BTreeMap::new();
    same.insert("environment-preflight".to_owned(), v1.clone());
    assert!(
        ledger
            .invalidate_dependent_invocations(None, None, Some(&same), "unchanged version")
            .is_empty(),
        "the pinned version leaves the invocation live"
    );

    let mut changed = BTreeMap::new();
    changed.insert("environment-preflight".to_owned(), "99.0.0".to_owned());
    let invalidated = ledger.invalidate_dependent_invocations(
        None,
        None,
        Some(&changed),
        "skill version changed",
    );
    assert_eq!(invalidated, vec![invocation_id.clone()]);
    let stored = ledger.invocation(&invocation_id).expect("invocation kept");
    assert!(!stored.is_valid());
    assert!(
        stored
            .invalidated_by
            .as_deref()
            .is_some_and(|reason| reason.contains("skill version changed"))
    );
}
