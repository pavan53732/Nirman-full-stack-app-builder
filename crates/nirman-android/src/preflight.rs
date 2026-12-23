//! Environment diagnostics and the capability classification of build spec
//! §79: the `PreflightService` half that observes this host, and the
//! `EnvironmentCapabilityPlanner` half that classifies observed prerequisites.
//!
//! The planner is deterministic and observes only: it runs no repair, holds no
//! authority, and cannot raise a classification that no observation backs
//! (BS §79.4, CLAUSE.PLATFORM.DETERMINISTIC_CLASSIFICATION).

use nirman_domain::capability::CapabilityId;
use nirman_domain::environment::{
    CapabilityState, EnvironmentCapabilityRecord, ToolFact, ToolState, environment_fingerprint,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The prerequisites the Android diagnostics table of BS §9.2 names, keyed by
/// the words that table uses.
pub const TOOL_JAVA: &str = "java";
/// Gradle, as named by BS §9.2.
pub const TOOL_GRADLE: &str = "gradle";
/// The Android SDK, as named by BS §9.2.
pub const TOOL_ANDROID_SDK: &str = "android-sdk";
/// platform-tools, as named by BS §9.2.
pub const TOOL_PLATFORM_TOOLS: &str = "platform-tools";
/// The command-line tools that carry `sdkmanager` and `avdmanager`.
pub const TOOL_CMDLINE_TOOLS: &str = "cmdline-tools";
/// The Nirman-managed local Android emulator, as named by BS §9.2.
pub const TOOL_ANDROID_EMULATOR: &str = "android-emulator";
/// The effective long-path support of the host (BS §79.14).
pub const TOOL_LONG_PATHS: &str = "long-paths";
/// The Android NDK, as named by the native-module row of BS §9.2.
pub const TOOL_NDK: &str = "ndk";
/// CMake, as named by the native-module row of BS §9.2.
pub const TOOL_CMAKE: &str = "cmake";

/// The effective maximum-path-length state of BS §79.14. Enabling the long-path
/// policy needs elevation and a restart, so it is never changed silently.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LongPathState {
    /// `LongPathsEnabled` is set, so paths beyond 260 characters work.
    Enabled,
    /// The policy is off, so a deep workspace path can fail.
    Disabled,
    /// The policy could not be read.
    #[default]
    Unknown,
}

impl LongPathState {
    /// The token the fingerprint records.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Enabled => "enabled",
            Self::Disabled => "disabled",
            Self::Unknown => "unknown",
        }
    }
}

/// The hypervisor conditions BS §79.16 requires preflight to classify:
/// firmware virtualization, the hypervisor platform, and conflicting consumers.
///
/// Each condition is `None` when it was not observed. An unobserved condition
/// is neither a pass nor a failure, and it never raises a capability.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HypervisorObservation {
    /// Whether firmware virtualization (VT-x/AMD-V) is enabled in UEFI/BIOS.
    pub firmware_virtualization_enabled: Option<bool>,
    /// Whether a hypervisor platform the emulator can use is present.
    pub hypervisor_platform_present: Option<bool>,
    /// Other hypervisor consumers that conflict with the emulator's.
    pub conflicting_consumers: Vec<String>,
}

impl HypervisorObservation {
    /// The token the environment fingerprint records, so a change invalidates
    /// prior evidence (BS §79.14, CLAUSE.PLATFORM.EVIDENCE_ENV_BINDING).
    pub fn as_str(&self) -> String {
        let tri = |value: Option<bool>| match value {
            Some(true) => "yes",
            Some(false) => "no",
            None => "unknown",
        };
        format!(
            "firmware={};platform={};conflicts={}",
            tri(self.firmware_virtualization_enabled),
            tri(self.hypervisor_platform_present),
            if self.conflicting_consumers.is_empty() {
                "none".to_string()
            } else {
                self.conflicting_consumers.join(",")
            }
        )
    }

    /// The most blocking classification this observation supports.
    ///
    /// Never `AVAILABLE`: a hypervisor that is present is not a booted
    /// emulator, and only an observed boot plus a delivered frame could raise
    /// the emulator capability (BS §79.4, §79.16).
    pub fn capability(&self) -> CapabilityState {
        if self.firmware_virtualization_enabled == Some(false)
            || self.hypervisor_platform_present == Some(false)
            || !self.conflicting_consumers.is_empty()
        {
            CapabilityState::UserRequired
        } else {
            CapabilityState::Repairable
        }
    }

    /// The user actions the observed conditions require, one per condition.
    ///
    /// A condition that was not observed contributes no action: the planner
    /// never invents one.
    pub fn user_actions(&self) -> Vec<String> {
        let mut actions = Vec::new();
        if self.firmware_virtualization_enabled == Some(false) {
            actions.push(
                "enable firmware virtualization (VT-x/AMD-V) in UEFI/BIOS; no software can change it"
                    .to_string(),
            );
        }
        if self.hypervisor_platform_present == Some(false) {
            actions.push(
                "enable a Windows hypervisor platform for the Android emulator (elevation required)"
                    .to_string(),
            );
        }
        if !self.conflicting_consumers.is_empty() {
            actions.push(format!(
                "disable or reconfigure the hypervisor consumer(s) that conflict with the Android emulator: {}",
                self.conflicting_consumers.join(", ")
            ));
        }
        actions
    }
}

/// Active host security software, as observed (build spec §79.15).
///
/// Only what was actually observed is recorded: a probe that cannot query the
/// scanner reports nothing, and an unobserved condition is neither active nor
/// inactive. Interference is a performance consequence, never a failure.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SecuritySoftwareObservation {
    /// The scanner that answered, e.g. `Microsoft Defender`.
    pub scanner: String,
    /// Whether real-time scanning is active.
    pub real_time_scanning: Option<bool>,
    /// The paths the scanner excludes.
    pub excluded_paths: Vec<PathBuf>,
}

impl SecuritySoftwareObservation {
    /// The token the environment fingerprint records, so a change in scanning
    /// state invalidates prior evidence (BS §79.14).
    pub fn as_str(&self) -> String {
        format!(
            "{}:real_time={};excluded={}",
            self.scanner,
            match self.real_time_scanning {
                Some(true) => "yes",
                Some(false) => "no",
                None => "unknown",
            },
            if self.excluded_paths.is_empty() {
                "none".to_string()
            } else {
                self.excluded_paths
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            }
        )
    }

    /// Whether `path` is excluded from scanning.
    pub fn is_excluded(&self, path: &Path) -> bool {
        self.excluded_paths
            .iter()
            .any(|excluded| path.starts_with(excluded))
    }

    /// The paths among `paths` that active real-time scanning covers.
    pub fn scanned_paths<'a>(&self, paths: &[&'a Path]) -> Vec<&'a Path> {
        if self.real_time_scanning != Some(true) {
            return Vec::new();
        }
        paths
            .iter()
            .copied()
            .filter(|path| !self.is_excluded(path))
            .collect()
    }

    /// The `security_software_interference` summary (BS §79.15), or `None`
    /// when no active scanning was observed.
    ///
    /// The consequence is stated, not implied: a scanner is not a failure and
    /// not silence, and asking for exclusions is the user's own action.
    pub fn interference(&self) -> Option<String> {
        if self.real_time_scanning != Some(true) {
            return None;
        }
        let exclusions = if self.excluded_paths.is_empty() {
            "no exclusion observed".to_string()
        } else {
            format!(
                "exclusions: {}",
                self.excluded_paths
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        Some(format!(
            "{} real-time scanning is active ({exclusions}); workspace, Gradle, and toolchain I/O are slower, exclusion requests are an explicit user action, and scanner file-lock contention is classified and retried separately from compilation errors",
            self.scanner
        ))
    }
}

/// The native build tools of BS §9.2 that a native-module (NDK/CMake) project
/// needs, as observed.
///
/// A probe that returns this has looked: an absent field then means the tool is
/// absent, while a probe that returns nothing observed nothing at all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NativeToolObservations {
    /// The NDK root, when one was found.
    pub ndk: Option<PathBuf>,
    /// The CMake executable, when one was found.
    pub cmake: Option<PathBuf>,
}

/// What observation of the host found. This is the input to classification and
/// is never itself authoritative.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostObservations {
    /// `JAVA_HOME`, when set.
    pub java_home: Option<PathBuf>,
    /// The version `%JAVA_HOME%\bin\java -version` reports.
    pub java_home_version: Option<String>,
    /// The `java` executable that the `PATH` resolves, and its version.
    pub path_java: Option<PathBuf>,
    /// The version the `PATH` `java` reports.
    pub path_java_version: Option<String>,
    /// The `gradle` executable that the `PATH` resolves.
    pub path_gradle: Option<PathBuf>,
    /// The Android SDK root, from `ANDROID_HOME`, `ANDROID_SDK_ROOT`, or the
    /// per-user default location.
    pub sdk_root: Option<PathBuf>,
    /// `<sdk>\platform-tools\adb.exe`, when present.
    pub adb: Option<PathBuf>,
    /// Whether `adb` answered when asked for its version: `None` when it was
    /// not probed, so presence alone is never reported as health.
    pub adb_responds: Option<bool>,
    /// `<sdk>\cmdline-tools\latest\bin\sdkmanager.bat`, when present.
    pub sdkmanager: Option<PathBuf>,
    /// `<sdk>\emulator\emulator.exe`, when present.
    pub emulator: Option<PathBuf>,
    /// The Android virtual device names found under `%USERPROFILE%\.android\avd`.
    pub avds: Vec<String>,
    /// The shell the record names (BS §9.3 requires an explicit native shell).
    pub shell: String,
    /// The effective long-path policy of BS §79.14.
    pub long_paths: LongPathState,
    /// The hypervisor conditions of BS §79.16, when a probe observed them.
    pub hypervisor: Option<HypervisorObservation>,
    /// The active security software of BS §79.15, when a probe observed it.
    pub security_software: Option<SecuritySoftwareObservation>,
    /// The native build tools of BS §9.2, when a probe observed them.
    pub native_tools: Option<NativeToolObservations>,
}

