using Nirman.Ipc;

namespace Nirman.App.Presentation;

/// <summary>Whether this build's supervisor serves a command kind.</summary>
public enum CommandAvailabilityState
{
    /// <summary>The supervisor has a handler for the command.</summary>
    Served,

    /// <summary>The supervisor has no handler and answers a typed refusal.</summary>
    Unavailable,
}

/// <summary>
/// The availability of one canonical command kind (build spec §76.1). A surface
/// renders an unavailable command as a disabled control with its reason, so a
/// missing handler is never presented as a failure the user caused and a
/// command is never sent into a guaranteed refusal.
/// </summary>
/// <param name="CommandKind">The canonical command kind.</param>
/// <param name="State">Whether the supervisor serves it.</param>
/// <param name="Handler">The supervisor component that serves it, as the supervisor names it.</param>
/// <param name="Reason">Why it is unavailable, in the supervisor's own safe wording.</param>
public sealed record CommandAvailability(
    string CommandKind,
    CommandAvailabilityState State,
    string Handler,
    string? Reason)
{
    /// <summary>Whether the command may be sent.</summary>
    public bool IsServable => State == CommandAvailabilityState.Served;

    /// <summary>A sentence for a disabled control's tooltip.</summary>
    public string Description => IsServable
        ? $"Served by the supervisor {Handler}."
        : Reason ?? "This build does not serve the command.";
}

/// <summary>
/// The availability of every canonical command kind in this build.
/// <para>
/// The list mirrors <c>orchestration::disposition</c> in
/// <c>crates/nirman-supervisor/src/orchestration.rs</c>, which is the authority:
/// it is a presentation copy of the supervisor's routing table, and a runtime
/// typed refusal always overrides it. The list adds no command kind; a kind
/// absent from <see cref="CommandRegistry.All"/> is never shown.
/// </para>
/// <para>
/// The supervisor serves thirty-three of the thirty-five kinds and refuses two,
/// each with its own reason: <c>conversation.continue</c> and
/// <c>task.submit_instruction</c>. A reason below is the supervisor's own
/// wording, so a disabled control explains exactly what the supervisor said.
/// </para>
/// </summary>
public static class CommandAvailabilityCatalog
{
    private const string LedgerHandler = "ledger use case";
    private const string SchedulerHandler = "task scheduler";
    private const string ReplayHandler = "event replay";
    private const string ToolBrokerHandler = "tool broker";
    private const string ArtifactBuildHandler = "artifact build";
    private const string ArtifactExportHandler = "artifact export";
    private const string ProviderSettingsHandler = "provider settings";
    private const string ProviderRuntimeHandler = "provider runtime";
    private const string AgentLoopHandler = "worker-hosting agent loop";
    private const string AndroidHandler = "android workflow";
    private const string ApprovalStoreHandler = "approval store";
    private const string PreviewCoordinatorHandler = "preview coordinator";
    private const string PreviewPromotionHandler = "preview promotion gate";
    private const string WorkerRuntimeHandler = "worker runtime";
    private const string TerminalSupervisorHandler = "terminal supervisor";

