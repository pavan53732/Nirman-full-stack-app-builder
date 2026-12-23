using Nirman.App.Presentation;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The expandable execution tree (M18): phase grouping, collapse counts,
/// orphan and cycle reporting, and evidence warnings for completed nodes.
/// </summary>
public sealed class TaskGraphProjectionTests
{
    private static TaskGraphPhase Phase(string id, string status = "active") =>
        new(id, "Phase " + id, status, [], []);

    private static TaskGraphTask Task(
        string id,
        string phase,
        string status = "pending",
        string[]? dependencies = null,
        string[]? outputRefs = null,
        DateTimeOffset? startedAt = null) =>
        new(id, phase, "worker_task", "Task " + id, status, dependencies ?? [], null, startedAt, null, outputRefs ?? [], null);

    private static readonly HashSet<string> ExpandedAll = new(["p1", "p2"], StringComparer.Ordinal);

    [Fact]
    public void Tasks_are_grouped_under_their_phase_in_order()
    {
        var view = TaskGraphProjection.Flatten(
            [Phase("p1"), Phase("p2")],
            [Task("t2", "p1"), Task("t1", "p1"), Task("t3", "p2")],
            ExpandedAll);

        Assert.Empty(view.Problems);
        Assert.Equal(new[] { "p1", "t1", "t2", "p2", "t3" }, view.Rows.Select(row => row.NodeId));
        Assert.Equal(new[] { 0, 1, 1, 0, 1 }, view.Rows.Select(row => row.Depth));
    }

    [Fact]
    public void A_collapsed_phase_hides_its_tasks_and_counts_them()
    {
        var view = TaskGraphProjection.Flatten(
            [Phase("p1")],
            [Task("t1", "p1"), Task("t2", "p1")],
            new HashSet<string>(StringComparer.Ordinal));

        Assert.Equal(new[] { "p1" }, view.Rows.Select(row => row.NodeId));
        Assert.Equal(2, view.HiddenNodes);
        Assert.True(view.Rows[0].HasChildren);
        Assert.False(view.Rows[0].IsExpanded);
    }

    [Fact]
    public void A_task_in_an_unknown_phase_is_shown_at_the_root_with_a_problem()
    {
        var view = TaskGraphProjection.Flatten(
            [Phase("p1")],
            [Task("t1", "missing")],
            ExpandedAll);

        Assert.Contains(view.Problems, problem => problem.Contains("missing", StringComparison.Ordinal));
        Assert.Contains(view.Rows, row => row.NodeId == "t1" && row.Depth == 0);
    }

    [Fact]
    public void A_dependency_cycle_is_reported_and_does_not_hang()
    {
        var view = TaskGraphProjection.Flatten(
            [Phase("p1")],
            [
                Task("a", "p1", dependencies: ["b"]),
                Task("b", "p1", dependencies: ["a"]),
            ],
            ExpandedAll);

        Assert.Contains(view.Problems, problem => problem.Contains("cycle", StringComparison.Ordinal));
    }

    [Fact]
    public void A_missing_dependency_is_reported()
    {
        var view = TaskGraphProjection.Flatten(
            [Phase("p1")],
            [Task("a", "p1", dependencies: ["ghost"])],
            ExpandedAll);

        Assert.Contains(view.Problems, problem => problem.Contains("ghost", StringComparison.Ordinal));
    }

    [Fact]
    public void A_completed_task_without_evidence_is_flagged()
    {
        var view = TaskGraphProjection.Flatten(
            [Phase("p1")],
            [Task("a", "p1", status: "completed")],
            ExpandedAll);

        var row = Assert.Single(view.Rows, row => row.NodeId == "a");
        Assert.Contains(row.Warnings, warning => warning.Contains("evidence", StringComparison.Ordinal));
    }

    [Fact]
    public void A_completed_task_with_evidence_is_not_flagged()
    {
        var view = TaskGraphProjection.Flatten(
            [Phase("p1")],
            [Task("a", "p1", status: "completed", outputRefs: ["evidence:1"])],
            ExpandedAll);

        var row = Assert.Single(view.Rows, row => row.NodeId == "a");
        Assert.Empty(row.Warnings);
        Assert.Equal(new[] { "evidence:1" }, row.EvidenceRefs);
    }

    [Fact]
    public void An_unknown_status_is_never_presented_as_success()
    {
        var view = TaskGraphProjection.Flatten(
            [Phase("p1")],
            [Task("a", "p1", status: "teleported")],
            ExpandedAll);

        var row = Assert.Single(view.Rows, row => row.NodeId == "a");
        Assert.NotEqual(PresentationSeverity.Success, row.Severity);
        Assert.Contains("Unrecognized", row.StatusLabel, StringComparison.Ordinal);
        Assert.Contains(row.Warnings, warning => warning.Contains("not registered", StringComparison.Ordinal));
    }

    [Fact]
    public void A_completed_phase_with_incomplete_tasks_is_flagged()
    {
        var view = TaskGraphProjection.Flatten(
            [Phase("p1", "completed")],
            [Task("a", "p1", status: "running")],
            ExpandedAll);

        var phase = Assert.Single(view.Rows, row => row.NodeId == "p1");
        Assert.Contains(phase.Warnings, warning => warning.Contains("not", StringComparison.Ordinal));
    }

    [Fact]
    public void Duplicate_task_identities_are_reported_and_the_first_is_kept()
    {
        var view = TaskGraphProjection.Flatten(
            [Phase("p1")],
            [Task("a", "p1"), Task("a", "p1")],
            ExpandedAll);

        Assert.Contains(view.Problems, problem => problem.Contains("more than once", StringComparison.Ordinal));
        Assert.Single(view.Rows, row => row.NodeId == "a");
    }

    [Fact]
    public void The_timeline_orders_known_timestamps_and_keeps_unknown_ones_last()
    {
        var first = new DateTimeOffset(2026, 1, 1, 0, 0, 0, TimeSpan.Zero);
        var tasks = new[]
        {
            Task("unknown", "p1"),
            Task("late", "p1", startedAt: first.AddMinutes(5)),
            Task("early", "p1", startedAt: first),
        };

        var timeline = TaskGraphProjection.Timeline(tasks);

        Assert.Equal(new[] { "early", "late", "unknown" }, timeline.Select(task => task.TaskId));
    }
}
