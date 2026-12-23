namespace Nirman.App.Presentation;

/// <summary>
/// One task node as the supervisor projected it (nirman-schemas.md §1.60). It
/// is the display record of a durable node; this type adds no state.
/// </summary>
/// <param name="TaskId">Stable task identity.</param>
/// <param name="PhaseId">The phase the task belongs to.</param>
/// <param name="Kind">One of the registered node kinds.</param>
/// <param name="Name">A short name.</param>
/// <param name="Status">One of the registered node statuses.</param>
/// <param name="Dependencies">Task ids this task waits for.</param>
/// <param name="AssignedWorker">The worker that owns it, when assigned.</param>
/// <param name="StartedAt">When it started, when it has.</param>
/// <param name="CompletedAt">When it completed, when it has.</param>
/// <param name="OutputRefs">The evidence or output references it produced.</param>
/// <param name="FailureFingerprint">The stable failure fingerprint, when it failed.</param>
public sealed record TaskGraphTask(
    string TaskId,
    string PhaseId,
    string Kind,
    string Name,
    string Status,
    IReadOnlyList<string> Dependencies,
    string? AssignedWorker,
    DateTimeOffset? StartedAt,
    DateTimeOffset? CompletedAt,
    IReadOnlyList<string> OutputRefs,
    string? FailureFingerprint);

/// <summary>One execution phase as the supervisor projected it.</summary>
/// <param name="PhaseId">Stable phase identity.</param>
/// <param name="Name">A short name.</param>
/// <param name="Status">The phase status token.</param>
/// <param name="EntryCriteria">What must hold before the phase runs.</param>
/// <param name="ExitCriteria">What must hold before the phase completes.</param>
public sealed record TaskGraphPhase(
    string PhaseId,
    string Name,
    string Status,
    IReadOnlyList<string> EntryCriteria,
    IReadOnlyList<string> ExitCriteria);

/// <summary>One flattened row of the expandable execution tree.</summary>
/// <param name="NodeId">The phase or task identity.</param>
/// <param name="Kind">The row kind: <c>phase</c> or the task's registered kind.</param>
/// <param name="Depth">Nesting depth; phases are 0 and their tasks are 1.</param>
/// <param name="HasChildren">Whether the row can be expanded.</param>
/// <param name="IsExpanded">Whether its children are shown.</param>
/// <param name="DisplayName">The name to show.</param>
/// <param name="StatusToken">The supervisor's status token.</param>
/// <param name="StatusLabel">A text label that always accompanies the status.</param>
/// <param name="Severity">How prominently to show it.</param>
/// <param name="Owner">The assigned worker or owning role, when known.</param>
/// <param name="Timestamp">The most relevant timestamp for ordering.</param>
/// <param name="Workspace">The workspace, when the projection names one.</param>
/// <param name="Heartbeat">The last heartbeat, when the projection carries one.</param>
/// <param name="Warnings">What is wrong or unproven about this row.</param>
/// <param name="EvidenceRefs">The evidence references this row links.</param>
public sealed record TaskGraphRow(
    string NodeId,
    string Kind,
    int Depth,
    bool HasChildren,
    bool IsExpanded,
    string DisplayName,
    string StatusToken,
    string StatusLabel,
    PresentationSeverity Severity,
    string? Owner,
    DateTimeOffset? Timestamp,
    string? Workspace,
    string? Heartbeat,
    IReadOnlyList<string> Warnings,
    IReadOnlyList<string> EvidenceRefs);

/// <summary>The flattened tree and everything that did not reconcile.</summary>
/// <param name="Rows">The visible rows in tree order.</param>
/// <param name="Problems">Structural defects found while projecting.</param>
/// <param name="HiddenNodes">Children hidden by collapsed rows.</param>
public sealed record TaskGraphView(
    IReadOnlyList<TaskGraphRow> Rows,
    IReadOnlyList<string> Problems,
    int HiddenNodes);

/// <summary>
/// Builds the expandable execution tree of milestone M18 from the supervisor's
/// phase and task projections. It groups tasks under their phase, validates
/// dependency references and cycles, flags a completed node without evidence,
/// and never treats an unknown status as success. It owns no task state.
/// </summary>
public static class TaskGraphProjection
{
    /// <summary>The registered node kinds of nirman-schemas.md §1.60.</summary>
    public static IReadOnlyList<string> NodeKinds { get; } =
        ["goal", "requirement", "worker_task", "validation", "checkpoint", "approval", "recovery_attempt", "evidence"];

    /// <summary>The registered node statuses of nirman-schemas.md §1.60.</summary>
    public static IReadOnlyList<string> NodeStatuses { get; } =
    [
        "pending", "ready", "running", "waiting_approval", "waiting_resource",
        "completed", "failed", "blocked", "skipped", "cancelled",
    ];

