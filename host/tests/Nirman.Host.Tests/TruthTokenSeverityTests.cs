using Nirman.App.Presentation;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The truth tokens the workspace paints: a healthy-but-running workspace and a
/// running task are in-flight and never success, recovery and reconciliation are
/// warning conditions, and the closed <c>previewAuthorityState</c> set has
/// exactly the ten values the schema defines.
/// </summary>
public sealed class TruthTokenSeverityTests
{
    private static ContinuityDimensions Healthy() => new(
        "CONNECTED", "ONLINE", "AVAILABLE", "AVAILABLE", "HELD", "NOT_REQUIRED");

    [Fact]
    public void A_healthy_running_workspace_is_in_flight_and_never_success()
    {
        var readout = ContinuityProjection.Project(
            ContinuityStates.ActiveBackground, Healthy(), completionAgrees: false);

        Assert.Equal(ContinuityStates.ActiveBackground, readout.AggregateState);
        Assert.Equal(PresentationSeverity.Information, readout.Severity);
        Assert.NotEqual(PresentationSeverity.Success, readout.Severity);
        Assert.True(readout.ShowsActiveProgress);
    }

    [Fact]
    public void Only_an_accepted_completion_is_success_in_continuity()
    {
        var completed = ContinuityProjection.Project(
            ContinuityStates.Completed, Healthy(), completionAgrees: true);

        Assert.Equal(ContinuityStates.Completed, completed.AggregateState);
        Assert.Equal(PresentationSeverity.Success, completed.Severity);
    }

    [Theory]
    [InlineData("RECOVERING", "RECOVERING")]
    [InlineData("REACQUIRING", "RECOVERING")]
    [InlineData("REQUIRED", "RECONCILING")]
    [InlineData("IN_PROGRESS", "RECONCILING")]
    [InlineData("BLOCKED", "RECONCILING")]
    public void Recovery_and_reconciliation_are_warning_conditions(string dimensionToken, string expectedState)
    {
        // RECOVERING is the host dimension, REACQUIRING the lease dimension, and
        // the remaining tokens are the reconciliation dimension.
        var dimensions = dimensionToken switch
        {
            "RECOVERING" => Healthy() with { HostState = "RECOVERING" },
            "REACQUIRING" => Healthy() with { LeaseState = "REACQUIRING" },
            _ => Healthy() with { ReconciliationState = dimensionToken },
        };

        var readout = ContinuityProjection.Project(null, dimensions, completionAgrees: false);

        Assert.Equal(expectedState, readout.AggregateState);
        Assert.Equal(PresentationSeverity.Warning, readout.Severity);
    }

    [Fact]
    public void A_stopped_workspace_is_an_error_and_a_decision_wait_is_a_warning()
    {
        var stopped = ContinuityProjection.Project(
            ContinuityStates.SafelyFailed, Healthy(), completionAgrees: false);
        var decision = ContinuityProjection.Project(
            ContinuityStates.UserRequired, Healthy(), completionAgrees: false);

        Assert.Equal(PresentationSeverity.Error, stopped.Severity);
        Assert.True(stopped.IsWorkStopped);
        Assert.Equal(PresentationSeverity.Warning, decision.Severity);
        Assert.True(decision.RequiresUserAction);
    }

