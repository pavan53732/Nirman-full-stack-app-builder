namespace Nirman.App.Views;

/// <summary>
/// The connection condition one surface states for itself. A page that shows a
/// supervisor record is never allowed to read as live while the record it holds
/// is old, so each page carries its own condition instead of relying on the
/// shell banner alone.
/// </summary>
public enum PageConnectionKind
{
    /// <summary>Nothing known is interrupting the records on this page.</summary>
    Connected,

    /// <summary>
    /// The page holds a record the current event stream no longer confirms, so
    /// the values on it are the last ones the supervisor reported.
    /// </summary>
    Stale,

    /// <summary>No reachable supervisor; every value on the page is old.</summary>
    Offline,
}

/// <summary>
/// One page's own connection condition, with the supervisor's reason when it
/// gave one. It is a display fact only: it changes no command, no projection,
/// and no lifecycle state.
/// </summary>
/// <param name="Kind">The condition the page states.</param>
/// <param name="Reason">The supervisor's own reason for a stale stream, when it reported one.</param>
public readonly record struct PageConnectionState(PageConnectionKind Kind, string? Reason)
{
    /// <summary>No known interruption.</summary>
    public static PageConnectionState Connected { get; } = new(PageConnectionKind.Connected, null);

    /// <summary>The supervisor is not reachable.</summary>
    public static PageConnectionState Offline { get; } = new(PageConnectionKind.Offline, null);

    /// <summary>Whether the page may present its values as current.</summary>
    public bool IsCurrent => Kind == PageConnectionKind.Connected;

    /// <summary>
    /// A page's condition from the two facts a surface can observe: whether the
    /// connection is up, and whether the event stream it reads is withheld.
    /// Losing the connection outranks a withheld stream, because an offline page
    /// cannot recover either one by itself.
    /// </summary>
    /// <param name="connected">Whether the window holds a live supervisor connection.</param>
    /// <param name="stale">Whether the event projections are withheld pending a cutover.</param>
    /// <param name="staleReason">The reason the supervisor gave for the withheld stream.</param>
    /// <returns>The condition the page states.</returns>
    public static PageConnectionState ForSurface(bool connected, bool stale, string? staleReason)
    {
        if (!connected)
        {
            return Offline;
        }

        return stale ? Stale(staleReason) : Connected;
    }

    /// <summary>The stale condition, with the supervisor's reason when it gave one.</summary>
    /// <param name="reason">The supervisor's reason, or null.</param>
    /// <returns>The stale condition.</returns>
    public static PageConnectionState Stale(string? reason) => new(PageConnectionKind.Stale, reason);

    /// <summary>
    /// Whether two conditions say the same thing, so a page does not repaint an
    /// unchanged band on every poll.
    /// </summary>
    /// <param name="other">The condition to compare.</param>
    /// <returns>True when the kind and the reason agree.</returns>
    public bool Matches(PageConnectionState other) =>
        Kind == other.Kind && string.Equals(Reason, other.Reason, StringComparison.Ordinal);
}

/// <summary>
/// The wording a page uses for its own connection condition. It repeats the
/// shell's copy rather than inventing a second vocabulary: the offline title and
/// message are the continuity readout's <c>HOST_OFFLINE</c> text, and a stale
/// page shows the supervisor's own withheld-stream reason when it has one.
/// </summary>
public static class PageStateCopy
{
    /// <summary>The token a withheld projection is shown as.</summary>
    public const string StaleToken = "STALE";

    /// <summary>The continuity aggregate token for an unreachable supervisor.</summary>
    public const string OfflineToken = "HOST_OFFLINE";

    /// <summary>The title of a stale page.</summary>
    public const string StaleTitle = "Showing the last reported values";

    /// <summary>The message of a stale page when the supervisor gave no reason.</summary>
    public const string StaleMessage =
        "The event stream is being withheld, so the values on this page are the last ones the supervisor reported. "
        + "Nothing here is current until the stream catches up.";

    /// <summary>The title of an offline page; the shell's continuity readout uses the same words.</summary>
    public const string OfflineTitle = "Supervisor offline";

    /// <summary>The message of an offline page; it is the shell banner's own offline copy.</summary>
    public const string OfflineMessage =
        "The local supervisor is not reachable. If it restarted, reconnect to recover the durable state; "
        + "work is not reported as stopped.";

    /// <summary>
    /// The token, title, and message for one page condition.
    /// </summary>
    /// <param name="state">The condition the page states.</param>
    /// <param name="token">The canonical token shown beside the message.</param>
    /// <param name="title">The sentence-case title.</param>
    /// <param name="message">What the condition means and what the user can do.</param>
    /// <returns>True when the condition needs a band; false when nothing is interrupted.</returns>
    public static bool TryDescribe(PageConnectionState state, out string token, out string title, out string message)
    {
        switch (state.Kind)
        {
            case PageConnectionKind.Stale:
                token = StaleToken;
                title = StaleTitle;
                message = string.IsNullOrWhiteSpace(state.Reason)
                    ? StaleMessage
                    : state.Reason;
                return true;

            case PageConnectionKind.Offline:
                token = OfflineToken;
                title = OfflineTitle;
                message = OfflineMessage;
                return true;

            default:
                token = string.Empty;
                title = string.Empty;
                message = string.Empty;
                return false;
        }
    }
}

/// <summary>
/// A surface that states its own loading and connection condition, so the shell
/// can hand it the window's connection facts without knowing which page it is.
/// </summary>
public interface IPageConnectionState
{
    /// <summary>
    /// States this page's own connection condition.
    /// </summary>
    /// <param name="state">The condition to show.</param>
    void ApplyConnectionState(PageConnectionState state);
}
