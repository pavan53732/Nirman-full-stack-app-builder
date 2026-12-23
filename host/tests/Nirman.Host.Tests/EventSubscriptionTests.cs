using System.Text.Json;
using Nirman.App.Presentation;
using Nirman.App.Services;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The event subscription: the cursor is durable and monotonic, a gap pauses
/// advancement instead of being skipped, a stale projection is only cleared by
/// an accepted snapshot cutover, and events feed the seven authoritative
/// projections of technical architecture §81.1.
/// </summary>
public sealed class EventSubscriptionTests
{
    private static JsonElement Payload() => JsonDocument.Parse("{\"value\":1}").RootElement.Clone();

    private static SupervisorEventRecord Event(ulong sequence, string type) =>
        new("proj-1", sequence, type, "task-1", Payload(), 1_700_000_000);

    private static JsonElement ReplayJson(string status, params ulong[] sequences)
    {
        var events = string.Join(",", sequences.Select(sequence =>
            $"{{\"projectId\":\"proj-1\",\"sequence\":{sequence},\"eventType\":\"task.paused\",\"taskId\":\"task-1\",\"payload\":{{}},\"recordedAt\":1}}"));
        var json = $"{{\"tasks\":[],\"projectionRevision\":99,\"events\":[{events}],\"replay\":{{\"status\":\"{status}\",\"advancesProjection\":true}}}}";
        return JsonDocument.Parse(json).RootElement.Clone();
    }

    [Fact]
    public void A_contiguous_event_advances_the_cursor()
    {
        var stream = new EventProjectionReducer();

        Assert.Equal(EventApplyOutcome.Applied, stream.Apply(Event(1, "task.started")));
        Assert.Equal(1UL, stream.Cursor);
        Assert.True(stream.Buckets.Single(bucket => bucket.Kind == EventProjectionKind.Tasks).HasEvents);
    }

    [Fact]
    public void A_duplicate_event_changes_nothing()
    {
        var stream = new EventProjectionReducer();
        stream.Apply(Event(1, "task.started"));

        Assert.Equal(EventApplyOutcome.Duplicate, stream.Apply(Event(1, "task.started")));
        Assert.Equal(1UL, stream.Cursor);
    }

    [Fact]
    public void A_skipped_sequence_is_a_gap_and_does_not_advance()
    {
        var stream = new EventProjectionReducer();
        stream.Apply(Event(1, "task.started"));

        Assert.Equal(EventApplyOutcome.Gap, stream.Apply(Event(3, "task.paused")));
        Assert.Equal(1UL, stream.Cursor);
        Assert.Equal(1UL, stream.ReplayFrom);
        Assert.Contains(stream.Problems, problem => problem.Contains("skipped", StringComparison.Ordinal));
    }

    [Fact]
    public void A_stale_stream_refuses_to_advance_until_a_cutover()
    {
        var stream = new EventProjectionReducer();
        stream.Apply(Event(1, "task.started"));
        stream.MarkStale("The evidence projection could not be reconciled.");

        Assert.True(stream.IsStale);
        Assert.Equal(EventApplyOutcome.Stale, stream.Apply(Event(2, "task.paused")));
        Assert.All(stream.Buckets, bucket => Assert.True(bucket.IsStale));

        stream.Cutover(7);

        Assert.False(stream.IsStale);
        Assert.Equal(7UL, stream.Cursor);
        Assert.All(stream.Buckets, bucket => Assert.False(bucket.IsStale));
    }

    [Fact]
    public void An_unknown_event_type_advances_the_cursor_and_is_reported()
    {
        var stream = new EventProjectionReducer();

        Assert.Equal(EventApplyOutcome.Applied, stream.Apply(Event(1, "mystery.thing")));

        Assert.Equal(1UL, stream.Cursor);
        Assert.Contains(stream.Problems, problem => problem.Contains("mystery.thing", StringComparison.Ordinal));
        Assert.All(stream.Buckets, bucket => Assert.False(bucket.HasEvents));
    }