/// The observation surface. A test substitutes its own implementation; only
/// [`SystemHost`] touches the machine.
pub trait HostProbe {
    /// Observe the host.
    fn observe(&self) -> HostObservations;

    /// Observe the Gradle wrapper of the project at `project_root`.
    ///
    /// `Some(true)` means the project carries `gradlew` or `gradlew.bat`,
    /// `Some(false)` means it carries neither, and `None` means the wrapper was
    /// not observed (an unknown project path, or a probe that cannot look). The
    /// default is `None`: a probe that does not inspect a filesystem must not
    /// claim the wrapper is absent.
    fn observe_gradle_wrapper(&self, _project_root: &Path) -> Option<bool> {
        None
    }

    /// Observe the hypervisor conditions of BS §79.16.
    ///
    /// The default is `None`: a probe that cannot inspect acceleration reports
    /// that it did not observe them, and the classification stays where it was
    /// rather than assuming acceleration is present or absent.
    fn observe_hypervisor(&self) -> Option<HypervisorObservation> {
        None
    }

    /// Observe the native build tools of BS §9.2.
    ///
    /// The default is `None`: a probe that does not inspect the filesystem
    /// must not claim the NDK and CMake are absent.
    fn observe_native_tools(&self) -> Option<NativeToolObservations> {
        None
    }

    /// Observe the active security software of BS §79.15.
    ///
    /// The default is `None`: a probe that cannot query a scanner reports that
    /// it did not observe one, rather than reporting scanning inactive.
    fn observe_security_software(&self) -> Option<SecuritySoftwareObservation> {
        None
    }
}

/// The real host: environment variables, `PATH`, and the filesystem.
#[derive(Debug, Clone, Default)]
pub struct SystemHost;

impl HostProbe for SystemHost {
    fn observe_gradle_wrapper(&self, project_root: &Path) -> Option<bool> {
        if !project_root.is_dir() {
            return None;
        }
        Some(
            ["gradlew.bat", "gradlew"]
                .iter()
                .any(|name| project_root.join(name).is_file()),
        )
    }

    fn observe_hypervisor(&self) -> Option<HypervisorObservation> {
        // The emulator's own accelerator check is the host's statement about
        // what the emulator can use (BS §79.16). Without an emulator there is
        // nothing to ask, so the conditions stay unobserved.
        let emulator = emulator_on_host()?;
        let output = Command::new(emulator).arg("-accel-check").output().ok()?;
        Some(classify_accel_check(&output))
    }

    fn observe_native_tools(&self) -> Option<NativeToolObservations> {
        // This probe looked: an absent field means the tool is absent.
        Some(NativeToolObservations {
            ndk: find_ndk(),
            cmake: find_cmake(),
        })
    }

    fn observe_security_software(&self) -> Option<SecuritySoftwareObservation> {
        // The scanner is asked through its own read-only query; a host where
        // the query does not run observes nothing (BS §79.15).
        let output = Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "$s=Get-MpComputerStatus; $p=Get-MpPreference; \
                 'RTP=' + $s.RealTimeProtectionEnabled; \
                 foreach ($e in $p.ExclusionPath) { 'EXCLUDE=' + $e }",
            ])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        Some(classify_security_software_output(&String::from_utf8_lossy(
            &output.stdout,
        )))
    }

    fn observe(&self) -> HostObservations {
        let java_home = std::env::var_os("JAVA_HOME")
            .map(PathBuf::from)
            .filter(|path| !path.as_os_str().is_empty());
        let java_home_version = java_home.as_deref().and_then(|home| {
            let java = home.join("bin").join("java.exe");
            report_version(&java)
        });
        let path_java = find_on_path("java.exe");
        let path_java_version = path_java.as_deref().and_then(report_version);
        let path_gradle = find_on_path("gradle.bat").or_else(|| find_on_path("gradle.exe"));
        let sdk_root = configured_sdk_root();
        let exists = |path: Option<PathBuf>| path.filter(|candidate| candidate.is_file());
        let adb = exists(
            sdk_root
                .clone()
                .map(|root| root.join("platform-tools").join("adb.exe")),
        );
        let sdkmanager = exists(sdk_root.clone().map(|root| {
            root.join("cmdline-tools")
                .join("latest")
                .join("bin")
                .join("sdkmanager.bat")
        }));
        let emulator = exists(
            sdk_root
                .clone()
                .map(|root| root.join("emulator").join("emulator.exe")),
        );
        // Presence is not health: ask adb once, and record only what it said.
        let adb_responds = adb.as_deref().map(|adb| {
            Command::new(adb)
                .arg("version")
                .output()
                .map(|output| output.status.success())
                .unwrap_or(false)
        });
        HostObservations {
            java_home,
            java_home_version,
            path_java,
            path_java_version,
            path_gradle,
            sdk_root,
            adb,
            adb_responds,
            sdkmanager,
            emulator,
            avds: android_virtual_devices(),
            shell: std::env::var("COMSPEC")
                .ok()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "cmd.exe".to_string()),
            long_paths: long_path_state(),
            hypervisor: self.observe_hypervisor(),
            security_software: self.observe_security_software(),
            native_tools: self.observe_native_tools(),
        }
    }
}

/// Classify the output of the scanner query into what BS §79.15 needs recorded.
///
/// The query prints `RTP=True|False` and one `EXCLUDE=<path>` per exclusion. A
/// line it does not print stays unobserved; the scanner identity names the one
/// that answered, so a third-party scanner is never implied.
pub fn classify_security_software_output(text: &str) -> SecuritySoftwareObservation {
    let mut observation = SecuritySoftwareObservation {
        scanner: "Microsoft Defender".to_string(),
        ..Default::default()
    };
    for line in text.lines().map(str::trim) {
        if let Some(value) = line.strip_prefix("RTP=") {
            observation.real_time_scanning = match value.trim().to_ascii_lowercase().as_str() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            };
        } else if let Some(path) = line.strip_prefix("EXCLUDE=") {
            let path = path.trim();
            if !path.is_empty() {
                observation.excluded_paths.push(PathBuf::from(path));
            }
        }
    }
    observation
}

/// The Android SDK root from `ANDROID_HOME`, `ANDROID_SDK_ROOT`, or the
/// per-user default location.
fn configured_sdk_root() -> Option<PathBuf> {
    std::env::var_os("ANDROID_HOME")
        .or_else(|| std::env::var_os("ANDROID_SDK_ROOT"))
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
        .or_else(default_sdk_root)
}

/// `emulator.exe` under the configured SDK root, when it exists.
fn emulator_on_host() -> Option<PathBuf> {
    let candidate = configured_sdk_root()?.join("emulator").join("emulator.exe");
    candidate.is_file().then_some(candidate)
}

/// Classify the output of `emulator -accel-check` into the conditions of
/// BS §79.16.
///
/// Only what the output states is recorded: a condition it does not mention
/// stays unobserved (`None`), and a conflict is recorded only when the output
/// reports one rather than a missing accelerator.
pub fn classify_accel_check(output: &std::process::Output) -> HypervisorObservation {
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    classify_accel_check_text(&text)
}

/// Classify the combined text of an accelerator check. See
/// [`classify_accel_check`].
pub fn classify_accel_check_text(text: &str) -> HypervisorObservation {
    let lowered = text.to_ascii_lowercase();
    let mut observation = HypervisorObservation::default();

    // The emulator's own statement that acceleration works.
    if lowered.contains("is installed and usable") {
        observation.firmware_virtualization_enabled = Some(true);
        observation.hypervisor_platform_present = Some(true);
        return observation;
    }

    // Firmware virtualization: VT-x/AMD-V is off, or the firmware setting
    // blocks it.
    if (lowered.contains("vt-x")
        && (lowered.contains("disabled")
            || lowered.contains("not enabled")
            || lowered.contains("not available")))
        || (lowered.contains("bios") && lowered.contains("virtualization"))
        || lowered.contains("firmware virtualization")
    {
        observation.firmware_virtualization_enabled = Some(false);
    }

    // Which accelerator the output names, and whether it reports a conflict
    // with another installed hypervisor rather than a missing one.
    let conflict = lowered.contains("conflict")
        || lowered.contains("not compatible")
        || lowered.contains("disable hyper-v")
        || lowered.contains("please disable");
    // A name alone says nothing about presence: "Hyper-V is enabled" names a
    // platform that exists. Only an explicit absence statement lowers the
    // platform condition.
    let absent = [
        "not installed",
        "not found",
        "not available",
        "not enabled",
        "disabled",
        "is missing",
    ]
    .iter()
    .any(|phrase| lowered.contains(phrase));
    let mut named = false;
    for (marker, consumer, is_hypervisor) in [
        ("hyper-v", "Hyper-V", true),
        ("whpx", "Windows Hypervisor Platform", true),
        ("wsl", "WSL", true),
        ("haxm", "HAXM", false),
        ("aehd", "AEHD", false),
    ] {
        if lowered.contains(marker) {
            named = true;
            if conflict && is_hypervisor {
                observation.conflicting_consumers.push(consumer.to_string());
            }
        }
    }
    if named && !conflict && absent {
        observation.hypervisor_platform_present = Some(false);
    }
    observation
}

