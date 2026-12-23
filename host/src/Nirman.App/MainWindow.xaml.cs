using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Nirman.App.Controls;
using Nirman.App.Helpers;
using Nirman.App.Presentation;
using Nirman.App.Services;
using Nirman.Core;

namespace Nirman.App;

/// <summary>
/// The shell window: the studio title bar with its command palette, the
/// supervisor connection and error bars, and the content frame that shows the
/// welcome, workspace, or settings surface. It holds presentation state only;
/// the supervisor remains the authority for project and task state (AGENTS.md
/// §3 and §8), and nothing here decides a command's outcome.
/// </summary>
public sealed partial class MainWindow : Window, IDisposable
{
    private readonly StudioChromeHelper _chrome;
    private ProjectCatalog? _catalog;
    private ProjectRecord? _openProject;
    private SupervisorSession? _shellSession;
    private string? _shellSessionScope;
    private bool _busy;
    private bool _disposed;

    /// <summary>
    /// Creates the window, applies the saved theme through the chrome helper,
    /// publishes the command kinds this build serves to the palette, and shows
    /// the welcome surface.
    /// </summary>
    public MainWindow()
    {
        InitializeComponent();
        PreferencesStore = new UiPreferencesStore();
        _chrome = new StudioChromeHelper(this, RootGrid, TitleBarDragRegion);
        _chrome.ApplyThemeAndChrome(PreferencesStore.Load().Theme);
        Palette.AvailableCommandKinds = CommandAvailabilityCatalog.All
            .Where(static entry => entry.IsServable)
            .Select(static entry => entry.CommandKind)
            .ToArray();
        Closed += OnClosed;
        ShowWelcome();
    }

    /// <summary>The store of this client's own view preferences (TA §57.6).</summary>
    public UiPreferencesStore PreferencesStore { get; }

    /// <summary>The identity of the open project, or null when none is open.</summary>
    public string? OpenProjectScope => _openProject?.Id;

    /// <summary>
    /// Sizes the window in physical pixels for the current display scale. It
    /// runs after <c>Activate()</c> so the XAML root reports its rasterization
    /// scale (design skill §2.3).
    /// </summary>
    public void ApplyInitialWindowSize() => _chrome.ApplyInitialDpiSafeSize();

    /// <summary>The loaded project catalog, created on first use.</summary>
    public async Task<ProjectCatalog> GetCatalogAsync()
    {
        _catalog ??= await ProjectCatalog.LoadAsync(ProjectCatalog.DefaultDirectory);
        return _catalog;
    }

    /// <summary>Show the welcome, create, and open surfaces.</summary>
    public void ShowWelcome()
    {
        _openProject = null;
        UpdateBreadcrumb();
        RootFrame.Navigate(typeof(Views.WelcomePage), this, MotionHelper.PageTransition());
    }

    /// <summary>Show the workspace surface for an opened project.</summary>
    /// <param name="project">The project to open.</param>
    public void ShowWorkspace(ProjectRecord project)
    {
        ArgumentNullException.ThrowIfNull(project);
        _openProject = project;
        UpdateBreadcrumb();
        RootFrame.Navigate(typeof(Views.WorkspacePage), project, MotionHelper.PageTransition());
    }

    /// <summary>
    /// Show the settings surface. It keeps the open project, so leaving
    /// settings returns to the workspace that was open.
    /// </summary>
    public void ShowSettings()
    {
        if (RootFrame.CurrentSourcePageType == typeof(Views.SettingsPage))
        {
            return;
        }

        RootFrame.Navigate(typeof(Views.SettingsPage), this, MotionHelper.PageTransition());
    }

    /// <summary>
    /// The connection condition a page states for itself, from the facts this
    /// window owns: the persistent banner it opens when the supervisor drops, and
    /// whether the shell session it holds is still connected. A surface that reads
    /// only local preferences and the command table is stale or offline exactly
    /// when this window has already reported one of those conditions.
    /// </summary>
    public Views.PageConnectionState SurfaceConnectionState =>
        ConnectionBar.IsOpen
            ? Views.PageConnectionState.Offline
            : _shellSession is { IsConnected: false }
                ? Views.PageConnectionState.Stale(
                    "The shell session is no longer connected, so every supervisor value this window read earlier is the last one observed.")
                : Views.PageConnectionState.Connected;

