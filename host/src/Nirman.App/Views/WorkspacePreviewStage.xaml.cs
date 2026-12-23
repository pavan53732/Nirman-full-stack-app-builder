using System.Globalization;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Nirman.App.Helpers;
using Windows.System;

namespace Nirman.App.Views;

/// <summary>How the current frame is compared with the reference frame.</summary>
public enum PreviewComparisonMode
{
    /// <summary>Only the current frame is shown.</summary>
    Off,

    /// <summary>The reference frame is revealed left of a draggable curtain.</summary>
    CurtainWipe,

    /// <summary>The reference frame is composited over the current frame.</summary>
    OnionSkin,

    /// <summary>Current and reference frames sit side by side.</summary>
    SideBySide,
}

/// <summary>
/// The ten fields of a frame stamp this stage requires before it paints
/// anything (technical architecture §10.7). A frame whose stamp is incomplete
/// is refused: a partial or predicted frame is never painted.
/// </summary>
/// <param name="FrameSequence">The producer's frame sequence; zero means no frame.</param>
/// <param name="CapturedAt">When the frame was captured.</param>
/// <param name="DeviceId">The device the frame came from.</param>
/// <param name="EmulatorSessionId">The emulator session the frame belongs to.</param>
/// <param name="PreviewRevisionId">The preview revision the frame renders.</param>
/// <param name="ProjectRevisionId">The project revision the frame was built from.</param>
/// <param name="ArtifactFingerprint">The artifact the frame's application came from.</param>
/// <param name="Width">The frame width in pixels.</param>
/// <param name="Height">The frame height in pixels.</param>
/// <param name="PixelBufferGeneration">The pixel buffer generation; zero means a stale buffer.</param>
public sealed record WorkspaceFrameStamp(
    ulong FrameSequence,
    DateTimeOffset CapturedAt,
    string DeviceId,
    string EmulatorSessionId,
    string PreviewRevisionId,
    string ProjectRevisionId,
    string ArtifactFingerprint,
    int Width,
    int Height,
    ulong PixelBufferGeneration)
{
    /// <summary>The stamp fields that are missing, in reading order; empty when the frame may be painted.</summary>
    public IReadOnlyList<string> MissingFields
    {
        get
        {
            var missing = new List<string>();
            if (FrameSequence == 0)
            {
                missing.Add("frame sequence");
            }

            if (CapturedAt == default)
            {
                missing.Add("capture time");
            }

            if (string.IsNullOrWhiteSpace(DeviceId))
            {
                missing.Add("device");
            }

            if (string.IsNullOrWhiteSpace(EmulatorSessionId))
            {
                missing.Add("emulator session");
            }

            if (string.IsNullOrWhiteSpace(PreviewRevisionId))
            {
                missing.Add("preview revision");
            }

            if (string.IsNullOrWhiteSpace(ProjectRevisionId))
            {
                missing.Add("project revision");
            }

            if (string.IsNullOrWhiteSpace(ArtifactFingerprint))
            {
                missing.Add("artifact fingerprint");
            }

            if (Width <= 0 || Height <= 0)
            {
                missing.Add("frame size");
            }

            if (PixelBufferGeneration == 0)
            {
                missing.Add("pixel buffer generation");
            }

            return missing;
        }
    }

    /// <summary>Whether the frame carries every required stamp field.</summary>
    public bool IsComplete => MissingFields.Count == 0;
}

/// <summary>
/// The live preview stage. It paints a frame only when the frame stamp is
/// complete, states its transport honestly, and offers the three comparison
/// modes. It holds no preview truth of its own: the page supplies the truth
/// label the supervisor committed.
/// </summary>
public sealed partial class WorkspacePreviewStage : UserControl
{
    private const double CurtainWidth = 24;
    private const int MaxPatternEdge = 2048;

    private double _clipRatio = 0.5;
    private double _dragTotal;
    private string _noticeTitle = "No preview frame";
    private string _noticeDetail =
        "No frame has been observed. A screenshot or a simulated screen is never shown as the live preview.";
    private Brush? _currentFrameBrush;
    private Brush? _referenceFrameBrush;

    /// <summary>Creates the stage in its no-frame state.</summary>
    public WorkspacePreviewStage()
    {
        InitializeComponent();
        Loaded += OnLoaded;
        ActualThemeChanged += OnActualThemeChanged;
        UpdateClipVisuals();
    }

    /// <summary>The comparison mode; it never changes what the truth label says.</summary>
    public PreviewComparisonMode ComparisonMode { get; private set; } = PreviewComparisonMode.Off;

