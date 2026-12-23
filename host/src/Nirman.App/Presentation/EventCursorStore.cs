using System.Text.Json;

namespace Nirman.App.Presentation;

/// <summary>
/// The durable event cursor the presentation client holds for one project
/// (build spec §76.3). It is the highest contiguous sequence the client
/// acknowledged, persisted so a restart reconnects from where it stopped
/// instead of from zero.
/// </summary>
/// <param name="ProjectScope">The project the cursor belongs to.</param>
/// <param name="Sequence">The highest contiguous acknowledged sequence.</param>
public sealed record EventCursor(string ProjectScope, ulong Sequence)
{
    private static readonly JsonSerializerOptions SerializerOptions = new()
    {
        WriteIndented = true,
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
    };

    /// <summary>The cursor of a client that has acknowledged nothing yet.</summary>
    /// <param name="projectScope">The project the cursor belongs to.</param>
    /// <returns>A cursor at sequence zero.</returns>
    public static EventCursor Start(string projectScope)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        return new EventCursor(projectScope, 0);
    }

    /// <summary>Serializes the cursor for its local file.</summary>
    /// <returns>Indented JSON.</returns>
    public string Serialize() => JsonSerializer.Serialize(this, SerializerOptions);

    /// <summary>
    /// Reads a stored cursor. A cursor for another project, an unreadable file,
    /// or a malformed value yields the start cursor rather than a guess: a wrong
    /// cursor could silently skip durable events.
    /// </summary>
    /// <param name="json">The stored JSON, or null.</param>
    /// <param name="projectScope">The project the caller is connecting to.</param>
    /// <returns>The cursor to resume from.</returns>
    public static EventCursor Parse(string? json, string projectScope)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        if (string.IsNullOrWhiteSpace(json))
        {
            return Start(projectScope);
        }

        try
        {
            var parsed = JsonSerializer.Deserialize<EventCursor>(json, SerializerOptions);
            return parsed is not null
                && string.Equals(parsed.ProjectScope, projectScope, StringComparison.Ordinal)
                ? parsed
                : Start(projectScope);
        }
        catch (JsonException)
        {
            return Start(projectScope);
        }
    }
}

/// <summary>
/// Where an <see cref="EventCursorTracker"/> keeps its cursor. The interface
/// exists so the tracker's monotonic rule is testable without touching a disk;
/// the host implementation writes the file atomically.
/// </summary>
public interface IEventCursorStore
{
    /// <summary>The stored cursor text, or null when nothing is stored.</summary>
    /// <returns>The stored content.</returns>
    string? Read();

    /// <summary>Replaces the stored cursor text.</summary>
    /// <param name="content">The serialized cursor.</param>
    void Write(string content);
}

/// <summary>
/// Holds the acknowledged event cursor for one project and persists every
/// advance. The cursor never regresses: a duplicate or out-of-order
/// acknowledgement is ignored, exactly as <c>EventSubscription::acknowledge</c>
/// ignores it on the supervisor side.
/// </summary>
public sealed class EventCursorTracker
{
    private readonly IEventCursorStore? _store;

    /// <summary>Creates a tracker over a store.</summary>
    /// <param name="projectScope">The project the cursor belongs to.</param>
    /// <param name="store">The durable store, or null for an in-memory cursor.</param>
    public EventCursorTracker(string projectScope, IEventCursorStore? store = null)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        ProjectScope = projectScope;
        _store = store;
        Sequence = EventCursor.Parse(store?.Read(), projectScope).Sequence;
    }

    /// <summary>The project the cursor belongs to.</summary>
    public string ProjectScope { get; }

    /// <summary>The highest contiguous acknowledged sequence.</summary>
    public ulong Sequence { get; private set; }

    /// <summary>Whether the cursor survives a restart.</summary>
    public bool IsDurable => _store is not null;

    /// <summary>
    /// Advances the cursor to a sequence the client acknowledges as contiguous.
    /// </summary>
    /// <param name="sequence">The highest contiguous sequence received.</param>
    /// <returns>True when the cursor advanced and was persisted.</returns>
    public bool Acknowledge(ulong sequence)
    {
        if (sequence <= Sequence)
        {
            return false;
        }

        Sequence = sequence;
        Persist();
        return true;
    }

    /// <summary>
    /// Sets the cursor from an accepted snapshot cutover. A cutover is the one
    /// operation allowed to move the cursor to a revision the events did not
    /// reach, because the supervisor supplied the snapshot at that revision.
    /// </summary>
    /// <param name="snapshotRevision">The revision the snapshot was taken at.</param>
    public void Cutover(ulong snapshotRevision)
    {
        Sequence = snapshotRevision;
        Persist();
    }

    private void Persist() =>
        _store?.Write(new EventCursor(ProjectScope, Sequence).Serialize());
}