/// The NDK: `ANDROID_NDK_HOME`, else the newest version under `<sdk>\ndk`, else
/// the legacy `<sdk>\ndk-bundle`.
fn find_ndk() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("ANDROID_NDK_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
    {
        return Some(home);
    }
    let root = configured_sdk_root()?;
    let bundled = root.join("ndk-bundle");
    if bundled.is_dir() {
        return Some(bundled);
    }
    newest_directory(&root.join("ndk"))
}

/// The CMake executable: on `PATH`, else the newest `<sdk>\cmake\<version>`.
fn find_cmake() -> Option<PathBuf> {
    if let Some(cmake) = find_on_path("cmake.exe") {
        return Some(cmake);
    }
    let root = configured_sdk_root()?;
    let cmake = newest_directory(&root.join("cmake"))?
        .join("bin")
        .join("cmake.exe");
    cmake.is_file().then_some(cmake)
}

/// The lexicographically last subdirectory of `parent`, which for versioned
/// directories is the newest.
fn newest_directory(parent: &Path) -> Option<PathBuf> {
    let mut directories: Vec<PathBuf> = std::fs::read_dir(parent)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    directories.sort();
    directories.pop()
}

/// Read `LongPathsEnabled` from the file-system policy key. A failed read is
/// `Unknown`, never an assumed `Enabled`.
fn long_path_state() -> LongPathState {
    let output = Command::new("reg")
        .args([
            "query",
            r"HKLM\SYSTEM\CurrentControlSet\Control\FileSystem",
            "/v",
            "LongPathsEnabled",
        ])
        .output();
    let Ok(output) = output else {
        return LongPathState::Unknown;
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let lowered = text.to_ascii_lowercase();
    if lowered.contains("0x1") {
        LongPathState::Enabled
    } else if lowered.contains("0x0") {
        LongPathState::Disabled
    } else {
        LongPathState::Unknown
    }
}

/// `%LOCALAPPDATA%\Android\Sdk`, the per-user location the Android tools use.
fn default_sdk_root() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let candidate = local.join("Android").join("Sdk");
    candidate.is_dir().then_some(candidate)
}

/// The first `PATH` entry that holds `name`.
fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file())
}

/// The AVD names under `%USERPROFILE%\.android\avd`.
fn android_virtual_devices() -> Vec<String> {
    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
        return Vec::new();
    };
    let directory = home.join(".android").join("avd");
    let Ok(entries) = std::fs::read_dir(&directory) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("ini"))
        })
        .filter_map(|entry| {
            entry
                .path()
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })
        .collect();
    names.sort();
    names
}

/// Ask a JDK for its version. The output line is `java version "1.8.0_411"` or
/// `openjdk version "21.0.5"`; only the version inside the quotes is kept.
fn report_version(java: &Path) -> Option<String> {
    let output = Command::new(java).arg("-version").output().ok()?;
    let text = String::from_utf8_lossy(&output.stderr).into_owned()
        + &String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        if let Some(start) = line.find('"') {
            let rest = &line[start + 1..];
            if let Some(end) = rest.find('"') {
                return Some(rest[..end].to_string());
            }
        }
    }
    None
}

/// The major version of a Java version string: `1.8.0_411` is 8, `21.0.5` is 21.
pub fn java_major(version: &str) -> Option<u32> {
    let mut parts = version.split(['.', '_', '-']);
    let first = parts.next()?.parse::<u32>().ok()?;
    if first == 1 {
        parts.next()?.parse::<u32>().ok()
    } else {
        Some(first)
    }
}

/// The JDK major version this milestone requires (Android Gradle Plugin 8 uses
/// Gradle 8, which requires JDK 17).
pub const REQUIRED_JAVA_MAJOR: u32 = 17;

impl HostObservations {
    /// The `java` fact of the §9.2 diagnostics vocabulary.
    pub fn java_fact(&self) -> ToolFact {
        let on_path = self.path_java.as_ref().zip(self.path_java_version.as_ref());
        let in_home = self.java_home.as_ref().zip(self.java_home_version.as_ref());
        let (path, version, detail): (Option<PathBuf>, Option<String>, Option<String>) = match (
            on_path, in_home,
        ) {
            // An executable may exist while its version probe failed; it is
            // still an observation and must not be reported as absent.
            (None, None) => match &self.path_java {
                Some(path) => (
                    Some(path.clone()),
                    None,
                    Some(format!(
                        "java was found at {} but did not report a version",
                        path.display()
                    )),
                ),
                None => (
                    None,
                    None,
                    Some("no java was found on PATH or in JAVA_HOME".to_string()),
                ),
            },
            (Some((path, version)), None) => (
                Some(path.clone()),
                Some(version.clone()),
                Some("java found on PATH; JAVA_HOME is not set".to_string()),
            ),
            (None, Some((home, version))) => (
                Some(home.join("bin").join("java.exe")),
                Some(version.clone()),
                Some("java found in JAVA_HOME; no java on PATH".to_string()),
            ),
            (Some((path, on_path_version)), Some((home, home_version))) => {
                let on_path_major = java_major(on_path_version);
                let home_major = java_major(home_version);
                if on_path_major != home_major {
                    return ToolFact {
                        tool: TOOL_JAVA.to_string(),
                        state: ToolState::Misconfigured,
                        version: Some(on_path_version.clone()),
                        path: Some(path.display().to_string()),
                        detail: Some(format!(
                            "PATH java is {on_path_version} but JAVA_HOME ({}) is {home_version}; a build would use a different JDK than the configured one",
                            home.display()
                        )),
                    };
                }
                (
                    Some(path.clone()),
                    Some(on_path_version.clone()),
                    Some("PATH java and JAVA_HOME agree".to_string()),
                )
            }
        };
        let major = version.as_deref().and_then(java_major);
        let state = match (path.as_ref(), version.as_deref(), major) {
            // No executable was observed at all.
            (None, _, _) => ToolState::Missing,
            // An executable exists but would not state its version: that is a
            // broken installation, never "no java was found".
            (Some(_), None, _) => ToolState::Misconfigured,
            (Some(_), Some(_), Some(major)) if major >= REQUIRED_JAVA_MAJOR => ToolState::Installed,
            (Some(_), Some(_), _) => ToolState::Outdated,
        };
        let detail = match state {
            ToolState::Outdated => Some(format!(
                "java {} is older than the required JDK {REQUIRED_JAVA_MAJOR}",
                version.clone().unwrap_or_default()
            )),
            ToolState::Misconfigured if version.is_none() => Some(format!(
                "java at {} did not report a version; the installation is unusable as configured",
                path.as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_default()
            )),
            _ => detail,
        };
        ToolFact {
            tool: TOOL_JAVA.to_string(),
            state,
            version,
            path: path.map(|path| path.display().to_string()),
            detail,
        }
    }

    /// The `gradle` fact.
    pub fn gradle_fact(&self) -> ToolFact {
        match &self.path_gradle {
            Some(path) => ToolFact {
                tool: TOOL_GRADLE.to_string(),
                state: ToolState::Installed,
                version: None,
                path: Some(path.display().to_string()),
                detail: Some("gradle resolved on PATH".to_string()),
            },
            None => ToolFact {
                tool: TOOL_GRADLE.to_string(),
                state: ToolState::Missing,
                version: None,
                path: None,
                detail: Some(
                    "gradle is not on PATH; a project wrapper would be required".to_string(),
                ),
            },
        }
    }

    /// The `android-sdk` fact.
    pub fn sdk_fact(&self) -> ToolFact {
        match &self.sdk_root {
            Some(root) if root.is_dir() => ToolFact {
                tool: TOOL_ANDROID_SDK.to_string(),
                state: ToolState::Installed,
                version: None,
                path: Some(root.display().to_string()),
                detail: Some("the Android SDK root exists".to_string()),
            },
            Some(root) => ToolFact {
                tool: TOOL_ANDROID_SDK.to_string(),
                state: ToolState::Inaccessible,
                version: None,
                path: Some(root.display().to_string()),
                detail: Some("the configured Android SDK root is not a directory".to_string()),
            },
            None => ToolFact {
                tool: TOOL_ANDROID_SDK.to_string(),
                state: ToolState::Missing,
                version: None,
                path: None,
                detail: Some(
                    "no Android SDK root was found from ANDROID_HOME, ANDROID_SDK_ROOT, or %LOCALAPPDATA%\\Android\\Sdk"
                        .to_string(),
                ),
            },
        }
    }

    /// The `platform-tools` fact, carrying the `adb` version when it is known.
    pub fn platform_tools_fact(&self) -> ToolFact {
        match &self.adb {
            // A probed executable that did not answer is not healthy, whatever
            // its file presence says (BS §47.2 device area: ADB health).
            Some(path) if self.adb_responds == Some(false) => ToolFact {
                tool: TOOL_PLATFORM_TOOLS.to_string(),
                state: ToolState::Misconfigured,
                version: None,
                path: Some(path.display().to_string()),
                detail: Some("adb.exe is present but did not answer for its version".to_string()),
            },
            Some(path) => ToolFact {
                tool: TOOL_PLATFORM_TOOLS.to_string(),
                state: ToolState::Installed,
                version: None,
                path: Some(path.display().to_string()),
                detail: Some("adb.exe is present".to_string()),
            },
            None => ToolFact {
                tool: TOOL_PLATFORM_TOOLS.to_string(),
                state: ToolState::Missing,
                version: None,
                path: None,
                detail: Some("adb.exe was not found under the Android SDK root".to_string()),
            },
        }
    }

