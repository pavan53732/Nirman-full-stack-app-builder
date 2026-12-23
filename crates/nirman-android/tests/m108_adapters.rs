//! M108 adapter tests: the `AndroidDeviceAdapter` of schema §2.68 and TA
//! §73.12, the `AndroidBuildAdapter` of schema §2.69 and TA §73.13, and the
//! `AndroidTechnologyAdapter` of schema §2.64 and TA §73.10.
//!
//! The device and build adapters run through a scripted [`ProcessRunner`], so
//! every assertion here is about the adapter's own lowering, parsing, ordering,
//! and refusal — not about a device or a Gradle distribution on this host.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use nirman_android::build::{
    GradleBuildExecutor, ProcessOutput, ProcessRequest, ProcessRunError, ProcessRunner,
};
use nirman_android::build_adapter::{
    AndroidBuildAdapter, AndroidBuildAdapterRecord, BuildAdapterErrorKind, ExportDestination,
    ExportDestinationKind, GradleAndroidBuildAdapter, PolicyAuthorization, SigningMaterial,
    SigningState, signing_state,
};
use nirman_android::device::{
    AbiFamily, AndroidDeviceAdapter, AndroidDeviceAdapterRecord, DEFAULT_WAIT_READY_TIMEOUT_MS,
    DEVICE_OPERATIONS, DeviceAdapterConfig, DeviceAdapterErrorKind, DeviceDescriptor, DeviceKind,
    DialogHandling, DialogKind, EVIDENCE_ROOT, EmulatorDeviceAdapter, FixedClock, InteractionInput,
    NetworkState, PermissionAnswer, ScreenOrientation, SystemDialogRule, SystemDialogRuleTable,
    WaitCondition,
};
use nirman_android::technology_adapter::{
    AdapterIdentities, AndroidTechnologyAdapterRecord, CompatibilityDecision, DeviceCapabilities,
    FailureClass, FailureObservation, TECHNOLOGY_ADAPTER_OPERATIONS, TechnologyAdapter,
    TechnologyAdapterInput,
};
use nirman_domain::construction::{AndroidTechnologyPlan, BuildSystem, SelectedLanguage, UiSystem};
use nirman_domain::{SigningConfig, ToolchainLock};
use nirman_policy::PolicyOutcome;

/// A unique temporary directory removed on drop.
struct TempTree {
    root: PathBuf,
}

impl TempTree {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "nirman-m108-{}-{sequence}-{label}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create temp tree");
        Self { root }
    }

    fn root(&self) -> &Path {
        &self.root
    }

    fn write(&self, relative: &str, contents: &[u8]) -> PathBuf {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create parent directory");
        }
        std::fs::write(&path, contents).expect("write fixture file");
        path
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A runner that answers from a `device bridge` or `Gradle` script.
struct ScriptedRunner {
    device: bool,
    gradle_output: String,
    apksigner_output: String,
}

impl ScriptedRunner {
    fn device() -> Self {
        Self {
            device: true,
            gradle_output: String::new(),
            apksigner_output: String::new(),
        }
    }

    fn gradle(output: &str) -> Self {
        Self {
            device: false,
            gradle_output: output.to_owned(),
            apksigner_output: "Signer #1 certificate SHA-256 digest: abc123\n".to_owned(),
        }
    }

    fn respond(&self, request: &ProcessRequest) -> (i32, String) {
        let line = request.args.join(" ");
        if self.device {
            return device_response(&line, request);
        }
        if line.starts_with("verify") {
            return (0, self.apksigner_output.clone());
        }
        if line.starts_with("sign") {
            return (0, String::new());
        }
        (0, self.gradle_output.clone())
    }
}

