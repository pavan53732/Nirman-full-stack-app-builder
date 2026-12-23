using System.Text.Json;
using System.Text.Json.Serialization;

namespace Nirman.Ipc;

/// <summary>
/// The outcome of one snapshot-plus-event replay plan (build spec §76.3),
/// mirroring <c>ReplayStatus</c> in
/// <c>crates/nirman-supervisor/src/replay.rs</c>. Only
/// <see cref="UpToDate"/> and <see cref="Replayed"/> let the projection
/// advance; every other value pauses it and names the recovery action.
/// </summary>
[JsonConverter(typeof(JsonStringEnumConverter<SupervisorReplayStatus>))]
public enum SupervisorReplayStatus
{
    /// <summary>The client already holds the durable head; nothing was replayed.</summary>
    [JsonStringEnumMemberName("UP_TO_DATE")]
    UpToDate,

    /// <summary>A contiguous run of events was replayed.</summary>
    [JsonStringEnumMemberName("REPLAYED")]
    Replayed,

    /// <summary>The events do not start at the expected sequence; a resnapshot is required.</summary>
    [JsonStringEnumMemberName("GAP")]
    Gap,

    /// <summary>The client's cursor is beyond the durable head; a resnapshot is required.</summary>
    [JsonStringEnumMemberName("CURSOR_AHEAD")]
    CursorAhead,

    /// <summary>A concurrent writer moved the head during the cutover; the replay is retried.</summary>
    [JsonStringEnumMemberName("RETRY_REQUIRED")]
    RetryRequired,
}

/// <summary>
/// The recovery action a replay summary names (build spec §76.3), mirroring the
/// <c>recoveryAction</c> tokens of
/// <c>crates/nirman-supervisor/src/replay.rs</c>. It tells the client what to
/// ask for; it grants no authority to repair state locally.
/// </summary>
[JsonConverter(typeof(JsonStringEnumConverter<ReplayRecoveryAction>))]
public enum ReplayRecoveryAction
{
    /// <summary>Discard the derived projection and take a fresh snapshot.</summary>
    [JsonStringEnumMemberName("RESNAPSHOT")]
    Resnapshot,

    /// <summary>Ask for the same replay again.</summary>
    [JsonStringEnumMemberName("RETRY_REPLAY")]
    RetryReplay,
}

/// <summary>
/// The presentation-facing summary the supervisor sends beside a replay's
/// events (build spec §76.3), mirroring <c>ReplayPlan::summary</c> in
/// <c>crates/nirman-supervisor/src/replay.rs</c>.
/// </summary>
/// <remarks>
/// The summary is read-only projection fact. It carries the supervisor's
/// decision, never a substitute for one: a client may only mirror it into
/// <see cref="EventReplayCursor"/>.
/// </remarks>
public sealed record SupervisorReplaySummary
{
    /// <summary>The cursor the plan was computed from.</summary>
    public required ulong Cursor { get; init; }

    /// <summary>The revision the snapshot and its events share.</summary>
    public required ulong SnapshotRevision { get; init; }

    /// <summary>The replay outcome.</summary>
    public required SupervisorReplayStatus Status { get; init; }

    /// <summary>Whether this plan lets the projection advance.</summary>
    public required bool AdvancesProjection { get; init; }

    /// <summary>The next sequence the client needs, when a gap was found.</summary>
    public ulong? ExpectedSequenceOptional { get; init; }

    /// <summary>The first sequence actually available, when a gap was found.</summary>
    public ulong? NextAvailableSequenceOptional { get; init; }

    /// <summary>The durable head, when the client's cursor was ahead of it.</summary>
    public ulong? DurableHeadOptional { get; init; }

    /// <summary>The recovery action the supervisor named, when it named one.</summary>
    public ReplayRecoveryAction? RecoveryActionOptional { get; init; }

