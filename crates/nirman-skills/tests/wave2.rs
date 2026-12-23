//! Behavioural tests for ledger persistence, fail-closed selection, versioning
//! and rollback, invocation binding, and platform declarations (M33, M118,
//! M119).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use nirman_skills::{
    AdmissionDecision, CapabilityId, CapabilityState, EnvironmentCapabilityRecord, InstallOutcome,
    InvocationOutcome, PolicyOutcome, SkillInvocationError, SkillInvocationRecord, SkillLedger,
    SkillLedgerError, SkillManifest, SkillPackage, SkillScope, SkillSelectionRequest,
    SkillSelector, SkillsRegistry,
};

/// A unique temporary directory removed on drop.
struct TempTree {
    root: PathBuf,
}

impl TempTree {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "nirman-skills-wave2-{}-{sequence}-{label}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("create temp tree");
        Self { root }
    }

    fn root(&self) -> &Path {
        &self.root
    }

    fn write(&self, relative: &str, contents: &str) -> PathBuf {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent directory");
        }
        fs::write(&path, contents).expect("write fixture file");
        path
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// A manifest with the given unconditional capabilities.
fn manifest_with(id: &str, version: &str, required: &[&str]) -> SkillManifest {
    SkillManifest {
        skill_id: id.to_owned(),
        name: id.to_owned(),
        description: "test skill".to_owned(),
        version: version.to_owned(),
        scope: SkillScope::BuiltIn,
        compatible_worker_roles: vec!["UI Worker".to_owned()],
        trigger_conditions: vec!["test_trigger".to_owned()],
        required_tools: vec!["cargo".to_owned()],
        required_capabilities: required.iter().map(|id| (*id).to_owned()).collect(),
        conditional_capabilities: BTreeMap::new(),
        permission_requests: Vec::new(),
        input_schema: Some("TestRequest".to_owned()),
        output_schema: Some("TestResult".to_owned()),
        source_path: "SKILL.md".to_owned(),
    }
}

/// A manifest requiring the Windows host toolchain.
fn manifest(id: &str, version: &str) -> SkillManifest {
    manifest_with(id, version, &["WINDOWS_HOST_TOOLCHAIN"])
}

/// Writes one discoverable skill package.
fn add_skill(tree: &TempTree, category: &str, directory: &str, manifest: &SkillManifest) {
    let base = format!("{category}/{directory}");
    tree.write(
        &format!("{base}/skill.json"),
        &serde_json::to_string(manifest).expect("serialize manifest"),
    );
    tree.write(&format!("{base}/SKILL.md"), "# Instructions\n");
}

/// An environment record with the given observed capabilities.
fn environment(capabilities: &[(&str, CapabilityState)]) -> EnvironmentCapabilityRecord {
    EnvironmentCapabilityRecord {
        environment_id: "env-1".to_owned(),
        host_platform: "windows".to_owned(),
        host_architecture: "X64".to_owned(),
        target_platform: "android".to_owned(),
        environment_fingerprint: "fingerprint-a".to_owned(),
        capability_results: capabilities
            .iter()
            .map(|(capability, state)| ((*capability).to_owned(), *state))
            .collect(),
        ..EnvironmentCapabilityRecord::default()
    }
}

