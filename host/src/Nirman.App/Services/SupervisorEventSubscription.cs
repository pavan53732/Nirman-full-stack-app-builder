using Nirman.App.Presentation;

namespace Nirman.App.Services;

/// <summary>What one poll of the event subscription did (build spec §76.3).</summary>
/// <param name="Status">The supervisor's replay status for the poll.</param>
/// <param name="AppliedEvents">How many durable events advanced the projections.</param>
/// <param name="DuplicateEvents">How many events were already held.</param>
/// <param name="RecoveredByReplay">Whether a failed poll was closed by a replay from the cursor.</param>
/// <param name="RecoveredByCutover">Whether a gap was closed by an accepted snapshot cutover.</param>
/// <param name="IsStale">Whether the projection state is withheld until a cutover succeeds.</param>
/// <param name="Problem">What went wrong, when something did.</param>
/// <param name="AcknowledgedSequence">The cursor after the poll.</param>
public sealed record EventSubscriptionPoll(
    ReplayOutcome Status,
    int AppliedEvents,
    int DuplicateEvents,
    bool RecoveredByReplay,
    bool RecoveredByCutover,
    bool IsStale,
    string? Problem,
    ulong AcknowledgedSequence);

/// <summary>
/// The presentation side of the <c>EventSubscription</c> lifecycle (build spec
/// §76.3, technical architecture §81.3): subscribe at a durable cursor, replay
/// the events strictly after it, acknowledge the highest contiguous sequence,
/// and treat a sequence gap as a condition that pauses advancement.
/// <para>
/// The cursor is durable: it is restored when the subscription is created and
/// persisted on every acknowledgement, so a restart resumes from where it
/// stopped rather than from zero. A gap is closed by one replay from the cursor,
/// then by one snapshot cutover; if neither closes it the projections are marked
/// stale and stay withheld. The subscription never fills a gap from local state
/// and never converts a replay failure into an up-to-date projection.
/// </para>
/// </summary>
public sealed class SupervisorEventSubscription
{
    private readonly Func<ulong, CancellationToken, Task<ReplayReadResult>> _replay;
    private readonly Func<CancellationToken, Task<ulong?>>? _snapshot;