/// The scripted answers of the device bridge.
fn device_response(line: &str, request: &ProcessRequest) -> (i32, String) {
    if line.contains("devices -l") || line.trim() == "devices" {
        return (
            0,
            "List of devices attached\nemulator-5554\tdevice product:sdk model:sdk device:generic\n"
                .to_owned(),
        );
    }
    if line.contains("wait-for-device") {
        return (0, String::new());
    }
    if line.contains("getprop ro.build.version.sdk") {
        return (0, "35\n".to_owned());
    }
    if line.contains("getprop ro.product.cpu.abi") {
        return (0, "x86_64\n".to_owned());
    }
    if line.contains("getprop sys.boot_completed") {
        return (0, "1\n".to_owned());
    }
    if line.contains("uiautomator dump") {
        return (
            0,
            "UI hierchary dumped to: /sdcard/nirman-ui.xml\n".to_owned(),
        );
    }
    if line.contains(" pull ") || line.starts_with("-s") && request.args.iter().any(|a| a == "pull")
    {
        if let Some(local) = request.args.last() {
            let _ = std::fs::write(
                local,
                "<hierarchy><node package=\"com.nirman.generated\" text=\"Home\" \
                 resource-id=\"com.nirman.generated:id/home\" activity=\"MainActivity\"/></hierarchy>",
            );
        }
        return (0, String::new());
    }
    if line.contains("screencap") {
        return (0, String::new());
    }
    if line.contains("pidof") {
        return (0, "4242\n".to_owned());
    }
    if line.contains("dumpsys input") {
        return (
            0,
            "Input Dispatcher State:\n  SurfaceOrientation: 1\n".to_owned(),
        );
    }
    if line.contains("dumpsys alarm") {
        return (
            0,
            "Pending alarm batches:\n  RTC_WAKEUP #0: Alarm{tag=com.nirman.generated.sync}\n"
                .to_owned(),
        );
    }
    if line.contains("dumpsys notification") {
        return (
            0,
            "NotificationRecord(0x1 pkg=com.nirman.generated id=7)\n".to_owned(),
        );
    }
    if line.contains("dumpsys package") {
        return (
            0,
            "requested permissions:\n  android.permission.INTERNET: granted=true\n".to_owned(),
        );
    }
    if line.contains("dumpsys activity") {
        return (
            0,
            "  mResumedActivity: ActivityRecord{1 com.nirman.generated/.MainActivity}\n".to_owned(),
        );
    }
    if line.contains("logcat -d -b crash") {
        return (
            0,
            "03-01 10:00:00.000 1000 1000 E AndroidRuntime: FATAL EXCEPTION: main\n\
             03-01 10:00:00.000 1000 1000 E AndroidRuntime: java.lang.IllegalStateException: boom\n"
                .to_owned(),
        );
    }
    if line.contains("logcat") {
        return (0, "I/Nirman: line one\nI/Nirman: line two\n".to_owned());
    }
    if line.contains("am instrument") {
        return (
            0,
            "INSTRUMENTATION_STATUS: class=Demo\nOK (3 tests)\nINSTRUMENTATION_CODE: -1\n"
                .to_owned(),
        );
    }
    if line.contains("install") {
        return (0, "Performing Streamed Install\nSuccess\n".to_owned());
    }
    if line.contains("pm clear") || line.contains("uninstall") {
        return (0, "Success\n".to_owned());
    }
    if line.contains("am start") {
        return (
            0,
            "Starting: Intent { cmp=com.nirman.generated/.MainActivity }\nStatus: ok\n".to_owned(),
        );
    }
    if line.contains("emu avd snapshot") || line.contains("network delay") {
        return (0, "OK\n".to_owned());
    }
    if line.contains("settings get") {
        return (0, "0\n".to_owned());
    }
    (0, String::new())
}

impl ProcessRunner for ScriptedRunner {
    fn run(&self, request: &ProcessRequest) -> Result<ProcessOutput, ProcessRunError> {
        let (code, stdout) = self.respond(request);
        Ok(ProcessOutput {
            exit_code: Some(code),
            stdout,
            stderr: String::new(),
            timed_out: false,
            cancelled: false,
            stdout_truncated: false,
            stderr_truncated: false,
            duration_ms: 1,
        })
    }
}