    /// The `cmdline-tools` fact: without it, nothing can be installed into the
    /// SDK, which is what makes the SDK state `REPAIRABLE` rather than usable.
    pub fn cmdline_tools_fact(&self) -> ToolFact {
        match &self.sdkmanager {
            Some(path) => ToolFact {
                tool: TOOL_CMDLINE_TOOLS.to_string(),
                state: ToolState::Installed,
                version: None,
                path: Some(path.display().to_string()),
                detail: Some("sdkmanager is present".to_string()),
            },
            None => ToolFact {
                tool: TOOL_CMDLINE_TOOLS.to_string(),
                state: ToolState::Missing,
                version: None,
                path: None,
                detail: Some(
                    "cmdline-tools/latest/bin/sdkmanager is absent; SDK components cannot be installed until it is provided by the provisioning run"
                        .to_string(),
                ),
            },
        }
    }

    /// The Nirman-managed local Android emulator fact.
    pub fn emulator_fact(&self) -> ToolFact {
        match &self.emulator {
            Some(path) => ToolFact {
                tool: TOOL_ANDROID_EMULATOR.to_string(),
                state: ToolState::Installed,
                version: None,
                path: Some(path.display().to_string()),
                detail: Some(format!(
                    "emulator.exe is present; {} Android virtual device(s) found{}",
                    self.avds.len(),
                    if self.avds.is_empty() {
                        String::new()
                    } else {
                        format!(": {}", self.avds.join(", "))
                    }
                )),
            },
            None => ToolFact {
                tool: TOOL_ANDROID_EMULATOR.to_string(),
                state: ToolState::Missing,
                version: None,
                path: None,
                detail: Some("emulator.exe was not found under the Android SDK root".to_string()),
            },
        }
    }
}

/// `PreflightService`: turn observed host facts into a durable
/// `EnvironmentCapabilityRecord` (BS §79.2).
#[derive(Debug, Clone, Default)]
pub struct PreflightService;

impl PreflightService {
    /// Observe the host and record what was found for an Android target.
    pub fn gather(
        probe: &dyn HostProbe,
        environment_id: &str,
        target_architecture: &[&str],
    ) -> EnvironmentCapabilityRecord {
        Self::record(probe.observe(), environment_id, target_architecture)
    }

    /// Observe the host for a specific project, recording its Gradle wrapper.
    ///
    /// This is [`PreflightService::gather`] plus the wrapper observation the
    /// caller can only make when it knows the project path: a generated Android
    /// project builds through its wrapper, so its presence is part of the build
    /// path classification.
    pub fn gather_for_project(
        probe: &dyn HostProbe,
        project_root: &Path,
        environment_id: &str,
        target_architecture: &[&str],
    ) -> EnvironmentCapabilityRecord {
        Self::record_with_gradle_wrapper(
            probe.observe(),
            environment_id,
            target_architecture,
            probe.observe_gradle_wrapper(project_root),
        )
    }

    /// Build the record from observations.
    pub fn record(
        observations: HostObservations,
        environment_id: &str,
        target_architecture: &[&str],
    ) -> EnvironmentCapabilityRecord {
        Self::record_with_gradle_wrapper(observations, environment_id, target_architecture, None)
    }

    /// Build the record from observations, with what is known about the
    /// project's Gradle wrapper.
    ///
    /// `gradle_wrapper` answers "does the project the preflight is for carry a
    /// `gradlew`/`gradlew.bat` wrapper?". The wrapper is the normal Android
    /// build path, so a missing global Gradle is not a blocker by itself:
    /// `Some(true)` proves the build path, `None` means it was not observed and
    /// is not treated as absent, and only `Some(false)` leaves a missing global
    /// Gradle without any build path.
    pub fn record_with_gradle_wrapper(
        observations: HostObservations,
        environment_id: &str,
        target_architecture: &[&str],
        gradle_wrapper: Option<bool>,
    ) -> EnvironmentCapabilityRecord {
        let java = observations.java_fact();
        let gradle = observations.gradle_fact();
        let sdk = observations.sdk_fact();
        let platform_tools = observations.platform_tools_fact();
        let cmdline_tools = observations.cmdline_tools_fact();
        let emulator = observations.emulator_fact();
        // The native build tools are recorded only when a probe looked: an
        // unobserved tool is not an absent one (BS §9.2).
        let native_dependencies: Vec<ToolFact> = observations
            .native_tools
            .as_ref()
            .map(|tools| {
                vec![
                    observed_tool(TOOL_NDK, tools.ndk.as_deref()),
                    observed_tool(TOOL_CMAKE, tools.cmake.as_deref()),
                ]
            })
            .unwrap_or_default();
        // The hypervisor conditions of BS §79.16 are classified only from
        // observation; an unobserved host keeps the conservative cap.
        let hypervisor = observations.hypervisor.as_ref();
        let hypervisor_capability = hypervisor
            .map(HypervisorObservation::capability)
            .unwrap_or(CapabilityState::Repairable);

        let mut tool_versions = BTreeMap::new();
        for fact in [
            &java,
            &gradle,
            &sdk,
            &platform_tools,
            &cmdline_tools,
            &emulator,
        ] {
            if let Some(version) = &fact.version {
                tool_versions.insert(fact.tool.clone(), version.clone());
            }
        }

        let mut capability_results = BTreeMap::new();
        capability_results.insert(TOOL_ANDROID_SDK.to_string(), capability_of(&sdk));
        capability_results.insert(
            TOOL_PLATFORM_TOOLS.to_string(),
            capability_of(&platform_tools),
        );
        capability_results.insert(TOOL_JAVA.to_string(), capability_of(&java));
        capability_results.insert(TOOL_GRADLE.to_string(), capability_of(&gradle));
        capability_results.insert(
            TOOL_CMDLINE_TOOLS.to_string(),
            capability_of(&cmdline_tools),
        );
        capability_results.insert(
            TOOL_LONG_PATHS.to_string(),
            match observations.long_paths {
                LongPathState::Enabled => CapabilityState::Available,
                LongPathState::Disabled => CapabilityState::UserRequired,
                LongPathState::Unknown => CapabilityState::Repairable,
            },
        );

        // A present emulator binary is not yet runtime capability: whether it can
        // boot depends on hypervisor availability, an AVD, and a system image,
        // none of which this preflight observed. Only an observed boot may raise
        // the capability to `AVAILABLE` (BS §79.4), so the observed fact is
        // classified and then capped at `REPAIRABLE`. An observed hypervisor
        // condition can only lower it: a blocked firmware setting or a
        // conflicting consumer makes it a user decision (BS §79.16).
        let emulator_capability = capability_of(&emulator)
            .max(hypervisor_capability)
            .max(CapabilityState::Repairable);
        capability_results.insert(TOOL_ANDROID_EMULATOR.to_string(), emulator_capability);
        // A native build tool that was observed is classified like every other
        // tool, so a diagnostic for it reports the recorded classification
        // rather than inventing one.
        for fact in &native_dependencies {
            capability_results.insert(fact.tool.clone(), capability_of(fact));
        }

        // Target-runtime validation is classified from the emulator observation,
        // never from adb, and is never `AVAILABLE`: a host tool present says
        // nothing about the Android runtime (BS §79.16, §79.4). A user-only
        // condition the emulator reports (an inaccessible install) is kept.
        let runtime_validation_available = emulator_capability.max(CapabilityState::Repairable);

        // Active security software is a recorded performance consequence, not
        // a capability failure (BS §79.15): nothing here lowers a state.
        let security = observations.security_software.as_ref();
        let security_interference = security.and_then(SecuritySoftwareObservation::interference);

        // The Gradle wrapper is the normal build path of a generated Android
        // project, so a missing global Gradle blocks only when the caller
        // observed that no wrapper exists.
        let gradle_buildable =
            gradle.state == ToolState::Installed || gradle_wrapper != Some(false);
        let toolchain_present = java.state == ToolState::Installed
            && gradle_buildable
            && sdk.state == ToolState::Installed;
        let cross_compilation_available = if toolchain_present {
            CapabilityState::Repairable
        } else {
            CapabilityState::Unavailable
        };

        let mut required_user_actions = Vec::new();
        if java.state == ToolState::Misconfigured {
            required_user_actions.push(
                "make the java on PATH the JDK that JAVA_HOME names, so builds and diagnostics agree"
                    .to_string(),
            );
        }
        if java.state == ToolState::Outdated {
            required_user_actions.push(format!(
                "install a JDK {REQUIRED_JAVA_MAJOR} or newer and point JAVA_HOME at it"
            ));
        }
        if java.state == ToolState::Missing {
            required_user_actions.push("install a JDK and set JAVA_HOME".to_string());
        }
        if observations.long_paths == LongPathState::Disabled {
            required_user_actions.push(
                "enable the Windows long-path policy (elevation and a restart), or keep workspace paths short"
                    .to_string(),
            );
        }
        if let Some(hypervisor) = hypervisor {
            required_user_actions.extend(hypervisor.user_actions());
        }

        let mut facts = vec![
            java.clone(),
            gradle.clone(),
            sdk.clone(),
            platform_tools.clone(),
            cmdline_tools.clone(),
            emulator.clone(),
        ];
        facts.extend(native_dependencies.iter().cloned());
        let hypervisor_token = hypervisor.map(HypervisorObservation::as_str);
        // The target ABI is part of the identity: evidence taken against one
        // system image must not survive a change of the declared architecture.
        let target_arch = target_architecture.join(",");
        let mut fingerprint_parts: Vec<(&str, &str)> = vec![
            ("host_platform", "windows"),
            ("host_architecture", "X64"),
            ("target_platform", "android"),
            ("target_architecture", target_arch.as_str()),
            ("long_paths", observations.long_paths.as_str()),
        ];
        if let Some(token) = hypervisor_token.as_deref() {
            // A changed hypervisor observation invalidates prior evidence.
            fingerprint_parts.push(("hypervisor", token));
        }
        let security_token = security.map(SecuritySoftwareObservation::as_str);
        if let Some(token) = security_token.as_deref() {
            // A changed scanning state invalidates prior evidence too.
            fingerprint_parts.push(("security_software", token));
        }
        let fingerprint = environment_fingerprint(&facts, &fingerprint_parts);

        EnvironmentCapabilityRecord {
            environment_id: environment_id.to_string(),
            host_platform: "windows".to_string(),
            // BS §79.17: the canonical host-architecture token is `X64`.
            host_architecture: "X64".to_string(),
            target_platform: "android".to_string(),
            target_architecture: target_architecture
                .iter()
                .map(|architecture| (*architecture).to_string())
                .collect(),
            shell: observations.shell.clone(),
            compiler: Some(java),
            linker: None,
            sdk: Some(sdk),
            runtime: Some(emulator),
            build_tools: vec![gradle, cmdline_tools],
            installer_tools: vec![platform_tools],
            native_dependencies,
            tool_versions,
            environment_fingerprint: fingerprint,
            capability_results,
            security_software_interference: security_interference,
            repair_attempts: Vec::new(),
            required_user_actions,
            runtime_validation_available,
            cross_compilation_available,
            evidence_ids: Vec::new(),
        }
    }
}

