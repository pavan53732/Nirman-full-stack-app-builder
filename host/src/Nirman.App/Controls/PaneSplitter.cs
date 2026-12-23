using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Foundation;
using Windows.System;
using Windows.UI.Core;
using WinOrientation = Microsoft.UI.Xaml.Controls.Orientation;

namespace Nirman.App.Controls;

/// <summary>Arguments for <see cref="PaneSplitter.DragStarted"/>.</summary>
/// <param name="horizontalOffset">The pointer offset from the splitter's left edge, in DIPs.</param>
/// <param name="verticalOffset">The pointer offset from the splitter's top edge, in DIPs.</param>
public sealed class PaneSplitterDragStartedEventArgs(double horizontalOffset, double verticalOffset) : EventArgs
{
    /// <summary>The pointer offset from the splitter's left edge, in DIPs.</summary>
    public double HorizontalOffset { get; } = horizontalOffset;

    /// <summary>The pointer offset from the splitter's top edge, in DIPs.</summary>
    public double VerticalOffset { get; } = verticalOffset;
}

/// <summary>Arguments for <see cref="PaneSplitter.DragDelta"/>.</summary>
/// <param name="horizontalChange">The horizontal movement since the last event, in DIPs.</param>
/// <param name="verticalChange">The vertical movement since the last event, in DIPs.</param>
public sealed class PaneSplitterDragDeltaEventArgs(double horizontalChange, double verticalChange) : EventArgs
{
    /// <summary>The horizontal movement since the last event, in DIPs.</summary>
    public double HorizontalChange { get; } = horizontalChange;

    /// <summary>The vertical movement since the last event, in DIPs.</summary>
    public double VerticalChange { get; } = verticalChange;
}

/// <summary>Arguments for <see cref="PaneSplitter.DragCompleted"/>.</summary>
/// <param name="horizontalChange">The total horizontal movement of the drag, in DIPs.</param>
/// <param name="verticalChange">The total vertical movement of the drag, in DIPs.</param>
/// <param name="canceled">Whether the drag ended by losing pointer capture rather than by release.</param>
public sealed class PaneSplitterDragCompletedEventArgs(double horizontalChange, double verticalChange, bool canceled)
    : EventArgs
{
    /// <summary>The total horizontal movement of the drag, in DIPs.</summary>
    public double HorizontalChange { get; } = horizontalChange;

    /// <summary>The total vertical movement of the drag, in DIPs.</summary>
    public double VerticalChange { get; } = verticalChange;

    /// <summary>Whether the drag ended by losing pointer capture rather than by release.</summary>
    public bool Canceled { get; } = canceled;
}

/// <summary>
/// The draggable divider between two docked panes. It reports the movement it
/// received; the owner applies it to its own layout and keeps its own minimums.
///
/// The divider is a real focus stop, so the panes are resizable from the keyboard
/// alone: the arrow keys step the divider and Shift makes the step fine. Pointer
/// drags report deltas in device-independent pixels with pointer capture, so a
/// drag that leaves the divider still tracks, and losing capture ends it cleanly.
/// </summary>
public sealed class PaneSplitter : Control
{
    /// <summary>The keyboard step in device-independent pixels.</summary>
    public const double CoarseStep = 16;

    /// <summary>The keyboard step while Shift is held.</summary>
    public const double FineStep = 4;

    /// <summary>The divider axis: vertical for a left/right split.</summary>
    public static readonly DependencyProperty OrientationProperty = DependencyProperty.Register(
        nameof(Orientation),
        typeof(WinOrientation),
        typeof(PaneSplitter),
        new PropertyMetadata(WinOrientation.Vertical, OnOrientationChanged));

    private Point _dragOrigin;
    private Point _lastPoint;
    private bool _isDragging;

    /// <summary>Creates a vertical divider.</summary>
    public PaneSplitter()
    {
        DefaultStyleKey = typeof(PaneSplitter);
        IsTabStop = true;
        UseSystemFocusVisuals = true;
        AutomationProperties.SetName(this, "Resize panes");
        AutomationProperties.SetHelpText(this, "Use the arrow keys to resize the panes. Hold Shift for fine steps.");

        KeyDown += OnSplitterKeyDown;
        PointerEntered += OnPointerEntered;
        PointerExited += OnPointerExited;
        PointerPressed += OnPointerPressed;
        PointerMoved += OnPointerMoved;
        PointerReleased += OnPointerReleased;
        PointerCaptureLost += OnPointerCaptureLost;
        Loaded += OnLoaded;
        UpdateCursor();
        UpdateOrientationState();
    }

    /// <summary>Raised when a pointer drag begins.</summary>
    public event EventHandler<PaneSplitterDragStartedEventArgs>? DragStarted;

    /// <summary>Raised as a pointer drag moves, in device-independent pixels.</summary>
    public event EventHandler<PaneSplitterDragDeltaEventArgs>? DragDelta;

    /// <summary>Raised when a pointer drag ends.</summary>
    public event EventHandler<PaneSplitterDragCompletedEventArgs>? DragCompleted;

    /// <summary>
    /// Raised when a keyboard step requests a size change. The value is the
    /// signed step in device-independent pixels: positive moves right or down.
    /// </summary>
    public event EventHandler<double>? StepResized;