/// A device adapter bound to a temporary workspace.
fn device_adapter(tree: &TempTree) -> EmulatorDeviceAdapter<ScriptedRunner> {
    let record = AndroidDeviceAdapterRecord::emulator("nirman.adapter.device", "1.0.0");
    let config = DeviceAdapterConfig::new(
        record,
        "adb.exe",
        tree.root(),
        "environment-1",
        "toolchain-lock-1",
        "com.nirman.generated",
    )
    .expect("the config validates")
    .with_permission_answer(PermissionAnswer::Grant);
    EmulatorDeviceAdapter::new(
        ScriptedRunner::device(),
        Box::new(FixedClock(1_700_000_000_000)),
        config,
    )
}

#[test]
fn the_device_operation_registry_covers_schema_2_68_exactly() {
    assert_eq!(DEVICE_OPERATIONS.len(), 28);
    let names: Vec<&str> = DEVICE_OPERATIONS.iter().map(|spec| spec.name).collect();
    for name in [
        "enumerate",
        "acquire",
        "prepare",
        "boot",
        "waitReady",
        "install",
        "uninstall",
        "launch",
        "forceStop",
        "reload",
        "interact",
        "setOrientation",
        "setNetworkState",
        "sendToBackground",
        "seedClock",
        "advanceClock",
        "waitFor",
        "runInstrumentation",
        "captureScreenshot",
        "captureUiHierarchy",
        "collectLogcat",
        "collectCrash",
        "collectPermissionState",
        "collectNotifications",
        "reset",
        "snapshot",
        "restore",
        "release",
    ] {
        assert!(names.contains(&name), "{name} is missing from the registry");
    }
    // The declared error set of every operation is non-empty, so no operation
    // can fail silently.
    for spec in DEVICE_OPERATIONS {
        assert!(!spec.errors.is_empty(), "{} declares no error", spec.name);
        assert!(!spec.returns.is_empty(), "{} declares no result", spec.name);
    }
}

#[test]
fn a_full_emulator_session_runs_in_order_and_records_evidence() {
    let tree = TempTree::new("session");
    let mut adapter = device_adapter(&tree);

    let enumerated = adapter.enumerate().expect("enumeration succeeds");
    assert_eq!(enumerated.devices.len(), 1);
    assert_eq!(enumerated.devices[0].kind, DeviceKind::Emulator);

    let acquired = adapter
        .acquire(enumerated.devices[0].clone())
        .expect("acquisition succeeds");
    assert_eq!(acquired.api_level, 35);
    assert_eq!(acquired.abi_family, AbiFamily::X86_64);
    assert!(!acquired.device_session_id.is_empty());
    assert_eq!(acquired.observation.device_id, "emulator-5554");

    assert!(adapter.prepare().expect("preparation succeeds").prepared);
    assert!(adapter.boot().expect("boot succeeds").booted);
    assert!(
        adapter
            .wait_ready(DEFAULT_WAIT_READY_TIMEOUT_MS)
            .expect("readiness succeeds")
            .ready
    );

    let apk = tree.write(
        "app/build/outputs/apk/debug/app-debug.apk",
        b"not inspected here",
    );
    let installed = adapter
        .install(&apk.display().to_string())
        .expect("install succeeds");
    assert!(installed.installed);
    assert_eq!(installed.package_id, "com.nirman.generated");

    let launched = adapter
        .launch("com.nirman.generated", ".MainActivity")
        .expect("launch succeeds");
    assert!(launched.launched);
    assert_eq!(launched.process_id, 4242);

    let reloaded = adapter.reload().expect("reload succeeds");
    assert!(reloaded.reloaded);

    let interaction = adapter
        .interact(InteractionInput::Tap { x: 10, y: 20 })
        .expect("interaction succeeds");
    assert!(interaction.result);
    assert!(interaction.surfaces.is_empty());
    assert!(tree.root().join(&interaction.screenshot_ref).is_file());
    assert!(tree.root().join(&interaction.ui_hierarchy_ref).is_file());

    let orientation = adapter
        .set_orientation(ScreenOrientation::Landscape)
        .expect("orientation succeeds");
    assert!(orientation.configuration_change_observed);

    assert_eq!(
        adapter
            .set_network_state(NetworkState::Airplane)
            .expect("network state succeeds")
            .state,
        NetworkState::Airplane
    );

    assert!(
        adapter
            .wait_for(
                WaitCondition::ElementPresent {
                    resource_id: "com.nirman.generated:id/home".to_owned(),
                },
                1_000,
            )
            .expect("wait succeeds")
            .satisfied
    );

    assert_eq!(
        adapter
            .collect_permission_state()
            .expect("permission state succeeds")
            .permissions,
        vec![nirman_android::device::PermissionState {
            permission: "android.permission.INTERNET".to_owned(),
            granted: true,
        }]
    );
    let notifications = adapter
        .collect_notifications("com.nirman.generated")
        .expect("notification collection succeeds");
    assert_eq!(notifications.notifications.len(), 1);

    let crash = adapter.collect_crash().expect("crash collection succeeds");
    assert!(crash.crash_observed);
    assert_eq!(crash.crash_type, "main");

    let instrumentation = adapter
        .run_instrumentation(
            "com.nirman.generated",
            "com.nirman.generated.test/androidx.test.runner.AndroidJUnitRunner",
        )
        .expect("instrumentation succeeds");
    assert_eq!(instrumentation.tests_run, 3);
    assert_eq!(instrumentation.tests_passed, 3);

    assert!(
        adapter
            .snapshot()
            .expect("snapshot succeeds")
            .snapshot_id
            .starts_with("nirman-snapshot-")
    );
    assert!(
        adapter
            .restore("nirman-snapshot-0001")
            .expect("restore succeeds")
            .restored
    );
    assert!(adapter.reset().expect("reset succeeds").reset);
    assert!(adapter.release().expect("release succeeds").released);
    assert!(
        adapter.release().is_err(),
        "a released session cannot be released twice"
    );

    assert!(tree.root().join(EVIDENCE_ROOT).is_dir());
}