    /// <summary>
    /// Announces the transport in use. The fallback is visible and named: it is
    /// never silently substituted for the swap chain.
    /// </summary>
    /// <param name="swapChainAttached">Whether a swap chain is attached to the primary surface.</param>
    /// <param name="reason">Why the swap chain is unavailable, when it is.</param>
    public void SetTransport(bool swapChainAttached, string? reason)
    {
        PrimarySurface.Visibility = swapChainAttached ? Visibility.Visible : Visibility.Collapsed;
        Body = swapChainAttached
            ? "The preview is painted through the swap chain panel."
            : "The swap chain panel is unavailable. The stage falls back to a writeable bitmap surface";
        if (!swapChainAttached && !string.IsNullOrWhiteSpace(reason))
        {
            Body += $": {reason}";
        }

        AutomationProperties.SetHelpText(
            this,
            swapChainAttached
                ? "Preview transport: SWAPCHAIN_PANEL."
                : "Preview transport: WRITEABLE_BITMAP fallback. " + reason);
        RefreshNotice();
    }

    /// <summary>The sentence describing the active transport.</summary>
    public string Body { get; private set; } = "The stage has not received a frame.";

    /// <summary>
    /// Shows the preview truth the supervisor committed, with its revision.
    /// </summary>
    /// <param name="token">The §71 truth token, or null when no truth is projected.</param>
    /// <param name="meaning">The plain-language meaning of the token.</param>
    /// <param name="revision">The preview revision, when one is known.</param>
    /// <param name="connectionState">The stream's connection state, in words.</param>
    public void SetTruth(string? token, string meaning, ulong? revision, string connectionState)
    {
        var label = token is null ? "No preview truth is projected" : $"{token}: {meaning}";
        var revisionText = revision is { } value
            ? $" Preview revision {value.ToString(CultureInfo.InvariantCulture)}."
            : " No preview revision is reported.";
        AutomationProperties.SetName(
            this,
            $"Android preview stage. {label}.{revisionText} Preview connection {connectionState}.");
        AutomationProperties.SetHelpText(
            this,
            $"Preview connection {connectionState}. {label}.{revisionText}");
        TruthBannerText.Text = token is null
            ? "NO PREVIEW TRUTH"
            : revision is { } known
                ? $"{token}  rev {known.ToString(CultureInfo.InvariantCulture)}"
                : token;
        TruthBanner.Visibility = Visibility.Visible;
    }

    /// <summary>
    /// Sets the text the stage shows when it has nothing to paint, so the
    /// absence is always stated in words.
    /// </summary>
    /// <param name="title">The headline.</param>
    /// <param name="detail">The explanation.</param>
    public void SetNotice(string title, string detail)
    {
        _noticeTitle = title;
        _noticeDetail = detail;
        RefreshNotice();
    }

    /// <summary>
    /// Paints one frame, but only when its stamp is complete.
    /// </summary>
    /// <param name="frame">The frame bitmap the supervisor produced.</param>
    /// <param name="stamp">The frame's stamp.</param>
    /// <param name="rejection">Why the frame was refused, when it was.</param>
    /// <returns>True when the frame was painted.</returns>
    public bool ApplyFrame(WriteableBitmap? frame, WorkspaceFrameStamp stamp, out string? rejection)
    {
        ArgumentNullException.ThrowIfNull(stamp);
        rejection = null;
        if (frame is null)
        {
            rejection = "No frame bitmap was supplied.";
            return false;
        }

        if (!stamp.IsComplete)
        {
            rejection = "The frame stamp is incomplete ("
                + string.Join(", ", stamp.MissingFields)
                + "); it is not painted.";
            return false;
        }

        _currentFrameBrush = new ImageBrush { ImageSource = frame, Stretch = Stretch.Uniform };
        CurrentFrameLayer.Background = _currentFrameBrush;
        SurfaceNotice.Visibility = Visibility.Collapsed;
        CameraDot.Visibility = Visibility.Visible;
        UpdateClipVisuals();
        return true;
    }

    /// <summary>Paints the reference frame used by the comparison modes.</summary>
    /// <param name="frame">The reference bitmap, or null to clear it.</param>
    public void ApplyReferenceFrame(WriteableBitmap? frame)
    {
        _referenceFrameBrush = frame is null ? null : new ImageBrush { ImageSource = frame, Stretch = Stretch.Uniform };
        ReferenceFrameLayer.Background = _referenceFrameBrush;
        UpdateComparisonVisuals();
    }

    /// <summary>
    /// Selects a comparison mode. A mode that needs a reference frame says so
    /// instead of showing an invented comparison.
    /// </summary>
    /// <param name="mode">The selected mode.</param>
    public void SetComparisonMode(PreviewComparisonMode mode)
    {
        ComparisonMode = mode;
        UpdateComparisonVisuals();
    }

