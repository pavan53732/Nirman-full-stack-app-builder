namespace Nirman.App.Presentation;

/// <summary>One activity or log entry shown in the logs region.</summary>
/// <param name="Sequence">Monotonic arrival sequence.</param>
/// <param name="Level">The normalized level: DEBUG, INFO, WARNING, or ERROR.</param>
/// <param name="Source">Where the entry came from.</param>
/// <param name="Message">The safe message; never a credential or raw stack trace.</param>
public sealed record LogEntry(ulong Sequence, string Level, string Source, string Message)
{
    /// <summary>A one-line text form that always names the level.</summary>
    public string Text => $"[{Level}] {Source}: {Message}";
}

/// <summary>
/// A bounded, append-only log for the workspace logs region. It keeps at most
/// <c>capacity</c> entries and drops the oldest, so a long-running build cannot
/// grow the UI's memory without limit. Filtering is presentation only.
/// </summary>
public sealed class LogBuffer
{
    /// <summary>The levels a log line can normalize to.</summary>
    public static IReadOnlyList<string> Levels { get; } = ["DEBUG", "INFO", "WARNING", "ERROR"];

    private readonly Queue<LogEntry> _entries = new();
    private ulong _nextSequence;
    private ulong _dropped;

    /// <summary>Creates a bounded buffer.</summary>
    /// <param name="capacity">The maximum number of retained entries; must be positive.</param>
    public LogBuffer(int capacity)
    {
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(capacity);
        Capacity = capacity;
    }

    /// <summary>The maximum number of retained entries.</summary>
    public int Capacity { get; }

    /// <summary>The number of entries evicted since the buffer was created.</summary>
    public ulong DroppedCount => _dropped;

    /// <summary>The retained entries, oldest first.</summary>
    public IReadOnlyList<LogEntry> Entries => [.. _entries];

    /// <summary>
    /// Appends one entry, normalizing its level and evicting the oldest entry
    /// when full.
    /// </summary>
    /// <param name="level">The level token; unrecognized tokens become INFO.</param>
    /// <param name="source">The source name.</param>
    /// <param name="message">The message.</param>
    /// <returns>The stored entry.</returns>
    public LogEntry Append(string level, string source, string message)
    {
        ArgumentNullException.ThrowIfNull(source);
        ArgumentNullException.ThrowIfNull(message);
        var entry = new LogEntry(_nextSequence++, NormalizeLevel(level), source, message);
        if (_entries.Count == Capacity)
        {
            _entries.Dequeue();
            _dropped++;
        }

        _entries.Enqueue(entry);
        return entry;
    }

    /// <summary>Removes every entry. The drop count is kept.</summary>
    public void Clear() => _entries.Clear();

    /// <summary>
    /// The entries matching a minimum level and a case-insensitive text query,
    /// oldest first.
    /// </summary>
    /// <param name="minimumLevel">The lowest level to include; null includes all.</param>
    /// <param name="query">Text to match against the entry, or null for all.</param>
    /// <returns>The filtered entries.</returns>
    public IReadOnlyList<LogEntry> Filter(string? minimumLevel, string? query)
    {
        var minimum = string.IsNullOrWhiteSpace(minimumLevel)
            ? 0
            : LevelRank(NormalizeLevel(minimumLevel));
        var text = string.IsNullOrWhiteSpace(query) ? null : query.Trim();
        return [.. _entries.Where(entry =>
            LevelRank(entry.Level) >= minimum
            && (text is null || entry.Text.Contains(text, StringComparison.OrdinalIgnoreCase)))];
    }

    /// <summary>Normalizes a level token to the four-level vocabulary.</summary>
    /// <param name="level">The input token.</param>
    /// <returns>DEBUG, INFO, WARNING, or ERROR.</returns>
    public static string NormalizeLevel(string? level) => level?.Trim().ToUpperInvariant() switch
    {
        "DEBUG" or "TRACE" or "VERBOSE" => "DEBUG",
        "WARN" or "WARNING" => "WARNING",
        "ERROR" or "ERR" or "FATAL" or "CRITICAL" => "ERROR",
        _ => "INFO",
    };

    private static int LevelRank(string level) => level switch
    {
        "DEBUG" => 0,
        "INFO" => 1,
        "WARNING" => 2,
        "ERROR" => 3,
        _ => 1,
    };
}
