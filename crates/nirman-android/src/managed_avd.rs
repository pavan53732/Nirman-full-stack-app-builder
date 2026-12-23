//! Local AVD lifecycle for `ToolchainProvisioner` (technical architecture
//! §49.4): create a managed AVD with `avdmanager`, cold-boot it headless,
//! wait for `sys.boot_completed`, save a snapshot, and release it.
//!
//! Every operation is an observation of the real SDK tools. A missing tool,
//! failed command, or boot timeout is a typed error, never a silent skip.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::toolchain::{CMDLINE_TOOLS_PATH, PLATFORM_TOOLS_PATH, ProvisionedToolchain};

/// The fixed managed AVD profile of technical architecture §49.4.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvdProfile {
    /// AVD name under the AVD home.
    pub avd_name: String,
    /// Device profile passed to `avdmanager -d`.
    pub device: String,
    /// Android API token, for example `android-35`.
    pub api: String,
    /// System-image tag, for example `google_apis`.
    pub tag: String,
    /// System-image ABI, for example `x86_64`.
    pub abi: String,
}

impl AvdProfile {
    /// The fixed Nirman profile: phone, 1080x2400, 420 dpi, 4 GB RAM.
    pub fn managed(api: impl Into<String>, tag: impl Into<String>, abi: impl Into<String>) -> Self {
        Self {
            avd_name: "nirman-phone".to_string(),
            device: "pixel_6".to_string(),
            api: api.into(),
            tag: tag.into(),
            abi: abi.into(),
        }
    }

    /// The system-image package id `avdmanager -k` expects.
    pub fn system_image_id(&self) -> String {
        format!("system-images;{};{};{}", self.api, self.tag, self.abi)
    }
}

/// Whether the AVD already existed before provisioning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AvdPresence {
    /// The AVD was already present and was not recreated.
    Existing,
    /// `avdmanager` created the AVD.
    Created,
}

/// A typed failure of the AVD lifecycle.
#[derive(Debug)]
pub enum AvdError {
    /// A required SDK tool is absent at its canonical path.
    MissingTool {
        /// The tool name.
        tool: &'static str,
        /// The path that was checked.
        path: PathBuf,
    },
    /// A tool command failed.
    CommandFailed {
        /// The tool that failed.
        tool: &'static str,
        /// Its exit status as text.
        status: String,
        /// Captured stderr, trimmed.
        stderr: String,
    },
    /// `avdmanager` completed without producing the `.ini` file.
    AvdMissingAfterCreate(PathBuf),
    /// The emulator did not report an online device before the deadline.
    BootTimeout {
        /// How long it waited.
        waited_seconds: u64,
        /// The last adb device list observed.
        devices: String,
    },
    /// The emulator process exited before becoming ready.
    EmulatorExited {
        /// Its exit status as text.
        status: String,
    },
    /// `sys.boot_completed` never became `1`.
    BootCompletedTimeout {
        /// The serial that was polled.
        serial: String,
    },
    /// A snapshot save failed.
    SnapshotFailed(String),
    /// An operating-system error from a command or process.
    Io(String),
}

impl AvdError {
    /// A stable code for logs and typed errors.
    pub fn code(&self) -> &'static str {
        match self {
            Self::MissingTool { .. } => "AVD_TOOL_MISSING",
            Self::CommandFailed { .. } => "AVD_COMMAND_FAILED",
            Self::AvdMissingAfterCreate(_) => "AVD_CREATE_UNVERIFIED",
            Self::BootTimeout { .. } => "AVD_BOOT_TIMEOUT",
            Self::EmulatorExited { .. } => "AVD_EMULATOR_EXITED",
            Self::BootCompletedTimeout { .. } => "AVD_BOOT_COMPLETED_TIMEOUT",
            Self::SnapshotFailed(_) => "AVD_SNAPSHOT_FAILED",
            Self::Io(_) => "AVD_IO_ERROR",
        }
    }
}

