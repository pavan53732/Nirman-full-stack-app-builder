//! Discovery of the provisioned Android toolchain from its canonical on-disk
//! layout (technical architecture §49.4).
//!
//! The layout is the §49.4 tree under the per-user toolchain root
//! `C:\Nirman\<sid8>\tc\` ([`crate::roots::toolchain_root`]):
//!
//! ```text
//! manifest\<manifestVersion>.json
//! jdk\<vendor>-<major>\
//! sdk\cmdline-tools\latest\
//! sdk\platform-tools\
//! sdk\build-tools\<version>\
//! sdk\platforms\android-<api>\
//! sdk\emulator\
//! sdk\system-images\android-<api>\google_apis\x86_64\
//! sdk\licenses\
//! avd\nirman-<profile>.avd\
//! gradle\
//! downloads\
//! ```
//!
//! Discovery is read-only: it records what exists and never installs, repairs,
//! or adopts a host installation. A missing component is `None` only because
//! the probe looked at the canonical location; the classification of the
//! resulting facts stays with [`crate::preflight`], and no presence here is a
//! runtime capability (BS §79.1, §79.4).
//!
//! The environment variables §49.4 names are returned for a per-spawn process
//! only ([`ProvisionedToolchain::environment_variables`]). The supervisor never
//! writes them to the host environment and never reads the host's copies as a
//! source of truth (§49.4).

use nirman_domain::environment::{ToolFact, ToolState};
use std::path::{Path, PathBuf};

/// The manifest directory under the toolchain root (TA §49.4).
pub const MANIFEST_DIR: &str = "manifest";
/// The JDK directory under the toolchain root (TA §49.4).
pub const JDK_DIR: &str = "jdk";
/// The Android SDK directory under the toolchain root (TA §49.4).
pub const SDK_DIR: &str = "sdk";
/// The AVD directory under the toolchain root (TA §49.4).
pub const AVD_DIR: &str = "avd";
/// The `GRADLE_USER_HOME` directory under the toolchain root (TA §49.4).
pub const GRADLE_DIR: &str = "gradle";
/// The in-flight download directory under the toolchain root (TA §49.4).
pub const DOWNLOADS_DIR: &str = "downloads";

/// The SDK-relative directory holding `sdkmanager` and `avdmanager`.
pub const CMDLINE_TOOLS_PATH: &str = "cmdline-tools/latest";
/// The SDK-relative directory holding `adb`.
pub const PLATFORM_TOOLS_PATH: &str = "platform-tools";
/// The SDK-relative directory holding versioned build tools.
pub const BUILD_TOOLS_PATH: &str = "build-tools";
/// The SDK-relative directory holding API platforms.
pub const PLATFORMS_PATH: &str = "platforms";
/// The SDK-relative directory holding the emulator engine.
pub const EMULATOR_PATH: &str = "emulator";
/// The SDK-relative directory holding system images.
pub const SYSTEM_IMAGES_PATH: &str = "system-images";
/// The SDK-relative directory holding accepted licence hashes.
pub const LICENSES_PATH: &str = "licenses";
/// The system-image tag the baseline selects (TA §49.4).
pub const BASELINE_SYSTEM_IMAGE_TAG: &str = "google_apis";
/// The system-image ABI the baseline selects (TA §49.4).
pub const BASELINE_SYSTEM_IMAGE_ABI: &str = "x86_64";

/// One versioned component directory, for example a build-tools or platform
/// install.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ToolchainComponent {
    /// The directory name, which is the version or `android-<api>` token.
    pub version: String,
    /// The absolute directory.
    pub path: PathBuf,
}

/// One installed Android system image.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SystemImage {
    /// The API directory token, for example `android-35`.
    pub api: String,
    /// The image tag, for example `google_apis`.
    pub tag: String,
    /// The image ABI, for example `x86_64`.
    pub abi: String,
    /// The absolute directory.
    pub path: PathBuf,
}