    /// <summary>Creates a subscription over the supervisor's replay and snapshot.</summary>
    /// <param name="projectScope">The project the subscription is bound to.</param>
    /// <param name="replay">Replays the events after a sequence.</param>
    /// <param name="snapshot">Reads a fresh snapshot revision, when a cutover is available.</param>
    /// <param name="cursorStore">The durable cursor store, or null for an in-memory cursor.</param>
    public SupervisorEventSubscription(
        string projectScope,
        Func<ulong, CancellationToken, Task<ReplayReadResult>> replay,
        Func<CancellationToken, Task<ulong?>>? snapshot = null,
        IEventCursorStore? cursorStore = null)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        ArgumentNullException.ThrowIfNull(replay);
        ProjectScope = projectScope;
        _replay = replay;
        _snapshot = snapshot;
        Cursor = new EventCursorTracker(projectScope, cursorStore);
        Projections = new EventProjectionReducer(Cursor.Sequence);
    }

    /// <summary>The project the subscription is bound to.</summary>
    public string ProjectScope { get; }

    /// <summary>The seven authoritative projections.</summary>
    public EventProjectionReducer Projections { get; }

    /// <summary>The durable acknowledged cursor.</summary>
    public EventCursorTracker Cursor { get; }

    /// <summary>Whether the projections are withheld pending a snapshot cutover.</summary>
    public bool IsStale => Projections.IsStale;

    /// <summary>Everything the subscription could not read or reconcile.</summary>
    public IReadOnlyList<string> Problems => Projections.Problems;

    /// <summary>
    /// Polls one replay, applies what it returned, and acknowledges the cursor.
    /// </summary>
    /// <param name="cancellationToken">Cancels the replay.</param>
    /// <returns>What the poll did.</returns>
    public async Task<EventSubscriptionPoll> PollAsync(CancellationToken cancellationToken)
    {
        var applied = 0;
        var duplicates = 0;
        var recoveredByReplay = false;
        var recoveredByCutover = false;

        if (Projections.IsStale)
        {
            if (await TryCutoverAsync(cancellationToken).ConfigureAwait(false) is { } cutRevision)
            {
                recoveredByCutover = true;
                Projections.Cutover(cutRevision);
                Cursor.Cutover(cutRevision);
            }
            else
            {
                return Poll(
                    ReplayOutcome.Gap, 0, 0, false, false,
                    Projections.StaleReason ?? "The projection state is stale.");
            }
        }

        var read = await _replay(Cursor.Sequence, cancellationToken).ConfigureAwait(false);
        if (!read.Advances)
        {
            // A gap, an ahead cursor, or an unstable head: replay once from the
            // cursor the client actually holds before asking for a snapshot.
            read = await _replay(Cursor.Sequence, cancellationToken).ConfigureAwait(false);
            recoveredByReplay = read.Advances;

            if (!read.Advances)
            {
                if (await TryCutoverAsync(cancellationToken).ConfigureAwait(false) is { } revision)
                {
                    Projections.Cutover(revision);
                    Cursor.Cutover(revision);
                    recoveredByCutover = true;
                    read = await _replay(Cursor.Sequence, cancellationToken).ConfigureAwait(false);
                }

                if (!read.Advances)
                {
                    var why = read.Status switch
                    {
                        ReplayOutcome.Gap =>
                            $"The event stream has a gap after sequence {Cursor.Sequence} that a replay and a snapshot could not close.",
                        ReplayOutcome.CursorAhead =>
                            $"The stored cursor {Cursor.Sequence} is ahead of the supervisor's durable head.",
                        ReplayOutcome.RetryRequired =>
                            "The supervisor could not produce a stable replay after repeated attempts.",
                        _ =>
                            $"The event replay returned '{read.Status}', which this build cannot advance from.",
                    };
                    Projections.MarkStale(why);
                    return Poll(read.Status, 0, 0, recoveredByReplay, recoveredByCutover, why);
                }
            }
        }

        var gapInBatch = false;
        foreach (var record in read.Events)
        {
            switch (Projections.Apply(record))
            {
                case EventApplyOutcome.Applied:
                    applied++;
                    break;
                case EventApplyOutcome.Duplicate:
                    duplicates++;
                    break;
                case EventApplyOutcome.Gap:
                    gapInBatch = true;
                    break;
                case EventApplyOutcome.Stale:
                case EventApplyOutcome.Malformed:
                default:
                    break;
            }

            if (gapInBatch)
            {
                break;
            }
        }

        if (gapInBatch)
        {
            // The batch was not contiguous. Replay once from the cursor; the
            // applied prefix is durable in the ledger, so a second read must
            // start at or below the gap and run to the head.
            var retry = await _replay(Cursor.Sequence, cancellationToken).ConfigureAwait(false);
            var closed = retry.Advances;
            if (closed)
            {
                foreach (var record in retry.Events)
                {
                    var outcome = Projections.Apply(record);
                    if (outcome == EventApplyOutcome.Applied)
                    {
                        applied++;
                    }
                    else if (outcome == EventApplyOutcome.Gap)
                    {
                        closed = false;
                        break;
                    }
                }
            }

            if (!closed)
            {
                var why = $"The replayed events were not contiguous after sequence {Cursor.Sequence}.";
                Projections.MarkStale(why);
                return Poll(ReplayOutcome.Gap, applied, duplicates, recoveredByReplay, recoveredByCutover, why);
            }

            recoveredByReplay = true;
        }

        if (Projections.Cursor > Cursor.Sequence)
        {
            Cursor.Acknowledge(Projections.Cursor);
        }

        return Poll(
            applied > 0 ? ReplayOutcome.Replayed : read.Status,
            applied,
            duplicates,
            recoveredByReplay,
            recoveredByCutover);
    }

    /// <summary>
    /// Polls on a fixed interval until the caller cancels, reporting each poll.
    /// </summary>
    /// <param name="onPollAsync">Invoked with each poll's result.</param>
    /// <param name="interval">The poll interval.</param>
    /// <param name="cancellationToken">Stops the loop.</param>
    /// <returns>A task that completes when the loop stops.</returns>
    public async Task RunAsync(
        Func<EventSubscriptionPoll, Task> onPollAsync,
        TimeSpan interval,
        CancellationToken cancellationToken)
    {
        ArgumentNullException.ThrowIfNull(onPollAsync);
        if (interval <= TimeSpan.Zero)
        {
            throw new ArgumentOutOfRangeException(nameof(interval), "The poll interval must be positive.");
        }

        using var timer = new PeriodicTimer(interval);
        do
        {
            var poll = await PollAsync(cancellationToken).ConfigureAwait(true);
            await onPollAsync(poll).ConfigureAwait(true);
        }
        while (await timer.WaitForNextTickAsync(cancellationToken).ConfigureAwait(true));
    }

    private async Task<ulong?> TryCutoverAsync(CancellationToken cancellationToken)
    {
        if (_snapshot is null)
        {
            return null;
        }

        try
        {
            return await _snapshot(cancellationToken).ConfigureAwait(false);
        }
        catch (IOException)
        {
            return null;
        }
        catch (TimeoutException)
        {
            return null;
        }
    }

    private EventSubscriptionPoll Poll(
        ReplayOutcome status,
        int applied,
        int duplicates,
        bool recoveredByReplay,
        bool recoveredByCutover,
        string? problem = null) =>
        new(
            status,
            applied,
            duplicates,
            recoveredByReplay,
            recoveredByCutover,
            Projections.IsStale,
            problem,
            Cursor.Sequence);
}
