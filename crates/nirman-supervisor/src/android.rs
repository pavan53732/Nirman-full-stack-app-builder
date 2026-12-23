//! The M4 Android commands of the supervisor: environment preflight, contract
//! admission, technology resolution, the preflight report, and project workspace
//! creation (build spec §42.1, §47.2, §79.14; TA §49.4, §73.2).
//!
//! Every command here is a deterministic authority step. The report overall
//! status is derived from the checks, the plan is resolved from requirement
//! classifications rather than a template, and a contract that is not locked is
//! rejected before any checkpoint is written.

use nirman_android::downloader::{
    DownloadDefect, DownloadOutcome, NetworkPathResolution, SystemPacEvaluator, client_for,
    download_pinned, observe_system_proxy,
};
use nirman_android::preflight::{
    HostObservations, HostProbe, PreflightService, SystemHost, TOOL_ANDROID_EMULATOR,
};
use nirman_android::provisioning::{
    DigestVerifier, LicenseAcceptance, ProvisioningComponentOutcome, ProvisioningComponentResult,
    ProvisioningDefect, ProvisioningRecordInputs, ProvisioningRun, ProvisioningState,
    Sha256Digester, ToolchainProvisioningManifest, ToolchainProvisioningRecord,
};
use nirman_android::report::{DeviceFacts, PreflightInputs, ProviderReadiness, assemble};
use nirman_android::roots;
use nirman_android::technology::{
    AndroidTechnologyResolver, ArchitecturalConcern, TechnologyDefect, TechnologyRequirements,
};
use nirman_android::unpack::unpack_archive;
use nirman_android::workspace::{
    ProjectRecord, WorkspaceDefect, checkpoint_before_mutation, plan_workspace,
};
use nirman_control_plane::{Ledger, LedgerError};
use nirman_domain::construction::{
    AndroidConstructionContract, AndroidTechnologyPlan, ContractDefect, DeploymentArtifact,
    PlanDefect, ProjectTargets, ReportDefect,
};
use nirman_domain::environment::{
    CapabilityState, EnvironmentCapabilityRecord, environment_fingerprint,
};
use nirman_ipc::UICommandEnvelope;
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

/// A failure of an Android command, before it becomes a typed UI error.
#[derive(Debug)]
pub enum AndroidError {
    /// The ledger rejected the command.
    Ledger(LedgerError),
    /// The payload, contract, plan, report, or manifest is not admissible.
    Rejected {
        /// The stable code for logs and typed errors.
        code: &'static str,
        /// A safe message that names no secret and no stack trace.
        message: String,
    },
}

impl From<LedgerError> for AndroidError {
    fn from(value: LedgerError) -> Self {
        Self::Ledger(value)
    }
}

fn rejected(code: &'static str, message: impl Into<String>) -> AndroidError {
    AndroidError::Rejected {
        code,
        message: message.into(),
    }
}

fn now_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default()
}

fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// The wire shape of an `AndroidDiagnostic` (owner TA §89.2). The record is
/// written as a durable observation of the preflight the classification already
/// decided; it carries no decision of its own.
fn diagnostic_json(diagnostic: &nirman_domain::AndroidDiagnostic) -> Value {
    json!({
        "detectedAtEpochSeconds": diagnostic.detected_at_epoch_seconds,
        "diagnosticId": diagnostic.diagnostic_id,
        "kind": diagnostic.kind,
        "message": diagnostic.message,
        "remediation": diagnostic.remediation,
        "schemaVersion": diagnostic.schema_version,
        "status": diagnostic.status,
    })
}

fn text(payload: &Value, key: &str) -> Option<String> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|value| !value.trim().is_empty())
}

fn strings(payload: &Value, key: &str) -> Result<Vec<String>, AndroidError> {
    let Some(value) = payload.get(key) else {
        return Ok(Vec::new());
    };
    if value.is_null() {
        return Ok(Vec::new());
    }
    let items = value.as_array().ok_or_else(|| {
        rejected(
            "ANDROID_PAYLOAD_INVALID",
            format!("'{key}' must be an array of strings"),
        )
    })?;
    let mut values = Vec::with_capacity(items.len());
    for item in items {
        let item = item.as_str().ok_or_else(|| {
            rejected(
                "ANDROID_PAYLOAD_INVALID",
                format!("'{key}' must be an array of strings"),
            )
        })?;
        values.push(item.to_string());
    }
    Ok(values)
}

fn level(payload: &Value, key: &str, default: u32) -> Result<u32, AndroidError> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(value) => value
            .as_u64()
            .and_then(|number| u32::try_from(number).ok())
            .ok_or_else(|| {
                rejected(
                    "ANDROID_PAYLOAD_INVALID",
                    format!("'{key}' must be an unsigned 32-bit integer"),
                )
            }),
    }
}

/// Resolve one concern token to its classification.
fn concern(token: &str) -> Result<ArchitecturalConcern, AndroidError> {
    for candidate in [
        ArchitecturalConcern::ReactiveUi,
        ArchitecturalConcern::LegacySdkUi,
        ArchitecturalConcern::RelationalStorage,
        ArchitecturalConcern::KeyValueState,
        ArchitecturalConcern::TypedObjectStorage,
        ArchitecturalConcern::AsyncState,
        ArchitecturalConcern::DeferredBackground,
        ArchitecturalConcern::ContinuousBackground,
        ArchitecturalConcern::ExactAlarms,
        ArchitecturalConcern::Networking,
        ArchitecturalConcern::ScreenNavigation,
        ArchitecturalConcern::DependencyInjection,
        ArchitecturalConcern::NativeModule,
    ] {
        if candidate.as_str() == token {
            return Ok(candidate);
        }
    }
    Err(rejected(
        "ANDROID_CONCERN_UNKNOWN",
        format!("'{token}' is not a registered requirement classification"),
    ))
}

/// What the host reported about the Android emulator accelerator (BS §79.16).
#[derive(Debug, Clone, PartialEq, Eq)]
enum AccelerationState {
    /// An accelerator is installed and usable.
    Available,
    /// Firmware virtualization is disabled, which no software can change.
    FirmwareBlocked(String),
    /// A hypervisor or accelerator driver is absent or in conflict.
    HypervisorMissing(String),
    /// Nothing conclusive was observed.
    Unknown(String),
}

impl Default for AccelerationState {
    fn default() -> Self {
        Self::Unknown("acceleration was not observed".to_string())
    }
}

impl AccelerationState {
    /// The token the environment fingerprint binds.
    fn as_str(&self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::FirmwareBlocked(_) => "firmware_blocked",
            Self::HypervisorMissing(_) => "hypervisor_missing",
            Self::Unknown(_) => "unknown",
        }
    }
}

/// Everything the preflight observed about running the emulator. It is an
/// observation, never a decision: a boot is not a delivered frame, and adb
/// presence is not target-runtime validation (BS §79.16).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct EmulatorObservation {
    /// The accelerator observation.
    acceleration: AccelerationState,
    /// Whether `emulator.exe` exists.
    emulator_installed: bool,
    /// Whether `adb` answered.
    adb_responds: bool,
    /// Every AVD name found on the host.
    avds: Vec<String>,
    /// The Nirman-managed AVD, when one exists.
    avd_id: Option<String>,
    /// Whether a boot of the managed AVD was observed.
    boot_observed: bool,
    /// The API level the booted AVD reported.
    api_level: Option<u32>,
    /// The ABI the booted AVD reported.
    abi: Option<String>,
    /// Whether the quick-boot snapshot was observed.
    snapshot_saved: bool,
    /// The quick-boot snapshot identity, when observed.
    snapshot_id: Option<String>,
    /// The readiness frame identity, when one was delivered.
    readiness_evidence_id: Option<String>,
}

/// The observation seam. Only [`SystemEmulatorProbe`] touches the machine; a
/// test substitutes its own implementation.
trait EmulatorProbe {
    /// Probe the accelerator of the given emulator binary.
    fn acceleration(&self, emulator: Option<&Path>) -> AccelerationState;
    /// Probe whether the given adb responds.
    fn adb_responds(&self, adb: Option<&Path>) -> bool;
}

/// The real probe: runs `emulator -accel-check` and `adb version`.
struct SystemEmulatorProbe;

impl EmulatorProbe for SystemEmulatorProbe {
    fn acceleration(&self, emulator: Option<&Path>) -> AccelerationState {
        let Some(emulator) = emulator else {
            return AccelerationState::Unknown(
                "the emulator binary is not installed, so acceleration was not probed".to_string(),
            );
        };
        match Command::new(emulator).arg("-accel-check").output() {
            Ok(output) => classify_accel_check(&output),
            Err(error) => {
                AccelerationState::Unknown(format!("emulator -accel-check failed: {error}"))
            }
        }
    }

    fn adb_responds(&self, adb: Option<&Path>) -> bool {
        let Some(adb) = adb else {
            return false;
        };
        Command::new(adb)
            .arg("version")
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    }
}

/// Classify the output of `emulator -accel-check`. The command's exit status is
/// not sufficient: it can succeed while reporting that no accelerator is usable.
fn classify_accel_check(output: &std::process::Output) -> AccelerationState {
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    let lowered = text.to_ascii_lowercase();
    let first_line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .to_string();
    let line_or = |fallback: &str| {
        if first_line.is_empty() {
            fallback.to_string()
        } else {
            first_line.clone()
        }
    };
    if lowered.contains("is installed and usable") {
        return AccelerationState::Available;
    }
    if (lowered.contains("vt-x")
        && (lowered.contains("disabled") || lowered.contains("not enabled")))
        || (lowered.contains("bios") && lowered.contains("virtualization"))
        || lowered.contains("firmware")
    {
        return AccelerationState::FirmwareBlocked(line_or(
            "firmware virtualization is disabled in UEFI/BIOS",
        ));
    }
    if lowered.contains("hypervisor")
        || lowered.contains("hyper-v")
        || lowered.contains("haxm")
        || lowered.contains("whpx")
        || lowered.contains("aehd")
    {
        return AccelerationState::HypervisorMissing(line_or(
            "no usable hypervisor was found for the emulator",
        ));
    }
    AccelerationState::Unknown(line_or(&format!(
        "emulator -accel-check exited with {}",
        output.status
    )))
}

