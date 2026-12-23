//! `AndroidTechnologyResolver` (technical architecture §73.2 and §73.10): it
//! turns requirement classifications into a standard modern Android Jetpack
//! stack, and rejects a template selection, a framework-selection requirement, a
//! non-Android target, and a prohibited legacy technology.
//!
//! The resolver proposes a plan. It holds no admission authority: the
//! `ConstructionTransactionManager` commits the plan with the project revision.

use nirman_domain::construction::{
    AndroidTechnologyPlan, BuildSystem, PlanDefect, ProjectTargetDefect, ProjectTargets,
    SelectedLanguage, TechnologyAlternative, UiSystem,
};

/// The pinned build versions this milestone resolves to. They are the values a
/// `ToolchainLock` records, so a plan never names a version the provisioner
/// cannot install.
pub const PINNED_GRADLE: &str = "8.7";
/// The Android Gradle Plugin version that pairs with [`PINNED_GRADLE`].
pub const PINNED_AGP: &str = "8.5.2";
/// The Kotlin version and its Compose compiler plugin.
pub const PINNED_KOTLIN: &str = "2.0.21";
/// The NDK version used when a native module is resolved.
pub const PINNED_NDK: &str = "26.1.10909125";
/// The CMake version used when a native module is resolved.
pub const PINNED_CMAKE: &str = "3.22.1";

/// A functional requirement classification the resolver lowers to a component
/// (the closed-world matrix of TA §73.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ArchitecturalConcern {
    /// Modern reactive UI, which is the default presentation.
    ReactiveUi,
    /// A required library with no Compose binding, or embedded legacy widgets.
    LegacySdkUi,
    /// Structured records with relationships and migrations.
    RelationalStorage,
    /// Preferences, configuration, and simple flags.
    KeyValueState,
    /// Complex serialized non-relational state.
    TypedObjectStorage,
    /// Reactive state propagation and stream processing.
    AsyncState,
    /// Deferred or periodic background work.
    DeferredBackground,
    /// Continuous active background work such as playback.
    ContinuousBackground,
    /// Work that must run at an exact clock time.
    ExactAlarms,
    /// REST or JSON network access.
    Networking,
    /// A multi-screen flow with deep links and arguments.
    ScreenNavigation,
    /// Multi-component dependency management.
    DependencyInjection,
    /// A C or C++ native module.
    NativeModule,
}

impl ArchitecturalConcern {
    /// The classification token the plan records.
    ///
    /// Each token is the Architectural Concern label of the closed-world
    /// matrix in TA §73.2, quoted exactly, so the classification is the one a
    /// canonical document names. `NativeModule` has no matrix row; it uses the
    /// NDK/CMake wording the same section uses for native modules.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReactiveUi => "UI Presentation (Default)",
            Self::LegacySdkUi => "UI Presentation (Specialized)",
            Self::RelationalStorage => "Local Relational Storage",
            Self::KeyValueState => "Local Key-Value / State",
            Self::TypedObjectStorage => "Local Typed Object Storage",
            Self::AsyncState => "Asynchrony and State",
            Self::DeferredBackground => "Deferred / Periodic Background",
            Self::ContinuousBackground => "Continuous Active Background",
            Self::ExactAlarms => "Exact Time Alarms",
            Self::Networking => "Networking and HTTP",
            Self::ScreenNavigation => "Screen Navigation",
            Self::DependencyInjection => "Dependency Injection",
            Self::NativeModule => "NDK/CMake native modules",
        }
    }
}

/// One row of the closed-world decision matrix.
#[derive(Debug, Clone)]
pub struct MatrixRow {
    /// The requirement classification this row lowers.
    pub concern: ArchitecturalConcern,
    /// The resolved modern Android technology.
    pub technology: &'static str,
    /// Why that technology is the answer, in one line.
    pub rationale: &'static str,
    /// The dependencies the resolution adds.
    pub dependencies: &'static [&'static str],
    /// The manifest permissions the resolution adds.
    pub permissions: &'static [&'static str],
    /// Whether the resolution uses a fallback such as view interop, which
    /// lowers plan confidence.
    pub uses_fallback: bool,
}