#[test]
fn the_virtual_clock_advances_only_from_a_seeded_basis() {
    let tree = TempTree::new("clock");
    let mut adapter = device_adapter(&tree);
    let device = DeviceDescriptor {
        device_id: "emulator-5554".to_owned(),
        kind: DeviceKind::Emulator,
        api_level: None,
        abi_family: None,
        form_factor: String::new(),
    };
    adapter.acquire(device).expect("acquisition succeeds");

    let error = adapter
        .advance_clock(60_000)
        .expect_err("an unseeded clock cannot advance");
    assert_eq!(error.kind, DeviceAdapterErrorKind::Clock);
    assert!(error.message.contains("seed"));

    let seeded = adapter
        .seed_clock("2026-12-22T00:00:00Z")
        .expect("the clock seeds");
    assert_eq!(seeded.clock_basis, "2026-12-22T00:00:00Z");
    let advanced = adapter
        .advance_clock(60_000)
        .expect("the seeded clock advances");
    assert_eq!(advanced.advanced_ms, 60_000);
    assert_eq!(
        advanced.alarms_fired,
        vec!["com.nirman.generated.sync".to_owned()]
    );
    assert!(
        adapter.advance_clock(0).is_err(),
        "a zero advance is refused"
    );
    assert!(
        adapter.seed_clock("2026-12-22 00:00:00").is_err(),
        "a non-UTC instant is refused rather than assumed"
    );
}

