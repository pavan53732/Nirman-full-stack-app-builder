//! The M4 pipeline against the real machine: resolve a plan, evaluate the
//! preflight report over this host's observations, and write the report as a
//! durable record bound to the plan hash and the environment fingerprint
//! (BS §47.2; schema §2.134).

use nirman_android::preflight::{HostProbe, PreflightService, SystemHost};
use nirman_android::report::{DependencyFact, DeviceFacts, PreflightInputs, assemble};
use nirman_android::technology::{
    AndroidTechnologyResolver, ArchitecturalConcern, TechnologyRequirements,
};
use nirman_domain::construction::{
    CheckStatus, OverallStatus, PreflightArea, PreflightReport, ProjectTargets,
};
use nirman_domain::environment::EnvironmentCapabilityRecord;
use std::path::PathBuf;

fn evidence_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("preflight")
}

#[test]
fn the_real_host_resolves_a_plan_and_reports_its_preflight_results() {
    let observations = SystemHost.observe();
    let record =
        PreflightService::record(observations.clone(), "environment-self-check", &["x86_64"]);
    assert_eq!(record.validate(), Ok(()), "{record:?}");

    let mut requirements = TechnologyRequirements::compose(
        "plan-self-check",
        "project-self-check",
        "com.example.notes",
    );
    requirements
        .concerns
        .push(ArchitecturalConcern::RelationalStorage);
    requirements.concerns.push(ArchitecturalConcern::Networking);
    requirements.targets = ProjectTargets::android_apk();
    let plan = AndroidTechnologyResolver::resolve(&requirements).expect("the plan resolves");
    assert_eq!(plan.validate(), Ok(()), "{plan:?}");

    let mut inputs =
        PreflightInputs::new(&record, &plan, "report-self-check", "session-self-check");
    inputs.device = DeviceFacts {
        managed_avd_present: !observations.avds.is_empty(),
        boot_observed: false,
        adb_healthy: observations.adb.is_some(),
        api_level: None,
        abi: None,
    };
    inputs.dependencies = plan
        .dependencies
        .iter()
        .map(|coordinate| DependencyFact {
            coordinate: coordinate.clone(),
            available: true,
            vulnerable: false,
            license_permitted: true,
            lockfile_entry: false,
        })
        .collect();
    let report = assemble(&inputs);
    assert_eq!(report.validate(), Ok(()), "{report:?}");

    // No boot was observed and dependencies are not locked, so the report must
    // never claim PASS.
    assert_ne!(report.overall_status, OverallStatus::Pass);
    let device = report
        .checks
        .iter()
        .find(|check| check.area == PreflightArea::Device)
        .expect("the device area is evaluated");
    assert_ne!(device.status, CheckStatus::Pass);

    let root = evidence_root();
    std::fs::create_dir_all(&root).expect("the evidence directory is creatable");
    let path = root.join(format!("preflight-report-{}.json", plan.fingerprint()));
    let encoded = serde_json::to_vec_pretty(&report).expect("the report serialises");
    std::fs::write(&path, &encoded).expect("the report is writable");

    let written = std::fs::read(&path).expect("the report is readable");
    assert_eq!(written, encoded, "the durable report is byte-identical");
    let decoded: PreflightReport =
        serde_json::from_slice(&written).expect("the report round-trips");
    assert_eq!(decoded, report);
    assert_eq!(decoded.technology_plan_hash, plan.fingerprint());
    assert_eq!(
        decoded.environment_snapshot_id,
        record.environment_fingerprint
    );
}

#[test]
fn a_record_and_a_report_agree_on_the_host_and_the_target() {
    let record: EnvironmentCapabilityRecord =
        PreflightService::gather(&SystemHost, "environment-self-check", &["x86_64"]);
    assert_eq!(record.host_platform, "windows");
    assert_eq!(record.host_architecture, "X64");
    assert_eq!(record.target_platform, "android");
    assert_eq!(record.target_architecture, vec!["x86_64".to_string()]);
}
