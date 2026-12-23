using System.Diagnostics.CodeAnalysis;
using System.Globalization;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Nirman.App.Helpers;
using Nirman.App.Presentation;
using Nirman.Core;
using Windows.System;

namespace Nirman.App.Views;

/// <summary>One recent project as the welcome grid shows it.</summary>
/// <param name="Name">The project name.</param>
/// <param name="Path">The project root folder.</param>
/// <param name="LastOpenedText">When the project was last opened, in words.</param>
/// <param name="Letters">The two-letter monogram.</param>
/// <param name="Background">The monogram tile fill.</param>
/// <param name="Foreground">The monogram letter color.</param>
/// <param name="Border">The monogram tile border.</param>
/// <param name="AccessibleSummary">What a screen reader announces for the tile.</param>
public sealed record RecentProjectTile(
    string Name,
    string Path,
    string LastOpenedText,
    string Letters,
    Brush? Background,
    Brush? Foreground,
    Brush? Border,
    string AccessibleSummary);

/// <summary>
/// The welcome surface: recent projects, project creation, and folder open.
/// All work goes through <see cref="ProjectCatalog"/>, which holds client-local
/// presentation state only (recent-project list and project metadata); the page
/// holds no authority beyond presentation, and the supervisor remains
/// authoritative for project, task, and completion state (ADR-201, BS §76).
/// </summary>
[SuppressMessage(
    "Design",
    "CA1001:Types that own disposable fields should be disposable",
    Justification = "The page disposes its cancellation source in OnNavigatedFrom; WinUI pages are not disposable.")]
public sealed partial class WelcomePage : Page
{
    private readonly List<ProjectRecord> _recent = [];
    private CancellationTokenSource? _lifetime;
    private MainWindow? _shell;

    /// <summary>Creates the page.</summary>
    public WelcomePage()
    {
        InitializeComponent();
    }

    private MainWindow Shell => _shell
        ?? throw new InvalidOperationException("The shell was not supplied to the welcome page.");

    /// <inheritdoc />
    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        _shell = e.Parameter as MainWindow ?? App.MainWindow as MainWindow;
        _lifetime?.Dispose();
        _lifetime = new CancellationTokenSource();