/// Observe the emulator through the host facts and the probe.
fn observe_emulator(host: &HostObservations, probe: &dyn EmulatorProbe) -> EmulatorObservation {
    EmulatorObservation {
        acceleration: probe.acceleration(host.emulator.as_deref()),
        emulator_installed: host.emulator.is_some(),
        adb_responds: probe.adb_responds(host.adb.as_deref()),
        avds: host.avds.clone(),
        // TA §49.4 names the managed AVD under the `nirman-` prefix; an
        // unrelated AVD is never taken for it.
        avd_id: host
            .avds
            .iter()
            .find(|name| name.starts_with("nirman-"))
            .cloned(),
        ..EmulatorObservation::default()
    }
}

/// Classify the emulator capability from the observation (BS §79.16). Without
/// acceleration, emulator-backed validation is `UNAVAILABLE`; host tools such
/// as adb never raise target-runtime validation, and only a delivered frame
/// could ever make it `AVAILABLE`.
fn classify_emulator(record: &mut EnvironmentCapabilityRecord, observation: &EmulatorObservation) {
    let (emulator, runtime, action): (CapabilityState, CapabilityState, Option<String>) =
        match &observation.acceleration {
            AccelerationState::Available => {
                if !observation.emulator_installed {
                    (
                        CapabilityState::Repairable,
                        CapabilityState::Unavailable,
                        Some("provision the Android emulator".to_string()),
                    )
                } else if !observation.adb_responds {
                    (
                        CapabilityState::Repairable,
                        CapabilityState::Unavailable,
                        Some("provision platform-tools so adb answers".to_string()),
                    )
                } else if observation.avd_id.is_none() {
                    let detail = if observation.avds.is_empty() {
                        "create the Nirman-managed AVD".to_string()
                    } else {
                        format!(
                            "create the Nirman-managed AVD; the host's {} AVD(s) are not adopted",
                            observation.avds.len()
                        )
                    };
                    (
                        CapabilityState::Repairable,
                        CapabilityState::Unavailable,
                        Some(detail),
                    )
                } else if !observation.boot_observed {
                    (
                        CapabilityState::Repairable,
                        CapabilityState::Repairable,
                        Some("boot the Nirman-managed AVD once".to_string()),
                    )
                } else {
                    // A boot is not a delivered frame, so runtime validation
                    // stays repairable, never available.
                    (
                        CapabilityState::Available,
                        CapabilityState::Repairable,
                        Some("deliver one preview frame to prove readiness".to_string()),
                    )
                }
            }
            AccelerationState::FirmwareBlocked(reason) => (
                CapabilityState::Unavailable,
                CapabilityState::Unavailable,
                Some(format!(
                    "enable firmware virtualization in UEFI/BIOS: {reason}"
                )),
            ),
            AccelerationState::HypervisorMissing(reason) => (
                CapabilityState::UserRequired,
                CapabilityState::Unavailable,
                Some(format!(
                    "enable a Windows hypervisor for the emulator: {reason}"
                )),
            ),
            AccelerationState::Unknown(reason) => {
                if observation.emulator_installed {
                    (
                        CapabilityState::UserRequired,
                        CapabilityState::Unavailable,
                        Some(format!("verify emulator acceleration: {reason}")),
                    )
                } else {
                    (
                        CapabilityState::Repairable,
                        CapabilityState::Unavailable,
                        Some(
                            "provision the Android emulator, then verify acceleration".to_string(),
                        ),
                    )
                }
            }
        };
    record
        .capability_results
        .insert(TOOL_ANDROID_EMULATOR.to_string(), emulator);
    record.runtime_validation_available = runtime;
    if let Some(action) = action {
        record.required_user_actions.push(action);
    }
}

/// Bind the additional emulator observations into the environment fingerprint,
/// so evidence taken on a machine with a different accelerator is invalidated
/// (CLAUSE.PLATFORM.EVIDENCE_ENV_BINDING).
fn rebind_environment_fingerprint(
    record: &mut EnvironmentCapabilityRecord,
    observation: &EmulatorObservation,
) {
    let base = record.environment_fingerprint.clone();
    record.environment_fingerprint = environment_fingerprint(
        &[],
        &[
            ("preflight", &base),
            ("emulator_acceleration", observation.acceleration.as_str()),
            (
                "adb",
                if observation.adb_responds {
                    "responding"
                } else {
                    "absent"
                },
            ),
            (
                "managed_avd",
                if observation.avd_id.is_some() {
                    "present"
                } else {
                    "absent"
                },
            ),
        ],
    );
}

/// The device facts of the report, derived from the observation rather than
/// defaulted.
fn device_facts(observation: &EmulatorObservation) -> DeviceFacts {
    DeviceFacts {
        managed_avd_present: observation.avd_id.is_some(),
        boot_observed: observation.boot_observed,
        api_level: observation.api_level,
        abi: observation.abi.clone(),
        adb_healthy: observation.adb_responds,
    }
}

/// Build the resolver requirements. The contract supplies identity, package,
/// and versions; the payload supplies classification, SDK levels, and optional
/// dependencies. No template choice is accepted.
fn requirements_from(
    payload: &Value,
    contract: Option<&AndroidConstructionContract>,
    project_scope: &str,
) -> Result<TechnologyRequirements, AndroidError> {
    let project_id = contract
        .map(|contract| contract.project_id.clone())
        .or_else(|| text(payload, "projectId"))
        .unwrap_or_else(|| project_scope.to_string());
    let plan_id = text(payload, "planId")
        .or_else(|| contract.map(|contract| contract.technology_plan_ref.clone()))
        .unwrap_or_else(|| format!("plan-{project_id}"));

    // TA §73.2: the resolver receives requirements, never a template or a
    // framework picker. A proposal that carries either is rejected here rather
    // than silently ignored.
    let template_selection = match payload.get("templateSelection") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let selection = value.as_str().ok_or_else(|| {
                rejected(
                    "ANDROID_PAYLOAD_INVALID",
                    "'templateSelection' must be a string",
                )
            })?;
            if selection.trim().is_empty() {
                None
            } else {
                Some(selection.to_string())
            }
        }
    };
    if let Some(selection) = template_selection {
        return Err(rejected(
            "TECHNOLOGY_TEMPLATE_SELECTION_REJECTED",
            format!(
                "'{selection}' is a user-facing template selection; the resolver lowers requirements, not templates (TA §73.2)"
            ),
        ));
    }
    let framework_selection = strings(payload, "frameworkSelection")?;
    if !framework_selection.is_empty() {
        return Err(rejected(
            "TECHNOLOGY_FRAMEWORK_SELECTION_REJECTED",
            format!(
                "framework selection {:?} is not accepted; the generated target is native Android and the resolver selects the architecture (TA §73.2)",
                framework_selection
            ),
        ));
    }

    let mut targets = ProjectTargets::android_apk();
    if payload
        .get("packagingRequiresAab")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        targets.packaging_requires_aab = true;
        targets.deployment_artifacts.push(DeploymentArtifact::Aab);
    }

    let capabilities = strings(payload, "capabilities")?;
    let requested_capabilities = if capabilities.is_empty() {
        vec!["CAP.ANDROID.UI.COMPOSE".to_string()]
    } else {
        capabilities
    };

    let concern_tokens = strings(payload, "concerns")?;
    let concerns = if concern_tokens.is_empty() {
        vec![ArchitecturalConcern::ReactiveUi]
    } else {
        concern_tokens
            .iter()
            .map(|token| concern(token))
            .collect::<Result<Vec<_>, _>>()?
    };

    Ok(TechnologyRequirements {
        plan_id,
        project_id: project_id.clone(),
        revision: text(payload, "planRevision").unwrap_or_else(|| "plan-revision-1".to_string()),
        capability_profile_id: text(payload, "capabilityProfileId")
            .unwrap_or_else(|| format!("profile-{project_id}")),
        targets,
        requested_capabilities,
        concerns,
        native_modules: strings(payload, "nativeModules")?,
        requested_dependencies: strings(payload, "dependencies")?,
        package_id: contract
            .map(|contract| contract.package_id.clone())
            .or_else(|| text(payload, "packageId"))
            .unwrap_or_else(|| "com.nirman.generated".to_string()),
        version_code: contract
            .map(|contract| contract.version_code)
            .unwrap_or(level(payload, "versionCode", 1)?),
        version_name: contract
            .map(|contract| contract.version_name.clone())
            .unwrap_or_else(|| text(payload, "versionName").unwrap_or_else(|| "1.0.0".to_string())),
        min_sdk: level(payload, "minSdk", 24)?,
        target_sdk: level(payload, "targetSdk", 35)?,
        compile_sdk: level(payload, "compileSdk", 35)?,
        template_selection: None,
        framework_selection: Vec::new(),
    })
}

fn resolve_plan(
    requirements: &TechnologyRequirements,
) -> Result<AndroidTechnologyPlan, AndroidError> {
    AndroidTechnologyResolver::resolve(requirements).map_err(|defect| {
        let detail = match defect {
            TechnologyDefect::InvalidPlan(defect) => plan_defect_code(defect),
            other => other.code(),
        };
        rejected(
            "ANDROID_TECHNOLOGY_PLAN_REJECTED",
            format!("{}: {detail}", defect.code()),
        )
    })
}

fn plan_defect_code(defect: PlanDefect) -> &'static str {
    defect.code()
}

fn report_defect_code(defect: ReportDefect) -> &'static str {
    defect.code()
}

fn contract_defect_code(defect: ContractDefect) -> &'static str {
    defect.code()
}

/// Read the contract from the payload and admit it.
fn admit_contract(payload: &Value) -> Result<Option<AndroidConstructionContract>, AndroidError> {
    let Some(value) = payload.get("contract") else {
        return Ok(None);
    };
    let contract: AndroidConstructionContract =
        serde_json::from_value(value.clone()).map_err(|error| {
            rejected(
                "ANDROID_CONTRACT_MALFORMED",
                format!("the construction contract is not a canonical record: {error}"),
            )
        })?;
    contract.validate().map_err(|defect| {
        rejected(
            "ANDROID_CONTRACT_REJECTED",
            format!(
                "{}: the construction contract is not admissible",
                contract_defect_code(defect)
            ),
        )
    })?;
    Ok(Some(contract))
}