#[test]
fn an_operation_refuses_invalid_input_instead_of_guessing() {
    let tree = TempTree::new("refusals");
    let mut adapter = device_adapter(&tree);

    let physical = DeviceDescriptor {
        device_id: "R58M1234".to_owned(),
        kind: DeviceKind::Emulator,
        api_level: None,
        abi_family: None,
        form_factor: String::new(),
    };
    let error = adapter
        .acquire(physical)
        .expect_err("a device the bridge does not list is unavailable");
    assert_eq!(error.kind, DeviceAdapterErrorKind::Unavailable);

    let device = DeviceDescriptor {
        device_id: "emulator-5554".to_owned(),
        kind: DeviceKind::Emulator,
        api_level: None,
        abi_family: None,
        form_factor: String::new(),
    };
    adapter.acquire(device).expect("acquisition succeeds");

    assert_eq!(
        adapter
            .uninstall("not a package")
            .expect_err("an invalid package id is refused")
            .kind,
        DeviceAdapterErrorKind::Uninstall
    );
    assert_eq!(
        adapter
            .interact(InteractionInput::Text {
                text: "two\nlines".to_owned()
            })
            .expect_err("a multi-line text input is refused")
            .kind,
        DeviceAdapterErrorKind::Interaction
    );
    assert!(
        adapter
            .interact(InteractionInput::Scroll {
                x: 10,
                y: 10,
                direction: "sideways".to_owned(),
                distance: 10,
            })
            .is_err()
    );
    assert_eq!(
        adapter
            .install("relative/app.apk")
            .expect_err("a relative APK path is refused")
            .kind,
        DeviceAdapterErrorKind::Install
    );
    assert_eq!(
        adapter
            .run_instrumentation("com.nirman.generated", "com.nirman.generated.test")
            .expect_err("a runner without a component is refused")
            .kind,
        DeviceAdapterErrorKind::Instrumentation
    );
    assert_eq!(
        adapter
            .wait_for(
                WaitCondition::TextPresent {
                    text: "never shown".to_owned(),
                },
                150,
            )
            .expect_err("an unsatisfied condition times out")
            .kind,
        DeviceAdapterErrorKind::WaitTimeout
    );
}

#[test]
fn the_dialog_table_holds_the_canonical_handlings() {
    let table = SystemDialogRuleTable::canonical();
    assert_eq!(
        table
            .rule_for(DialogKind::RuntimePermission)
            .map(|rule| rule.handling),
        Some(DialogHandling::AnswerPerScenario)
    );
    assert_eq!(
        table
            .rule_for(DialogKind::AppCrash)
            .map(|rule| rule.handling),
        Some(DialogHandling::CaptureAndDismiss)
    );
    assert_eq!(
        table.rule_for(DialogKind::Anr).map(|rule| rule.handling),
        Some(DialogHandling::CaptureAndDismiss)
    );
    assert_eq!(
        table
            .rule_for(DialogKind::SystemUpdate)
            .map(|rule| rule.handling),
        Some(DialogHandling::Dismiss)
    );
    assert_eq!(
        table
            .rule_for(DialogKind::ExternalIntentChooser)
            .map(|rule| rule.handling),
        Some(DialogHandling::Cancel)
    );
    assert!(
        SystemDialogRuleTable::from_rules(vec![SystemDialogRule {
            dialog_kind: DialogKind::SystemUpdate,
            handling: DialogHandling::CaptureAndDismiss,
            evidence_required: true,
        }])
        .is_err(),
        "a policy cannot make a system update validation evidence"
    );
}

/// An APK-shaped archive with a manifest and one dex file.
fn apk_bytes() -> Vec<u8> {
    let mut buffer: Vec<u8> = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(&mut buffer));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        writer
            .start_file("AndroidManifest.xml", options)
            .expect("manifest entry");
        std::io::Write::write_all(&mut writer, b"manifest").expect("manifest bytes");
        writer
            .start_file("classes.dex", options)
            .expect("dex entry");
        std::io::Write::write_all(&mut writer, b"dex").expect("dex bytes");
        writer.finish().expect("the zip finishes");
    }
    buffer
}

/// A build adapter bound to a workspace with a fake Gradle lane.
fn build_adapter(tree: &TempTree, output: &str) -> GradleAndroidBuildAdapter<ScriptedRunner> {
    let project = tree.root().join("app");
    std::fs::create_dir_all(&project).expect("project directory");
    let record = AndroidBuildAdapterRecord::gradle(
        "nirman.adapter.build",
        "1.0.0",
        "plan-hash-1",
        "toolchain-lock-1",
        "debug",
        "app",
        "environment-1",
    );
    let executor = GradleBuildExecutor::new(
        ScriptedRunner::gradle(output),
        tree.root(),
        &project,
        "gradlew.bat",
    )
    .expect("the executor binds");
    GradleAndroidBuildAdapter::new(executor, record, "revision-1", 1_700_000_000_000)
        .expect("the adapter binds")
}