/// The closed-world matrix of technical architecture §73.2.
pub const MATRIX: &[MatrixRow] = &[
    MatrixRow {
        concern: ArchitecturalConcern::ReactiveUi,
        technology: "jetpack_compose_material3",
        rationale: "Compose with Material 3 is the standard default for new Android UI",
        dependencies: &[
            "androidx.compose.material3:material3",
            "androidx.activity:activity-compose",
        ],
        permissions: &[],
        uses_fallback: false,
    },
    MatrixRow {
        concern: ArchitecturalConcern::LegacySdkUi,
        technology: "compose_with_view_interop",
        rationale: "a required library has no Compose binding, so view interop is needed",
        dependencies: &["androidx.compose.ui:ui-viewbinding"],
        permissions: &[],
        uses_fallback: true,
    },
    MatrixRow {
        concern: ArchitecturalConcern::RelationalStorage,
        technology: "room",
        rationale: "Room verifies SQL at compile time and owns migrations",
        dependencies: &[
            "androidx.room:room-runtime",
            "androidx.room:room-ktx",
            "androidx.room:room-compiler",
        ],
        permissions: &[],
        uses_fallback: false,
    },
    MatrixRow {
        concern: ArchitecturalConcern::KeyValueState,
        technology: "datastore_preferences",
        rationale: "DataStore replaces SharedPreferences without main-thread disk I/O",
        dependencies: &["androidx.datastore:datastore-preferences"],
        permissions: &[],
        uses_fallback: false,
    },
    MatrixRow {
        concern: ArchitecturalConcern::TypedObjectStorage,
        technology: "datastore_proto",
        rationale: "DataStore Proto with kotlinx.serialization stores typed state",
        dependencies: &[
            "androidx.datastore:datastore",
            "org.jetbrains.kotlinx:kotlinx-serialization-json",
        ],
        permissions: &[],
        uses_fallback: false,
    },
    MatrixRow {
        concern: ArchitecturalConcern::AsyncState,
        technology: "kotlin_coroutines_stateflow",
        rationale: "coroutines with StateFlow are the standard async model",
        dependencies: &["org.jetbrains.kotlinx:kotlinx-coroutines-android"],
        permissions: &[],
        uses_fallback: false,
    },
    MatrixRow {
        concern: ArchitecturalConcern::DeferredBackground,
        technology: "workmanager",
        rationale: "WorkManager survives process death and device restarts",
        dependencies: &["androidx.work:work-runtime-ktx"],
        permissions: &[],
        uses_fallback: false,
    },
    MatrixRow {
        concern: ArchitecturalConcern::ContinuousBackground,
        technology: "foreground_service",
        rationale: "continuous work needs a foreground service with a visible notification",
        dependencies: &["androidx.core:core-ktx"],
        permissions: &[
            "android.permission.FOREGROUND_SERVICE",
            "android.permission.POST_NOTIFICATIONS",
        ],
        uses_fallback: false,
    },
    MatrixRow {
        concern: ArchitecturalConcern::ExactAlarms,
        technology: "exact_alarm_scheduler",
        rationale: "exact clock-time work needs setExactAndAllowWhileIdle",
        dependencies: &[],
        permissions: &["android.permission.SCHEDULE_EXACT_ALARM"],
        uses_fallback: false,
    },
    MatrixRow {
        concern: ArchitecturalConcern::Networking,
        technology: "retrofit_okhttp",
        rationale: "Retrofit with OkHttp and kotlinx.serialization is the typed HTTP client",
        dependencies: &[
            "com.squareup.retrofit2:retrofit",
            "com.squareup.okhttp3:okhttp",
            "org.jetbrains.kotlinx:kotlinx-serialization-json",
        ],
        permissions: &["android.permission.INTERNET"],
        uses_fallback: false,
    },
    MatrixRow {
        concern: ArchitecturalConcern::ScreenNavigation,
        technology: "navigation_compose_type_safe",
        rationale: "Navigation Compose with type-safe routes replaces string parsing",
        dependencies: &["androidx.navigation:navigation-compose"],
        permissions: &[],
        uses_fallback: false,
    },
    MatrixRow {
        concern: ArchitecturalConcern::DependencyInjection,
        technology: "hilt",
        rationale: "Hilt validates the dependency graph at compile time for multi-module apps",
        dependencies: &[
            "com.google.dagger:hilt-android",
            "com.google.dagger:hilt-compiler",
        ],
        permissions: &[],
        uses_fallback: false,
    },
    MatrixRow {
        concern: ArchitecturalConcern::NativeModule,
        technology: "ndk_cmake",
        rationale: "a native module needs the NDK and CMake",
        dependencies: &[],
        permissions: &[],
        uses_fallback: false,
    },
];

