using System.Text.Json;
using Nirman.App.Presentation;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// Background continuity presentation (build spec §77.1): the displayed
/// aggregate follows the fixed precedence, a disconnected UI is never shown as
/// stopped work, and clearing one condition recomputes from the rest.
/// </summary>
public sealed class ContinuityProjectionTests
{
    private static ContinuityDimensions Healthy => new(
        "CONNECTED", "ONLINE", "AVAILABLE", "AVAILABLE", "HELD", "NOT_REQUIRED");

    [Fact]
    public void Ui_disconnected_is_never_shown_as_stopped_work()
    {
        var readout = ContinuityProjection.Project(
            ContinuityStates.UiDisconnected,
            Healthy with { UiConnectionState = "DISCONNECTED" },
            completionAgrees: false);

        Assert.Equal(ContinuityStates.UiDisconnected, readout.AggregateState);
        Assert.False(readout.IsWorkStopped);
        Assert.False(readout.ShowsActiveProgress);
        Assert.Contains("not stopped", readout.Detail, StringComparison.Ordinal);
    }

    [Fact]
    public void A_weaker_reported_aggregate_cannot_hide_a_stronger_dimension()
    {
        var readout = ContinuityProjection.Project(
            ContinuityStates.ActiveBackground,
            Healthy with { HostState = "OFFLINE" },
            completionAgrees: false);

        Assert.Equal(ContinuityStates.HostOffline, readout.AggregateState);
        Assert.Equal(ContinuityStates.ActiveBackground, readout.ReportedAggregateState);
    }

    [Fact]
    public void Clearing_one_condition_recomputes_instead_of_returning_to_active()
    {
        var offline = ContinuityProjection.Project(
            null, Healthy with { HostState = "OFFLINE" }, completionAgrees: false);
        Assert.Equal(ContinuityStates.HostOffline, offline.AggregateState);

        var recoveredHostButProviderDown = ContinuityProjection.Project(
            null, Healthy with { ProviderAvailabilityState = "UNAVAILABLE" }, completionAgrees: false);
        Assert.Equal(ContinuityStates.ProviderUnavailable, recoveredHostButProviderDown.AggregateState);

        var allHealthy = ContinuityProjection.Project(null, Healthy, completionAgrees: false);
        Assert.Equal(ContinuityStates.ActiveBackground, allHealthy.AggregateState);
    }

    [Fact]
    public void Safely_failed_is_the_strongest_and_is_the_only_stopped_state()
    {
        var readout = ContinuityProjection.Project(
            ContinuityStates.SafelyFailed,
            Healthy with { UiConnectionState = "DISCONNECTED", HostState = "OFFLINE" },
            completionAgrees: false);

        Assert.Equal(ContinuityStates.SafelyFailed, readout.AggregateState);
        Assert.True(readout.IsWorkStopped);
        Assert.Equal(PresentationSeverity.Error, readout.Severity);
    }

    [Fact]
    public void User_required_is_shown_as_a_decision_not_a_halt()
    {
        var readout = ContinuityProjection.Project(
            ContinuityStates.UserRequired, Healthy, completionAgrees: false);

        Assert.Equal(ContinuityStates.UserRequired, readout.AggregateState);
        Assert.True(readout.RequiresUserAction);
        Assert.False(readout.IsWorkStopped);
        Assert.Contains("Independent work may continue", readout.Detail, StringComparison.Ordinal);
    }

    [Fact]
    public void Completed_requires_lifecycle_and_completion_agreement()
    {
        var unconfirmed = ContinuityProjection.Project(
            ContinuityStates.Completed, Healthy, completionAgrees: false);
        Assert.NotEqual(ContinuityStates.Completed, unconfirmed.AggregateState);

        var confirmed = ContinuityProjection.Project(
            ContinuityStates.Completed, Healthy, completionAgrees: true);
        Assert.Equal(ContinuityStates.Completed, confirmed.AggregateState);
        Assert.True(confirmed.ShowsActiveProgress);
    }

    [Fact]
    public void Completed_is_not_shown_while_a_stronger_condition_is_current()
    {
        var readout = ContinuityProjection.Project(
            ContinuityStates.Completed,
            Healthy with { ReconciliationState = "IN_PROGRESS" },
            completionAgrees: true);

        Assert.Equal(ContinuityStates.Reconciling, readout.AggregateState);
    }

    [Fact]
    public void Unreported_dimensions_are_never_treated_as_healthy()
    {
        var readout = ContinuityProjection.Project(
            null, ContinuityDimensions.Empty, completionAgrees: false);

        Assert.Equal(ContinuityStates.Reconciling, readout.AggregateState);
        Assert.False(readout.ShowsActiveProgress);
    }

    [Fact]
    public void TryRead_parses_the_record_and_lists_unrecognized_tokens()
    {
        using var document = JsonDocument.Parse(
            """
            {
              "aggregateState": "ACTIVE_BACKGROUND",
              "continuityDimensions": {
                "uiConnectionState": "CONNECTED",
                "hostState": "ONLINE",
                "deviceAvailabilityState": "AVAILABLE",
                "providerAvailabilityState": "MYSTERY_STATE",
                "leaseState": "HELD",
                "reconciliationState": "NOT_REQUIRED"
              }
            }
            """);

        Assert.True(ContinuityProjection.TryRead(document.RootElement, false, out var readout, out var error));
        Assert.Null(error);
        Assert.NotNull(readout);
        Assert.Contains("MYSTERY_STATE", readout.UnrecognizedTokens);
        Assert.Equal(ContinuityDimensions.Unreported, readout.Dimensions.ProviderAvailabilityState);
        Assert.Equal(ContinuityStates.Reconciling, readout.AggregateState);
    }

    [Fact]
    public void TryRead_rejects_a_non_object_record()
    {
        using var document = JsonDocument.Parse("[1,2,3]");

        Assert.False(ContinuityProjection.TryRead(document.RootElement, false, out var readout, out var error));
        Assert.Null(readout);
        Assert.NotNull(error);
    }
}
