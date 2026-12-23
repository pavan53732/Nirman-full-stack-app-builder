//! `PreflightReport` assembly (build spec §47.2; schema §2.134; owner TA §53.2).
//!
//! The report evaluates a resolved technology plan against an observed
//! `EnvironmentCapabilityRecord` before expensive generation begins. Every area
//! of §47.2 is evaluated exactly once, the overall status is derived from the
//! checks and never chosen, and a check without an observation is
//! `NOT_EVALUATED` rather than a pass.

use crate::preflight::{
    EnvironmentCapabilityPlanner, TOOL_ANDROID_EMULATOR, TOOL_CMAKE, TOOL_GRADLE, TOOL_NDK,
    TOOL_PLATFORM_TOOLS,
};
use nirman_domain::capability::CapabilityId;
use nirman_domain::construction::{
    AndroidTechnologyPlan, CheckSeverity, CheckStatus, OverallStatus, PreflightArea,
    PreflightCheck, PreflightReport, RiskProbability,
};
use nirman_domain::environment::{CapabilityState, EnvironmentCapabilityRecord, ToolState};

/// Bytes in one gibibyte, for the resource forecast.
pub const GIB: u64 = 1024 * 1024 * 1024;

/// The provider readiness the preflight can observe today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProviderReadiness {
    /// A provider is authenticated and its capabilities were checked.
    Ready,
    /// No provider is configured; a planning-only session may still start.
    #[default]
    NotConfigured,
    /// The configured model lacks a capability the plan needs.
    ModelUnsupported,
}

/// What the workspace observation found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceFacts {
    /// Whether the facts were measured at all.
    pub measured: bool,
    /// Whether the workspace root is writable by this account.
    pub writable: bool,
    /// Free bytes on the workspace drive.
    pub free_bytes: u64,
    /// Bytes the plan is expected to need.
    pub required_bytes: u64,
    /// Whether credential material is excluded from the workspace.
    pub credentials_excluded: bool,
    /// Whether a project fingerprint exists.
    pub project_fingerprint_present: bool,
}

impl Default for WorkspaceFacts {
    fn default() -> Self {
        Self {
            measured: false,
            writable: true,
            free_bytes: 0,
            required_bytes: 0,
            credentials_excluded: true,
            project_fingerprint_present: false,
        }
    }
}

/// What the device observation found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeviceFacts {
    /// Whether the Nirman-managed AVD exists.
    pub managed_avd_present: bool,
    /// Whether a boot of that AVD was observed.
    pub boot_observed: bool,
    /// The API level the AVD reported, when it booted.
    pub api_level: Option<u32>,
    /// The ABI the AVD reported, when it booted.
    pub abi: Option<String>,
    /// Whether `adb` answered.
    pub adb_healthy: bool,
}

/// One dependency the plan resolves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyFact {
    /// The Maven coordinate.
    pub coordinate: String,
    /// Whether the coordinate resolves from the pinned repositories.
    pub available: bool,
    /// Whether the coordinate has a known vulnerability.
    pub vulnerable: bool,
    /// Whether the licence is permitted by policy.
    pub license_permitted: bool,
    /// Whether the coordinate is present in the lockfile.
    pub lockfile_entry: bool,
}

/// What the requirement mirror found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RequirementFacts {
    /// A contract admission defect, when the contract is not admissible.
    pub contract_defect: Option<String>,
    /// The number of unresolved ambiguities the contract records.
    pub unresolved_ambiguities: usize,
    /// Whether the signing prerequisites exist.
    pub signing_ready: bool,
    /// Whether every permission the plan needs is declared in the manifest.
    pub permissions_declared: bool,
}

/// The host resources the plan is expected to use.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResourceFacts {
    /// Logical CPU cores.
    pub cpu_cores: u32,
    /// Installed memory in bytes.
    pub memory_bytes: u64,
    /// Worker count the scheduler intends to run.
    pub worker_count: u32,
}

/// The inputs of one report. The plan and the environment record are references
/// so a report cannot be assembled from a record the caller later edited under
/// it: the binding hashes are computed here.
#[derive(Debug, Clone)]
pub struct PreflightInputs<'a> {
    /// The observed environment.
    pub record: &'a EnvironmentCapabilityRecord,
    /// The resolved plan.
    pub plan: &'a AndroidTechnologyPlan,
    /// The report identity.
    pub report_id: String,
    /// The session the report belongs to.
    pub session_id: String,
    /// The provider readiness.
    pub provider: ProviderReadiness,
    /// The workspace facts.
    pub workspace: WorkspaceFacts,
    /// The device facts.
    pub device: DeviceFacts,
    /// The dependency facts.
    pub dependencies: Vec<DependencyFact>,
    /// The requirement facts.
    pub requirements: RequirementFacts,
    /// The resource facts.
    pub resource: ResourceFacts,
}