/// One native tool as an observation: present at `path`, or observed absent.
fn observed_tool(tool: &str, path: Option<&Path>) -> ToolFact {
    match path {
        Some(path) => ToolFact {
            tool: tool.to_string(),
            state: ToolState::Installed,
            version: None,
            path: Some(path.display().to_string()),
            detail: Some(format!("{tool} was found")),
        },
        None => ToolFact {
            tool: tool.to_string(),
            state: ToolState::Missing,
            version: None,
            path: None,
            detail: Some(format!("{tool} was not found on this host")),
        },
    }
}

/// A tool that is installed makes its capability available; anything else needs
/// the provisioning run, so it is repairable rather than absent by nature.
fn capability_of(fact: &ToolFact) -> CapabilityState {
    match fact.state {
        ToolState::Installed => CapabilityState::Available,
        ToolState::Missing | ToolState::Outdated | ToolState::Misconfigured => {
            CapabilityState::Repairable
        }
        ToolState::Inaccessible => CapabilityState::UserRequired,
    }
}

/// The observed prerequisites of the Android build toolchain (BS §9.2): the
/// facts that together establish `ANDROID_BUILD_TOOLCHAIN` (BS §79.7).
const BUILD_TOOLCHAIN_PREREQUISITES: &[&str] = &[
    TOOL_JAVA,
    TOOL_GRADLE,
    TOOL_ANDROID_SDK,
    TOOL_PLATFORM_TOOLS,
    TOOL_CMDLINE_TOOLS,
];

/// The observed prerequisites of emulator-backed runtime work.
const EMULATOR_PREREQUISITES: &[&str] = &[TOOL_ANDROID_EMULATOR, TOOL_PLATFORM_TOOLS];

/// The most blocking classification among a prerequisite set. A prerequisite
/// the record never observed is `UNAVAILABLE`, never an assumed pass.
fn aggregate_prerequisites(
    record: &EnvironmentCapabilityRecord,
    prerequisites: &[&str],
) -> CapabilityState {
    prerequisites
        .iter()
        .map(|prerequisite| {
            record
                .capability(prerequisite)
                .unwrap_or(CapabilityState::Unavailable)
        })
        .max()
        .unwrap_or(CapabilityState::Unavailable)
}

/// The most blocking classification the record holds.
fn aggregate_record(record: &EnvironmentCapabilityRecord) -> CapabilityState {
    record
        .capability_results
        .values()
        .copied()
        .max()
        .unwrap_or(CapabilityState::Unavailable)
}

/// Classify one canonical capability id (BS §79.7) from an observed record.
///
/// The mapping is explicit: each id is lowered onto the observed facts of this
/// preflight, and an id whose evidence the preflight cannot observe is
/// `UNAVAILABLE` rather than silently admitted.
pub fn classify_capability(
    record: &EnvironmentCapabilityRecord,
    capability: CapabilityId,
) -> CapabilityState {
    match capability {
        // Anything the record observed at all proves host tool observation.
        CapabilityId::HostToolObservation => {
            if record.capability_results.is_empty() {
                CapabilityState::Unavailable
            } else {
                CapabilityState::Available
            }
        }
        // Repair may execute exactly as far as the observed blockers allow.
        CapabilityId::EnvironmentRepair => aggregate_record(record),
        // The Windows host toolchain is not probed here; a Windows x64 host can
        // have it repaired, anything else cannot provide it (BS §79.17).
        CapabilityId::WindowsHostToolchain => {
            if record.host_platform.eq_ignore_ascii_case("windows")
                && record.host_architecture.eq_ignore_ascii_case("X64")
            {
                CapabilityState::Repairable
            } else {
                CapabilityState::Unavailable
            }
        }
        // A leased validation environment is not observed by this preflight.
        CapabilityId::WindowsNativeExecution => CapabilityState::Unavailable,
        CapabilityId::AndroidBuildToolchain => {
            aggregate_prerequisites(record, BUILD_TOOLCHAIN_PREREQUISITES)
        }
        CapabilityId::AndroidEmulatorExecution => {
            aggregate_prerequisites(record, EMULATOR_PREREQUISITES)
        }
        // No design source is observed by this preflight.
        CapabilityId::DesignImport => CapabilityState::Unavailable,
        // Build-toolchain-observation capabilities.
        CapabilityId::AndroidSourceEngineering
        | CapabilityId::AndroidBuild
        | CapabilityId::AndroidPackaging
        | CapabilityId::AndroidArtifactInspection
        | CapabilityId::AndroidSigningInspection
        | CapabilityId::AndroidReleaseValidation => {
            aggregate_prerequisites(record, BUILD_TOOLCHAIN_PREREQUISITES)
        }
        // Emulator-observation capabilities: a present emulator can be made
        // ready, but no boot was observed, so they are never AVAILABLE here.
        CapabilityId::AndroidInstallLaunch
        | CapabilityId::AndroidUiObservation
        | CapabilityId::AndroidInteractionExecution
        | CapabilityId::AndroidLogcatDiagnostics
        | CapabilityId::AndroidVisualValidation
        | CapabilityId::AndroidAccessibilityValidation
        | CapabilityId::AndroidPerformanceValidation
        | CapabilityId::AndroidBackgroundExecution
        | CapabilityId::AndroidNativeDeviceCapabilities
        | CapabilityId::AndroidNetworkIntegration
        | CapabilityId::AndroidAuthentication => {
            aggregate_prerequisites(record, EMULATOR_PREREQUISITES).max(CapabilityState::Repairable)
        }
    }
}

/// The classification of one required capability against an observed record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityDecision {
    /// The canonical capability that was classified.
    pub capability: CapabilityId,
    /// Its classification.
    pub state: CapabilityState,
    /// Why, in one line.
    pub reason: String,
}

/// `EnvironmentCapabilityPlanner` (BS §79.4): classify each required
/// capability against the observed record and split the work rather than
/// blocking everything (BS §79.4).
///
/// Requirements are the closed [`CapabilityId`] vocabulary of BS §79.7, not
/// free-form tool names: an id is classified by its own observed evidence, so
/// a real JDK, SDK, and Gradle cannot leave `ANDROID_BUILD_TOOLCHAIN`
/// `UNAVAILABLE` merely because no key spelled its name.
#[derive(Debug, Clone, Default)]
pub struct EnvironmentCapabilityPlanner {
    required: Vec<CapabilityId>,
}

impl EnvironmentCapabilityPlanner {
    /// A planner for the given required capabilities.
    pub fn new<I>(required: I) -> Self
    where
        I: IntoIterator<Item = CapabilityId>,
    {
        Self {
            required: required.into_iter().collect(),
        }
    }

    /// Classify every required capability against the record.
    pub fn classify(&self, record: &EnvironmentCapabilityRecord) -> Vec<CapabilityDecision> {
        self.required
            .iter()
            .map(|capability| {
                let state = classify_capability(record, *capability);
                CapabilityDecision {
                    capability: *capability,
                    state,
                    reason: format!(
                        "{} was classified {} from the observed preflight",
                        capability,
                        state.as_str()
                    ),
                }
            })
            .collect()
    }

    /// The capabilities inside which work may be scheduled (BS §79.4).
    pub fn admitted(&self, record: &EnvironmentCapabilityRecord) -> Vec<CapabilityId> {
        self.classify(record)
            .into_iter()
            .filter(|decision| decision.state.admits_work())
            .map(|decision| decision.capability)
            .collect()
    }

