using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Nirman.App.Helpers;
using Nirman.App.Presentation;
using Windows.System;

namespace Nirman.App.Controls;

/// <summary>One row in the command palette.</summary>
/// <param name="Title">The command kind, verbatim.</param>
/// <param name="Detail">The surface that serves the kind.</param>
/// <param name="Glyph">The Segoe Fluent glyph for the surface.</param>
/// <param name="CommandKind">The canonical command kind, or null for a row that runs nothing.</param>
/// <param name="SurfaceName">The owning surface name.</param>
/// <param name="IsAvailable">Whether the supervisor currently serves the kind.</param>
public sealed record PaletteEntry(
    string Title,
    string Detail,
    string Glyph,
    string? CommandKind,
    string SurfaceName,
    bool IsAvailable)
{
    /// <summary>The availability note, empty when the kind is served.</summary>
    public string AvailabilityLabel => IsAvailable ? string.Empty : "Not served yet";

    /// <summary>What a screen reader announces for the row.</summary>
    public string AccessibleSummary => IsAvailable
        ? $"{Title}, {Detail}"
        : $"{Title}, {Detail}, not served by the supervisor yet";
}

/// <summary>Arguments for <see cref="CommandPaletteOverlay.CommandInvoked"/>.</summary>
public sealed class CommandPaletteInvokedEventArgs : EventArgs
{
    /// <summary>Creates the arguments for one invoked command.</summary>
    /// <param name="commandKind">The canonical command kind the user chose.</param>
    /// <param name="surfaceName">The surface that serves the kind.</param>
    public CommandPaletteInvokedEventArgs(string commandKind, string surfaceName)
    {
        CommandKind = commandKind;
        SurfaceName = surfaceName;
    }

    /// <summary>The canonical command kind the user chose.</summary>
    public string CommandKind { get; }

    /// <summary>The surface that serves the kind.</summary>
    public string SurfaceName { get; }
}

/// <summary>
/// The Ctrl+K command palette. It lists the canonical command kinds the host
/// knows about, grouped by their surface, and filters them as the user types.
/// Choosing a kind raises <see cref="CommandInvoked"/>; the palette itself sends
/// no command and decides nothing. A kind the supervisor does not serve yet is
/// listed with an honest availability label and cannot be chosen, so the palette
/// never offers an action that would silently do nothing.
/// </summary>
public sealed partial class CommandPaletteOverlay : UserControl
{
    /// <summary>Whether the palette is open.</summary>
    public static readonly DependencyProperty IsOpenProperty = DependencyProperty.Register(
        nameof(IsOpen),
        typeof(bool),
        typeof(CommandPaletteOverlay),
        new PropertyMetadata(false, OnIsOpenChanged));

    /// <summary>
    /// The command kinds the supervisor currently serves. Accepts any
    /// <see cref="IEnumerable{T}"/> of strings; when null, the palette uses the
    /// supervisor's published served set.
    /// </summary>
    public static readonly DependencyProperty AvailableCommandKindsProperty = DependencyProperty.Register(
        nameof(AvailableCommandKinds),
        typeof(object),
        typeof(CommandPaletteOverlay),
        new PropertyMetadata(null, OnAvailableCommandKindsChanged));

    /// <summary>Whether this instance answers Ctrl+K. Enable it on one instance only.</summary>
    public static readonly DependencyProperty EnableKeyboardAcceleratorProperty = DependencyProperty.Register(
        nameof(EnableKeyboardAccelerator),
        typeof(bool),
        typeof(CommandPaletteOverlay),
        new PropertyMetadata(true, OnEnableKeyboardAcceleratorChanged));

    /// <summary>
    /// The command kinds the host can currently send, per the supervisor's
    /// served command set. Override with <see cref="AvailableCommandKinds"/> as
    /// more kinds are wired.
    /// </summary>
    public static IReadOnlyList<string> DefaultServedCommandKinds { get; } =
    [
        "project.open",
        "connection.reconnect",
        "task.start",
        "task.pause",
        "task.resume",
        "task.cancel",
        "validation.run",
        "artifact.build",
    ];

    private static readonly Dictionary<string, string> SurfaceGlyphs = new(StringComparer.Ordinal)
    {
        ["Project"] = "\uE8B7",
        ["Task"] = "\uE768",
        ["Preview"] = "\uE7AD",
        ["Validation and delivery"] = "\uE73E",
        ["Provider and settings"] = "\uE713",
        ["Android construction"] = "\uE943",
        ["Worker coordination"] = "\uF0E3",
    };

    private readonly KeyboardAccelerator _accelerator;
    private object? _previousFocus;
    private bool _suppressSelectionSideEffects;