    /// <summary>
    /// Reads the summary a <c>connection.reconnect</c> result carries under
    /// <c>replay</c>.
    /// </summary>
    /// <param name="summary">The <c>replay</c> object of the command result.</param>
    /// <returns>
    /// The typed summary, or <see langword="null"/> when the value is not an
    /// object or omits a field the plan always writes.
    /// </returns>
    public static SupervisorReplaySummary? TryRead(JsonElement summary)
    {
        if (summary.ValueKind != JsonValueKind.Object
            || !TryReadUInt64(summary, "cursor", out var cursor)
            || !TryReadUInt64(summary, "snapshotRevision", out var snapshotRevision)
            || !TryReadString(summary, "status", out var statusToken)
            || !TryReadBoolean(summary, "advancesProjection", out var advancesProjection)
            || !TryParseStatus(statusToken, out var status))
        {
            return null;
        }

        ReplayRecoveryAction? recoveryAction =
            TryReadString(summary, "recoveryAction", out var actionToken)
            && TryParseRecoveryAction(actionToken, out var action)
                ? action
                : null;

        return new SupervisorReplaySummary
        {
            Cursor = cursor,
            SnapshotRevision = snapshotRevision,
            Status = status,
            AdvancesProjection = advancesProjection,
            ExpectedSequenceOptional = TryReadUInt64(summary, "expectedSequence", out var expected)
                ? expected
                : null,
            NextAvailableSequenceOptional = TryReadUInt64(summary, "nextAvailableSequence", out var next)
                ? next
                : null,
            DurableHeadOptional = TryReadUInt64(summary, "durableHead", out var head) ? head : null,
            RecoveryActionOptional = recoveryAction,
        };
    }

    private static bool TryParseStatus(string token, out SupervisorReplayStatus status)
    {
        switch (token)
        {
            case "UP_TO_DATE":
                status = SupervisorReplayStatus.UpToDate;
                return true;
            case "REPLAYED":
                status = SupervisorReplayStatus.Replayed;
                return true;
            case "GAP":
                status = SupervisorReplayStatus.Gap;
                return true;
            case "CURSOR_AHEAD":
                status = SupervisorReplayStatus.CursorAhead;
                return true;
            case "RETRY_REQUIRED":
                status = SupervisorReplayStatus.RetryRequired;
                return true;
            default:
                status = default;
                return false;
        }
    }

    private static bool TryParseRecoveryAction(string token, out ReplayRecoveryAction action)
    {
        switch (token)
        {
            case "RESNAPSHOT":
                action = ReplayRecoveryAction.Resnapshot;
                return true;
            case "RETRY_REPLAY":
                action = ReplayRecoveryAction.RetryReplay;
                return true;
            default:
                action = default;
                return false;
        }
    }

    private static bool TryReadUInt64(JsonElement element, string name, out ulong value)
    {
        if (element.TryGetProperty(name, out var property) && property.TryGetUInt64(out value))
        {
            return true;
        }

        value = 0;
        return false;
    }

    private static bool TryReadBoolean(JsonElement element, string name, out bool value)
    {
        if (element.TryGetProperty(name, out var property)
            && property.ValueKind is JsonValueKind.True or JsonValueKind.False)
        {
            value = property.ValueKind == JsonValueKind.True;
            return true;
        }

        value = false;
        return false;
    }

    private static bool TryReadString(JsonElement element, string name, out string value)
    {
        if (element.TryGetProperty(name, out var property)
            && property.ValueKind == JsonValueKind.String
            && property.GetString() is { } text)
        {
            value = text;
            return true;
        }

        value = string.Empty;
        return false;
    }
}

/// <summary>Where one delivered event lands relative to the durable cursor (build spec §76.3).</summary>
public enum EventDeliveryOutcome
{
    /// <summary>The event was the next contiguous sequence and the cursor advanced.</summary>
    Applied,

    /// <summary>The event was already applied; a duplicate is harmless.</summary>
    Duplicate,

