using System.Text.Json;

namespace Nirman.App.Presentation;

/// <summary>
/// The canonical background-continuity vocabulary of build spec §77.1 and the
/// schema of nirman-schemas.md §1.44. These tokens are the only continuity
/// states; this type adds none.
/// </summary>
public static class ContinuityStates
{
    /// <summary>All required dimensions are healthy and no interruption is recorded.</summary>
    public const string ActiveBackground = "ACTIVE_BACKGROUND";

    /// <summary>The presentation client is disconnected; background work is unaffected.</summary>
    public const string UiDisconnected = "UI_DISCONNECTED";

    /// <summary>The computer is suspended.</summary>
    public const string HostSuspended = "HOST_SUSPENDED";

    /// <summary>The supervisor or host is not reachable.</summary>
    public const string HostOffline = "HOST_OFFLINE";

    /// <summary>The Android emulator session is gone or reattaching.</summary>
    public const string EmulatorUnavailable = "EMULATOR_UNAVAILABLE";

    /// <summary>The AI provider is degraded or unavailable.</summary>
    public const string ProviderUnavailable = "PROVIDER_UNAVAILABLE";

    /// <summary>Work is being restored from durable state.</summary>
    public const string Recovering = "RECOVERING";

    /// <summary>An effect, lease, session, or response is unknown and is being reconciled.</summary>
    public const string Reconciling = "RECONCILING";

    /// <summary>A policy, credential, permission, or product decision is needed.</summary>
    public const string UserRequired = "USER_REQUIRED";

    /// <summary>Work stopped safely; the last checkpoint is preserved.</summary>
    public const string SafelyFailed = "SAFELY_FAILED";

    /// <summary>Only a derived mirror of an accepted completion decision.</summary>
    public const string Completed = "COMPLETED";

    /// <summary>
    /// The aggregate precedence of build spec §77.1, strongest first. A lower
    /// index is a stronger condition and can never be hidden by a weaker one.
    /// </summary>
    public static IReadOnlyList<string> Precedence { get; } =
    [
        SafelyFailed,
        UserRequired,
        Reconciling,
        Recovering,
        HostOffline,
        HostSuspended,
        EmulatorUnavailable,
        ProviderUnavailable,
        UiDisconnected,
        ActiveBackground,
        Completed,
    ];

    /// <summary>Whether a token is a registered continuity state.</summary>
    /// <param name="state">The token to check.</param>
    /// <returns>True when the token is registered.</returns>
    public static bool IsKnown(string? state) =>
        state is not null && Precedence.Contains(state, StringComparer.Ordinal);

    /// <summary>The precedence rank of a token; unknown tokens rank weakest.</summary>
    /// <param name="state">The token to rank.</param>
    /// <returns>The zero-based rank, or <see cref="int.MaxValue"/> when unknown.</returns>
    public static int Rank(string? state)
    {
        if (state is null)
        {
            return int.MaxValue;
        }

        for (var index = 0; index < Precedence.Count; index++)
        {
            if (string.Equals(Precedence[index], state, StringComparison.Ordinal))
            {
                return index;
            }
        }

        return int.MaxValue;
    }

    /// <summary>The stronger of two continuity states by the §77.1 precedence.</summary>
    /// <param name="first">One state.</param>
    /// <param name="second">The other state.</param>
    /// <returns>The state with the stronger rank; the first state on a tie.</returns>
    public static string Stronger(string? first, string? second)
    {
        var left = IsKnown(first) ? first! : ActiveBackground;
        var right = IsKnown(second) ? second! : ActiveBackground;
        return Rank(left) <= Rank(right) ? left : right;
    }
}

/// <summary>
/// The six orthogonal continuity dimensions of nirman-schemas.md §1.44, as
/// reported by the supervisor. A value of <see cref="Unreported"/> means the
/// record did not carry that dimension; it is never treated as healthy.
/// </summary>
/// <param name="UiConnectionState">CONNECTED or DISCONNECTED.</param>
/// <param name="HostState">ONLINE, SUSPENDED, OFFLINE, or RECOVERING.</param>
/// <param name="DeviceAvailabilityState">AVAILABLE, UNAVAILABLE, or REATTACHING.</param>
/// <param name="ProviderAvailabilityState">AVAILABLE, DEGRADED, UNAVAILABLE, or USER_REQUIRED.</param>
/// <param name="LeaseState">HELD, EXPIRED, FENCED, or REACQUIRING.</param>
/// <param name="ReconciliationState">NOT_REQUIRED, REQUIRED, IN_PROGRESS, RESOLVED, or BLOCKED.</param>
public sealed record ContinuityDimensions(
    string UiConnectionState,
    string HostState,
    string DeviceAvailabilityState,
    string ProviderAvailabilityState,
    string LeaseState,
    string ReconciliationState)
{
    /// <summary>The token used for a dimension the record did not report.</summary>
    public const string Unreported = "UNREPORTED";

    /// <summary>An empty dimension set: every dimension unreported.</summary>
    public static ContinuityDimensions Empty { get; } = new(
        Unreported, Unreported, Unreported, Unreported, Unreported, Unreported);

    /// <summary>
    /// A one-sentence summary of the dimensions: the interface is
    /// <c>X</c>; the host is <c>Y</c>; and so on, so every dimension is named in
    /// words without a punctuation chain standing in for prose.
    /// </summary>
    public string Summary =>
        $"The interface is {UiConnectionState}; the host is {HostState}; "
        + $"the Android emulator is {DeviceAvailabilityState}; the AI provider is {ProviderAvailabilityState}; "
        + $"the workspace lease is {LeaseState}; and reconciliation is {ReconciliationState}.";
}