/// The verified download step of `android.toolchain.preflight`. The host's
/// network path is classified, the licence is only what the user accepted, and
/// every archive is verified before it can be installed. A proxy that demands
/// credentials or intercepts TLS ends the run in `WAITING_NETWORK` naming the
/// proxy host: Nirman never prompts for a proxy password.
fn provision_toolchain(
    manifest: &ToolchainProvisioningManifest,
    payload: &Value,
    environment_id: &str,
    account_sid: &str,
    environment_fingerprint: &str,
    emulator: &EmulatorObservation,
) -> Result<Value, AndroidError> {
    let resolution = observe_system_proxy();
    let started_at = iso8601_now();
    let run_id = text(payload, "provisioningRunId")
        .unwrap_or_else(|| format!("provisioning-{}-{}", environment_id, now_millis()));
    let mut run = ProvisioningRun::start(manifest).map_err(|defect| {
        rejected(
            "ANDROID_MANIFEST_REJECTED",
            format!(
                "{}: the provisioning manifest is not admissible",
                defect.code()
            ),
        )
    })?;

    // Without the user's own acceptance the run stays at CONSENT_REQUIRED and
    // nothing is downloaded: the licence is not Nirman's to accept.
    if let Some(acceptance) = payload.get("licenseAcceptance") {
        let acceptance = LicenseAcceptance {
            license_sha256: text(acceptance, "licenseHash").unwrap_or_default(),
            manifest_version: manifest.manifest_version.clone(),
            accepted_at: text(acceptance, "acceptedAt").unwrap_or_default(),
            account: text(acceptance, "acceptedByAccountSid").unwrap_or_default(),
        };
        run.accept_license(manifest, acceptance).map_err(|defect| {
            rejected(
                "ANDROID_LICENSE_REJECTED",
                format!(
                    "{}: the licence acceptance is not admissible",
                    defect.code()
                ),
            )
        })?;
    }

    if run.state == ProvisioningState::ConsentRequired {
        let record = run.record(ProvisioningRecordInputs {
            provisioning_run_id: &run_id,
            environment_id,
            windows_account_sid: account_sid,
            network_path: resolution.network_path.as_str(),
            proxy_host: resolution.proxy_host.as_deref(),
            component_results: Vec::new(),
            started_at: &started_at,
            completed_at: Some(&started_at),
        });
        return Ok(json!({ "record": record, "downloads": [], "network": resolution }));
    }

    let free_bytes = payload
        .get("freeBytes")
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            rejected(
                "ANDROID_DISK_GATE_MISSING",
                "provisioning requires the observed free bytes in \"freeBytes\"",
            )
        })?;
    run.disk_gate(manifest, free_bytes).map_err(|defect| {
        rejected(
            "ANDROID_DISK_GATE_FAILED",
            format!("{}: the toolchain does not fit", defect.code()),
        )
    })?;

    let toolchain_root = roots::toolchain_root(account_sid);
    let mut downloads = Vec::new();
    let mut components = Vec::new();
    for pin in &manifest.components {
        let outcome = block_on_download(pin.clone(), resolution.clone());
        match outcome {
            Ok(outcome) => {
                run.verify_component(manifest, &pin.component, &outcome.bytes, &Sha256Digester)
                    .map_err(|defect| {
                        rejected(
                            "ANDROID_INTEGRITY_FAILED",
                            format!(
                                "{}: the downloaded archive is not admissible",
                                defect.code()
                            ),
                        )
                    })?;
                // Only a verified archive is unpacked, and only into the
                // per-user toolchain root the install path names.
                let unpacked = unpack_archive(
                    &pin.component,
                    &outcome.bytes,
                    std::path::Path::new(&toolchain_root),
                    &pin.install_path,
                )
                .map_err(|defect| {
                    rejected(
                        "ANDROID_UNPACK_FAILED",
                        format!("{}: {}", defect.code(), defect.detail()),
                    )
                })?;
                run.install(manifest, &pin.component).map_err(|defect| {
                    rejected(
                        "ANDROID_PROVISION_STATE_REJECTED",
                        format!("{}: the install cannot be recorded", defect.code()),
                    )
                })?;
                components.push(ProvisioningComponentResult {
                    component_id: pin.component.clone(),
                    source: pin.url.clone(),
                    expected_sha256: pin.sha256.clone(),
                    observed_sha256: Some(outcome.observed_sha256.clone()),
                    installed_path: Some(unpacked.destination.to_string_lossy().into_owned()),
                    result: ProvisioningComponentOutcome::Installed,
                });
                downloads.push(json!({
                    "component": pin.component,
                    "source": pin.url,
                    "bytes": outcome.bytes.len(),
                    "files": unpacked.files,
                    "installedBytes": unpacked.bytes,
                    "installedPath": unpacked.destination.to_string_lossy(),
                    "observedSha256": outcome.observed_sha256,
                    "networkPath": outcome.network_path.as_str(),
                    "proxyHost": outcome.proxy_host,
                    "verified": true,
                }));
            }
            Err(defect) => {
                let detail = defect.detail();
                components.push(ProvisioningComponentResult {
                    component_id: pin.component.clone(),
                    source: pin.url.clone(),
                    expected_sha256: pin.sha256.clone(),
                    observed_sha256: None,
                    installed_path: None,
                    result: ProvisioningComponentOutcome::Failed,
                });
                downloads.push(json!({
                    "component": pin.component,
                    "source": pin.url,
                    "verified": false,
                    "classification": defect.code(),
                    "detail": detail,
                }));
                if defect.proxy_host().is_some() {
                    // A proxy condition is the user's to resolve; the run waits
                    // for a successful probe rather than retrying on a timer.
                    run.wait_for_network(&detail).map_err(|failure| {
                        rejected(
                            "ANDROID_PROVISION_STATE_REJECTED",
                            format!("{}: the run cannot wait for the network", failure.code()),
                        )
                    })?;
                }
                break;
            }
        }
    }

    // A complete toolchain still cannot boot an emulator until an accelerator is
    // enabled. A run that asked for the emulator advances the observable
    // readiness sequence, and records a typed decision for every step the run
    // could not observe instead of claiming it.
    let mut readiness = ReadinessRecord::default();
    if payload.get("emulator").and_then(Value::as_bool) == Some(true)
        && run.state == ProvisioningState::Installing
        && run.installed.len() == manifest.components.len()
    {
        readiness = drive_emulator_readiness(&mut run, emulator).map_err(|defect| {
            rejected(
                "ANDROID_PROVISION_STATE_REJECTED",
                format!("{}: the readiness step cannot be recorded", defect.code()),
            )
        })?;
    }

    let completed_at = iso8601_now();
    let mut record = run.record(ProvisioningRecordInputs {
        provisioning_run_id: &run_id,
        environment_id,
        windows_account_sid: account_sid,
        network_path: resolution.network_path.as_str(),
        proxy_host: resolution.proxy_host.as_deref(),
        component_results: components,
        started_at: &started_at,
        completed_at: Some(&completed_at),
    });
    apply_readiness(&mut record, &readiness, environment_fingerprint);
    Ok(json!({ "record": record, "downloads": downloads, "network": resolution }))
}

/// What the readiness sequence determined. A field stays empty when the run did
/// not observe it, and a decision id names what the user must still do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ReadinessRecord {
    /// The hypervisor action the run determined; `NONE` means no action was
    /// performed by this run.
    hypervisor_action: &'static str,
    /// The managed AVD identity, when one exists.
    avd_id: Option<String>,
    /// The quick-boot snapshot identity, when one exists.
    snapshot_id: Option<String>,
    /// The readiness frame identity, when one was delivered.
    readiness_evidence_id: Option<String>,
    /// The durable `USER_REQUIRED` decisions the unobserved steps leave open.
    decision_ids: Vec<String>,
}

/// Advance the provisioning run through the readiness sequence TA §49.4
/// defines, using only what the observation proves. Every step that is not
/// observed becomes a typed decision rather than a hardcoded success.
fn drive_emulator_readiness(
    run: &mut ProvisioningRun,
    observation: &EmulatorObservation,
) -> Result<ReadinessRecord, ProvisioningDefect> {
    let mut readiness = ReadinessRecord {
        hypervisor_action: "NONE",
        ..ReadinessRecord::default()
    };
    match &observation.acceleration {
        AccelerationState::FirmwareBlocked(_) => {
            readiness.hypervisor_action = "FIRMWARE_BLOCKED";
            run.require_hypervisor()?;
            run.transition(ProvisioningState::UserRequired)?;
            readiness
                .decision_ids
                .push("enable-firmware-virtualization".to_string());
            return Ok(readiness);
        }
        AccelerationState::HypervisorMissing(_) => {
            run.require_hypervisor()?;
            run.transition(ProvisioningState::UserRequired)?;
            readiness.decision_ids.push("enable-hypervisor".to_string());
            return Ok(readiness);
        }
        AccelerationState::Unknown(_) => {
            run.transition(ProvisioningState::UserRequired)?;
            readiness
                .decision_ids
                .push("verify-emulator-acceleration".to_string());
            return Ok(readiness);
        }
        AccelerationState::Available => {}
    }

    let Some(avd_id) = observation.avd_id.clone() else {
        run.transition(ProvisioningState::UserRequired)?;
        readiness
            .decision_ids
            .push("create-managed-avd".to_string());
        return Ok(readiness);
    };
    readiness.avd_id = Some(avd_id);
    run.transition(ProvisioningState::AvdCreating)?;
    if !observation.boot_observed {
        run.transition(ProvisioningState::UserRequired)?;
        readiness.decision_ids.push("boot-managed-avd".to_string());
        return Ok(readiness);
    }
    run.transition(ProvisioningState::FirstBoot)?;
    if !observation.snapshot_saved {
        run.transition(ProvisioningState::UserRequired)?;
        readiness
            .decision_ids
            .push("save-quick-boot-snapshot".to_string());
        return Ok(readiness);
    }
    run.save_snapshot()?;
    readiness.snapshot_id = observation.snapshot_id.clone();
    match &observation.readiness_evidence_id {
        Some(evidence_id) => {
            run.prove_readiness(evidence_id)?;
            readiness.readiness_evidence_id = Some(evidence_id.clone());
        }
        None => {
            run.record_unverified(
                "the toolchain is installed and the AVD booted, but no preview frame was delivered",
            )?;
            readiness
                .decision_ids
                .push("deliver-readiness-frame".to_string());
        }
    }
    Ok(readiness)
}

/// Copy only the determined readiness facts into the canonical record. Fields
/// the run did not determine stay empty, and `userRequiredDecisionIds` names
/// them.
fn apply_readiness(
    record: &mut ToolchainProvisioningRecord,
    readiness: &ReadinessRecord,
    environment_fingerprint: &str,
) {
    record.hypervisor_action = readiness.hypervisor_action.to_string();
    record.avd_id = readiness.avd_id.clone();
    record.snapshot_id = readiness.snapshot_id.clone();
    if readiness.readiness_evidence_id.is_some() {
        record.readiness_evidence_id = readiness.readiness_evidence_id.clone();
    }
    record.user_required_decision_ids = readiness.decision_ids.clone();
    record.environment_fingerprint_after = Some(environment_fingerprint.to_string());
}