    /// <summary>Creates a closed palette.</summary>
    public CommandPaletteOverlay()
    {
        InitializeComponent();

        PaletteQueryBox.KeyDown += OnPaletteKeyDown;
        PaletteResultsList.KeyDown += OnPaletteKeyDown;
        PaletteResultsList.SelectionChanged += OnResultsSelectionChanged;
        OverlayRoot.PointerPressed += OnBackdropPointerPressed;

        _accelerator = new KeyboardAccelerator
        {
            Key = VirtualKey.K,
            Modifiers = VirtualKeyModifiers.Control,
        };
        _accelerator.Invoked += OnAcceleratorInvoked;

        AutomationProperties.SetHelpText(
            PalettePanel,
            "Type to filter. Use the arrow keys to move, Enter to run the selected command, and Escape to close.");

        RefreshEntries();
        ApplyAccelerator();
    }

    /// <summary>Raised when the user chooses an available command.</summary>
    public event EventHandler<CommandPaletteInvokedEventArgs>? CommandInvoked;

    /// <summary>Raised after the palette becomes visible.</summary>
    public event EventHandler? Opened;

    /// <summary>Raised after the palette closes.</summary>
    public event EventHandler? Closed;

    /// <summary>Whether the palette is open.</summary>
    public bool IsOpen
    {
        get => (bool)GetValue(IsOpenProperty);
        set => SetValue(IsOpenProperty, value);
    }

    /// <summary>The command kinds the supervisor serves; null uses <see cref="DefaultServedCommandKinds"/>.</summary>
    public object? AvailableCommandKinds
    {
        get => GetValue(AvailableCommandKindsProperty);
        set => SetValue(AvailableCommandKindsProperty, value);
    }

    /// <summary>Whether this instance answers Ctrl+K.</summary>
    public bool EnableKeyboardAccelerator
    {
        get => (bool)GetValue(EnableKeyboardAcceleratorProperty);
        set => SetValue(EnableKeyboardAcceleratorProperty, value);
    }

    /// <summary>Every row the palette can show, before filtering.</summary>
    public IReadOnlyList<PaletteEntry> Entries { get; private set; } = [];

    /// <summary>The rows currently shown, in display order.</summary>
    public IReadOnlyList<PaletteEntry> FilteredEntries { get; private set; } = [];

    /// <summary>Opens the palette, remembers the invoker's focus, and focuses the search field.</summary>
    public void Open()
    {
        if (IsOpen)
        {
            PaletteQueryBox.Focus(FocusState.Programmatic);
            return;
        }

        if (XamlRoot is { } root)
        {
            _previousFocus = FocusManager.GetFocusedElement(root);
        }

        IsOpen = true;
    }

    /// <summary>Closes the palette and returns focus to whatever opened it.</summary>
    public void Close()
    {
        if (!IsOpen)
        {
            return;
        }

        IsOpen = false;

        if (_previousFocus is Control { } previous)
        {
            previous.Focus(FocusState.Programmatic);
        }

        _previousFocus = null;
    }

    /// <summary>Opens the palette when closed and closes it when open.</summary>
    public void Toggle()
    {
        if (IsOpen)
        {
            Close();
        }
        else
        {
            Open();
        }
    }

    /// <summary>
    /// Rebuilds the unfiltered rows from the command surface catalog and the
    /// available kinds. Call it when the served set changes.
    /// </summary>
    public void RefreshEntries()
    {
        var available = AvailableCommandKinds is IEnumerable<string> kinds
            ? new HashSet<string>(kinds, StringComparer.Ordinal)
            : new HashSet<string>(DefaultServedCommandKinds, StringComparer.Ordinal);

        var entries = new List<PaletteEntry>();
        foreach (var surface in CommandSurfaceCatalog.Surfaces)
        {
            var glyph = SurfaceGlyphs.TryGetValue(surface.Name, out var mapped) ? mapped : "\uE943";
            foreach (var kind in surface.CommandKinds)
            {
                entries.Add(new PaletteEntry(
                    kind,
                    surface.Name,
                    glyph,
                    kind,
                    surface.Name,
                    available.Contains(kind)));
            }
        }

        Entries = entries;
        ApplyFilter(PaletteQueryBox.Text ?? string.Empty);
    }

    private static void OnIsOpenChanged(DependencyObject sender, DependencyPropertyChangedEventArgs args)
    {
        var palette = (CommandPaletteOverlay)sender;
        palette.ApplyOpenState((bool)args.NewValue);
    }

    private static void OnAvailableCommandKindsChanged(DependencyObject sender, DependencyPropertyChangedEventArgs args) =>
        ((CommandPaletteOverlay)sender).RefreshEntries();

    private static void OnEnableKeyboardAcceleratorChanged(DependencyObject sender, DependencyPropertyChangedEventArgs args) =>
        ((CommandPaletteOverlay)sender).ApplyAccelerator();

    private void ApplyAccelerator()
    {
        var wanted = EnableKeyboardAccelerator;
        var present = KeyboardAccelerators.Contains(_accelerator);

        if (wanted && !present)
        {
            KeyboardAccelerators.Add(_accelerator);
        }
        else if (!wanted && present)
        {
            KeyboardAccelerators.Remove(_accelerator);
        }
    }