    private void OnLoaded(object sender, RoutedEventArgs args)
    {
        ResizeDevice();
        RebuildDraftingPattern();
        UpdateComparisonVisuals();
    }

    private void OnActualThemeChanged(FrameworkElement sender, object args) => RebuildDraftingPattern();

    private void OnStageSizeChanged(object sender, SizeChangedEventArgs args)
    {
        ResizeDevice();
        RebuildDraftingPattern();
        UpdateClipVisuals();
    }

    /// <summary>
    /// Sizes the bezel to the available stage height while keeping the 1:2
    /// phone proportion, so the frame never distorts and never exceeds the pane.
    /// </summary>
    private void ResizeDevice()
    {
        if (StageHost.ActualWidth <= 0 || StageHost.ActualHeight <= 0)
        {
            return;
        }

        var availableHeight = Math.Max(160, StageHost.ActualHeight - 32);
        var availableWidth = Math.Max(120, StageHost.ActualWidth - 32);
        var height = Math.Min(availableHeight, availableWidth * 2);
        var width = height / 2;
        DeviceFrame.Width = Math.Floor(width);
        DeviceFrame.Height = Math.Floor(height);
    }

    private void UpdateComparisonVisuals()
    {
        var hasReference = _referenceFrameBrush is not null;
        switch (ComparisonMode)
        {
            case PreviewComparisonMode.Off:
                ReferenceFrameLayer.Opacity = 0;
                ReferenceFrameLayer.Visibility = Visibility.Collapsed;
                CurtainHandle.Visibility = Visibility.Collapsed;
                ResetClips();
                break;

            case PreviewComparisonMode.OnionSkin:
                ReferenceFrameLayer.Visibility = hasReference ? Visibility.Visible : Visibility.Collapsed;
                ReferenceFrameLayer.Opacity = hasReference ? 0.45 : 0;
                CurtainHandle.Visibility = Visibility.Collapsed;
                ResetClips();
                break;

            case PreviewComparisonMode.CurtainWipe:
            case PreviewComparisonMode.SideBySide:
                ReferenceFrameLayer.Visibility = hasReference ? Visibility.Visible : Visibility.Collapsed;
                ReferenceFrameLayer.Opacity = hasReference ? 1 : 0;
                CurtainHandle.Visibility = hasReference && ComparisonMode == PreviewComparisonMode.CurtainWipe
                    ? Visibility.Visible
                    : Visibility.Collapsed;
                UpdateClipVisuals();
                break;

            default:
                break;
        }

        if (!hasReference)
        {
            SetNotice(
                "No reference frame for this comparison",
                "A comparison needs an earlier observed frame. None is projected for this preview, so the stage shows the current frame only.");
        }
        else if (ComparisonMode != PreviewComparisonMode.Off)
        {
            SetNotice(_noticeTitle, _noticeDetail);
        }
    }

    /// <summary>
    /// Applies the curtain clip and handle offset without triggering layout:
    /// the handle moves by a transform and the layers are clipped by geometry.
    /// </summary>
    private void UpdateClipVisuals()
    {
        var width = ScreenHost.ActualWidth;
        var height = ScreenHost.ActualHeight;
        if (width <= 0 || height <= 0)
        {
            return;
        }

        switch (ComparisonMode)
        {
            case PreviewComparisonMode.CurtainWipe:
                var cut = _clipRatio * width;
                ReferenceClip.Rect = new Windows.Foundation.Rect(0, 0, cut, height);
                CurtainTransform.X = Math.Clamp(cut - (CurtainWidth / 2), 0, Math.Max(0, width - CurtainWidth));
                break;

            case PreviewComparisonMode.SideBySide:
                CurrentClip.Rect = new Windows.Foundation.Rect(0, 0, Math.Max(0, (width / 2) - 1), height);
                ReferenceClip.Rect = new Windows.Foundation.Rect(width / 2, 0, Math.Max(0, width / 2), height);
                break;

            default:
                ResetClips();
                break;
        }
    }

    private void ResetClips()
    {
        var width = ScreenHost.ActualWidth;
        var height = ScreenHost.ActualHeight;
        CurrentClip.Rect = new Windows.Foundation.Rect(0, 0, Math.Max(0, width), Math.Max(0, height));
        ReferenceClip.Rect = new Windows.Foundation.Rect(0, 0, Math.Max(0, width), Math.Max(0, height));
    }

    private void OnCurtainDragStarted(object sender, DragStartedEventArgs args)
    {
        _dragTotal = 0;
        SetClipFromRatio(_clipRatio);
    }