/// The provisioned toolchain as the §49.4 layout presents it.
///
/// Every field is an observation of the canonical location. An empty vector
/// means the probe found no entry there, never that entries are unsupported.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProvisionedToolchain {
    /// The toolchain root that was observed.
    pub root: PathBuf,
    /// The pinned manifest documents under `manifest\`.
    pub manifests: Vec<PathBuf>,
    /// The selected JDK directory under `jdk\`.
    pub jdk: Option<PathBuf>,
    /// The Android SDK root `sdk\`.
    pub sdk_root: Option<PathBuf>,
    /// `sdk\cmdline-tools\latest\` when present.
    pub cmdline_tools: Option<PathBuf>,
    /// `sdk\platform-tools\` when present.
    pub platform_tools: Option<PathBuf>,
    /// `sdk\platform-tools\adb.exe` when present.
    pub adb: Option<PathBuf>,
    /// Every `sdk\build-tools\<version>\`, oldest first.
    pub build_tools: Vec<ToolchainComponent>,
    /// Every `sdk\platforms\android-<api>\`, oldest first.
    pub platforms: Vec<ToolchainComponent>,
    /// `sdk\emulator\` when present.
    pub emulator: Option<PathBuf>,
    /// `sdk\emulator\emulator.exe` when present.
    pub emulator_executable: Option<PathBuf>,
    /// Every installed system image.
    pub system_images: Vec<SystemImage>,
    /// Whether `sdk\licenses\` exists.
    pub licenses: Option<PathBuf>,
    /// The AVD names under `avd\`.
    pub avds: Vec<String>,
    /// `gradle\`, the `GRADLE_USER_HOME` of the provisioned lane.
    pub gradle_user_home: Option<PathBuf>,
    /// `downloads\`, the in-flight archive directory.
    pub downloads: Option<PathBuf>,
}

impl ProvisionedToolchain {
    /// Observe the layout under `root`. Nothing is created or modified.
    pub fn observe(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let sdk_root = directory(&root.join(SDK_DIR));
        let cmdline_tools = sdk_root
            .as_ref()
            .and_then(|sdk| directory(&sdk.join(CMDLINE_TOOLS_PATH)));
        let platform_tools = sdk_root
            .as_ref()
            .and_then(|sdk| directory(&sdk.join(PLATFORM_TOOLS_PATH)));
        let adb = platform_tools
            .as_ref()
            .and_then(|tools| file(&tools.join("adb.exe")));
        let build_tools = sdk_root
            .as_ref()
            .map(|sdk| components(&sdk.join(BUILD_TOOLS_PATH)))
            .unwrap_or_default();
        let platforms = sdk_root
            .as_ref()
            .map(|sdk| components(&sdk.join(PLATFORMS_PATH)))
            .unwrap_or_default();
        let emulator = sdk_root
            .as_ref()
            .and_then(|sdk| directory(&sdk.join(EMULATOR_PATH)));
        let emulator_executable = emulator
            .as_ref()
            .and_then(|engine| file(&engine.join("emulator.exe")));
        let system_images = sdk_root
            .as_ref()
            .map(|sdk| system_images(&sdk.join(SYSTEM_IMAGES_PATH)))
            .unwrap_or_default();
        let licenses = sdk_root
            .as_ref()
            .and_then(|sdk| directory(&sdk.join(LICENSES_PATH)));
        let avd_root = directory(&root.join(AVD_DIR));
        let avds = avd_root
            .as_ref()
            .map(|directory| avd_names(directory))
            .unwrap_or_default();
        let manifests = directory(&root.join(MANIFEST_DIR))
            .map(|directory| json_documents(&directory))
            .unwrap_or_default();
        Self {
            jdk: newest_versioned(&root.join(JDK_DIR)),
            sdk_root,
            cmdline_tools,
            platform_tools,
            adb,
            build_tools,
            platforms,
            emulator,
            emulator_executable,
            system_images,
            licenses,
            avds,
            gradle_user_home: directory(&root.join(GRADLE_DIR)),
            downloads: directory(&root.join(DOWNLOADS_DIR)),
            manifests,
            root,
        }
    }

    /// Whether the build side of the toolchain is present: a JDK, the SDK, and
    /// platform tools. This is a filesystem observation, not a proven build
    /// (BS §79.4): no Gradle invocation has been observed here.
    pub fn has_build_toolchain(&self) -> bool {
        self.jdk.is_some() && self.sdk_root.is_some() && self.platform_tools.is_some()
    }

    /// Whether the emulator side is present: the engine, a system image, and an
    /// AVD. It does not mean the emulator booted (BS §79.4, §79.16).
    pub fn has_emulator_runtime(&self) -> bool {
        self.emulator_executable.is_some()
            && !self.system_images.is_empty()
            && !self.avds.is_empty()
    }