/// Download one component on its own thread, so the synchronous command path
/// never nests a runtime.
fn block_on_download(
    pin: nirman_android::provisioning::ComponentPin,
    resolution: NetworkPathResolution,
) -> Result<DownloadOutcome, DownloadDefect> {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("a current-thread runtime is creatable");
                runtime.block_on(async move {
                    // A PAC-configured host has no proxy until the script is
                    // evaluated for this component's URL. The host's own
                    // resolver supplies the answer; when it is unavailable the
                    // path stays `WAITING_NETWORK` and `client_for` returns the
                    // typed evaluation-required defect rather than connecting
                    // direct around the configured proxy.
                    let resolution = resolution.resolve_pac(Some(&SystemPacEvaluator), &pin.url);
                    let client = client_for(&resolution)?;
                    download_pinned(&client, &pin, &resolution).await
                })
            })
            .join()
            .expect("the download thread does not panic")
    })
}

/// The signed release manifest compiled into this build and the SHA-256 of its
/// exact bytes. Provisioning admits only this manifest (TA §49.4): a manifest
/// supplied by the caller is never a source of URLs or digests. No release
/// manifest is present in this tree yet, so provisioning fails closed as
/// `USER_REQUIRED` instead of downloading anything. When one is added, both
/// entries are filled from the signed release artifact; the digest is verified
/// here and no key is invented.
const RELEASE_MANIFEST: Option<(&str, &str)> = None;

/// The release manifest, verified against the digest compiled into the build.
fn release_manifest() -> Result<ToolchainProvisioningManifest, AndroidError> {
    let Some((manifest_json, expected_sha256)) = RELEASE_MANIFEST else {
        return Err(rejected(
            "ANDROID_RELEASE_MANIFEST_UNAVAILABLE",
            "toolchain provisioning requires the signed Nirman release manifest and this build carries none; the request is USER_REQUIRED and no download was attempted",
        ));
    };
    let observed_sha256 = Sha256Digester.sha256_hex(manifest_json.as_bytes());
    if observed_sha256 != expected_sha256 {
        return Err(rejected(
            "ANDROID_RELEASE_MANIFEST_UNVERIFIED",
            format!(
                "the compiled release manifest digest {observed_sha256} does not match the pinned {expected_sha256}; no download was attempted"
            ),
        ));
    }
    let manifest: ToolchainProvisioningManifest =
        serde_json::from_str(manifest_json).map_err(|error| {
            rejected(
                "ANDROID_MANIFEST_MALFORMED",
                format!("the release manifest is not a canonical record: {error}"),
            )
        })?;
    manifest.validate().map_err(|defect| {
        rejected(
            "ANDROID_MANIFEST_REJECTED",
            format!("{}: the release manifest is not admissible", defect.code()),
        )
    })?;
    Ok(manifest)
}

/// The manifest the payload proposes, when it carries one. It is summarized for
/// the caller and is never admitted for provisioning: only [`release_manifest`]
/// is.
fn provisioning_manifest(
    payload: &Value,
) -> Result<Option<ToolchainProvisioningManifest>, AndroidError> {
    let Some(value) = payload.get("provisioningManifest") else {
        return Ok(None);
    };
    let manifest: ToolchainProvisioningManifest =
        serde_json::from_value(value.clone()).map_err(|error| {
            rejected(
                "ANDROID_MANIFEST_MALFORMED",
                format!("the provisioning manifest is not a canonical record: {error}"),
            )
        })?;
    Ok(Some(manifest))
}

/// What a caller sees of the manifest before any byte is downloaded.
fn summary_of(manifest: &ToolchainProvisioningManifest) -> Value {
    let defect = manifest.validate().err().map(|defect| defect.code());
    json!({
        "manifestVersion": manifest.manifest_version,
        "manifestValid": defect.is_none(),
        "defect": defect,
        "componentCount": manifest.components.len(),
        "downloadBytes": manifest.total_download_bytes(),
        "requiredFreeBytes": manifest.required_free_bytes(),
        "licenseHashes": manifest.license_hashes(),
    })
}

/// Run one Android command.
pub fn execute(
    ledger: &Ledger,
    envelope: &UICommandEnvelope,
    kind: &str,
) -> Result<Value, AndroidError> {
    match kind {
        "android.toolchain.preflight" => preflight(ledger, envelope),
        "android.construction.create" => construction(ledger, envelope),
        "android.requirements.evaluate" => evaluate(ledger, envelope),
        "android.synthesis.build" => synthesis(ledger, envelope),
        "android.project.scaffold" => scaffold(ledger, envelope),
        other => Err(rejected(
            "ANDROID_COMMAND_UNAVAILABLE",
            format!("command '{other}' is registered but this build does not serve it yet"),
        )),
    }
}

/// `android.toolchain.preflight`: observe the host, classify its capabilities,
/// and record the result as one durable event.
fn preflight(ledger: &Ledger, envelope: &UICommandEnvelope) -> Result<Value, AndroidError> {
    preflight_with(ledger, envelope, &SystemHost, &SystemEmulatorProbe)
}

/// [`preflight`] over an injectable host and emulator probe, so a test observes
/// a fake machine instead of touching this one.
fn preflight_with(
    ledger: &Ledger,
    envelope: &UICommandEnvelope,
    host: &dyn HostProbe,
    probe: &dyn EmulatorProbe,
) -> Result<Value, AndroidError> {
    let environment_id = text(&envelope.payload, "environmentId")
        .unwrap_or_else(|| format!("env-{}-{}", envelope.project_scope, now_millis()));
    let observations = host.observe();
    let emulator = observe_emulator(&observations, probe);
    let mut record = PreflightService::record(observations, &environment_id, &["x86_64"]);
    classify_emulator(&mut record, &emulator);
    rebind_environment_fingerprint(&mut record, &emulator);
    let environment_fingerprint = record.environment_fingerprint.clone();
    let diagnostics: Vec<Value> =
        nirman_android::capability::diagnostics_from_environment(&record, now_seconds())
            .iter()
            .map(diagnostic_json)
            .collect();
    // The payload's manifest is summarized for the caller only. It is never a
    // source for provisioning.
    let manifest = provisioning_manifest(&envelope.payload)?;
    let provisioning = manifest.as_ref().map(summary_of);
    let task_id = text(&envelope.payload, "taskId");

    ledger.record_event(
        &envelope.project_scope,
        "environment.classified",
        task_id.as_deref(),
        json!({ "environment": record, "diagnostics": diagnostics }),
    )?;

    // Only a caller that asks for the download gets one, and only from the
    // signed release manifest with the user's own licence acceptance; the
    // preflight alone never touches the network.
    let provisioned = if asks_to_provision(&envelope.payload) {
        let account_sid = text(&envelope.payload, "windowsAccountSid").ok_or_else(|| {
            rejected(
                "ANDROID_SID_REQUIRED",
                "provisioning requires the Windows account SID in \"windowsAccountSid\"",
            )
        })?;
        let manifest = release_manifest()?;
        let result = provision_toolchain(
            &manifest,
            &envelope.payload,
            &environment_id,
            &account_sid,
            &environment_fingerprint,
            &emulator,
        )?;
        ledger.record_event(
            &envelope.project_scope,
            "environment.toolchain.provisioned",
            task_id.as_deref(),
            json!({ "record": result["record"], "downloads": result["downloads"] }),
        )?;
        Some(result)
    } else {
        None
    };

    Ok(json!({
        "environment": record,
        "diagnostics": diagnostics,
        "provisioning": provisioning,
        "provisioned": provisioned,
    }))
}

/// Whether the caller asked for the verified download, not merely the manifest
/// check.
fn asks_to_provision(payload: &Value) -> bool {
    payload.get("provision").and_then(Value::as_bool) == Some(true)
}

/// `android.construction.create`: admit the locked contract, check in before the
/// mutation, resolve the plan, and record both records.
fn construction(ledger: &Ledger, envelope: &UICommandEnvelope) -> Result<Value, AndroidError> {
    let contract = admit_contract(&envelope.payload)?.ok_or_else(|| {
        rejected(
            "ANDROID_CONTRACT_MISSING",
            "android.construction.create requires a \"contract\" payload",
        )
    })?;
    let task_id = text(&envelope.payload, "taskId");
    let checkpoint = match task_id.as_deref() {
        Some(task_id) => Some(ledger.create_checkpoint(task_id, "android.construction.create")?),
        None => None,
    };

    let requirements =
        requirements_from(&envelope.payload, Some(&contract), &envelope.project_scope)?;
    let mut plan = resolve_plan(&requirements)?;
    plan.locked_at = contract.locked_at.clone();
    plan.locked_by = contract.locked_by.clone();
    plan.validate().map_err(|defect| {
        rejected(
            "ANDROID_TECHNOLOGY_PLAN_REJECTED",
            format!(
                "{}: the resolved plan is not admissible",
                plan_defect_code(defect)
            ),
        )
    })?;

    ledger.record_event(
        &envelope.project_scope,
        "android.construction.created",
        task_id.as_deref(),
        json!({ "contract": contract, "checkpoint": checkpoint }),
    )?;
    ledger.record_event(
        &envelope.project_scope,
        "android.technology.plan.resolved",
        task_id.as_deref(),
        json!({ "plan": plan, "planFingerprint": plan.fingerprint() }),
    )?;

    Ok(json!({
        "contract": contract,
        "plan": plan,
        "planFingerprint": plan.fingerprint(),
        "checkpoint": checkpoint,
    }))
}

/// `android.requirements.evaluate`: resolve the plan, observe the host, and
/// assemble the preflight report bound to both records.
fn evaluate(ledger: &Ledger, envelope: &UICommandEnvelope) -> Result<Value, AndroidError> {
    evaluate_with(ledger, envelope, &SystemHost, &SystemEmulatorProbe)
}