    /// <summary>The divider axis: vertical for a left/right split, horizontal for a stacked split.</summary>
    public WinOrientation Orientation
    {
        get => (WinOrientation)GetValue(OrientationProperty);
        set => SetValue(OrientationProperty, value);
    }

    /// <summary>The step a key press maps to, or zero when the key does not move this axis.</summary>
    /// <param name="key">The pressed key.</param>
    /// <param name="fine">Whether Shift is held.</param>
    /// <returns>The signed step; zero when the key does not apply.</returns>
    public double StepForKey(VirtualKey key, bool fine)
    {
        var step = fine ? FineStep : CoarseStep;
        return (Orientation, key) switch
        {
            (WinOrientation.Vertical, VirtualKey.Left) => -step,
            (WinOrientation.Vertical, VirtualKey.Right) => step,
            (WinOrientation.Horizontal, VirtualKey.Up) => -step,
            (WinOrientation.Horizontal, VirtualKey.Down) => step,
            _ => 0,
        };
    }

    /// <summary>
    /// Clamps a requested pane width so the other panes keep their minimums.
    /// </summary>
    /// <param name="requested">The requested width.</param>
    /// <param name="minimum">The pane's own minimum.</param>
    /// <param name="available">The width available to the whole row.</param>
    /// <param name="othersMinimum">The minimum total width the other panes need.</param>
    /// <returns>The width the pane may take.</returns>
    public static double ClampPaneWidth(double requested, double minimum, double available, double othersMinimum)
    {
        var maximum = Math.Max(minimum, available - othersMinimum);
        return Math.Clamp(requested, minimum, maximum);
    }

    private static void OnOrientationChanged(DependencyObject sender, DependencyPropertyChangedEventArgs args)
    {
        var splitter = (PaneSplitter)sender;
        splitter.UpdateCursor();
        splitter.UpdateOrientationState();
    }

    private void OnLoaded(object sender, RoutedEventArgs args)
    {
        UpdateOrientationState();
        VisualStateManager.GoToState(this, "Normal", useTransitions: false);
    }

    private void UpdateCursor() =>
        ProtectedCursor = InputSystemCursor.Create(
            Orientation == WinOrientation.Vertical
                ? InputSystemCursorShape.SizeWestEast
                : InputSystemCursorShape.SizeNorthSouth);

    private void UpdateOrientationState() =>
        VisualStateManager.GoToState(
            this,
            Orientation == WinOrientation.Vertical ? "Vertical" : "Horizontal",
            useTransitions: false);

    private void OnPointerEntered(object sender, PointerRoutedEventArgs args)
    {
        if (!_isDragging)
        {
            VisualStateManager.GoToState(this, "PointerOver", useTransitions: true);
        }
    }

    private void OnPointerExited(object sender, PointerRoutedEventArgs args)
    {
        if (!_isDragging)
        {
            VisualStateManager.GoToState(this, "Normal", useTransitions: true);
        }
    }

    private void OnPointerPressed(object sender, PointerRoutedEventArgs args)
    {
        if (!CapturePointer(args.Pointer))
        {
            return;
        }

        _isDragging = true;
        _dragOrigin = args.GetCurrentPoint(this).Position;
        _lastPoint = _dragOrigin;
        VisualStateManager.GoToState(this, "Pressed", useTransitions: false);
        DragStarted?.Invoke(this, new PaneSplitterDragStartedEventArgs(_dragOrigin.X, _dragOrigin.Y));
        args.Handled = true;
    }

    private void OnPointerMoved(object sender, PointerRoutedEventArgs args)
    {
        if (!_isDragging)
        {
            return;
        }

        var point = args.GetCurrentPoint(this).Position;
        var horizontal = point.X - _lastPoint.X;
        var vertical = point.Y - _lastPoint.Y;
        _lastPoint = point;

        if (horizontal == 0 && vertical == 0)
        {
            return;
        }

        DragDelta?.Invoke(this, new PaneSplitterDragDeltaEventArgs(horizontal, vertical));
        args.Handled = true;
    }

    private void OnPointerReleased(object sender, PointerRoutedEventArgs args)
    {
        if (!_isDragging)
        {
            return;
        }

        EndDrag(args.GetCurrentPoint(this).Position, canceled: false);
        ReleasePointerCapture(args.Pointer);
        args.Handled = true;
    }

    private void OnPointerCaptureLost(object sender, PointerRoutedEventArgs args) =>
        EndDrag(_lastPoint, canceled: true);

    private void EndDrag(Point point, bool canceled)
    {
        if (!_isDragging)
        {
            return;
        }

        _isDragging = false;
        var horizontal = point.X - _dragOrigin.X;
        var vertical = point.Y - _dragOrigin.Y;
        VisualStateManager.GoToState(this, canceled ? "Normal" : "PointerOver", useTransitions: true);
        DragCompleted?.Invoke(this, new PaneSplitterDragCompletedEventArgs(horizontal, vertical, canceled));
    }

    private void OnSplitterKeyDown(object sender, KeyRoutedEventArgs args)
    {
        var shift = InputKeyboardSource
            .GetKeyStateForCurrentThread(VirtualKey.Shift)
            .HasFlag(CoreVirtualKeyStates.Down);

        var step = StepForKey(args.Key, shift);
        if (step == 0)
        {
            return;
        }

        StepResized?.Invoke(this, step);
        args.Handled = true;
    }
}