    [Fact]
    public void The_dimension_summary_is_one_sentence_without_a_meta_chain()
    {
        var summary = Healthy().Summary;

        Assert.StartsWith("The interface is", summary, StringComparison.Ordinal);
        Assert.EndsWith(".", summary, StringComparison.Ordinal);
        Assert.DoesNotContain("·", summary, StringComparison.Ordinal);
        Assert.Contains("the host is ONLINE;", summary, StringComparison.Ordinal);
        Assert.Contains("reconciliation is NOT_REQUIRED", summary, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData("RECOVERING")]
    [InlineData("RECONCILING")]
    public void Recovery_and_reconciliation_task_states_are_warning(string token)
    {
        var presentation = TaskStateProjection.Project(token);

        Assert.Equal(PresentationSeverity.Warning, presentation.Severity);
        Assert.True(presentation.IsActive);
        Assert.False(presentation.IsTerminal);
    }

    [Fact]
    public void The_task_state_severity_table_is_explicit()
    {
        var expected = new Dictionary<string, PresentationSeverity>(StringComparer.Ordinal)
        {
            ["QUEUED"] = PresentationSeverity.Information,
            ["PLANNING"] = PresentationSeverity.Information,
            ["READY"] = PresentationSeverity.Information,
            ["RUNNING"] = PresentationSeverity.Information,
            ["WAITING_APPROVAL"] = PresentationSeverity.Warning,
            ["WAITING_RESOURCE"] = PresentationSeverity.Warning,
            ["RECOVERING"] = PresentationSeverity.Warning,
            ["PAUSED"] = PresentationSeverity.Information,
            ["FAILED_RETRYABLE"] = PresentationSeverity.Warning,
            ["CANCEL_REQUESTED"] = PresentationSeverity.Warning,
            ["VALIDATING"] = PresentationSeverity.Information,
            ["RECONCILING"] = PresentationSeverity.Warning,
            ["COMPLETED"] = PresentationSeverity.Success,
            ["ESCALATED"] = PresentationSeverity.Error,
        };

        Assert.Equal(expected.Count, TaskStateProjection.CanonicalStates.Count);
        foreach (var state in TaskStateProjection.CanonicalStates)
        {
            Assert.Equal(expected[state], TaskStateProjection.Project(state).Severity);
        }
    }

    [Fact]
    public void The_preview_authority_set_is_the_ten_schema_values()
    {
        Assert.Equal(10, PreviewAuthorityStates.All.Count);
        Assert.Equal(
            new[]
            {
                "REQUESTED", "BUILDING", "INSTALLING", "LAUNCHING", "OBSERVING",
                "CONNECTED", "STALE", "INVALIDATED", "LOST", "BLOCKED",
            },
            PreviewAuthorityStates.All);
        Assert.DoesNotContain("NOT_REQUESTED", PreviewAuthorityStates.All, StringComparer.Ordinal);
        Assert.True(PreviewAuthorityStates.IsKnown("CONNECTED"));
        Assert.False(PreviewAuthorityStates.IsKnown("SHINY"));
        Assert.False(PreviewAuthorityStates.IsKnown(null));
    }

    [Fact]
    public void Every_preview_authority_state_projects_with_a_worded_label()
    {
        foreach (var token in PreviewAuthorityStates.All)
        {
            var state = PreviewAuthorityProjection.Project(token);

            Assert.Equal(token, state.Token);
            Assert.DoesNotContain("Unrecognized", state.DisplayName, StringComparison.Ordinal);
            Assert.False(string.IsNullOrWhiteSpace(state.Meaning));
            Assert.Contains(token, state.TextLabel, StringComparison.Ordinal);
        }
    }

    [Fact]
    public void Only_a_connected_preview_is_live()
    {
        var live = PreviewAuthorityStates.All
            .Select(PreviewAuthorityProjection.Project)
            .Where(state => state.IsLive)
            .Select(state => state.Token);

        Assert.Equal(new[] { PreviewAuthorityStates.Connected }, live);
    }

    [Fact]
    public void A_blocked_or_lost_preview_is_not_live_and_names_its_block()
    {
        var blocked = PreviewAuthorityProjection.Project(PreviewAuthorityStates.Blocked);
        var lost = PreviewAuthorityProjection.Project(PreviewAuthorityStates.Lost);

        Assert.True(blocked.IsStopped);
        Assert.Equal(PresentationSeverity.Error, blocked.Severity);
        Assert.True(lost.IsStopped);
        Assert.False(blocked.IsLive);
    }

    [Fact]
    public void An_unrecognized_preview_state_is_never_live()
    {
        var state = PreviewAuthorityProjection.Project("SHINY");

        Assert.False(state.IsLive);
        Assert.True(state.IsStopped);
        Assert.Contains("Unrecognized", state.DisplayName, StringComparison.Ordinal);
        Assert.DoesNotContain("·", state.TextLabel, StringComparison.Ordinal);
    }

    [Fact]
    public void The_preview_caption_states_the_authority_and_the_transport()
    {
        var caption = PreviewAuthorityProjection.Caption(
            PreviewAuthorityStates.Connected, "SWAPCHAIN_PANEL", "SHARED_MEMORY_RING");

        Assert.StartsWith("Connected:", caption, StringComparison.Ordinal);
        Assert.Contains("Surface SWAPCHAIN_PANEL", caption, StringComparison.Ordinal);
        Assert.Contains("frames SHARED_MEMORY_RING", caption, StringComparison.Ordinal);

        var unknown = PreviewAuthorityProjection.Caption(null, null, null);
        Assert.Contains("no surface reported", unknown, StringComparison.Ordinal);
        Assert.Contains("no frame transport reported", unknown, StringComparison.Ordinal);
    }
}