#[test]
fn a_successful_build_yields_an_observation_its_artifact_and_an_export() {
    let tree = TempTree::new("build");
    tree.write("app/build/outputs/apk/debug/app-debug.apk", &apk_bytes());
    let mut adapter = build_adapter(&tree, "BUILD SUCCESSFUL in 3s\n");

    let observation = adapter.build().expect("the build succeeds");
    assert_eq!(observation.adapter_id, "nirman.adapter.build");
    assert_eq!(observation.artifact_ids.len(), 1);
    assert_eq!(observation.artifact_fingerprints.len(), 1);
    assert_eq!(observation.reproducibility_status, "LOCKED_INPUTS");
    assert_eq!(observation.source_revision_id, "revision-1");

    let artifact_id = observation.artifact_ids[0].clone();
    let inspection = adapter
        .inspect_artifact(&artifact_id)
        .expect("the artifact inspects");
    assert_eq!(inspection.signing_state, SigningState::Unsigned);
    assert!(inspection.manifest_summary.contains("manifest=present"));
    assert_eq!(
        inspection.fingerprint, observation.artifact_fingerprints[0],
        "the observation and the inspection agree on the fingerprint"
    );

    let destination = tree.root().join("delivery/app-debug.apk");
    std::fs::create_dir_all(destination.parent().expect("parent")).expect("delivery directory");
    let exported = adapter
        .export(&artifact_id, &ExportDestination::local(destination.clone()))
        .expect("the export verifies");
    assert_eq!(exported.destination_path, destination.display().to_string());
    assert!(destination.is_file());
    assert_eq!(exported.content_hash, inspection.fingerprint);
    assert_eq!(exported.byte_count, inspection.size_bytes);

    assert_eq!(
        adapter
            .export(
                &artifact_id,
                &ExportDestination::local(tree.root().join("missing-dir/x.apk"))
            )
            .expect_err("a missing destination directory is refused")
            .kind,
        BuildAdapterErrorKind::DestinationUnavailable
    );
    assert_eq!(
        adapter
            .inspect_artifact("build-9999:unknown.apk")
            .expect_err("an unknown artifact is refused")
            .kind,
        BuildAdapterErrorKind::ArtifactNotFound
    );
}

#[test]
fn signing_requires_an_allow_decision_the_adapter_cannot_issue() {
    let tree = TempTree::new("signing");
    tree.write("app/build/outputs/apk/debug/app-debug.apk", &apk_bytes());
    let mut adapter = build_adapter(&tree, "BUILD SUCCESSFUL\n");
    adapter.build().expect("the build succeeds");
    let config = SigningConfig {
        config_id: "release".to_owned(),
        key_alias: vec!["nirman".to_owned()],
        key_password_reference: "credential:key".to_owned(),
        keystore_password_reference: "credential:store".to_owned(),
        keystore_reference: "credential:keystore".to_owned(),
        signing_scheme: "V2".to_owned(),
    };
    assert_eq!(
        adapter
            .sign("com.nirman.generated", &config)
            .expect_err("signing without a decision is refused")
            .kind,
        BuildAdapterErrorKind::SigningPolicyViolation
    );

    let material = SigningMaterial {
        apksigner: PathBuf::from("apksigner.bat"),
        keystore: tree.write("release.jks", b"keystore"),
        keystore_password_env: "NIRMAN_STORE_PASSWORD".to_owned(),
        key_password_env: "NIRMAN_KEY_PASSWORD".to_owned(),
    };
    let mut adapter = build_adapter(&tree, "BUILD SUCCESSFUL\n").with_signing(
        PolicyAuthorization::new("policy-1", PolicyOutcome::Allow),
        material,
    );
    adapter.build().expect("the build succeeds");
    let signed = adapter
        .sign("com.nirman.generated", &config)
        .expect("signing with an ALLOW decision succeeds");
    assert_eq!(signed.certificate_fingerprint, "abc123");
    assert_eq!(signed.signing_scheme, "V2");
}

