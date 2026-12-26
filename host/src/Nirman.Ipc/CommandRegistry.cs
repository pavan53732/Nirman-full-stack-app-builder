using System.Text.Json.Serialization;

namespace Nirman.Ipc;

/// <summary>
/// The transaction domain a command runs in (build spec §76.4, technical
/// architecture §36.5), mirroring <c>TransactionDomain</c> in
/// <c>crates/nirman-ipc/src/lib.rs</c>.
/// </summary>
[JsonConverter(typeof(JsonStringEnumConverter<TransactionDomain>))]
public enum TransactionDomain
{
    /// <summary>Local ledger and workspace state.</summary>
    [JsonStringEnumMemberName("LOCAL")]
    Local,

    /// <summary>Emulator and device state.</summary>
    [JsonStringEnumMemberName("DEVICE")]
    Device,

    /// <summary>
    /// A single execution that may run in either the local or the device domain
    /// (<c>validation.run</c>). The runtime resolves exactly one physical domain
    /// per execution and records which.
    /// </summary>
    [JsonStringEnumMemberName("LOCAL_OR_DEVICE")]
    LocalOrDevice,

    /// <summary>An externally visible effect with idempotency and reconciliation.</summary>
    [JsonStringEnumMemberName("EXTERNAL")]
    External,
}

/// <summary>
/// One admitted command kind and its contract (build spec §76.1), mirroring
/// <c>CommandSpec</c> in <c>crates/nirman-ipc/src/lib.rs</c>. Every one of the
/// fourteen canonical §76.1 registry fields is carried.
/// </summary>
/// <param name="Kind">The canonical command kind.</param>
/// <param name="RequestSchemaRef">The request schema the command accepts.</param>
/// <param name="ResponseSchemaRef">The response schema the command returns.</param>
/// <param name="RequiredAuthority">The authority that owns the decision.</param>
/// <param name="RequiredCapability">The registered capability the command serves (build spec §5.7).</param>
/// <param name="ProjectScope">The scope the command is admitted in.</param>
/// <param name="Domain">The transaction domain.</param>
/// <param name="IdempotencyPolicy">The idempotency policy the envelope must satisfy.</param>
/// <param name="TimeoutPolicy">The deadline policy the command runs under.</param>
/// <param name="CancellationPolicy">Whether the command may be cancelled in flight.</param>
/// <param name="EmittedEventTypes">The durable event types the command can emit.</param>
/// <param name="ProjectionEffects">The projection the command changes.</param>
/// <param name="ErrorCodes">The typed error codes the command can return.</param>
/// <param name="SensitiveFields">The fields whose values follow the §76.2 sensitive-field policy.</param>
public sealed record CommandSpec(
    string Kind,
    string RequestSchemaRef,
    string ResponseSchemaRef,
    string RequiredAuthority,
    string RequiredCapability,
    string ProjectScope,
    TransactionDomain Domain,
    string IdempotencyPolicy,
    string TimeoutPolicy,
    string CancellationPolicy,
    IReadOnlyList<string> EmittedEventTypes,
    string ProjectionEffects,
    IReadOnlyList<UiErrorCode> ErrorCodes,
    IReadOnlyList<string> SensitiveFields);

/// <summary>
/// The complete registry of thirty-five canonical command kinds (build spec §76.1),
/// mirroring <c>COMMAND_REGISTRY</c> and <c>command_registry()</c> in
/// <c>crates/nirman-ipc/src/lib.rs</c>. A command outside this list is
/// rejected before a domain transaction begins.
/// </summary>
public static class CommandRegistry
{
    /// <summary>
    /// The four lifecycle UI aliases. They are alternate external spellings of
    /// canonical kinds and create no additional registry entry (build spec
    /// §76.1).
    /// </summary>
    private static readonly Dictionary<string, string> LifecycleAliases =
        new(StringComparer.Ordinal)
        {
            ["PauseTask"] = "task.pause",
            ["CancelTask"] = "task.cancel",
            ["ResumeTask"] = "task.resume",
            ["SubmitInstruction"] = "task.submit_instruction",
        };

