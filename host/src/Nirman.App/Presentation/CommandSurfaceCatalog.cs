using Nirman.Ipc;

namespace Nirman.App.Presentation;

/// <summary>One user-facing group of command kinds.</summary>
/// <param name="Name">The surface name.</param>
/// <param name="Description">What the surface is for.</param>
/// <param name="CommandKinds">The canonical command kinds it serves, in registry order.</param>
public sealed record CommandSurface(string Name, string Description, IReadOnlyList<string> CommandKinds);

/// <summary>
/// Groups the thirty-five canonical command kinds of build spec §76.1 into the
/// surfaces that send them. The groups are presentation only: they add no
/// command kind, and every kind is assigned exactly once. A kind that is not in
/// <see cref="IpcContract.CommandKinds"/> is never shown.
/// </summary>
public static class CommandSurfaceCatalog
{
    private static readonly string[] ProjectKinds = ["project.open", "connection.reconnect"];

    private static readonly string[] TaskKinds =
    [
        "task.start", "task.pause", "task.resume", "task.cancel",
        "task.submit_instruction", "conversation.continue", "decision.resolve", "agent.loop.run",
    ];

    private static readonly string[] PreviewKinds = ["preview.start", "preview.stop", "preview.promote"];

    private static readonly string[] DeliveryKinds =
        ["validation.run", "artifact.build", "artifact.export", "workspace.apply_patch"];

    private static readonly string[] ProviderKinds =
        ["provider.test", "provider.execute", "settings.update_provider"];

    private static readonly string[] AndroidKinds =
    [
        "android.construction.create", "android.toolchain.preflight", "android.requirements.evaluate",
        "android.synthesis.build", "android.project.scaffold",
    ];

    private static readonly string[] WorkerKinds =
    [
        "worker.task.claim", "worker.handoff.submit", "worker.handoff.acknowledge",
        "worker.reconcile", "worker.step",
    ];

    private static readonly string[] TerminalKinds =
    [
        "terminal.open", "terminal.input", "terminal.output", "terminal.resize", "terminal.close",
    ];

    /// <summary>The surfaces, in display order.</summary>
    public static IReadOnlyList<CommandSurface> Surfaces { get; } =
    [
        new("Project", "Open a project and reconnect to the supervisor.", ProjectKinds),
        new("Task", "Start, steer, pause, resume, cancel, and drive a task.", TaskKinds),
        new("Preview", "Start, stop, and request promotion of a revision-bound preview.", PreviewKinds),
        new("Validation and delivery", "Run checks, build artifacts, export, and apply patches.", DeliveryKinds),
        new("Provider and settings", "Test or use a provider and update its profile.", ProviderKinds),
        new("Android construction", "Create the Android contract, preflight the toolchain, and scaffold.", AndroidKinds),
        new("Worker coordination", "Claim, hand off, acknowledge, reconcile, and step workers.", WorkerKinds),
        new("Terminal", "Open, write to, read from, resize, and close a managed terminal session.", TerminalKinds),
    ];

    /// <summary>The surface that serves one command kind, or null when none does.</summary>
    /// <param name="commandKind">A canonical command kind.</param>
    /// <returns>The surface, or null.</returns>
    public static CommandSurface? ForCommand(string? commandKind) =>
        commandKind is null
            ? null
            : Surfaces.FirstOrDefault(surface =>
                surface.CommandKinds.Contains(commandKind, StringComparer.Ordinal));

    /// <summary>
    /// Checks that every canonical kind is assigned exactly once and that no
    /// surface names a kind the registry does not contain.
    /// </summary>
    /// <returns>One problem per unassigned, duplicated, or unknown kind; empty when clean.</returns>
    public static IReadOnlyList<string> Validate()
    {
        var problems = new List<string>();
        var assigned = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var surface in Surfaces)
        {
            foreach (var kind in surface.CommandKinds)
            {
                if (!IpcContract.CommandKinds.Contains(kind, StringComparer.Ordinal))
                {
                    problems.Add($"Surface '{surface.Name}' names unregistered command kind '{kind}'.");
                    continue;
                }

                if (assigned.TryGetValue(kind, out var first))
                {
                    problems.Add($"Command kind '{kind}' is assigned to both '{first}' and '{surface.Name}'.");
                    continue;
                }

                assigned[kind] = surface.Name;
            }
        }

        foreach (var kind in IpcContract.CommandKinds)
        {
            if (!assigned.ContainsKey(kind))
            {
                problems.Add($"Command kind '{kind}' is not assigned to any surface.");
            }
        }

        return problems;
    }
}