#[test]
fn a_failed_build_is_a_failure_observation_not_a_success() {
    let tree = TempTree::new("failed-build");
    let mut adapter = build_adapter(
        &tree,
        "FAILURE: Build failed with an exception.\nBUILD FAILED in 1s\n",
    );
    let error = adapter.build().expect_err("a failed build is an error");
    assert_eq!(error.kind, BuildAdapterErrorKind::Build);
    assert!(adapter.last_observation().is_some());
}

#[test]
fn the_signing_state_reads_v1_and_v2_marks() {
    let unsigned = apk_bytes();
    assert_eq!(signing_state(&unsigned), SigningState::Unsigned);

    let mut v2 = apk_bytes();
    v2.extend_from_slice(b"APK Sig Block 42");
    assert_eq!(signing_state(&v2), SigningState::V2);

    let mut v1: Vec<u8> = Vec::new();
    {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(&mut v1));
        let options = zip::write::SimpleFileOptions::default();
        for name in [
            "AndroidManifest.xml",
            "classes.dex",
            "META-INF/MANIFEST.MF",
            "META-INF/CERT.RSA",
        ] {
            writer.start_file(name, options).expect("entry");
            std::io::Write::write_all(&mut writer, b"x").expect("bytes");
        }
        writer.finish().expect("the zip finishes");
    }
    assert_eq!(signing_state(&v1), SigningState::V1);
}

#[test]
fn the_technology_operations_match_ta_73_10() {
    assert_eq!(
        TECHNOLOGY_ADAPTER_OPERATIONS,
        [
            "validatePlan",
            "initializeProject",
            "planBuild",
            "classifyFailure",
            "resolveBuildAdapter",
            "resolveDeviceAdapter",
        ]
    );
}

#[test]
fn the_six_technology_operations_resolve_the_same_locked_state() {
    let adapter = TechnologyAdapter::new(AndroidTechnologyAdapterRecord::native("1.0.0"))
        .expect("the record validates");
    let input = technology_input();

    for resolution in [
        adapter.validate_plan(&input),
        adapter.initialize_project(&input),
        adapter.plan_build(&input),
        adapter.resolve_build_adapter(&input),
        adapter.resolve_device_adapter(&input),
    ] {
        assert_eq!(
            resolution.compatibility_decision,
            CompatibilityDecision::Compatible,
            "{}",
            resolution.decision_reason
        );
        assert_eq!(resolution.adapter_id, "nirman.adapter.native");
        assert_eq!(resolution.technology_plan_hash, input.plan.fingerprint());
        assert_eq!(resolution.toolchain_lock_id, input.toolchain_lock_id());
        assert_eq!(resolution.resolved_at, "2026-12-22T00:00:00Z");
    }

    let classified = adapter.classify_failure(
        &input,
        &FailureObservation {
            class: FailureClass::ToolchainUnavailable,
            detail: "the JDK lock is missing".to_owned(),
        },
    );
    assert_eq!(
        classified.compatibility_decision,
        CompatibilityDecision::CompatibleWithRepair
    );
    assert!(classified.decision_reason.contains("TOOLCHAIN_UNAVAILABLE"));
}

