//! Producers for the eleven M11 Android records owned by technical architecture
//! §89: the capability registry and its composition identity, environment
//! diagnostics, the device-session identity, Android log, install and reload
//! status, and the signing configuration.
//!
//! Every function here reads a fact that an existing authority already
//! established and writes the record that observes it. None of them decides
//! anything: a record is immutable evidence of an operation that already ran
//! (TA §89 preamble), and no caller may read one as permission to act.

use nirman_domain::environment::{
    CapabilityState, EnvironmentCapabilityRecord, ToolFact, ToolState,
};
use nirman_domain::{
    AndroidCapabilityRegistry, AndroidDiagnostic, AndroidLogEntry, DeviceSession, FixtureRecord,
    InstallStatus, KnownExclusion, ReloadStatus, SigningConfig, TechnologyComposition,
    ToolchainLock,
};

/// The version of the §89 record shapes this crate writes.
pub const SCHEMA_VERSION: u32 = 1;

/// One admitted composition, as the resolver hands it over.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CompositionInput {
    /// `compositionId` of the resolved composition.
    pub composition_id: String,
    /// The implementation language.
    pub language: String,
    /// The UI framework.
    pub ui_framework: String,
    /// The runtime layer.
    pub runtime_layer: String,
    /// The native modules the composition includes.
    pub native_modules: Vec<String>,
    /// The build plugins the composition includes.
    pub build_plugins: Vec<String>,
    /// The device APIs the composition uses.
    pub device_apis: Vec<String>,
    /// Whether the composition mixes more than one language or UI framework.
    pub mixed_architecture: String,
}

impl CompositionInput {
    /// The canonical `TechnologyComposition` record for this input.
    pub fn into_record(self) -> TechnologyComposition {
        TechnologyComposition {
            build_plugins: self.build_plugins,
            composition_id: self.composition_id,
            device_apis: self.device_apis,
            language: self.language,
            mixed_architecture: self.mixed_architecture,
            native_modules: self.native_modules,
            runtime_layer: self.runtime_layer,
            ui_framework: self.ui_framework,
        }
    }
}

/// One pinned toolchain component, as the provisioning record reports it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ComponentPin {
    /// The component name, for example `BUILD_TOOLS`.
    pub component: String,
    /// The version that was installed.
    pub version: String,
    /// The range the manifest declares compatible.
    pub compatible_range: String,
}

impl ComponentPin {
    /// The canonical `ToolchainLock` record for this pin.
    pub fn into_record(self) -> ToolchainLock {
        ToolchainLock {
            compatible_range: self.compatible_range,
            component: self.component,
            locked_version: self.version,
        }
    }
}

/// A defect that prevents a record from being written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordDefect {
    /// A signing reference carries credential material instead of a reference.
    SecretInReference {
        /// The field that carries the secret.
        field: &'static str,
    },
    /// A required field is empty, so the record would be unattributable.
    EmptyField {
        /// The canonical field name.
        field: &'static str,
    },
}

impl RecordDefect {
    /// A stable code for logs and typed errors.
    pub fn code(&self) -> &'static str {
        match self {
            Self::SecretInReference { .. } => "RECORD_SECRET_IN_REFERENCE",
            Self::EmptyField { .. } => "RECORD_EMPTY_FIELD",
        }
    }
}

/// The prefix every credential reference must carry. A reference names a
/// credential-store entry; it never holds the credential (TA §89.5).
pub const CREDENTIAL_PREFIX: &str = "credential:";

/// The `SigningConfig` record for a project declaration.
///
/// Both password fields are references into the credential store. A value that
/// is not a reference is refused, so no password reaches project source, a log,
/// or a record (TA §89.5, M11 work item 6).
pub fn signing_config(
    config_id: &str,
    keystore_reference: &str,
    key_alias: &[&str],
    signing_scheme: &str,
    keystore_password_reference: &str,
    key_password_reference: &str,
) -> Result<SigningConfig, RecordDefect> {
    for (field, value) in [
        ("configId", config_id),
        ("keystoreReference", keystore_reference),
        ("signingScheme", signing_scheme),
    ] {
        if value.trim().is_empty() {
            return Err(RecordDefect::EmptyField { field });
        }
    }
    // `keyAlias` is a required field of the record: a config that names no key
    // cannot sign anything and would be unattributable.
    if key_alias.is_empty() || key_alias.iter().any(|alias| alias.trim().is_empty()) {
        return Err(RecordDefect::EmptyField { field: "keyAlias" });
    }
    for (field, value) in [
        ("keystorePasswordReference", keystore_password_reference),
        ("keyPasswordReference", key_password_reference),
    ] {
        if !value.starts_with(CREDENTIAL_PREFIX) {
            return Err(RecordDefect::SecretInReference { field });
        }
    }
    Ok(SigningConfig {
        config_id: config_id.to_owned(),
        key_alias: key_alias.iter().map(|alias| (*alias).to_owned()).collect(),
        key_password_reference: key_password_reference.to_owned(),
        keystore_password_reference: keystore_password_reference.to_owned(),
        keystore_reference: keystore_reference.to_owned(),
        signing_scheme: signing_scheme.to_owned(),
    })
}