impl<'a> PreflightInputs<'a> {
    /// Inputs with every unmeasured area left unmeasured, so nothing is claimed.
    pub fn new(
        record: &'a EnvironmentCapabilityRecord,
        plan: &'a AndroidTechnologyPlan,
        report_id: &str,
        session_id: &str,
    ) -> Self {
        // Populate the device fact this preflight actually observed. A
        // `platform-tools` observation is the only evidence for adb health;
        // AVD presence and a boot are separate observations that the
        // environment record does not carry, so they stay unset rather than
        // being inferred.
        let device = DeviceFacts {
            adb_healthy: record.capability(TOOL_PLATFORM_TOOLS) == Some(CapabilityState::Available),
            ..DeviceFacts::default()
        };
        Self {
            record,
            plan,
            report_id: report_id.to_string(),
            session_id: session_id.to_string(),
            provider: ProviderReadiness::default(),
            workspace: WorkspaceFacts::default(),
            device,
            dependencies: Vec::new(),
            requirements: RequirementFacts::default(),
            resource: ResourceFacts::default(),
        }
    }
}

/// A check that was not measured. It is never a pass.
fn not_measured(area: PreflightArea, mitigation: &str, fallback: &str) -> PreflightCheck {
    PreflightCheck {
        area,
        status: CheckStatus::NotEvaluated,
        severity: CheckSeverity::Warning,
        probability: RiskProbability::Medium,
        blocker: false,
        evidence_ids: Vec::new(),
        mitigation: mitigation.to_string(),
        fallback: fallback.to_string(),
        autonomous_repair_allowed: true,
    }
}

fn provider_check(readiness: ProviderReadiness) -> PreflightCheck {
    match readiness {
        ProviderReadiness::Ready => PreflightCheck {
            area: PreflightArea::Provider,
            status: CheckStatus::Pass,
            severity: CheckSeverity::Blocking,
            probability: RiskProbability::Low,
            blocker: false,
            evidence_ids: Vec::new(),
            mitigation: "the provider authenticated and its capabilities were checked".to_string(),
            fallback: String::new(),
            autonomous_repair_allowed: false,
        },
        ProviderReadiness::NotConfigured => PreflightCheck {
            area: PreflightArea::Provider,
            status: CheckStatus::Warn,
            severity: CheckSeverity::Warning,
            probability: RiskProbability::High,
            blocker: false,
            evidence_ids: Vec::new(),
            mitigation: "no provider is configured; a planning-only session may resume the work"
                .to_string(),
            fallback: "PLANNING_ONLY session".to_string(),
            autonomous_repair_allowed: false,
        },
        ProviderReadiness::ModelUnsupported => PreflightCheck {
            area: PreflightArea::Provider,
            status: CheckStatus::Fail,
            severity: CheckSeverity::Blocking,
            probability: RiskProbability::High,
            blocker: true,
            evidence_ids: Vec::new(),
            mitigation: "the configured model lacks a capability the plan needs".to_string(),
            fallback: "select a model that has the capability".to_string(),
            autonomous_repair_allowed: false,
        },
    }
}

