using System.Text.Json;
using Nirman.Ipc;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The client's durable event cursor and its snapshot cutover (build spec
/// §76.3, TA §81.3): replay resumes strictly after the durable cursor, a
/// replayed event is harmless, a skipped sequence pauses advancement, and a
/// cutover is accepted with its cursor or not at all. The summary payloads
/// below are the shapes <c>ReplayPlan::summary</c> in
/// <c>crates/nirman-supervisor/src/replay.rs</c> writes.
/// </summary>
public sealed class EventReplayTests
{
    private static SupervisorReplaySummary Summary(string json) =>
        SupervisorReplaySummary.TryRead(JsonDocument.Parse(json).RootElement)
        ?? throw new InvalidOperationException("The replay summary did not parse.");

    private static EventReplayCursor CursorAt(ulong afterSequence) =>
        EventReplayCursor.AtStart with { AfterSequence = afterSequence };

    private static EventSubscription Subscription() =>
        new()
        {
            SubscriptionId = "subscription-1",
            ConnectionId = "connection-1",
            ProjectId = "proj-1",
            TaskIdOptional = null,
            FromEventSequence = 0,
            SnapshotRevisionOptional = null,
            RequestedProjectionKinds = [Nirman.Core.ProjectionKinds.Task],
            AcknowledgedEventSequence = 0,
            HeartbeatInterval = 5000,
            MaxBatchSize = 64,
            BackpressurePolicy = "BOUNDED_BATCH",
            Status = EventSubscriptionStatus.Gap,
        };

    [Fact]
    public void A_contiguous_event_advances_the_durable_cursor()
    {
        var delivery = CursorAt(4).Receive(5);

        Assert.Equal(EventDeliveryOutcome.Applied, delivery.Outcome);
        Assert.True(delivery.Advanced);
        Assert.False(delivery.RequiresResnapshot);
        Assert.Equal(5UL, delivery.Cursor.AfterSequence);
        Assert.True(delivery.Cursor.CanAdvance);
    }

    [Fact]
    public void A_replayed_event_is_a_harmless_duplicate()
    {
        var cursor = CursorAt(7);

        var delivery = cursor.Receive(6);

        Assert.Equal(EventDeliveryOutcome.Duplicate, delivery.Outcome);
        Assert.Equal(cursor.AfterSequence, delivery.Cursor.AfterSequence);
        Assert.True(delivery.Cursor.CanAdvance);
    }

    [Fact]
    public void A_skipped_sequence_pauses_advancement_instead_of_advancing_over_the_hole()
    {
        var delivery = CursorAt(4).Receive(9);

        Assert.Equal(EventDeliveryOutcome.Gap, delivery.Outcome);
        Assert.True(delivery.RequiresResnapshot);
        Assert.Equal(4UL, delivery.Cursor.AfterSequence);
        Assert.True(delivery.Cursor.IsPaused);

        // A paused cursor cannot be talked into advancing by the next event.
        var next = delivery.Cursor.Receive(5);
        Assert.Equal(EventDeliveryOutcome.Paused, next.Outcome);
        Assert.Equal(4UL, next.Cursor.AfterSequence);
    }

    [Fact]
    public void The_cursor_saturates_at_the_maximum_sequence()
    {
        var delivery = CursorAt(ulong.MaxValue).Receive(ulong.MaxValue);

        Assert.Equal(EventDeliveryOutcome.Duplicate, delivery.Outcome);
        Assert.Equal(ulong.MaxValue, delivery.Cursor.AfterSequence);
    }

    [Fact]
    public void Acknowledge_never_regresses()
    {
        var cursor = CursorAt(6);

        Assert.Equal(9UL, cursor.Acknowledge(9).AfterSequence);
        Assert.Equal(9UL, cursor.Acknowledge(9).Acknowledge(4).AfterSequence);
    }

    [Fact]
    public void CutOver_accepts_the_snapshot_revision_and_its_cursor_together()
    {
        var summary = Summary(
            "{\"cursor\":4,\"snapshotRevision\":12,\"status\":\"REPLAYED\",\"advancesProjection\":true}");

        var cursor = CursorAt(4).CutOver(summary);

        Assert.Equal(12UL, cursor.AfterSequence);
        Assert.False(cursor.IsPaused);
    }

