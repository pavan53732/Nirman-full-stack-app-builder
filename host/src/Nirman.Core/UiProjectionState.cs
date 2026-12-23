namespace Nirman.Core;

/// <summary>
/// The C#/.NET WinUI 3 client's presentation state (TA §57.6): the selected
/// project, open tabs, expanded task nodes, filters, scroll position, optimistic
/// form values, and the last acknowledged event sequence.
/// <para>
/// This is presentation state only. Authoritative task, worker, preview,
/// reasoning, evidence, and health state arrives from the supervisor, and no
/// value held here can mark a task complete, authorize a command, promote an
/// artifact, or change a policy (BS §76, ADR-201). On reconnect the UI discards
/// stale projections and rebuilds them from the supervisor snapshot plus
/// durable events; <see cref="Empty"/> drops everything this type holds.
/// </para>
/// </summary>
public sealed record UiProjectionState
{
    private static readonly IReadOnlyDictionary<string, string> NoFormValues =
        new Dictionary<string, string>(StringComparer.Ordinal);

    /// <summary>The empty state: nothing selected, nothing acknowledged.</summary>
    public static UiProjectionState Empty { get; } = new();

    /// <summary>The project the user has selected, when one is selected.</summary>
    public string? SelectedProjectId { get; init; }

    /// <summary>The document tabs the workspace has open.</summary>
    public IReadOnlyList<string> OpenTabIds { get; init; } = [];

    /// <summary>The task nodes the user has expanded.</summary>
    public IReadOnlyList<string> ExpandedTaskIds { get; init; } = [];

    /// <summary>The active list filter, when one is applied.</summary>
    public string? ActiveFilter { get; init; }

    /// <summary>The vertical scroll offset of the active surface.</summary>
    public double ScrollPosition { get; init; }

    /// <summary>
    /// Form values the user has typed but the supervisor has not confirmed.
    /// They display intent only; they never advance authoritative state.
    /// </summary>
    public IReadOnlyDictionary<string, string> OptimisticFormValues { get; init; } = NoFormValues;

    /// <summary>The highest durable event sequence the reducer has applied.</summary>
    public ulong LastAcknowledgedEventSequence { get; init; }

    /// <summary>
    /// Advances the applied-event cursor (BS §76.3). A duplicate or older
    /// acknowledgement is harmless and the cursor never regresses.
    /// </summary>
    /// <param name="sequence">The highest contiguous sequence applied.</param>
    /// <returns>The state with the advanced cursor, or this state when it did not advance.</returns>
    public UiProjectionState WithAcknowledgedEventSequence(ulong sequence) =>
        sequence > LastAcknowledgedEventSequence
            ? this with { LastAcknowledgedEventSequence = sequence }
            : this;
}
