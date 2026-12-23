//! Representative Android profile coverage (M11; TA §89.1, and the device
//! profiles of TA §10.2).
//!
//! Development plan §14 (M11) requires "representative Java, Kotlin, Android
//! Views, Jetpack Compose, Room/WorkManager offline, custom native-module,
//! device-API, and mixed-architecture profiles" with fixture evidence. This
//! module owns that representative set and derives per-profile coverage from a
//! committed [`AndroidCapabilityRegistry`] and its [`FixtureRecord`]s.
//!
//! A profile is covered only when its composition is admitted by the registry
//! (and not excluded) and at least one of its fixtures carries verified
//! evidence. Absence of a fixture is reported as a gap, never as coverage:
//! silence is not proof. Nothing here raises a capability or promotes a
//! profile; the registry is a durable record written by a committed
//! transaction (TA §89.1).

use crate::technology::{AndroidTechnologyResolver, ArchitecturalConcern, TechnologyRequirements};
use nirman_domain::{
    AndroidCapabilityRegistry, DeviceMatrixEntry, FixtureRecord, TechnologyComposition,
    ToolchainLock,
};

/// The evidence status a [`FixtureRecord`] must carry for its profile to count
/// as covered. It is the `VERIFIED` maturity token of BS §5.7.2.
pub const REQUIRED_FIXTURE_EVIDENCE: &str = "VERIFIED";

/// The Android runtime layer every representative composition runs on.
pub const ANDROID_RUNTIME_LAYER: &str = "android-runtime";

/// The Gradle plugin every representative composition uses.
pub const ANDROID_APPLICATION_PLUGIN: &str = "com.android.application";

/// The package id the representative requirements resolve for.
pub const REPRESENTATIVE_PACKAGE: &str = "com.nirman.generated";

// ---------------------------------------------------------------------------
// Device profiles
// ---------------------------------------------------------------------------

/// One `AndroidDeviceProfile` (nirman-schemas.md §2.2; owner TA §10.2).
///
/// The field names are the canonical ones. The struct is an implementation
/// representation: it carries no behavior beyond conversion into the device
/// matrix entry TA §89.1 records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidDeviceProfile {
    /// `name`.
    pub name: String,
    /// `platformVersion`.
    pub platform_version: String,
    /// `apiLevel`.
    pub api_level: u32,
    /// `architecture`.
    pub architecture: String,
    /// `width`.
    pub width: u32,
    /// `height`.
    pub height: u32,
    /// `density`.
    pub density: String,
    /// `orientation`.
    pub orientation: String,
    /// `locale`.
    pub locale: String,
    /// `permissions`.
    pub permissions: Vec<String>,
    /// `networkProfile`.
    pub network_profile: String,
}

impl AndroidDeviceProfile {
    /// The `DeviceMatrixEntry` of TA §89.1 for this profile.
    ///
    /// Every entry is an emulator because the Nirman-managed local emulator is
    /// the sole validation runtime (BS §4.4, ADR-257); `availability` is
    /// `baseline` for the TA §49.4 fixed AVD and `on_demand` for the profiles
    /// provisioned when the device matrix requires them.
    pub fn matrix_entry(&self, form_factor: &str, baseline: bool) -> DeviceMatrixEntry {
        DeviceMatrixEntry {
            abi: self.architecture.clone(),
            api_level: self.api_level,
            availability: if baseline { "baseline" } else { "on_demand" }.to_string(),
            density: self.density.clone(),
            device_id: self.name.clone(),
            form_factor: form_factor.to_string(),
            kind: "emulator".to_string(),
            role: "validation".to_string(),
            screen_size: format!("{}x{}", self.width, self.height),
        }
    }
}

