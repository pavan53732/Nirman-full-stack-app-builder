namespace Nirman.App.Presentation;

/// <summary>
/// The durable event types the supervisor actually commits, spelled exactly as
/// the Rust writers spell them. Each constant names its writer so a rename in a
/// crate is a compile-time miss here rather than a silently empty projection.
/// <para>
/// The set is deliberately not normalized: the supervisor records the
/// permission facts as <c>approval_*</c> (technical architecture §16.2.1), the
/// command facts with the registry's <c>event.</c> prefix
/// (<c>crates/nirman-ipc/src/lib.rs</c>), and the record facts with a dotted
/// namespace. A projection may only be fed by a name on this list.
/// </para>
/// </summary>
public static class DurableEventTypes
{
    /// <summary>A durable approval request was created (<c>nirman-policy</c>, BS §11.4).</summary>
    public const string ApprovalRequested = "approval_requested";

    /// <summary>The request was granted (<c>nirman-policy</c>, BS §11.4).</summary>
    public const string ApprovalGranted = "approval_granted";

    /// <summary>The request was denied (<c>nirman-policy</c>, BS §11.4).</summary>
    public const string ApprovalDenied = "approval_denied";

    /// <summary>The request expired by context change or by the clock (BS §26.13).</summary>
    public const string ApprovalExpired = "approval_expired";

    /// <summary>The committed answer to a pending request (<c>approval_store.rs</c>).</summary>
    public const string DecisionResolve = "event.decision_resolve";

    /// <summary>A preview session was started (<c>preview_commands.rs</c>).</summary>
    public const string PreviewStart = "event.preview_start";

    /// <summary>A preview session was stopped (<c>preview_commands.rs</c>).</summary>
    public const string PreviewStop = "event.preview_stop";

    /// <summary>A preview candidate was promoted (<c>preview_commands.rs</c>).</summary>
    public const string PreviewPromote = "event.preview_promote";

    /// <summary>A preview observation advanced the pipeline (<c>preview_commands.rs</c>).</summary>
    public const string PreviewObservation = "event.preview_observation";

    /// <summary>A managed emulator session opened (<c>preview_commands.rs</c>).</summary>
    public const string DeviceSessionStarted = "device.session_started";

    /// <summary>A managed emulator session ended (<c>preview_commands.rs</c>).</summary>
    public const string DeviceSessionEnded = "device.session_ended";

    /// <summary>A worker handoff was submitted (<c>worker_commands.rs</c>).</summary>
    public const string WorkerHandoffSubmit = "event.worker_handoff_submit";

    /// <summary>A worker handoff was acknowledged (<c>worker_commands.rs</c>).</summary>
    public const string WorkerHandoffAcknowledge = "event.worker_handoff_acknowledge";

    /// <summary>Worker state was reconciled against the observed attempt (<c>worker_commands.rs</c>).</summary>
    public const string WorkerReconcile = "event.worker_reconcile";

    /// <summary>One worker step was recorded (<c>worker_commands.rs</c>).</summary>
    public const string WorkerStep = "event.worker_step";

    /// <summary>A worker claimed a task (build spec §76.1 registry).</summary>
    public const string WorkerTaskClaim = "event.worker_task_claim";

    /// <summary>A conversation continuation committed (<c>conversation.rs</c>).</summary>
    public const string ConversationContinue = "event.conversation_continue";

    /// <summary>A task instruction was recorded (<c>conversation.rs</c>).</summary>
    public const string TaskSubmitInstruction = "event.task_submit_instruction";

    /// <summary>A conversation aggregate was persisted (<c>conversation.rs</c>).</summary>
    public const string ConversationPersisted = "conversation.persisted";

    /// <summary>A pending conversation rebase was resolved (<c>conversation.rs</c>).</summary>
    public const string ConversationRebaseResolved = "conversation.rebase_resolved";

    /// <summary>A continuation was refused (<c>conversation.rs</c>).</summary>
    public const string ConversationContinuationRefused = "conversation.continuation_refused";

    /// <summary>One durable evidence record (<c>evidence_projection.rs</c>).</summary>
    public const string EvidenceRecorded = "evidence.recorded";

    /// <summary>A validation command completed (<c>tools.rs</c>).</summary>
    public const string ValidationCompleted = "validation.completed";

    /// <summary>A build-gate certification decision was recorded (<c>tools.rs</c>).</summary>
    public const string CertificationDecided = "certification.decided";

    /// <summary>A completion evaluation decision was recorded (<c>tools.rs</c>).</summary>
    public const string CompletionDecided = "completion.decided";