    [Fact]
    public void Every_projection_type_of_the_protocol_has_a_mapping()
    {
        Assert.Equal(EventProjectionKind.Tasks, EventStreamProjection.KindOf("task.started"));
        Assert.Equal(EventProjectionKind.Workers, EventStreamProjection.KindOf("worker.task_claimed"));
        Assert.Equal(EventProjectionKind.Preview, EventStreamProjection.KindOf("preview.observed"));
        Assert.Equal(EventProjectionKind.Artifacts, EventStreamProjection.KindOf("artifact.build.completed"));
        Assert.Equal(EventProjectionKind.Evidence, EventStreamProjection.KindOf("evidence.recorded"));
        Assert.Equal(EventProjectionKind.Delivery, EventStreamProjection.KindOf("artifact.export.copied"));
        Assert.Equal(EventProjectionKind.Continuity, EventStreamProjection.KindOf("environment.classified"));
        Assert.Null(EventStreamProjection.KindOf(null));
        Assert.Null(EventStreamProjection.KindOf(string.Empty));
    }

    [Fact]
    public void An_export_event_feeds_delivery_and_not_artifacts()
    {
        var stream = new EventProjectionReducer();
        stream.Apply(Event(1, "artifact.export.verified"));

        Assert.True(stream.Buckets.Single(bucket => bucket.Kind == EventProjectionKind.Delivery).HasEvents);
        Assert.False(stream.Buckets.Single(bucket => bucket.Kind == EventProjectionKind.Artifacts).HasEvents);
    }

    [Theory]
    [InlineData("UP_TO_DATE", ReplayOutcome.UpToDate)]
    [InlineData("REPLAYED", ReplayOutcome.Replayed)]
    [InlineData("GAP", ReplayOutcome.Gap)]
    [InlineData("CURSOR_AHEAD", ReplayOutcome.CursorAhead)]
    [InlineData("RETRY_REQUIRED", ReplayOutcome.RetryRequired)]
    [InlineData("SOMETHING_NEW", ReplayOutcome.Unknown)]
    public void A_replay_status_is_read_from_the_supervisors_summary(string token, ReplayOutcome expected)
    {
        var read = EventStreamProjection.ReadReplay(ReplayJson(token), 4);

        Assert.Equal(expected, read.Status);
        Assert.Equal(99UL, read.SnapshotRevision);
        Assert.Equal(expected is ReplayOutcome.UpToDate or ReplayOutcome.Replayed, read.Advances);
    }

    [Fact]
    public void A_replayed_event_is_read_with_its_sequence_and_type()
    {
        var read = EventStreamProjection.ReadReplay(ReplayJson("REPLAYED", 5, 6), 0);

        Assert.Equal(2, read.Events.Count);
        Assert.Equal(5UL, read.Events[0].Sequence);
        Assert.Equal("task.paused", read.Events[0].EventType);
        Assert.Equal("task-1", read.Events[0].TaskId);
        Assert.Empty(read.Problems);
    }

    [Fact]
    public void A_replay_result_that_is_not_an_object_is_reported()
    {
        using var document = JsonDocument.Parse("[]");
        var read = EventStreamProjection.ReadReplay(document.RootElement, 3);

        Assert.Equal(ReplayOutcome.Unknown, read.Status);
        Assert.NotEmpty(read.Problems);
    }

    [Fact]
    public void The_cursor_is_persisted_and_restored_for_the_same_project()
    {
        var store = new MemoryCursorStore();

        var first = new EventCursorTracker("proj-1", store);
        Assert.Equal(0UL, first.Sequence);
        Assert.True(first.Acknowledge(12));
        Assert.False(first.Acknowledge(12));
        Assert.False(first.Acknowledge(4));

        var reopened = new EventCursorTracker("proj-1", store);
        Assert.Equal(12UL, reopened.Sequence);
        Assert.True(first.IsDurable);
    }

    [Fact]
    public void A_cursor_stored_for_another_project_is_never_reused()
    {
        var store = new MemoryCursorStore();
        new EventCursorTracker("proj-1", store).Acknowledge(12);

        var other = new EventCursorTracker("proj-2", store);

        Assert.Equal(0UL, other.Sequence);
    }

    [Fact]
    public void A_malformed_stored_cursor_starts_at_zero()
    {
        Assert.Equal(0UL, EventCursor.Parse("not json", "proj-1").Sequence);
        Assert.Equal("proj-1", EventCursor.Parse(null, "proj-1").ProjectScope);
    }

