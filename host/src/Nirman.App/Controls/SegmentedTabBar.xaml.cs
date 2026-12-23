using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Nirman.App.Controls;

/// <summary>What changed in a <see cref="SegmentedTabBar"/>.</summary>
public sealed class SegmentedSelectionChangedEventArgs : EventArgs
{
    /// <summary>Creates the arguments for one selection change.</summary>
    /// <param name="selectedIndex">The newly selected index, or -1 when no segment is selected.</param>
    /// <param name="selectedValue">The newly selected segment text, or null.</param>
    /// <param name="isUserInitiated">Whether the user changed the selection rather than code.</param>
    public SegmentedSelectionChangedEventArgs(int selectedIndex, string? selectedValue, bool isUserInitiated)
    {
        SelectedIndex = selectedIndex;
        SelectedValue = selectedValue;
        IsUserInitiated = isUserInitiated;
    }

    /// <summary>The newly selected index, or -1 when no segment is selected.</summary>
    public int SelectedIndex { get; }

    /// <summary>The newly selected segment text, or null.</summary>
    public string? SelectedValue { get; }

    /// <summary>Whether the user changed the selection; false for a programmatic change.</summary>
    public bool IsUserInitiated { get; }
}

/// <summary>
/// A short segmented control for two to five mutually exclusive view modes. It
/// is a tray of native radio buttons: the OS owns selection semantics, exactly
/// one segment is a tab stop, and the left and right arrow keys move both focus
/// and selection. The bar reports the change; it never decides what the change
/// means.
/// </summary>
public sealed partial class SegmentedTabBar : UserControl
{
    /// <summary>The segment labels, in display order.</summary>
    public static readonly DependencyProperty ItemsSourceProperty = DependencyProperty.Register(
        nameof(ItemsSource),
        typeof(object),
        typeof(SegmentedTabBar),
        new PropertyMetadata(null, OnItemsSourceChanged));

    /// <summary>The selected index, or -1 when nothing is selected.</summary>
    public static readonly DependencyProperty SelectedIndexProperty = DependencyProperty.Register(
        nameof(SelectedIndex),
        typeof(int),
        typeof(SegmentedTabBar),
        new PropertyMetadata(0, OnSelectedIndexChanged));

    /// <summary>The radio group name; set a distinct name per tray on one page.</summary>
    public static readonly DependencyProperty GroupNameProperty = DependencyProperty.Register(
        nameof(GroupName),
        typeof(string),
        typeof(SegmentedTabBar),
        new PropertyMetadata("NirmanSegmentedTray", OnGroupNameChanged));

    /// <summary>What the tray selects, announced before the segment names.</summary>
    public static readonly DependencyProperty AccessibleNameProperty = DependencyProperty.Register(
        nameof(AccessibleName),
        typeof(string),
        typeof(SegmentedTabBar),
        new PropertyMetadata("View mode", OnAccessibleNameChanged));

    private const string DefaultGroupName = "NirmanSegmentedTray";

    private static int _trayCounter;

    private readonly List<RadioButton> _segments = [];
    private bool _suppressNotification;

    /// <summary>Creates an empty tray; set <see cref="ItemsSource"/> to fill it.</summary>
    public SegmentedTabBar()
    {
        InitializeComponent();

        // A tray's radio group must be distinct from every other tray's, or two
        // trays on one page would share one selection. Callers that need a stable
        // name set GroupName explicitly.
        GroupName = $"{DefaultGroupName}{Interlocked.Increment(ref _trayCounter)}";

        SegmentTray.KeyDown += OnTrayKeyDown;
        Loaded += OnLoaded;
        ApplyAccessibleName();
    }

    /// <summary>Raised when the selected segment changes.</summary>
    public event EventHandler<SegmentedSelectionChangedEventArgs>? SelectionChanged;

    /// <summary>The segment labels, in display order. Accepts any <see cref="IEnumerable{T}"/> of strings.</summary>
    public object? ItemsSource
    {
        get => GetValue(ItemsSourceProperty);
        set => SetValue(ItemsSourceProperty, value);
    }

    /// <summary>The selected index, or -1 when nothing is selected.</summary>
    public int SelectedIndex
    {
        get => (int)GetValue(SelectedIndexProperty);
        set => SetValue(SelectedIndexProperty, value);
    }

    /// <summary>The radio group name; distinct per tray on one page.</summary>
    public string GroupName
    {
        get => (string)GetValue(GroupNameProperty);
        set => SetValue(GroupNameProperty, value);
    }

    /// <summary>What the tray selects, used as the tray's accessibility name.</summary>
    public string AccessibleName
    {
        get => (string)GetValue(AccessibleNameProperty);
        set => SetValue(AccessibleNameProperty, value);
    }

    /// <summary>The selected segment text, or null.</summary>
    public string? SelectedValue =>
        SelectedIndex >= 0 && SelectedIndex < _segments.Count ? _segments[SelectedIndex].Content as string : null;

