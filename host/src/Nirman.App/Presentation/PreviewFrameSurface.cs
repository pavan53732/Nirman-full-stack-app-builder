namespace Nirman.App.Presentation;

/// <summary>
/// A frame-surface health issue observed on the preview surface (build spec
/// §71.4, §71.5; technical architecture §75.3). A detected issue never lets a
/// frame be presented as fresh current truth.
/// </summary>
public enum PreviewFrameSurfaceIssue
{
    /// <summary>No issue: the frame was current and painted.</summary>
    None,

    /// <summary>The same frame content repeated past the freeze threshold.</summary>
    FrozenFrame,

    /// <summary>The frame carried no visible content.</summary>
    BlankFrame,

    /// <summary>The frame sequence skipped ahead of the last accepted frame.</summary>
    SequenceGap,

    /// <summary>The transport dropped a burst of frames since the previous frame.</summary>
    DroppedFrameBurst,
}

/// <summary>
/// The render path in use, named so a fallback is visible rather than silent
/// (build spec §71.4). <see cref="SwapChainPanel"/> is primary;
/// <see cref="WriteableBitmap"/> is the named fallback after repeated swap-chain
/// failures.
/// </summary>
public enum PreviewRenderTransport
{
    /// <summary>The primary swap chain surface.</summary>
    SwapChainPanel,

    /// <summary>The writeable-bitmap fallback surface.</summary>
    WriteableBitmap,
}

/// <summary>
/// One observed preview frame, as the surface receives it.
/// </summary>
/// <param name="Sequence">The frame sequence number.</param>
/// <param name="DroppedFrameCount">The cumulative dropped-frame count the transport reports.</param>
/// <param name="ContentFingerprint">A fingerprint of the frame's pixels.</param>
/// <param name="IsBlank">Whether the frame has no visible content.</param>
/// <param name="StampComplete">Whether the frame carries every required stamp field.</param>
public sealed record PreviewFrameObservation(
    ulong Sequence,
    ulong DroppedFrameCount,
    string? ContentFingerprint,
    bool IsBlank,
    bool StampComplete);

/// <summary>
/// The current health of the preview surface: what was last painted, which
/// issue is active, and which named render transport is in use.
/// </summary>
/// <param name="LastAcceptedSequence">The last sequence painted as current.</param>
/// <param name="LastObservedSequence">The last contiguous sequence the surface observed, accepted or refused for content.</param>
/// <param name="LastAcceptedFingerprint">The last fingerprint painted as current.</param>
/// <param name="RepeatedFingerprintCount">How many consecutive identical frames were seen.</param>
/// <param name="LastDroppedFrameCount">The last dropped-frame count observed.</param>
/// <param name="Issue">The active surface issue, or <see cref="PreviewFrameSurfaceIssue.None"/>.</param>
/// <param name="IssueCount">How many surface issues have been recorded.</param>
/// <param name="Transport">The named render transport in use.</param>
/// <param name="SwapChainFailures">Consecutive swap-chain failures.</param>
/// <param name="IssueText">A plain-language statement of the active issue, or "none".</param>
/// <param name="TransportText">The transport token, announced beside the preview.</param>
public sealed record PreviewFrameSurfaceState(
    ulong LastAcceptedSequence,
    ulong LastObservedSequence,
    string? LastAcceptedFingerprint,
    int RepeatedFingerprintCount,
    ulong LastDroppedFrameCount,
    PreviewFrameSurfaceIssue Issue,
    int IssueCount,
    PreviewRenderTransport Transport,
    int SwapChainFailures,
    string IssueText,
    string TransportText)
{
    /// <summary>Whether the surface is healthy and painting a current frame.</summary>
    public bool IsCurrent => Issue == PreviewFrameSurfaceIssue.None && LastAcceptedSequence > 0;

    /// <summary>Whether the surface is degraded (stale, frozen, blank, gapped, or on the fallback transport).</summary>
    public bool IsDegraded => Issue != PreviewFrameSurfaceIssue.None || Transport == PreviewRenderTransport.WriteableBitmap;
}