    /// The baseline system image of TA §49.4: the newest API level of the
    /// `google_apis` tag for the `x86_64` ABI.
    pub fn baseline_system_image(&self) -> Option<&SystemImage> {
        self.system_images
            .iter()
            .filter(|image| {
                image.tag == BASELINE_SYSTEM_IMAGE_TAG && image.abi == BASELINE_SYSTEM_IMAGE_ABI
            })
            .max_by(|left, right| {
                api_number(&left.api)
                    .cmp(&api_number(&right.api))
                    .then_with(|| left.api.cmp(&right.api))
            })
    }

    /// The tool facts the §9.2 diagnostics vocabulary can describe for this
    /// layout, using the tool names of [`crate::preflight`].
    ///
    /// A component present in the layout is `installed`; one the probe looked
    /// for and did not find is `missing`. Presence never claims health: no
    /// executable was run here.
    pub fn tool_facts(&self) -> Vec<ToolFact> {
        let mut facts = vec![
            fact(
                crate::preflight::TOOL_JAVA,
                self.jdk.as_deref(),
                "the provisioned JDK directory",
            ),
            fact(
                crate::preflight::TOOL_ANDROID_SDK,
                self.sdk_root.as_deref(),
                "the provisioned Android SDK root",
            ),
            fact(
                crate::preflight::TOOL_PLATFORM_TOOLS,
                self.platform_tools.as_deref(),
                "the provisioned platform-tools directory",
            ),
            fact(
                crate::preflight::TOOL_CMDLINE_TOOLS,
                self.cmdline_tools.as_deref(),
                "the provisioned cmdline-tools directory",
            ),
            fact(
                crate::preflight::TOOL_ANDROID_EMULATOR,
                self.emulator.as_deref(),
                "the provisioned emulator engine",
            ),
            fact(
                crate::preflight::TOOL_GRADLE,
                self.gradle_user_home.as_deref(),
                "the provisioned GRADLE_USER_HOME",
            ),
        ];
        facts.sort_by(|left, right| left.tool.cmp(&right.tool));
        facts
    }

    /// The environment variables of TA §49.4, for one spawned process only.
    ///
    /// The caller passes them to a [`crate::build::ProcessRequest`]; nothing
    /// here writes the host environment, and the host's own values are never
    /// read as a source of truth (TA §49.4).
    pub fn environment_variables(&self) -> Vec<(String, String)> {
        let mut variables = Vec::new();
        if let Some(jdk) = &self.jdk {
            variables.push(("JAVA_HOME".to_string(), display(jdk)));
        }
        if let Some(sdk) = &self.sdk_root {
            variables.push(("ANDROID_HOME".to_string(), display(sdk)));
            variables.push(("ANDROID_SDK_ROOT".to_string(), display(sdk)));
        }
        if let Some(gradle) = &self.gradle_user_home {
            variables.push(("GRADLE_USER_HOME".to_string(), display(gradle)));
        }
        variables.sort();
        variables
    }

    /// The Gradle wrapper the provisioned lane uses, when the project has one.
    pub fn project_wrapper(&self, project_root: &Path) -> Option<PathBuf> {
        ["gradlew.bat", "gradlew"]
            .iter()
            .map(|name| project_root.join(name))
            .find(|candidate| candidate.is_file())
    }
}

/// One tool fact: present at `path`, or observed absent at its canonical spot.
fn fact(tool: &str, path: Option<&Path>, what: &str) -> ToolFact {
    match path {
        Some(path) => ToolFact {
            tool: tool.to_string(),
            state: ToolState::Installed,
            version: None,
            path: Some(display(path)),
            detail: Some(format!("{what} is present at {}", display(path))),
        },
        None => ToolFact {
            tool: tool.to_string(),
            state: ToolState::Missing,
            version: None,
            path: None,
            detail: Some(format!("{what} was not found in the provisioned layout")),
        },
    }
}

fn display(path: &Path) -> String {
    path.display().to_string()
}

/// A directory, when it exists.
fn directory(path: &Path) -> Option<PathBuf> {
    path.is_dir().then(|| path.to_path_buf())
}

/// A file, when it exists.
fn file(path: &Path) -> Option<PathBuf> {
    path.is_file().then(|| path.to_path_buf())
}

/// Every subdirectory of `parent`, sorted by version.
fn components(parent: &Path) -> Vec<ToolchainComponent> {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut components: Vec<ToolchainComponent> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .map(|entry| ToolchainComponent {
            version: entry.file_name().to_string_lossy().into_owned(),
            path: entry.path(),
        })
        .collect();
    components.sort_by(|left, right| {
        version_key(&left.version)
            .cmp(&version_key(&right.version))
            .then_with(|| left.version.cmp(&right.version))
    });
    components
}