    /// <summary>The segment labels currently displayed, in order.</summary>
    public IReadOnlyList<string> Segments { get; private set; } = [];

    /// <summary>
    /// Selects a segment by index and raises <see cref="SelectionChanged"/> with
    /// <see cref="SegmentedSelectionChangedEventArgs.IsUserInitiated"/> set to
    /// false. Called by the tray itself for user input.
    /// </summary>
    /// <param name="index">The index to select, or -1 to clear.</param>
    /// <param name="isUserInitiated">Whether the user changed the selection.</param>
    public void Select(int index, bool isUserInitiated)
    {
        if (index >= _segments.Count || index < -1)
        {
            return;
        }

        if (SelectedIndex == index && _segments.Count > 0)
        {
            return;
        }

        SetValue(SelectedIndexProperty, index);
        if (!isUserInitiated)
        {
            RaiseSelectionChanged(index, isUserInitiated);
        }
    }

    private static void OnItemsSourceChanged(DependencyObject sender, DependencyPropertyChangedEventArgs args) =>
        ((SegmentedTabBar)sender).RebuildSegments();

    private static void OnSelectedIndexChanged(DependencyObject sender, DependencyPropertyChangedEventArgs args) =>
        ((SegmentedTabBar)sender).SyncSelection();

    private static void OnGroupNameChanged(DependencyObject sender, DependencyPropertyChangedEventArgs args)
    {
        var bar = (SegmentedTabBar)sender;
        foreach (var segment in bar._segments)
        {
            segment.GroupName = bar.GroupName;
        }
    }

    private static void OnAccessibleNameChanged(DependencyObject sender, DependencyPropertyChangedEventArgs args) =>
        ((SegmentedTabBar)sender).ApplyAccessibleName();

    private void OnLoaded(object sender, RoutedEventArgs args)
    {
        if (_segments.Count == 0)
        {
            RebuildSegments();
        }
    }

    private void ApplyAccessibleName()
    {
        var name = string.IsNullOrWhiteSpace(AccessibleName) ? "View mode" : AccessibleName;
        AutomationProperties.SetName(this, name);
        AutomationProperties.SetName(SegmentTray, name);
    }

    private void RebuildSegments()
    {
        SegmentTray.Children.Clear();
        _segments.Clear();
        Segments = ItemsSource is IEnumerable<string> labels ? [.. labels] : [];

        for (var index = 0; index < Segments.Count; index++)
        {
            var label = Segments[index];
            var segment = new RadioButton
            {
                Content = label,
                GroupName = GroupName,
                Style = ResolveSegmentStyle(),
                Tag = index,
                IsTabStop = false,
            };
            AutomationProperties.SetName(segment, label);
            segment.Checked += OnSegmentChecked;
            _segments.Add(segment);
            SegmentTray.Children.Add(segment);
        }

        SyncSelection();
    }

    private static Style? ResolveSegmentStyle() =>
        Application.Current is { } application
        && application.Resources.TryGetValue("NirmanSegmentedRadioStyle", out var style)
        && style is Style segmentStyle
            ? segmentStyle
            : null;

    private void SyncSelection()
    {
        _suppressNotification = true;
        try
        {
            for (var index = 0; index < _segments.Count; index++)
            {
                var isSelected = index == SelectedIndex;
                _segments[index].IsChecked = isSelected;
                _segments[index].IsTabStop = isSelected || SelectedIndex < 0;
            }
        }
        finally
        {
            _suppressNotification = false;
        }

        if (_segments.Count > 0 && SelectedIndex >= 0 && SelectedIndex < _segments.Count)
        {
            _segments[SelectedIndex].IsTabStop = true;
        }
    }

    private void OnSegmentChecked(object sender, RoutedEventArgs args)
    {
        if (_suppressNotification || sender is not RadioButton { Tag: int index })
        {
            return;
        }

        SetValue(SelectedIndexProperty, index);
        RaiseSelectionChanged(index, isUserInitiated: true);
    }

    private void RaiseSelectionChanged(int index, bool isUserInitiated) =>
        SelectionChanged?.Invoke(
            this,
            new SegmentedSelectionChangedEventArgs(index, SelectedValue, isUserInitiated));

    private void OnTrayKeyDown(object sender, KeyRoutedEventArgs args)
    {
        var delta = args.Key switch
        {
            VirtualKey.Left => -1,
            VirtualKey.Right => 1,
            VirtualKey.Home => -SelectedIndex,
            VirtualKey.End => _segments.Count - 1 - SelectedIndex,
            _ => 0,
        };

        if (delta == 0 || _segments.Count == 0)
        {
            return;
        }

        var target = Math.Clamp(SelectedIndex + delta, 0, _segments.Count - 1);
        Select(target, isUserInitiated: true);
        _segments[target].Focus(FocusState.Keyboard);
        args.Handled = true;
    }
}