/// The row for one classification.
pub fn matrix_row(concern: ArchitecturalConcern) -> &'static MatrixRow {
    MATRIX
        .iter()
        .find(|row| row.concern == concern)
        .expect("the closed-world matrix covers every classification")
}

/// One prohibited legacy pattern of technical architecture §73.2.
#[derive(Debug, Clone)]
pub struct ProhibitedPattern {
    /// The identifier or API the check matches: the row's primary token.
    pub pattern: &'static str,
    /// The other identifiers the same row covers (the table cell lists more
    /// than one API for one violation).
    pub also: &'static [&'static str],
    /// The violation category.
    pub category: &'static str,
    /// The approved replacement.
    pub replacement: &'static str,
}

/// The closed-world anti-pattern table of technical architecture §73.2, row
/// for row: `AsyncTask`; raw `Thread`/`Handler`; an unbonded background
/// `Service`; `SQLiteOpenHelper`; `ProgressDialog`; `findViewById`;
/// main-thread disk or network I/O; and a component with `<intent-filter>`
/// and no `android:exported`.
///
/// This table is the one TA §73.2 declares closed-world. A technology that
/// the prose merely discourages (RxJava is "strictly prohibited unless
/// pre-existing" in the matrix rationale) is not a row here and is not
/// rejected by [`prohibited_match`]; only the rows below are.
pub const PROHIBITED: &[ProhibitedPattern] = &[
    ProhibitedPattern {
        pattern: "android.os.AsyncTask",
        also: &[],
        category: "DEPRECATED_ASYNC_API",
        replacement: "Kotlin Coroutines (viewModelScope.launch, withContext(Dispatchers.IO))",
    },
    ProhibitedPattern {
        pattern: "java.lang.Thread",
        also: &["android.os.Handler"],
        category: "UNSTRUCTURED_CONCURRENCY",
        replacement: "Kotlin Coroutines structured concurrency",
    },
    ProhibitedPattern {
        pattern: "<service> without foregroundType or WorkManager wrapper",
        also: &[],
        category: "BACKGROUND_EXECUTION_LIMIT",
        replacement: "WorkManager (deferred) or ForegroundService (immediate user-facing)",
    },
    ProhibitedPattern {
        pattern: "android.database.sqlite.SQLiteOpenHelper",
        also: &[],
        category: "UNVERIFIED_SQL",
        replacement: "Room Database (@Database, @Entity, @Dao)",
    },
    ProhibitedPattern {
        pattern: "android.app.ProgressDialog",
        also: &[],
        category: "DEPRECATED_UI_DIALOG",
        replacement: "Material 3 CircularProgressIndicator or LinearProgressIndicator in Compose",
    },
    ProhibitedPattern {
        pattern: "findViewById",
        also: &[],
        category: "UNSAFE_VIEW_LOOKUP",
        replacement: "ViewBinding (binding.viewId) or Jetpack Compose declarative state",
    },
    ProhibitedPattern {
        pattern: "Main-thread disk / network I/O",
        also: &["NetworkOnMainThreadException"],
        category: "MAIN_THREAD_IO_HAZARD",
        replacement: "Coroutine with withContext(Dispatchers.IO)",
    },
    ProhibitedPattern {
        pattern: "missing android:exported",
        also: &[],
        category: "MANIFEST_MISSING_EXPORTED_ATTRIBUTE",
        replacement: "explicit android:exported=\"true\" or android:exported=\"false\" on every Activity, Service, and Receiver",
    },
];