/// A compatible locked input shared by the technology tests.
fn technology_input() -> TechnologyAdapterInput {
    TechnologyAdapterInput {
        plan: AndroidTechnologyPlan {
            plan_id: "plan-1".to_owned(),
            project_id: "project-1".to_owned(),
            revision: "rev-1".to_owned(),
            capability_profile_id: "profile".to_owned(),
            requested_capabilities: Vec::new(),
            selected_languages: vec![SelectedLanguage::Kotlin],
            ui_system: Some(UiSystem::JetpackCompose),
            native_modules: Vec::new(),
            build_system: Some(BuildSystem::GradleKotlin),
            gradle_version: Some("9.0.0".to_owned()),
            agp_version: Some("8.7.0".to_owned()),
            kotlin_version: Some("2.1.0".to_owned()),
            compile_sdk: Some(35),
            target_sdk: Some(35),
            min_sdk: Some(24),
            ndk_version: None,
            cmake_version: None,
            package_id: Some("com.nirman.generated".to_owned()),
            version_code: Some(1),
            version_name: Some("1.0".to_owned()),
            permissions: Vec::new(),
            features: Vec::new(),
            services: Vec::new(),
            dependencies: Vec::new(),
            test_frameworks: Vec::new(),
            validation_plan: None,
            rationale: "compose".to_owned(),
            confidence: 0.9,
            alternatives_considered: Vec::new(),
            locked_at: "2026-12-22T00:00:00Z".to_owned(),
            locked_by: "transaction-1".to_owned(),
        },
        toolchain_locks: vec![
            lock("jdk", "21.0.1"),
            lock("android-sdk", "35.0.0"),
            lock("platform-tools", "35.0.2"),
            lock("gradle", "9.0.0"),
            lock("agp", "8.7.0"),
            lock("kotlin", "2.1.0"),
        ],
        device: DeviceCapabilities {
            api_levels: vec![35],
            abi_families: vec![AbiFamily::X86_64],
            device_session_id: "device-session-1".to_owned(),
            runtime_session_id: "runtime-session-1".to_owned(),
        },
        identities: AdapterIdentities {
            build_adapter_id: "nirman.adapter.build".to_owned(),
            build_adapter_version: "1.0.0".to_owned(),
            device_adapter_id: "nirman.adapter.device".to_owned(),
            device_adapter_version: "1.0.0".to_owned(),
        },
        environment_fingerprint: "environment-1".to_owned(),
        resolution_id: "resolution-1".to_owned(),
        resolved_at: "2026-12-22T00:00:00Z".to_owned(),
    }
}

fn lock(component: &str, version: &str) -> ToolchainLock {
    ToolchainLock {
        component: component.to_owned(),
        locked_version: version.to_owned(),
        compatible_range: format!(">={}", version.split('.').next().unwrap_or("0")),
    }
}

#[test]
fn a_plan_for_the_other_family_is_refused_by_both_adapters() {
    let native = TechnologyAdapter::new(AndroidTechnologyAdapterRecord::native("1.0.0"))
        .expect("the record validates");
    let mut input = technology_input();
    input
        .plan
        .native_modules
        .push("com.example:native".to_owned());
    input.plan.ndk_version = Some("27.0.0".to_owned());
    assert_eq!(
        native.validate_plan(&input).compatibility_decision,
        CompatibilityDecision::Incompatible
    );

    let mixed = TechnologyAdapter::new(AndroidTechnologyAdapterRecord::mixed("1.0.0"))
        .expect("the record validates");
    let mut with_ndk_locks = input.clone();
    with_ndk_locks.toolchain_locks.push(lock("ndk", "27.0.0"));
    with_ndk_locks.toolchain_locks.push(lock("cmake", "3.31.0"));
    assert_eq!(
        mixed.validate_plan(&with_ndk_locks).compatibility_decision,
        CompatibilityDecision::Compatible
    );
    assert_eq!(
        mixed
            .resolve_device_adapter(&with_ndk_locks)
            .build_adapter_identity,
        "nirman.adapter.build@1.0.0"
    );
}

#[test]
fn an_export_outside_the_local_filesystem_needs_a_policy_decision() {
    let tree = TempTree::new("export-policy");
    tree.write("app/build/outputs/apk/debug/app-debug.apk", &apk_bytes());
    let mut adapter = build_adapter(&tree, "BUILD SUCCESSFUL\n");
    let observation = adapter.build().expect("the build succeeds");
    let destination = ExportDestination {
        kind: ExportDestinationKind::UserApprovedSourceLocation,
        path: tree.root().join("delivery/app-debug.apk"),
    };
    std::fs::create_dir_all(destination.path.parent().expect("parent")).expect("directory");
    assert_eq!(
        adapter
            .export(&observation.artifact_ids[0], &destination)
            .expect_err("an unapproved source location is refused")
            .kind,
        BuildAdapterErrorKind::Export
    );
}