    [Fact]
    public void CutOver_refuses_a_plan_that_does_not_advance()
    {
        var summary = Summary(
            "{\"cursor\":4,\"snapshotRevision\":12,\"status\":\"GAP\","
            + "\"advancesProjection\":false,\"expectedSequence\":5,\"nextAvailableSequence\":9,"
            + "\"recoveryAction\":\"RESNAPSHOT\"}");

        var cursor = CursorAt(4).CutOver(summary);

        Assert.Equal(4UL, cursor.AfterSequence);
        Assert.True(cursor.IsPaused);
        Assert.Equal(SupervisorReplayStatus.Gap, summary.Status);
        Assert.Equal(5UL, summary.ExpectedSequenceOptional);
        Assert.Equal(9UL, summary.NextAvailableSequenceOptional);
        Assert.Equal(ReplayRecoveryAction.Resnapshot, summary.RecoveryActionOptional);
    }

    [Fact]
    public void CutOver_refuses_a_plan_whose_cursor_disagrees_with_this_client()
    {
        var summary = Summary(
            "{\"cursor\":11,\"snapshotRevision\":12,\"status\":\"REPLAYED\",\"advancesProjection\":true}");

        var cursor = CursorAt(4).CutOver(summary);

        Assert.Equal(4UL, cursor.AfterSequence);
        Assert.True(cursor.IsPaused);
    }

    [Fact]
    public void ResumeAfterResnapshot_clears_the_pause_and_moves_forward_only()
    {
        var paused = CursorAt(9) with { IsPaused = true };

        var resumed = paused.ResumeAfterResnapshot(4);

        Assert.Equal(9UL, resumed.AfterSequence);
        Assert.False(resumed.IsPaused);
        Assert.True(resumed.CanAdvance);
    }

    [Fact]
    public void The_reconnect_payload_carries_the_durable_after_sequence()
    {
        var payload = CursorAt(17).CreateReconnectPayload();

        Assert.Equal(JsonValueKind.Object, payload.ValueKind);
        Assert.Equal(17UL, payload.GetProperty("afterSequence").GetUInt64());
    }

    [Fact]
    public void TryRead_reads_the_summary_the_supervisor_writes_for_a_cursor_ahead_of_the_head()
    {
        var summary = SupervisorReplaySummary.TryRead(JsonDocument.Parse(
            "{\"cursor\":20,\"snapshotRevision\":12,\"status\":\"CURSOR_AHEAD\","
            + "\"advancesProjection\":false,\"cursor\":20,\"durableHead\":12,"
            + "\"recoveryAction\":\"RESNAPSHOT\"}").RootElement);

        Assert.NotNull(summary);
        Assert.Equal(SupervisorReplayStatus.CursorAhead, summary.Status);
        Assert.False(summary.AdvancesProjection);
        Assert.Equal(12UL, summary.DurableHeadOptional);
    }

    [Fact]
    public void TryRead_rejects_an_unregistered_status_token()
    {
        var summary = SupervisorReplaySummary.TryRead(JsonDocument.Parse(
            "{\"cursor\":0,\"snapshotRevision\":1,\"status\":\"MAYBE\",\"advancesProjection\":true}")
            .RootElement);

        Assert.Null(summary);
    }

    [Fact]
    public void TryRead_rejects_a_value_that_is_not_an_object()
    {
        Assert.Null(SupervisorReplaySummary.TryRead(JsonDocument.Parse("[]").RootElement));
    }

    [Fact]
    public void Resuming_a_subscription_replays_strictly_after_the_durable_cursor()
    {
        var subscription = Subscription();

        var resumed = subscription.ResumeFrom(CursorAt(23));

        Assert.Equal(23UL, resumed.FromEventSequence);
        Assert.Equal(23UL, resumed.AcknowledgedEventSequence);
        Assert.Equal(EventSubscriptionStatus.Active, resumed.Status);
        Assert.True(resumed.CanAdvance());
        Assert.Equal(EventSubscriptionStatus.Gap, subscription.Status);
    }
}