/// <summary>
/// The presentation readout of a continuity record: the displayed aggregate,
/// its plain-language text, and what the user should understand about work.
/// It is derived from the supervisor's record and decides nothing.
/// </summary>
/// <param name="AggregateState">The displayed aggregate continuity state.</param>
/// <param name="ReportedAggregateState">The aggregate the supervisor's record carried, when it carried one.</param>
/// <param name="Headline">A short text label for the state.</param>
/// <param name="Detail">What the state means and what continues.</param>
/// <param name="Severity">How prominently to show it.</param>
/// <param name="IsWorkStopped">True only for <c>SAFELY_FAILED</c>; a disconnected UI is never stopped work.</param>
/// <param name="ShowsActiveProgress">True only for healthy or completed states.</param>
/// <param name="RequiresUserAction">True only for <c>USER_REQUIRED</c>.</param>
/// <param name="Dimensions">The dimensions the readout was computed from.</param>
/// <param name="UnrecognizedTokens">Tokens the record carried that this build does not know.</param>
public sealed record ContinuityReadout(
    string AggregateState,
    string? ReportedAggregateState,
    string Headline,
    string Detail,
    PresentationSeverity Severity,
    bool IsWorkStopped,
    bool ShowsActiveProgress,
    bool RequiresUserAction,
    ContinuityDimensions Dimensions,
    IReadOnlyList<string> UnrecognizedTokens)
{
    /// <summary>
    /// A text label that always accompanies the state, so the condition is
    /// never conveyed by color alone.
    /// </summary>
    public string TextLabel => $"{AggregateState}: {Headline}";
}

/// <summary>
/// Projects the supervisor's <c>BackgroundContinuityRecord</c> (build spec §77)
/// for display. The aggregate is recomputed from the dimensions and combined
/// with the reported aggregate by the fixed precedence, so the UI can never
/// show a weaker condition than the record's dimensions describe. The
/// projection cannot change continuity, clear an outage, or mark work complete.
/// </summary>
public static class ContinuityProjection
{
    /// <summary>
    /// Reads the dimensions and aggregate from a continuity record.
    /// </summary>
    /// <param name="record">The record object the supervisor projected.</param>
    /// <param name="completionAgrees">
    /// Whether the product lifecycle and an accepted completion decision agree.
    /// <c>COMPLETED</c> is displayed only when this is true.
    /// </param>
    /// <param name="readout">The display readout, when the record was an object.</param>
    /// <param name="error">Why the record could not be read, when it could not.</param>
    /// <returns>True when the record was an object and produced a readout.</returns>
    public static bool TryRead(
        JsonElement record,
        bool completionAgrees,
        out ContinuityReadout? readout,
        out string? error)
    {
        readout = null;
        error = null;
        if (record.ValueKind != JsonValueKind.Object)
        {
            error = $"The continuity record was a JSON {record.ValueKind}, not an object.";
            return false;
        }

        var unrecognized = new List<string>();
        var dimensions = ReadDimensions(record, unrecognized);
        var reported = ReadString(record, "aggregateState");
        if (reported is not null && !ContinuityStates.IsKnown(reported))
        {
            unrecognized.Add(reported);
            reported = null;
        }

        readout = Project(reported, dimensions, completionAgrees, unrecognized);
        return true;
    }