/// One device profile, from its canonical field values.
fn device_profile(
    name: &str,
    width: u32,
    height: u32,
    density: &str,
    orientation: &str,
) -> AndroidDeviceProfile {
    AndroidDeviceProfile {
        name: name.to_string(),
        platform_version: "15".to_string(),
        api_level: 35,
        architecture: "x86_64".to_string(),
        width,
        height,
        density: density.to_string(),
        orientation: orientation.to_string(),
        locale: "en-US".to_string(),
        permissions: Vec::new(),
        network_profile: "emulator-default".to_string(),
    }
}

/// The baseline phone profile of TA §49.4: "phone, 1080 × 2400, 420 dpi".
pub fn phone_profile() -> AndroidDeviceProfile {
    device_profile("nirman-phone", 1080, 2400, "420dpi", "portrait")
}

/// A tablet profile, provisioned on demand by the device matrix (TA §49.4).
pub fn tablet_profile() -> AndroidDeviceProfile {
    device_profile("nirman-tablet", 1600, 2560, "320dpi", "landscape")
}

/// A foldable profile, provisioned on demand by the device matrix (TA §49.4).
pub fn foldable_profile() -> AndroidDeviceProfile {
    device_profile("nirman-foldable", 1768, 2208, "420dpi", "portrait")
}

/// The representative device matrix, in role order. Every entry is a
/// Nirman-managed emulator profile with the x86_64 ABI of the provisioned
/// system image (TA §49.4, BS §79.17).
pub fn device_matrix() -> Vec<DeviceMatrixEntry> {
    vec![
        phone_profile().matrix_entry("phone", true),
        tablet_profile().matrix_entry("tablet", false),
        foldable_profile().matrix_entry("foldable", false),
    ]
}

// ---------------------------------------------------------------------------
// Representative technology profiles
// ---------------------------------------------------------------------------

/// One representative Android profile: a composition the registry can admit
/// and a fixture category that proves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepresentativeProfile {
    /// The stable profile id, also the suffix of its composition id.
    pub profile_id: &'static str,
    /// The fixture category of BS §35 / M11 that this profile represents.
    pub fixture_category: &'static str,
    /// The composition's language list, joined with `+` when mixed.
    pub language: &'static str,
    /// The composition's UI framework.
    pub ui_framework: &'static str,
    /// The requirement classifications the profile lowers.
    pub concerns: &'static [ArchitecturalConcern],
    /// The native modules the composition includes.
    pub native_modules: &'static [&'static str],
    /// The device APIs the composition uses.
    pub device_apis: &'static [&'static str],
    /// Whether the profile needs the emulator to validate.
    pub requires_emulator: bool,
}

impl RepresentativeProfile {
    /// The stable composition id: `profile-<profile_id>`.
    pub fn composition_id(&self) -> String {
        format!("profile-{}", self.profile_id)
    }

    /// Whether the composition mixes languages, UI systems, or native code.
    pub fn mixed_architecture(&self) -> &'static str {
        if self.language.contains('+')
            || self.ui_framework.contains("Mixed")
            || !self.native_modules.is_empty()
        {
            "mixed"
        } else {
            "single"
        }
    }

    /// The `TechnologyComposition` record of TA §89.1 for this profile.
    pub fn composition(&self) -> TechnologyComposition {
        TechnologyComposition {
            build_plugins: vec![ANDROID_APPLICATION_PLUGIN.to_string()],
            composition_id: self.composition_id(),
            device_apis: self
                .device_apis
                .iter()
                .map(|api| (*api).to_string())
                .collect(),
            language: self.language.to_string(),
            mixed_architecture: self.mixed_architecture().to_string(),
            native_modules: self
                .native_modules
                .iter()
                .map(|module| (*module).to_string())
                .collect(),
            runtime_layer: ANDROID_RUNTIME_LAYER.to_string(),
            ui_framework: self.ui_framework.to_string(),
        }
    }

    /// The resolver requirements this profile represents.
    pub fn technology_requirements(&self, project_id: &str) -> TechnologyRequirements {
        let mut requirements = TechnologyRequirements::compose(
            &format!("plan-{}", self.profile_id),
            project_id,
            REPRESENTATIVE_PACKAGE,
        );
        requirements.concerns = self.concerns.to_vec();
        requirements.native_modules = self
            .native_modules
            .iter()
            .map(|module| (*module).to_string())
            .collect();
        requirements.capability_profile_id = self.composition_id();
        requirements
    }
}