/// Selects a skill with a fresh request.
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
fn index_survives_a_rescan_with_deterministic_order() {
    let tree = TempTree::new("index");
    add_skill(&tree, "windows", "beta", &manifest("beta", "1.0.0"));
    add_skill(&tree, "android", "alpha", &manifest("alpha", "1.0.0"));
    let registry = SkillsRegistry::discover(tree.root()).expect("tree indexes");

    let mut ledger = SkillLedger::new();
    let first = ledger.rescan(&registry, "2026-01-01T00:00:00Z");
    assert_eq!(first.added, vec!["alpha", "beta"]);
    assert!(first.updated.is_empty());
    assert!(first.unchanged.is_empty());
    assert!(first.removed.is_empty());

    ledger
        .mark_used("alpha", "1.0.0", "2026-01-02T00:00:00Z")
        .expect("alpha version exists");
    ledger
        .disable("beta", "1.0.0")
        .expect("beta version exists");
    let fingerprint = ledger.index_fingerprint();

    let path = tree.root().join("state/ledger.json");
    ledger.save(&path).expect("ledger saves");
    let mut reloaded = SkillLedger::load(&path).expect("ledger loads");

    let second = reloaded.rescan(&registry, "2026-01-03T00:00:00Z");
    assert!(second.is_unchanged(), "rescan changed nothing: {second:?}");
    assert_eq!(
        reloaded.index_fingerprint(),
        fingerprint,
        "the index is identical after a rescan"
    );
    assert_eq!(
        reloaded
            .package("alpha", "1.0.0")
            .and_then(|package| package.last_used_at.as_deref()),
        Some("2026-01-02T00:00:00Z"),
        "ledger state survives the rescan"
    );
    assert!(
        !reloaded
            .package("beta", "1.0.0")
            .expect("beta version exists")
            .enabled
    );
    assert_eq!(
        reloaded.index().keys().cloned().collect::<Vec<_>>(),
        vec!["alpha", "beta"],
        "the index is ordered by skill id"
    );

    let first_save = fs::read(&path).expect("read ledger");
    reloaded.save(&path).expect("ledger saves again");
    assert_eq!(
        fs::read(&path).expect("read ledger"),
        first_save,
        "an unchanged ledger serializes to identical bytes"
    );
}

#[test]
fn rescan_detects_changes_and_keeps_version_history() {
    let tree = TempTree::new("rescan");
    add_skill(&tree, "android", "alpha", &manifest("alpha", "1.0.0"));
    let registry = SkillsRegistry::discover(tree.root()).expect("tree indexes");
    let mut ledger = SkillLedger::new();
    ledger.rescan(&registry, "t1");
    assert_eq!(ledger.active_version("alpha"), Some("1.0.0"));

    add_skill(&tree, "android", "alpha", &manifest("alpha", "1.1.0"));
    let registry = SkillsRegistry::discover(tree.root()).expect("tree reindexes");
    let report = ledger.rescan(&registry, "t2");
    assert_eq!(report.updated, vec!["alpha"]);
    assert_eq!(ledger.versions("alpha"), vec!["1.0.0", "1.1.0"]);
    assert_eq!(
        ledger.active_version("alpha"),
        Some("1.0.0"),
        "a rescan never changes an existing active version"
    );

    ledger
        .activate("alpha", "1.1.0")
        .expect("1.1.0 is installed");
    assert_eq!(ledger.active_version("alpha"), Some("1.1.0"));
    ledger.rollback("alpha", "1.0.0").expect("1.0.0 is older");
    assert_eq!(ledger.active_version("alpha"), Some("1.0.0"));

    let registry = SkillsRegistry::discover(tree.root()).expect("tree reindexes");
    ledger.rescan(&registry, "t3");
    assert_eq!(
        ledger.active_version("alpha"),
        Some("1.0.0"),
        "a rollback survives a rescan"
    );

    match ledger.rollback("alpha", "1.1.0") {
        Err(SkillLedgerError::NotAnOlderVersion { .. }) => {}
        other => panic!("expected NotAnOlderVersion, got {other:?}"),
    }
    match ledger.rollback("alpha", "9.9.9") {
        Err(SkillLedgerError::UnknownVersion { .. }) => {}
        other => panic!("expected UnknownVersion, got {other:?}"),
    }
}