    /// <summary>
    /// Computes the displayed readout from a reported aggregate and the
    /// current dimensions.
    /// </summary>
    /// <param name="reportedAggregate">The aggregate the supervisor reported, when known.</param>
    /// <param name="dimensions">The current dimension values.</param>
    /// <param name="completionAgrees">Whether lifecycle and completion decision agree.</param>
    /// <param name="unrecognizedTokens">Tokens the caller could not recognize.</param>
    /// <returns>The display readout.</returns>
    public static ContinuityReadout Project(
        string? reportedAggregate,
        ContinuityDimensions dimensions,
        bool completionAgrees,
        IReadOnlyList<string>? unrecognizedTokens = null)
    {
        ArgumentNullException.ThrowIfNull(dimensions);
        var derived = DeriveFromDimensions(dimensions, out var derivationReason);
        var reported = ContinuityStates.IsKnown(reportedAggregate) ? reportedAggregate : null;

        // COMPLETED is the weakest token in the precedence and is only ever a
        // derived mirror of an accepted completion decision. Every other
        // reported state is combined with the dimension-derived state so a
        // stronger condition is never hidden.
        string aggregate;
        if (string.Equals(reported, ContinuityStates.Completed, StringComparison.Ordinal))
        {
            aggregate = !string.Equals(derived, ContinuityStates.ActiveBackground, StringComparison.Ordinal)
                ? derived
                : completionAgrees
                    ? ContinuityStates.Completed
                    : ContinuityStates.Recovering;
        }
        else
        {
            aggregate = ContinuityStates.Stronger(derived, reported);
        }

        var (headline, detail, severity) = Describe(aggregate, dimensions, derivationReason);
        return new ContinuityReadout(
            aggregate,
            reported,
            headline,
            detail,
            severity,
            IsWorkStopped: string.Equals(aggregate, ContinuityStates.SafelyFailed, StringComparison.Ordinal),
            ShowsActiveProgress: string.Equals(aggregate, ContinuityStates.ActiveBackground, StringComparison.Ordinal)
                || string.Equals(aggregate, ContinuityStates.Completed, StringComparison.Ordinal),
            RequiresUserAction: string.Equals(aggregate, ContinuityStates.UserRequired, StringComparison.Ordinal),
            dimensions,
            unrecognizedTokens ?? []);
    }

    /// <summary>
    /// The strongest continuity condition the dimensions imply. This mapping is
    /// a presentation inference over canonical tokens; it documents itself in
    /// the returned reason and never creates a state.
    /// </summary>
    private static string DeriveFromDimensions(ContinuityDimensions dimensions, out string? reason)
    {
        ArgumentNullException.ThrowIfNull(dimensions);
        var strongest = ContinuityStates.ActiveBackground;
        string? strongestReason = null;
        void Consider(string state, string why)
        {
            if (ContinuityStates.Rank(state) < ContinuityStates.Rank(strongest))
            {
                strongest = state;
                strongestReason = why;
            }
        }

        if (IsAny(dimensions.ReconciliationState, "REQUIRED", "IN_PROGRESS", "BLOCKED"))
        {
            Consider(ContinuityStates.Reconciling, "reconciliation is pending");
        }

        if (IsAny(dimensions.LeaseState, "EXPIRED", "FENCED"))
        {
            Consider(ContinuityStates.Reconciling, $"the workspace lease is {dimensions.LeaseState}");
        }
        else if (Is(dimensions.LeaseState, "REACQUIRING"))
        {
            Consider(ContinuityStates.Recovering, "the workspace lease is being reacquired");
        }

        switch (dimensions.HostState)
        {
            case "RECOVERING":
                Consider(ContinuityStates.Recovering, "the host is recovering");
                break;
            case "OFFLINE":
                Consider(ContinuityStates.HostOffline, "the host is offline");
                break;
            case "SUSPENDED":
                Consider(ContinuityStates.HostSuspended, "the host is suspended");
                break;
            default:
                break;
        }

        if (!Is(dimensions.DeviceAvailabilityState, "AVAILABLE") && dimensions.DeviceAvailabilityState != ContinuityDimensions.Unreported)
        {
            Consider(ContinuityStates.EmulatorUnavailable, $"the Android emulator is {dimensions.DeviceAvailabilityState}");
        }

        if (!Is(dimensions.ProviderAvailabilityState, "AVAILABLE") && dimensions.ProviderAvailabilityState != ContinuityDimensions.Unreported)
        {
            Consider(ContinuityStates.ProviderUnavailable, $"the AI provider is {dimensions.ProviderAvailabilityState}");
        }

        if (Is(dimensions.UiConnectionState, "DISCONNECTED"))
        {
            Consider(ContinuityStates.UiDisconnected, "the interface is disconnected");
        }

        // An unreported dimension is unknown, and an unknown outcome blocks a
        // healthy claim: show it as reconciling rather than assuming it is fine.
        if (dimensions.UiConnectionState == ContinuityDimensions.Unreported
            || dimensions.HostState == ContinuityDimensions.Unreported
            || dimensions.DeviceAvailabilityState == ContinuityDimensions.Unreported
            || dimensions.ProviderAvailabilityState == ContinuityDimensions.Unreported
            || dimensions.LeaseState == ContinuityDimensions.Unreported
            || dimensions.ReconciliationState == ContinuityDimensions.Unreported)
        {
            Consider(ContinuityStates.Reconciling, "some continuity dimensions were not reported");
        }

        reason = strongestReason;
        return strongest;
    }