/// The eight representative profiles M11 names, in registry order.
pub const REPRESENTATIVE_PROFILES: [RepresentativeProfile; 8] = [
    RepresentativeProfile {
        profile_id: "java-views",
        fixture_category: "Java",
        language: "Java",
        ui_framework: "Android Views",
        concerns: &[
            ArchitecturalConcern::LegacySdkUi,
            ArchitecturalConcern::RelationalStorage,
        ],
        native_modules: &[],
        device_apis: &[],
        requires_emulator: true,
    },
    RepresentativeProfile {
        profile_id: "kotlin-compose",
        fixture_category: "Kotlin",
        language: "Kotlin",
        ui_framework: "Jetpack Compose",
        concerns: &[
            ArchitecturalConcern::ReactiveUi,
            ArchitecturalConcern::AsyncState,
        ],
        native_modules: &[],
        device_apis: &[],
        requires_emulator: true,
    },
    RepresentativeProfile {
        profile_id: "android-views",
        fixture_category: "Android Views",
        language: "Kotlin",
        ui_framework: "Android Views",
        concerns: &[
            ArchitecturalConcern::LegacySdkUi,
            ArchitecturalConcern::ScreenNavigation,
        ],
        native_modules: &[],
        device_apis: &[],
        requires_emulator: true,
    },
    RepresentativeProfile {
        profile_id: "jetpack-compose",
        fixture_category: "Jetpack Compose",
        language: "Kotlin",
        ui_framework: "Jetpack Compose",
        concerns: &[
            ArchitecturalConcern::ReactiveUi,
            ArchitecturalConcern::ScreenNavigation,
            ArchitecturalConcern::DependencyInjection,
        ],
        native_modules: &[],
        device_apis: &[],
        requires_emulator: true,
    },
    RepresentativeProfile {
        profile_id: "room-workmanager-offline",
        fixture_category: "Room/WorkManager offline",
        language: "Kotlin",
        ui_framework: "Jetpack Compose",
        concerns: &[
            ArchitecturalConcern::RelationalStorage,
            ArchitecturalConcern::TypedObjectStorage,
            ArchitecturalConcern::DeferredBackground,
            ArchitecturalConcern::Networking,
        ],
        native_modules: &[],
        device_apis: &[],
        requires_emulator: true,
    },
    RepresentativeProfile {
        profile_id: "native-module",
        fixture_category: "custom native-module",
        language: "Kotlin+Cpp",
        ui_framework: "Jetpack Compose",
        concerns: &[
            ArchitecturalConcern::ReactiveUi,
            ArchitecturalConcern::NativeModule,
        ],
        native_modules: &["native-crypto"],
        device_apis: &[],
        requires_emulator: true,
    },
    RepresentativeProfile {
        profile_id: "device-api",
        fixture_category: "device-API",
        language: "Kotlin",
        ui_framework: "Jetpack Compose",
        concerns: &[
            ArchitecturalConcern::ReactiveUi,
            ArchitecturalConcern::ContinuousBackground,
        ],
        native_modules: &[],
        device_apis: &["camera", "location"],
        requires_emulator: true,
    },
    RepresentativeProfile {
        profile_id: "mixed-architecture",
        fixture_category: "mixed-architecture",
        language: "Java+Kotlin",
        ui_framework: "Mixed",
        concerns: &[
            ArchitecturalConcern::LegacySdkUi,
            ArchitecturalConcern::ReactiveUi,
            ArchitecturalConcern::RelationalStorage,
        ],
        native_modules: &["native-image-codec"],
        device_apis: &["bluetooth"],
        requires_emulator: true,
    },
];