#[test]
fn rescan_removes_index_entries_but_keeps_history() {
    let tree = TempTree::new("removal");
    add_skill(&tree, "android", "alpha", &manifest("alpha", "1.0.0"));
    add_skill(&tree, "windows", "beta", &manifest("beta", "1.0.0"));
    let registry = SkillsRegistry::discover(tree.root()).expect("tree indexes");
    let mut ledger = SkillLedger::new();
    ledger.rescan(&registry, "t1");

    fs::remove_dir_all(tree.root().join("android/alpha")).expect("remove fixture");
    let registry = SkillsRegistry::discover(tree.root()).expect("tree reindexes");
    let report = ledger.rescan(&registry, "t2");

    assert_eq!(report.removed, vec!["alpha"]);
    assert!(ledger.index_entry("alpha").is_none());
    assert!(
        ledger.package("alpha", "1.0.0").is_some(),
        "version history is retained after removal"
    );
}

#[test]
fn install_upserts_and_orders_versions() {
    let mut ledger = SkillLedger::new();
    let mut package = SkillPackage::from_manifest(
        &manifest("alpha", "1.0.0"),
        "SCANNED",
        "ADMITTED",
        true,
        "t1",
    );
    assert_eq!(ledger.install(package.clone()), InstallOutcome::Added);
    assert_eq!(ledger.active_version("alpha"), Some("1.0.0"));

    package.mark_used("t2");
    package.description = "changed".to_owned();
    assert_eq!(ledger.install(package), InstallOutcome::Updated);

    let stored = ledger.package("alpha", "1.0.0").expect("version exists");
    assert_eq!(stored.installed_at, "t1", "installedAt is preserved");
    assert_eq!(stored.last_used_at.as_deref(), Some("t2"));
    assert_eq!(stored.description, "changed");

    for version in ["1.10.0", "1.9.0", "2.0.0-rc1", "2.0.0"] {
        ledger.install(SkillPackage::from_manifest(
            &manifest("alpha", version),
            "SCANNED",
            "ADMITTED",
            true,
            "t3",
        ));
    }
    assert_eq!(
        ledger.versions("alpha"),
        vec!["1.0.0", "1.9.0", "1.10.0", "2.0.0-rc1", "2.0.0"],
        "versions are ordered numerically, release above pre-release"
    );
    assert_eq!(
        ledger.active_version("alpha"),
        Some("1.0.0"),
        "installing a new version does not move the active one"
    );
}

#[test]
fn selection_is_fail_closed_against_the_capability_record() {
    let tree = TempTree::new("selection");
    let skill = manifest_with(
        "alpha",
        "1.0.0",
        &["WINDOWS_HOST_TOOLCHAIN", "ANDROID_BUILD_TOOLCHAIN"],
    );
    add_skill(&tree, "android", "alpha", &skill);
    let registry = SkillsRegistry::discover(tree.root()).expect("tree indexes");
    let mut ledger = SkillLedger::new();
    ledger.rescan(&registry, "t1");

    let both_available = environment(&[
        ("WINDOWS_HOST_TOOLCHAIN", CapabilityState::Available),
        ("ANDROID_BUILD_TOOLCHAIN", CapabilityState::Repairable),
    ]);
    let admitted = select(&registry, &ledger, &both_available, "alpha");
    assert_eq!(admitted.decision, AdmissionDecision::Admitted);
    assert_eq!(
        admitted
            .capability_resolution
            .get("ANDROID_BUILD_TOOLCHAIN"),
        Some(&CapabilityState::Repairable)
    );
    assert_eq!(admitted.skill_version, "1.0.0");

    let unavailable = environment(&[
        ("WINDOWS_HOST_TOOLCHAIN", CapabilityState::Available),
        ("ANDROID_BUILD_TOOLCHAIN", CapabilityState::Unavailable),
    ]);
    let blocked = select(&registry, &ledger, &unavailable, "alpha");
    assert_eq!(blocked.decision, AdmissionDecision::Blocked);
    assert!(
        blocked
            .decision_reason
            .contains("ANDROID_BUILD_TOOLCHAIN=UNAVAILABLE")
    );

    let user_required = environment(&[
        ("WINDOWS_HOST_TOOLCHAIN", CapabilityState::Available),
        ("ANDROID_BUILD_TOOLCHAIN", CapabilityState::UserRequired),
    ]);
    assert_eq!(
        select(&registry, &ledger, &user_required, "alpha").decision,
        AdmissionDecision::Blocked
    );

    let unclassified = environment(&[("WINDOWS_HOST_TOOLCHAIN", CapabilityState::Available)]);
    let blocked = select(&registry, &ledger, &unclassified, "alpha");
    assert_eq!(blocked.decision, AdmissionDecision::Blocked);
    assert_eq!(
        blocked.capability_resolution.get("ANDROID_BUILD_TOOLCHAIN"),
        Some(&CapabilityState::Unavailable),
        "an unclassified capability is never inferred available"
    );
    assert!(blocked.decision_reason.contains("UNCLASSIFIED"));

    let not_found = select(&registry, &ledger, &both_available, "missing");
    assert_eq!(not_found.decision, AdmissionDecision::NotFound);
    assert!(not_found.required_capabilities.is_empty());
}

