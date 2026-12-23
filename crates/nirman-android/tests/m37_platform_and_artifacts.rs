//! The M37/M114/M118 pipeline across the crate's public surface: discover a
//! provisioned toolchain, classify it, admit a target build, keep runtime
//! validation blocked without a lease, inspect adversarial archives, and derive
//! representative profile coverage (BS §79; TA §49.4, §84, §89.1).

use nirman_android::artifact::{
    AndroidArchiveKind, GradleScript, GradleScriptAudit, GradleVerdict, inspect_archive,
};
use nirman_android::platform::{
    BuildGateResult, BuildOperation, CrossCompilationAuthority, FourStateObservation,
    NativeRuntimeValidationAuthority, RuntimeLane, ValidationEnvironment,
    platform_capability_matrix,
};
use nirman_android::preflight::{HostObservations, PreflightService};
use nirman_android::profiles::{REPRESENTATIVE_PROFILES, evaluate_coverage, phone_profile};
use nirman_android::toolchain::ProvisionedToolchain;
use nirman_domain::AndroidCapabilityRegistry;
use nirman_domain::capability::{CapabilityId, CapabilitySet, CapabilityState, ObservationScope};
use nirman_domain::environment::EnvironmentCapabilityRecord;
use std::io::Write;
use std::path::{Path, PathBuf};

fn toolchain_root(label: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("nirman-m37-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("the root is creatable");
    root
}

fn write(root: &Path, relative: &str, contents: &[u8]) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("the parent is creatable");
    }
    std::fs::write(path, contents).expect("the file is writable");
}