impl std::fmt::Display for AvdError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingTool { tool, path } => {
                write!(formatter, "{tool} was not found at {}", path.display())
            }
            Self::CommandFailed {
                tool,
                status,
                stderr,
            } => write!(formatter, "{tool} failed ({status}): {stderr}"),
            Self::AvdMissingAfterCreate(path) => {
                write!(
                    formatter,
                    "avdmanager completed but {} was not written",
                    path.display()
                )
            }
            Self::BootTimeout {
                waited_seconds,
                devices,
            } => write!(
                formatter,
                "the emulator did not appear online within {waited_seconds}s; adb reported: {devices}"
            ),
            Self::EmulatorExited { status } => {
                write!(
                    formatter,
                    "the emulator exited before becoming ready ({status})"
                )
            }
            Self::BootCompletedTimeout { serial } => {
                write!(formatter, "{serial} did not report sys.boot_completed=1")
            }
            Self::SnapshotFailed(detail) => write!(formatter, "snapshot save failed: {detail}"),
            Self::Io(detail) => write!(formatter, "AVD operation failed: {detail}"),
        }
    }
}

impl std::error::Error for AvdError {}

/// A managed local AVD driven through the SDK's own tools.
#[derive(Debug)]
pub struct ManagedAvd {
    profile: AvdProfile,
    avd_home: PathBuf,
    adb: PathBuf,
    avdmanager: Option<PathBuf>,
    emulator: PathBuf,
    child: Option<Child>,
    serial: Option<String>,
}

impl ManagedAvd {
    /// Build a lifecycle handle from an observation of the canonical §49.4
    /// layout. The JDK and build tools are not needed here.
    pub fn from_toolchain(
        toolchain: &ProvisionedToolchain,
        profile: AvdProfile,
    ) -> Result<Self, AvdError> {
        let sdk_root = toolchain.sdk_root.clone().ok_or(AvdError::Io(
            "the provisioned toolchain has no Android SDK root".to_string(),
        ))?;
        let avd_home = toolchain.root.join("avd");
        Self::from_sdk(&sdk_root, &avd_home, profile)
    }

    /// Build a lifecycle handle from a real SDK root and AVD home. This is the
    /// host discovery path for an SDK the user already installed.
    pub fn from_sdk(
        sdk_root: &Path,
        avd_home: &Path,
        profile: AvdProfile,
    ) -> Result<Self, AvdError> {
        let tools = sdk_root.join(CMDLINE_TOOLS_PATH).join("bin");
        let avdmanager = first_file(&[tools.join("avdmanager.bat"), tools.join("avdmanager.exe")]);
        let adb = first_file(&[
            sdk_root.join(PLATFORM_TOOLS_PATH).join("adb.exe"),
            sdk_root.join(PLATFORM_TOOLS_PATH).join("adb"),
        ])
        .ok_or_else(|| AvdError::MissingTool {
            tool: "adb",
            path: sdk_root.join(PLATFORM_TOOLS_PATH).join("adb.exe"),
        })?;
        let emulator = first_file(&[
            sdk_root.join("emulator").join("emulator.exe"),
            sdk_root.join("emulator").join("emulator"),
        ])
        .ok_or_else(|| AvdError::MissingTool {
            tool: "emulator",
            path: sdk_root.join("emulator").join("emulator.exe"),
        })?;
        Ok(Self {
            profile,
            avd_home: avd_home.to_path_buf(),
            adb,
            avdmanager,
            emulator,
            child: None,
            serial: None,
        })
    }

    /// The AVD name this handle manages.
    pub fn avd_name(&self) -> &str {
        &self.profile.avd_name
    }

    /// The serial of the booted emulator, when one is running.
    pub fn serial(&self) -> Option<&str> {
        self.serial.as_deref()
    }

    /// Ensure the AVD exists. An existing AVD is left untouched.
    pub fn ensure_avd(&self) -> Result<AvdPresence, AvdError> {
        let ini = self.avd_home.join(format!("{}.ini", self.profile.avd_name));
        if ini.is_file() {
            return Ok(AvdPresence::Existing);
        }
        let avdmanager = self.avdmanager.as_ref().ok_or(AvdError::MissingTool {
            tool: "avdmanager",
            path: self
                .avd_home
                .parent()
                .unwrap_or(&self.avd_home)
                .join("cmdline-tools")
                .join("latest")
                .join("bin")
                .join("avdmanager.bat"),
        })?;
        std::fs::create_dir_all(&self.avd_home).map_err(io_error)?;
        let image = self.profile.system_image_id();
        let output = self.run(
            "avdmanager",
            avdmanager,
            &[
                "create",
                "avd",
                "-n",
                &self.profile.avd_name,
                "-k",
                &image,
                "-d",
                &self.profile.device,
                "--force",
            ],
            Duration::from_secs(120),
        )?;
        if !output.status.success() {
            return Err(AvdError::CommandFailed {
                tool: "avdmanager",
                status: status_text(&output.status),
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
            });
        }
        if !ini.is_file() {
            return Err(AvdError::AvdMissingAfterCreate(ini));
        }
        Ok(AvdPresence::Created)
    }