#[test]
fn unscanned_revoked_and_disabled_packages_are_not_invocable() {
    let tree = TempTree::new("invocable");
    add_skill(&tree, "android", "alpha", &manifest("alpha", "1.0.0"));
    let registry = SkillsRegistry::discover(tree.root()).expect("tree indexes");
    let mut ledger = SkillLedger::new();
    ledger.rescan(&registry, "t1");
    let available = environment(&[("WINDOWS_HOST_TOOLCHAIN", CapabilityState::Available)]);

    assert_eq!(
        select(&registry, &ledger, &available, "alpha").decision,
        AdmissionDecision::Admitted
    );

    ledger.install(SkillPackage::from_manifest(
        &manifest("alpha", "1.0.0"),
        "SCANNED",
        "REVOKED",
        true,
        "t2",
    ));
    assert_eq!(
        select(&registry, &ledger, &available, "alpha").decision,
        AdmissionDecision::NotInvocable
    );

    ledger.install(SkillPackage::from_manifest(
        &manifest("alpha", "1.0.0"),
        "DISCOVERED",
        "ADMITTED",
        true,
        "t3",
    ));
    assert_eq!(
        select(&registry, &ledger, &available, "alpha").decision,
        AdmissionDecision::NotInvocable
    );

    ledger.install(SkillPackage::from_manifest(
        &manifest("alpha", "1.0.0"),
        "SCANNED",
        "ADMITTED",
        true,
        "t4",
    ));
    ledger.disable("alpha", "1.0.0").expect("version exists");
    assert_eq!(
        select(&registry, &ledger, &available, "alpha").decision,
        AdmissionDecision::NotInvocable
    );
}

#[test]
fn permission_requests_require_existing_policy_facts() {
    let tree = TempTree::new("permissions");
    let mut skill = manifest("alpha", "1.0.0");
    skill.permission_requests = vec!["network_access".to_owned()];
    add_skill(&tree, "android", "alpha", &skill);
    let registry = SkillsRegistry::discover(tree.root()).expect("tree indexes");
    let mut ledger = SkillLedger::new();
    ledger.rescan(&registry, "t1");
    let available = environment(&[("WINDOWS_HOST_TOOLCHAIN", CapabilityState::Available)]);

    let request = |policy: Option<(PolicyOutcome, bool)>| {
        let mut request = SkillSelectionRequest::new(
            "admission-000001",
            "alpha",
            "session-1",
            "task-1",
            "2026-01-01T00:00:00Z",
        );
        if let Some((outcome, granted)) = policy {
            request = request.with_policy("policy-1", outcome);
            if granted {
                request = request.with_granted_permissions(["network_access"]);
            }
        }
        request
    };

    let decide = |request: &SkillSelectionRequest| {
        SkillSelector::select(&registry, &ledger, &available, request)
    };

    let blocked = decide(&request(None));
    assert_eq!(blocked.decision, AdmissionDecision::Blocked);
    assert!(blocked.decision_reason.contains("no policy decision"));

    assert_eq!(
        decide(&request(Some((PolicyOutcome::Ask, false)))).decision,
        AdmissionDecision::Blocked
    );
    assert_eq!(
        decide(&request(Some((PolicyOutcome::Deny, false)))).decision,
        AdmissionDecision::Blocked
    );

    let ungranted = decide(&request(Some((PolicyOutcome::Allow, false))));
    assert_eq!(ungranted.decision, AdmissionDecision::Blocked);
    assert!(
        ungranted
            .decision_reason
            .contains("never grants permissions")
    );

    let admitted = decide(&request(Some((PolicyOutcome::Allow, true))));
    assert_eq!(admitted.decision, AdmissionDecision::Admitted);
    assert_eq!(admitted.policy_decision_id, "policy-1");
}

