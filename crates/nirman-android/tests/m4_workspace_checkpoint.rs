//! Workspace creation, source identity, and the pre-mutation checkpoint on a real
//! directory tree (build spec §79.14 and §11.5).

use nirman_android::roots;
use nirman_android::workspace::{
    CheckpointTier, CheckpointValidity, ProjectRecord, RetentionClass, WorkspaceDefect,
    checkpoint_before_mutation, observe_source, plan_workspace,
};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// The tests share one probe directory, so they run one at a time.
fn probe_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

const SID: &str = "S-1-5-21-1111111111-2222222222-3333333333-1001";
const PROJECT_ID: &str = "0a1b2c3d";

fn probe_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("workspace-probe")
}

/// The managed shape, mounted under the target directory so the probe never
/// writes to the real `C:\Nirman`.
fn probe_shape_root() -> String {
    probe_root()
        .join("Nirman")
        .join(roots::sid8(SID))
        .join("p")
        .join(PROJECT_ID)
        .to_string_lossy()
        .into_owned()
}

/// The managed root is `C:\Nirman`, which a test must never write to, so the
/// guard accepts a root under the same `\\Nirman\\<sid8>\\p\\<project id>` shape
/// and the test mounts that shape under the target directory.
fn project() -> ProjectRecord {
    ProjectRecord {
        id: PROJECT_ID.to_string(),
        name: "M4 workspace probe".to_string(),
        root_path: probe_shape_root(),
        project_type: "android".to_string(),
        framework: "android-jetpack-compose".to_string(),
        target_platforms: vec!["android".to_string()],
        created_at: "2026-12-10T00:00:00Z".to_string(),
        updated_at: "2026-12-10T00:00:00Z".to_string(),
        active_checkpoint_id: None,
        provider_profile_id: None,
        policy_id: None,
    }
}

fn fresh_project() -> ProjectRecord {
    // Each test owns its tree: a leftover from another test's run must not leak
    // into this one's fingerprint.
    let _ = std::fs::remove_dir_all(probe_root());
    project()
}

#[test]
fn a_new_workspace_is_created_with_a_source_identity_and_a_task_checkpoint() {
    let _guard = probe_lock()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let project = fresh_project();
    let root = PathBuf::from(&project.root_path);
    std::fs::create_dir_all(root.join("app/src/main")).expect("the layout is creatable");
    std::fs::write(
        root.join("app/src/main/MainActivity.kt"),
        "class MainActivity\n",
    )
    .expect("the source file is writable");
    std::fs::write(root.join("app/AndroidManifest.xml"), "<manifest/>").expect("the manifest");

    let identity = observe_source(&root, "lock-hash", "plan-hash").expect("the source is observed");
    assert_eq!(
        identity.content_hashes.len(),
        2,
        "{:?}",
        identity.content_hashes
    );
    assert_eq!(
        identity.content_hashes.keys().cloned().collect::<Vec<_>>(),
        vec![
            "app/AndroidManifest.xml".to_string(),
            "app/src/main/MainActivity.kt".to_string()
        ],
        "paths are POSIX-normalised and sorted"
    );
    assert_eq!(identity.source_fingerprint.len(), 64);
    assert!(identity.revision_reference().starts_with("source:"));
    assert!(identity.revision_reference().ends_with(":2"));

    // A content change must change the fingerprint; a no-op observation must not.
    assert_eq!(
        observe_source(&root, "lock-hash", "plan-hash")
            .expect("stable")
            .source_fingerprint,
        identity.source_fingerprint,
        "an unchanged tree has an unchanged fingerprint"
    );
    std::fs::write(
        root.join("app/src/main/MainActivity.kt"),
        "class MainActivity2\n",
    )
    .expect("the edit is writable");
    let changed = observe_source(&root, "lock-hash", "plan-hash").expect("re-observed");
    assert_ne!(changed.source_fingerprint, identity.source_fingerprint);

    // The toolchain lock and technology plan are part of the fingerprint.
    let relocked = observe_source(&root, "lock-hash-2", "plan-hash").expect("relocked");
    assert_ne!(relocked.source_fingerprint, changed.source_fingerprint);
    let replanned = observe_source(&root, "lock-hash", "plan-hash-2").expect("replanned");
    assert_ne!(replanned.source_fingerprint, changed.source_fingerprint);

    std::fs::remove_dir_all(&root).expect("the probe tree is removable");
}