/// The registry written for one committed revision of the project's capability
/// set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CapabilityRegistryBuilder {
    compositions: Vec<String>,
    toolchain_locks: Vec<ToolchainLock>,
    fixtures: Vec<String>,
    known_exclusions: Vec<String>,
    device_matrix: String,
}

impl CapabilityRegistryBuilder {
    /// Start an empty registry.
    pub fn new(device_matrix: &str) -> Self {
        Self {
            device_matrix: device_matrix.to_owned(),
            ..Self::default()
        }
    }

    /// Admit one composition.
    pub fn admit(mut self, composition: TechnologyComposition) -> Self {
        self.compositions.push(composition.composition_id);
        self.compositions.sort();
        self.compositions.dedup();
        self
    }

    /// Pin one toolchain component.
    ///
    /// The whole lock is kept — `component`, `compatibleRange`, and
    /// `lockedVersion` — because a pin without its version records nothing
    /// (TA §89.1). A registry holds one pin per component, so a second lock for
    /// the same component replaces the first.
    pub fn lock(mut self, lock: ToolchainLock) -> Self {
        self.toolchain_locks
            .retain(|held| held.component != lock.component);
        self.toolchain_locks.push(lock);
        self.toolchain_locks
            .sort_by(|left, right| left.component.cmp(&right.component));
        self
    }

    /// Record one fixture.
    pub fn fixture(mut self, fixture: FixtureRecord) -> Self {
        self.fixtures.push(fixture.fixture_id.clone());
        self.fixtures.sort();
        self.fixtures.dedup();
        self
    }

    /// Record one known exclusion.
    pub fn exclude(mut self, exclusion: KnownExclusion) -> Self {
        self.known_exclusions.push(exclusion.exclusion_id.clone());
        self.known_exclusions.sort();
        self.known_exclusions.dedup();
        self
    }

    /// Commit the registry under a new `registryId`.
    pub fn commit(self, registry_id: &str) -> Result<AndroidCapabilityRegistry, RecordDefect> {
        if registry_id.trim().is_empty() {
            return Err(RecordDefect::EmptyField {
                field: "registryId",
            });
        }
        Ok(AndroidCapabilityRegistry {
            compositions: self.compositions,
            device_matrix: self.device_matrix,
            fixtures: self.fixtures,
            known_exclusions: self.known_exclusions,
            registry_id: registry_id.to_owned(),
            schema_version: SCHEMA_VERSION,
            toolchain_locks: self.toolchain_locks,
        })
    }
}

/// Whether the registry admits the composition. An excluded composition is
/// never admitted, whatever else the registry lists (TA §89.1).
pub fn composition_is_admitted(registry: &AndroidCapabilityRegistry, composition_id: &str) -> bool {
    if registry
        .known_exclusions
        .iter()
        .any(|id| id == composition_id)
    {
        return false;
    }
    registry.compositions.iter().any(|id| id == composition_id)
}

/// Whether a fixture of the composition carries supporting evidence.
pub fn composition_has_evidence(
    registry: &AndroidCapabilityRegistry,
    fixtures: &[FixtureRecord],
    composition_id: &str,
    evidence_status: &str,
) -> bool {
    if !composition_is_admitted(registry, composition_id) {
        return false;
    }
    registry.fixtures.iter().any(|fixture_id| {
        fixtures.iter().any(|fixture| {
            &fixture.fixture_id == fixture_id
                && fixture.composition_id == composition_id
                && fixture.evidence_status == evidence_status
        })
    })
}