    /// <summary>The event skipped a sequence; advancement pauses and a resnapshot is required.</summary>
    Gap,

    /// <summary>Advancement is already paused, so the event cannot be applied.</summary>
    Paused,
}

/// <summary>
/// The result of offering one delivered event to an <see cref="EventReplayCursor"/>.
/// </summary>
/// <param name="Outcome">Where the event landed.</param>
/// <param name="Cursor">The cursor after the offer; unchanged when it did not advance.</param>
public sealed record EventDelivery(EventDeliveryOutcome Outcome, EventReplayCursor Cursor)
{
    /// <summary>Whether the event advanced the cursor.</summary>
    public bool Advanced => Outcome == EventDeliveryOutcome.Applied;

    /// <summary>Whether the projection must be discarded and rebuilt from a fresh snapshot.</summary>
    public bool RequiresResnapshot => Outcome is EventDeliveryOutcome.Gap or EventDeliveryOutcome.Paused;
}

/// <summary>
/// The client's durable event cursor (build spec §76.3, TA §81.3, §81.4): the
/// highest contiguous durable sequence the authoritative projection has
/// applied. A reconnect replays strictly after it, and it never regresses.
/// <para>
/// This is cursor bookkeeping for the presentation client, not an authority.
/// It cannot fill a gap from local state, cannot convert a paused projection
/// into an advanced one, and cannot accept a snapshot whose cursor disagrees
/// with the one it sent.
/// </para>
/// </summary>
public sealed record EventReplayCursor
{
    /// <summary>The cursor of a client that holds no durable events.</summary>
    public static EventReplayCursor AtStart { get; } = new();

    /// <summary>
    /// The highest contiguous durable event sequence the projection has
    /// applied. Replay resumes strictly after it.
    /// </summary>
    public ulong AfterSequence { get; init; }

    /// <summary>
    /// Whether advancement is paused because a sequence gap, a cursor ahead of
    /// the durable head, an unstable cutover, or a refused cutover was
    /// observed. Only a fresh snapshot resumes it.
    /// </summary>
    public bool IsPaused { get; init; }

    /// <summary>Whether the projection may apply the next contiguous event.</summary>
    public bool CanAdvance => !IsPaused;

    /// <summary>
    /// The <c>afterSequence</c> a <c>connection.reconnect</c> payload must
    /// carry: the durable cursor. Sending it is what makes replay resume
    /// strictly after the applied events instead of after the handshake
    /// cursor.
    /// </summary>
    public ulong ReconnectAfterSequence => AfterSequence;

    /// <summary>The <c>afterSequence</c> payload of a <c>connection.reconnect</c> command.</summary>
    /// <returns>The payload the command envelope carries.</returns>
    public JsonElement CreateReconnectPayload()
    {
        using var buffer = new MemoryStream();
        using (var writer = new Utf8JsonWriter(buffer))
        {
            writer.WriteStartObject();
            writer.WriteNumber("afterSequence", AfterSequence);
            writer.WriteEndObject();
        }

        using var document = JsonDocument.Parse(buffer.ToArray());
        return document.RootElement.Clone();
    }

    /// <summary>
    /// Offers one delivered event to the cursor (build spec §76.3). A
    /// contiguous event advances it, a replayed event is a harmless
    /// duplicate, and a skipped sequence pauses advancement instead of
    /// advancing over the hole.
    /// </summary>
    /// <param name="sequence">The durable sequence the event carries.</param>
    /// <returns>Where the event landed and the resulting cursor.</returns>
    public EventDelivery Receive(ulong sequence)
    {
        if (sequence <= AfterSequence)
        {
            return new EventDelivery(EventDeliveryOutcome.Duplicate, this);
        }

        if (IsPaused)
        {
            return new EventDelivery(EventDeliveryOutcome.Paused, this);
        }

        if (sequence != AfterSequence + 1)
        {
            return new EventDelivery(EventDeliveryOutcome.Gap, this with { IsPaused = true });
        }

        return new EventDelivery(
            EventDeliveryOutcome.Applied,
            this with { AfterSequence = sequence });
    }