    /// The durable blocked capabilities, each with the reason it is blocked.
    pub fn blocked(&self, record: &EnvironmentCapabilityRecord) -> Vec<CapabilityDecision> {
        self.classify(record)
            .into_iter()
            .filter(|decision| !decision.state.admits_work())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_host() -> HostObservations {
        HostObservations {
            java_home: Some(PathBuf::from(r"C:\\Program Files\\Java\\jdk-21")),
            java_home_version: Some("21.0.5".to_string()),
            path_java: Some(PathBuf::from(
                r"C:\\Program Files\\Common Files\\Oracle\\Java\\javapath\\java.exe",
            )),
            path_java_version: Some("1.8.0_411".to_string()),
            path_gradle: None,
            sdk_root: Some(PathBuf::from(r"C:\\SDK")),
            adb: Some(PathBuf::from(r"C:\\SDK\\platform-tools\\adb.exe")),
            adb_responds: None,
            sdkmanager: None,
            emulator: Some(PathBuf::from(r"C:\\SDK\\emulator\\emulator.exe")),
            avds: vec!["Medium_Phone_API_37.0".to_string()],
            shell: "C:\\Windows\\System32\\cmd.exe".to_string(),
            long_paths: LongPathState::Disabled,
            hypervisor: None,
            security_software: None,
            native_tools: None,
        }
    }

    #[test]
    fn active_scanning_is_recorded_as_a_consequence_and_exclusions_are_respected() {
        let workspace = Path::new(r"C:\work\project");
        let gradle = Path::new(r"C:\Users\user\.gradle");
        let toolchain = Path::new(r"C:\Nirman\sid\toolchain");

        // An inactive or unobserved scanner records nothing.
        let inactive = SecuritySoftwareObservation {
            scanner: "Microsoft Defender".to_string(),
            real_time_scanning: Some(false),
            ..Default::default()
        };
        assert_eq!(inactive.interference(), None);
        assert_eq!(inactive.scanned_paths(&[workspace]), Vec::<&Path>::new());
        assert_eq!(SecuritySoftwareObservation::default().interference(), None);

        // Active scanning covers every unexcluded path and states the cost.
        let active = SecuritySoftwareObservation {
            scanner: "Microsoft Defender".to_string(),
            real_time_scanning: Some(true),
            excluded_paths: vec![gradle.to_path_buf()],
        };
        assert_eq!(
            active.scanned_paths(&[workspace, gradle, toolchain]),
            vec![workspace, toolchain]
        );
        let summary = active.interference().expect("active scanning is recorded");
        assert!(
            summary.contains("real-time scanning is active"),
            "{summary}"
        );
        assert!(
            summary.contains("slower"),
            "the consequence is stated: {summary}"
        );
        assert!(summary.contains(r"C:\Users\user\.gradle"), "{summary}");
    }

    #[test]
    fn the_scanner_query_is_parsed_and_never_guessed() {
        let parsed = classify_security_software_output(
            "RTP=True\r\nEXCLUDE=C:\\Users\\user\\.gradle\r\nEXCLUDE=\r\nEXCLUDE=D:\\cache\r\n",
        );
        assert_eq!(parsed.real_time_scanning, Some(true));
        assert_eq!(
            parsed.excluded_paths,
            vec![
                PathBuf::from(r"C:\Users\user\.gradle"),
                PathBuf::from(r"D:\cache")
            ],
            "an empty exclusion line is not a path"
        );

        // An answer without the status line leaves the condition unobserved.
        let silent = classify_security_software_output("EXCLUDE=D:\\cache");
        assert_eq!(silent.real_time_scanning, None);
        assert_eq!(silent.interference(), None);
    }

    #[test]
    fn scanning_state_is_part_of_the_environment_fingerprint() {
        let mut host = fake_host();
        let baseline =
            PreflightService::record(host.clone(), "env-1", &["x86_64"]).environment_fingerprint;
        host.security_software = Some(SecuritySoftwareObservation {
            scanner: "Microsoft Defender".to_string(),
            real_time_scanning: Some(true),
            excluded_paths: Vec::new(),
        });
        let scanned = PreflightService::record(host, "env-1", &["x86_64"]);
        assert_ne!(
            scanned.environment_fingerprint, baseline,
            "a changed scanning state invalidates prior evidence"
        );
        assert!(scanned.security_software_interference.is_some());
    }

    #[test]
    fn java_major_reads_both_version_shapes() {
        assert_eq!(java_major("1.8.0_411"), Some(8));
        assert_eq!(java_major("21.0.5"), Some(21));
        assert_eq!(java_major("17"), Some(17));
        assert_eq!(java_major("not a version"), None);
    }

    #[test]
    fn a_path_java_that_disagrees_with_java_home_is_misconfigured() {
        let facts = fake_host();
        let java = facts.java_fact();
        assert_eq!(java.state, ToolState::Misconfigured);
        assert_eq!(java.version.as_deref(), Some("1.8.0_411"));
        assert!(
            java.detail
                .as_deref()
                .unwrap_or_default()
                .contains("JAVA_HOME"),
            "{java:?}"
        );
    }

    #[test]
    fn an_old_jdk_with_no_java_home_is_outdated() {
        let mut facts = fake_host();
        facts.java_home = None;
        facts.java_home_version = None;
        let java = facts.java_fact();
        assert_eq!(java.state, ToolState::Outdated);
        assert!(
            java.detail
                .unwrap_or_default()
                .contains("older than the required JDK"),
        );
    }

    #[test]
    fn a_jdk_at_or_above_the_required_major_is_installed() {
        let mut facts = fake_host();
        facts.path_java_version = Some("21.0.5".to_string());
        facts.java_home_version = Some("21.0.5".to_string());
        assert_eq!(facts.java_fact().state, ToolState::Installed);
    }

    #[test]
    fn no_java_anywhere_is_missing() {
        let mut facts = fake_host();
        facts.java_home = None;
        facts.java_home_version = None;
        facts.path_java = None;
        facts.path_java_version = None;
        assert_eq!(facts.java_fact().state, ToolState::Missing);
    }

    #[test]
    fn absent_sdk_tools_are_missing_rather_than_available() {
        let facts = fake_host();
        assert_eq!(facts.cmdline_tools_fact().state, ToolState::Missing);
        assert_eq!(facts.gradle_fact().state, ToolState::Missing);
        assert_eq!(facts.platform_tools_fact().state, ToolState::Installed);
        assert_eq!(facts.emulator_fact().state, ToolState::Installed);
    }

    #[test]
    fn adb_presence_is_not_adb_health() {
        let mut facts = fake_host();
        facts.adb_responds = Some(false);
        assert_eq!(
            facts.platform_tools_fact().state,
            ToolState::Misconfigured,
            "an adb that did not answer is not a healthy platform-tools"
        );
        facts.adb_responds = Some(true);
        assert_eq!(facts.platform_tools_fact().state, ToolState::Installed);
        // Not probed: presence is the only observation a probe that cannot run
        // adb can honestly report.
        facts.adb_responds = None;
        assert_eq!(facts.platform_tools_fact().state, ToolState::Installed);
    }

    #[test]
    fn a_configured_sdk_root_that_is_not_a_directory_is_inaccessible() {
        let mut facts = fake_host();
        facts.sdk_root = Some(PathBuf::from(r"Z:\\not\\here"));
        let sdk = facts.sdk_fact();
        assert_eq!(sdk.state, ToolState::Inaccessible);
        assert_eq!(capability_of(&sdk), CapabilityState::UserRequired);
    }

    #[test]
    fn a_disabled_long_path_policy_is_a_user_required_capability() {
        let record = PreflightService::record(fake_host(), "env-1", &["x86_64"]);
        assert_eq!(
            record.capability(TOOL_LONG_PATHS),
            Some(CapabilityState::UserRequired)
        );
        assert!(
            record
                .required_user_actions
                .iter()
                .any(|action| action.contains("long-path")),
            "{:?}",
            record.required_user_actions
        );
        let enabled = PreflightService::record(
            HostObservations {
                long_paths: LongPathState::Enabled,
                ..fake_host()
            },
            "env-1",
            &["x86_64"],
        );
        assert_eq!(
            enabled.capability(TOOL_LONG_PATHS),
            Some(CapabilityState::Available)
        );
        assert_ne!(
            record.environment_fingerprint, enabled.environment_fingerprint,
            "the path-length probe is part of the environment fingerprint"
        );
    }

    #[test]
    fn the_record_names_the_windows_host_and_the_android_target() {
        let record = PreflightService::record(fake_host(), "env-1", &["x86_64"]);
        assert_eq!(record.validate(), Ok(()));
        assert_eq!(record.host_platform, "windows");
        assert_eq!(record.host_architecture, "X64");
        assert_eq!(record.target_platform, "android");
        assert_eq!(record.target_architecture, vec!["x86_64".to_string()]);
        assert!(!record.environment_fingerprint.is_empty());
    }

    #[test]
    fn a_present_emulator_is_repairable_not_available() {
        // No boot was observed, so the capability cannot be AVAILABLE (BS §79.4).
        let record = PreflightService::record(fake_host(), "env-1", &["x86_64"]);
        assert_eq!(
            record.capability(TOOL_ANDROID_EMULATOR),
            Some(CapabilityState::Repairable)
        );
        assert_eq!(
            record.runtime_validation_available,
            CapabilityState::Repairable
        );
    }

    #[test]
    fn a_missing_platform_tools_does_not_make_runtime_validation_unavailable() {
        // adb presence is not target-runtime validation, so its absence cannot
        // be the classification either: runtime validation is classified from
        // the emulator observation (BS §79.16).
        let record = PreflightService::record(
            HostObservations {
                adb: None,
                ..fake_host()
            },
            "env-1",
            &["x86_64"],
        );
        assert_eq!(
            record.runtime_validation_available,
            CapabilityState::Repairable
        );
        assert_ne!(
            record.runtime_validation_available,
            CapabilityState::Available
        );
    }

    #[test]
    fn host_tools_never_raise_runtime_validation_to_available() {
        // Every SDK tool present, an emulator binary, and an AVD: still no boot
        // and no delivered frame was observed, so runtime validation is
        // `REPAIRABLE`, never `AVAILABLE`.
        let record = PreflightService::record(fake_host(), "env-1", &["x86_64"]);
        assert_eq!(
            record.capability(TOOL_PLATFORM_TOOLS),
            Some(CapabilityState::Available)
        );
        assert_eq!(
            record.capability(TOOL_ANDROID_EMULATOR),
            Some(CapabilityState::Repairable)
        );
        assert_eq!(
            record.runtime_validation_available,
            CapabilityState::Repairable
        );
    }

    #[test]
    fn the_gradle_wrapper_is_the_build_path_when_the_global_gradle_is_missing() {
        let no_gradle = HostObservations {
            path_gradle: None,
            // A JDK that is installed and an SDK root that exists, so Gradle is
            // the only variable under test.
            java_home_version: Some("21.0.5".to_string()),
            path_java_version: Some("21.0.5".to_string()),
            sdk_root: Some(std::env::temp_dir()),
            ..fake_host()
        };
        // Observed wrapper: the build path exists, so the toolchain is usable.
        let with_wrapper = PreflightService::record_with_gradle_wrapper(
            no_gradle.clone(),
            "env-1",
            &["x86_64"],
            Some(true),
        );
        assert_eq!(
            with_wrapper.cross_compilation_available,
            CapabilityState::Repairable
        );
        // Not observed: the wrapper is the normal path, so absence of a global
        // Gradle alone must not drive cross-compilation to `UNAVAILABLE`.
        let unobserved = PreflightService::record(no_gradle.clone(), "env-1", &["x86_64"]);
        assert_eq!(
            unobserved.cross_compilation_available,
            CapabilityState::Repairable
        );
        // Observed absent: then there is no build path at all.
        let without_wrapper = PreflightService::record_with_gradle_wrapper(
            no_gradle,
            "env-1",
            &["x86_64"],
            Some(false),
        );
        assert_eq!(
            without_wrapper.cross_compilation_available,
            CapabilityState::Unavailable
        );
    }

    /// A probe with fixed observations and a fixed wrapper answer that
    /// remembers the project path it was asked about.
    struct FakeProbe {
        observations: HostObservations,
        wrapper: Option<bool>,
        seen: std::cell::RefCell<Option<PathBuf>>,
    }

    impl HostProbe for FakeProbe {
        fn observe(&self) -> HostObservations {
            self.observations.clone()
        }

        fn observe_gradle_wrapper(&self, project_root: &Path) -> Option<bool> {
            *self.seen.borrow_mut() = Some(project_root.to_path_buf());
            self.wrapper
        }
    }

    /// The observations where Gradle is the only variable: no global Gradle, a
    /// JDK that is installed, and an SDK root that exists.
    fn no_global_gradle() -> HostObservations {
        HostObservations {
            path_gradle: None,
            java_home_version: Some("21.0.5".to_string()),
            path_java_version: Some("21.0.5".to_string()),
            sdk_root: Some(std::env::temp_dir()),
            ..fake_host()
        }
    }

    #[test]
    fn a_caller_that_knows_the_project_path_records_its_gradle_wrapper() {
        let project = PathBuf::from(r"C:\work\app");
        let with_wrapper = FakeProbe {
            observations: no_global_gradle(),
            wrapper: Some(true),
            seen: std::cell::RefCell::new(None),
        };
        let record =
            PreflightService::gather_for_project(&with_wrapper, &project, "env-1", &["x86_64"]);
        assert_eq!(
            with_wrapper.seen.borrow().as_deref(),
            Some(project.as_path()),
            "the probe is asked about the caller's project"
        );
        assert_eq!(
            record.cross_compilation_available,
            CapabilityState::Repairable,
            "the wrapper is the build path"
        );

        let without_wrapper = FakeProbe {
            observations: no_global_gradle(),
            wrapper: Some(false),
            seen: std::cell::RefCell::new(None),
        };
        let record =
            PreflightService::gather_for_project(&without_wrapper, &project, "env-1", &["x86_64"]);
        assert_eq!(
            record.cross_compilation_available,
            CapabilityState::Unavailable,
            "no global Gradle and no wrapper leaves no build path"
        );
    }

    #[test]
    fn the_system_host_observes_a_projects_gradle_wrapper() {
        let root = std::env::temp_dir().join(format!("nirman-wrapper-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("the fixture directory is creatable");
        assert_eq!(SystemHost.observe_gradle_wrapper(&root), Some(false));
        std::fs::write(root.join("gradlew.bat"), b"@echo off").expect("the wrapper is writable");
        assert_eq!(SystemHost.observe_gradle_wrapper(&root), Some(true));
        assert_eq!(
            SystemHost.observe_gradle_wrapper(&root.join("not-a-project")),
            None,
            "an unknown project path is not observed as absent"
        );
        std::fs::remove_dir_all(&root).expect("the fixture is removable");
    }

    #[test]
    fn a_probe_that_cannot_look_does_not_claim_the_wrapper_is_absent() {
        // The default observation is `None`: unknown, so a missing global Gradle
        // stays `REPAIRABLE` rather than becoming `UNAVAILABLE`.
        struct BlindProbe;
        impl HostProbe for BlindProbe {
            fn observe(&self) -> HostObservations {
                no_global_gradle()
            }
        }
        let record = PreflightService::gather_for_project(
            &BlindProbe,
            Path::new(r"C:\work\app"),
            "env-1",
            &["x86_64"],
        );
        assert_eq!(
            record.cross_compilation_available,
            CapabilityState::Repairable
        );
    }

    #[test]
    fn a_misconfigured_jdk_becomes_a_required_user_action() {
        let record = PreflightService::record(fake_host(), "env-1", &["x86_64"]);
        assert!(
            record
                .required_user_actions
                .iter()
                .any(|action| action.contains("JAVA_HOME")),
            "{:?}",
            record.required_user_actions
        );
    }

    #[test]
    fn the_planner_admits_what_is_available_and_blocks_what_is_not() {
        let record = PreflightService::record(fake_host(), "env-1", &["x86_64"]);
        let planner = EnvironmentCapabilityPlanner::new([
            CapabilityId::AndroidBuildToolchain,
            CapabilityId::AndroidEmulatorExecution,
            CapabilityId::DesignImport,
        ]);
        let decisions = planner.classify(&record);
        assert_eq!(decisions.len(), 3);
        // The SDK root of the fixture does not exist, so it is USER_REQUIRED;
        // the emulator and platform tools are repairable and available.
        assert!(
            planner
                .admitted(&record)
                .contains(&CapabilityId::AndroidEmulatorExecution)
        );
        // No design source is observed, so the id is never admitted.
        let blocked = planner.blocked(&record);
        assert!(
            blocked
                .iter()
                .any(|decision| decision.capability == CapabilityId::DesignImport)
        );
        assert_eq!(
            blocked
                .iter()
                .find(|decision| decision.capability == CapabilityId::DesignImport)
                .map(|decision| decision.state),
            Some(CapabilityState::Unavailable)
        );
    }

    #[test]
    fn the_planner_classifies_canonical_capability_ids_from_their_own_evidence() {
        // A real JDK, SDK, Gradle, platform-tools, and cmdline-tools observation
        // must not leave ANDROID_BUILD_TOOLCHAIN UNAVAILABLE.
        let mut record = PreflightService::record(fake_host(), "env-1", &["x86_64"]);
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
        let planner = EnvironmentCapabilityPlanner::new([CapabilityId::AndroidBuildToolchain]);
        assert_eq!(
            planner.classify(&record)[0].state,
            CapabilityState::Available
        );
        // One missing prerequisite lowers it to REPAIRABLE, never silently to a pass.
        record
            .capability_results
            .insert(TOOL_CMDLINE_TOOLS.to_string(), CapabilityState::Repairable);
        assert_eq!(
            planner.classify(&record)[0].state,
            CapabilityState::Repairable
        );
        record
            .capability_results
            .insert(TOOL_JAVA.to_string(), CapabilityState::UserRequired);
        assert_eq!(
            planner.classify(&record)[0].state,
            CapabilityState::UserRequired
        );
    }

    #[test]
    fn the_planner_holds_no_authority_and_cannot_raise_a_classification() {
        // The planner only reads the observed record: a capability the record
        // blocks stays blocked.
        let mut record = PreflightService::record(fake_host(), "env-1", &["x86_64"]);
        record
            .capability_results
            .insert(TOOL_JAVA.to_string(), CapabilityState::UserRequired);
        let planner = EnvironmentCapabilityPlanner::new([CapabilityId::AndroidBuildToolchain]);
        assert_eq!(planner.blocked(&record).len(), 1);
        assert_eq!(planner.admitted(&record), Vec::<CapabilityId>::new());
    }

    #[test]
    fn the_system_host_observes_this_machine_without_panicking() {
        let observations = SystemHost.observe();
        let record = PreflightService::record(observations, "env-self", &["x86_64"]);
        assert_eq!(record.validate(), Ok(()));
        assert!(!record.environment_fingerprint.is_empty());
        assert!(!record.shell.is_empty());
    }

    /// A probe that implements only the required method: the new observations
    /// default to "not observed" and it still compiles.
    struct MinimalProbe;

    impl HostProbe for MinimalProbe {
        fn observe(&self) -> HostObservations {
            fake_host()
        }
    }

    #[test]
    fn an_unobserved_hypervisor_keeps_the_emulator_repairable() {
        assert_eq!(MinimalProbe.observe_hypervisor(), None);
        assert_eq!(MinimalProbe.observe_native_tools(), None);

        let record = PreflightService::record(MinimalProbe.observe(), "env-1", &["x86_64"]);
        assert_eq!(
            record.capability(TOOL_ANDROID_EMULATOR),
            Some(CapabilityState::Repairable)
        );
        assert_eq!(
            record.runtime_validation_available,
            CapabilityState::Repairable
        );
        assert!(record.native_dependencies.is_empty());
        assert!(
            !record
                .required_user_actions
                .iter()
                .any(|action| action.contains("UEFI") || action.contains("hypervisor")),
            "{:?}",
            record.required_user_actions
        );
    }

    #[test]
    fn a_disabled_firmware_virtualization_is_user_required() {
        let observation = HypervisorObservation {
            firmware_virtualization_enabled: Some(false),
            ..HypervisorObservation::default()
        };
        assert_eq!(observation.capability(), CapabilityState::UserRequired);
        let record = PreflightService::record(
            HostObservations {
                hypervisor: Some(observation),
                ..fake_host()
            },
            "env-1",
            &["x86_64"],
        );
        assert_eq!(
            record.capability(TOOL_ANDROID_EMULATOR),
            Some(CapabilityState::UserRequired)
        );
        assert_eq!(
            record.runtime_validation_available,
            CapabilityState::UserRequired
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
    fn a_conflicting_hypervisor_consumer_is_named_in_the_action() {
        let observation = HypervisorObservation {
            hypervisor_platform_present: Some(true),
            conflicting_consumers: vec!["Hyper-V".to_string()],
            ..HypervisorObservation::default()
        };
        assert_eq!(observation.capability(), CapabilityState::UserRequired);
        let actions = observation.user_actions();
        assert_eq!(actions.len(), 1);
        assert!(actions[0].contains("Hyper-V"), "{}", actions[0]);
        let record = PreflightService::record(
            HostObservations {
                hypervisor: Some(observation),
                ..fake_host()
            },
            "env-1",
            &["x86_64"],
        );
        assert_eq!(
            record.capability(TOOL_ANDROID_EMULATOR),
            Some(CapabilityState::UserRequired)
        );
    }

    #[test]
    fn an_absent_hypervisor_platform_is_user_required() {
        let observation = HypervisorObservation {
            hypervisor_platform_present: Some(false),
            ..HypervisorObservation::default()
        };
        assert_eq!(observation.capability(), CapabilityState::UserRequired);
        assert!(
            observation.user_actions()[0].contains("Windows hypervisor platform"),
            "{:?}",
            observation.user_actions()
        );
    }

    #[test]
    fn a_present_hypervisor_still_never_makes_runtime_available() {
        let observation = HypervisorObservation {
            firmware_virtualization_enabled: Some(true),
            hypervisor_platform_present: Some(true),
            conflicting_consumers: Vec::new(),
        };
        assert_eq!(observation.capability(), CapabilityState::Repairable);
        assert!(observation.user_actions().is_empty());
        let record = PreflightService::record(
            HostObservations {
                hypervisor: Some(observation),
                ..fake_host()
            },
            "env-1",
            &["x86_64"],
        );
        assert_eq!(
            record.runtime_validation_available,
            CapabilityState::Repairable,
            "a hypervisor present is not a booted emulator, let alone a delivered frame"
        );
    }

    #[test]
    fn the_hypervisor_observation_is_part_of_the_fingerprint() {
        let unobserved = PreflightService::record(fake_host(), "env-1", &["x86_64"]);
        let observed = PreflightService::record(
            HostObservations {
                hypervisor: Some(HypervisorObservation {
                    hypervisor_platform_present: Some(true),
                    ..HypervisorObservation::default()
                }),
                ..fake_host()
            },
            "env-1",
            &["x86_64"],
        );
        assert_ne!(
            unobserved.environment_fingerprint,
            observed.environment_fingerprint
        );
    }

    #[test]
    fn native_tools_are_recorded_only_when_observed() {
        // Not observed: no fact is invented.
        let unobserved = PreflightService::record(fake_host(), "env-1", &["x86_64"]);
        assert!(unobserved.native_dependencies.is_empty());

        // Observed present.
        let present = PreflightService::record(
            HostObservations {
                native_tools: Some(NativeToolObservations {
                    ndk: Some(PathBuf::from(r"C:\SDK\ndk\27.0.0")),
                    cmake: Some(PathBuf::from(r"C:\SDK\cmake\3.22.1\bin\cmake.exe")),
                }),
                ..fake_host()
            },
            "env-1",
            &["x86_64"],
        );
        assert_eq!(present.native_dependencies.len(), 2);
        assert!(
            present
                .native_dependencies
                .iter()
                .all(|fact| fact.state == ToolState::Installed)
        );
        let ndk = present
            .native_dependencies
            .iter()
            .find(|fact| fact.tool == TOOL_NDK)
            .expect("the ndk is recorded");
        assert_eq!(ndk.path.as_deref(), Some(r"C:\SDK\ndk\27.0.0"));

        // Observed absent: a missing fact, not silence.
        let absent = PreflightService::record(
            HostObservations {
                native_tools: Some(NativeToolObservations::default()),
                ..fake_host()
            },
            "env-1",
            &["x86_64"],
        );
        assert_eq!(absent.native_dependencies.len(), 2);
        assert!(
            absent
                .native_dependencies
                .iter()
                .all(|fact| fact.state == ToolState::Missing)
        );
        assert_ne!(
            unobserved.environment_fingerprint,
            absent.environment_fingerprint
        );
    }

    #[test]
    fn the_accel_check_text_is_classified_only_from_what_it_states() {
        let usable = classify_accel_check_text("WHPX(10.0.19045) is installed and usable.");
        assert_eq!(usable.hypervisor_platform_present, Some(true));
        assert_eq!(usable.firmware_virtualization_enabled, Some(true));
        assert!(usable.conflicting_consumers.is_empty());

        let firmware = classify_accel_check_text("VT-x is disabled in the BIOS.");
        assert_eq!(firmware.firmware_virtualization_enabled, Some(false));

        let missing = classify_accel_check_text("HAXM is not installed.");
        assert_eq!(missing.hypervisor_platform_present, Some(false));
        assert!(
            missing.conflicting_consumers.is_empty(),
            "a missing accelerator is not a conflicting consumer"
        );

        let conflict =
            classify_accel_check_text("Hyper-V is enabled; please disable Hyper-V to use HAXM");
        assert!(
            conflict
                .conflicting_consumers
                .contains(&"Hyper-V".to_string()),
            "{conflict:?}"
        );

        // Nothing stated: nothing observed.
        assert_eq!(
            classify_accel_check_text(""),
            HypervisorObservation::default()
        );

        // A named platform that is merely enabled is present, not absent: only
        // an explicit absence statement may lower the condition.
        let enabled = classify_accel_check_text("Hyper-V is enabled.");
        assert_eq!(enabled.hypervisor_platform_present, None);
        assert!(enabled.conflicting_consumers.is_empty(), "{enabled:?}");
    }

    #[test]
    fn the_target_architecture_is_part_of_the_environment_fingerprint() {
        let x86 = PreflightService::record(fake_host(), "env-1", &["x86_64"]);
        let arm = PreflightService::record(fake_host(), "env-1", &["arm64-v8a"]);
        assert_ne!(
            x86.environment_fingerprint, arm.environment_fingerprint,
            "evidence taken against one target ABI must not survive a change of ABI"
        );
        // The same target is stable.
        assert_eq!(
            x86.environment_fingerprint,
            PreflightService::record(fake_host(), "env-1", &["x86_64"]).environment_fingerprint
        );
    }

    #[test]
    fn a_java_executable_that_reports_no_version_is_not_reported_missing() {
        let mut facts = fake_host();
        facts.java_home = None;
        facts.java_home_version = None;
        facts.path_java_version = None;
        let java = facts.java_fact();
        assert_eq!(java.state, ToolState::Misconfigured, "{java:?}");
        let detail = java.detail.unwrap_or_default();
        assert!(
            detail.contains("did not report a version"),
            "the detail states what was observed: {detail}"
        );
        assert!(
            !detail.contains("no java was found"),
            "a present executable is never reported absent: {detail}"
        );
    }

    #[test]
    fn an_observed_native_tool_is_classified_in_the_record() {
        let record = PreflightService::record(
            HostObservations {
                native_tools: Some(NativeToolObservations {
                    ndk: Some(PathBuf::from(r"C:\SDK\ndk\27.0.0")),
                    cmake: None,
                }),
                ..fake_host()
            },
            "env-1",
            &["x86_64"],
        );
        assert_eq!(
            record.capability(TOOL_NDK),
            Some(CapabilityState::Available)
        );
        assert_eq!(
            record.capability(TOOL_CMAKE),
            Some(CapabilityState::Repairable),
            "an absent tool is repairable through provisioning, not unclassified"
        );
    }
}