/// <summary>The result of applying one frame observation.</summary>
/// <param name="State">The resulting surface state.</param>
/// <param name="Painted">Whether the frame may be painted as current.</param>
/// <param name="Recovered">Whether this observation recovered a prior issue.</param>
public sealed record PreviewFrameApplyResult(
    PreviewFrameSurfaceState State,
    bool Painted,
    bool Recovered);

/// <summary>
/// Reduces preview frame observations into surface health (M109; build spec
/// §71.4–§71.5). A frozen, blank, gapped, or burst-dropped frame never paints
/// as fresh current truth, and a later valid frame recovers the surface with
/// the issue recorded rather than forgotten.
/// </summary>
public static class PreviewFrameSurfaceProjection
{
    /// <summary>Consecutive identical frames that classify a frame as frozen.</summary>
    public const int FrozenFrameThreshold = 2;

    /// <summary>Dropped-frame delta that classifies a burst.</summary>
    public const ulong DroppedFrameBurstThreshold = 5;

    /// <summary>Consecutive swap-chain failures that degrade to the bitmap fallback.</summary>
    public const int SwapChainFailureThreshold = 3;

    /// <summary>The token for the primary swap-chain transport.</summary>
    public const string SwapChainPanelToken = "SWAPCHAIN_PANEL";

    /// <summary>The token for the writeable-bitmap fallback transport.</summary>
    public const string WriteableBitmapToken = "WRITEABLE_BITMAP";

    /// <summary>The initial healthy surface state before any frame arrives.</summary>
    public static PreviewFrameSurfaceState Initial { get; } = new(
        0,
        0,
        null,
        0,
        0,
        PreviewFrameSurfaceIssue.None,
        0,
        PreviewRenderTransport.SwapChainPanel,
        0,
        "none",
        SwapChainPanelToken);

    /// <summary>Applies one frame observation to the surface state.</summary>
    /// <param name="state">The current state, or null for <see cref="Initial"/>.</param>
    /// <param name="observation">The observed frame.</param>
    /// <returns>The resulting state, whether the frame painted, and whether an issue recovered.</returns>
    public static PreviewFrameApplyResult Apply(PreviewFrameSurfaceState? state, PreviewFrameObservation observation)
    {
        ArgumentNullException.ThrowIfNull(observation);
        var current = state ?? Initial;

        // Duplicate or late delivery of an already-observed sequence never
        // rewinds or repaints the surface.
        if (observation.Sequence != 0 && observation.Sequence <= current.LastObservedSequence)
        {
            return new PreviewFrameApplyResult(current, Painted: false, Recovered: false);
        }

        var issue = PreviewFrameSurfaceIssue.None;
        if (!observation.StampComplete)
        {
            // An incomplete stamp is refused by the surface; it is not a
            // surface issue and never paints.
            return new PreviewFrameApplyResult(current with { Issue = current.Issue, IssueText = Describe(current.Issue) }, Painted: false, Recovered: false);
        }

        var droppedDelta = observation.DroppedFrameCount >= current.LastDroppedFrameCount
            ? observation.DroppedFrameCount - current.LastDroppedFrameCount
            : 0;
        if (observation.IsBlank)
        {
            issue = PreviewFrameSurfaceIssue.BlankFrame;
        }
        else if (observation.Sequence != 0
            && current.LastObservedSequence != 0
            && observation.Sequence != current.LastObservedSequence + 1)
        {
            issue = PreviewFrameSurfaceIssue.SequenceGap;
        }
        else if (droppedDelta >= DroppedFrameBurstThreshold)
        {
            issue = PreviewFrameSurfaceIssue.DroppedFrameBurst;
        }
        else
        {
            var repeated = string.Equals(
                current.LastAcceptedFingerprint,
                observation.ContentFingerprint,
                StringComparison.Ordinal)
                ? current.RepeatedFingerprintCount + 1
                : 1;
            if (observation.ContentFingerprint is not null && repeated > FrozenFrameThreshold)
            {
                issue = PreviewFrameSurfaceIssue.FrozenFrame;
            }
        }

        if (issue != PreviewFrameSurfaceIssue.None)
        {
            // A gap frame is not contiguous, so it never advances the observed
            // sequence: replay of the missing sequence must still recover. A
            // contiguous frame refused for content did advance the stream.
            var observedSequence = issue == PreviewFrameSurfaceIssue.SequenceGap
                ? current.LastObservedSequence
                : observation.Sequence == 0
                    ? current.LastObservedSequence
                    : observation.Sequence;
            return new PreviewFrameApplyResult(
                current with
                {
                    LastObservedSequence = observedSequence,
                    LastDroppedFrameCount = observation.DroppedFrameCount,
                    Issue = issue,
                    IssueCount = current.IssueCount + 1,
                    IssueText = Describe(issue),
                    TransportText = TransportToken(current.Transport),
                },
                Painted: false,
                Recovered: false);
        }

        var wasIssue = current.Issue != PreviewFrameSurfaceIssue.None;
        var nextRepeated = string.Equals(
            current.LastAcceptedFingerprint,
            observation.ContentFingerprint,
            StringComparison.Ordinal)
            ? current.RepeatedFingerprintCount + 1
            : 1;
        var next = current with
        {
            LastAcceptedSequence = observation.Sequence == 0
                ? current.LastAcceptedSequence
                : observation.Sequence,
            LastObservedSequence = observation.Sequence == 0
                ? current.LastObservedSequence
                : observation.Sequence,
            LastAcceptedFingerprint = observation.ContentFingerprint,
            RepeatedFingerprintCount = nextRepeated,
            LastDroppedFrameCount = observation.DroppedFrameCount,
            Issue = PreviewFrameSurfaceIssue.None,
            IssueText = Describe(PreviewFrameSurfaceIssue.None),
            TransportText = TransportToken(current.Transport),
        };
        return new PreviewFrameApplyResult(next, Painted: true, Recovered: wasIssue);
    }