    [Fact]
    public async Task A_poll_applies_the_replayed_events_and_acknowledges_the_cursor()
    {
        var store = new MemoryCursorStore();
        var subscription = new SupervisorEventSubscription(
            "proj-1",
            (after, _) => Task.FromResult(new ReplayReadResult(
                ReplayOutcome.Replayed,
                3,
                [Event(after + 1, "task.started"), Event(after + 2, "task.paused")],
                [])),
            cursorStore: store);

        var poll = await subscription.PollAsync(CancellationToken.None);

        Assert.Equal(ReplayOutcome.Replayed, poll.Status);
        Assert.Equal(2, poll.AppliedEvents);
        Assert.Equal(2UL, poll.AcknowledgedSequence);
        Assert.False(poll.IsStale);
        Assert.Equal(2UL, new EventCursorTracker("proj-1", store).Sequence);
    }

    [Fact]
    public async Task A_gap_is_closed_by_one_replay_from_the_cursor()
    {
        var store = new MemoryCursorStore();
        new EventCursorTracker("proj-1", store).Acknowledge(1);
        var calls = 0;
        var subscription = new SupervisorEventSubscription(
            "proj-1",
            (after, _) =>
            {
                calls++;
                return Task.FromResult(calls == 1
                    ? new ReplayReadResult(ReplayOutcome.Gap, 3, [], [])
                    : new ReplayReadResult(ReplayOutcome.Replayed, 3, [Event(after + 1, "task.paused")], []));
            },
            cursorStore: store);

        var poll = await subscription.PollAsync(CancellationToken.None);

        Assert.False(poll.IsStale);
        Assert.Equal(1, poll.AppliedEvents);
        Assert.Equal(2UL, poll.AcknowledgedSequence);
    }

    [Fact]
    public async Task An_unclosable_gap_marks_the_projection_stale_after_a_cutover()
    {
        var store = new MemoryCursorStore();
        var snapshots = 0;
        var subscription = new SupervisorEventSubscription(
            "proj-1",
            (_, _) => Task.FromResult(new ReplayReadResult(ReplayOutcome.Gap, 5, [], [])),
            _ =>
            {
                snapshots++;
                return Task.FromResult<ulong?>(5);
            },
            store);

        var poll = await subscription.PollAsync(CancellationToken.None);

        Assert.True(poll.IsStale);
        Assert.True(poll.RecoveredByCutover);
        Assert.Equal(1, snapshots);
        Assert.Equal(5UL, poll.AcknowledgedSequence);
        Assert.Contains(subscription.Problems, problem => problem.Contains("gap", StringComparison.OrdinalIgnoreCase));
    }

    [Fact]
    public async Task A_gap_with_no_snapshot_available_stays_stale_and_never_advances()
    {
        var store = new MemoryCursorStore();
        var subscription = new SupervisorEventSubscription(
            "proj-1",
            (_, _) => Task.FromResult(new ReplayReadResult(ReplayOutcome.CursorAhead, 0, [], [])),
            cursorStore: store);

        var poll = await subscription.PollAsync(CancellationToken.None);

        Assert.True(poll.IsStale);
        Assert.False(poll.RecoveredByCutover);
        Assert.Equal(0UL, poll.AcknowledgedSequence);
        Assert.True(subscription.IsStale);
    }

    [Fact]
    public async Task A_replay_that_skips_a_sequence_inside_its_batch_is_replayed_again()
    {
        var store = new MemoryCursorStore();
        var calls = 0;
        var subscription = new SupervisorEventSubscription(
            "proj-1",
            (_, _) =>
            {
                calls++;
                return Task.FromResult(calls == 1
                    ? new ReplayReadResult(ReplayOutcome.Replayed, 2, [Event(2, "task.paused")], [])
                    : new ReplayReadResult(
                        ReplayOutcome.Replayed, 2, [Event(1, "task.started"), Event(2, "task.paused")], []));
            },
            cursorStore: store);

        var poll = await subscription.PollAsync(CancellationToken.None);

        Assert.False(poll.IsStale);
        Assert.Equal(2UL, poll.AcknowledgedSequence);
        Assert.Equal(2, poll.AppliedEvents);
    }