    /// <summary>
    /// Flattens the phase/task tree.
    /// </summary>
    /// <param name="phases">The phases, in supervisor order.</param>
    /// <param name="tasks">The task nodes.</param>
    /// <param name="expanded">The node ids whose children are shown.</param>
    /// <returns>The visible rows, problems, and hidden-child count.</returns>
    public static TaskGraphView Flatten(
        IReadOnlyList<TaskGraphPhase> phases,
        IReadOnlyList<TaskGraphTask> tasks,
        IReadOnlySet<string> expanded)
    {
        ArgumentNullException.ThrowIfNull(phases);
        ArgumentNullException.ThrowIfNull(tasks);
        ArgumentNullException.ThrowIfNull(expanded);

        var problems = new List<string>();
        var phaseIds = new HashSet<string>(StringComparer.Ordinal);
        foreach (var phase in phases)
        {
            if (!phaseIds.Add(phase.PhaseId))
            {
                problems.Add($"The projection listed phase '{phase.PhaseId}' more than once; the first is kept.");
            }
        }

        var taskIds = new HashSet<string>(StringComparer.Ordinal);
        var grouped = new Dictionary<string, List<TaskGraphTask>>(StringComparer.Ordinal);
        var unassigned = new List<TaskGraphTask>();
        foreach (var task in tasks)
        {
            if (!taskIds.Add(task.TaskId))
            {
                problems.Add($"The projection listed task '{task.TaskId}' more than once; the first is kept.");
                continue;
            }

            if (!phaseIds.Contains(task.PhaseId))
            {
                problems.Add($"Task '{task.TaskId}' names phase '{task.PhaseId}', which is not in the projection.");
                unassigned.Add(task);
                continue;
            }

            if (!grouped.TryGetValue(task.PhaseId, out var list))
            {
                list = [];
                grouped[task.PhaseId] = list;
            }

            list.Add(task);
        }

        foreach (var task in tasks)
        {
            foreach (var dependency in task.Dependencies)
            {
                if (!taskIds.Contains(dependency))
                {
                    problems.Add($"Task '{task.TaskId}' depends on '{dependency}', which is not in the projection.");
                }
            }
        }

        problems.AddRange(FindDependencyCycles(tasks));

        var rows = new List<TaskGraphRow>();
        var hidden = 0;
        foreach (var phase in phases.DistinctBy(phase => phase.PhaseId, StringComparer.Ordinal))
        {
            var children = grouped.TryGetValue(phase.PhaseId, out var listed)
                ? OrderTasks(listed)
                : [];
            var isExpanded = expanded.Contains(phase.PhaseId);
            rows.Add(new TaskGraphRow(
                phase.PhaseId,
                "phase",
                0,
                children.Count > 0,
                isExpanded,
                phase.Name,
                phase.Status,
                StatusLabel(phase.Status),
                PhaseSeverity(phase.Status),
                Owner: null,
                Timestamp: null,
                Workspace: null,
                Heartbeat: null,
                Warnings: PhaseWarnings(phase, children),
                EvidenceRefs: []));

            if (!isExpanded)
            {
                hidden += children.Count;
                continue;
            }

            foreach (var task in children)
            {
                rows.Add(TaskRow(task, 1));
            }
        }

        foreach (var task in OrderTasks(unassigned))
        {
            rows.Add(TaskRow(task, 0));
        }

        return new TaskGraphView(rows, problems, hidden);
    }

    /// <summary>
    /// The timeline of nodes in durable order: by start time, then completion,
    /// then identity. Nodes without a timestamp sort last and keep input order.
    /// </summary>
    /// <param name="tasks">The task nodes.</param>
    /// <returns>The ordered nodes.</returns>
    public static IReadOnlyList<TaskGraphTask> Timeline(IReadOnlyList<TaskGraphTask> tasks)
    {
        ArgumentNullException.ThrowIfNull(tasks);
        return [.. tasks
            .Select((task, index) => (task, index))
            .OrderBy(entry => entry.task.StartedAt ?? entry.task.CompletedAt ?? DateTimeOffset.MaxValue)
            .ThenBy(entry => entry.task.CompletedAt ?? DateTimeOffset.MaxValue)
            .ThenBy(entry => entry.task.TaskId, StringComparer.Ordinal)
            .ThenBy(entry => entry.index)
            .Select(entry => entry.task)];
    }

    /// <summary>A text label for a node status; unknown tokens are said to be unknown.</summary>
    /// <param name="status">The status token.</param>
    /// <returns>The label.</returns>
    public static string StatusLabel(string? status) => status switch
    {
        "pending" => "Pending",
        "ready" => "Ready",
        "running" => "Running",
        "waiting_approval" => "Waiting for approval",
        "waiting_resource" => "Waiting for a resource",
        "completed" => "Completed",
        "failed" => "Failed",
        "blocked" => "Blocked",
        "skipped" => "Skipped",
        "cancelled" => "Cancelled",
        "active" => "Active",
        _ => $"Unrecognized status ({status ?? "none"})",
    };