/// Whether `candidate` names `token`.
///
/// A dotted, fully-qualified token is matched as a whole identifier segment:
/// `android.os.Handler` matches `android.os.Handler.postDelayed` and a Maven
/// coordinate that contains it, but `Thread` must not match the `Thread` of an
/// unrelated word such as `ThreadPoolExecutor`'s package shorthand, and
/// `findViewById` must not match `findViewByIdBinding`. The comparison is
/// ASCII case-insensitive, and the boundary rule is what keeps a legitimate
/// name such as `EncryptedSharedPreferences` from being read as a prohibited
/// API.
fn names_token(candidate: &str, token: &str) -> bool {
    let candidate = candidate.to_ascii_lowercase();
    let token = token.to_ascii_lowercase();
    if token.is_empty() {
        return false;
    }
    let mut from = 0;
    while let Some(offset) = candidate[from..].find(&token) {
        let start = from + offset;
        let end = start + token.len();
        let before_ok = start == 0
            || !candidate[..start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        let after_ok = end == candidate.len()
            || !candidate[end..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        if before_ok && after_ok {
            return true;
        }
        from = start + 1;
    }
    false
}

/// The prohibited pattern a requested dependency or API names, if any.
pub fn prohibited_match(candidate: &str) -> Option<&'static ProhibitedPattern> {
    PROHIBITED.iter().find(|pattern| {
        std::iter::once(pattern.pattern)
            .chain(pattern.also.iter().copied())
            .any(|token| names_token(candidate, token))
    })
}

/// Why a plan proposal was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TechnologyDefect {
    /// The proposal selects a user-facing template.
    TemplateSelectionRejected,
    /// The proposal asks the user to choose a framework.
    FrameworkSelectionRejected,
    /// The project target invariant fails (TA §73.2).
    TargetInvariant(ProjectTargetDefect),
    /// The proposal asks for a prohibited legacy technology.
    ProhibitedLegacyTechnology {
        /// The prohibited identifier.
        pattern: &'static str,
        /// The approved replacement.
        replacement: &'static str,
    },
    /// The resolved plan is not a valid canonical plan.
    InvalidPlan(PlanDefect),
}

impl TechnologyDefect {
    /// A stable code for logs and typed errors.
    pub fn code(self) -> &'static str {
        match self {
            Self::TemplateSelectionRejected => "TECHNOLOGY_TEMPLATE_SELECTION_REJECTED",
            Self::FrameworkSelectionRejected => "TECHNOLOGY_FRAMEWORK_SELECTION_REJECTED",
            Self::TargetInvariant(_) => "TECHNOLOGY_TARGET_INVARIANT",
            Self::ProhibitedLegacyTechnology { .. } => "TECHNOLOGY_PROHIBITED_LEGACY",
            Self::InvalidPlan(_) => "TECHNOLOGY_PLAN_INVALID",
        }
    }
}

/// The requirements and evidence a plan is resolved from. It carries no
/// template identifier, which is the point of TA §73.2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TechnologyRequirements {
    /// The plan identity the transaction will commit.
    pub plan_id: String,
    /// The owning project.
    pub project_id: String,
    /// The plan revision.
    pub revision: String,
    /// The capability profile the plan resolves to.
    pub capability_profile_id: String,
    /// The project target invariant.
    pub targets: ProjectTargets,
    /// The `CAP.ANDROID.*` capabilities the goal requires.
    pub requested_capabilities: Vec<String>,
    /// The requirement classifications to lower.
    pub concerns: Vec<ArchitecturalConcern>,
    /// Native modules the user's intent requires.
    pub native_modules: Vec<String>,
    /// Extra Maven coordinates the intent names; each is checked for a
    /// prohibited legacy technology.
    pub requested_dependencies: Vec<String>,
    /// The application package ID.
    pub package_id: String,
    /// The Android version code.
    pub version_code: u32,
    /// The Android version name.
    pub version_name: String,
    /// The minimum supported API level.
    pub min_sdk: u32,
    /// The target API level.
    pub target_sdk: u32,
    /// The compile API level.
    pub compile_sdk: u32,
    /// A user-facing template choice, which MUST be absent.
    pub template_selection: Option<String>,
    /// Framework-selection requirements, which MUST be empty.
    pub framework_selection: Vec<String>,
}