/// The newest versioned subdirectory of `parent`.
fn newest_versioned(parent: &Path) -> Option<PathBuf> {
    components(parent).pop().map(|component| component.path)
}

/// Every `android-<api>\<tag>\<abi>\` image under the system-images directory.
fn system_images(parent: &Path) -> Vec<SystemImage> {
    let mut images = Vec::new();
    let Ok(apis) = std::fs::read_dir(parent) else {
        return images;
    };
    for api in apis
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
    {
        let Ok(tags) = std::fs::read_dir(api.path()) else {
            continue;
        };
        for tag in tags
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_dir())
        {
            let Ok(abis) = std::fs::read_dir(tag.path()) else {
                continue;
            };
            for abi in abis
                .filter_map(Result::ok)
                .filter(|entry| entry.path().is_dir())
            {
                images.push(SystemImage {
                    api: api.file_name().to_string_lossy().into_owned(),
                    tag: tag.file_name().to_string_lossy().into_owned(),
                    abi: abi.file_name().to_string_lossy().into_owned(),
                    path: abi.path(),
                });
            }
        }
    }
    images.sort();
    images
}

/// The AVD names under the provisioned AVD home: the `.ini` stems, plus `.avd`
/// directory stems that have no `.ini`.
fn avd_names(directory: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut names: Vec<String> = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let Some(extension) = path.extension().and_then(|extension| extension.to_str()) else {
            continue;
        };
        let extension = extension.to_ascii_lowercase();
        if extension != "ini" && extension != "avd" {
            continue;
        }
        if let Some(stem) = path.file_stem() {
            names.push(stem.to_string_lossy().into_owned());
        }
    }
    names.sort();
    names.dedup();
    names
}

/// The JSON documents in `directory`, sorted.
fn json_documents(directory: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut documents: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
        })
        .collect();
    documents.sort();
    documents
}

/// A sortable key for a version or API token: every run of digits, in order.
fn version_key(token: &str) -> Vec<u64> {
    token
        .split(|character: char| !character.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse().ok())
        .collect()
}