fn toolchain_check(
    record: &EnvironmentCapabilityRecord,
    plan: &AndroidTechnologyPlan,
) -> PreflightCheck {
    // The required capability is the canonical id of BS §79.7; the planner
    // lowers it onto the observed JDK/SDK/Gradle/platform-tools/cmdline-tools
    // facts rather than matching free-form tool-name strings.
    let planner = EnvironmentCapabilityPlanner::new([CapabilityId::AndroidBuildToolchain]);
    let decisions = planner.classify(record);
    let unavailable: Vec<&str> = decisions
        .iter()
        .filter(|decision| decision.state == CapabilityState::Unavailable)
        .map(|decision| decision.capability.as_str())
        .collect();
    let user_required: Vec<&str> = decisions
        .iter()
        .filter(|decision| decision.state == CapabilityState::UserRequired)
        .map(|decision| decision.capability.as_str())
        .collect();
    let repairable: Vec<&str> = decisions
        .iter()
        .filter(|decision| decision.state == CapabilityState::Repairable)
        .map(|decision| decision.capability.as_str())
        .collect();

    if !unavailable.is_empty() {
        return PreflightCheck {
            area: PreflightArea::Toolchain,
            status: CheckStatus::Fail,
            severity: CheckSeverity::Blocking,
            probability: RiskProbability::High,
            blocker: true,
            evidence_ids: Vec::new(),
            mitigation: format!(
                "the host cannot provide {}; no repair path exists",
                unavailable.join(", ")
            ),
            fallback: "block the build and report the capability as unsupported".to_string(),
            autonomous_repair_allowed: false,
        };
    }
    if !user_required.is_empty() {
        return PreflightCheck {
            area: PreflightArea::Toolchain,
            status: CheckStatus::Blocked,
            severity: CheckSeverity::Blocking,
            probability: RiskProbability::High,
            blocker: true,
            evidence_ids: Vec::new(),
            mitigation: format!(
                "{} needs an action only the user can take",
                user_required.join(", ")
            ),
            fallback: "wait for the user action, then re-run the preflight".to_string(),
            autonomous_repair_allowed: false,
        };
    }
    if !repairable.is_empty() {
        return PreflightCheck {
            area: PreflightArea::Toolchain,
            status: CheckStatus::Warn,
            severity: CheckSeverity::Warning,
            probability: RiskProbability::Medium,
            blocker: false,
            evidence_ids: Vec::new(),
            mitigation: format!(
                "{} will be supplied by Nirman's own provisioning run; the host install is not adopted",
                repairable.join(", ")
            ),
            fallback: "build with the provisioned toolchain root".to_string(),
            autonomous_repair_allowed: true,
        };
    }
    // BS §47.2 requires NDK/CMake "when needed". The plan is the only place
    // that says whether native modules are needed, and an unobserved native
    // tool is never a pass.
    let needs_native = plan.ndk_version.is_some()
        || plan.cmake_version.is_some()
        || !plan.native_modules.is_empty();
    if needs_native {
        let unproven: Vec<&str> = [TOOL_NDK, TOOL_CMAKE]
            .into_iter()
            .filter(|tool| {
                !record
                    .native_dependencies
                    .iter()
                    .any(|fact| fact.tool == *tool && fact.state == ToolState::Installed)
            })
            .collect();
        if !unproven.is_empty() {
            return PreflightCheck {
                area: PreflightArea::Toolchain,
                status: CheckStatus::Warn,
                severity: CheckSeverity::Warning,
                probability: RiskProbability::Medium,
                blocker: false,
                evidence_ids: Vec::new(),
                mitigation: format!(
                    "the plan needs native modules, but {} was not observed installed",
                    unproven.join(", ")
                ),
                fallback: "provision the Android NDK and CMake before the native build".to_string(),
                autonomous_repair_allowed: true,
            };
        }
    }
    PreflightCheck {
        area: PreflightArea::Toolchain,
        status: CheckStatus::Pass,
        severity: CheckSeverity::Blocking,
        probability: RiskProbability::Low,
        blocker: false,
        evidence_ids: Vec::new(),
        mitigation: "the observed JDK, SDK, Gradle, platform-tools, and cmdline-tools admit the Android build toolchain".to_string(),
        fallback: String::new(),
        autonomous_repair_allowed: true,
    }
}

fn workspace_check(facts: &WorkspaceFacts) -> PreflightCheck {
    if !facts.measured {
        return not_measured(
            PreflightArea::Workspace,
            "the workspace has not been measured yet; measure it before generation",
            "measure writability, disk space, and credential exclusion at provisioning",
        );
    }
    let mut problems: Vec<String> = Vec::new();
    if !facts.writable {
        problems.push("the workspace root is not writable".to_string());
    }
    if facts.free_bytes < facts.required_bytes {
        problems.push(format!(
            "free space {} is below the required {}",
            facts.free_bytes, facts.required_bytes
        ));
    }
    if !facts.credentials_excluded {
        problems.push("credential material is not excluded".to_string());
    }
    let mut warnings: Vec<String> = Vec::new();
    if !facts.project_fingerprint_present {
        // BS §47.2 lists the project fingerprint as a required workspace check:
        // without it the report cannot bind the workspace to a source revision,
        // so the area is never a pass.
        warnings.push(
            "no project fingerprint was observed, so the workspace is not bound to a source revision"
                .to_string(),
        );
    }
    if !problems.is_empty() {
        return PreflightCheck {
            area: PreflightArea::Workspace,
            status: CheckStatus::Blocked,
            severity: CheckSeverity::Blocking,
            probability: RiskProbability::High,
            blocker: true,
            evidence_ids: Vec::new(),
            mitigation: problems.join("; "),
            fallback:
                "create the workspace under the per-user root with a measured free-space check"
                    .to_string(),
            autonomous_repair_allowed: false,
        };
    }
    if !warnings.is_empty() {
        return PreflightCheck {
            area: PreflightArea::Workspace,
            status: CheckStatus::Warn,
            severity: CheckSeverity::Warning,
            probability: RiskProbability::Medium,
            blocker: false,
            evidence_ids: Vec::new(),
            mitigation: warnings.join("; "),
            fallback: "observe the workspace and record its project fingerprint".to_string(),
            autonomous_repair_allowed: true,
        };
    }
    PreflightCheck {
        area: PreflightArea::Workspace,
        status: CheckStatus::Pass,
        severity: CheckSeverity::Blocking,
        probability: RiskProbability::Low,
        blocker: false,
        evidence_ids: Vec::new(),
        mitigation: format!(
            "the workspace is writable, has {} free bytes for {} required, and excludes credentials",
            facts.free_bytes, facts.required_bytes
        ),
        fallback: String::new(),
        autonomous_repair_allowed: false,
    }
}