impl TechnologyRequirements {
    /// Requirements for a Compose Kotlin app on the pinned toolchain.
    pub fn compose(plan_id: &str, project_id: &str, package_id: &str) -> Self {
        Self {
            plan_id: plan_id.to_string(),
            project_id: project_id.to_string(),
            revision: "plan-revision-1".to_string(),
            capability_profile_id: format!("profile-{project_id}"),
            targets: ProjectTargets::android_apk(),
            // `CAP.ANDROID.GENERATE` is a registered product capability of
            // BS §5.7. `CAP.ANDROID.UI.COMPOSE` was not in any registry and is
            // not a capability id at all: the UI technology is the resolver's
            // output, never a capability name.
            requested_capabilities: vec!["CAP.ANDROID.GENERATE".to_string()],
            concerns: vec![ArchitecturalConcern::ReactiveUi],
            native_modules: Vec::new(),
            requested_dependencies: Vec::new(),
            package_id: package_id.to_string(),
            version_code: 1,
            version_name: "1.0.0".to_string(),
            min_sdk: 24,
            target_sdk: 35,
            compile_sdk: 35,
            template_selection: None,
            framework_selection: Vec::new(),
        }
    }
}

/// `AndroidTechnologyResolver`: deterministic lowering with no template and no
/// user-facing framework choice.
#[derive(Debug, Clone, Copy, Default)]
pub struct AndroidTechnologyResolver;

