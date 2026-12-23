namespace Nirman.App.Presentation;

/// <summary>
/// The preview truth labels of build spec §71 and AGENTS.md §9. They state how
/// much is known about a preview; they are not lifecycle states and grant no
/// promotion.
/// </summary>
public static class PreviewTruthLabels
{
    /// <summary>A model or heuristic projection, not validated by the engine.</summary>
    public const string Predicted = "PREDICTED";

    /// <summary>Produced by simulation or dry run; nothing was executed.</summary>
    public const string Simulated = "SIMULATED";

    /// <summary>A preview was requested; no observation exists yet.</summary>
    public const string Requested = "REQUESTED";

    /// <summary>The running application was observed.</summary>
    public const string Observed = "OBSERVED";

    /// <summary>Observed and validated against the acceptance evidence.</summary>
    public const string Verified = "VERIFIED";

    /// <summary>Previously current, but a dependency changed.</summary>
    public const string Stale = "STALE";

    /// <summary>No longer valid; a new preview is required.</summary>
    public const string Invalidated = "INVALIDATED";

    /// <summary>Every label this build renders, strongest evidence first for current states.</summary>
    public static IReadOnlyList<string> All { get; } =
        [Verified, Observed, Requested, Simulated, Predicted, Stale, Invalidated];
}

/// <summary>
/// The closed <c>previewAuthorityState</c> set of nirman-schemas.md §2
/// (<c>PreviewSnapshot</c>). It is the preview's lifecycle position as the
/// supervisor reports it, and it is a different axis from
/// <see cref="PreviewTruthLabels"/>: the truth label says how much is known, the
/// authority state says where the preview is. These ten values are the only
/// ones the schema defines.
/// </summary>
public static class PreviewAuthorityStates
{
    /// <summary>A preview was requested and nothing has started.</summary>
    public const string Requested = "REQUESTED";

    /// <summary>The preview build is running.</summary>
    public const string Building = "BUILDING";

    /// <summary>The built artifact is being installed on the emulator.</summary>
    public const string Installing = "INSTALLING";

    /// <summary>The application is being launched.</summary>
    public const string Launching = "LAUNCHING";

    /// <summary>The runtime is being observed.</summary>
    public const string Observing = "OBSERVING";

    /// <summary>The running application is connected to the preview surface.</summary>
    public const string Connected = "CONNECTED";

    /// <summary>A dependency changed; the preview is no longer current.</summary>
    public const string Stale = "STALE";

    /// <summary>The preview is no longer valid and must be replaced.</summary>
    public const string Invalidated = "INVALIDATED";

    /// <summary>The runtime was lost after it had been connected.</summary>
    public const string Lost = "LOST";

    /// <summary>The preview cannot proceed; a blocker is recorded.</summary>
    public const string Blocked = "BLOCKED";

    /// <summary>The ten schema values, in the order nirman-schemas.md §2 lists them.</summary>
    public static IReadOnlyList<string> All { get; } =
        [Requested, Building, Installing, Launching, Observing, Connected, Stale, Invalidated, Lost, Blocked];

    /// <summary>Whether a token is a <c>previewAuthorityState</c> value.</summary>
    /// <param name="token">The token to check.</param>
    /// <returns>True when the token is one of the ten values.</returns>
    public static bool IsKnown(string? token) =>
        token is not null && All.Contains(token, StringComparer.Ordinal);
}

/// <summary>
/// The displayed position of one preview. It is rendered beside the transport
/// line so a viewer can tell a live, connected preview from a build in flight, a
/// stale frame set, or a lost runtime at a glance and in words.
/// </summary>
/// <param name="Token">The <c>previewAuthorityState</c> value.</param>
/// <param name="DisplayName">A sentence-case name for the state.</param>
/// <param name="Meaning">What the state means for the frame the viewer sees.</param>
/// <param name="Severity">How prominently to show it.</param>
/// <param name="IsLive">Whether frames may be presented as the current truth.</param>
/// <param name="IsStopped">Whether the preview cannot present frames.</param>
public sealed record PreviewAuthorityState(
    string Token,
    string DisplayName,
    string Meaning,
    PresentationSeverity Severity,
    bool IsLive,
    bool IsStopped)
{
    /// <summary>A label that always accompanies the state, so it is never conveyed by color alone.</summary>
    public string TextLabel => $"{DisplayName} ({Token})";
}