fn device_check(record: &EnvironmentCapabilityRecord, facts: &DeviceFacts) -> PreflightCheck {
    if record.capability(TOOL_ANDROID_EMULATOR) == Some(CapabilityState::Unavailable) {
        return PreflightCheck {
            area: PreflightArea::Device,
            status: CheckStatus::Fail,
            severity: CheckSeverity::Blocking,
            probability: RiskProbability::High,
            blocker: true,
            evidence_ids: Vec::new(),
            mitigation: "the host cannot provide the Android emulator".to_string(),
            fallback: "runtime validation is impossible on this host; no substitute is claimed"
                .to_string(),
            autonomous_repair_allowed: false,
        };
    }
    let adb_available = record.capability(TOOL_PLATFORM_TOOLS) == Some(CapabilityState::Available);
    if !adb_available || !facts.adb_healthy {
        return PreflightCheck {
            area: PreflightArea::Device,
            status: CheckStatus::Fail,
            severity: CheckSeverity::Blocking,
            probability: RiskProbability::High,
            blocker: true,
            evidence_ids: Vec::new(),
            mitigation: "platform-tools or adb is not answering, so no device can be driven"
                .to_string(),
            fallback: "provision platform-tools, then re-run readiness".to_string(),
            autonomous_repair_allowed: true,
        };
    }
    if !facts.managed_avd_present {
        return PreflightCheck {
            area: PreflightArea::Device,
            status: CheckStatus::Fail,
            severity: CheckSeverity::Blocking,
            probability: RiskProbability::High,
            blocker: true,
            evidence_ids: Vec::new(),
            mitigation: "the Nirman-managed AVD does not exist yet".to_string(),
            fallback: "create the AVD from the device profile and boot it once".to_string(),
            autonomous_repair_allowed: true,
        };
    }
    if !facts.boot_observed {
        // A present AVD proves no boot, so runtime validation is unproven
        // (BS §79.4).
        return PreflightCheck {
            area: PreflightArea::Device,
            status: CheckStatus::Warn,
            severity: CheckSeverity::Blocking,
            probability: RiskProbability::Medium,
            blocker: false,
            evidence_ids: Vec::new(),
            mitigation:
                "the managed AVD exists but no boot was observed; runtime validation is unproven"
                    .to_string(),
            fallback: "build-only validation; preview and runtime claims stay BLOCKED".to_string(),
            autonomous_repair_allowed: true,
        };
    }
    let api = facts
        .api_level
        .map(|level| level.to_string())
        .unwrap_or_else(|| "unknown".to_string());
    PreflightCheck {
        area: PreflightArea::Device,
        status: CheckStatus::Pass,
        severity: CheckSeverity::Blocking,
        probability: RiskProbability::Low,
        blocker: false,
        evidence_ids: Vec::new(),
        mitigation: format!(
            "the managed AVD booted at API {api} on {}",
            facts.abi.as_deref().unwrap_or("unknown")
        ),
        fallback: String::new(),
        autonomous_repair_allowed: true,
    }
}