    private static (string Headline, string Detail, PresentationSeverity Severity) Describe(
        string aggregate,
        ContinuityDimensions dimensions,
        string? reason) => aggregate switch
    {
        // Healthy and running is in-flight, never success: only the completion
        // authority's accepted result is a success condition.
        ContinuityStates.ActiveBackground => (
            "Working in the background",
            "The supervisor is reachable and no interruption is recorded.",
            PresentationSeverity.Information),
        ContinuityStates.UiDisconnected => (
            "Interface disconnected",
            "The window is not connected to the supervisor. Background work is not stopped; reconnect to see current state.",
            PresentationSeverity.Warning),
        ContinuityStates.HostSuspended => (
            "Computer suspended",
            "The host is suspended. Eligible work resumes after resume, once the host and its tools are revalidated.",
            PresentationSeverity.Warning),
        ContinuityStates.HostOffline => (
            "Supervisor offline",
            "The local supervisor is not reachable. If it restarted, reconnect to recover the durable state; work is not reported as stopped.",
            PresentationSeverity.Warning),
        ContinuityStates.EmulatorUnavailable => (
            "Android emulator unavailable",
            "Device-bound preview and evidence are invalid until a new emulator session exists. Other work may continue.",
            PresentationSeverity.Warning),
        ContinuityStates.ProviderUnavailable => (
            "AI provider unavailable",
            "Provider requests wait for availability. Nothing is marked successful without an observed response.",
            PresentationSeverity.Warning),
        ContinuityStates.Recovering => (
            "Recovering",
            "The runtime is restoring work from durable state.",
            PresentationSeverity.Warning),
        ContinuityStates.Reconciling => (
            "Reconciling",
            "An outcome is unknown and is being reconciled before any retry."
                + (reason is null ? string.Empty : $" ({reason})"),
            PresentationSeverity.Warning),
        ContinuityStates.UserRequired => (
            "Waiting for your decision",
            "A policy, credential, permission, or product decision is required. Independent work may continue.",
            PresentationSeverity.Warning),
        ContinuityStates.SafelyFailed => (
            "Stopped safely",
            "Work stopped safely; the last checkpoint and diagnostics are preserved.",
            PresentationSeverity.Error),
        ContinuityStates.Completed => (
            "Completed",
            "The completion authority accepted the result.",
            PresentationSeverity.Success),
        _ => (
            $"Unrecognized continuity state ({aggregate})",
            "The record carried a state this build does not know; it is shown as reconciling and never as success.",
            PresentationSeverity.Warning),
    };

    private static ContinuityDimensions ReadDimensions(JsonElement record, List<string> unrecognized)
    {
        if (!record.TryGetProperty("continuityDimensions", out var element)
            || element.ValueKind != JsonValueKind.Object)
        {
            return ContinuityDimensions.Empty;
        }

        return new ContinuityDimensions(
            ReadDimension(element, "uiConnectionState", unrecognized),
            ReadDimension(element, "hostState", unrecognized),
            ReadDimension(element, "deviceAvailabilityState", unrecognized),
            ReadDimension(element, "providerAvailabilityState", unrecognized),
            ReadDimension(element, "leaseState", unrecognized),
            ReadDimension(element, "reconciliationState", unrecognized));
    }

    private static string ReadDimension(JsonElement element, string name, List<string> unrecognized)
    {
        var token = ReadString(element, name);
        if (token is null)
        {
            return ContinuityDimensions.Unreported;
        }

        if (!KnownDimensionTokens.Contains(token, StringComparer.Ordinal))
        {
            unrecognized.Add(token);
            return ContinuityDimensions.Unreported;
        }

        return token;
    }

    private static readonly string[] KnownDimensionTokens =
    [
        "CONNECTED", "DISCONNECTED",
        "ONLINE", "SUSPENDED", "OFFLINE", "RECOVERING",
        "AVAILABLE", "UNAVAILABLE", "REATTACHING",
        "DEGRADED", "USER_REQUIRED",
        "HELD", "EXPIRED", "FENCED", "REACQUIRING",
        "NOT_REQUIRED", "REQUIRED", "IN_PROGRESS", "RESOLVED", "BLOCKED",
    ];

    private static bool Is(string value, string expected) =>
        string.Equals(value, expected, StringComparison.Ordinal);

    private static bool IsAny(string value, params string[] expected) =>
        expected.Contains(value, StringComparer.Ordinal);

    private static string? ReadString(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
        && element.TryGetProperty(name, out var value)
        && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;
}