#[test]
fn conditional_capabilities_block_only_their_step_subset() {
    let tree = TempTree::new("conditional");
    let mut skill = manifest_with("android-toolchain", "1.0.0", &[]);
    skill.conditional_capabilities.insert(
        "emulator_steps".to_owned(),
        vec!["ANDROID_EMULATOR_EXECUTION".to_owned()],
    );
    add_skill(&tree, "android", "android-toolchain", &skill);
    let registry = SkillsRegistry::discover(tree.root()).expect("tree indexes");
    let mut ledger = SkillLedger::new();
    ledger.rescan(&registry, "t1");
    let package = ledger
        .active_package("android-toolchain")
        .expect("package exists");

    let no_emulator = environment(&[]);
    let steps = BTreeSet::from(["emulator_steps".to_owned()]);
    let blockers = SkillSelector::conditional_blockers(package, &no_emulator, &steps);
    assert_eq!(blockers.len(), 1);
    assert_eq!(blockers[0].step, "emulator_steps");
    assert_eq!(blockers[0].capability, "ANDROID_EMULATOR_EXECUTION");
    assert_eq!(blockers[0].state, CapabilityState::Unavailable);

    let with_emulator = environment(&[("ANDROID_EMULATOR_EXECUTION", CapabilityState::Available)]);
    assert!(SkillSelector::conditional_blockers(package, &with_emulator, &steps).is_empty());

    let undeclared = BTreeSet::from(["other_steps".to_owned()]);
    assert!(SkillSelector::conditional_blockers(package, &no_emulator, &undeclared).is_empty());
}

#[test]
fn invocation_pins_the_version_and_invalidates_on_identity_change() {
    let tree = TempTree::new("invocation");
    add_skill(&tree, "android", "alpha", &manifest("alpha", "1.0.0"));
    let registry = SkillsRegistry::discover(tree.root()).expect("tree indexes");
    let mut ledger = SkillLedger::new();
    ledger.rescan(&registry, "t1");
    let available = environment(&[("WINDOWS_HOST_TOOLCHAIN", CapabilityState::Available)]);
    let admission = select(&registry, &ledger, &available, "alpha");
    assert_eq!(admission.decision, AdmissionDecision::Admitted);

    let invocation_id = ledger.next_invocation_id();
    let mut invocation = SkillInvocationRecord::begin(
        &invocation_id,
        &admission,
        "worker-1",
        "revision-1",
        Some("input-1".to_owned()),
        "t0",
    )
    .expect("admitted skill begins");
    assert_eq!(invocation.skill_version, "1.0.0");
    assert_eq!(invocation.environment_fingerprint, "fingerprint-a");

    assert!(invocation.record_tool_call("call-1", PolicyOutcome::Allow));
    assert!(!invocation.record_tool_call("call-1", PolicyOutcome::Allow));
    assert!(invocation.record_evidence("evidence-1"));
    assert!(!invocation.record_evidence("evidence-1"));

    invocation
        .complete(
            InvocationOutcome::Completed,
            Some("output-1".to_owned()),
            "t1",
        )
        .expect("first completion succeeds");
    assert_eq!(
        invocation.complete(InvocationOutcome::Failed, None, "t2"),
        Err(SkillInvocationError::AlreadyCompleted {
            invocation_id: invocation_id.clone()
        })
    );

    assert!(!invocation.invalidate_if_changed("fingerprint-a", "revision-1"));
    assert!(invocation.invalidate_if_changed("fingerprint-b", "revision-1"));
    assert!(!invocation.is_valid());
    assert!(
        invocation
            .invalidated_by
            .as_deref()
            .expect("invalidation reason")
            .contains("environment fingerprint changed")
    );

    ledger
        .record_invocation(invocation)
        .expect("invocation records");
    let path = tree.root().join("ledger.json");
    ledger.save(&path).expect("ledger saves");
    let reloaded = SkillLedger::load(&path).expect("ledger loads");
    let stored = reloaded
        .invocation(&invocation_id)
        .expect("invocation survives restart");
    assert_eq!(stored.skill_version, "1.0.0");
    assert!(!stored.is_valid());

    let blocked_environment =
        environment(&[("WINDOWS_HOST_TOOLCHAIN", CapabilityState::Unavailable)]);
    let blocked = select(&registry, &ledger, &blocked_environment, "alpha");
    assert_eq!(blocked.decision, AdmissionDecision::Blocked);
    assert!(matches!(
        SkillInvocationRecord::begin("invocation-x", &blocked, "w", "r", None, "t"),
        Err(SkillInvocationError::NotAdmitted { .. })
    ));
}