fn dependencies_check(
    record: &EnvironmentCapabilityRecord,
    facts: &[DependencyFact],
) -> PreflightCheck {
    let planned = record.capability(TOOL_GRADLE).is_some();
    if facts.is_empty() {
        let fallback = if planned {
            "resolve every plan coordinate from the pinned repositories before the build"
        } else {
            "no dependency resolution is possible without a build system"
        };
        return not_measured(
            PreflightArea::Dependencies,
            "dependency availability, vulnerabilities, and licences were not resolved",
            fallback,
        );
    }
    let mut problems: Vec<String> = Vec::new();
    for fact in facts {
        if !fact.available {
            problems.push(format!("{} does not resolve", fact.coordinate));
        }
        if fact.vulnerable {
            problems.push(format!("{} has a known vulnerability", fact.coordinate));
        }
        if !fact.license_permitted {
            problems.push(format!(
                "{} has a licence policy does not permit",
                fact.coordinate
            ));
        }
        if !fact.lockfile_entry {
            problems.push(format!("{} is not in the lockfile", fact.coordinate));
        }
    }
    if !problems.is_empty() {
        return PreflightCheck {
            area: PreflightArea::Dependencies,
            status: CheckStatus::Fail,
            severity: CheckSeverity::Blocking,
            probability: RiskProbability::High,
            blocker: true,
            evidence_ids: Vec::new(),
            mitigation: problems.join("; "),
            fallback: "remove or replace the coordinate and re-resolve the plan".to_string(),
            autonomous_repair_allowed: false,
        };
    }
    PreflightCheck {
        area: PreflightArea::Dependencies,
        status: CheckStatus::Pass,
        severity: CheckSeverity::Blocking,
        probability: RiskProbability::Low,
        blocker: false,
        evidence_ids: Vec::new(),
        mitigation: format!(
            "{} dependencies resolve, are licensed, and are locked",
            facts.len()
        ),
        fallback: String::new(),
        autonomous_repair_allowed: false,
    }
}

fn requirements_check(facts: &RequirementFacts) -> PreflightCheck {
    if let Some(defect) = &facts.contract_defect {
        return PreflightCheck {
            area: PreflightArea::Requirements,
            status: CheckStatus::Fail,
            severity: CheckSeverity::Blocking,
            probability: RiskProbability::High,
            blocker: true,
            evidence_ids: Vec::new(),
            mitigation: format!("the construction contract is not admissible: {defect}"),
            fallback: "repair the contract through a versioned plan update".to_string(),
            autonomous_repair_allowed: false,
        };
    }
    if facts.unresolved_ambiguities > 0 {
        return PreflightCheck {
            area: PreflightArea::Requirements,
            status: CheckStatus::Warn,
            severity: CheckSeverity::Warning,
            probability: RiskProbability::Medium,
            blocker: false,
            evidence_ids: Vec::new(),
            mitigation: format!(
                "{} unresolved ambiguities could change the requirements",
                facts.unresolved_ambiguities
            ),
            fallback: "continue and record each resolved ambiguity as a contract revision"
                .to_string(),
            autonomous_repair_allowed: false,
        };
    }
    // Either absent prerequisite is enough: a check may not pass while
    // claiming a signing prerequisite that was never observed.
    if !facts.permissions_declared || !facts.signing_ready {
        let mut missing: Vec<&str> = Vec::new();
        if !facts.permissions_declared {
            missing.push("manifest permissions");
        }
        if !facts.signing_ready {
            missing.push("signing prerequisites");
        }
        return PreflightCheck {
            area: PreflightArea::Requirements,
            status: CheckStatus::Warn,
            severity: CheckSeverity::Warning,
            probability: RiskProbability::Medium,
            blocker: false,
            evidence_ids: Vec::new(),
            mitigation: format!("{} were not observed", missing.join(" and ")),
            fallback: "declare the permissions and configure signing before promotion".to_string(),
            autonomous_repair_allowed: true,
        };
    }
    PreflightCheck {
        area: PreflightArea::Requirements,
        status: CheckStatus::Pass,
        severity: CheckSeverity::Blocking,
        probability: RiskProbability::Low,
        blocker: false,
        evidence_ids: Vec::new(),
        mitigation: "the permissions are declared and the signing prerequisites exist".to_string(),
        fallback: String::new(),
        autonomous_repair_allowed: false,
    }
}

fn resource_check(facts: &ResourceFacts) -> PreflightCheck {
    if facts.cpu_cores == 0 || facts.memory_bytes == 0 {
        return not_measured(
            PreflightArea::ResourceForecast,
            "the host resource forecast was not measured",
            "measure cores and memory before scheduling workers",
        );
    }
    let workers = facts.worker_count.max(1);
    let needed = u64::from(workers) * 2 * GIB + 4 * GIB;
    if facts.memory_bytes < needed {
        return PreflightCheck {
            area: PreflightArea::ResourceForecast,
            status: CheckStatus::Warn,
            severity: CheckSeverity::Warning,
            probability: RiskProbability::High,
            blocker: false,
            evidence_ids: Vec::new(),
            mitigation: format!(
                "{} workers plus the emulator need {} bytes but the host has {}",
                workers, needed, facts.memory_bytes
            ),
            fallback: "reduce the worker count and the emulator memory before scheduling"
                .to_string(),
            autonomous_repair_allowed: true,
        };
    }
    PreflightCheck {
        area: PreflightArea::ResourceForecast,
        status: CheckStatus::Pass,
        severity: CheckSeverity::Informational,
        probability: RiskProbability::Low,
        blocker: false,
        evidence_ids: Vec::new(),
        mitigation: format!(
            "{} cores and {} bytes fit {} workers and the emulator",
            facts.cpu_cores, facts.memory_bytes, workers
        ),
        fallback: String::new(),
        autonomous_repair_allowed: true,
    }
}