/// [`evaluate`] over an injectable host and emulator probe.
fn evaluate_with(
    ledger: &Ledger,
    envelope: &UICommandEnvelope,
    host: &dyn HostProbe,
    probe: &dyn EmulatorProbe,
) -> Result<Value, AndroidError> {
    let contract = admit_contract(&envelope.payload)?;
    let requirements = requirements_from(
        &envelope.payload,
        contract.as_ref(),
        &envelope.project_scope,
    )?;
    let plan = resolve_plan(&requirements)?;
    let plan_fingerprint = plan.fingerprint();

    let environment_id = text(&envelope.payload, "environmentId")
        .unwrap_or_else(|| format!("env-{}-{}", envelope.project_scope, now_millis()));
    let observations = host.observe();
    let emulator = observe_emulator(&observations, probe);
    let mut record = PreflightService::record(observations, &environment_id, &["x86_64"]);
    classify_emulator(&mut record, &emulator);
    rebind_environment_fingerprint(&mut record, &emulator);

    let report_id = text(&envelope.payload, "reportId")
        .unwrap_or_else(|| format!("report-{}-{}", envelope.project_scope, now_millis()));
    let session_id =
        text(&envelope.payload, "sessionId").unwrap_or_else(|| envelope.correlation_id.clone());
    let mut inputs = PreflightInputs::new(&record, &plan, &report_id, &session_id);
    inputs.provider = match text(&envelope.payload, "providerReadiness").as_deref() {
        Some("READY") => ProviderReadiness::Ready,
        Some("MODEL_UNSUPPORTED") => ProviderReadiness::ModelUnsupported,
        _ => ProviderReadiness::NotConfigured,
    };
    // The device facts are the recorded observation, never defaults: adb
    // health and AVD presence come from what was probed.
    inputs.device = device_facts(&emulator);
    let report = assemble(&inputs);
    report.validate().map_err(|defect| {
        rejected(
            "ANDROID_PREFLIGHT_REPORT_REJECTED",
            format!(
                "{}: the report is not admissible",
                report_defect_code(defect)
            ),
        )
    })?;

    let task_id = text(&envelope.payload, "taskId");
    ledger.record_event(
        &envelope.project_scope,
        "environment.classified",
        task_id.as_deref(),
        json!({ "environment": record }),
    )?;
    ledger.record_event(
        &envelope.project_scope,
        "android.technology.plan.resolved",
        task_id.as_deref(),
        json!({ "plan": plan, "planFingerprint": plan_fingerprint }),
    )?;
    ledger.record_event(
        &envelope.project_scope,
        "android.preflight.report_assembled",
        task_id.as_deref(),
        json!({ "report": report, "planFingerprint": plan_fingerprint }),
    )?;

    Ok(json!({
        "plan": plan,
        "planFingerprint": plan_fingerprint,
        "environment": record,
        "report": report,
        "overallStatus": report.overall_status,
        "blockers": report.blockers().len(),
    }))
}

/// An ISO 8601 UTC timestamp for a record, from the system clock. The civil
/// date comes from the day count since 1970-01-01, so no calendar library is
/// needed.
fn iso8601_now() -> String {
    let seconds = (now_millis() / 1000) as i64;
    let days = seconds.div_euclid(86_400);
    let time_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        time_of_day / 3600,
        (time_of_day % 3600) / 60,
        time_of_day % 60
    )
}

/// The civil date of a day count since 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    } as u32;
    (year + i64::from(month <= 2), month, day)
}

/// Build the canonical `Project` record from the payload. The root path is
/// derived from the account SID when the payload does not name one, so a caller
/// cannot place a workspace outside the managed root.
fn project_from_payload(payload: &Value, sid: &str) -> Result<ProjectRecord, AndroidError> {
    let project = payload.get("project").unwrap_or(&Value::Null);
    let id = text(project, "id")
        .or_else(|| text(payload, "projectId"))
        .ok_or_else(|| rejected("ANDROID_PROJECT_INVALID", "the project carries no id"))?;
    let name = text(project, "name").unwrap_or_else(|| id.clone());
    let now = iso8601_now();
    let root_path = text(project, "rootPath")
        .or_else(|| text(payload, "rootPath"))
        .unwrap_or_else(|| roots::project_root(sid, &id));
    let target_platforms = match project.get("targetPlatforms") {
        Some(Value::Null) | None => vec!["android".to_string()],
        Some(_) => strings(project, "targetPlatforms")?,
    };
    Ok(ProjectRecord {
        id,
        name,
        root_path,
        project_type: "android".to_string(),
        framework: text(project, "framework")
            .unwrap_or_else(|| "android.compose.kotlin".to_string()),
        target_platforms,
        created_at: text(project, "createdAt").unwrap_or_else(|| now.clone()),
        updated_at: text(project, "updatedAt").unwrap_or(now),
        active_checkpoint_id: text(project, "activeCheckpointId"),
        provider_profile_id: text(project, "providerProfileId"),
        policy_id: text(project, "policyId"),
    })
}

fn workspace_defect(error: WorkspaceDefect) -> AndroidError {
    rejected(
        "ANDROID_WORKSPACE_REJECTED",
        format!("{}: {error:?}", error.code()),
    )
}

/// `android.synthesis.build`: record the synthesis plan and build provenance of
/// a locked construction contract.
///
/// Build spec §76.1 registers this command as "record the Android synthesis plan
/// and build provenance". The synthesis path is the one this module owns: the
/// admitted contract is the synthesis authority's input, and the resolved
/// `AndroidTechnologyPlan` is the synthesis decision — which Android
/// technologies, and in which composition, the project is built from. Recording
/// those together binds the plan to the contract revision it was resolved for,
/// and binds the provenance a caller observed (build identity, artifact
/// digests) to that same plan.
///
/// The only genuinely unavailable precondition is a locked contract: without
/// one there is no admitted synthesis input, and the command refuses with
/// `ANDROID_CONTRACT_MISSING` instead of recording an unbacked plan.
fn synthesis(ledger: &Ledger, envelope: &UICommandEnvelope) -> Result<Value, AndroidError> {
    let contract = admit_contract(&envelope.payload)?.ok_or_else(|| {
        rejected(
            "ANDROID_CONTRACT_MISSING",
            "android.synthesis.build requires a locked \"contract\" payload; without one there is no admitted synthesis input",
        )
    })?;
    let requirements =
        requirements_from(&envelope.payload, Some(&contract), &envelope.project_scope)?;
    let mut plan = resolve_plan(&requirements)?;
    plan.locked_at = contract.locked_at.clone();
    plan.locked_by = contract.locked_by.clone();
    plan.validate().map_err(|defect| {
        rejected(
            "ANDROID_TECHNOLOGY_PLAN_REJECTED",
            format!(
                "{}: the resolved plan is not admissible",
                plan_defect_code(defect)
            ),
        )
    })?;
    let plan_fingerprint = plan.fingerprint();

    // Provenance is what the caller observed about the build this synthesis
    // produced: a build identity, an optional source revision, and the artifact
    // digests. It is recorded as given and never re-derived here, because the
    // supervisor did not perform the compile.
    let provenance = match envelope.payload.get("buildProvenance") {
        None | Some(Value::Null) => Value::Null,
        Some(Value::Object(_)) => envelope.payload["buildProvenance"].clone(),
        Some(_) => {
            return Err(rejected(
                "ANDROID_PAYLOAD_INVALID",
                "\"buildProvenance\" must be an object when it is supplied",
            ));
        }
    };
    let synthesis_id = text(&envelope.payload, "synthesisId")
        .unwrap_or_else(|| format!("synthesis-{}-{}", envelope.project_scope, now_millis()));
    let source_revision = text(&envelope.payload, "sourceRevision");
    let task_id = text(&envelope.payload, "taskId");

    let sequence = ledger.record_event(
        &envelope.project_scope,
        "android.synthesis.built",
        task_id.as_deref(),
        json!({
            "synthesisId": synthesis_id,
            "contractId": contract.contract_id,
            "contractRevision": contract.revision,
            "plan": plan,
            "planFingerprint": plan_fingerprint,
            "sourceRevision": source_revision,
            "buildProvenance": provenance,
        }),
    )?;

    Ok(json!({
        "synthesisId": synthesis_id,
        "contractId": contract.contract_id,
        "contractRevision": contract.revision,
        "plan": plan,
        "planFingerprint": plan_fingerprint,
        "sourceRevision": source_revision,
        "buildProvenance": provenance,
        "recordedEventSequence": sequence,
    }))
}