/// The remediation text a diagnostic carries for one tool state.
fn remediation_for(tool: &ToolFact) -> String {
    match tool.state {
        ToolState::Installed => String::new(),
        ToolState::Missing => format!("Install {} and set its location", tool.tool),
        ToolState::Outdated => format!("Update {} to a version the plan supports", tool.tool),
        ToolState::Misconfigured => format!("Correct the {} configuration", tool.tool),
        ToolState::Inaccessible => format!("Grant this account access to {}", tool.tool),
    }
}

/// Every tool observation that is not `installed` becomes one
/// `AndroidDiagnostic`.
///
/// The diagnostic identity is derived from the environment fingerprint and the
/// tool name, so the same observation always produces the same record and two
/// runs cannot disagree about one environment. The status carries the
/// classification the record already holds for that capability, never a new one
/// (TA §89.2).
pub fn diagnostics_from_environment(
    record: &EnvironmentCapabilityRecord,
    detected_at_epoch_seconds: u64,
) -> Vec<AndroidDiagnostic> {
    let mut tools: Vec<&ToolFact> = Vec::new();
    for fact in [
        record.compiler.as_ref(),
        record.linker.as_ref(),
        record.sdk.as_ref(),
        record.runtime.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        tools.push(fact);
    }
    for group in [
        &record.build_tools,
        &record.installer_tools,
        &record.native_dependencies,
    ] {
        tools.extend(group.iter());
    }
    tools.sort_by(|left, right| left.tool.cmp(&right.tool));

    tools
        .into_iter()
        .filter(|fact| fact.state != ToolState::Installed)
        .map(|fact| {
            let status = record
                .capability(&fact.tool)
                .unwrap_or(CapabilityState::Unavailable);
            AndroidDiagnostic {
                detected_at_epoch_seconds,
                diagnostic_id: format!("diag-{}-{}", record.environment_fingerprint, fact.tool),
                kind: fact.tool.clone(),
                message: fact
                    .detail
                    .clone()
                    .unwrap_or_else(|| format!("{} is {}", fact.tool, fact.state.as_str())),
                remediation: remediation_for(fact),
                schema_version: SCHEMA_VERSION,
                status: vec![status_token(status).to_owned()],
            }
        })
        .collect()
}

/// The wire token of a capability classification (BS §79.4).
pub fn status_token(state: CapabilityState) -> &'static str {
    match state {
        CapabilityState::Available => "AVAILABLE",
        CapabilityState::Repairable => "REPAIRABLE",
        CapabilityState::UserRequired => "USER_REQUIRED",
        CapabilityState::Unavailable => "UNAVAILABLE",
    }
}

/// The `DeviceSession` record for one observed device or emulator instance.
pub fn device_session(
    device_id: &str,
    form_factor: &str,
    api_level: u32,
    is_emulator: bool,
    connection_state: &str,
) -> Result<DeviceSession, RecordDefect> {
    for (field, value) in [
        ("deviceId", device_id),
        ("formFactor", form_factor),
        ("connectionState", connection_state),
    ] {
        if value.trim().is_empty() {
            return Err(RecordDefect::EmptyField { field });
        }
    }
    Ok(DeviceSession {
        api_level,
        connection_state: connection_state.to_owned(),
        device_id: device_id.to_owned(),
        form_factor: form_factor.to_owned(),
        is_emulator,
    })
}

/// The outcome of one install operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallOutcome {
    /// The package installed.
    Installed,
    /// The install failed, with the message the device reported.
    Failed(String),
}

/// The `InstallStatus` record for one install of one package on one device.
pub fn install_status(
    session: &DeviceSession,
    package_name: &str,
    outcome: &InstallOutcome,
    installed_at_epoch_seconds: u64,
) -> Result<InstallStatus, RecordDefect> {
    if package_name.trim().is_empty() {
        return Err(RecordDefect::EmptyField {
            field: "packageName",
        });
    }
    let (state, error_message) = match outcome {
        InstallOutcome::Installed => ("INSTALLED", String::new()),
        InstallOutcome::Failed(message) => ("FAILED", message.clone()),
    };
    Ok(InstallStatus {
        device_id: session.device_id.clone(),
        error_message,
        installed_at_epoch_seconds,
        package_name: package_name.to_owned(),
        schema_version: SCHEMA_VERSION,
        state: state.to_owned(),
    })
}