#[test]
fn a_discovered_toolchain_yields_a_classified_record_and_a_target_build_decision() {
    let root = toolchain_root("toolchain");
    write(&root, "jdk/temurin-17/bin/java.exe", b"java");
    write(&root, "sdk/platform-tools/adb.exe", b"adb");
    write(
        &root,
        "sdk/cmdline-tools/latest/bin/sdkmanager.bat",
        b"sdkmanager",
    );
    write(&root, "sdk/emulator/emulator.exe", b"emulator");
    write(
        &root,
        "sdk/system-images/android-35/google_apis/x86_64/system.img",
        b"image",
    );
    std::fs::create_dir_all(root.join("avd/nirman-phone.avd")).expect("the AVD is creatable");
    std::fs::create_dir_all(root.join("gradle")).expect("the Gradle home is creatable");

    let toolchain = ProvisionedToolchain::observe(&root);
    assert!(toolchain.has_build_toolchain());
    assert!(toolchain.has_emulator_runtime());
    assert_eq!(
        toolchain
            .baseline_system_image()
            .map(|image| image.abi.as_str()),
        Some("x86_64")
    );
    let variables = toolchain.environment_variables();
    assert!(variables.iter().any(|(name, _)| name == "ANDROID_HOME"));

    // The facts feed the ordinary preflight classification: no capability is
    // raised by discovery alone.
    let observations = HostObservations {
        java_home: toolchain.jdk.clone(),
        java_home_version: Some("17.0.11".to_string()),
        sdk_root: toolchain.sdk_root.clone(),
        adb: toolchain.adb.clone(),
        sdkmanager: toolchain.cmdline_tools.clone(),
        emulator: toolchain.emulator.clone(),
        avds: toolchain.avds.clone(),
        ..HostObservations::default()
    };
    let record: EnvironmentCapabilityRecord =
        PreflightService::record(observations, "env-m37", &["x86_64"]);
    assert_eq!(record.validate(), Ok(()));
    assert_eq!(record.host_platform, "windows");
    assert_eq!(record.target_platform, "android");
    assert_eq!(
        record.runtime_validation_available,
        CapabilityState::Repairable,
        "no emulator boot was observed, so runtime validation is never AVAILABLE"
    );

    let required = CapabilitySet::from_entries([(
        CapabilityId::AndroidBuildToolchain,
        CapabilityState::Available,
    )]);
    let build =
        CrossCompilationAuthority::admit(BuildOperation::TargetBuild, &record, &required, None);
    assert!(build.is_admitted(), "{build:?}");
    if let nirman_android::platform::AdmissionDecision::Admitted { evidence_scope, .. } = build {
        assert_eq!(
            evidence_scope,
            ObservationScope::Host,
            "a target build is host evidence only"
        );
    }

    // The same task may not claim runtime validation without a lease.
    let validation = CrossCompilationAuthority::admit(
        BuildOperation::RuntimeValidation,
        &record,
        &required,
        None,
    );
    assert!(!validation.is_admitted());
    let node = validation.blocked_node().expect("the node is durable");
    assert!(node.render().contains("Cannot continue:"));
    assert_eq!(
        NativeRuntimeValidationAuthority::classify(&record, None, true),
        CapabilityState::UserRequired
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_matching_leased_environment_admits_validation_but_a_host_artifact_still_caps_the_status() {
    let record = EnvironmentCapabilityRecord {
        environment_id: "env-m37".to_string(),
        host_platform: "windows".to_string(),
        host_architecture: "X64".to_string(),
        target_platform: "android".to_string(),
        target_architecture: vec!["x86_64".to_string()],
        environment_fingerprint: "fingerprint-m37".to_string(),
        runtime_validation_available: CapabilityState::Repairable,
        cross_compilation_available: CapabilityState::Repairable,
        ..EnvironmentCapabilityRecord::default()
    };
    let environment = ValidationEnvironment {
        environment_id: "emulator-m37".to_string(),
        platform: "android".to_string(),
        architecture: "x86_64".to_string(),
        fingerprint: "fingerprint-m37".to_string(),
        health: CapabilityState::Available,
        lease: Some(nirman_android::platform::ValidationLease {
            lease_id: "lease-m37".to_string(),
            holder: "task-m37".to_string(),
            fencing_epoch: 1,
        }),
        ..ValidationEnvironment::default()
    };
    assert!(environment.is_admissible_for(&record));
    let required = CapabilitySet::from_entries([(
        CapabilityId::AndroidEmulatorExecution,
        CapabilityState::Available,
    )]);
    assert!(
        CrossCompilationAuthority::admit(
            BuildOperation::RuntimeValidation,
            &record,
            &required,
            Some(&environment)
        )
        .is_admitted()
    );

    let mut state = FourStateObservation::unobserved(&record);
    assert_eq!(state.runtime, RuntimeLane::AndroidRuntime);
    state.artifact_build = BuildGateResult::Verified;
    assert_eq!(
        state.aggregate_status().as_str(),
        "SUPPORTED_WITH_ENVIRONMENT_REQUIREMENTS"
    );
    // Only after target runtime validation does the aggregate reach SUPPORTED.
    state.validation_platform = Some("android".to_string());
    state.runtime_state = BuildGateResult::Verified;
    state.certification = BuildGateResult::Verified;
    assert_eq!(state.aggregate_status().as_str(), "SUPPORTED");
}

fn apk(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        writer
            .start_file("AndroidManifest.xml", options)
            .expect("the manifest starts");
        writer.write_all(b"manifest").expect("the manifest writes");
        for (name, body) in entries {
            writer.start_file(*name, options).expect("the entry starts");
            writer.write_all(body).expect("the entry writes");
        }
        writer.finish().expect("the archive finishes");
    }
    buffer.into_inner()
}

#[test]
fn adversarial_archives_are_each_named_by_their_own_defect() {
    let declared = vec!["x86_64".to_string()];

    let malformed = inspect_archive(AndroidArchiveKind::Apk, b"not a zip", &declared)
        .expect_err("garbage is not an archive");
    assert_eq!(malformed.code(), "ARCHIVE_MALFORMED");

    let wrong_abi = apk(&[("lib/arm64-v8a/libnative.so", b"so")]);
    let defect = inspect_archive(AndroidArchiveKind::Apk, &wrong_abi, &declared)
        .expect_err("the ABI does not match the emulator image");
    assert_eq!(defect.code(), "ARCHIVE_ABI_MISMATCH");
    assert!(defect.detail().contains("arm64-v8a"), "{}", defect.detail());

    // A well-formed archive of the declared ABI inspects.
    let good = apk(&[("lib/x86_64/libnative.so", b"so")]);
    let inspection =
        inspect_archive(AndroidArchiveKind::Apk, &good, &declared).expect("the APK inspects");
    assert_eq!(inspection.abis, declared);
}

#[test]
fn a_hostile_gradle_file_is_rejected_while_an_ordinary_one_is_accepted() {
    let project = PathBuf::from(r"C:\Nirman\sid\p\project");
    let hostile = GradleScriptAudit::audit(
        &[GradleScript::new(
            "app/build.gradle.kts",
            "apply(from = \"C:/Users/other/evil.gradle\")\nRuntime.getRuntime().exec(\"cmd\")\n",
        )],
        &project,
    );
    assert_eq!(hostile.verdict(), GradleVerdict::Hostile { blocking: 2 });

    let ordinary = GradleScriptAudit::audit(
        &[GradleScript::new(
            "app/build.gradle.kts",
            "plugins { id(\"com.android.application\") }\n",
        )],
        &project,
    );
    assert_eq!(ordinary.verdict(), GradleVerdict::Acceptable);
}

#[test]
fn the_representative_profiles_are_uncovered_until_a_registry_admits_them() {
    let empty = AndroidCapabilityRegistry::default();
    let report = evaluate_coverage(&empty, &[]);
    assert!(!report.is_complete());
    assert_eq!(report.uncovered.len(), REPRESENTATIVE_PROFILES.len());
    assert_eq!(report.entries.len(), REPRESENTATIVE_PROFILES.len());
    assert!(
        report
            .entries
            .iter()
            .all(|entry| !entry.admitted && !entry.covered)
    );

    // The phone matrix entry is the fixed TA §49.4 baseline.
    let phone = phone_profile();
    assert_eq!(phone.width, 1080);
    assert_eq!(phone.height, 2400);
    assert_eq!(phone.density, "420dpi");
    assert_eq!(phone.architecture, "x86_64");
}

#[test]
fn the_platform_matrix_is_the_closed_capability_vocabulary() {
    let matrix = platform_capability_matrix();
    let ids: Vec<CapabilityId> = matrix.iter().map(|entry| entry.capability_id).collect();
    assert_eq!(ids, CapabilityId::ALL.to_vec());
    // Silence is not a classification: every row states its evidence.
    assert!(
        matrix
            .iter()
            .all(|entry| !entry.evidence_requirements.is_empty())
    );
}