    private void OnCurtainDragDelta(object sender, DragDeltaEventArgs args)
    {
        if (ScreenHost.ActualWidth <= 0)
        {
            return;
        }

        _dragTotal += args.HorizontalChange;
        SetClipFromRatio((_clipRatio * ScreenHost.ActualWidth + _dragTotal) / ScreenHost.ActualWidth);
        _dragTotal = 0;
    }

    private void OnCurtainDragCompleted(object sender, DragCompletedEventArgs args) => _dragTotal = 0;

    /// <summary>
    /// Keyboard control of the curtain (build spec §13.1): five percent per
    /// arrow press, one percent with Shift, and Home or End for the edges.
    /// </summary>
    private void OnCurtainKeyDown(object sender, KeyRoutedEventArgs args)
    {
        if (ComparisonMode != PreviewComparisonMode.CurtainWipe)
        {
            return;
        }

        var fine = InputKeyboardSource
            .GetKeyStateForCurrentThread(VirtualKey.Shift)
            .HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
        var step = fine ? 0.01 : 0.05;
        var ratio = args.Key switch
        {
            VirtualKey.Left => _clipRatio - step,
            VirtualKey.Right => _clipRatio + step,
            VirtualKey.Home => 0,
            VirtualKey.End => 1,
            _ => double.NaN,
        };

        if (double.IsNaN(ratio))
        {
            return;
        }

        SetClipFromRatio(ratio);
        AutomationProperties.SetName(
            CurtainThumb,
            "Comparison curtain position " + Math.Round(_clipRatio * 100).ToString(CultureInfo.InvariantCulture) + " percent");
        args.Handled = true;
    }

    private void SetClipFromRatio(double ratio)
    {
        _clipRatio = Math.Clamp(ratio, 0, 1);
        UpdateClipVisuals();
    }

    private void RefreshNotice()
    {
        SurfaceNoticeTitle.Text = _noticeTitle;
        SurfaceNoticeDetail.Text = _noticeDetail;
    }

    /// <summary>
    /// Paint the 16px drafting dot grid into one bitmap for the stage's current
    /// size and theme. The layer is hidden rather than approximated when the
    /// pixel buffer cannot be written.
    /// </summary>
    private void RebuildDraftingPattern()
    {
        if (XamlRoot is null)
        {
            return;
        }

        try
        {
            if (HighContrast)
            {
                DraftingLayer.Visibility = Visibility.Collapsed;
                return;
            }

            var scale = XamlRoot.RasterizationScale;
            var width = (int)Math.Clamp(StageHost.ActualWidth * scale, 1, MaxPatternEdge);
            var height = (int)Math.Clamp(StageHost.ActualHeight * scale, 1, MaxPatternEdge);
            var spacing = Math.Max(4, (int)Math.Round(16 * scale));
            var dot = Math.Max(1, (int)Math.Round(scale));
            if (!ThemeBrushResolver.TryGetBrush("NirmanDraftingDotBrush", this, out var brush)
                || brush is not SolidColorBrush solid)
            {
                DraftingLayer.Visibility = Visibility.Collapsed;
                return;
            }

            var pixels = new byte[width * height * 4];
            var color = solid.Color;
            for (var y = 0; y < height; y += spacing)
            {
                for (var x = 0; x < width; x += spacing)
                {
                    for (var dy = 0; dy < dot; dy++)
                    {
                        var row = (y + dy) * width * 4;
                        if (y + dy >= height)
                        {
                            break;
                        }

                        for (var dx = 0; dx < dot; dx++)
                        {
                            if (x + dx >= width)
                            {
                                break;
                            }

                            var offset = row + ((x + dx) * 4);
                            pixels[offset] = color.B;
                            pixels[offset + 1] = color.G;
                            pixels[offset + 2] = color.R;
                            pixels[offset + 3] = color.A;
                        }
                    }
                }
            }

            var bitmap = new WriteableBitmap(width, height);
            using (var stream = bitmap.PixelBuffer.AsStream())
            {
                stream.Write(pixels, 0, pixels.Length);
            }

            DraftingBrush.ImageSource = bitmap;
            DraftingLayer.Visibility = Visibility.Visible;
        }
        catch (Exception ex) when (ex is InvalidOperationException or NotSupportedException or ArgumentException or COMException)
        {
            DraftingLayer.Visibility = Visibility.Collapsed;
        }
    }

    private static bool HighContrast
    {
        get
        {
            try
            {
                return new Windows.UI.ViewManagement.AccessibilitySettings().HighContrast;
            }
            catch (Exception ex) when (ex is not OutOfMemoryException)
            {
                return false;
            }
        }
    }
}