/// One representative profile by id.
pub fn profile(profile_id: &str) -> Option<&'static RepresentativeProfile> {
    REPRESENTATIVE_PROFILES
        .iter()
        .find(|profile| profile.profile_id == profile_id)
}

/// Every representative composition, for a caller that admits them into a
/// registry.
pub fn compositions() -> Vec<TechnologyComposition> {
    REPRESENTATIVE_PROFILES
        .iter()
        .map(RepresentativeProfile::composition)
        .collect()
}

/// The toolchain locks the representative profiles pin: the build tools,
///
/// platform, emulator system image, JDK, Gradle, and Kotlin the resolver's
/// pinned versions name. A registry records them so a profile is never
/// interpreted against a moving toolchain.
pub fn representative_toolchain_locks() -> Vec<ToolchainLock> {
    [
        ("BUILD_TOOLS", "35.0.0", ">=34"),
        (
            "EMULATOR_SYSTEM_IMAGE",
            "android-35/google_apis/x86_64",
            "android-35",
        ),
        ("GRADLE", crate::technology::PINNED_GRADLE, "8.7"),
        ("JDK", "17", ">=17"),
        ("KOTLIN", crate::technology::PINNED_KOTLIN, "2.0"),
        ("PLATFORM", "android-35", "android-35"),
    ]
    .into_iter()
    .map(|(component, version, range)| ToolchainLock {
        compatible_range: range.to_string(),
        component: component.to_string(),
        locked_version: version.to_string(),
    })
    .collect()
}

// ---------------------------------------------------------------------------
// Coverage evaluation
// ---------------------------------------------------------------------------

/// The coverage of one representative profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileCoverage {
    /// The profile id.
    pub profile_id: String,
    /// Its composition id.
    pub composition_id: String,
    /// Whether the registry admits the composition.
    pub admitted: bool,
    /// Whether the registry lists it as an exclusion.
    pub excluded: bool,
    /// Every fixture the registry records for it.
    pub fixture_ids: Vec<String>,
    /// The fixtures whose evidence status is verified.
    pub verified_fixture_ids: Vec<String>,
    /// Whether it is admitted and has verified evidence.
    pub covered: bool,
}

impl ProfileCoverage {
    /// Whether the registry admits it but no fixture at all exists: the gap
    /// that would otherwise look like silence.
    pub fn vacuous(&self) -> bool {
        self.admitted && !self.excluded && self.fixture_ids.is_empty()
    }
}

/// The coverage of the representative profile set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileCoverageReport {
    /// One entry per representative profile, in registry order.
    pub entries: Vec<ProfileCoverage>,
    /// The profiles that are not covered, in registry order.
    pub uncovered: Vec<String>,
    /// The admitted profiles with no fixture at all, in registry order.
    pub vacuous: Vec<String>,
}

impl ProfileCoverageReport {
    /// Whether every representative profile is covered.
    pub fn is_complete(&self) -> bool {
        self.uncovered.is_empty() && !self.entries.is_empty()
    }

    /// How many profiles are covered.
    pub fn covered_count(&self) -> usize {
        self.entries.iter().filter(|entry| entry.covered).count()
    }

    /// One profile's coverage.
    pub fn entry(&self, profile_id: &str) -> Option<&ProfileCoverage> {
        self.entries
            .iter()
            .find(|entry| entry.profile_id == profile_id)
    }
}

/// Derive the coverage of the representative profiles from a committed
/// registry and its fixtures.
pub fn evaluate_coverage(
    registry: &AndroidCapabilityRegistry,
    fixtures: &[FixtureRecord],
) -> ProfileCoverageReport {
    evaluate_coverage_for(&REPRESENTATIVE_PROFILES, registry, fixtures)
}