    [Fact]
    public async Task A_stale_subscription_is_cleared_only_by_an_accepted_cutover()
    {
        var store = new MemoryCursorStore();
        var replayAt = new List<ulong>();
        var subscription = new SupervisorEventSubscription(
            "proj-1",
            (after, _) =>
            {
                replayAt.Add(after);
                // Only a cursor at the snapshot revision can be replayed, so the
                // gap is closed by the cutover and by nothing else.
                return Task.FromResult(after >= 5
                    ? new ReplayReadResult(ReplayOutcome.Replayed, 5, [], [])
                    : new ReplayReadResult(ReplayOutcome.Gap, 5, [], []));
            },
            _ => Task.FromResult<ulong?>(5),
            store);

        subscription.Projections.MarkStale("A gap was detected before this poll.");
        var poll = await subscription.PollAsync(CancellationToken.None);

        Assert.True(poll.RecoveredByCutover);
        Assert.False(poll.IsStale);
        Assert.Equal(5UL, poll.AcknowledgedSequence);
        Assert.Equal(5UL, replayAt[0]);
    }

    [Fact]
    public void A_task_transition_feeds_the_task_projection()
    {
        var reducer = new EventProjectionReducer();
        var transition = JsonDocument.Parse(
            """
            {"from":"QUEUED","to":"RUNNING","reason":"started","revision":2}
            """).RootElement.Clone();

        Assert.Equal(
            EventApplyOutcome.Applied,
            reducer.Apply(new SupervisorEventRecord("proj-1", 1, "task.state_changed", "task-1", transition, 1)));

        var presentation = Assert.Single(reducer.TaskStates).Value;
        Assert.Equal("RUNNING", presentation.Token);
        Assert.Equal(PresentationSeverity.Information, presentation.Severity);
        Assert.Equal("RUNNING", Assert.Single(reducer.TaskStates, entry => entry.Key == "task-1").Value.Token);
    }

    [Fact]
    public void An_older_task_transition_never_moves_the_task_backwards()
    {
        var reducer = new EventProjectionReducer();
        reducer.Apply(new SupervisorEventRecord(
            "proj-1", 1, "task.state_changed", "task-1", Transition("RUNNING", 3), 1));

        reducer.Apply(new SupervisorEventRecord(
            "proj-1", 2, "task.state_changed", "task-1", Transition("PAUSED", 2), 2));

        Assert.Equal("RUNNING", reducer.TaskStates["task-1"].Token);
    }

    [Fact]
    public void A_task_transition_without_a_target_state_is_reported()
    {
        var reducer = new EventProjectionReducer();
        var payload = JsonDocument.Parse("{\"from\":\"QUEUED\"}").RootElement.Clone();

        reducer.Apply(new SupervisorEventRecord("proj-1", 1, "task.state_changed", "task-1", payload, 1));

        Assert.Empty(reducer.TaskStates);
        Assert.Contains(reducer.Problems, problem => problem.Contains("no target state", StringComparison.Ordinal));
    }

    [Fact]
    public void The_last_payload_of_a_projection_feeds_its_existing_projection()
    {
        var reducer = new EventProjectionReducer();
        var continuity = JsonDocument.Parse(
            """
            {"aggregateState":"HOST_SUSPENDED","continuityDimensions":{"uiConnectionState":"CONNECTED","hostState":"SUSPENDED","deviceAvailabilityState":"AVAILABLE","providerAvailabilityState":"AVAILABLE","leaseState":"HELD","reconciliationState":"NOT_REQUIRED"}}
            """).RootElement.Clone();

        reducer.Apply(new SupervisorEventRecord("proj-1", 1, "continuity.state_changed", null, continuity, 1));

        var payload = reducer.LatestPayload(EventProjectionKind.Continuity);
        Assert.NotNull(payload);
        Assert.True(ContinuityProjection.TryRead(payload!.Value, completionAgrees: false, out var readout, out _));
        Assert.Equal(ContinuityStates.HostSuspended, readout!.AggregateState);
        Assert.Null(reducer.LatestPayload(EventProjectionKind.Delivery));
    }

    private static JsonElement Transition(string to, ulong revision) =>
        JsonDocument.Parse($"{{\"from\":\"QUEUED\",\"to\":\"{to}\",\"revision\":{revision}}}").RootElement.Clone();

    private sealed class MemoryCursorStore : IEventCursorStore
    {
        private string? _content;

        public string? Read() => _content;

        public void Write(string content) => _content = content;
    }
}