    private static TaskGraphRow TaskRow(TaskGraphTask task, int depth)
    {
        var warnings = new List<string>();
        if (!NodeKinds.Contains(task.Kind, StringComparer.Ordinal))
        {
            warnings.Add($"The node kind '{task.Kind}' is not registered.");
        }

        if (!NodeStatuses.Contains(task.Status, StringComparer.Ordinal))
        {
            warnings.Add($"The node status '{task.Status}' is not registered; it is not treated as success.");
        }

        if (string.Equals(task.Status, "completed", StringComparison.Ordinal) && task.OutputRefs.Count == 0)
        {
            warnings.Add("The node is completed but links no evidence or output reference.");
        }

        if (string.Equals(task.Status, "failed", StringComparison.Ordinal) && string.IsNullOrEmpty(task.FailureFingerprint))
        {
            warnings.Add("The node failed without a failure fingerprint.");
        }

        return new TaskGraphRow(
            task.TaskId,
            task.Kind,
            depth,
            HasChildren: false,
            IsExpanded: false,
            task.Name,
            task.Status,
            StatusLabel(task.Status),
            TaskSeverity(task.Status),
            task.AssignedWorker,
            task.StartedAt ?? task.CompletedAt,
            Workspace: null,
            Heartbeat: null,
            warnings,
            task.OutputRefs);
    }

    private static List<string> PhaseWarnings(TaskGraphPhase phase, IReadOnlyList<TaskGraphTask> children)
    {
        var warnings = new List<string>();
        if (string.Equals(phase.Status, "completed", StringComparison.Ordinal))
        {
            var incomplete = children.Where(child =>
                !string.Equals(child.Status, "completed", StringComparison.Ordinal)
                && !string.Equals(child.Status, "skipped", StringComparison.Ordinal)).ToList();
            if (incomplete.Count > 0)
            {
                warnings.Add($"The phase is completed but {incomplete.Count} task(s) are not.");
            }
        }

        return warnings;
    }

    private static PresentationSeverity TaskSeverity(string status) => status switch
    {
        "completed" => PresentationSeverity.Success,
        "failed" or "blocked" or "cancelled" => PresentationSeverity.Error,
        "waiting_approval" or "waiting_resource" => PresentationSeverity.Warning,
        "running" or "ready" or "active" => PresentationSeverity.Information,
        _ => PresentationSeverity.Information,
    };

    private static PresentationSeverity PhaseSeverity(string status) => status switch
    {
        "completed" => PresentationSeverity.Success,
        "failed" or "blocked" => PresentationSeverity.Error,
        "active" => PresentationSeverity.Information,
        _ => PresentationSeverity.Information,
    };

    private static List<TaskGraphTask> OrderTasks(IEnumerable<TaskGraphTask> tasks) =>
        [.. tasks
            .OrderBy(task => task.StartedAt ?? task.CompletedAt ?? DateTimeOffset.MaxValue)
            .ThenBy(task => task.TaskId, StringComparer.Ordinal)];

    /// <summary>
    /// Finds dependency cycles with a deterministic depth-first walk. Each node
    /// is visited once; a back edge to a node still on the path is reported
    /// once per cycle-closing node.
    /// </summary>
    private static List<string> FindDependencyCycles(IReadOnlyList<TaskGraphTask> tasks)
    {
        var byId = new Dictionary<string, TaskGraphTask>(StringComparer.Ordinal);
        foreach (var task in tasks)
        {
            byId.TryAdd(task.TaskId, task);
        }

        var color = new Dictionary<string, int>(StringComparer.Ordinal);
        var reported = new HashSet<string>(StringComparer.Ordinal);
        var results = new List<string>();
        foreach (var start in tasks.OrderBy(task => task.TaskId, StringComparer.Ordinal))
        {
            Visit(start);
        }

        return results;

        void Visit(TaskGraphTask task)
        {
            if (color.TryGetValue(task.TaskId, out var state))
            {
                if (state == 1 && reported.Add(task.TaskId))
                {
                    results.Add($"The dependencies of task '{task.TaskId}' form a cycle; its position is not trusted.");
                }

                return;
            }

            color[task.TaskId] = 1;
            foreach (var dependency in task.Dependencies.OrderBy(dependency => dependency, StringComparer.Ordinal))
            {
                if (byId.TryGetValue(dependency, out var next))
                {
                    Visit(next);
                }
            }

            color[task.TaskId] = 2;
        }
    }
}
