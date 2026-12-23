namespace Nirman.App.Presentation;

/// <summary>One displayed chat turn. Kinds are presentation labels, not lifecycle states.</summary>
/// <param name="TurnId">Stable turn identity.</param>
/// <param name="Sequence">The durable event sequence the turn came from.</param>
/// <param name="Kind">USER, ASSISTANT, SYSTEM, APPROVAL, or ERROR.</param>
/// <param name="Text">The safe text to show.</param>
/// <param name="Approval">The inline approval card, when the turn mirrors one.</param>
/// <param name="Timestamp">When the turn was produced, when known.</param>
public sealed record ChatTurn(
    string TurnId,
    ulong Sequence,
    string Kind,
    string Text,
    ActionCenterCard? Approval,
    DateTimeOffset? Timestamp)
{
    /// <summary>A user turn.</summary>
    public const string UserKind = "USER";

    /// <summary>An assistant turn.</summary>
    public const string AssistantKind = "ASSISTANT";

    /// <summary>A runtime or supervisor notice.</summary>
    public const string SystemKind = "SYSTEM";

    /// <summary>An inline mirror of an Action Center card.</summary>
    public const string ApprovalKind = "APPROVAL";

    /// <summary>A typed failure.</summary>
    public const string ErrorKind = "ERROR";

    /// <summary>A text label that always names the speaker.</summary>
    public string SpeakerLabel => Kind switch
    {
        UserKind => "You",
        AssistantKind => "Nirman",
        ApprovalKind => "Decision needed",
        ErrorKind => "Error",
        _ => "System",
    };
}

/// <summary>The outcome of applying one chat turn.</summary>
public enum ChatApplyOutcome
{
    /// <summary>The turn advanced the transcript.</summary>
    Applied,

    /// <summary>The turn repeated one already shown.</summary>
    Duplicate,

    /// <summary>The turn conflicted with one already shown and was not applied.</summary>
    Quarantined,

    /// <summary>The turn arrived before a gap was filled and is held.</summary>
    Buffered,
}

/// <summary>
/// The chat region's projection reducer. Turns are applied strictly by durable
/// sequence: a turn is never shown out of order to fill a gap, a conflicting
/// duplicate never overwrites the displayed turn, and a snapshot cutover
/// replaces the transcript atomically. It owns no task or completion state.
/// </summary>
public sealed class ChatTranscript
{
    private readonly List<ChatTurn> _turns = [];
    private readonly SortedDictionary<ulong, ChatTurn> _pending = [];
    private readonly List<string> _problems = [];
    private ulong _lastSequence;

    /// <summary>The applied turns, in sequence order.</summary>
    public IReadOnlyList<ChatTurn> Turns => _turns;

    /// <summary>The last contiguous sequence applied.</summary>
    public ulong LastSequence => _lastSequence;

    /// <summary>The turns waiting behind a gap, in sequence order.</summary>
    public IReadOnlyList<ChatTurn> Pending => [.. _pending.Values];

    /// <summary>Conflicts and malformed arrivals seen so far.</summary>
    public IReadOnlyList<string> Problems => _problems;

    /// <summary>
    /// Replaces the transcript from a snapshot cursor. This is the atomic
    /// cutover: the snapshot and its cursor are accepted together or not at
    /// all, and any held turn at or below the cursor is discarded.
    /// </summary>
    /// <param name="cursor">The snapshot's last sequence.</param>
    /// <param name="turns">The turns the snapshot contains.</param>
    public void Reset(ulong cursor, IEnumerable<ChatTurn> turns)
    {
        ArgumentNullException.ThrowIfNull(turns);
        _turns.Clear();
        _pending.Clear();
        _problems.Clear();
        _lastSequence = cursor;
        foreach (var turn in turns
            .Where(turn => turn.Sequence <= cursor)
            .OrderBy(turn => turn.Sequence))
        {
            if (_turns.Count > 0 && _turns[^1].Sequence == turn.Sequence)
            {
                _problems.Add($"The snapshot carried two turns at sequence {turn.Sequence}; the first is kept.");
                continue;
            }

            _turns.Add(turn);
        }
    }

    /// <summary>
    /// Applies one turn by durable sequence.
    /// </summary>
    /// <param name="turn">The incoming turn.</param>
    /// <returns>What happened to it.</returns>
    public ChatApplyOutcome Apply(ChatTurn turn)
    {
        ArgumentNullException.ThrowIfNull(turn);
        if (turn.Sequence <= _lastSequence)
        {
            var shown = _turns.FirstOrDefault(existing => existing.Sequence == turn.Sequence);
            if (shown is not null && SameTurn(shown, turn))
            {
                return ChatApplyOutcome.Duplicate;
            }

            _problems.Add(
                $"A turn at sequence {turn.Sequence} conflicts with the displayed turn; it was quarantined.");
            return ChatApplyOutcome.Quarantined;
        }

        if (turn.Sequence == _lastSequence + 1)
        {
            Append(turn);
            FlushPending();
            return ChatApplyOutcome.Applied;
        }

        if (_pending.TryGetValue(turn.Sequence, out var existing))
        {
            if (SameTurn(existing, turn))
            {
                return ChatApplyOutcome.Duplicate;
            }

            _problems.Add($"Two different turns arrived at sequence {turn.Sequence}; the first is kept.");
            return ChatApplyOutcome.Quarantined;
        }

        _pending[turn.Sequence] = turn;
        return ChatApplyOutcome.Buffered;
    }

    private void FlushPending()
    {
        while (_pending.TryGetValue(_lastSequence + 1, out var next))
        {
            _pending.Remove(next.Sequence);
            Append(next);
        }
    }

    private void Append(ChatTurn turn)
    {
        _turns.Add(turn);
        _lastSequence = turn.Sequence;
    }

    private static bool SameTurn(ChatTurn left, ChatTurn right) =>
        string.Equals(left.TurnId, right.TurnId, StringComparison.Ordinal)
        && string.Equals(left.Kind, right.Kind, StringComparison.Ordinal)
        && string.Equals(left.Text, right.Text, StringComparison.Ordinal)
        && string.Equals(left.Approval?.AccessibleSummary, right.Approval?.AccessibleSummary, StringComparison.Ordinal);
}