#[test]
fn ledger_ids_are_monotonic_across_reload() {
    let tree = TempTree::new("ids");
    let path = tree.root().join("ledger.json");
    let mut ledger = SkillLedger::new();
    assert_eq!(ledger.next_admission_id(), "admission-000001");
    assert_eq!(ledger.next_invocation_id(), "invocation-000001");
    ledger.save(&path).expect("ledger saves");

    let mut reloaded = SkillLedger::load(&path).expect("ledger loads");
    assert_eq!(reloaded.next_admission_id(), "admission-000002");
    assert_eq!(reloaded.next_invocation_id(), "invocation-000002");
}

#[test]
fn duplicate_records_are_rejected() {
    let tree = TempTree::new("duplicates");
    add_skill(&tree, "android", "alpha", &manifest("alpha", "1.0.0"));
    let registry = SkillsRegistry::discover(tree.root()).expect("tree indexes");
    let mut ledger = SkillLedger::new();
    ledger.rescan(&registry, "t1");
    let available = environment(&[("WINDOWS_HOST_TOOLCHAIN", CapabilityState::Available)]);
    let admission = select(&registry, &ledger, &available, "alpha");

    ledger
        .record_admission(admission.clone())
        .expect("first admission records");
    assert!(matches!(
        ledger.record_admission(admission),
        Err(SkillLedgerError::DuplicateAdmission { .. })
    ));
}

#[test]
fn platform_declarations_use_the_closed_vocabulary() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("skills");
    let registry = SkillsRegistry::discover(&root).expect("built-in tree indexes");

    let declarations = registry
        .platform_declarations()
        .expect("every capability id is canonical");
    assert_eq!(declarations.len(), 92);
    assert!(
        declarations
            .iter()
            .all(|declaration| declaration.permission_neutral),
        "every built-in skill is permission-neutral"
    );

    let android = registry
        .android_platform_declarations()
        .expect("android declarations parse");
    assert!(
        android
            .iter()
            .any(|declaration| declaration.skill_id == "android-toolchain")
    );

    let toolchain = declarations
        .iter()
        .find(|declaration| declaration.skill_id == "android-toolchain")
        .expect("android-toolchain declared");
    assert_eq!(
        toolchain.conditional_capabilities.get("emulator_steps"),
        Some(&vec![CapabilityId::AndroidEmulatorExecution])
    );
    assert!(toolchain.touches_android());

    for skill in registry.skills() {
        skill
            .validate_output_contract()
            .unwrap_or_else(|error| panic!("{}: {error}", skill.skill_id()));
    }
}