/// Derive the coverage of `profiles` from a committed registry and its
/// fixtures.
pub fn evaluate_coverage_for(
    profiles: &[RepresentativeProfile],
    registry: &AndroidCapabilityRegistry,
    fixtures: &[FixtureRecord],
) -> ProfileCoverageReport {
    let mut report = ProfileCoverageReport::default();
    for profile in profiles {
        let composition_id = profile.composition_id();
        let excluded = registry
            .known_exclusions
            .iter()
            .any(|exclusion| exclusion == &composition_id);
        let admitted = !excluded
            && registry
                .compositions
                .iter()
                .any(|composition| composition == &composition_id);
        let fixture_ids: Vec<String> = registry
            .fixtures
            .iter()
            .filter(|fixture_id| {
                fixtures.iter().any(|fixture| {
                    &fixture.fixture_id == *fixture_id && fixture.composition_id == composition_id
                })
            })
            .cloned()
            .collect();
        let verified_fixture_ids: Vec<String> = fixture_ids
            .iter()
            .filter(|fixture_id| {
                fixtures.iter().any(|fixture| {
                    &fixture.fixture_id == *fixture_id
                        && fixture.composition_id == composition_id
                        && fixture.evidence_status == REQUIRED_FIXTURE_EVIDENCE
                })
            })
            .cloned()
            .collect();
        let covered = admitted && !verified_fixture_ids.is_empty();
        if !covered {
            report.uncovered.push(profile.profile_id.to_string());
        }
        let entry = ProfileCoverage {
            profile_id: profile.profile_id.to_string(),
            composition_id,
            admitted,
            excluded,
            fixture_ids,
            verified_fixture_ids,
            covered,
        };
        if entry.vacuous() {
            report.vacuous.push(profile.profile_id.to_string());
        }
        report.entries.push(entry);
    }
    report
}