/// <summary>
/// Projects the closed <c>previewAuthorityState</c> set for display. An
/// unrecognized token is shown as unknown and never as live.
/// </summary>
public static class PreviewAuthorityProjection
{
    /// <summary>Projects one <c>previewAuthorityState</c> token.</summary>
    /// <param name="token">The token the supervisor reported.</param>
    /// <returns>The display record.</returns>
    public static PreviewAuthorityState Project(string? token)
    {
        var state = token ?? string.Empty;
        return state switch
        {
            PreviewAuthorityStates.Requested => new(state, "Requested",
                "A preview was requested and nothing has started yet.", PresentationSeverity.Information,
                IsLive: false, IsStopped: false),
            PreviewAuthorityStates.Building => new(state, "Building",
                "The preview build is running; no frame exists yet.", PresentationSeverity.Information,
                IsLive: false, IsStopped: false),
            PreviewAuthorityStates.Installing => new(state, "Installing",
                "The built artifact is being installed on the Android emulator.", PresentationSeverity.Information,
                IsLive: false, IsStopped: false),
            PreviewAuthorityStates.Launching => new(state, "Launching",
                "The application is being launched on the emulator.", PresentationSeverity.Information,
                IsLive: false, IsStopped: false),
            PreviewAuthorityStates.Observing => new(state, "Observing",
                "The runtime is being observed; frames are not yet accepted as current.", PresentationSeverity.Information,
                IsLive: false, IsStopped: false),
            PreviewAuthorityStates.Connected => new(state, "Connected",
                "The running application is connected to the preview surface.", PresentationSeverity.Information,
                IsLive: true, IsStopped: false),
            PreviewAuthorityStates.Stale => new(state, "Stale",
                "A dependency changed, so the presented frames are no longer current.", PresentationSeverity.Warning,
                IsLive: false, IsStopped: false),
            PreviewAuthorityStates.Invalidated => new(state, "Invalidated",
                "The preview is no longer valid and must be replaced by a new revision.", PresentationSeverity.Warning,
                IsLive: false, IsStopped: false),
            PreviewAuthorityStates.Lost => new(state, "Lost",
                "The runtime was lost after it had been connected; reconnect to observe it again.", PresentationSeverity.Warning,
                IsLive: false, IsStopped: true),
            PreviewAuthorityStates.Blocked => new(state, "Blocked",
                "The preview cannot proceed; the recorded blocker must be resolved first.", PresentationSeverity.Error,
                IsLive: false, IsStopped: true),
            _ => new(
                state,
                state.Length == 0 ? "Unknown preview state" : $"Unrecognized preview state ({state})",
                "The supervisor reported a preview state this build does not know; it is never shown as live.",
                PresentationSeverity.Warning,
                IsLive: false,
                IsStopped: true),
        };
    }

    /// <summary>
    /// The one-line transport-and-authority caption a preview pane shows: the
    /// authority state in words followed by the surface and frame transport the
    /// pane is using.
    /// </summary>
    /// <param name="token">The <c>previewAuthorityState</c> value.</param>
    /// <param name="presentationSurface">The surface the pane presents through.</param>
    /// <param name="frameTransport">The frame path the pane reads.</param>
    /// <returns>The caption.</returns>
    public static string Caption(string? token, string? presentationSurface, string? frameTransport)
    {
        var state = Project(token);
        var surface = string.IsNullOrWhiteSpace(presentationSurface) ? "no surface reported" : presentationSurface;
        var transport = string.IsNullOrWhiteSpace(frameTransport) ? "no frame transport reported" : frameTransport;
        return $"{state.DisplayName}: {state.Meaning} Surface {surface}; frames {transport}.";
    }
}

/// <summary>One revisioned preview truth update from the supervisor.</summary>
/// <param name="PreviewId">The preview identity the update belongs to.</param>
/// <param name="Revision">The preview revision the update describes.</param>
/// <param name="Label">One of the §71 truth labels.</param>
/// <param name="Detail">A safe explanation shown beside the label.</param>
/// <param name="EventSequence">The durable event sequence, used only for stable ordering.</param>
public sealed record PreviewTruthUpdate(
    string PreviewId,
    ulong Revision,
    string Label,
    string Detail,
    ulong EventSequence);