    private void ApplyOpenState(bool isOpen)
    {
        OverlayRoot.Visibility = isOpen ? Visibility.Visible : Visibility.Collapsed;
        if (!isOpen)
        {
            Closed?.Invoke(this, EventArgs.Empty);
            return;
        }

        PaletteQueryBox.Text = string.Empty;
        ApplyFilter(string.Empty);
        PalettePanel.Opacity = 1;
        MotionHelper.PlayEnter(PalettePanel, MotionKind.Drawer);
        DispatcherQueue.TryEnqueue(() => PaletteQueryBox.Focus(FocusState.Programmatic));
        Opened?.Invoke(this, EventArgs.Empty);
    }

    private void OnAcceleratorInvoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        Toggle();
        args.Handled = true;
    }

    private void OnBackdropPointerPressed(object sender, PointerRoutedEventArgs args)
    {
        if (ReferenceEquals(args.OriginalSource, OverlayRoot))
        {
            Close();
            args.Handled = true;
        }
    }

    private void OnQueryTextChanged(object sender, TextChangedEventArgs args) =>
        ApplyFilter(PaletteQueryBox.Text ?? string.Empty);

    private void ApplyFilter(string query)
    {
        ArgumentNullException.ThrowIfNull(query);

        var trimmed = query.Trim();
        FilteredEntries = trimmed.Length == 0
            ? Entries
            : [.. Entries.Where(entry =>
                entry.Title.Contains(trimmed, StringComparison.OrdinalIgnoreCase)
                || entry.Detail.Contains(trimmed, StringComparison.OrdinalIgnoreCase)
                || entry.SurfaceName.Contains(trimmed, StringComparison.OrdinalIgnoreCase))];

        PaletteResultsList.ItemsSource = FilteredEntries;
        NoMatchesText.Visibility = FilteredEntries.Count == 0 && Entries.Count > 0
            ? Visibility.Visible
            : Visibility.Collapsed;

        MatchCountText.Text = FilteredEntries.Count == 1
            ? "1 command"
            : $"{FilteredEntries.Count} commands";
        AnnouncementText.Text = FilteredEntries.Count == 1
            ? "1 command matches."
            : $"{FilteredEntries.Count} commands match.";

        SelectIndex(FilteredEntries.Count > 0 ? 0 : -1);
    }

    private void SelectIndex(int index)
    {
        _suppressSelectionSideEffects = true;
        try
        {
            PaletteResultsList.SelectedIndex = index;
            if (index >= 0 && index < FilteredEntries.Count)
            {
                PaletteResultsList.ScrollIntoView(FilteredEntries[index]);
            }
        }
        finally
        {
            _suppressSelectionSideEffects = false;
        }
    }

    private void OnResultsSelectionChanged(object sender, SelectionChangedEventArgs args)
    {
        if (_suppressSelectionSideEffects || PaletteResultsList.SelectedItem is not PaletteEntry entry)
        {
            return;
        }

        AutomationProperties.SetName(PaletteResultsList, $"Results, {entry.AccessibleSummary}");
    }

    private void MoveSelection(int delta)
    {
        if (FilteredEntries.Count == 0)
        {
            return;
        }

        var current = PaletteResultsList.SelectedIndex < 0 ? 0 : PaletteResultsList.SelectedIndex;
        var next = Math.Clamp(current + delta, 0, FilteredEntries.Count - 1);
        SelectIndex(next);

        if (PaletteResultsList.FocusState == FocusState.Unfocused && PaletteQueryBox.FocusState == FocusState.Unfocused)
        {
            PaletteResultsList.Focus(FocusState.Keyboard);
        }
    }

    private void InvokeSelected()
    {
        if (PaletteResultsList.SelectedItem is not PaletteEntry entry || entry.CommandKind is not { } kind)
        {
            return;
        }

        if (!entry.IsAvailable)
        {
            AnnouncementText.Text = "That command is not served by the supervisor yet.";
            return;
        }

        CommandInvoked?.Invoke(this, new CommandPaletteInvokedEventArgs(kind, entry.SurfaceName));
        Close();
    }

    private void OnPaletteKeyDown(object sender, KeyRoutedEventArgs args)
    {
        switch (args.Key)
        {
            case VirtualKey.Escape:
                Close();
                args.Handled = true;
                break;
            case VirtualKey.Down:
                MoveSelection(1);
                args.Handled = true;
                break;
            case VirtualKey.Up:
                MoveSelection(-1);
                args.Handled = true;
                break;
            case VirtualKey.Enter:
                InvokeSelected();
                args.Handled = true;
                break;
            default:
                break;
        }
    }

    private void OnResultsDoubleTapped(object sender, DoubleTappedRoutedEventArgs args) => InvokeSelected();
}