    /// <summary>The thirty-five canonical command specs, in registry order.</summary>
    public static IReadOnlyList<CommandSpec> All { get; } =
    [
        new("project.open", "UICommandEnvelope", "UIResponseEnvelope", "Workspace and policy authority", "CAP.ANDROID.FRONTEND_CONTROL_PLANE", "PROJECT",
            TransactionDomain.Local, "OPTIONAL_KEY", "COMMAND_DEADLINE", "NON_CANCELLABLE",
            ["event.project_open"], "Project and health projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("task.start", "UICommandEnvelope", "UIResponseEnvelope", "Lifecycle, policy, and capability authority", "CAP.ANDROID.GENERATE", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["event.task_start"], "Task and worker projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Cancelled, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("task.cancel", "UICommandEnvelope", "UIResponseEnvelope", "Lifecycle authority", "CAP.ANDROID.LIVE_STEER", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "NON_CANCELLABLE",
            ["event.task_cancel"], "Cancellation and recovery projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("task.resume", "UICommandEnvelope", "UIResponseEnvelope", "Lifecycle and recovery authority", "CAP.ANDROID.BACKGROUND_CONTINUITY", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["event.task_resume"], "Task and continuation projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Cancelled, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("conversation.continue", "UICommandEnvelope", "UIResponseEnvelope", "Conversation resolver and lifecycle authority", "CAP.ANDROID.LONG_HORIZON", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["event.conversation_continue"], "Conversation, rebase, and continuation projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Cancelled, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("decision.resolve", "UICommandEnvelope", "UIResponseEnvelope", "Policy and permission authority", "CAP.ANDROID.FRONTEND_CONTROL_PLANE", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "NON_CANCELLABLE",
            ["event.decision_resolve"], "Approval decision and action-center projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Timeout, UiErrorCode.Internal, UiErrorCode.InvalidTransition],
            ["policyContextRef", "credentialReference"]),
        new("task.submit_instruction", "UICommandEnvelope", "UIResponseEnvelope", "Lifecycle authority", "CAP.ANDROID.GENERATE", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["event.task_submit_instruction"], "Task and instruction projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Cancelled, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("task.pause", "UICommandEnvelope", "UIResponseEnvelope", "Lifecycle authority", "CAP.ANDROID.LIVE_STEER", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "NON_CANCELLABLE",
            ["event.task_pause"], "Task projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("connection.reconnect", "UICommandEnvelope", "UIResponseEnvelope", "Recovery authority", "CAP.ANDROID.BACKGROUND_CONTINUITY", "PROJECT",
            TransactionDomain.Local, "OPTIONAL_KEY", "COMMAND_DEADLINE", "NON_CANCELLABLE",
            ["event.connection_reconnect"], "Continuity projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("workspace.apply_patch", "UICommandEnvelope", "UIResponseEnvelope", "Workspace, reconciliation, and policy authority", "CAP.ANDROID.USER_COEDIT", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "NON_CANCELLABLE",
            ["event.workspace_apply_patch"], "Revision and diff projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("preview.start", "UICommandEnvelope", "UIResponseEnvelope", "Preview and lifecycle authority", "CAP.ANDROID.LIVE_PREVIEW", "PROJECT",
            TransactionDomain.Device, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["event.preview_start"], "Preview candidate projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Cancelled, UiErrorCode.Timeout, UiErrorCode.Internal, UiErrorCode.Unavailable],
            []),
        new("preview.stop", "UICommandEnvelope", "UIResponseEnvelope", "Lifecycle authority", "CAP.ANDROID.LIVE_PREVIEW", "PROJECT",
            TransactionDomain.Device, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "NON_CANCELLABLE",
            ["event.preview_stop"], "Preview lifecycle projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Timeout, UiErrorCode.Internal, UiErrorCode.Unavailable],
            []),
        new("preview.promote", "UICommandEnvelope", "UIResponseEnvelope", "Preview promotion and evidence authority", "CAP.ANDROID.LIVE_PREVIEW", "PROJECT",
            TransactionDomain.Device, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "NON_CANCELLABLE",
            ["event.preview_promote"], "Promotion decision projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Timeout, UiErrorCode.Internal, UiErrorCode.Unavailable],
            []),
        new("validation.run", "UICommandEnvelope", "UIResponseEnvelope", "Verification and policy authority", "CAP.ANDROID.E2E_VERIFY", "PROJECT",
            TransactionDomain.LocalOrDevice, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["event.validation_run"], "Validation and evidence projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Cancelled, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("artifact.build", "UICommandEnvelope", "UIResponseEnvelope", "Toolchain and artifact authority", "CAP.ANDROID.APK_DELIVERY", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["event.artifact_build"], "Build and artifact projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Cancelled, UiErrorCode.Timeout, UiErrorCode.Internal],
            ["signingIdentityRef", "destinationPath"]),
        new("artifact.export", "UICommandEnvelope", "UIResponseEnvelope", "Artifact and external-effect authority", "CAP.ANDROID.APK_DELIVERY", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["event.artifact_export"], "Delivery and export projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Cancelled, UiErrorCode.Timeout, UiErrorCode.Internal],
            ["signingIdentityRef", "destinationPath"]),
        new("provider.test", "UICommandEnvelope", "UIResponseEnvelope", "Provider and credential policy authority", "CAP.ANDROID.FRONTEND_CONTROL_PLANE", "PROJECT",
            TransactionDomain.External, "OPTIONAL_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["event.provider_test"], "Provider operationality projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Cancelled, UiErrorCode.Timeout, UiErrorCode.Internal, UiErrorCode.Unavailable],
            ["credentialReference", "baseUrl"]),
        new("provider.execute", "UICommandEnvelope", "UIResponseEnvelope", "Provider bridge authority", "CAP.ANDROID.GENERATE", "PROJECT",
            TransactionDomain.External, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["event.provider_execute"], "Provider execution projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Cancelled, UiErrorCode.Timeout, UiErrorCode.Internal, UiErrorCode.Unavailable],
            ["credentialReference", "baseUrl"]),
        new("settings.update_provider", "UICommandEnvelope", "UIResponseEnvelope", "Credential and policy authority", "CAP.ANDROID.FRONTEND_CONTROL_PLANE", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "NON_CANCELLABLE",
            ["event.settings_update_provider"], "Settings and provider projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Timeout, UiErrorCode.Internal],
            ["credentialReference", "baseUrl"]),
        new("android.construction.create", "UICommandEnvelope", "UIResponseEnvelope", "Construction contract authority", "CAP.ANDROID.GENERATE", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "NON_CANCELLABLE",
            ["event.android_construction_create"], "Android construction contract projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("android.toolchain.preflight", "UICommandEnvelope", "UIResponseEnvelope", "Toolchain authority", "CAP.ANDROID.GENERATE", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["event.android_toolchain_preflight"], "Android toolchain and environment projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Cancelled, UiErrorCode.Timeout, UiErrorCode.Internal, UiErrorCode.Unavailable],
            []),
        new("android.requirements.evaluate", "UICommandEnvelope", "UIResponseEnvelope", "Android requirement authority", "CAP.ANDROID.GENERATE", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["event.android_requirements_evaluate"], "Android requirement manifest and repair-selection projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Cancelled, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("android.synthesis.build", "UICommandEnvelope", "UIResponseEnvelope", "Android synthesis authority", "CAP.ANDROID.GENERATE", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["event.android_synthesis_build"], "Android synthesis and build provenance projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Cancelled, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("android.project.scaffold", "UICommandEnvelope", "UIResponseEnvelope", "Android synthesis authority", "CAP.ANDROID.GENERATE", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["event.android_project_scaffold"], "Android project workspace and revision projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Cancelled, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("agent.loop.run", "UICommandEnvelope", "UIResponseEnvelope", "Lifecycle authority", "CAP.ANDROID.GENERATE", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["event.agent_loop_run"], "Agent loop record and build projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Cancelled, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("worker.task.claim", "UICommandEnvelope", "UIResponseEnvelope", "Worker coordination authority", "CAP.ANDROID.PARALLEL", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "NON_CANCELLABLE",
            ["event.worker_task_claim"], "Worker lease and coordination projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("worker.handoff.submit", "UICommandEnvelope", "UIResponseEnvelope", "Worker coordination authority", "CAP.ANDROID.PARALLEL", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "NON_CANCELLABLE",
            ["event.worker_handoff_submit"], "Worker handoff projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("worker.handoff.acknowledge", "UICommandEnvelope", "UIResponseEnvelope", "Worker coordination authority", "CAP.ANDROID.PARALLEL", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "NON_CANCELLABLE",
            ["event.worker_handoff_acknowledge"], "Worker handoff acknowledgement projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("worker.reconcile", "UICommandEnvelope", "UIResponseEnvelope", "Worker coordination authority", "CAP.ANDROID.PARALLEL", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "NON_CANCELLABLE",
            ["event.worker_reconcile"], "Transactional integration checkpoint projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("worker.step", "UICommandEnvelope", "UIResponseEnvelope", "Worker execution authority", "CAP.ANDROID.PARALLEL", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "NON_CANCELLABLE",
            ["event.worker_step"], "Single-worker stage and evidence projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.StaleProjection, UiErrorCode.IdempotencyConflict, UiErrorCode.InvalidPayload, UiErrorCode.Timeout, UiErrorCode.Internal],
            []),
        new("terminal.open", "UICommandEnvelope", "UIResponseEnvelope", "Terminal supervisor authority", "CAP.WORKSPACE.EXECUTE", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["terminal.opened"], "Terminal session projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.UnknownCommand, UiErrorCode.PermissionDenied, UiErrorCode.InvalidPayload, UiErrorCode.Unavailable, UiErrorCode.Internal],
            []),
        new("terminal.input", "UICommandEnvelope", "UIResponseEnvelope", "Terminal supervisor authority", "CAP.WORKSPACE.EXECUTE", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["terminal.input"], "Terminal input acknowledgement projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.PermissionDenied, UiErrorCode.InvalidPayload, UiErrorCode.Unavailable, UiErrorCode.Internal],
            []),
        new("terminal.output", "UICommandEnvelope", "UIResponseEnvelope", "Terminal supervisor authority", "CAP.WORKSPACE.EXECUTE", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["terminal.output"], "Sequenced terminal output projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.PermissionDenied, UiErrorCode.InvalidPayload, UiErrorCode.Unavailable, UiErrorCode.Internal],
            []),
        new("terminal.resize", "UICommandEnvelope", "UIResponseEnvelope", "Terminal supervisor authority", "CAP.WORKSPACE.EXECUTE", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["terminal.resized"], "Terminal geometry projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.PermissionDenied, UiErrorCode.InvalidPayload, UiErrorCode.Unavailable, UiErrorCode.Internal],
            []),
        new("terminal.close", "UICommandEnvelope", "UIResponseEnvelope", "Terminal supervisor authority", "CAP.WORKSPACE.EXECUTE", "PROJECT",
            TransactionDomain.Local, "REQUIRES_IDEMPOTENCY_KEY", "COMMAND_DEADLINE", "CANCELLABLE",
            ["terminal.closed"], "Terminal closed session projection",
            [UiErrorCode.SchemaMismatch, UiErrorCode.ProjectScopeRejected, UiErrorCode.PermissionDenied, UiErrorCode.InvalidPayload, UiErrorCode.Unavailable, UiErrorCode.Internal],
            []),
    ];

    /// <summary>
    /// Resolves a command kind, or one of the four lifecycle UI aliases, to its
    /// registry entry.
    /// </summary>
    /// <param name="kind">The command kind as the envelope spells it.</param>
    /// <returns>The canonical spec, or <see langword="null"/> when the kind is not registered.</returns>
    public static CommandSpec? Resolve(string kind)
    {
        ArgumentNullException.ThrowIfNull(kind);
        var canonical = LifecycleAliases.TryGetValue(kind, out var alias) ? alias : kind;
        foreach (var spec in All)
        {
            if (string.Equals(spec.Kind, canonical, StringComparison.Ordinal))
            {
                return spec;
            }
        }

        return null;
    }
}