/// The `ReloadStatus` record for one reload of the running application.
pub fn reload_status(
    session: &DeviceSession,
    outcome: &InstallOutcome,
    reloaded_at_epoch_seconds: u64,
) -> ReloadStatus {
    let (state, error_message) = match outcome {
        InstallOutcome::Installed => ("RELOADED", String::new()),
        InstallOutcome::Failed(message) => ("FAILED", message.clone()),
    };
    ReloadStatus {
        device_id: session.device_id.clone(),
        error_message,
        reloaded_at_epoch_seconds,
        schema_version: SCHEMA_VERSION,
        state: state.to_owned(),
    }
}

/// The `AndroidLogEntry` record for one log line of one device session.
pub fn log_entry(
    session: &DeviceSession,
    tag: &str,
    level: &str,
    message: &str,
    recorded_at_epoch_seconds: u64,
) -> AndroidLogEntry {
    AndroidLogEntry {
        entry_id: format!(
            "log-{}-{}-{}",
            session.device_id, recorded_at_epoch_seconds, tag
        ),
        level: level.to_owned(),
        message: message.to_owned(),
        recorded_at_epoch_seconds,
        schema_version: SCHEMA_VERSION,
        tag: tag.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_domain::environment::environment_fingerprint;

    fn fact(tool: &str, state: ToolState) -> ToolFact {
        ToolFact {
            tool: tool.to_owned(),
            state,
            version: None,
            path: None,
            detail: None,
        }
    }

    fn environment() -> EnvironmentCapabilityRecord {
        let sdk = fact("android-sdk", ToolState::Missing);
        let gradle = fact("gradle", ToolState::Installed);
        let mut record = EnvironmentCapabilityRecord {
            environment_id: "env-1".to_owned(),
            host_platform: "Windows".to_owned(),
            host_architecture: "X64".to_owned(),
            target_platform: "Android".to_owned(),
            sdk: Some(sdk.clone()),
            build_tools: vec![gradle],
            ..EnvironmentCapabilityRecord::default()
        };
        record.environment_fingerprint = environment_fingerprint(&[sdk], &[("host", "Windows")]);
        record
            .capability_results
            .insert("android-sdk".to_owned(), CapabilityState::Repairable);
        record
    }

    #[test]
    fn only_the_unavailable_tools_become_diagnostics() {
        let record = environment();
        let diagnostics = diagnostics_from_environment(&record, 1_700_000_000);
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        let diagnostic = &diagnostics[0];
        assert_eq!(diagnostic.kind, "android-sdk");
        assert_eq!(diagnostic.status, vec!["REPAIRABLE".to_owned()]);
        assert!(diagnostic.remediation.contains("android-sdk"));
        assert_eq!(diagnostic.schema_version, SCHEMA_VERSION);
        // The identity is derived, so two runs over one environment agree.
        assert_eq!(
            diagnostic.diagnostic_id,
            diagnostics_from_environment(&record, 1_700_000_001)[0].diagnostic_id
        );
    }

    #[test]
    fn an_admitted_composition_needs_a_fixture_with_its_evidence_status() {
        let composition = CompositionInput {
            composition_id: "compose-kotlin".to_owned(),
            language: "Kotlin".to_owned(),
            ui_framework: "Jetpack Compose".to_owned(),
            ..CompositionInput::default()
        };
        let registry = CapabilityRegistryBuilder::new("pixel-8")
            .admit(composition.into_record())
            .fixture(FixtureRecord {
                composition_id: "compose-kotlin".to_owned(),
                evidence_status: "VERIFIED".to_owned(),
                fixture_id: "FIX-COMPOSE".to_owned(),
                last_verified_at_epoch_seconds: 1_700_000_000,
            })
            .lock(
                ComponentPin {
                    component: "BUILD_TOOLS".to_owned(),
                    version: "35.0.0".to_owned(),
                    compatible_range: ">=34".to_owned(),
                }
                .into_record(),
            )
            .commit("registry-1")
            .expect("a registry with an identity commits");

        assert_eq!(registry.registry_id, "registry-1");
        assert_eq!(registry.schema_version, SCHEMA_VERSION);
        assert_eq!(registry.compositions, vec!["compose-kotlin".to_owned()]);
        // The pin keeps its version: a registry that stored only the component
        // name would unpin the build it exists to pin.
        assert_eq!(
            registry.toolchain_locks,
            vec![ToolchainLock {
                compatible_range: ">=34".to_owned(),
                component: "BUILD_TOOLS".to_owned(),
                locked_version: "35.0.0".to_owned(),
            }]
        );
        assert!(composition_is_admitted(&registry, "compose-kotlin"));
        assert!(!composition_is_admitted(&registry, "views-java"));

        let fixtures = vec![FixtureRecord {
            composition_id: "compose-kotlin".to_owned(),
            evidence_status: "VERIFIED".to_owned(),
            fixture_id: "FIX-COMPOSE".to_owned(),
            last_verified_at_epoch_seconds: 1_700_000_000,
        }];
        assert!(composition_has_evidence(
            &registry,
            &fixtures,
            "compose-kotlin",
            "VERIFIED"
        ));
        assert!(!composition_has_evidence(
            &registry,
            &fixtures,
            "compose-kotlin",
            "FAILED"
        ));
    }

    #[test]
    fn an_exclusion_wins_over_an_admitted_composition() {
        let registry = CapabilityRegistryBuilder::new("pixel-8")
            .admit(
                CompositionInput {
                    composition_id: "legacy-view".to_owned(),
                    ..CompositionInput::default()
                }
                .into_record(),
            )
            .exclude(KnownExclusion {
                description: "legacy views".to_owned(),
                exclusion_id: "legacy-view".to_owned(),
                rationale: "unsupported".to_owned(),
            })
            .commit("registry-2")
            .expect("a registry with an identity commits");
        assert!(!composition_is_admitted(&registry, "legacy-view"));
    }

    #[test]
    fn a_registry_without_an_identity_is_refused() {
        let defect = CapabilityRegistryBuilder::new("pixel-8")
            .commit(" ")
            .expect_err("an empty registry id is refused");
        assert_eq!(defect.code(), "RECORD_EMPTY_FIELD");
    }

    #[test]
    fn a_signing_config_takes_references_and_refuses_secrets() {
        let config = signing_config(
            "signing-1",
            "keystore:release",
            &["release"],
            "v2",
            "credential:keystore-pass",
            "credential:key-pass",
        )
        .expect("references are accepted");
        assert_eq!(config.config_id, "signing-1");
        assert_eq!(config.key_password_reference, "credential:key-pass");

        let defect = signing_config(
            "signing-1",
            "keystore:release",
            &["release"],
            "v2",
            "hunter2",
            "credential:key-pass",
        )
        .expect_err("a literal password is refused");
        assert_eq!(
            defect,
            RecordDefect::SecretInReference {
                field: "keystorePasswordReference"
            }
        );

        // A config with no key alias would record nothing to sign with.
        let defect = signing_config(
            "signing-1",
            "keystore:release",
            &[],
            "v2",
            "credential:keystore-pass",
            "credential:key-pass",
        )
        .expect_err("an empty key alias is refused");
        assert_eq!(defect, RecordDefect::EmptyField { field: "keyAlias" });
    }

    #[test]
    fn install_reload_and_log_records_name_the_session_device() {
        let session = device_session("emulator-5554", "phone", 35, true, "connected")
            .expect("the observation is complete");
        assert_eq!(session.api_level, 35);
        assert!(session.is_emulator);

        let installed = install_status(
            &session,
            "dev.nirman.app",
            &InstallOutcome::Installed,
            1_700_000_000,
        )
        .expect("a package name is present");
        assert_eq!(installed.state, "INSTALLED");
        assert_eq!(installed.device_id, "emulator-5554");
        assert!(installed.error_message.is_empty());

        let failed = install_status(
            &session,
            "dev.nirman.app",
            &InstallOutcome::Failed("INSTALL_FAILED_INSUFFICIENT_STORAGE".to_owned()),
            1_700_000_001,
        )
        .expect("a package name is present");
        assert_eq!(failed.state, "FAILED");
        assert_eq!(failed.error_message, "INSTALL_FAILED_INSUFFICIENT_STORAGE");

        let reload = reload_status(&session, &InstallOutcome::Installed, 1_700_000_002);
        assert_eq!(reload.state, "RELOADED");
        assert_eq!(reload.device_id, "emulator-5554");

        let entry = log_entry(&session, "Nirman", "INFO", "launched", 1_700_000_003);
        assert_eq!(entry.tag, "Nirman");
        assert_eq!(entry.message, "launched");
        assert_eq!(entry.schema_version, SCHEMA_VERSION);
    }
}
