using Nirman.App.Presentation;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// M109 frame-surface recovery fixtures: frozen frame, blank frame, sequence
/// gap, dropped-frame burst, SwapChainPanel degradation, and the named
/// WriteableBitmap fallback never let a degraded frame paint as current truth.
/// </summary>
public sealed class PreviewFrameSurfaceTests
{
    private static PreviewFrameObservation Frame(
        ulong sequence,
        string fingerprint = "pixels-a",
        ulong dropped = 0,
        bool isBlank = false,
        bool stampComplete = true) =>
        new(sequence, dropped, fingerprint, isBlank, stampComplete);

    [Fact]
    public void A_complete_frame_paints_and_recovers_the_surface()
    {
        var result = PreviewFrameSurfaceProjection.Apply(null, Frame(1));
        Assert.True(result.Painted);
        Assert.True(result.State.IsCurrent);
        Assert.Equal(1UL, result.State.LastAcceptedSequence);
        Assert.Equal("SWAPCHAIN_PANEL", result.State.TransportText);
    }

    [Fact]
    public void A_frozen_frame_is_detected_and_a_changed_frame_recovers()
    {
        var state = PreviewFrameSurfaceProjection.Apply(null, Frame(1)).State;
        state = PreviewFrameSurfaceProjection.Apply(state, Frame(2)).State;

        // Third identical frame crosses the freeze threshold and does not paint.
        var frozen = PreviewFrameSurfaceProjection.Apply(state, Frame(3));
        Assert.False(frozen.Painted);
        Assert.Equal(PreviewFrameSurfaceIssue.FrozenFrame, frozen.State.Issue);
        Assert.False(frozen.State.IsCurrent);
        Assert.Contains("frozen", frozen.State.IssueText, StringComparison.OrdinalIgnoreCase);

        // A changed frame recovers the surface and records the recovery.
        var recovered = PreviewFrameSurfaceProjection.Apply(frozen.State, Frame(4, "pixels-b"));
        Assert.True(recovered.Painted);
        Assert.True(recovered.Recovered);
        Assert.Equal(PreviewFrameSurfaceIssue.None, recovered.State.Issue);
        Assert.True(recovered.State.IsCurrent);
        Assert.Equal(1, recovered.State.IssueCount);
    }

    [Fact]
    public void A_blank_frame_is_never_painted_and_recovers_on_content()
    {
        var state = PreviewFrameSurfaceProjection.Apply(null, Frame(1)).State;
        var blank = PreviewFrameSurfaceProjection.Apply(state, Frame(2, isBlank: true));
        Assert.False(blank.Painted);
        Assert.Equal(PreviewFrameSurfaceIssue.BlankFrame, blank.State.Issue);
        Assert.Equal(1UL, blank.State.LastAcceptedSequence);
        Assert.False(blank.State.IsCurrent);

        var recovered = PreviewFrameSurfaceProjection.Apply(blank.State, Frame(3, "pixels-b"));
        Assert.True(recovered.Painted);
        Assert.True(recovered.Recovered);
        Assert.Equal(3UL, recovered.State.LastAcceptedSequence);
    }

    [Fact]
    public void A_sequence_gap_marks_the_surface_stale_and_does_not_paint()
    {
        var state = PreviewFrameSurfaceProjection.Apply(null, Frame(1)).State;
        var gap = PreviewFrameSurfaceProjection.Apply(state, Frame(4));
        Assert.False(gap.Painted);
        Assert.Equal(PreviewFrameSurfaceIssue.SequenceGap, gap.State.Issue);
        Assert.Equal(1UL, gap.State.LastAcceptedSequence);
        Assert.Contains("stale", gap.State.IssueText, StringComparison.OrdinalIgnoreCase);

        // A duplicate or late frame for an already accepted sequence neither
        // rewinds nor repaints.
        var late = PreviewFrameSurfaceProjection.Apply(gap.State, Frame(1, "pixels-old"));
        Assert.False(late.Painted);
        Assert.Equal(1UL, late.State.LastAcceptedSequence);
        Assert.Equal(PreviewFrameSurfaceIssue.SequenceGap, late.State.Issue);

        // The next contiguous frame after replay recovers.
        var recovered = PreviewFrameSurfaceProjection.Apply(gap.State, Frame(2));
        Assert.True(recovered.Painted);
        Assert.True(recovered.Recovered);
        Assert.Equal(2UL, recovered.State.LastAcceptedSequence);
    }