/// `android.project.scaffold`: admit the managed workspace, persist its
/// pre-mutation checkpoint, and only then create the root.
///
/// The order is the contract of build spec §6 and §11.5: inspect the revision,
/// write the durable checkpoint, mutate, then record what the mutation produced.
/// A crash between the checkpoint and the mutation therefore leaves a checkpoint
/// with no workspace — recoverable — rather than a workspace with no checkpoint,
/// which is not.
fn scaffold(ledger: &Ledger, envelope: &UICommandEnvelope) -> Result<Value, AndroidError> {
    let sid = text(&envelope.payload, "sid").ok_or_else(|| {
        rejected(
            "ANDROID_SID_REQUIRED",
            "android.project.scaffold requires the account SID in \"sid\"",
        )
    })?;
    let project = project_from_payload(&envelope.payload, &sid)?;
    let project_id = project.id.clone();
    let lock_hash = text(&envelope.payload, "toolchainLockHash").unwrap_or_default();
    let plan_hash = text(&envelope.payload, "technologyPlanHash").unwrap_or_default();
    let planned =
        plan_workspace(&sid, project, &lock_hash, &plan_hash).map_err(workspace_defect)?;
    let workspace_id =
        text(&envelope.payload, "workspaceId").unwrap_or_else(|| format!("ws-{project_id}"));
    let task_id = text(&envelope.payload, "taskId");
    let created_at = text(&envelope.payload, "createdAt").unwrap_or_else(iso8601_now);
    let checkpoint = checkpoint_before_mutation(
        &planned,
        task_id.as_deref().unwrap_or("unassigned"),
        &workspace_id,
        &created_at,
    );
    // The checkpoint is durable before the root exists. A caller with no task
    // has no durable owner yet, so the record travels with the response and the
    // event and no row is written for a task that does not exist.
    let persisted = match task_id.as_deref() {
        Some(task_id) => Some(
            ledger.persist_checkpoint(
                &envelope.project_scope,
                &serde_json::to_value(&checkpoint)
                    .map_err(|error| rejected("ANDROID_CHECKPOINT_INVALID", error.to_string()))?,
                task_id,
                "android.project.scaffold",
            )?,
        ),
        None => None,
    };

    let workspace = planned
        .create(&lock_hash, &plan_hash)
        .map_err(workspace_defect)?;
    // The mutation either produced the revision the checkpoint describes or it
    // did not; a checkpoint that no longer describes the workspace is retracted
    // rather than left looking current.
    let mut checkpoint = checkpoint;
    if workspace.source.source_fingerprint != checkpoint.source_fingerprint {
        ledger.stale_checkpoints_except(
            &envelope.project_scope,
            &workspace.source.revision_reference(),
        )?;
        checkpoint.validity = nirman_android::workspace::CheckpointValidity::Stale;
    }

    ledger.record_event(
        &envelope.project_scope,
        "android.workspace.created",
        task_id.as_deref(),
        json!({
            "project": workspace.project,
            "source": workspace.source,
            "checkpoint": checkpoint,
        }),
    )?;

    Ok(json!({
        "workspace": workspace,
        "checkpoint": checkpoint,
        "taskCheckpoint": persisted,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_android::preflight::LongPathState;
    use nirman_android::provisioning::ComponentPin;
    use nirman_domain::construction::{FeatureModel, PrivacyClassification};
    use nirman_ipc::SCHEMA_VERSION;

    fn ledger() -> Ledger {
        Ledger::open_in_memory().expect("the in-memory ledger opens")
    }

    /// A host with the SDK tools present, as a fixture describes it.
    fn host_with_tools() -> HostObservations {
        HostObservations {
            sdk_root: None,
            adb: Some(std::path::PathBuf::from(r"C:\SDK\platform-tools\adb.exe")),
            emulator: Some(std::path::PathBuf::from(r"C:\SDK\emulator\emulator.exe")),
            avds: vec!["nirman-phone".into()],
            shell: "cmd.exe".into(),
            long_paths: LongPathState::Enabled,
            ..HostObservations::default()
        }
    }

    /// A host that answers with fixed observations.
    struct FakeHost(HostObservations);

    impl HostProbe for FakeHost {
        fn observe(&self) -> HostObservations {
            self.0.clone()
        }
    }

    /// An emulator probe with fixed answers, so a test never runs a command.
    struct FakeProbe {
        acceleration: AccelerationState,
        adb: bool,
    }

    impl EmulatorProbe for FakeProbe {
        fn acceleration(&self, _emulator: Option<&Path>) -> AccelerationState {
            self.acceleration.clone()
        }

        fn adb_responds(&self, _adb: Option<&Path>) -> bool {
            self.adb
        }
    }

    /// A one-component manifest whose archive the real digester can verify.
    fn downloadable_manifest() -> ToolchainProvisioningManifest {
        let archive = b"archive";
        ToolchainProvisioningManifest {
            manifest_version: "2026.12.1".into(),
            components: vec![ComponentPin {
                component: "jdk".into(),
                version: "21.0.9".into(),
                url: "https://dl.example.invalid/jdk.zip".into(),
                sha256: Sha256Digester.sha256_hex(archive),
                bytes: archive.len() as u64,
                license: "GPL-2.0".into(),
                license_sha256: "1".repeat(64),
                install_path: "jdk".into(),
            }],
        }
    }

    /// A run that has verified and installed its only component.
    fn installing_run() -> ProvisioningRun {
        let manifest = downloadable_manifest();
        let mut run = ProvisioningRun::start(&manifest).expect("the run starts");
        run.accept_license(
            &manifest,
            LicenseAcceptance {
                license_sha256: manifest.license_hashes()[0].clone(),
                manifest_version: manifest.manifest_version.clone(),
                accepted_at: "2026-12-16T00:00:00Z".into(),
                account: "S-1-5-21-1".into(),
            },
        )
        .expect("the licence is accepted");
        run.disk_gate(&manifest, u64::MAX).expect("the disk gate");
        run.verify_component(&manifest, "jdk", b"archive", &Sha256Digester)
            .expect("the archive is verified");
        run.install(&manifest, "jdk")
            .expect("the component installs");
        assert_eq!(run.state, ProvisioningState::Installing);
        run
    }

    fn readiness_record_inputs(run_id: &str) -> ProvisioningRecordInputs<'_> {
        ProvisioningRecordInputs {
            provisioning_run_id: run_id,
            environment_id: "env-1",
            windows_account_sid: "S-1-5-21-1",
            network_path: "DIRECT",
            proxy_host: None,
            component_results: Vec::new(),
            started_at: "2026-12-16T00:00:00Z",
            completed_at: Some("2026-12-16T00:00:01Z"),
        }
    }

    fn envelope(kind: &str, payload: Value) -> UICommandEnvelope {
        UICommandEnvelope {
            schema_version: SCHEMA_VERSION,
            installation_id: "install-1".into(),
            user_scope: "user-1".into(),
            project_scope: "project-1".into(),
            command_kind: kind.into(),
            payload,
            expected_projection_revision: 0,
            idempotency_key: None,
            correlation_id: "corr-1".into(),
            causation_id: None,
            sensitive_field_policy: "default".into(),
        }
    }

    fn contract() -> AndroidConstructionContract {
        AndroidConstructionContract {
            contract_id: "11111111-1111-4111-8111-111111111111".into(),
            project_id: "22222222-2222-4222-8222-222222222222".into(),
            revision: "rev-1".into(),
            display_name: "Notes".into(),
            package_id: "com.example.notes".into(),
            namespace: "com.example.notes".into(),
            version_code: 1,
            version_name: "1.0.0".into(),
            description: "A notes application".into(),
            branding_intent: None,
            privacy_classification: PrivacyClassification::Internal,
            original_request: "make a notes app".into(),
            screenshot_refs: Vec::new(),
            explicit_constraints: Vec::new(),
            requirement_ids: vec!["33333333-3333-4333-8333-333333333333".into()],
            assumptions: Vec::new(),
            unresolved_ambiguities: Vec::new(),
            features: vec![FeatureModel {
                feature_id: "44444444-4444-4444-8444-444444444444".into(),
                name: "Write a note".into(),
                description: "Write and keep a note".into(),
                user_story: "As a user I write a note".into(),
                dependencies: Vec::new(),
                mandatory: true,
                acceptance_tests: vec!["a note is stored".into()],
                affected_screens: Vec::new(),
            }],
            screens: Vec::new(),
            data_model: None,
            integrations: Vec::new(),
            technology_plan_ref: "55555555-5555-4555-8555-555555555555".into(),
            validation_model: None,
            artifact_model: None,
            locked_at: "2026-12-10T00:00:00Z".into(),
            locked_by: "constraint-registry".into(),
        }
    }

    #[test]
    fn the_preflight_command_records_the_environment() {
        let ledger = ledger();
        let result = execute(
            &ledger,
            &envelope(
                "android.toolchain.preflight",
                json!({ "environmentId": "env-1" }),
            ),
            "android.toolchain.preflight",
        )
        .expect("the preflight command answers");
        assert_eq!(result["environment"]["environment_id"], "env-1");
        let fingerprint = result["environment"]["environment_fingerprint"]
            .as_str()
            .expect("a fingerprint is recorded");
        assert!(!fingerprint.is_empty());
        let events = ledger.events_after("project-1", 0).expect("events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "environment.classified");
        // Every recorded diagnostic names the tool it observed and carries the
        // classification the environment record already holds (TA §89.2).
        let diagnostics = result["diagnostics"]
            .as_array()
            .expect("the preflight reports its diagnostics");
        for diagnostic in diagnostics {
            assert!(
                diagnostic["diagnosticId"]
                    .as_str()
                    .is_some_and(|id| !id.is_empty())
            );
            assert!(
                diagnostic["kind"]
                    .as_str()
                    .is_some_and(|kind| !kind.is_empty())
            );
            assert_eq!(diagnostic["schemaVersion"], 1);
            assert!(
                diagnostic["status"]
                    .as_array()
                    .is_some_and(|s| !s.is_empty())
            );
        }
    }

    #[test]
    fn the_preflight_command_reports_the_provisioning_manifest() {
        let ledger = ledger();
        let manifest = json!({
            "manifestVersion": "1",
            "components": [{
                "component": "jdk",
                "version": "21.0.9",
                "url": "https://example.test/jdk.zip",
                "sha256": "0".repeat(64),
                "bytes": 1000,
                "license": "GPL-2.0",
                "licenseSha256": "1".repeat(64),
                "installPath": "jdk"
            }]
        });
        let result = execute(
            &ledger,
            &envelope(
                "android.toolchain.preflight",
                json!({ "provisioningManifest": manifest }),
            ),
            "android.toolchain.preflight",
        )
        .expect("the preflight command answers");
        assert_eq!(result["provisioning"]["manifestValid"], true);
        assert_eq!(result["provisioning"]["requiredFreeBytes"], 2500);
    }

    fn manifest_payload() -> Value {
        json!({
            "manifestVersion": "1",
            "components": [{
                "component": "jdk",
                "version": "21.0.9",
                "url": "https://example.test/jdk.zip",
                "sha256": "0".repeat(64),
                "bytes": 1000,
                "license": "GPL-2.0",
                "licenseSha256": "1".repeat(64),
                "installPath": "jdk"
            }]
        })
    }

    #[test]
    fn provisioning_without_the_users_licence_acceptance_downloads_nothing() {
        // The consent gate is exercised on the provisioning core directly: the
        // command itself admits only the signed release manifest, which this
        // build does not carry (see the release-manifest test below).
        let manifest: ToolchainProvisioningManifest =
            serde_json::from_value(manifest_payload()).expect("the fixture manifest parses");
        let result = provision_toolchain(
            &manifest,
            &json!({ "environmentId": "env-1" }),
            "env-1",
            "S-1-5-21-1",
            "fp-after",
            &EmulatorObservation::default(),
        )
        .expect("the provisioning core answers");
        assert_eq!(result["record"]["state"], "CONSENT_REQUIRED");
        assert_eq!(
            result["record"]["capabilityClassification"],
            "USER_REQUIRED"
        );
        assert_eq!(result["downloads"], json!([]));
    }

    #[test]
    fn a_caller_supplied_manifest_is_refused_for_provisioning() {
        let ledger = ledger();
        let error = execute(
            &ledger,
            &envelope(
                "android.toolchain.preflight",
                json!({
                    "environmentId": "env-1",
                    "provisioningManifest": manifest_payload(),
                    "provision": true,
                    "windowsAccountSid": "S-1-5-21-1",
                }),
            ),
            "android.toolchain.preflight",
        )
        .expect_err("the unsigned manifest is not a source for provisioning");
        assert!(
            matches!(
                error,
                AndroidError::Rejected { code, .. }
                    if code == "ANDROID_RELEASE_MANIFEST_UNAVAILABLE"
            ),
            "{error:?}"
        );
        let types: Vec<String> = ledger
            .events_after("project-1", 0)
            .expect("events")
            .into_iter()
            .map(|event| event.event_type)
            .collect();
        assert_eq!(
            types,
            vec!["environment.classified"],
            "nothing is downloaded and no provisioning event is recorded"
        );
    }

    #[test]
    fn provisioning_names_the_account_it_provisions_for() {
        let ledger = ledger();
        let error = execute(
            &ledger,
            &envelope(
                "android.toolchain.preflight",
                json!({
                    "provisioningManifest": manifest_payload(),
                    "provision": true,
                }),
            ),
            "android.toolchain.preflight",
        )
        .expect_err("the account is not optional");
        assert!(
            matches!(error, AndroidError::Rejected { code, .. } if code == "ANDROID_SID_REQUIRED"),
            "{error:?}"
        );
    }

    #[test]
    fn a_contract_defect_is_rejected_before_any_checkpoint() {
        let ledger = ledger();
        ledger
            .create_task("project-1", "task-1", "test")
            .expect("task created");
        let mut bad = contract();
        bad.package_id = "notes".into();
        let error = execute(
            &ledger,
            &envelope(
                "android.construction.create",
                json!({ "contract": bad, "taskId": "task-1" }),
            ),
            "android.construction.create",
        )
        .expect_err("the contract is rejected");
        match error {
            AndroidError::Rejected { code, .. } => {
                assert_eq!(code, "ANDROID_CONTRACT_REJECTED");
            }
            AndroidError::Ledger(_) => panic!("expected a rejection, got a ledger error"),
        }
        assert!(
            ledger
                .checkpoints_for_task("task-1")
                .expect("checkpoints")
                .is_empty()
        );
    }

    #[test]
    fn the_construction_command_checks_in_and_resolves_the_plan() {
        let ledger = ledger();
        ledger
            .create_task("project-1", "task-1", "test")
            .expect("task created");
        let result = execute(
            &ledger,
            &envelope(
                "android.construction.create",
                json!({ "contract": contract(), "taskId": "task-1" }),
            ),
            "android.construction.create",
        )
        .expect("the construction command answers");
        assert_eq!(
            result["plan"]["planId"],
            "55555555-5555-4555-8555-555555555555"
        );
        assert_eq!(result["plan"]["lockedBy"], "constraint-registry");
        assert_eq!(
            result["plan"].get("uiSystem").and_then(Value::as_str),
            Some("jetpack_compose")
        );
        assert!(result["checkpoint"]["checkpointId"].is_string());
        assert_eq!(
            ledger
                .checkpoints_for_task("task-1")
                .expect("checkpoints")
                .len(),
            1
        );
        let types: Vec<String> = ledger
            .events_after("project-1", 0)
            .expect("events")
            .into_iter()
            .map(|event| event.event_type)
            .collect();
        assert_eq!(
            types,
            vec![
                "task.created",
                "checkpoint.created",
                "android.construction.created",
                "android.technology.plan.resolved"
            ]
        );
    }

    #[test]
    fn the_synthesis_command_records_the_plan_and_its_provenance() {
        let ledger = ledger();
        ledger
            .create_task("project-1", "task-1", "test")
            .expect("task created");
        let result = execute(
            &ledger,
            &envelope(
                "android.synthesis.build",
                json!({
                    "contract": contract(),
                    "taskId": "task-1",
                    "synthesisId": "synthesis-1",
                    "sourceRevision": "rev-7",
                    "buildProvenance": {
                        "buildId": "build-1",
                        "classification": "SUCCESS",
                        "artifacts": [
                            { "path": "app/build/outputs/apk/debug/app-debug.apk",
                              "sha256": "a".repeat(64) }
                        ]
                    }
                }),
            ),
            "android.synthesis.build",
        )
        .expect("the synthesis command answers");
        assert_eq!(result["synthesisId"], "synthesis-1");
        assert_eq!(
            result["plan"]["planId"],
            "55555555-5555-4555-8555-555555555555"
        );
        assert_eq!(result["contractRevision"], "rev-1");
        assert_eq!(result["sourceRevision"], "rev-7");
        assert_eq!(result["buildProvenance"]["buildId"], "build-1");

        // The plan, the contract it was resolved for, and the provenance are
        // one durable record, so a reader can tell which revision a build
        // belongs to.
        let events = ledger.events_after("project-1", 0).expect("events");
        let record = events
            .iter()
            .find(|event| event.event_type == "android.synthesis.built")
            .expect("the synthesis is recorded");
        assert_eq!(record.task_id.as_deref(), Some("task-1"));
        assert_eq!(record.payload["contractRevision"], "rev-1");
        assert_eq!(
            record.payload["planFingerprint"], result["planFingerprint"],
            "the record carries the same plan the response names"
        );
        assert_eq!(
            record.payload["buildProvenance"]["artifacts"][0]["sha256"],
            "a".repeat(64)
        );
    }

    #[test]
    fn synthesis_without_a_locked_contract_is_a_typed_refusal() {
        let ledger = ledger();
        let error = execute(
            &ledger,
            &envelope("android.synthesis.build", json!({ "taskId": "task-1" })),
            "android.synthesis.build",
        )
        .expect_err("there is no admitted synthesis input");
        match error {
            AndroidError::Rejected { code, .. } => assert_eq!(code, "ANDROID_CONTRACT_MISSING"),
            AndroidError::Ledger(_) => panic!("expected a rejection, got a ledger error"),
        }
        assert!(
            ledger
                .events_after("project-1", 0)
                .expect("events")
                .is_empty(),
            "a refused synthesis records nothing"
        );

        // An unlocked or malformed contract is refused by the same admission
        // path, never synthesized from.
        let mut unlocked = contract();
        unlocked.locked_by.clear();
        let error = execute(
            &ledger,
            &envelope("android.synthesis.build", json!({ "contract": unlocked })),
            "android.synthesis.build",
        )
        .expect_err("an unlocked contract is refused");
        assert!(
            matches!(error, AndroidError::Rejected { code, .. } if code == "ANDROID_CONTRACT_REJECTED"),
            "{error:?}"
        );

        // Provenance that is not an object is a payload defect.
        let error = execute(
            &ledger,
            &envelope(
                "android.synthesis.build",
                json!({ "contract": contract(), "buildProvenance": "done" }),
            ),
            "android.synthesis.build",
        )
        .expect_err("a malformed provenance is refused");
        assert!(
            matches!(error, AndroidError::Rejected { code, .. } if code == "ANDROID_PAYLOAD_INVALID"),
            "{error:?}"
        );
    }

    #[test]
    fn the_scaffold_command_creates_a_workspace_and_a_checkpoint() {
        let ledger = ledger();
        ledger
            .create_task("project-1", "task-1", "test")
            .expect("task created");
        let sid = "S-1-5-21-1-2-3-1001";
        // The managed-root guard refuses a workspace under the profile's
        // AppData, so the fixture mounts the managed shape beside the checkout
        // instead of in the temp directory.
        let scratch = std::env::current_dir()
            .expect("the working directory")
            .join(format!(".nirman-scaffold-{}", now_millis()));
        let project_id = "a1b2c3d4";
        let root_path = scratch
            .join("Nirman")
            .join(nirman_android::roots::sid8(sid))
            .join("p")
            .join(project_id);
        let result = execute(
            &ledger,
            &envelope(
                "android.project.scaffold",
                json!({
                    "sid": sid,
                    "taskId": "task-1",
                    "toolchainLockHash": "lock-1",
                    "technologyPlanHash": "plan-1",
                    "project": {
                        "id": project_id,
                        "name": "Probe project",
                        "rootPath": root_path.to_string_lossy(),
                        "targetPlatforms": ["android"]
                    }
                }),
            ),
            "android.project.scaffold",
        )
        .expect("the scaffold command answers");
        assert_eq!(result["workspace"]["project"]["projectType"], "android");
        assert_eq!(result["checkpoint"]["validity"], "VALID");
        assert_eq!(result["checkpoint"]["tier"], "TASK");
        assert!(root_path.is_dir(), "the workspace root exists");
        assert!(
            result["checkpoint"]["revisionReference"]
                .as_str()
                .expect("a revision reference")
                .starts_with("source:")
        );
        assert_eq!(
            ledger
                .checkpoints_for_task("task-1")
                .expect("checkpoints")
                .len(),
            1
        );
        // The row is the durable one the scaffold wrote before it created the
        // root, not a value it returned to the caller.
        let active = ledger
            .active_checkpoint("project-1")
            .expect("the active checkpoint is readable")
            .expect("a valid checkpoint exists");
        assert_eq!(active.task_id, "task-1");
        assert_eq!(active.tier, "TASK");
        assert_eq!(active.validity, "VALID");
        assert_eq!(
            active.retention_class, "INITIAL",
            "the first checkpoint of a workspace is its initial one"
        );
        assert!(!active.known_good, "no validation has passed yet");
        assert_eq!(
            active.revision_reference.as_deref(),
            result["checkpoint"]["revisionReference"].as_str()
        );
        let events = ledger.events_after("project-1", 0).expect("events");
        assert!(
            events
                .iter()
                .any(|event| event.event_type == "android.workspace.created")
        );
        let _ = std::fs::remove_dir_all(&scratch);
    }

    #[test]
    fn a_scaffold_outside_the_managed_root_is_refused() {
        let ledger = ledger();
        let error = execute(
            &ledger,
            &envelope(
                "android.project.scaffold",
                json!({
                    "sid": "S-1-5-21-1-2-3-1001",
                    "project": {
                        "id": "a1b2c3d4",
                        "name": "Probe project",
                        "rootPath": "C:\\Users\\pavan\\Desktop\\a1b2c3d4",
                        "targetPlatforms": ["android"]
                    }
                }),
            ),
            "android.project.scaffold",
        )
        .expect_err("the root is refused");
        match error {
            AndroidError::Rejected { code, .. } => {
                assert_eq!(code, "ANDROID_WORKSPACE_REJECTED");
            }
            AndroidError::Ledger(_) => panic!("expected a rejection, got a ledger error"),
        }
    }

    #[test]
    fn the_report_is_bound_to_the_plan_and_the_environment() {
        let ledger = ledger();
        let result = execute(
            &ledger,
            &envelope(
                "android.requirements.evaluate",
                json!({ "contract": contract(), "reportId": "report-1", "sessionId": "session-1" }),
            ),
            "android.requirements.evaluate",
        )
        .expect("the evaluate command answers");
        let report = &result["report"];
        assert_eq!(report["technology_plan_hash"], result["planFingerprint"]);
        assert_eq!(
            report["environment_snapshot_id"],
            result["environment"]["environment_fingerprint"]
        );
        assert_eq!(report["checks"].as_array().expect("checks").len(), 7);
        assert_ne!(report["overall_status"], "PASS");
    }

    #[test]
    fn a_template_selection_is_rejected() {
        let ledger = ledger();
        let error = execute(
            &ledger,
            &envelope(
                "android.requirements.evaluate",
                json!({ "templateSelection": "notes-template" }),
            ),
            "android.requirements.evaluate",
        )
        .expect_err("a template selection is not a requirement");
        assert!(
            matches!(
                error,
                AndroidError::Rejected { code, .. }
                    if code == "TECHNOLOGY_TEMPLATE_SELECTION_REJECTED"
            ),
            "{error:?}"
        );
        assert!(
            ledger
                .events_after("project-1", 0)
                .expect("events")
                .is_empty(),
            "nothing is recorded for a rejected proposal"
        );
    }

    #[test]
    fn a_framework_selection_is_rejected() {
        let ledger = ledger();
        let error = execute(
            &ledger,
            &envelope(
                "android.requirements.evaluate",
                json!({ "frameworkSelection": ["flutter"] }),
            ),
            "android.requirements.evaluate",
        )
        .expect_err("a framework selection is not a requirement");
        assert!(
            matches!(
                error,
                AndroidError::Rejected { code, .. }
                    if code == "TECHNOLOGY_FRAMEWORK_SELECTION_REJECTED"
            ),
            "{error:?}"
        );
    }

    #[test]
    fn without_acceleration_emulator_backed_validation_is_unavailable() {
        let host = host_with_tools();
        let observation = observe_emulator(
            &host,
            &FakeProbe {
                acceleration: AccelerationState::FirmwareBlocked(
                    "VT-x is disabled in the BIOS".into(),
                ),
                adb: true,
            },
        );
        let mut record = PreflightService::record(host, "env-1", &["x86_64"]);
        classify_emulator(&mut record, &observation);
        assert_eq!(
            record.capability(TOOL_ANDROID_EMULATOR),
            Some(CapabilityState::Unavailable)
        );
        assert_eq!(
            record.runtime_validation_available,
            CapabilityState::Unavailable
        );
        assert!(
            record
                .required_user_actions
                .iter()
                .any(|action| action.contains("UEFI/BIOS")),
            "{:?}",
            record.required_user_actions
        );
    }

    #[test]
    fn adb_presence_alone_never_raises_runtime_validation() {
        let host = host_with_tools();
        let observation = observe_emulator(
            &host,
            &FakeProbe {
                acceleration: AccelerationState::HypervisorMissing(
                    "no usable hypervisor was found".into(),
                ),
                adb: true,
            },
        );
        assert!(observation.adb_responds, "the fixture adb answers");
        let mut record = PreflightService::record(host, "env-1", &["x86_64"]);
        classify_emulator(&mut record, &observation);
        assert_eq!(
            record.runtime_validation_available,
            CapabilityState::Unavailable,
            "host adb presence is not target-runtime validation"
        );
        assert_eq!(
            record.capability(TOOL_ANDROID_EMULATOR),
            Some(CapabilityState::UserRequired)
        );
    }

    #[test]
    fn an_unbooted_avd_with_acceleration_is_repairable_never_available() {
        let host = host_with_tools();
        let observation = observe_emulator(
            &host,
            &FakeProbe {
                acceleration: AccelerationState::Available,
                adb: true,
            },
        );
        let mut record = PreflightService::record(host, "env-1", &["x86_64"]);
        classify_emulator(&mut record, &observation);
        // The AVD exists but no boot was observed, so runtime validation is
        // unproven and never AVAILABLE.
        assert_ne!(
            record.runtime_validation_available,
            CapabilityState::Available
        );
        assert_eq!(
            record.runtime_validation_available,
            CapabilityState::Repairable
        );
    }

    #[test]
    fn the_preflight_records_the_emulator_classification_from_the_probe() {
        let ledger = ledger();
        let result = preflight_with(
            &ledger,
            &envelope(
                "android.toolchain.preflight",
                json!({ "environmentId": "env-1" }),
            ),
            &FakeHost(host_with_tools()),
            &FakeProbe {
                acceleration: AccelerationState::FirmwareBlocked("VT-x is disabled".into()),
                adb: true,
            },
        )
        .expect("the preflight command answers");
        assert_eq!(
            result["environment"]["capability_results"]["android-emulator"],
            "UNAVAILABLE"
        );
        assert_eq!(
            result["environment"]["runtime_validation_available"],
            "UNAVAILABLE"
        );
        let fingerprint = result["environment"]["environment_fingerprint"]
            .as_str()
            .expect("a fingerprint");
        assert!(!fingerprint.is_empty());
    }

    #[test]
    fn evaluate_populates_the_device_facts_from_the_observation() {
        let ledger = ledger();
        let result = evaluate_with(
            &ledger,
            &envelope(
                "android.requirements.evaluate",
                json!({ "reportId": "report-1" }),
            ),
            &FakeHost(host_with_tools()),
            &FakeProbe {
                acceleration: AccelerationState::Available,
                adb: true,
            },
        )
        .expect("the evaluate command answers");
        let checks = result["report"]["checks"].as_array().expect("checks");
        let device = checks
            .iter()
            .find(|check| check["area"] == "device")
            .expect("the device area is evaluated");
        // adb health came from the observation, so the check advances past the
        // adb gate to the unobserved boot instead of failing on adb.
        assert_eq!(device["status"], "WARN");
        assert!(
            device["mitigation"]
                .as_str()
                .expect("a mitigation")
                .contains("no boot was observed"),
            "{device}"
        );
    }

    #[test]
    fn no_managed_avd_records_a_create_decision() {
        let mut run = installing_run();
        let observation = EmulatorObservation {
            acceleration: AccelerationState::Available,
            emulator_installed: true,
            adb_responds: true,
            ..EmulatorObservation::default()
        };
        let readiness = drive_emulator_readiness(&mut run, &observation).expect("recorded");
        assert_eq!(run.state, ProvisioningState::UserRequired);
        assert_eq!(readiness.decision_ids, vec!["create-managed-avd"]);
        assert_eq!(readiness.avd_id, None);
    }

    #[test]
    fn an_unbooted_avd_records_a_boot_decision() {
        let mut run = installing_run();
        let observation = EmulatorObservation {
            acceleration: AccelerationState::Available,
            emulator_installed: true,
            adb_responds: true,
            avd_id: Some("nirman-phone".into()),
            ..EmulatorObservation::default()
        };
        let readiness = drive_emulator_readiness(&mut run, &observation).expect("recorded");
        assert_eq!(run.state, ProvisioningState::UserRequired);
        assert_eq!(readiness.decision_ids, vec!["boot-managed-avd"]);
        assert_eq!(readiness.avd_id.as_deref(), Some("nirman-phone"));
        assert_eq!(readiness.snapshot_id, None);
        assert_eq!(readiness.readiness_evidence_id, None);
    }

    #[test]
    fn a_boot_without_a_snapshot_records_a_snapshot_decision() {
        let mut run = installing_run();
        let observation = EmulatorObservation {
            acceleration: AccelerationState::Available,
            emulator_installed: true,
            adb_responds: true,
            avd_id: Some("nirman-phone".into()),
            boot_observed: true,
            ..EmulatorObservation::default()
        };
        let readiness = drive_emulator_readiness(&mut run, &observation).expect("recorded");
        assert_eq!(run.state, ProvisioningState::UserRequired);
        assert_eq!(readiness.decision_ids, vec!["save-quick-boot-snapshot"]);
    }

    #[test]
    fn a_boot_without_a_delivered_frame_is_unverified_never_ready() {
        let mut run = installing_run();
        let observation = EmulatorObservation {
            acceleration: AccelerationState::Available,
            emulator_installed: true,
            adb_responds: true,
            avd_id: Some("nirman-phone".into()),
            boot_observed: true,
            snapshot_saved: true,
            snapshot_id: Some("snapshot-1".into()),
            ..EmulatorObservation::default()
        };
        let readiness = drive_emulator_readiness(&mut run, &observation).expect("recorded");
        assert_eq!(run.state, ProvisioningState::ProvisionedUnverified);
        assert_eq!(readiness.snapshot_id.as_deref(), Some("snapshot-1"));
        assert_eq!(readiness.readiness_evidence_id, None);
        assert_eq!(readiness.decision_ids, vec!["deliver-readiness-frame"]);
    }

    #[test]
    fn a_delivered_frame_proves_ready() {
        let mut run = installing_run();
        let observation = EmulatorObservation {
            acceleration: AccelerationState::Available,
            emulator_installed: true,
            adb_responds: true,
            avd_id: Some("nirman-phone".into()),
            boot_observed: true,
            snapshot_saved: true,
            snapshot_id: Some("snapshot-1".into()),
            readiness_evidence_id: Some("frame-1".into()),
            ..EmulatorObservation::default()
        };
        let readiness = drive_emulator_readiness(&mut run, &observation).expect("recorded");
        assert_eq!(run.state, ProvisioningState::Ready);
        assert_eq!(readiness.readiness_evidence_id.as_deref(), Some("frame-1"));
        assert!(readiness.decision_ids.is_empty());
    }

    #[test]
    fn firmware_without_virtualization_blocks_emulator_readiness() {
        let mut run = installing_run();
        let observation = EmulatorObservation {
            acceleration: AccelerationState::FirmwareBlocked("VT-x is disabled".into()),
            emulator_installed: true,
            adb_responds: true,
            avd_id: Some("nirman-phone".into()),
            ..EmulatorObservation::default()
        };
        let readiness = drive_emulator_readiness(&mut run, &observation).expect("recorded");
        assert_eq!(readiness.hypervisor_action, "FIRMWARE_BLOCKED");
        assert_eq!(run.state, ProvisioningState::UserRequired);
        assert_eq!(
            readiness.decision_ids,
            vec!["enable-firmware-virtualization"]
        );
    }

    #[test]
    fn the_record_carries_only_the_determined_readiness_fields() {
        let mut run = installing_run();
        let observation = EmulatorObservation {
            acceleration: AccelerationState::Available,
            emulator_installed: true,
            adb_responds: true,
            avd_id: Some("nirman-phone".into()),
            ..EmulatorObservation::default()
        };
        let readiness = drive_emulator_readiness(&mut run, &observation).expect("recorded");
        let mut record = run.record(readiness_record_inputs("run-1"));
        apply_readiness(&mut record, &readiness, "fp-after");
        assert_eq!(record.hypervisor_action, "NONE");
        assert_eq!(record.avd_id.as_deref(), Some("nirman-phone"));
        assert_eq!(record.snapshot_id, None);
        assert_eq!(record.readiness_evidence_id, None);
        assert_eq!(record.user_required_decision_ids, vec!["boot-managed-avd"]);
        assert_eq!(
            record.environment_fingerprint_after.as_deref(),
            Some("fp-after")
        );
    }
}