#[test]
fn a_checkpoint_binds_the_revision_and_detects_a_later_mutation() {
    let _guard = probe_lock()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let mut project = fresh_project();
    // The guard compares path strings, so the root must be absolute without a
    // relative `..` segment: creating the account prefix resolves it.
    let workspace_dir = PathBuf::from(&project.root_path);
    std::fs::create_dir_all(workspace_dir.parent().expect("the workspace has a parent"))
        .expect("the account prefix is creatable");
    std::fs::create_dir(&workspace_dir).expect("the workspace directory is creatable");
    // Recorded as the revision that exists before creation is asked for below.
    std::fs::write(
        workspace_dir.join("settings.gradle.kts"),
        "rootProject.name = \"app\"\n",
    )
    .expect("the settings file is writable");
    // The guard compares path strings, so the recorded root must be absolute
    // without a relative segment and without the runtime's `\\?\` prefix.
    let resolved = std::fs::canonicalize(&project.root_path).expect("the path resolves");
    let root = PathBuf::from(
        resolved
            .to_string_lossy()
            .strip_prefix(r"\\?\")
            .unwrap_or(&resolved.to_string_lossy())
            .to_string(),
    );
    project.root_path = root.to_string_lossy().into_owned();
    let planned = plan_workspace(SID, project, "lock-hash", "plan-hash")
        .expect("the existing managed-shape workspace is accepted");
    // The checkpoint is taken from the plan, before the root is created or
    // changed, so the record cannot describe a revision it never saw.
    let checkpoint =
        checkpoint_before_mutation(&planned, "task-1", "workspace-1", "2026-12-10T00:00:00Z");
    let workspace = planned
        .create("lock-hash", "plan-hash")
        .expect("the workspace is created");
    assert!(root.is_dir());
    assert_eq!(
        workspace
            .source
            .content_hashes
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        vec!["settings.gradle.kts".to_string()],
        "the checkpoint binds the revision that exists"
    );
    assert_eq!(
        workspace.project.target_platforms,
        vec!["android".to_string()]
    );

    assert_eq!(checkpoint.tier, CheckpointTier::Task);
    assert_eq!(checkpoint.validity, CheckpointValidity::Valid);
    assert_eq!(checkpoint.retention_class, RetentionClass::Initial);
    assert!(
        !checkpoint.retention_class.is_prunable(),
        "an INITIAL checkpoint is never pruned"
    );
    assert_eq!(
        checkpoint.source_fingerprint, workspace.source.source_fingerprint,
        "the mutation kept the revision the checkpoint describes"
    );
    assert_eq!(
        checkpoint.revision_reference,
        workspace.source.revision_reference()
    );
    assert!(
        !checkpoint.known_good,
        "no validation has run, so it is not known-good"
    );
    assert_eq!(
        checkpoint.file_paths,
        vec!["settings.gradle.kts".to_string()]
    );

    assert!(
        checkpoint
            .matches(&root, "lock-hash", "plan-hash")
            .expect("the tree is readable"),
        "an unmutated workspace still matches its checkpoint"
    );

    // A mutation after the checkpoint must break the match: the checkpoint cannot
    // be silently reused as the state after a change it never saw.
    std::fs::write(
        root.join("settings.gradle.kts"),
        "rootProject.name = \"app2\"\n",
    )
    .expect("the mutation is writable");
    assert!(
        !checkpoint
            .matches(&root, "lock-hash", "plan-hash")
            .expect("the tree is readable")
    );

    std::fs::remove_dir_all(&root).expect("the probe tree is removable");
}

#[test]
fn a_root_outside_the_managed_prefix_is_refused() {
    let _guard = probe_lock()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let mut project = fresh_project();
    project.root_path = r"C:\Users\someone\Desktop\MyProject".to_string();
    let outcome = plan_workspace(SID, project, "lock-hash", "plan-hash");
    match outcome {
        Err(WorkspaceDefect::OutsideTheManagedRoot { expected, .. }) => {
            assert!(expected.starts_with(r"C:\Nirman\"), "{expected}");
            assert!(expected.ends_with(r"\p\0a1b2c3d\"), "{expected}");
        }
        other => panic!("a profile root must be refused, got {other:?}"),
    }
}

#[test]
fn a_project_id_that_is_not_one_path_segment_is_refused() {
    let _guard = probe_lock()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let mut project = fresh_project();
    project.id = "../escape".to_string();
    assert!(matches!(
        plan_workspace(SID, project, "lock-hash", "plan-hash"),
        Err(WorkspaceDefect::InvalidProjectId(_))
    ));
}

#[test]
fn a_root_that_only_contains_the_shape_is_refused() {
    let _guard = probe_lock()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    // Guards against a prefix match: a root whose ancestor happens to hold the
    // managed shape is not itself under the managed root.
    let mut project = fresh_project();
    project.root_path = format!("{}-sibling", project.root_path);
    assert!(matches!(
        plan_workspace(SID, project, "lock-hash", "plan-hash"),
        Err(WorkspaceDefect::OutsideTheManagedRoot { .. })
    ));
}

#[test]
fn a_workspace_whose_targets_are_not_android_only_is_refused() {
    let _guard = probe_lock()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let mut project = fresh_project();
    project.target_platforms = vec!["android".to_string(), "windows".to_string()];
    let outcome = plan_workspace(SID, project, "lock-hash", "plan-hash");
    assert!(
        matches!(outcome, Err(WorkspaceDefect::InvalidProjectId(_))),
        "{outcome:?}"
    );
}

#[test]
fn planning_a_workspace_writes_nothing_and_the_checkpoint_precedes_the_root() {
    let _guard = probe_lock()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let project = fresh_project();
    let root = PathBuf::from(&project.root_path);
    assert!(!root.exists(), "the probe tree starts absent");

    let planned = plan_workspace(SID, project, "lock-hash", "plan-hash")
        .expect("an absent managed-shape root is admissible");
    assert!(
        !root.exists(),
        "planning inspects the root and must not create it"
    );
    let checkpoint =
        checkpoint_before_mutation(&planned, "task-1", "workspace-1", "2026-12-10T00:00:00Z");
    assert!(
        !root.exists(),
        "the checkpoint is durable before the root exists"
    );
    assert!(
        checkpoint.file_paths.is_empty(),
        "an absent root holds no file"
    );
    assert!(checkpoint.revision_reference.ends_with(":0"));

    let workspace = planned
        .create("lock-hash", "plan-hash")
        .expect("the root is created");
    assert!(root.is_dir());
    assert_eq!(
        workspace.source.source_fingerprint, checkpoint.source_fingerprint,
        "creating directories changes no file, so the revision holds"
    );
    assert!(
        checkpoint
            .matches(&root, "lock-hash", "plan-hash")
            .expect("the tree is readable"),
        "the pre-mutation checkpoint still describes the created workspace"
    );

    std::fs::remove_dir_all(&root).expect("the probe tree is removable");
}

#[test]
fn a_managed_shape_nested_under_the_desktop_is_refused() {
    let _guard = probe_lock()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let mut project = fresh_project();
    // The full `Nirman\<sid8>\p\<id>` shape under a user-content directory is
    // exactly what a suffix match admitted and BS §79.14 forbids.
    project.root_path = format!(
        r"C:\Users\someone\Desktop\Nirman\{}\p\{}",
        roots::sid8(SID),
        PROJECT_ID
    );
    assert!(matches!(
        plan_workspace(SID, project, "lock-hash", "plan-hash"),
        Err(WorkspaceDefect::OutsideTheManagedRoot { .. })
    ));
    // The same shape under a OneDrive-synced folder is refused as well.
    let mut project = fresh_project();
    project.root_path = format!(
        r"C:\Users\someone\OneDrive\Nirman\{}\p\{}",
        roots::sid8(SID),
        PROJECT_ID
    );
    assert!(matches!(
        plan_workspace(SID, project, "lock-hash", "plan-hash"),
        Err(WorkspaceDefect::OutsideTheManagedRoot { .. })
    ));
}

#[test]
fn a_project_id_that_is_not_the_eight_character_segment_is_refused() {
    let _guard = probe_lock()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let mut project = fresh_project();
    project.id = "proj-too-long".to_string();
    assert!(matches!(
        plan_workspace(SID, project, "lock-hash", "plan-hash"),
        Err(WorkspaceDefect::InvalidProjectId(_))
    ));
}

#[test]
fn generated_build_output_does_not_change_the_source_identity() {
    let _guard = probe_lock()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let root = probe_root().join("fingerprint-probe");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("app/src/main")).expect("the layout is creatable");
    std::fs::write(
        root.join("app/src/main/MainActivity.kt"),
        "class MainActivity\n",
    )
    .expect("the source file is writable");
    let before = observe_source(&root, "lock-hash", "plan-hash").expect("observed");

    // A build writes into `build/` and the Gradle cache writes into `.gradle/`;
    // neither is part of the source revision.
    std::fs::create_dir_all(root.join("app/build/intermediates")).expect("build output");
    std::fs::write(root.join("app/build/intermediates/classes.dex"), "dex").expect("output");
    std::fs::create_dir_all(root.join(".gradle/caches")).expect("gradle cache");
    std::fs::write(root.join(".gradle/caches/journal"), "cache").expect("cache");
    // Credentials and machine-local configuration are excluded too.
    std::fs::write(root.join("local.properties"), "sdk.dir=C:\\\\SDK\n").expect("local config");
    std::fs::write(root.join("release.jks"), "keystore").expect("keystore");

    let after = observe_source(&root, "lock-hash", "plan-hash").expect("re-observed");
    assert_eq!(
        after.source_fingerprint, before.source_fingerprint,
        "a build that changed no source must not make a checkpoint stale"
    );
    assert_eq!(after.content_hashes, before.content_hashes);

    std::fs::remove_dir_all(&root).expect("the probe tree is removable");
}