    /// <summary>
    /// Reports that the swap-chain surface failed to render. Reaching the
    /// failure threshold degrades the surface to the named writeable-bitmap
    /// fallback; the fallback is never silent.
    /// </summary>
    /// <param name="state">The current state, or null for <see cref="Initial"/>.</param>
    /// <returns>The resulting state.</returns>
    public static PreviewFrameSurfaceState ReportSwapChainFailure(PreviewFrameSurfaceState? state)
    {
        var current = state ?? Initial;
        var failures = current.SwapChainFailures + 1;
        var transport = failures >= SwapChainFailureThreshold
            ? PreviewRenderTransport.WriteableBitmap
            : current.Transport;
        return current with
        {
            SwapChainFailures = failures,
            Transport = transport,
            TransportText = TransportToken(transport),
        };
    }

    /// <summary>
    /// Reports that the swap-chain surface rendered again, returning from the
    /// fallback to the primary transport.
    /// </summary>
    /// <param name="state">The current state, or null for <see cref="Initial"/>.</param>
    /// <returns>The resulting state.</returns>
    public static PreviewFrameSurfaceState ReportSwapChainAvailable(PreviewFrameSurfaceState? state)
    {
        var current = state ?? Initial;
        return current with
        {
            SwapChainFailures = 0,
            Transport = PreviewRenderTransport.SwapChainPanel,
            TransportText = SwapChainPanelToken,
        };
    }

    /// <summary>The canonical transport token.</summary>
    /// <param name="transport">The transport in use.</param>
    /// <returns>The token.</returns>
    public static string TransportToken(PreviewRenderTransport transport) =>
        transport == PreviewRenderTransport.SwapChainPanel
            ? SwapChainPanelToken
            : WriteableBitmapToken;

    /// <summary>The plain-language text of a surface issue.</summary>
    /// <param name="issue">The issue.</param>
    /// <returns>The text, or "none".</returns>
    public static string Describe(PreviewFrameSurfaceIssue issue) => issue switch
    {
        PreviewFrameSurfaceIssue.None => "none",
        PreviewFrameSurfaceIssue.FrozenFrame => "The preview frame is frozen: the same frame repeated; it is not shown as a fresh frame.",
        PreviewFrameSurfaceIssue.BlankFrame => "The preview frame is blank; a blank frame is never painted as the live preview.",
        PreviewFrameSurfaceIssue.SequenceGap => "A preview frame sequence gap was detected; the surface is stale until replay fills the gap.",
        PreviewFrameSurfaceIssue.DroppedFrameBurst => "The preview transport dropped a burst of frames; the stream is degraded.",
        _ => "Unrecognized preview surface issue; the surface is never treated as current.",
    };
}