    private static readonly Dictionary<string, string> ServedHandlers =
        new(StringComparer.Ordinal)
        {
            ["project.open"] = LedgerHandler,
            ["task.start"] = SchedulerHandler,
            ["task.pause"] = SchedulerHandler,
            ["task.resume"] = SchedulerHandler,
            ["task.cancel"] = SchedulerHandler,
            ["connection.reconnect"] = ReplayHandler,
            ["workspace.apply_patch"] = ToolBrokerHandler,
            ["validation.run"] = ToolBrokerHandler,
            ["artifact.build"] = ArtifactBuildHandler,
            ["artifact.export"] = ArtifactExportHandler,
            ["settings.update_provider"] = ProviderSettingsHandler,
            ["provider.test"] = ProviderRuntimeHandler,
            ["provider.execute"] = ProviderRuntimeHandler,
            ["agent.loop.run"] = AgentLoopHandler,
            ["worker.task.claim"] = SchedulerHandler,
            ["android.construction.create"] = AndroidHandler,
            ["android.toolchain.preflight"] = AndroidHandler,
            ["android.requirements.evaluate"] = AndroidHandler,
            ["android.synthesis.build"] = AndroidHandler,
            ["android.project.scaffold"] = AndroidHandler,
            ["decision.resolve"] = ApprovalStoreHandler,
            ["preview.start"] = PreviewCoordinatorHandler,
            ["preview.stop"] = PreviewCoordinatorHandler,
            ["preview.promote"] = PreviewPromotionHandler,
            ["worker.handoff.submit"] = SchedulerHandler,
            ["worker.handoff.acknowledge"] = SchedulerHandler,
            ["worker.reconcile"] = SchedulerHandler,
            ["worker.step"] = WorkerRuntimeHandler,
            ["terminal.open"] = TerminalSupervisorHandler,
            ["terminal.input"] = TerminalSupervisorHandler,
            ["terminal.output"] = TerminalSupervisorHandler,
            ["terminal.resize"] = TerminalSupervisorHandler,
            ["terminal.close"] = TerminalSupervisorHandler,
        };

    private static readonly Dictionary<string, string> UnavailableReasons =
        new(StringComparer.Ordinal)
        {
            ["conversation.continue"] =
                "this build has no durable conversation store to resolve the continuation against",
            ["task.submit_instruction"] =
                "this build has no task-instruction use case; task.start carries the goal",
        };

    /// <summary>
    /// Every canonical command kind with its availability, in registry order.
    /// </summary>
    public static IReadOnlyList<CommandAvailability> All { get; } =
        [.. CommandRegistry.All.Select(static spec => ForSpec(spec))];

    /// <summary>How many canonical kinds this build's supervisor serves.</summary>
    public static int ServedCount => All.Count(static entry => entry.IsServable);

    /// <summary>How many canonical kinds this build's supervisor refuses.</summary>
    public static int UnavailableCount => All.Count - ServedCount;

    /// <summary>
    /// Resolves a kind, or one of the four lifecycle UI aliases, to its
    /// availability.
    /// </summary>
    /// <param name="commandKind">The command kind as the caller spells it.</param>
    /// <returns>The availability, or null when the kind is not registered.</returns>
    public static CommandAvailability? Resolve(string? commandKind)
    {
        var spec = commandKind is null ? null : CommandRegistry.Resolve(commandKind);
        return spec is null ? null : ForSpec(spec);
    }

    /// <summary>
    /// Whether this build may send a command kind. An unregistered kind is not
    /// servable.
    /// </summary>
    /// <param name="commandKind">The command kind, or one of its UI aliases.</param>
    /// <returns>True only for a registered kind with a handler.</returns>
    public static bool IsServable(string? commandKind) => Resolve(commandKind)?.IsServable == true;

    /// <summary>
    /// The supervisor's own reason that a kind is unavailable, or null when the
    /// kind is served or not registered.
    /// </summary>
    /// <param name="commandKind">The command kind, or one of its UI aliases.</param>
    /// <returns>The safe reason, or null.</returns>
    public static string? UnavailableReason(string? commandKind) =>
        Resolve(commandKind) is { IsServable: false } entry ? entry.Reason : null;

    private static CommandAvailability ForSpec(CommandSpec spec) =>
        ServedHandlers.TryGetValue(spec.Kind, out var handler)
            ? new CommandAvailability(spec.Kind, CommandAvailabilityState.Served, handler, null)
            : new CommandAvailability(
                spec.Kind,
                CommandAvailabilityState.Unavailable,
                "none",
                UnavailableReasons.TryGetValue(spec.Kind, out var reason)
                    ? reason
                    : "this build does not serve the command yet");
}