    /// <summary>
    /// Leave settings by stepping back through the navigation history, so the
    /// surface the user came from is restored rather than rebuilt. Focus
    /// returns to the settings button that opened the surface.
    /// </summary>
    public void LeaveSettings()
    {
        if (RootFrame.CanGoBack)
        {
            RootFrame.GoBack();
        }
        else if (_openProject is { } project)
        {
            UpdateBreadcrumb();
            RootFrame.Navigate(typeof(Views.WorkspacePage), project, MotionHelper.PageTransition());
        }
        else
        {
            ShowWelcome();
        }

        SettingsButton.Focus(FocusState.Keyboard);
    }

    /// <summary>
    /// Applies a theme preference to the window. The system theme stays the
    /// default, and Windows high contrast is honoured rather than overridden.
    /// </summary>
    /// <param name="theme">SYSTEM, LIGHT, or DARK.</param>
    public void ApplyTheme(string theme) => _chrome.ApplyThemeAndChrome(theme);

    /// <summary>
    /// Returns the shell's supervisor session for the open project, connecting
    /// on first use. Surfaces use it for commands that are bound to a project
    /// but need no task context.
    /// </summary>
    /// <param name="cancellationToken">Cancels the connect.</param>
    /// <returns>The connected session.</returns>
    /// <exception cref="InvalidOperationException">No project is open.</exception>
    public async Task<SupervisorSession> GetShellSessionAsync(CancellationToken cancellationToken)
    {
        if (_openProject is not { } project)
        {
            throw new InvalidOperationException(
                "Open a project first: the supervisor binds every command to one project.");
        }

        if (_shellSession is { IsConnected: true } session
            && string.Equals(_shellSessionScope, project.Id, StringComparison.Ordinal))
        {
            return session;
        }

        await DisposeShellSessionAsync().ConfigureAwait(true);
        var connected = new SupervisorSession();
        await connected.ConnectAndOpenAsync(project.Id, cancellationToken).ConfigureAwait(true);
        _shellSession = connected;
        _shellSessionScope = project.Id;
        return connected;
    }

    /// <summary>Cancels the shell session's supervision of the open project.</summary>
    /// <returns>A task that completes when the connection is closed.</returns>
    public async Task DisposeShellSessionAsync()
    {
        var session = _shellSession;
        _shellSession = null;
        _shellSessionScope = null;
        if (session is not null)
        {
            await session.DisposeAsync().ConfigureAwait(true);
        }
    }

    /// <summary>
    /// Re-runs the connection for the open project. The workspace surface owns
    /// its own connect loop, so the shell re-enters it with the same project:
    /// the page then reconnects with its bounded retries, and the connection
    /// banner clears only after that connect reports success.
    /// </summary>
    public void RetryConnection()
    {
        if (_openProject is not { } project)
        {
            ReportNotice("No project is open, so there is no supervisor connection to retry.");
            return;
        }

        ReportNotice($"Retrying the connection to the local supervisor for '{project.Name}'.");
        RootFrame.Navigate(typeof(Views.WorkspacePage), project, MotionHelper.PageTransition());
    }

    /// <summary>Show a recoverable error without changing project state.</summary>
    /// <param name="message">The safe message to show.</param>
    public void ReportError(string message)
    {
        ErrorBar.Message = message;
        ErrorBar.IsOpen = true;
    }

    /// <summary>Show a plain, non-error notice, such as a command there was nothing to send.</summary>
    /// <param name="message">The safe message to show.</param>
    public void ReportNotice(string message)
    {
        NoticeBar.Message = message;
        NoticeBar.IsOpen = true;
    }

    /// <summary>
    /// Show the persistent banner that reports a dropped supervisor
    /// connection. It stays open until a reconnect succeeds.
    /// </summary>
    /// <param name="message">The typed code and safe message to display.</param>
    public void ShowSupervisorConnectionLost(string message)
    {
        ConnectionBar.Message = message;
        ConnectionBar.IsOpen = true;
    }

    /// <summary>Clear the supervisor connection banner after a successful reconnect.</summary>
    public void ClearSupervisorConnectionLost()
    {
        ConnectionBar.IsOpen = false;
        ConnectionBar.Message = string.Empty;
    }