impl AndroidTechnologyResolver {
    /// Resolve a plan from the requirement classifications.
    pub fn resolve(
        requirements: &TechnologyRequirements,
    ) -> Result<AndroidTechnologyPlan, TechnologyDefect> {
        if requirements.template_selection.is_some() {
            return Err(TechnologyDefect::TemplateSelectionRejected);
        }
        if !requirements.framework_selection.is_empty() {
            return Err(TechnologyDefect::FrameworkSelectionRejected);
        }
        requirements
            .targets
            .validate()
            .map_err(TechnologyDefect::TargetInvariant)?;

        for candidate in requirements
            .requested_dependencies
            .iter()
            .chain(requirements.native_modules.iter())
        {
            if let Some(pattern) = prohibited_match(candidate) {
                return Err(TechnologyDefect::ProhibitedLegacyTechnology {
                    pattern: pattern.pattern,
                    replacement: pattern.replacement,
                });
            }
        }

        let mut rows: Vec<&'static MatrixRow> = Vec::new();
        for concern in &requirements.concerns {
            let row = matrix_row(*concern);
            if !rows.iter().any(|existing| existing.concern == row.concern) {
                rows.push(row);
            }
        }
        // The order the caller lists concerns in must not change the plan, so
        // the rows are sorted by classification before anything is derived.
        rows.sort_by_key(|row| row.concern);

        let mut dependencies: Vec<String> = Vec::new();
        for row in &rows {
            for dependency in row.dependencies {
                if !dependencies.iter().any(|existing| existing == dependency) {
                    dependencies.push((*dependency).to_string());
                }
            }
        }
        for dependency in &requirements.requested_dependencies {
            if !dependencies.iter().any(|existing| existing == dependency) {
                dependencies.push(dependency.clone());
            }
        }

        let mut permissions: Vec<String> = Vec::new();
        for row in &rows {
            for permission in row.permissions {
                if !permissions.iter().any(|existing| existing == permission) {
                    permissions.push((*permission).to_string());
                }
            }
        }

        let native = requirements
            .concerns
            .contains(&ArchitecturalConcern::NativeModule)
            || !requirements.native_modules.is_empty();
        let mut languages = vec![SelectedLanguage::Kotlin];
        if native {
            languages.push(SelectedLanguage::Cpp);
        }
        let ui_system = if requirements
            .concerns
            .contains(&ArchitecturalConcern::LegacySdkUi)
        {
            UiSystem::Mixed
        } else {
            UiSystem::JetpackCompose
        };

        let mut test_frameworks = vec!["junit".to_string(), "espresso".to_string()];
        test_frameworks.push("compose_ui_test".to_string());

        let mut rationale: Vec<&str> = rows.iter().map(|row| row.rationale).collect();
        if rationale.is_empty() {
            rationale.push("Compose with Material 3 is the standard default for new Android UI");
        }

        let uses_fallback = rows.iter().any(|row| row.uses_fallback);
        let mut alternatives_considered = Vec::new();
        if requirements
            .concerns
            .contains(&ArchitecturalConcern::LegacySdkUi)
        {
            alternatives_considered.push(TechnologyAlternative {
                technology: "jetpack_compose_only".to_string(),
                rejection_reason:
                    "a required library has no Compose binding, so view interop is required"
                        .to_string(),
            });
        }
        if requirements
            .concerns
            .contains(&ArchitecturalConcern::ReactiveUi)
        {
            alternatives_considered.push(TechnologyAlternative {
                technology: "android_xml_views".to_string(),
                rejection_reason: "XML views carry lifecycle binding defects that Compose removes"
                    .to_string(),
            });
        }

        let plan = AndroidTechnologyPlan {
            plan_id: requirements.plan_id.clone(),
            project_id: requirements.project_id.clone(),
            revision: requirements.revision.clone(),
            capability_profile_id: requirements.capability_profile_id.clone(),
            requested_capabilities: requirements.requested_capabilities.clone(),
            selected_languages: languages,
            ui_system: Some(ui_system),
            native_modules: requirements.native_modules.clone(),
            build_system: Some(BuildSystem::GradleKotlin),
            gradle_version: Some(PINNED_GRADLE.to_string()),
            agp_version: Some(PINNED_AGP.to_string()),
            kotlin_version: Some(PINNED_KOTLIN.to_string()),
            compile_sdk: Some(requirements.compile_sdk),
            target_sdk: Some(requirements.target_sdk),
            min_sdk: Some(requirements.min_sdk),
            ndk_version: native.then(|| PINNED_NDK.to_string()),
            cmake_version: native.then(|| PINNED_CMAKE.to_string()),
            package_id: Some(requirements.package_id.clone()),
            version_code: Some(requirements.version_code),
            version_name: Some(requirements.version_name.clone()),
            permissions,
            features: Vec::new(),
            services: Vec::new(),
            dependencies,
            test_frameworks,
            validation_plan: None,
            rationale: rationale.join("; "),
            confidence: if uses_fallback { 0.9 } else { 1.0 },
            alternatives_considered,
            locked_at: String::new(),
            locked_by: String::new(),
        };
        plan.validate().map_err(TechnologyDefect::InvalidPlan)?;
        Ok(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_domain::construction::DeploymentArtifact;

    fn requirements() -> TechnologyRequirements {
        TechnologyRequirements::compose("plan-1", "project-1", "com.example.notes")
    }

    #[test]
    fn the_matrix_covers_every_classification_and_each_row_resolves() {
        for concern in [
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
            let row = matrix_row(concern);
            assert_eq!(row.concern, concern);
            assert!(!row.technology.is_empty());
            assert!(!row.rationale.is_empty());
        }
    }

    #[test]
    fn a_plain_app_resolves_to_compose_kotlin_on_the_pinned_toolchain() {
        let plan = AndroidTechnologyResolver::resolve(&requirements()).expect("the plan resolves");
        assert_eq!(plan.ui_system, Some(UiSystem::JetpackCompose));
        assert_eq!(plan.selected_languages, vec![SelectedLanguage::Kotlin]);
        assert_eq!(plan.gradle_version.as_deref(), Some(PINNED_GRADLE));
        assert_eq!(plan.agp_version.as_deref(), Some(PINNED_AGP));
        assert_eq!(plan.ndk_version, None);
        assert_eq!(plan.confidence, 1.0);
        assert_eq!(plan.validate(), Ok(()));
        assert!(plan.rationale.contains("Compose"));
        assert!(!plan.dependencies.is_empty());
    }

    #[test]
    fn a_template_selection_or_a_framework_requirement_is_rejected() {
        let mut templated = requirements();
        templated.template_selection = Some("notes-template".into());
        assert_eq!(
            AndroidTechnologyResolver::resolve(&templated),
            Err(TechnologyDefect::TemplateSelectionRejected)
        );
        let mut framework = requirements();
        framework.framework_selection = vec!["choose a framework".into()];
        assert_eq!(
            AndroidTechnologyResolver::resolve(&framework),
            Err(TechnologyDefect::FrameworkSelectionRejected)
        );
    }

    #[test]
    fn a_non_android_target_is_rejected_before_any_resolution() {
        let mut requirements = requirements();
        requirements.targets.target_platforms = vec!["ios".into()];
        assert_eq!(
            AndroidTechnologyResolver::resolve(&requirements),
            Err(TechnologyDefect::TargetInvariant(
                ProjectTargetDefect::TargetIsNotAndroidOnly
            ))
        );
        assert_eq!(
            TechnologyDefect::TargetInvariant(ProjectTargetDefect::TargetIsNotAndroidOnly).code(),
            "TECHNOLOGY_TARGET_INVARIANT"
        );
    }

    #[test]
    fn a_prohibited_legacy_library_is_rejected_with_its_replacement() {
        let mut requirements = requirements();
        requirements
            .requested_dependencies
            .push("android.arch.lifecycle:android.os.AsyncTask".into());
        match AndroidTechnologyResolver::resolve(&requirements) {
            Err(TechnologyDefect::ProhibitedLegacyTechnology {
                pattern,
                replacement,
            }) => {
                assert_eq!(pattern, "android.os.AsyncTask");
                assert!(!replacement.is_empty());
            }
            other => panic!("expected a prohibited-technology rejection, got {other:?}"),
        }
    }

    #[test]
    fn the_anti_pattern_table_maps_every_entry_to_a_replacement() {
        // The eight rows of the closed-world table in TA §73.2.
        assert_eq!(PROHIBITED.len(), 8);
        for pattern in PROHIBITED {
            assert!(!pattern.replacement.is_empty());
            assert!(!pattern.category.is_empty());
            assert_eq!(
                prohibited_match(pattern.pattern).map(|found| found.pattern),
                Some(pattern.pattern)
            );
        }
        assert!(prohibited_match("androidx.room:room-runtime").is_none());
    }

    #[test]
    fn the_anti_pattern_table_is_the_closed_world_ta_73_2_table() {
        // Every row TA §73.2 prohibits, and no row it does not.
        assert!(prohibited_match("android.os.AsyncTask").is_some());
        assert!(prohibited_match("java.lang.Thread").is_some());
        assert!(prohibited_match("android.os.Handler").is_some());
        assert!(prohibited_match("android.database.sqlite.SQLiteOpenHelper").is_some());
        assert!(prohibited_match("android.app.ProgressDialog").is_some());
        assert!(prohibited_match("findViewById").is_some());
        assert!(prohibited_match("NetworkOnMainThreadException").is_some());
        // RxJava is discouraged in the matrix rationale but is not a row of the
        // closed-world table, so it is not rejected by this matcher.
        assert!(prohibited_match("io.reactivex.rxjava3:rxjava").is_none());
    }

    #[test]
    fn a_legitimate_name_that_contains_a_prohibited_word_is_not_rejected() {
        // `EncryptedSharedPreferences` is the approved encrypted store, not a
        // prohibited main-thread SharedPreferences use.
        assert!(prohibited_match("androidx.security:security-crypto").is_none());
        assert!(prohibited_match("EncryptedSharedPreferences").is_none());
        assert!(prohibited_match("com.example:my-thread-pool").is_none());
        assert!(prohibited_match("androidx.work:work-runtime-ktx").is_none());
    }

    #[test]
    fn concern_tokens_are_the_canonical_ta_73_2_labels() {
        // The exact Architectural Concern labels of the closed-world matrix.
        for (concern, label) in [
            (
                ArchitecturalConcern::ReactiveUi,
                "UI Presentation (Default)",
            ),
            (
                ArchitecturalConcern::LegacySdkUi,
                "UI Presentation (Specialized)",
            ),
            (
                ArchitecturalConcern::RelationalStorage,
                "Local Relational Storage",
            ),
            (
                ArchitecturalConcern::KeyValueState,
                "Local Key-Value / State",
            ),
            (
                ArchitecturalConcern::TypedObjectStorage,
                "Local Typed Object Storage",
            ),
            (ArchitecturalConcern::AsyncState, "Asynchrony and State"),
            (
                ArchitecturalConcern::DeferredBackground,
                "Deferred / Periodic Background",
            ),
            (
                ArchitecturalConcern::ContinuousBackground,
                "Continuous Active Background",
            ),
            (ArchitecturalConcern::ExactAlarms, "Exact Time Alarms"),
            (ArchitecturalConcern::Networking, "Networking and HTTP"),
            (ArchitecturalConcern::ScreenNavigation, "Screen Navigation"),
            (
                ArchitecturalConcern::DependencyInjection,
                "Dependency Injection",
            ),
            (
                ArchitecturalConcern::NativeModule,
                "NDK/CMake native modules",
            ),
        ] {
            assert_eq!(concern.as_str(), label);
            // The old tokens were invented lowercase dotted ids such as
            // `ui.reactive`, which no registry contains.
            assert!(!concern.as_str().contains('.'));
        }
    }

    #[test]
    fn requested_capabilities_use_a_registered_product_capability() {
        let plan = AndroidTechnologyResolver::resolve(&requirements()).expect("the plan resolves");
        assert_eq!(plan.requested_capabilities, vec!["CAP.ANDROID.GENERATE"]);
    }

    #[test]
    fn relational_storage_and_networking_add_their_components_and_permissions() {
        let mut requirements = requirements();
        requirements
            .concerns
            .push(ArchitecturalConcern::RelationalStorage);
        requirements.concerns.push(ArchitecturalConcern::Networking);
        let plan = AndroidTechnologyResolver::resolve(&requirements).expect("the plan resolves");
        assert!(
            plan.dependencies
                .iter()
                .any(|dependency| dependency.starts_with("androidx.room:room-runtime"))
        );
        assert!(
            plan.dependencies
                .iter()
                .any(|dependency| dependency.starts_with("com.squareup.retrofit2"))
        );
        assert_eq!(plan.permissions, vec!["android.permission.INTERNET"]);
        assert!(
            plan.test_frameworks
                .iter()
                .any(|framework| framework == "compose_ui_test")
        );
    }

    #[test]
    fn a_native_module_adds_cpp_ndk_and_cmake() {
        let mut requirements = requirements();
        requirements
            .concerns
            .push(ArchitecturalConcern::NativeModule);
        requirements
            .native_modules
            .push("com.example:native-codec".into());
        let plan = AndroidTechnologyResolver::resolve(&requirements).expect("the plan resolves");
        assert!(plan.selected_languages.contains(&SelectedLanguage::Cpp));
        assert_eq!(plan.ndk_version.as_deref(), Some(PINNED_NDK));
        assert_eq!(plan.cmake_version.as_deref(), Some(PINNED_CMAKE));
        assert_eq!(
            plan.adapter(),
            Some(nirman_domain::construction::AndroidTechnologyAdapter::KotlinNativeMixed)
        );
    }

    #[test]
    fn an_aab_deployment_without_a_packaging_profile_is_rejected() {
        let mut requirements = requirements();
        requirements.targets.deployment_artifacts = vec![DeploymentArtifact::Aab];
        assert_eq!(
            AndroidTechnologyResolver::resolve(&requirements),
            Err(TechnologyDefect::TargetInvariant(
                ProjectTargetDefect::DeploymentArtifactNotAllowed
            ))
        );
    }

    #[test]
    fn the_resolution_is_deterministic() {
        let mut first = requirements();
        first.concerns.push(ArchitecturalConcern::RelationalStorage);
        first.concerns.push(ArchitecturalConcern::Networking);
        let mut second = first.clone();
        second.concerns.reverse();
        let a = AndroidTechnologyResolver::resolve(&first).expect("resolves");
        let b = AndroidTechnologyResolver::resolve(&second).expect("resolves");
        assert_eq!(a.dependencies, b.dependencies);
        assert_eq!(a.permissions, b.permissions);
        assert_eq!(a.fingerprint(), b.fingerprint());
    }
}