    /// <summary>A task transition committed (<c>ledger.rs</c>).</summary>
    public const string TaskStateChanged = "task.state_changed";

    /// <summary>A task transition was refused (<c>ledger.rs</c>).</summary>
    public const string TaskTransitionRejected = "task.transition_rejected";

    /// <summary>A product session was created (<c>ledger.rs</c>).</summary>
    public const string SessionCreated = "session.created";

    /// <summary>A product-lifecycle transition committed (<c>ledger.rs</c>).</summary>
    public const string SessionStateChanged = "session.state_changed";

    /// <summary>A product-lifecycle transition was refused (<c>ledger.rs</c>).</summary>
    public const string SessionTransitionRejected = "session.transition_rejected";

    /// <summary>A workspace checkpoint was snapshotted (<c>tools.rs</c>).</summary>
    public const string CheckpointSnapshot = "checkpoint.snapshot";

    /// <summary>The last known-good checkpoint was restored (<c>checkpoint.rs</c>).</summary>
    public const string CheckpointRestored = "checkpoint_restored";

    /// <summary>A workspace rollback ran (<c>tools.rs</c>).</summary>
    public const string ToolRollback = "tool.rollback";

    /// <summary>A file was written by an authorized tool (<c>tools.rs</c>).</summary>
    public const string ToolFileWritten = "tool.file.written";

    /// <summary>A file was patched by an authorized tool (<c>tools.rs</c>).</summary>
    public const string ToolFilePatched = "tool.file.patched";

    /// <summary>A command was executed by an authorized tool (<c>tools.rs</c>).</summary>
    public const string ToolCommandExecuted = "tool.command.executed";

    /// <summary>The host environment was classified (<c>android.rs</c>).</summary>
    public const string EnvironmentClassified = "environment.classified";

    /// <summary>The Android toolchain was provisioned (<c>android.rs</c>).</summary>
    public const string EnvironmentToolchainProvisioned = "environment.toolchain.provisioned";

    /// <summary>The Android construction contract was created (<c>android.rs</c>).</summary>
    public const string AndroidConstructionCreated = "android.construction.created";

    /// <summary>The technology plan was resolved (<c>android.rs</c>).</summary>
    public const string AndroidTechnologyPlanResolved = "android.technology.plan.resolved";

    /// <summary>The preflight report was assembled (<c>android.rs</c>).</summary>
    public const string AndroidPreflightReportAssembled = "android.preflight.report_assembled";

    /// <summary>The Android project was synthesized (<c>android.rs</c>).</summary>
    public const string AndroidSynthesisBuilt = "android.synthesis.built";

    /// <summary>The Android workspace was created (<c>android.rs</c>).</summary>
    public const string AndroidWorkspaceCreated = "android.workspace.created";

    /// <summary>The Android project was scaffolded (<c>conversation_commands.rs</c> mutation list).</summary>
    public const string AndroidProjectScaffold = "android.project.scaffold";

    /// <summary>An artifact build started (<c>artifact_build.rs</c>).</summary>
    public const string ArtifactBuildStarted = "artifact.build.started";

    /// <summary>An artifact build completed (<c>artifact_build.rs</c>).</summary>
    public const string ArtifactBuildCompleted = "artifact.build.completed";

    /// <summary>An artifact build failed terminally (<c>artifact_build.rs</c>).</summary>
    public const string ArtifactBuildFailed = "artifact.build.failed";

    /// <summary>An export was verified (<c>export.rs</c>).</summary>
    public const string ArtifactExportVerified = "artifact.export.verified";

    /// <summary>An export failed (<c>export.rs</c>).</summary>
    public const string ArtifactExportFailed = "artifact.export.failed";

    /// <summary>An export was blocked (<c>export.rs</c>).</summary>
    public const string ArtifactExportBlocked = "artifact.export.blocked";

    /// <summary>An export outcome is not terminal yet (<c>export.rs</c>).</summary>
    public const string ArtifactExportUnresolved = "artifact.export.unresolved";

    /// <summary>An export waits on an approval (<c>export.rs</c>).</summary>
    public const string ArtifactExportApprovalRequired = "artifact.export.approval_required";

    /// <summary>A restart rehydrated the project's durable state (<c>runtime.rs</c>).</summary>
    public const string RuntimeRehydrated = "runtime.rehydrated";

    /// <summary>A provider profile was updated (<c>settings.rs</c>).</summary>
    public const string SettingsProviderUpdated = "settings.provider.updated";

    /// <summary>A project was opened (<c>main.rs</c>).</summary>
    public const string ProjectOpened = "project.opened";
}