    /// <summary>Releases the chrome helper, the preference store, and the shell session.</summary>
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        _disposed = true;
        Closed -= OnClosed;
        _chrome.Dispose();
        PreferencesStore.Dispose();
        var session = _shellSession;
        _shellSession = null;
        _shellSessionScope = null;
        if (session is not null)
        {
            _ = DisposeSessionAsync(session);
        }

        GC.SuppressFinalize(this);
    }

    private static async Task DisposeSessionAsync(SupervisorSession session) =>
        await session.DisposeAsync().ConfigureAwait(false);

    private void UpdateBreadcrumb()
    {
        if (_openProject is { } project)
        {
            BreadcrumbText.Text = project.Name;
            BreadcrumbPathText.Text = project.RootPath;
            BreadcrumbPathText.Visibility = Visibility.Visible;
            return;
        }

        BreadcrumbText.Text = "No project open";
        BreadcrumbPathText.Text = string.Empty;
        BreadcrumbPathText.Visibility = Visibility.Collapsed;
    }

    private void OnSettingsClicked(object sender, RoutedEventArgs e) => ShowSettings();

    private void OnCommandPaletteClicked(object sender, RoutedEventArgs e) => Palette.Toggle();

    private void OnRetryConnectionClicked(object sender, RoutedEventArgs e) => RetryConnection();

    private async void OnPaletteCommandInvoked(object? sender, CommandPaletteInvokedEventArgs e)
    {
        if (e is null)
        {
            return;
        }

        if (!CommandAvailabilityCatalog.IsServable(e.CommandKind))
        {
            ReportNotice(
                $"The supervisor does not serve '{e.CommandKind}' in this build, so nothing was sent.");
            return;
        }

        switch (e.CommandKind)
        {
            case "project.open":
                await RunProjectCommandAsync(reconnect: false);
                break;
            case "connection.reconnect":
                await RunProjectCommandAsync(reconnect: true);
                break;
            default:
                // The remaining kinds act on a task, a preview, or a worker the
                // workspace owns. The shell has no such target, so it says where
                // the command is sent instead of sending it against a guess.
                ReportNotice(
                    $"'{e.CommandKind}' is sent from the workspace, which holds the task or preview it acts on. Open the project and choose the action on that surface.");
                break;
        }
    }

    /// <summary>
    /// Opens or reconnects the open project through the shell session. Both
    /// kinds need only a project identity, which the shell holds.
    /// </summary>
    private async Task RunProjectCommandAsync(bool reconnect)
    {
        if (_openProject is not { } project)
        {
            ReportNotice("Open a project first: the supervisor binds every command to one project.");
            return;
        }

        if (_busy)
        {
            ReportNotice("A supervisor command is already running.");
            return;
        }

        _busy = true;
        CommandPaletteButton.IsEnabled = false;
        try
        {
            var session = await GetShellSessionAsync(CancellationToken.None).ConfigureAwait(true);
            if (reconnect)
            {
                await session.ReconnectAsync(project.Id, CancellationToken.None).ConfigureAwait(true);
                ClearSupervisorConnectionLost();
                ReportNotice($"Reconnected to the local supervisor for '{project.Name}'.");
            }
            else
            {
                var snapshot = await session.OpenProjectAsync(project.Id, CancellationToken.None).ConfigureAwait(true);
                ReportNotice(
                    $"The supervisor opened '{project.Name}' at projection revision {snapshot.ProjectionRevision}.");
            }
        }
        catch (SupervisorCommandException ex)
        {
            ReportError($"The supervisor refused the command ({ex.Code}): {ex.Message}");
        }
        catch (SupervisorCommandNotServedException ex)
        {
            ReportNotice("The supervisor does not serve that command in this build: " + ex.Reason);
        }
        catch (Exception ex) when (ex is IOException or TimeoutException or InvalidDataException
            or InvalidOperationException or UnauthorizedAccessException)
        {
            ShowSupervisorConnectionLost("The local supervisor could not be reached: " + ex.Message);
        }
        finally
        {
            _busy = false;
            CommandPaletteButton.IsEnabled = true;
        }
    }

    private void OnClosed(object sender, WindowEventArgs args) => Dispose();
}