/// <summary>A preview's current displayed truth, or an explicit absence.</summary>
/// <param name="PreviewId">The preview identity.</param>
/// <param name="Revision">The accepted revision.</param>
/// <param name="Label">The accepted truth label.</param>
/// <param name="Detail">The safe explanation.</param>
/// <param name="EventSequence">The accepted event sequence.</param>
public sealed record PreviewTruthState(
    string PreviewId,
    ulong Revision,
    string Label,
    string Detail,
    ulong EventSequence)
{
    /// <summary>Whether the label is a current, evidence-backed truth.</summary>
    public bool CanShowAsCurrent =>
        string.Equals(Label, PreviewTruthLabels.Observed, StringComparison.Ordinal)
        || string.Equals(Label, PreviewTruthLabels.Verified, StringComparison.Ordinal);

    /// <summary>Whether the label disqualifies the preview.</summary>
    public bool IsInvalidated =>
        string.Equals(Label, PreviewTruthLabels.Stale, StringComparison.Ordinal)
        || string.Equals(Label, PreviewTruthLabels.Invalidated, StringComparison.Ordinal);

    /// <summary>The plain-language meaning of the label.</summary>
    public string Meaning => PreviewTruthProjection.Describe(Label);

    /// <summary>A label that always accompanies the state, so it is never conveyed by color alone.</summary>
    public string TextLabel => $"{Label}: {Meaning}";
}

/// <summary>The outcome of applying a preview truth update.</summary>
public enum PreviewTruthApplyOutcome
{
    /// <summary>The update became the current truth.</summary>
    Applied,

    /// <summary>The update was older than the current truth and was ignored.</summary>
    IgnoredStale,

    /// <summary>The update repeated the current truth exactly.</summary>
    Duplicate,

    /// <summary>The update conflicted with the current truth at the same revision and was quarantined.</summary>
    Quarantined,
}

/// <summary>
/// Reduces revisioned preview truth updates for display. Events are applied by
/// durable revision and identity, never by arrival time; an older or
/// conflicting update cannot overwrite a newer truth, and an unrecognized
/// label is never shown as verified.
/// </summary>
public static class PreviewTruthProjection
{
    /// <summary>
    /// Applies one update to the current state.
    /// </summary>
    /// <param name="current">The current state, or null before the first update.</param>
    /// <param name="update">The incoming update.</param>
    /// <param name="next">The resulting state (the current state for ignored, duplicate, or quarantined updates).</param>
    /// <returns>The outcome of the update.</returns>
    public static PreviewTruthApplyOutcome Apply(
        PreviewTruthState? current,
        PreviewTruthUpdate update,
        out PreviewTruthState? next)
    {
        ArgumentNullException.ThrowIfNull(update);
        if (current is null)
        {
            next = new PreviewTruthState(
                update.PreviewId, update.Revision, update.Label, update.Detail, update.EventSequence);
            return PreviewTruthApplyOutcome.Applied;
        }

        if (!string.Equals(current.PreviewId, update.PreviewId, StringComparison.Ordinal))
        {
            // Different preview identities never overwrite each other.
            next = current;
            return PreviewTruthApplyOutcome.Quarantined;
        }

        if (update.Revision < current.Revision)
        {
            next = current;
            return PreviewTruthApplyOutcome.IgnoredStale;
        }

        if (update.Revision == current.Revision)
        {
            var same = string.Equals(current.Label, update.Label, StringComparison.Ordinal)
                && string.Equals(current.Detail, update.Detail, StringComparison.Ordinal);
            next = current;
            return same ? PreviewTruthApplyOutcome.Duplicate : PreviewTruthApplyOutcome.Quarantined;
        }

        next = new PreviewTruthState(
            update.PreviewId, update.Revision, update.Label, update.Detail, update.EventSequence);
        return PreviewTruthApplyOutcome.Applied;
    }

    /// <summary>The plain-language meaning of a truth label.</summary>
    /// <param name="label">A §71 label.</param>
    /// <returns>The meaning, or an explicit unrecognized statement.</returns>
    public static string Describe(string? label) => label switch
    {
        PreviewTruthLabels.Predicted => "Model or heuristic projection; not validated by the execution engine.",
        PreviewTruthLabels.Simulated => "Produced by simulation or dry run; nothing was executed.",
        PreviewTruthLabels.Requested => "A preview was requested; no observation exists yet.",
        PreviewTruthLabels.Observed => "The running application was observed.",
        PreviewTruthLabels.Verified => "Observed and validated against the acceptance evidence.",
        PreviewTruthLabels.Stale => "Previously current, but a dependency changed; treat it as not current.",
        PreviewTruthLabels.Invalidated => "No longer valid; a new preview is required.",
        _ => $"Unrecognized preview truth label ({label ?? "none"}); it is never treated as verified.",
    };
}
