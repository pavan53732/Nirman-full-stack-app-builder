//! `nirman-android` — `AndroidWorkflowCoordinator`, `AndroidTechnologyResolver`
//! (TA §73.2) and the technology adapters (§73.10), build and device adapters,
//! `ToolchainAuthority` with `ToolchainProvisioner` (§49), and
//! `RequirementAuthority` with `AndroidRepairRegistry` (§51.1).
//!
//! M4 scope: environment diagnostics and the platform capability
//! classification of build spec §79, the construction contract and technology
//! plan of §42.1 and TA §73.2, and the preflight report of §47.2.
//!
//! M5 scope: Gradle build execution and structured diagnostics (`build`).
//!
//! M11 records (owner TA §89) are produced by `capability`: the capability
//! registry and its composition identity, environment diagnostics, the device
//! session identity, Android log, install and reload status, and the signing
//! configuration. `profiles` owns the representative profile set that registry
//! records coverage for.
//!
//! The M108 adapters live in `device`, `build_adapter`, and
//! `technology_adapter`: the `AndroidDeviceAdapter` contract of TA §73.12 with
//! its emulator implementation, the `AndroidBuildAdapter` contract of TA §73.13
//! over the Gradle executor, and the `AndroidTechnologyAdapter` resolver of
//! TA §73.10. They are execution contracts, never authorities: each records a
//! typed observation and leaves policy, preview promotion, artifact promotion,
//! and completion with their existing owners.
//!
//! Platform-capability work (BS §79; TA §84; M118) lives in `platform`: the
//! four-state invariant, `BuildGateRecord`, `ValidationEnvironment`, the
//! cross-build admission decision point, the native-runtime validation gate,
//! and evidence revalidation. `toolchain` discovers the provisioned toolchain
//! from the TA §49.4 layout, and `artifact` inspects untrusted Android archives
//! and Gradle scripts.

pub mod artifact;
pub mod build;
pub mod build_adapter;
pub mod capability;
pub mod device;
pub mod downloader;
pub mod managed_avd;
pub mod platform;
pub mod preflight;
pub mod profiles;
pub mod provisioning;
pub mod report;
pub mod roots;
pub mod technology;
pub mod technology_adapter;
pub mod toolchain;
pub mod unpack;
pub mod workspace;

/// The name of this crate, for structured logging.
pub const CRATE: &str = "nirman-android";