    [Fact]
    public void A_dropped_frame_burst_degrades_the_stream_and_clears_when_drops_stop()
    {
        var state = PreviewFrameSurfaceProjection.Apply(null, Frame(1, dropped: 1)).State;
        var burst = PreviewFrameSurfaceProjection.Apply(state, Frame(2, dropped: 9));
        Assert.False(burst.Painted);
        Assert.Equal(PreviewFrameSurfaceIssue.DroppedFrameBurst, burst.State.Issue);
        Assert.True(burst.State.IsDegraded);
        Assert.Equal(9UL, burst.State.LastDroppedFrameCount);

        var recovered = PreviewFrameSurfaceProjection.Apply(burst.State, Frame(3, "pixels-b", dropped: 10));
        Assert.True(recovered.Painted);
        Assert.True(recovered.Recovered);
        Assert.Equal(PreviewFrameSurfaceIssue.None, recovered.State.Issue);
    }

    [Fact]
    public void SwapChainPanel_degradation_falls_back_to_the_named_writeable_bitmap_and_recovers()
    {
        var state = PreviewFrameSurfaceProjection.Initial;
        state = PreviewFrameSurfaceProjection.ReportSwapChainFailure(state);
        state = PreviewFrameSurfaceProjection.ReportSwapChainFailure(state);
        Assert.Equal(PreviewRenderTransport.SwapChainPanel, state.Transport);
        Assert.False(state.IsDegraded);

        state = PreviewFrameSurfaceProjection.ReportSwapChainFailure(state);
        Assert.Equal(PreviewRenderTransport.WriteableBitmap, state.Transport);
        Assert.Equal("WRITEABLE_BITMAP", state.TransportText);
        Assert.True(state.IsDegraded);

        // The bitmap fallback still paints complete frames while it is named.
        var painted = PreviewFrameSurfaceProjection.Apply(state, Frame(1));
        Assert.True(painted.Painted);
        Assert.Equal("WRITEABLE_BITMAP", painted.State.TransportText);

        var recovered = PreviewFrameSurfaceProjection.ReportSwapChainAvailable(painted.State);
        Assert.Equal(PreviewRenderTransport.SwapChainPanel, recovered.Transport);
        Assert.Equal("SWAPCHAIN_PANEL", recovered.TransportText);
        Assert.False(recovered.IsDegraded);
    }

    [Fact]
    public void Deterministic_replay_of_the_same_observations_yields_identical_state()
    {
        PreviewFrameSurfaceState Run()
        {
            var state = PreviewFrameSurfaceProjection.Initial;
            state = PreviewFrameSurfaceProjection.Apply(state, Frame(1)).State;
            state = PreviewFrameSurfaceProjection.Apply(state, Frame(2, dropped: 2)).State;
            state = PreviewFrameSurfaceProjection.Apply(state, Frame(3, isBlank: true)).State;
            state = PreviewFrameSurfaceProjection.Apply(state, Frame(4)).State;
            state = PreviewFrameSurfaceProjection.Apply(state, Frame(4)).State;
            state = PreviewFrameSurfaceProjection.ReportSwapChainFailure(state);
            state = PreviewFrameSurfaceProjection.ReportSwapChainFailure(state);
            state = PreviewFrameSurfaceProjection.ReportSwapChainFailure(state);
            state = PreviewFrameSurfaceProjection.Apply(state, Frame(5, "pixels-b", dropped: 3)).State;
            state = PreviewFrameSurfaceProjection.Apply(state, Frame(6, "pixels-b", dropped: 20)).State;
            state = PreviewFrameSurfaceProjection.Apply(state, Frame(7, "pixels-c", dropped: 21)).State;
            return state;
        }

        var first = Run();
        var second = Run();
        Assert.Equal(first, second);
        // The swap-chain fallback stays named after the failure burst, and a
        // recovered current frame does not silently hide it.
        Assert.Equal(3, first.SwapChainFailures);
        Assert.Equal(PreviewRenderTransport.WriteableBitmap, first.Transport);
        Assert.True(first.IsCurrent);
        Assert.True(first.IsDegraded);
    }
}