/// Assemble the `PreflightReport` of build spec §47.2. The overall status is
/// derived from the checks, and the plan and environment bindings are the
/// fingerprints of the records that were evaluated.
pub fn assemble(inputs: &PreflightInputs<'_>) -> PreflightReport {
    let checks = vec![
        provider_check(inputs.provider),
        toolchain_check(inputs.record, inputs.plan),
        workspace_check(&inputs.workspace),
        device_check(inputs.record, &inputs.device),
        dependencies_check(inputs.record, &inputs.dependencies),
        requirements_check(&inputs.requirements),
        resource_check(&inputs.resource),
    ];
    let mut report = PreflightReport {
        report_id: inputs.report_id.clone(),
        session_id: inputs.session_id.clone(),
        technology_plan_hash: inputs.plan.fingerprint(),
        environment_snapshot_id: inputs.record.environment_fingerprint.clone(),
        checks,
        overall_status: OverallStatus::Pass,
    };
    report.overall_status = report.derived_status();
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preflight::{
        HostObservations, PreflightService, TOOL_ANDROID_SDK, TOOL_CMDLINE_TOOLS, TOOL_JAVA,
    };
    use crate::technology::{
        AndroidTechnologyResolver, ArchitecturalConcern, TechnologyRequirements,
    };
    use std::path::PathBuf;

    fn record() -> EnvironmentCapabilityRecord {
        let observations = HostObservations {
            java_home: Some(PathBuf::from(r"C:\JDK")),
            java_home_version: Some("21.0.5".into()),
            path_java: Some(PathBuf::from(r"C:\JDK\bin\java.exe")),
            path_java_version: Some("21.0.5".into()),
            path_gradle: Some(PathBuf::from(r"C:\gradle\gradle.bat")),
            // No SDK root is claimed: a fabricated directory would read as
            // inaccessible, and a fixture must not assert a path it lacks.
            sdk_root: None,
            adb: Some(PathBuf::from(r"C:\SDK\platform-tools\adb.exe")),
            sdkmanager: Some(PathBuf::from(
                r"C:\SDK\cmdline-tools\latest\bin\sdkmanager.bat",
            )),
            emulator: Some(PathBuf::from(r"C:\SDK\emulator\emulator.exe")),
            avds: vec!["nirman-phone".into()],
            shell: "cmd.exe".into(),
            long_paths: crate::preflight::LongPathState::Enabled,
            ..HostObservations::default()
        };
        PreflightService::record(observations, "env-1", &["x86_64"])
    }

    fn plan() -> AndroidTechnologyPlan {
        let mut requirements =
            TechnologyRequirements::compose("plan-1", "project-1", "com.example.notes");
        requirements
            .concerns
            .push(ArchitecturalConcern::RelationalStorage);
        AndroidTechnologyResolver::resolve(&requirements).expect("the plan resolves")
    }

    fn inputs<'a>(
        record: &'a EnvironmentCapabilityRecord,
        plan: &'a AndroidTechnologyPlan,
    ) -> PreflightInputs<'a> {
        PreflightInputs::new(record, plan, "report-1", "session-1")
    }

    #[test]
    fn an_unmeasured_host_warns_rather_than_passing() {
        let record = record();
        let plan = plan();
        let mut inputs = inputs(&record, &plan);
        inputs.device = DeviceFacts {
            managed_avd_present: true,
            boot_observed: false,
            adb_healthy: true,
            api_level: None,
            abi: None,
        };
        let report = assemble(&inputs);
        assert_eq!(report.validate(), Ok(()));
        assert_eq!(report.overall_status, OverallStatus::Warn);
        assert!(report.blockers().is_empty());
        for area in [
            PreflightArea::Workspace,
            PreflightArea::Dependencies,
            PreflightArea::ResourceForecast,
        ] {
            let check = report
                .checks
                .iter()
                .find(|check| check.area == area)
                .expect("the area is evaluated");
            assert_eq!(check.status, CheckStatus::NotEvaluated, "{}", area.as_str());
        }
    }

    #[test]
    fn the_report_binds_the_plan_and_the_environment_fingerprint() {
        let record = record();
        let plan = plan();
        let report = assemble(&inputs(&record, &plan));
        assert_eq!(report.technology_plan_hash, plan.fingerprint());
        assert_eq!(
            report.environment_snapshot_id,
            record.environment_fingerprint
        );
        assert_eq!(report.environment_snapshot_id.len(), 16);
    }

    #[test]
    fn a_missing_avd_blocks_the_device_area_and_allows_autonomous_repair() {
        let record = record();
        let plan = plan();
        let report = assemble(&inputs(&record, &plan));
        let device = report
            .checks
            .iter()
            .find(|check| check.area == PreflightArea::Device)
            .expect("the device area is evaluated");
        assert_eq!(device.status, CheckStatus::Fail);
        assert!(device.blocker);
        assert!(device.autonomous_repair_allowed);
        assert_eq!(report.overall_status, OverallStatus::Blocked);
    }

    #[test]
    fn an_unbooted_avd_is_a_warning_not_a_pass_and_not_a_blocker() {
        let record = record();
        let plan = plan();
        let mut inputs = inputs(&record, &plan);
        inputs.device = DeviceFacts {
            managed_avd_present: true,
            boot_observed: false,
            adb_healthy: true,
            api_level: None,
            abi: None,
        };
        let report = assemble(&inputs);
        let device = report
            .checks
            .iter()
            .find(|check| check.area == PreflightArea::Device)
            .expect("the device area is evaluated");
        assert_eq!(device.status, CheckStatus::Warn);
        assert!(!device.blocker);
        assert!(device.fallback.contains("preview"));
        assert_eq!(report.validate(), Ok(()));
    }

    #[test]
    fn a_booted_avd_passes_the_device_area() {
        let record = record();
        let plan = plan();
        let mut inputs = inputs(&record, &plan);
        inputs.device = DeviceFacts {
            managed_avd_present: true,
            boot_observed: true,
            adb_healthy: true,
            api_level: Some(37),
            abi: Some("x86_64".into()),
        };
        let report = assemble(&inputs);
        let device = report
            .checks
            .iter()
            .find(|check| check.area == PreflightArea::Device)
            .expect("the device area is evaluated");
        assert_eq!(device.status, CheckStatus::Pass);
        assert!(device.mitigation.contains("API 37"));
    }

    #[test]
    fn a_dependency_outside_the_lockfile_blocks_the_build() {
        let record = record();
        let plan = plan();
        let mut inputs = inputs(&record, &plan);
        inputs.dependencies = vec![DependencyFact {
            coordinate: "androidx.room:room-runtime".into(),
            available: true,
            vulnerable: false,
            license_permitted: true,
            lockfile_entry: false,
        }];
        let report = assemble(&inputs);
        let dependencies = report
            .checks
            .iter()
            .find(|check| check.area == PreflightArea::Dependencies)
            .expect("the dependencies area is evaluated");
        assert_eq!(dependencies.status, CheckStatus::Fail);
        assert!(dependencies.blocker);
        assert!(!dependencies.autonomous_repair_allowed);
        assert_eq!(report.overall_status, OverallStatus::Blocked);
    }

    #[test]
    fn an_inadmissible_contract_blocks_the_requirements_area() {
        let record = record();
        let plan = plan();
        let mut inputs = inputs(&record, &plan);
        inputs.requirements = RequirementFacts {
            contract_defect: Some("CONTRACT_FEATURES_MISSING".into()),
            unresolved_ambiguities: 0,
            signing_ready: true,
            permissions_declared: true,
        };
        let report = assemble(&inputs);
        let requirements = report
            .checks
            .iter()
            .find(|check| check.area == PreflightArea::Requirements)
            .expect("the requirements area is evaluated");
        assert_eq!(requirements.status, CheckStatus::Fail);
        assert!(requirements.blocker);
        assert!(
            requirements
                .mitigation
                .contains("CONTRACT_FEATURES_MISSING")
        );
    }

    #[test]
    fn a_misconfigured_toolchain_is_a_repairable_warning() {
        let mut observations = HostObservations {
            long_paths: crate::preflight::LongPathState::Enabled,
            ..HostObservations::default()
        };
        observations.path_java_version = Some("1.8.0_411".into());
        observations.java_home_version = Some("21.0.5".into());
        observations.java_home = Some(PathBuf::from(r"C:\JDK"));
        observations.path_java = Some(PathBuf::from(r"C:\old\java.exe"));
        let record = PreflightService::record(observations, "env-1", &["x86_64"]);
        let plan = plan();
        let report = assemble(&inputs(&record, &plan));
        let toolchain = report
            .checks
            .iter()
            .find(|check| check.area == PreflightArea::Toolchain)
            .expect("the toolchain area is evaluated");
        assert_eq!(toolchain.status, CheckStatus::Warn);
        assert!(toolchain.autonomous_repair_allowed);
        assert!(!toolchain.blocker);
    }

    #[test]
    fn an_absent_signing_prerequisite_never_passes_the_requirements_area() {
        // Permissions declared but signing absent is still a warning: the old
        // `&&` let this combination reach PASS while claiming signing existed.
        let check = requirements_check(&RequirementFacts {
            permissions_declared: true,
            signing_ready: false,
            ..RequirementFacts::default()
        });
        assert_eq!(check.status, CheckStatus::Warn);
        assert!(check.mitigation.contains("signing"), "{check:?}");
        // The mirror case is a warning too.
        let check = requirements_check(&RequirementFacts {
            permissions_declared: false,
            signing_ready: true,
            ..RequirementFacts::default()
        });
        assert_eq!(check.status, CheckStatus::Warn);
        assert!(check.mitigation.contains("permissions"), "{check:?}");
        // Only both observed prerequisites pass.
        let check = requirements_check(&RequirementFacts {
            permissions_declared: true,
            signing_ready: true,
            ..RequirementFacts::default()
        });
        assert_eq!(check.status, CheckStatus::Pass);
    }

    #[test]
    fn the_observed_adb_health_is_carried_into_the_device_facts() {
        let record = record();
        let plan = plan();
        let inputs = inputs(&record, &plan);
        assert_eq!(
            inputs.device.adb_healthy,
            record.capability(TOOL_PLATFORM_TOOLS) == Some(CapabilityState::Available),
            "the device facts must reflect the observed platform-tools state"
        );
        // A record without platform-tools cannot claim adb is healthy.
        let mut without_adb = record.clone();
        without_adb.capability_results.insert(
            TOOL_PLATFORM_TOOLS.to_string(),
            CapabilityState::Unavailable,
        );
        assert!(!inputs_without(&without_adb, &plan).device.adb_healthy);
    }

    fn inputs_without<'a>(
        record: &'a EnvironmentCapabilityRecord,
        plan: &'a AndroidTechnologyPlan,
    ) -> PreflightInputs<'a> {
        PreflightInputs::new(record, plan, "report-2", "session-2")
    }

    #[test]
    fn a_plan_with_no_provider_and_no_measurement_never_reaches_pass() {
        let record = record();
        let plan = plan();
        let report = assemble(&inputs(&record, &plan));
        assert_ne!(report.overall_status, OverallStatus::Pass);
        for area in PreflightArea::ALL {
            assert_eq!(
                report
                    .checks
                    .iter()
                    .filter(|check| check.area == area)
                    .count(),
                1,
                "each area is evaluated exactly once: {}",
                area.as_str()
            );
        }
    }

    #[test]
    fn a_measured_workspace_without_a_fingerprint_does_not_pass() {
        let measured = WorkspaceFacts {
            measured: true,
            writable: true,
            free_bytes: 10,
            required_bytes: 1,
            credentials_excluded: true,
            project_fingerprint_present: false,
        };
        let check = workspace_check(&measured);
        assert_eq!(check.status, CheckStatus::Warn, "{check:?}");
        assert!(!check.blocker);
        assert!(check.mitigation.contains("fingerprint"), "{check:?}");

        let bound = WorkspaceFacts {
            project_fingerprint_present: true,
            ..measured
        };
        assert_eq!(workspace_check(&bound).status, CheckStatus::Pass);
    }

    #[test]
    fn a_native_plan_without_observed_native_tools_does_not_pass_the_toolchain() {
        let mut record = record();
        for prerequisite in [
            TOOL_JAVA,
            TOOL_GRADLE,
            TOOL_ANDROID_SDK,
            TOOL_PLATFORM_TOOLS,
            TOOL_CMDLINE_TOOLS,
        ] {
            record
                .capability_results
                .insert(prerequisite.to_string(), CapabilityState::Available);
        }
        let mut plan = plan();
        // Without a native requirement the toolchain area passes.
        assert_eq!(toolchain_check(&record, &plan).status, CheckStatus::Pass);
        plan.ndk_version = Some("27.0.0".to_string());
        let check = toolchain_check(&record, &plan);
        assert_eq!(check.status, CheckStatus::Warn, "{check:?}");
        assert!(check.mitigation.contains(TOOL_NDK), "{check:?}");
        assert!(check.autonomous_repair_allowed);
    }
}