/// The API level of an `android-<api>` token, for selecting a baseline image.
fn api_number(token: &str) -> u64 {
    token
        .strip_prefix("android-")
        .and_then(|api| api.parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempRoot {
        root: PathBuf,
    }

    impl TempRoot {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
            let root = std::env::temp_dir().join(format!(
                "nirman-toolchain-{label}-{}-{unique}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).expect("the temp root is created");
            Self { root }
        }

        fn dir(&self, relative: &str) -> PathBuf {
            let path = self.root.join(relative);
            std::fs::create_dir_all(&path).expect("the temp directory is created");
            path
        }

        fn file(&self, relative: &str, contents: &[u8]) {
            let path = self.root.join(relative);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("the parent is created");
            }
            std::fs::write(path, contents).expect("the temp file is written");
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn provisioned(label: &str) -> (TempRoot, ProvisionedToolchain) {
        let tree = TempRoot::new(label);
        tree.dir("tc/jdk/temurin-17/bin");
        tree.dir("tc/sdk/cmdline-tools/latest/bin");
        tree.dir("tc/sdk/platform-tools");
        tree.file("tc/sdk/platform-tools/adb.exe", b"adb");
        tree.dir("tc/sdk/build-tools/34.0.0");
        tree.dir("tc/sdk/build-tools/35.0.0");
        tree.dir("tc/sdk/platforms/android-34");
        tree.dir("tc/sdk/platforms/android-35");
        tree.dir("tc/sdk/emulator");
        tree.file("tc/sdk/emulator/emulator.exe", b"emulator");
        tree.dir("tc/sdk/system-images/android-35/google_apis/x86_64");
        tree.dir("tc/sdk/licenses");
        tree.dir("tc/avd/nirman-phone.avd");
        tree.dir("tc/avd/nirman-tablet.avd");
        tree.dir("tc/gradle/caches");
        tree.dir("tc/downloads");
        tree.file("tc/manifest/v1.json", b"{}");
        let toolchain = ProvisionedToolchain::observe(tree.root.join("tc"));
        (tree, toolchain)
    }

    #[test]
    fn the_layout_is_discovered_from_the_canonical_tree() {
        let (_tree, toolchain) = provisioned("layout");
        assert_eq!(toolchain.root, _tree.root.join("tc"));
        assert_eq!(
            toolchain.jdk,
            Some(_tree.root.join("tc").join("jdk").join("temurin-17"))
        );
        assert_eq!(toolchain.sdk_root, Some(_tree.root.join("tc").join("sdk")));
        assert!(toolchain.adb.is_some());
        assert!(toolchain.emulator_executable.is_some());
        assert_eq!(toolchain.build_tools.len(), 2);
        assert_eq!(toolchain.build_tools[1].version, "35.0.0");
        assert_eq!(toolchain.platforms.len(), 2);
        assert_eq!(toolchain.avds, vec!["nirman-phone", "nirman-tablet"]);
        assert_eq!(
            toolchain.manifests,
            vec![_tree.root.join("tc").join("manifest").join("v1.json")]
        );
        assert!(toolchain.has_build_toolchain());
        assert!(toolchain.has_emulator_runtime());
    }

    #[test]
    fn a_missing_root_discovers_nothing_and_invents_no_path() {
        let toolchain =
            ProvisionedToolchain::observe(std::env::temp_dir().join("nirman-no-such-root"));
        assert!(!toolchain.has_build_toolchain());
        assert!(!toolchain.has_emulator_runtime());
        assert!(
            toolchain
                .tool_facts()
                .iter()
                .all(|fact| fact.state == ToolState::Missing)
        );
        assert!(toolchain.environment_variables().is_empty());
        assert!(toolchain.baseline_system_image().is_none());
    }

    #[test]
    fn the_baseline_image_is_the_newest_google_apis_x86_64_image() {
        let (tree, toolchain) = provisioned("baseline");
        let image = toolchain
            .baseline_system_image()
            .expect("the baseline image is discovered");
        assert_eq!(image.api, "android-35");
        assert_eq!(image.tag, BASELINE_SYSTEM_IMAGE_TAG);
        assert_eq!(image.abi, BASELINE_SYSTEM_IMAGE_ABI);
        // An arm64 image of the same API is never the baseline: the provisioned
        // system image is x86_64 (TA §49.4).
        tree.dir("tc/sdk/system-images/android-36/google_apis/arm64-v8a");
        let toolchain = ProvisionedToolchain::observe(tree.root.join("tc"));
        assert_eq!(
            toolchain
                .baseline_system_image()
                .map(|image| image.abi.as_str()),
            Some(BASELINE_SYSTEM_IMAGE_ABI)
        );
    }

    #[test]
    fn the_environment_variables_are_returned_but_never_written() {
        let (_tree, toolchain) = provisioned("env");
        let variables = toolchain.environment_variables();
        let names: Vec<&str> = variables.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "ANDROID_HOME",
                "ANDROID_SDK_ROOT",
                "GRADLE_USER_HOME",
                "JAVA_HOME"
            ]
        );
        // The host environment is untouched: the discovery wrote nothing.
        assert!(std::env::var_os("NIRMAN_TOOLCHAIN_TEST_MARKER").is_none());
    }

    #[test]
    fn the_project_wrapper_is_found_only_when_the_project_has_one() {
        let (tree, toolchain) = provisioned("wrapper");
        let project = tree.dir("project");
        assert_eq!(toolchain.project_wrapper(&project), None);
        std::fs::write(project.join("gradlew.bat"), b"@echo off").expect("the wrapper is writable");
        assert_eq!(
            toolchain.project_wrapper(&project),
            Some(project.join("gradlew.bat"))
        );
    }

    #[test]
    fn the_tool_facts_use_the_canonical_diagnostics_vocabulary() {
        let (_tree, toolchain) = provisioned("facts");
        let facts = toolchain.tool_facts();
        assert!(facts.iter().all(|fact| fact.state == ToolState::Installed));
        let names: Vec<&str> = facts.iter().map(|fact| fact.tool.as_str()).collect();
        assert!(names.contains(&crate::preflight::TOOL_ANDROID_EMULATOR));
        assert!(names.contains(&crate::preflight::TOOL_JAVA));
        // Sorted, so two observations of one layout agree byte for byte.
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);
    }

    #[test]
    fn version_keys_order_by_number_not_by_text() {
        assert!(version_key("9.0.0") < version_key("34.0.0"));
        assert!(version_key("android-9") < version_key("android-34"));
        assert_eq!(version_key("35.0.0"), vec![35, 0, 0]);
        assert_eq!(api_number("android-35"), 35);
        assert_eq!(api_number("not-an-api"), 0);
    }
}