        var parent = DefaultProjectParent();
        CreateTargetText.Text = "New projects are created in " + parent + ". You can open any existing folder instead.";
        RefreshProviderStatus();
        UpdateCommandStates();
        _ = LoadRecentAsync(_lifetime.Token);
    }

    /// <inheritdoc />
    protected override void OnNavigatedFrom(NavigationEventArgs e)
    {
        base.OnNavigatedFrom(e);
        // A late list load must not touch elements of a page that is no longer shown.
        _lifetime?.Cancel();
        _lifetime?.Dispose();
        _lifetime = null;
    }

    private static string DefaultProjectParent() => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments),
        "NirmanProjects");

    /// <summary>
    /// States what this window can honestly say about the AI provider. No
    /// provider projection is served before a project session exists, so the
    /// page says so instead of presenting a fabricated connected state.
    /// </summary>
    private void RefreshProviderStatus()
    {
        var testServed = CommandAvailabilityCatalog.IsServable("provider.test");
        ProviderStatusText.Text = testServed
            ? "AI provider status: not reported yet. The supervisor reports provider readiness with the project session, so open a project to see it."
            : "AI provider status: this build does not serve a provider connection test.";
        ProviderModeText.Text = "Session provider mode: not reported yet. The session reports PLANNING_ONLY, "
            + "PROVIDER_CONFIGURED, PROVIDER_VALIDATED, or OFFLINE once a project is open.";
    }

    private async Task LoadRecentAsync(CancellationToken cancellationToken)
    {
        try
        {
            var catalog = await Shell.GetCatalogAsync().WaitAsync(cancellationToken);
            cancellationToken.ThrowIfCancellationRequested();
            _recent.Clear();
            _recent.AddRange(catalog.Recent);
            RefreshRecentList();
        }
        catch (OperationCanceledException)
        {
            // The page was left before the list arrived; nothing to show.
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or InvalidDataException)
        {
            StatusText.Text = "The recent project list could not be read. " + ex.Message;
            Shell.ReportError("Could not read the project list: " + ex.Message);
        }
    }

    private void RefreshRecentList()
    {
        var tiles = new List<RecentProjectTile>(_recent.Count);
        foreach (var project in _recent)
        {
            var monogram = MonogramHelper.For(project.Name);
            var lastOpened = "Last opened "
                + project.LastOpenedAt.ToLocalTime().ToString("g", CultureInfo.CurrentCulture);
            tiles.Add(new RecentProjectTile(
                project.Name,
                project.RootPath,
                lastOpened,
                monogram.Letters,
                ResolveBrush(monogram.BackgroundKey),
                ResolveBrush(monogram.ForegroundKey),
                ResolveBrush(monogram.BorderKey),
                $"{project.Name}, {project.RootPath}, {lastOpened}"));
        }

        RecentList.ItemsSource = tiles;
        var hasRecent = tiles.Count > 0;
        RecentList.Visibility = hasRecent ? Visibility.Visible : Visibility.Collapsed;
        RecentEmptyState.Visibility = hasRecent ? Visibility.Collapsed : Visibility.Visible;
        UpdateCommandStates();
    }

    private Brush? ResolveBrush(string key) =>
        ThemeBrushResolver.TryGetBrush(key, this, out var brush) ? brush : null;

    private ProjectRecord? SelectedProject() =>
        RecentList.SelectedIndex >= 0 && RecentList.SelectedIndex < _recent.Count
            ? _recent[RecentList.SelectedIndex]
            : null;

    /// <summary>
    /// Enables each action only when it can do something: no selection or an
    /// empty recent list leaves Open and Remove disabled rather than failing.
    /// </summary>
    private void UpdateCommandStates()
    {
        var idle = !BusyRing.IsActive;
        var hasSelection = SelectedProject() is not null;
        CreateButton.IsEnabled = idle;
        OpenButton.IsEnabled = idle;
        OpenSelectedButton.IsEnabled = idle && hasSelection;
        RemoveSelectedButton.IsEnabled = idle && hasSelection;
    }

    private void OnRecentSelectionChanged(object sender, SelectionChangedEventArgs e) => UpdateCommandStates();

    private async void OnCreateClicked(object sender, RoutedEventArgs e) => await CreateProjectAsync();

    private async void OnProjectNameKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key != VirtualKey.Enter)
        {
            return;
        }

        e.Handled = true;
        await CreateProjectAsync();
    }

    private async Task CreateProjectAsync()
    {
        var name = ProjectNameBox.Text.Trim();
        if (name.Length == 0)
        {
            StatusText.Text = "Enter a project name first.";
            ProjectNameBox.Focus(FocusState.Programmatic);
            return;
        }

        await RunAsync(
            async () =>
            {
                var catalog = await Shell.GetCatalogAsync();
                var project = await catalog.CreateAsync(name, DefaultProjectParent());
                Shell.ShowWorkspace(project);
            },
            "Creating the project folder.");
    }

    private async void OnOpenClicked(object sender, RoutedEventArgs e)
    {
        string directory;
        try
        {
            var picker = new Windows.Storage.Pickers.FolderPicker();
            picker.FileTypeFilter.Add("*");
            var hwnd = WinRT.Interop.WindowNative.GetWindowHandle(Shell);
            WinRT.Interop.InitializeWithWindow.Initialize(picker, hwnd);
            var folder = await picker.PickSingleFolderAsync();
            if (folder is null)
            {
                return;
            }

            directory = folder.Path;
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            StatusText.Text = "The folder picker could not be opened. " + ex.Message;
            Shell.ReportError("The folder picker could not be opened: " + ex.Message);
            return;
        }

        await OpenDirectoryAsync(directory);
    }

    private async void OnOpenSelectedClicked(object sender, RoutedEventArgs e) => await OpenSelectedAsync();

    private async Task OpenSelectedAsync()
    {
        if (SelectedProject() is not { } project)
        {
            StatusText.Text = "Select a recent project first.";
            return;
        }

        await OpenDirectoryAsync(project.RootPath);
    }

    private async void OnRemoveSelectedClicked(object sender, RoutedEventArgs e)
    {
        if (SelectedProject() is not { } project)
        {
            StatusText.Text = "Select a recent project first.";
            return;
        }

        await RunAsync(
            async () =>
            {
                var catalog = await Shell.GetCatalogAsync();
                await catalog.RemoveAsync(project.Id);
                _recent.Clear();
                _recent.AddRange(catalog.Recent);
                RefreshRecentList();
                StatusText.Text = $"Removed '{project.Name}' from this list. Its files were not touched.";
            },
            "Removing the project from the list.");
    }

    private void OnRecentDoubleTapped(object sender, DoubleTappedRoutedEventArgs e) => _ = OpenSelectedAsync();

    private void OnRecentKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key != VirtualKey.Enter)
        {
            return;
        }

        e.Handled = true;
        _ = OpenSelectedAsync();
    }

    private async Task OpenDirectoryAsync(string directory)
    {
        await RunAsync(
            async () =>
            {
                var catalog = await Shell.GetCatalogAsync();
                var project = await catalog.OpenAsync(directory);
                Shell.ShowWorkspace(project);
            },
            $"Opening {directory}.");
    }

    private async Task RunAsync(Func<Task> work, string workingText)
    {
        BusyRing.IsActive = true;
        BusyRing.Visibility = Visibility.Visible;
        StatusText.Text = workingText;
        UpdateCommandStates();
        var completed = false;
        try
        {
            await work();
            completed = true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException
            or InvalidDataException or ArgumentException)
        {
            StatusText.Text = ex.Message;
            Shell.ReportError(ex.Message);
        }
        finally
        {
            BusyRing.IsActive = false;
            BusyRing.Visibility = Visibility.Collapsed;
            if (completed)
            {
                StatusText.Text = string.Empty;
            }

            UpdateCommandStates();
        }
    }
}