    /// <summary>
    /// Advances the cursor to the highest contiguous sequence the reducer has
    /// applied. Duplicate acknowledgements are harmless and the cursor never
    /// regresses.
    /// </summary>
    /// <param name="highestContiguousSequence">The highest contiguous sequence applied.</param>
    /// <returns>The cursor with the advanced position.</returns>
    public EventReplayCursor Acknowledge(ulong highestContiguousSequence) =>
        highestContiguousSequence > AfterSequence
            ? this with { AfterSequence = highestContiguousSequence }
            : this;

    /// <summary>
    /// Applies one snapshot cutover atomically (build spec §76.3): the snapshot
    /// revision and its cursor are accepted together, or neither advances the
    /// projection.
    /// </summary>
    /// <remarks>
    /// A plan that does not advance, or one whose echoed cursor differs from
    /// this cursor, pauses the projection rather than re-anchoring it silently
    /// to a snapshot this client did not ask for.
    /// </remarks>
    /// <param name="summary">The replay summary the supervisor returned.</param>
    /// <returns>The cursor after the cutover.</returns>
    public EventReplayCursor CutOver(SupervisorReplaySummary summary)
    {
        ArgumentNullException.ThrowIfNull(summary);
        if (!summary.AdvancesProjection || summary.Cursor != AfterSequence)
        {
            return this with { IsPaused = true };
        }

        return this with { AfterSequence = summary.SnapshotRevision, IsPaused = false };
    }

    /// <summary>
    /// Resumes advancement after a resnapshot was accepted at
    /// <paramref name="durableSequence"/>. Replay then resumes strictly after
    /// that sequence.
    /// </summary>
    /// <param name="durableSequence">The sequence the accepted snapshot stands for.</param>
    /// <returns>The unpaused cursor.</returns>
    public EventReplayCursor ResumeAfterResnapshot(ulong durableSequence) =>
        this with { AfterSequence = Math.Max(AfterSequence, durableSequence), IsPaused = false };
}

/// <summary>
/// Re-bases a canonical <see cref="EventSubscription"/> (nirman-schemas.md
/// §1.43) on the durable cursor, so a resume asks the supervisor for events
/// strictly after what the client already holds (build spec §76.3).
/// </summary>
public static class EventSubscriptionResumption
{
    /// <summary>
    /// The same subscription resumed from <paramref name="cursor"/>: its
    /// <c>fromEventSequence</c> and acknowledged position both become the
    /// durable cursor and it is active again.
    /// </summary>
    /// <param name="subscription">The subscription to re-base.</param>
    /// <param name="cursor">The durable cursor to resume from.</param>
    /// <returns>The resumed subscription.</returns>
    public static EventSubscription ResumeFrom(
        this EventSubscription subscription,
        EventReplayCursor cursor)
    {
        ArgumentNullException.ThrowIfNull(subscription);
        ArgumentNullException.ThrowIfNull(cursor);
        var resumed = subscription with
        {
            FromEventSequence = cursor.AfterSequence,
            Status = EventSubscriptionStatus.Active,
        };
        resumed.AcknowledgedEventSequence = cursor.AfterSequence;
        return resumed;
    }

    /// <summary>
    /// Whether a subscription's own cursor still lets it advance: a subscription
    /// that detected a gap is paused until it is resumed from a fresh cursor.
    /// </summary>
    /// <param name="subscription">The subscription to inspect.</param>
    /// <returns>Whether the subscription may deliver the next contiguous event.</returns>
    public static bool CanAdvance(this EventSubscription subscription)
    {
        ArgumentNullException.ThrowIfNull(subscription);
        return subscription.Status is EventSubscriptionStatus.Active
            or EventSubscriptionStatus.Requested;
    }
}