/// Whether every representative profile resolves to an Android-only plan
/// (the M37 exit gate: "every project-generation path resolves only to an
/// Android profile").
pub fn all_profiles_resolve_to_android() -> bool {
    REPRESENTATIVE_PROFILES.iter().all(|profile| {
        AndroidTechnologyResolver::resolve(&profile.technology_requirements("project-1"))
            .is_ok_and(|plan| plan.target_sdk.is_some())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capability::CapabilityRegistryBuilder;
    use nirman_domain::KnownExclusion;

    fn registry(
        profiles: &[&RepresentativeProfile],
        fixture_status: &str,
    ) -> AndroidCapabilityRegistry {
        let mut builder = CapabilityRegistryBuilder::new("representative-matrix");
        for profile in profiles {
            builder = builder.admit(profile.composition());
            builder = builder.fixture(FixtureRecord {
                composition_id: profile.composition_id(),
                evidence_status: fixture_status.to_string(),
                fixture_id: format!("FIX-{}", profile.profile_id.to_ascii_uppercase()),
                last_verified_at_epoch_seconds: 1_700_000_000,
            });
        }
        for lock in representative_toolchain_locks() {
            builder = builder.lock(lock);
        }
        builder
            .commit("registry-representative")
            .expect("the registry commits")
    }

    fn all() -> Vec<&'static RepresentativeProfile> {
        REPRESENTATIVE_PROFILES.iter().collect()
    }

    #[test]
    fn the_eight_profiles_are_the_ones_m11_names() {
        assert_eq!(REPRESENTATIVE_PROFILES.len(), 8);
        for name in [
            "Java",
            "Kotlin",
            "Android Views",
            "Jetpack Compose",
            "Room/WorkManager offline",
            "custom native-module",
            "device-API",
            "mixed-architecture",
        ] {
            assert!(
                REPRESENTATIVE_PROFILES
                    .iter()
                    .any(|profile| profile.fixture_category == name),
                "M11 names the {name} profile"
            );
        }
    }

    #[test]
    fn every_profile_has_a_unique_identity_and_composition() {
        let mut ids = std::collections::BTreeSet::new();
        let mut composition_ids = std::collections::BTreeSet::new();
        for representative in &REPRESENTATIVE_PROFILES {
            assert!(
                ids.insert(representative.profile_id),
                "duplicate {}",
                representative.profile_id
            );
            assert!(
                composition_ids.insert(representative.composition_id()),
                "duplicate composition for {}",
                representative.profile_id
            );
            assert_eq!(
                profile(representative.profile_id).map(|found| found.profile_id),
                Some(representative.profile_id)
            );
            assert!(!representative.concerns.is_empty());
        }
        assert_eq!(compositions().len(), REPRESENTATIVE_PROFILES.len());
    }

    #[test]
    fn every_profile_resolves_to_an_android_only_plan() {
        for profile in &REPRESENTATIVE_PROFILES {
            let requirements = profile.technology_requirements("project-1");
            let plan = AndroidTechnologyResolver::resolve(&requirements)
                .unwrap_or_else(|defect| panic!("{}: {defect:?}", profile.profile_id));
            assert_eq!(plan.package_id.as_deref(), Some(REPRESENTATIVE_PACKAGE));
            assert!(plan.target_sdk.is_some());
            assert_eq!(plan.validate(), Ok(()), "{}", profile.profile_id);
        }
        assert!(all_profiles_resolve_to_android());
    }

    #[test]
    fn a_native_profile_pins_the_ndk_and_a_plain_profile_does_not() {
        let native = profile("native-module").expect("known");
        let plan = AndroidTechnologyResolver::resolve(&native.technology_requirements("project-1"))
            .expect("the plan resolves");
        assert!(plan.ndk_version.is_some());
        let plain = profile("kotlin-compose").expect("known");
        let plan = AndroidTechnologyResolver::resolve(&plain.technology_requirements("project-1"))
            .expect("the plan resolves");
        assert!(plan.ndk_version.is_none());

        assert_eq!(native.mixed_architecture(), "mixed");
        assert_eq!(plain.mixed_architecture(), "single");
    }

    #[test]
    fn a_registry_with_every_verified_fixture_is_complete() {
        let report = evaluate_coverage(
            &registry(&all(), REQUIRED_FIXTURE_EVIDENCE),
            &fixtures(REQUIRED_FIXTURE_EVIDENCE),
        );
        assert!(report.is_complete(), "{report:?}");
        assert_eq!(report.covered_count(), 8);
        assert!(report.uncovered.is_empty());
        assert!(report.vacuous.is_empty());
    }

    fn fixtures(status: &str) -> Vec<FixtureRecord> {
        REPRESENTATIVE_PROFILES
            .iter()
            .map(|profile| FixtureRecord {
                composition_id: profile.composition_id(),
                evidence_status: status.to_string(),
                fixture_id: format!("FIX-{}", profile.profile_id.to_ascii_uppercase()),
                last_verified_at_epoch_seconds: 1_700_000_000,
            })
            .collect()
    }

    #[test]
    fn a_missing_fixture_is_uncovered_not_silently_covered() {
        let profiles = all();
        let mut registry = registry(&profiles, REQUIRED_FIXTURE_EVIDENCE);
        let missing = profile("device-api").expect("known");
        registry.fixtures.retain(|id| id != "FIX-DEVICE-API");
        let report = evaluate_coverage(&registry, &fixtures(REQUIRED_FIXTURE_EVIDENCE));
        assert!(!report.is_complete());
        assert_eq!(report.uncovered, vec!["device-api".to_string()]);
        assert_eq!(report.vacuous, vec!["device-api".to_string()]);
        assert!(report.entry("device-api").expect("listed").admitted);
        assert!(report.entry(missing.profile_id).is_some());
    }

    #[test]
    fn unverified_evidence_does_not_cover_a_profile() {
        let report = evaluate_coverage(&registry(&all(), "FAILED"), &fixtures("FAILED"));
        assert!(!report.is_complete());
        assert_eq!(report.uncovered.len(), 8);
        assert_eq!(report.covered_count(), 0);
        let entry = report.entry("kotlin-compose").expect("listed");
        assert_eq!(entry.fixture_ids.len(), 1);
        assert!(entry.verified_fixture_ids.is_empty());
    }

    #[test]
    fn an_excluded_profile_is_uncovered_even_with_verified_fixtures() {
        let profiles = all();
        let mut registry = registry(&profiles, REQUIRED_FIXTURE_EVIDENCE);
        registry
            .compositions
            .retain(|id| id != "profile-java-views");
        registry
            .known_exclusions
            .push("profile-java-views".to_string());
        let report = evaluate_coverage(&registry, &fixtures(REQUIRED_FIXTURE_EVIDENCE));
        let entry = report.entry("java-views").expect("listed");
        assert!(entry.excluded);
        assert!(!entry.admitted);
        assert!(!entry.covered);
        assert!(report.uncovered.contains(&"java-views".to_string()));
    }

    #[test]
    fn a_fixture_of_another_composition_does_not_cover() {
        let profiles = all();
        let registry = registry(&profiles, REQUIRED_FIXTURE_EVIDENCE);
        let mut shifted = fixtures(REQUIRED_FIXTURE_EVIDENCE);
        for fixture in &mut shifted {
            fixture.composition_id = "profile-something-else".to_string();
        }
        let report = evaluate_coverage(&registry, &shifted);
        assert_eq!(report.covered_count(), 0);
    }

    #[test]
    fn the_device_matrix_is_emulator_only_and_x86_64() {
        let matrix = device_matrix();
        assert_eq!(matrix.len(), 3);
        for entry in &matrix {
            assert_eq!(entry.kind, "emulator", "no physical device is admissible");
            assert_eq!(entry.abi, "x86_64");
            assert_eq!(entry.role, "validation");
            assert!(!entry.screen_size.is_empty());
        }
        let phone = &matrix[0];
        assert_eq!(phone.device_id, "nirman-phone");
        assert_eq!(phone.form_factor, "phone");
        assert_eq!(phone.availability, "baseline");
        // The TA §49.4 fixed hardware profile.
        assert_eq!(phone.screen_size, "1080x2400");
        assert_eq!(phone.density, "420dpi");
        assert_eq!(matrix[1].form_factor, "tablet");
        assert_eq!(matrix[2].form_factor, "foldable");
    }

    #[test]
    fn the_registry_records_the_representative_toolchain_locks() {
        let locks = representative_toolchain_locks();
        let components: Vec<&str> = locks.iter().map(|lock| lock.component.as_str()).collect();
        for required in [
            "BUILD_TOOLS",
            "EMULATOR_SYSTEM_IMAGE",
            "GRADLE",
            "JDK",
            "KOTLIN",
            "PLATFORM",
        ] {
            assert!(components.contains(&required), "missing {required}");
        }
        assert!(
            locks
                .iter()
                .all(|lock| !lock.locked_version.is_empty() && !lock.compatible_range.is_empty())
        );
        let registry = registry(&all(), REQUIRED_FIXTURE_EVIDENCE);
        assert_eq!(registry.toolchain_locks.len(), locks.len());
    }

    #[test]
    fn an_empty_registry_reports_every_profile_uncovered() {
        let registry = CapabilityRegistryBuilder::new("empty")
            .commit("registry-empty")
            .expect("the registry commits");
        let report = evaluate_coverage(&registry, &[]);
        assert!(!report.is_complete());
        assert_eq!(report.uncovered.len(), 8);
        assert_eq!(report.covered_count(), 0);
    }

    #[test]
    fn a_known_exclusion_is_a_reviewable_registry_entry() {
        let exclusion = KnownExclusion {
            description: "wear profile not in the representative set".to_string(),
            exclusion_id: "profile-wear".to_string(),
            rationale: "no representative fixture exists".to_string(),
        };
        assert!(!exclusion.rationale.is_empty());
    }
}