    /// Cold-boot the AVD headless and wait until `sys.boot_completed` is `1`.
    pub fn boot(&mut self, timeout: Duration) -> Result<&str, AvdError> {
        if self.child.is_some() {
            return Err(AvdError::Io(
                "this handle already owns a running emulator".to_string(),
            ));
        }
        let before = self.raw_devices().unwrap_or_default();
        let child = Command::new(&self.emulator)
            .arg("-avd")
            .arg(&self.profile.avd_name)
            .args([
                "-no-window",
                "-no-audio",
                "-no-boot-anim",
                "-no-snapshot-save",
                "-gpu",
                "swiftshader_indirect",
            ])
            .env("ANDROID_AVD_HOME", &self.avd_home)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(io_error)?;
        self.child = Some(child);
        let started = Instant::now();
        let serial = loop {
            if let Some(child) = self.child.as_mut() {
                if let Some(status) = child.try_wait().map_err(io_error)? {
                    self.child = None;
                    return Err(AvdError::EmulatorExited {
                        status: status_text(&status),
                    });
                }
            }
            let devices = self.raw_devices().unwrap_or_default();
            if let Some(serial) = new_online_serial(&before, &devices) {
                break serial;
            }
            if started.elapsed() >= timeout {
                self.stop_child();
                return Err(AvdError::BootTimeout {
                    waited_seconds: started.elapsed().as_secs(),
                    devices,
                });
            }
            std::thread::sleep(Duration::from_secs(2));
        };
        self.serial = Some(serial.clone());
        let boot_deadline = Instant::now() + Duration::from_secs(120);
        loop {
            let completed = self
                .adb_shell(&serial, &["getprop", "sys.boot_completed"])
                .map(|output| output.trim() == "1")
                .unwrap_or(false);
            if completed {
                return Ok(self.serial.as_deref().expect("serial is set"));
            }
            if Instant::now() >= boot_deadline {
                self.stop_child();
                return Err(AvdError::BootCompletedTimeout { serial });
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    /// The serials `adb devices` reports as online.
    pub fn online_devices(&self) -> Result<Vec<String>, AvdError> {
        Ok(self
            .raw_devices()?
            .lines()
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let serial = parts.next()?;
                (parts.next() == Some("device")).then(|| serial.to_string())
            })
            .collect())
    }

    /// Save a quick-boot snapshot.
    pub fn save_snapshot(&mut self, name: &str) -> Result<(), AvdError> {
        let serial = self
            .serial
            .clone()
            .ok_or_else(|| AvdError::SnapshotFailed("no running emulator serial".to_string()))?;
        let output = self.run(
            "adb",
            &self.adb,
            &["-s", &serial, "emu", "avd", "snapshot", "save", name],
            Duration::from_secs(120),
        )?;
        if !output.status.success() {
            return Err(AvdError::SnapshotFailed(format!(
                "adb emu avd snapshot save failed ({}): {}",
                status_text(&output.status),
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        Ok(())
    }

    /// Stop the emulator and wait for its process to exit.
    pub fn release(&mut self) -> Result<(), AvdError> {
        if let Some(serial) = self.serial.clone() {
            let _ = self.run(
                "adb",
                &self.adb,
                &["-s", &serial, "emu", "kill"],
                Duration::from_secs(30),
            );
        }
        self.stop_child();
        self.serial = None;
        Ok(())
    }

    fn adb_shell(&self, serial: &str, args: &[&str]) -> Result<String, AvdError> {
        let mut full = vec!["-s", serial, "shell"];
        full.extend_from_slice(args);
        let output = self.run("adb", &self.adb, &full, Duration::from_secs(30))?;
        if !output.status.success() {
            return Err(AvdError::CommandFailed {
                tool: "adb",
                status: status_text(&output.status),
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    fn raw_devices(&self) -> Result<String, AvdError> {
        let output = self.run("adb", &self.adb, &["devices"], Duration::from_secs(30))?;
        if !output.status.success() {
            return Err(AvdError::CommandFailed {
                tool: "adb",
                status: status_text(&output.status),
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    fn run(
        &self,
        _tool: &'static str,
        program: &Path,
        args: &[&str],
        timeout: Duration,
    ) -> Result<std::process::Output, AvdError> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(io_error)?;
        let started = Instant::now();
        loop {
            if child.try_wait().map_err(io_error)?.is_some() {
                return child.wait_with_output().map_err(io_error);
            }
            if started.elapsed() >= timeout {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AvdError::Io(format!(
                    "{} timed out after {}s",
                    program.display(),
                    timeout.as_secs()
                )));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn stop_child(&mut self) {
        if let Some(mut child) = self.child.take() {
            let deadline = Instant::now() + Duration::from_secs(15);
            while Instant::now() < deadline {
                if child.try_wait().ok().flatten().is_some() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ManagedAvd {
    fn drop(&mut self) {
        if let Some(serial) = self.serial.take() {
            let _ = self.run(
                "adb",
                &self.adb,
                &["-s", &serial, "emu", "kill"],
                Duration::from_secs(15),
            );
        }
        self.stop_child();
    }
}

fn first_file(paths: &[PathBuf]) -> Option<PathBuf> {
    paths.iter().find(|path| path.is_file()).cloned()
}

fn new_online_serial(before: &str, after: &str) -> Option<String> {
    let previous: Vec<&str> = before
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let serial = parts.next()?;
            (parts.next() == Some("device")).then_some(serial)
        })
        .collect();
    after
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let serial = parts.next()?;
            (parts.next() == Some("device") && !previous.contains(&serial))
                .then(|| serial.to_string())
        })
        .next()
}

fn status_text(status: &std::process::ExitStatus) -> String {
    status
        .code()
        .map_or_else(|| "terminated".to_string(), |code| format!("exit {code}"))
}

fn io_error(error: io::Error) -> AvdError {
    AvdError::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_managed_profile_uses_the_fixed_baseline_image() {
        let profile = AvdProfile::managed("android-35", "google_apis", "x86_64");
        assert_eq!(profile.avd_name, "nirman-phone");
        assert_eq!(
            profile.system_image_id(),
            "system-images;android-35;google_apis;x86_64"
        );
    }

    #[test]
    fn a_new_online_serial_is_chosen_not_an_existing_one() {
        let before = "List of devices attached\nemulator-5554\tdevice\n";
        let after = "List of devices attached\nemulator-5554\tdevice\nemulator-5556\tdevice\n";
        assert_eq!(
            new_online_serial(before, after),
            Some("emulator-5556".to_string())
        );
        assert_eq!(new_online_serial(after, after), None);
    }

    #[test]
    fn a_missing_sdk_reports_the_tool_it_checked() {
        let root = std::env::temp_dir().join(format!("nirman-no-sdk-{}", std::process::id()));
        let error = ManagedAvd::from_sdk(
            &root,
            &root.join("avd"),
            AvdProfile::managed("android-35", "google_apis", "x86_64"),
        )
        .expect_err("an empty directory has no tools");
        assert_eq!(error.code(), "AVD_TOOL_MISSING");
    }

    /// Real-host proof: boot the user's existing AVD, observe adb online,
    /// save a snapshot, and release it. Ignored by default because it needs a
    /// booted Android emulator and several minutes.
    #[test]
    #[ignore = "requires a real Android SDK and bootable AVD"]
    fn boot_observe_snapshot_and_release_the_real_avd() {
        let local = std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA");
        let sdk = PathBuf::from(local).join("Android").join("Sdk");
        let home = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .expect("USERPROFILE")
            .join(".android")
            .join("avd");
        let profile = AvdProfile {
            avd_name: "Medium_Phone_API_37.0".to_string(),
            ..AvdProfile::managed("android-37", "google_apis_playstore", "x86_64")
        };
        let mut avd = ManagedAvd::from_sdk(&sdk, &home, profile).expect("SDK tools");
        let presence = avd.ensure_avd().expect("AVD exists");
        assert_eq!(presence, AvdPresence::Existing);
        let serial = avd
            .boot(Duration::from_secs(180))
            .expect("boot")
            .to_string();
        let devices = avd.online_devices().expect("adb devices");
        assert!(
            devices.iter().any(|device| device == &serial),
            "{devices:?}"
        );
        avd.save_snapshot("nirman-ready").expect("snapshot");
        avd.release().expect("release");
        assert!(avd.serial().is_none());
    }
}
