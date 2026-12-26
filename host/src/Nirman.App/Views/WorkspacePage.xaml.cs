using System.Diagnostics.CodeAnalysis;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Navigation;
using Nirman.App.Controls;
using Nirman.App.Helpers;
using Nirman.App.Presentation;
using Nirman.App.Services;
using Nirman.Core;
using Nirman.Ipc;
using Windows.System;
using Windows.UI.Core;

namespace Nirman.App.Views;

/// <summary>
/// The flagship workspace surface: a three-pane IDE whose left rail is the
/// files, task and checkpoint tree, whose workbench holds the chat, composer and
/// the editor, diff, evidence, validation and build tabs, and whose primary
/// stage is the live Android preview.
/// <para>
/// The page renders supervisor projections and sends supervisor commands
/// (AGENTS.md §3, §8). It holds no lifecycle, policy, evidence, preview, or
/// completion authority, never paints a frame without a complete frame stamp,
/// and never represents an unserved command as a success.
/// </para>
/// </summary>
[SuppressMessage(
    "Design",
    "CA1001:Types that own disposable fields should be disposable",
    Justification = "The page disposes its cancellation sources and supervisor session when it leaves the frame; WinUI pages are not disposable.")]
public sealed partial class WorkspacePage : Page
{
    private static readonly TimeSpan[] ConnectBackoff =
    [
        TimeSpan.FromMilliseconds(400),
        TimeSpan.FromMilliseconds(900),
    ];

    private static readonly string[] SkippedDirectoryNames = [".git", ".vs", "bin", "obj", "node_modules"];

    private const int MaxDisplayCharacters = 6000;
    private const int MaxListedFileEntries = 2000;
    private const int MaxListedDirectoryDepth = 12;
    private const long MaxDisplayedFileBytes = 512 * 1024;
    private const double LogsExpandedHeight = 190;
    private const double MinRailWidth = 200;
    private const double MinStageWidth = 280;
    private const double MaxStageWidth = 640;
    private const double MinWorkbenchWidth = 420;
    private const double CompactBreakpoint = 1160;
    private const double RailDrawerWidth = 280;

    private readonly LogBuffer _log = new(500);
    private readonly List<SupervisorTaskSummary> _tasks = [];
    private readonly Dictionary<string, TaskStatePresentation> _taskStates = new(StringComparer.Ordinal);
    private readonly List<ChatTurn> _turns = [];
    private readonly HashSet<string> _expandedFiles = new(StringComparer.OrdinalIgnoreCase);

    private ChatTranscript _chat = new();
    private SupervisorSession? _session;
    private SupervisorEventSubscription? _subscription;
    private CancellationTokenSource? _lifetime;
    private CancellationTokenSource? _pollLoop;
    private Task? _eventLoop;
    private MainWindow? _shell;
    private IReadOnlyList<FileTreeNode> _fileTree = [];
    private Type? _nextPageType;
    private ProjectRecord? _project;
    private bool _frameHooked;
    private bool _frameNavigatedHooked;
    private ulong _localTurnSequence;
    private ulong _projectionRevision;
    private string _projectScope = string.Empty;
    private string _workspaceRoot = string.Empty;
    private string? _selectedTaskId;
    private string? _previewId;
    private PreviewTruthState? _previewTruth;
    private ContinuityReadout? _continuity;
    private RuntimeTelemetry? _telemetry;
    private readonly Dictionary<string, ApprovalBinding> _approvalBindings = new(StringComparer.Ordinal);
    private ActionCenterState _actionCenter = new(0, []);
    private PreviewStartRequest? _previewStartRequest;
    private PreviewAuthorityState? _previewAuthority;
    private string? _previewStartMissing;
    private EvidenceChainView? _evidenceView;
    private WorkspaceRailMode _railMode = WorkspaceRailMode.Files;
    private WorkspaceDisclosure _disclosure = WorkspaceDisclosure.Calm;
    private string _taskSignature = string.Empty;
    private ulong _evidenceSequence;
    private ulong _previewSequence;
    private bool _connected;
    private bool _busy;
    private bool _logsOverride;
    private bool _railDrawerOpen;
    private bool _compact;
    private string _decisionSignature = string.Empty;
    private DispatcherTimer? _elapsedTimer;
    private DateTimeOffset? _connectedAt;

    /// <summary>Creates the page and seeds its view controls.</summary>
    public WorkspacePage()
    {
        InitializeComponent();

        RailTabs.ItemsSource = new[] { "Files", "Tasks", "Checkpoints" };
        RailTabs.SelectedIndex = 0;
        DisclosureTabs.ItemsSource = new[] { "Calm", "Inspect", "Developer" };
        DisclosureTabs.SelectedIndex = 0;
        CompareTabs.ItemsSource = new[] { "Off", "Curtain", "Onion skin", "Side by side" };
        CompareTabs.SelectedIndex = 0;
        LogLevelCombo.ItemsSource = LogBuffer.Levels;
        LogLevelCombo.SelectedIndex = 1;

        PreviewStage.SetNotice(
            "No preview frame",
            "No frame has been observed for this project. Start a task and connect the managed Android emulator to see the running application here.");
        PreviewStage.SetTransport(
            swapChainAttached: false,
            "the supervisor does not serve preview.start in this build, so no swap chain is attached");
        PreviewStage.SetTruth(token: null, meaning: string.Empty, revision: null, connectionState: "not requested");
        PreviewStage.SetComparisonMode(PreviewComparisonMode.Off);

        EditorViewer.ShowEmpty(
            "No file selected",
            "Select a file in the Files rail to inspect it. The viewer is read-only and never writes to the workspace.");
        DiffViewer.ShowEmpty(
            "No diff is projected",
            "A diff appears when the supervisor commits a change to this workspace. No change is projected in this build yet.");
        EvidenceChain.ShowEmpty("No evidence chain is projected by this build yet.");

        SizeChanged += OnPageSizeChanged;
        Unloaded += OnPageUnloaded;
        ActionsFlyout.Opening += OnActionsFlyoutOpening;
        ScreensFlyout.Opening += OnScreensFlyoutOpening;
        ApplyLogsVisibility();

        var elapsed = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        elapsed.Tick += (_, _) => RefreshStatusStrip();
        elapsed.Start();
        _elapsedTimer = elapsed;

        // Stop and Reconnect live in the Actions menu, so their registry keys
        // (Alt+T, Alt+R) are page accelerators rather than control access keys.
        var stopKey = new KeyboardAccelerator { Key = VirtualKey.T, Modifiers = VirtualKeyModifiers.Menu };
        stopKey.Invoked += async (_, args) =>
        {
            args.Handled = true;
            await InvokeStopAsync();
        };
        RootLayout.KeyboardAccelerators.Add(stopKey);

        var reconnectKey = new KeyboardAccelerator { Key = VirtualKey.R, Modifiers = VirtualKeyModifiers.Menu };
        reconnectKey.Invoked += async (_, args) =>
        {
            args.Handled = true;
            await ConnectAsync(reconnect: true);
        };
        RootLayout.KeyboardAccelerators.Add(reconnectKey);
    }

    private CancellationToken Lifetime => _lifetime?.Token ?? CancellationToken.None;

    /// <inheritdoc />
    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (Frame is { } frame && !_frameHooked)
        {
            frame.Navigating += OnFrameNavigating;
            _frameHooked = true;
        }

        if (Frame is { } navigatedFrame && !_frameNavigatedHooked)
        {
            navigatedFrame.Navigated += OnFrameNavigated;
            _frameNavigatedHooked = true;
        }

        if (e.Parameter is not ProjectRecord project)
        {
            return;
        }

        // NavigationCacheMode keeps this page alive across a settings round
        // trip. Returning to the same project resumes the subscription instead
        // of dropping and rebuilding a live supervisor session.
        if (string.Equals(_projectScope, project.Id, StringComparison.Ordinal) && _session is not null)
        {
            _shell = App.MainWindow as MainWindow;
            ProjectNameText.Text = project.Name;
            ProjectPathText.Text = project.RootPath;
            if (_session.IsConnected)
            {
                SetConnected(true);
                StartEventLoop();
                RefreshStatusStrip();
            }
            else
            {
                _ = ConnectAsync(reconnect: true);
            }

            return;
        }

        InitializeForProject(project);
    }

    /// <inheritdoc />
    protected override void OnNavigatedFrom(NavigationEventArgs e)
    {
        base.OnNavigatedFrom(e);

        // Leaving for Settings or a specialist screen keeps the session and
        // lifetime alive: the workspace is cached, and those pages are handed
        // this same session so their commands stay attributed to the project.
        if (_nextPageType is not null && _nextPageType != typeof(WelcomePage))
        {
            StopEventLoop();
            return;
        }

        StopEventLoop();
        _lifetime?.Cancel();
        _lifetime?.Dispose();
        _lifetime = null;
        var session = _session;
        _session = null;
        _subscription = null;
        if (session is not null)
        {
            _ = session.DisposeAsync().AsTask();
        }
    }

    private void OnFrameNavigating(object sender, NavigatingCancelEventArgs e) => _nextPageType = e.SourcePageType;

    private void OnPageUnloaded(object sender, RoutedEventArgs e) => StopEventLoop();

    private void InitializeForProject(ProjectRecord project)
    {
        StopEventLoop();
        _shell = App.MainWindow as MainWindow;
        var previous = _session;
        _session = null;
        _subscription = null;
        if (previous is not null)
        {
            _ = previous.DisposeAsync().AsTask();
        }

        _lifetime?.Dispose();
        _lifetime = new CancellationTokenSource();

        _project = project;
        _projectScope = project.Id;
        _workspaceRoot = project.RootPath;
        ProjectNameText.Text = project.Name;
        ProjectPathText.Text = project.RootPath;
        ProjectDirBox.Text = project.RootPath;
        AutomationProperties.SetName(ProjectNameText, "Project " + project.Name);

        _tasks.Clear();
        _taskStates.Clear();
        _expandedFiles.Clear();
        _turns.Clear();
        _chat = new ChatTranscript();
        _localTurnSequence = 0;
        _selectedTaskId = null;
        _previewId = null;
        _previewTruth = null;
        _continuity = null;
        _telemetry = null;
        _actionCenter = new ActionCenterState(0, []);
        _approvalBindings.Clear();
        _previewStartRequest = null;
        _previewAuthority = null;
        _previewStartMissing = null;
        _evidenceView = null;
        _projectionRevision = 0;
        _taskSignature = string.Empty;
        _evidenceSequence = 0;
        _previewSequence = 0;
        _connectedAt = null;
        _log.Clear();

        AppendTurn(ChatTurn.SystemKind, "Workspace opened. The supervisor owns task, preview, and evidence state; this window displays its projections.");
        AddLog("INFO", "shell", $"Workspace opened for '{project.Name}'.");

        UpdateDecisionCenter(_actionCenter);
        RefreshStatusStrip();
        UpdateControls();
        RefreshRail();
        _ = LoadFilesAsync();
        _ = ConnectAsync(reconnect: false);
    }

    // ----- connection -----------------------------------------------------

    private async Task ConnectAsync(bool reconnect)
    {
        SetBusy(true);
        ConnectionStripText.Text = reconnect ? "Connection: reconnecting" : "Connection: connecting";
        ShowStatus(
            reconnect ? "Reconnecting to the local supervisor…" : "Connecting to the local supervisor…",
            InfoBarSeverity.Informational,
            open: true);
        try
        {
            for (var attempt = 0; ; attempt++)
            {
                try
                {
                    _session ??= new SupervisorSession();

                    // The durable cursor is the reconnect contract (BS §76.3):
                    // the session replays from the sequence this client
                    // acknowledged, never from zero.
                    var snapshot = reconnect
                        ? await _session.ReconnectAsync(_projectScope, Lifetime)
                        : await _session.ConnectAndOpenAsync(_projectScope, Lifetime);
                    ApplySnapshot(snapshot);
                    SetConnected(true);
                    ConnectionStripText.Text = "Connection: connected";
                    ShowStatus("Connected to the local supervisor.", InfoBarSeverity.Success, open: false);
                    AddLog("INFO", "supervisor", "Connected to the local supervisor.");
                    AppendTurn(ChatTurn.SystemKind, $"Connected to the local supervisor at projection revision {snapshot.ProjectionRevision}.");
                    _shell?.ClearSupervisorConnectionLost();
                    StartEventLoop();
                    return;
                }
                catch (OperationCanceledException)
                {
                    return;
                }
                catch (SupervisorCommandException ex)
                {
                    SetConnected(false);
                    ConnectionStripText.Text = "Connection: supervisor error";
                    var failure = SupervisorSession.DescribeFailure(ex);
                    ShowStatus(failure.DisplayText, InfoBarSeverity.Error, open: true);
                    AddLog("ERROR", "supervisor", failure.DisplayText);
                    AppendTurn(ChatTurn.ErrorKind, failure.DisplayText);
                    return;
                }
                catch (SupervisorHandshakeException ex)
                {
                    SetConnected(false);
                    ConnectionStripText.Text = "Connection: refused";
                    var failure = SupervisorSession.DescribeFailure(ex);
                    ShowStatus(failure.DisplayText, InfoBarSeverity.Error, open: true);
                    AddLog("ERROR", "supervisor", failure.DisplayText);
                    AppendTurn(ChatTurn.ErrorKind, failure.DisplayText);
                    return;
                }
                catch (Exception ex) when (IsRetryableTransport(ex) && attempt < ConnectBackoff.Length)
                {
                    SetConnected(false);
                    ConnectionStripText.Text = "Connection: waiting for supervisor";
                    ShowStatus(
                        $"Waiting for the local supervisor… retry {attempt + 1} of {ConnectBackoff.Length}.",
                        InfoBarSeverity.Informational,
                        open: true);
                    try
                    {
                        await _session!.DisconnectAsync();
                        await Task.Delay(ConnectBackoff[attempt], Lifetime);
                    }
                    catch (OperationCanceledException)
                    {
                        return;
                    }
                    catch (Exception disconnectFailure) when (IsTransportFailure(disconnectFailure))
                    {
                        // The half-open connection could not be closed; the next
                        // attempt still creates a fresh one.
                    }
                }
                catch (Exception ex) when (IsTransportFailure(ex))
                {
                    var failure = SupervisorSession.DescribeFailure(ex);
                    SetConnected(false);
                    ConnectionStripText.Text = "Connection: supervisor offline";
                    ShowStatus(failure.DisplayText, InfoBarSeverity.Warning, open: true);
                    AddLog("WARNING", "supervisor", failure.DisplayText);
                    _shell?.ShowSupervisorConnectionLost(failure.DisplayText + " Select Retry to try again.");
                    return;
                }
                catch (Exception ex) when (ex is InvalidDataException or JsonException)
                {
                    SetConnected(false);
                    ConnectionStripText.Text = "Connection: unreadable reply";
                    ShowStatus(
                        "The supervisor reply could not be read: " + ex.Message,
                        InfoBarSeverity.Error,
                        open: true);
                    AddLog("ERROR", "supervisor", "The supervisor reply could not be read: " + ex.Message);
                    return;
                }
            }
        }
        finally
        {
            SetBusy(false);
        }
    }

    private async Task RunCommandAsync(
        Func<SupervisorSession, CancellationToken, Task> command,
        Action<string>? onFailure = null)
    {
        var session = _session;
        if (session is null || !session.IsConnected)
        {
            ShowStatus("The supervisor is not connected. Select Retry first.", InfoBarSeverity.Warning, open: true);
            onFailure?.Invoke("The supervisor is not connected. Select Retry first.");
            return;
        }

        SetBusy(true);
        try
        {
            await command(session, Lifetime);
        }
        catch (OperationCanceledException)
        {
            // The page is closing; there is nothing to show.
        }
        catch (SupervisorCommandNotServedException ex)
        {
            ShowStatus("Unavailable: " + ex.Reason, InfoBarSeverity.Warning, open: true);
            AddLog("WARNING", "supervisor", $"'{ex.CommandKind}' is not served: {ex.Reason}");
            onFailure?.Invoke(ex.Reason);
        }
        catch (SupervisorCommandException ex)
        {
            var failure = SupervisorSession.DescribeFailure(ex);
            var retryHint = ex.Retryable ? " You can retry this command." : string.Empty;
            ShowStatus(failure.DisplayText + retryHint, InfoBarSeverity.Error, open: true);
            AddLog("ERROR", "supervisor", failure.DisplayText + retryHint);
            onFailure?.Invoke(failure.DisplayText);
        }
        catch (Exception ex) when (IsTransportFailure(ex))
        {
            OnConnectionLost(ex);
            onFailure?.Invoke(SupervisorSession.DescribeFailure(ex).DisplayText);
        }
        catch (Exception ex) when (ex is InvalidDataException or JsonException)
        {
            ShowStatus("The supervisor reply could not be read: " + ex.Message, InfoBarSeverity.Error, open: true);
            AddLog("ERROR", "supervisor", "The supervisor reply could not be read: " + ex.Message);
            onFailure?.Invoke("The supervisor reply could not be read.");
        }
        finally
        {
            SetBusy(false);
        }
    }

    private void OnConnectionLost(Exception exception)
    {
        var failure = SupervisorSession.DescribeFailure(exception);
        SetConnected(false);
        ConnectionStripText.Text = "Connection: supervisor offline";
        ShowStatus(failure.DisplayText, InfoBarSeverity.Warning, open: true);
        AddLog("WARNING", "supervisor", failure.DisplayText);
        _shell?.ShowSupervisorConnectionLost(failure.DisplayText + " Select Retry to try again.");
        StopEventLoop();
    }

    // ----- durable event subscription (FE-13) ------------------------------

    /// <summary>
    /// Starts the durable event subscription. Tasks, continuity, evidence and
    /// preview truth are driven from replayed events, not from ad-hoc reads.
    /// </summary>
    private void StartEventLoop()
    {
        StopEventLoop();
        if (_session is not { IsConnected: true })
        {
            return;
        }

        _pollLoop = CancellationTokenSource.CreateLinkedTokenSource(Lifetime);
        _subscription = _session.SubscribeEvents(_projectScope);
        var token = _pollLoop.Token;
        _eventLoop = _subscription.RunAsync(OnPollAsync, TimeSpan.FromSeconds(1), token);
        _ = ObserveEventLoopAsync(_eventLoop, token);
    }

    private void StopEventLoop()
    {
        var loop = _pollLoop;
        _pollLoop = null;
        if (loop is not null)
        {
            loop.Cancel();
            loop.Dispose();
        }

        _eventLoop = null;
    }

    private async Task ObserveEventLoopAsync(Task loop, CancellationToken token)
    {
        try
        {
            await loop;
        }
        catch (OperationCanceledException)
        {
            // Expected when the page stops polling.
        }
        catch (Exception ex) when (!token.IsCancellationRequested && IsTransportFailure(ex))
        {
            OnConnectionLost(ex);
        }
    }

    private Task OnPollAsync(EventSubscriptionPoll poll)
    {
        if (_subscription is not { } subscription)
        {
            return Task.CompletedTask;
        }

        if (poll.Problem is { Length: > 0 } problem)
        {
            AddLog("WARNING", "events", problem);
            if (poll.IsStale)
            {
                ShowStatus(problem, InfoBarSeverity.Warning, open: true);
            }
        }

        RefreshConnectionBand();

        var projections = subscription.Projections;
        ApplyTaskProjection(projections);
        ApplyDecisionProjection(projections);
        ApplyContinuity(projections);
        ApplyEvidence(projections);
        ApplyPreview(projections);
        ApplyTelemetry(projections);

        _projectionRevision = projections.Cursor;
        RefreshStatusStrip();
        return Task.CompletedTask;
    }

    private void ApplyTaskProjection(EventProjectionReducer projections)
    {
        var states = projections.TaskStates;
        var signature = string.Join(
            '|',
            states.OrderBy(pair => pair.Key, StringComparer.Ordinal)
                .Select(pair => pair.Key + ":" + pair.Value.Token));
        if (string.Equals(signature, _taskSignature, StringComparison.Ordinal))
        {
            return;
        }

        _taskSignature = signature;
        foreach (var (taskId, presentation) in states)
        {
            _taskStates[taskId] = presentation;
            var index = _tasks.FindIndex(task => string.Equals(task.TaskId, taskId, StringComparison.Ordinal));
            if (index >= 0)
            {
                if (!string.Equals(_tasks[index].State, presentation.Token, StringComparison.Ordinal))
                {
                    _tasks[index] = _tasks[index] with { State = presentation.Token };
                }
            }
            else
            {
                _tasks.Add(new SupervisorTaskSummary(taskId, presentation.Token, 0, string.Empty));
            }
        }

        if (_railMode == WorkspaceRailMode.Tasks)
        {
            RefreshRail();
        }

        UpdateSelectedTaskDetail();
        UpdateControls();
    }

    /// <summary>
    /// Reads the approval cards the supervisor projected. A card is shown only
    /// when its projection carries all five required fields, and the displayed
    /// list advances by projection revision.
    /// </summary>
    private void ApplyDecisionProjection(EventProjectionReducer projections)
    {
        var candidates = new List<ActionCenterCard>();
        foreach (var kind in new[] { EventProjectionKind.Continuity, EventProjectionKind.Tasks })
        {
            if (projections.LatestPayload(kind) is not { ValueKind: JsonValueKind.Object } payload
                || !payload.TryGetProperty("approvals", out var approvals)
                || approvals.ValueKind != JsonValueKind.Array)
            {
                continue;
            }

            foreach (var element in approvals.EnumerateArray())
            {
                var identity = ReadString(element, "id") ?? ReadString(element, "decisionId");
                if (string.IsNullOrWhiteSpace(identity))
                {
                    AddLog("WARNING", "decisions", "An approval projection carried no identity and is not shown.");
                    continue;
                }

                var read = ActionCenterProjection.Read(element, identity);
                if (read.Card is { } card)
                {
                    candidates.Add(card);
                    _approvalBindings[card.CardId] = new ApprovalBinding(
                        ReadString(element, "requestId") ?? identity,
                        ReadString(element, "boundActionHash") ?? ReadString(element, "actionHash"));
                }

                foreach (var problem in read.Problems)
                {
                    AddLog("WARNING", "decisions", problem);
                }
            }

            break;
        }

        var state = ActionCenterProjection.Apply(_actionCenter, _projectionRevision, candidates, out var problems);
        foreach (var problem in problems)
        {
            AddLog("WARNING", "decisions", problem);
        }

        UpdateDecisionCenter(state);
    }

    /// <summary>
    /// Reads the supervisor's continuity record from the durable continuity
    /// projection. The dimensions are the record's own; when the record does
    /// not carry them the readout says so instead of assuming health.
    /// </summary>
    private void ApplyContinuity(EventProjectionReducer projections)
    {
        if (projections.LatestPayload(EventProjectionKind.Continuity) is not { } payload
            || payload.ValueKind != JsonValueKind.Object
            || !(payload.TryGetProperty("continuityId", out _)
                || payload.TryGetProperty("aggregateState", out _)
                || payload.TryGetProperty("continuityDimensions", out _)))
        {
            _continuity = null;
            RenderContinuityUnknown();
            return;
        }

        if (!ContinuityProjection.TryRead(payload, completionAgrees: false, out var readout, out var error)
            || readout is null)
        {
            _continuity = null;
            RenderContinuityUnknown();
            AddLog("WARNING", "continuity", error ?? "The continuity record could not be read.");
            return;
        }

        _continuity = readout;
        var detail = readout.Detail;
        if (readout.ReportedAggregateState is { } reported)
        {
            detail += $" Reported aggregate: {reported}.";
        }

        if (readout.UnrecognizedTokens.Count > 0)
        {
            detail += " Unrecognized tokens: " + string.Join(", ", readout.UnrecognizedTokens) + ".";
        }

        ContinuityBar.Title = readout.TextLabel;
        ContinuityBar.Message = detail;
        ContinuityBar.Severity = SeverityClass.ToInfoBarSeverity(SeverityClass.ForContinuity(readout));
        ContinuityDimensionsText.Text = "Dimensions: " + readout.Dimensions.Summary;
        ContinuityDimensionsText.Visibility = _disclosure == WorkspaceDisclosure.Calm
            ? Visibility.Collapsed
            : Visibility.Visible;
        AutomationProperties.SetName(ContinuityBar, "Background continuity: " + readout.TextLabel);
    }

    private void RenderContinuityUnknown()
    {
        ContinuityBar.Title = "Continuity unknown";
        ContinuityBar.Message = _connected
            ? "No continuity record has been projected by the supervisor yet."
            : "This window is not connected to the supervisor. Background work is not reported as stopped; reconnect to see the current state.";
        ContinuityBar.Severity = _connected ? InfoBarSeverity.Informational : InfoBarSeverity.Warning;
        ContinuityDimensionsText.Visibility = Visibility.Collapsed;
        AutomationProperties.SetName(ContinuityBar, "Background continuity: " + ContinuityBar.Title);
    }

    private void ApplyEvidence(EventProjectionReducer projections)
    {
        if (projections.LatestPayload(EventProjectionKind.Evidence) is not { } payload)
        {
            if (_evidenceSequence != 0)
            {
                EvidenceChain.ShowEmpty("The evidence projection has no event for this project yet.");
            }

            return;
        }

        var bucket = projections.Buckets.First(entry => entry.Kind == EventProjectionKind.Evidence);
        if (bucket.LastSequence == _evidenceSequence)
        {
            return;
        }

        _evidenceSequence = bucket.LastSequence;
        var element = payload;
        if (payload.ValueKind == JsonValueKind.Object
            && payload.TryGetProperty("steps", out var steps))
        {
            element = steps;
        }

        var read = EvidenceChainProjection.Read(element, out var problems);
        foreach (var problem in problems)
        {
            AddLog("WARNING", "evidence", problem);
        }

        if (read.Count == 0)
        {
            EvidenceChain.ShowEmpty(
                "The supervisor projected an evidence payload that carries no readable stage.");
            return;
        }

        _evidenceView = EvidenceChainProjection.Build(read);
        EvidenceChain.Render(_evidenceView);
    }

    private void ApplyPreview(EventProjectionReducer projections)
    {
        ApplyPreviewTruth(projections);
        UpdatePreviewControls();
    }

    private void ApplyPreviewTruth(EventProjectionReducer projections)
    {
        if (projections.LatestPayload(EventProjectionKind.Preview) is not { } payload
            || payload.ValueKind != JsonValueKind.Object)
        {
            _previewAuthority = null;
            RenderPreviewTruth();
            return;
        }

        // The transport line states what the preview authority reported. A
        // payload that carries no token leaves it unknown, which is said plainly
        // rather than defaulted to a healthy state.
        var authorityToken = ReadString(payload, "previewAuthorityState") ?? ReadString(payload, "authorityState");
        _previewAuthority = PreviewAuthorityStates.IsKnown(authorityToken)
            ? PreviewAuthorityProjection.Project(authorityToken)
            : null;

        var bucket = projections.Buckets.First(entry => entry.Kind == EventProjectionKind.Preview);
        if (bucket.LastSequence == _previewSequence)
        {
            return;
        }

        _previewSequence = bucket.LastSequence;
        var previewId = ReadString(payload, "previewId") ?? "preview";
        var label = ReadString(payload, "truthLabel") ?? ReadString(payload, "label");
        if (label is null)
        {
            RenderPreviewTruth();
            return;
        }

        var revision = payload.TryGetProperty("revision", out var revisionElement)
            && revisionElement.TryGetUInt64(out var parsedRevision)
                ? parsedRevision
                : bucket.LastSequence;
        var update = new PreviewTruthUpdate(
            previewId,
            revision,
            label,
            ReadString(payload, "detail") ?? PreviewTruthProjection.Describe(label),
            bucket.LastSequence);
        var outcome = PreviewTruthProjection.Apply(_previewTruth, update, out var next);
        if (outcome == PreviewTruthApplyOutcome.Quarantined)
        {
            AddLog("WARNING", "preview", $"A conflicting preview truth update at revision {revision} was not applied.");
        }

        _previewTruth = next;
        _previewId = next?.PreviewId;
        RenderPreviewTruth();
    }

    private void RenderPreviewTruth()
    {
        var connection = _connected ? "connected to the supervisor" : "disconnected";
        if (_previewTruth is { } truth)
        {
            PreviewStage.SetTruth(truth.Label, truth.Meaning, truth.Revision, connection);
        }
        else
        {
            PreviewStage.SetTruth(token: null, meaning: string.Empty, revision: null, connectionState: connection);
        }
    }

    private void ApplyTelemetry(EventProjectionReducer projections)
    {
        RuntimeTelemetry? telemetry = null;
        foreach (var kind in new[] { EventProjectionKind.Tasks, EventProjectionKind.Continuity, EventProjectionKind.Workers })
        {
            if (projections.LatestPayload(kind) is { ValueKind: JsonValueKind.Object } payload
                && payload.TryGetProperty("telemetry", out var element)
                && element.ValueKind == JsonValueKind.Object)
            {
                telemetry = TelemetryProjection.Read(element);
                break;
            }
        }

        _telemetry = telemetry;
    }

    // ----- projections and rendering --------------------------------------

    private void ApplySnapshot(SupervisorProjectSnapshot snapshot)
    {
        _projectionRevision = snapshot.ProjectionRevision;
        _tasks.Clear();
        _tasks.AddRange(snapshot.Tasks);
        foreach (var task in snapshot.Tasks)
        {
            _taskStates[task.TaskId] = TaskStateProjection.Project(task.State);
        }

        if (_selectedTaskId is not null && _tasks.All(task => !string.Equals(task.TaskId, _selectedTaskId, StringComparison.Ordinal)))
        {
            _selectedTaskId = null;
        }

        EventText.Text = snapshot.EventRange is { } range
            ? $"Replayed {range.FromSequence}–{range.ToSequence}"
            : "No events replayed";
        AddLog(
            "INFO",
            "supervisor",
            $"Projection revision {snapshot.ProjectionRevision}; {snapshot.Tasks.Count} task(s).");
        RefreshRail();
        UpdateSelectedTaskDetail();
        UpdateControls();
        RefreshStatusStrip();
    }

    private void MergeTask(SupervisorTaskSummary task)
    {
        var index = _tasks.FindIndex(candidate => string.Equals(candidate.TaskId, task.TaskId, StringComparison.Ordinal));
        if (index >= 0)
        {
            _tasks[index] = task;
        }
        else
        {
            _tasks.Add(task);
        }

        _taskStates[task.TaskId] = TaskStateProjection.Project(task.State);
        _selectedTaskId = task.TaskId;
        _taskSignature = string.Empty;
        AddLog("INFO", "task", $"{task.TaskId} is {task.State} at revision {task.Revision}.");
        RefreshRail();
        UpdateSelectedTaskDetail();
        UpdateControls();
    }

    private SupervisorTaskSummary? SelectedTask() =>
        _selectedTaskId is null
            ? null
            : _tasks.FirstOrDefault(task => string.Equals(task.TaskId, _selectedTaskId, StringComparison.Ordinal));

    private TaskStatePresentation? SelectedTaskState() =>
        _selectedTaskId is not null && _taskStates.TryGetValue(_selectedTaskId, out var presentation)
            ? presentation
            : null;

    private void UpdateSelectedTaskDetail()
    {
        var selected = SelectedTask();
        if (selected is null)
        {
            AutomationProperties.SetName(RailTree, $"Workspace rail, {_railMode}.");
            ApplyTaskStatePill(null);
            return;
        }

        var presentation = TaskStateProjection.Project(selected.State);
        AutomationProperties.SetName(
            RailTree,
            $"Workspace rail, {_railMode}. Selected task {selected.TaskId}: {presentation.TextLabel}.");
        ApplyTaskStatePill(presentation);
    }

    /// <summary>
    /// Shows the selected task's canonical state as a pill, tinted by the views'
    /// severity class so a paused task and a requested cancellation read neutral
    /// rather than as information or as a fault. The token text is always present,
    /// so the state never depends on the tint.
    /// </summary>
    /// <param name="presentation">The projected state, or null when no task is selected.</param>
    private void ApplyTaskStatePill(TaskStatePresentation? presentation)
    {
        if (presentation is null)
        {
            TaskStatePill.Visibility = Visibility.Collapsed;
            return;
        }

        TaskStatePill.Token = presentation.Token;
        TaskStatePill.Tone = SeverityClass.ToPillTone(SeverityClass.ForTaskState(presentation));
        TaskStatePill.Visibility = Visibility.Visible;
    }

    private void RefreshRail()
    {
        RailTabs.SelectedIndex = _railMode switch
        {
            WorkspaceRailMode.Tasks => 1,
            WorkspaceRailMode.Checkpoints => 2,
            _ => 0,
        };
        RailTitleText.Text = _railMode switch
        {
            WorkspaceRailMode.Tasks => "Tasks",
            WorkspaceRailMode.Checkpoints => "Checkpoints",
            _ => "Files",
        };
        RailCountText.Text = _railMode switch
        {
            WorkspaceRailMode.Tasks => _tasks.Count.ToString(CultureInfo.InvariantCulture),
            WorkspaceRailMode.Checkpoints => "0",
            _ => _fileTree.Count.ToString(CultureInfo.InvariantCulture),
        };
        FileFilterBox.Visibility = _railMode == WorkspaceRailMode.Files ? Visibility.Visible : Visibility.Collapsed;

        var nodes = new List<TreeViewNode>();
        if (_railMode == WorkspaceRailMode.Files)
        {
            var filtered = FileTreeProjection.Filter(_fileTree, FileFilterBox?.Text);
            foreach (var node in filtered)
            {
                nodes.Add(BuildFileNode(node));
            }

            RailEmptyText.Text = _fileTree.Count == 0
                ? "No files are listed yet. The workspace listing appears when the project folder opens."
                : "No file matches this filter.";
        }
        else if (_railMode == WorkspaceRailMode.Tasks)
        {
            foreach (var task in _tasks
                .OrderByDescending(task => task.Revision)
                .ThenBy(task => task.TaskId, StringComparer.Ordinal))
            {
                var presentation = TaskStateProjection.Project(task.State);
                var item = new WorkspaceTreeItem(
                    task.TaskId,
                    task.TaskId,
                    presentation.DisplayName,
                    "\uE9D5",
                    $"Task {task.TaskId}: {presentation.TextLabel}. Revision {task.Revision}. {task.Reason}",
                    WorkspaceRailMode.Tasks);
                nodes.Add(new TreeViewNode { Content = item, IsExpanded = false });
            }

            RailEmptyText.Text = "No tasks yet. Starting a task adds it here.";
        }
        else
        {
            RailEmptyText.Text = "No checkpoint projection is served by this build, so no checkpoint is listed.";
        }

        RailTree.RootNodes.Clear();
        foreach (var node in nodes)
        {
            RailTree.RootNodes.Add(node);
        }

        RailEmptyText.Visibility = nodes.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private TreeViewNode BuildFileNode(FileTreeNode node)
    {
        var icon = FileIconHelper.ForPath(node.Path, node.IsDirectory);
        var meta = node.IsDirectory ? node.KindLabel : string.Empty;
        var item = new WorkspaceTreeItem(
            node.Path,
            node.Name,
            meta,
            icon.Glyph,
            $"{node.KindLabel} {node.Name}",
            WorkspaceRailMode.Files);
        var treeNode = new TreeViewNode
        {
            Content = item,
            IsExpanded = _expandedFiles.Contains(node.Path),
        };
        foreach (var child in node.Children)
        {
            treeNode.Children.Add(BuildFileNode(child));
        }

        return treeNode;
    }

    private void UpdateRevisionViews()
    {
        var text = "rev " + _projectionRevision.ToString(CultureInfo.InvariantCulture);
        RevisionPillText.Text = text;
        RevisionStripText.Text = text;
    }

    private void SetConnected(bool connected)
    {
        _connected = connected;
        RefreshConnectionBand();
        if (connected && _connectedAt is null)
        {
            _connectedAt = DateTimeOffset.UtcNow;
        }

        if (!connected)
        {
            _connectedAt = null;
            RenderContinuityUnknown();
            RenderPreviewTruth();
        }

        UpdateControls();
        RefreshStatusStrip();
    }

    /// <summary>
    /// The connection condition this window observes, in the vocabulary a page
    /// states for itself: offline outranks a withheld stream.
    /// </summary>
    /// <returns>The condition to show on this page and hand to a specialist page.</returns>
    private PageConnectionState CurrentConnectionState() =>
        PageConnectionState.ForSurface(
            _connected,
            _subscription?.IsStale == true,
            _subscription?.Projections.StaleReason);

    /// <summary>
    /// States the workspace's own connection condition, so the surface never
    /// reads as live while the stream is withheld or the supervisor is unreachable.
    /// </summary>
    private void RefreshConnectionBand() => ConnectionBand.State = CurrentConnectionState();

    private void SetBusy(bool busy)
    {
        _busy = busy;
        BusyRing.IsActive = busy;
        UpdateControls();
    }

    /// <summary>
    /// Applies the honest enablement of every command on the page. A command the
    /// supervisor does not serve is disabled with its reason, never attempted.
    /// </summary>
    private void UpdateControls()
    {
        var ready = _connected && !_busy;
        var selected = SelectedTask();
        var state = SelectedTaskState();
        var hasWorkspace = !string.IsNullOrWhiteSpace(_workspaceRoot);
        var hasTask = selected is not null;

        ApplyAvailability(StartTaskButton, "task.start", "Starting a task", ready);
        ApplyAvailability(PauseButton, "task.pause", "Pausing the task", ready && state?.CanPause == true);
        ApplyAvailability(ResumeButton, "task.resume", "Resuming the task", ready && state?.CanResume == true);
        ApplyAvailability(CancelButton, "task.cancel", "Cancelling the task", ready && state?.CanCancel == true);

        // Stop ends any active task, even when the selection is elsewhere; it
        // lives in the Actions menu, and its entry is gated there (BS §4.6).
        var anyActive = _taskStates.Values.Any(presentation => presentation.CanCancel);

        UpdatePreviewControls();

        ApplyAvailability(SendInstructionButton, "task.submit_instruction", "Sending an instruction", ready && hasTask);

        var toolsReady = ready && hasWorkspace && hasTask;
        ProgramBox.IsEnabled = ready;
        ArgsBox.IsEnabled = ready;
        ApplyAvailability(RunValidationButton, "validation.run", "Running validation", toolsReady);
        ProjectDirBox.IsEnabled = ready;
        GradleBox.IsEnabled = ready;
        BuildTasksBox.IsEnabled = ready;
        ApplyAvailability(BuildApkButton, "artifact.build", "Building the APK", toolsReady);

        ComposerBox.IsEnabled = ready;

        UpdateToolHints(hasWorkspace, hasTask);
        UpdateActionsMenu(ready, anyActive);
        UpdateDecisionCenter(_actionCenter);
        UpdateRevisionViews();
    }

    /// <summary>
    /// Whether the supervisor projects a preview identity the authority has not
    /// stopped. A <c>LOST</c> or <c>BLOCKED</c> preview is not running.
    /// </summary>
    private bool PreviewRunning =>
        _previewId is not null && _previewAuthority?.IsStopped != true;

    /// <summary>
    /// Refreshes only the preview transport line and the Start/Stop pair, so a
    /// preview event updates them without recomputing every command on the page.
    /// </summary>
    private void UpdatePreviewControls()
    {
        var ready = _connected && !_busy;
        var previewRunning = PreviewRunning;
        RefreshPreviewRequest();
        ApplyAvailability(
            StartPreviewButton,
            "preview.start",
            "Starting the preview",
            ready && _previewStartRequest is not null && !previewRunning);
        if (_previewStartMissing is { Length: > 0 } previewMissing)
        {
            AutomationProperties.SetHelpText(
                StartPreviewButton,
                "Unavailable: " + previewMissing + ". The preview stays disabled rather than previewing an unidentified build.");
        }

        ApplyAvailability(StopPreviewButton, "preview.stop", "Stopping the preview", ready && previewRunning);
        if (previewRunning)
        {
            AutomationProperties.SetHelpText(
                StartPreviewButton,
                "A preview is already running for this project. Stop it before starting another.");
        }

        ApplyPreviewPrimaryAction(previewRunning);

        var previewReason = CommandAvailabilityCatalog.UnavailableReason("preview.start");
        PreviewAvailabilityText.Text = _previewAuthority is { } authority
            ? PreviewAuthorityProjection.Caption(authority.Token, PresentationSurfaceName, FrameTransportName)
            : previewReason is null
                ? "No preview authority state is projected yet. The stage shows only what the supervisor observed; "
                    + "the truth label states the rest."
                : "Preview is unavailable in this build: " + previewReason + ".";
    }

    /// <summary>
    /// Makes exactly one of the preview pair primary: Start preview while no
    /// preview is running, Stop preview while one is. The pair stays mutually
    /// exclusive through <see cref="ApplyAvailability"/>; only the emphasis
    /// follows which of the two the user can take next.
    /// </summary>
    /// <param name="previewRunning">Whether a preview identity is running.</param>
    private void ApplyPreviewPrimaryAction(bool previewRunning)
    {
        if (Application.Current is not { } application
            || !application.Resources.TryGetValue("NirmanPrimaryButtonStyle", out var primaryValue)
            || primaryValue is not Style primary
            || !application.Resources.TryGetValue("NirmanSubtleButtonStyle", out var subtleValue)
            || subtleValue is not Style subtle)
        {
            return;
        }

        StartPreviewButton.Style = previewRunning ? subtle : primary;
        StopPreviewButton.Style = previewRunning ? primary : subtle;
    }

    /// <summary>
    /// Enables a control only when the supervisor serves its command, and states
    /// the supervisor's own reason when it does not.
    /// </summary>
    private static void ApplyAvailability(Button button, string commandKind, string verbPhrase, bool enabledWhenReady)
    {
        var availability = CommandAvailabilityCatalog.Resolve(commandKind);
        if (availability is null || !availability.IsServable)
        {
            var reason = availability?.Reason ?? "this build does not serve the command";
            button.IsEnabled = false;
            ToolTipService.SetToolTip(button, $"{verbPhrase} is unavailable: {reason}");
            AutomationProperties.SetHelpText(button, "Unavailable: " + reason);
            return;
        }

        button.IsEnabled = enabledWhenReady;
        ToolTipService.SetToolTip(button, verbPhrase + ".");
        AutomationProperties.SetHelpText(button, string.Empty);
    }

    private void UpdateToolHints(bool hasWorkspace, bool hasTask)
    {
        string? reason = null;
        if (!_connected)
        {
            reason = "Reconnect to the local supervisor first.";
        }
        else if (!hasWorkspace)
        {
            reason = "Open a project workspace first.";
        }
        else if (!hasTask)
        {
            reason = "Select a task in the Tasks rail first.";
        }

        if (reason is null)
        {
            ValidationHintText.Text = "Validation runs in the open workspace for the selected task.";
            BuildHintText.Text = "The build runs in the project directory for the selected task.";
        }
        else
        {
            ValidationHintText.Text = reason;
            BuildHintText.Text = reason;
        }
    }

    private void UpdateActionsMenu(bool ready, bool anyActive)
    {
        var available = 0;
        if (ready && anyActive)
        {
            available++;
        }

        if (!_busy)
        {
            available++;
        }

        if (ready && _previewStartRequest is not null)
        {
            available++;
        }

        if (ready
            && _previewId is not null
            && _previewTruth?.CanShowAsCurrent == true
            && CommandAvailabilityCatalog.IsServable("preview.promote"))
        {
            available++;
        }

        available += 2;
        if (_compact)
        {
            available++;
        }

        ActionsButton.Content = $"Actions ({available.ToString(CultureInfo.InvariantCulture)})";
        AutomationProperties.SetName(ActionsButton, $"More workspace actions, {available} available");
    }

    private void BuildActionItems(bool ready, bool anyActive)
    {
        ActionsFlyout.Items.Clear();
        var enabled = 0;

        var stopServed = CommandAvailabilityCatalog.IsServable("task.cancel");
        var stop = new MenuFlyoutItem
        {
            Text = "Stop task",
            IsEnabled = ready && anyActive && stopServed,
        };
        if (!stopServed)
        {
            AutomationProperties.SetHelpText(
                stop,
                "Unavailable: " + (CommandAvailabilityCatalog.UnavailableReason("task.cancel") ?? "this build does not serve the command"));
        }

        stop.Click += async (_, _) => await StopActiveTaskAsync();
        if (stop.IsEnabled)
        {
            enabled++;
        }

        ActionsFlyout.Items.Add(stop);

        var reconnect = new MenuFlyoutItem { Text = "Reconnect", IsEnabled = !_busy };
        reconnect.Click += async (_, _) => await ConnectAsync(reconnect: true);
        if (reconnect.IsEnabled)
        {
            enabled++;
        }

        ActionsFlyout.Items.Add(reconnect);

        var reload = new MenuFlyoutItem
        {
            Text = "Reload preview",
            IsEnabled = ready && _previewStartRequest is not null && !PreviewRunning,
        };
        reload.Click += (_, _) => SendPreviewCommand("preview.start");
        if (!reload.IsEnabled)
        {
            AutomationProperties.SetHelpText(
                reload,
                "Unavailable: " + (CommandAvailabilityCatalog.UnavailableReason("preview.start") ?? "this build does not serve the command"));
        }

        ActionsFlyout.Items.Add(reload);

        var promote = new MenuFlyoutItem
        {
            Text = "Promote preview",
            IsEnabled = ready
                && _previewId is not null
                && _previewTruth?.CanShowAsCurrent == true
                && CommandAvailabilityCatalog.IsServable("preview.promote"),
        };
        promote.Click += (_, _) => SendPreviewCommand("preview.promote");
        if (!promote.IsEnabled)
        {
            AutomationProperties.SetHelpText(
                promote,
                "Promote needs a current observed preview. "
                    + (CommandAvailabilityCatalog.UnavailableReason("preview.promote") ?? string.Empty));
        }

        ActionsFlyout.Items.Add(promote);
        ActionsFlyout.Items.Add(new MenuFlyoutSeparator());

        var showLogs = new MenuFlyoutItem { Text = _logsOverride ? "Hide logs" : "Show logs" };
        showLogs.Click += (_, _) => ToggleLogs();
        ActionsFlyout.Items.Add(showLogs);
        enabled++;

        var refresh = new MenuFlyoutItem { Text = "Refresh files" };
        refresh.Click += async (_, _) => await LoadFilesAsync();
        ActionsFlyout.Items.Add(refresh);
        enabled++;

        if (_compact)
        {
            var rail = new MenuFlyoutItem { Text = "Show files rail" };
            rail.Click += (_, _) => ToggleRailDrawer();
            ActionsFlyout.Items.Add(rail);
            enabled++;
        }

        _ = enabled;
    }

    private async Task InvokeStopAsync()
    {
        if (!CommandAvailabilityCatalog.IsServable("task.cancel"))
        {
            ShowStatus(
                "Stopping is unavailable: " + (CommandAvailabilityCatalog.UnavailableReason("task.cancel") ?? "this build does not serve the command"),
                InfoBarSeverity.Warning,
                open: true);
            return;
        }

        if (!_connected || _busy)
        {
            ShowStatus("Reconnect to the local supervisor before stopping a task.", InfoBarSeverity.Warning, open: true);
            return;
        }

        await StopActiveTaskAsync();
    }

    private void RefreshStatusStrip()
    {
        ConnectionStripText.Text = _connected ? "Connection: connected" : "Connection: disconnected";

        var providerMode = ReadProviderMode();
        ProviderStripText.Text = "Provider mode: " + (providerMode ?? "unreported");

        SurfaceStripText.Text = "Surface: WRITEABLE_BITMAP";
        var workers = _telemetry?.ActiveWorkers;
        WorkersStripText.Text = workers is { } count
            ? $"Workers: {count.ToString(CultureInfo.InvariantCulture)} active"
            : "Workers: unreported";

        var elapsed = _connectedAt is { } started
            ? TelemetryProjection.FormatElapsed(DateTimeOffset.UtcNow - started)
            : "00s";
        ElapsedStripText.Text = "Elapsed " + elapsed;

        UpdateRevisionViews();
    }

    private string? ReadProviderMode()
    {
        if (_continuity is null)
        {
            return null;
        }

        var provider = _continuity.Dimensions.ProviderAvailabilityState;
        return provider == ContinuityDimensions.Unreported ? null : provider;
    }

    private void ShowStatus(string message, InfoBarSeverity severity, bool open)
    {
        StatusBar.Severity = severity;
        StatusBar.Title = severity switch
        {
            InfoBarSeverity.Error => "Supervisor error",
            InfoBarSeverity.Warning => "Supervisor unavailable",
            InfoBarSeverity.Success => "Supervisor",
            _ => "Supervisor status",
        };
        StatusBar.Message = message;
        StatusBar.IsOpen = open;
    }

    /// <summary>The surface the stage presents through, as the caption names it.</summary>
    private const string PresentationSurfaceName = "WRITEABLE_BITMAP";

    /// <summary>The frame path the stage reads; nothing is connected in this build.</summary>
    private const string FrameTransportName = "none observed";

    /// <summary>The registration an approval projection carries for one card.</summary>
    /// <param name="RequestId">The approval request identity the answer must name.</param>
    /// <param name="BoundActionHash">The bound action fingerprint the answer must echo, when projected.</param>
    private sealed record ApprovalBinding(string RequestId, string? BoundActionHash);

    // ----- chat and logs --------------------------------------------------

    /// <summary>
    /// Appends one chat turn. The transcript reducer enforces sequence order, so
    /// a turn is never shown out of order; the page's own turns are ordered here.
    /// </summary>
    private void AppendTurn(string kind, string text, ActionCenterCard? approval = null)
    {
        var turn = new ChatTurn(
            "turn-" + (_localTurnSequence + 1).ToString(CultureInfo.InvariantCulture),
            _localTurnSequence + 1,
            kind,
            text,
            approval,
            DateTimeOffset.Now);
        if (_chat.Apply(turn) != ChatApplyOutcome.Applied)
        {
            return;
        }

        _localTurnSequence++;
        _turns.Add(turn);
        ChatList.ItemsSource = _turns.ToList();
        if (_turns.Count > 0)
        {
            ChatList.ScrollIntoView(_turns[^1]);
        }
    }

    private void AddLog(string level, string source, string message)
    {
        _log.Append(level, source, message);
        RefreshLogs();
    }

    private void RefreshLogs()
    {
        if (LogList is null)
        {
            return;
        }

        var level = LogLevelCombo?.SelectedItem as string;
        var query = LogFilterBox?.Text;
        LogList.ItemsSource = _log.Filter(level, query).Select(entry => entry.Text).ToList();
    }

    private void UpdateDecisionCenter(ActionCenterState state)
    {
        var signature = string.Join(
            '|',
            state.Cards.Select(card => card.CardId + ":" + card.Operation));
        if (string.Equals(signature, _decisionSignature, StringComparison.Ordinal)
            && DecisionStack.Children.Count == state.Cards.Count)
        {
            _actionCenter = state;
            DecisionExpander.Header = $"Decisions ({state.BadgeCount.ToString(CultureInfo.InvariantCulture)})";
            DecisionEmptyText.Visibility = state.BadgeCount == 0 ? Visibility.Visible : Visibility.Collapsed;
            return;
        }

        _decisionSignature = signature;
        _actionCenter = state;
        DecisionExpander.Header = $"Decisions ({state.BadgeCount.ToString(CultureInfo.InvariantCulture)})";
        AutomationProperties.SetName(
            DecisionExpander,
            $"Action Center decisions: {state.BadgeLabel}");
        DecisionEmptyText.Text = state.BadgeCount == 0
            ? "No decisions are waiting."
            : state.BadgeLabel + ".";
        DecisionEmptyText.Visibility = state.BadgeCount == 0 ? Visibility.Visible : Visibility.Collapsed;

        DecisionStack.Children.Clear();
        var resolveServable = CommandAvailabilityCatalog.IsServable("decision.resolve");
        var commandReason = CommandAvailabilityCatalog.UnavailableReason("decision.resolve");
        foreach (var card in state.Cards)
        {
            // decision.resolve must echo the bound action fingerprint the card was
            // rendered at; without it the answer cannot be bound, so the choices
            // stay disabled and say which projection is missing.
            var bound = _approvalBindings.TryGetValue(card.CardId, out var binding)
                && binding.BoundActionHash is { Length: > 0 };
            var reason = !resolveServable
                ? commandReason
                : bound
                    ? null
                    : "The approval projection does not carry the bound action fingerprint this build must "
                        + "echo back, so the decision cannot be answered until the supervisor projects it.";
            var view = new WorkspaceActionCenterCard();
            view.SetCard(card, expiresAt: null, resolveServable && bound, reason);
            view.ChoiceRequested += OnDecisionChoiceRequested;
            DecisionStack.Children.Add(view);
        }
    }

    private async void OnDecisionChoiceRequested(object? sender, DecisionChoiceRequestedEventArgs e)
    {
        if (!_approvalBindings.TryGetValue(e.CardId, out var binding)
            || binding.BoundActionHash is not { Length: > 0 })
        {
            ShowStatus(
                "This decision cannot be answered yet: the approval projection did not carry the bound action fingerprint.",
                InfoBarSeverity.Warning,
                open: true);
            return;
        }

        var resolution = new DecisionResolution(
            binding.RequestId,
            binding.BoundActionHash,
            _actionCenter.ProjectionRevision,
            e.Choice);
        await RunCommandAsync(async (session, token) =>
        {
            await session.ResolveDecisionAsync(_projectScope, resolution, token);
            AddLog("INFO", "decisions", $"Decision {e.CardId} answered: {e.Choice}.");
            AppendTurn(ChatTurn.SystemKind, $"Decision {e.CardId} answered: {e.Choice.Replace('_', ' ').ToLowerInvariant()}.");
        });
    }

    // ----- files and editor ------------------------------------------------

    private async Task LoadFilesAsync()
    {
        if (string.IsNullOrWhiteSpace(_workspaceRoot))
        {
            return;
        }

        try
        {
            var root = _workspaceRoot;
            var paths = await Task.Run(() => EnumerateWorkspace(root, Lifetime), Lifetime);
            _fileTree = FileTreeProjection.Build(root, paths, out var problems);
            foreach (var problem in problems)
            {
                AddLog("WARNING", "files", problem);
            }

            AddLog("INFO", "files", $"Listed {paths.Count} workspace entries.");
            if (_railMode == WorkspaceRailMode.Files)
            {
                RefreshRail();
            }
        }
        catch (OperationCanceledException)
        {
            // The page is closing.
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            AddLog("ERROR", "files", ex.Message);
            RailEmptyText.Text = "The workspace could not be listed: " + ex.Message;
            RailEmptyText.Visibility = Visibility.Visible;
        }
    }

    /// <summary>
    /// Lists the workspace breadth-first under hard bounds. Reparse points are
    /// skipped so a link cannot loop the walk, and generated or tool directories
    /// are excluded from display.
    /// </summary>
    private static List<string> EnumerateWorkspace(string root, CancellationToken cancellationToken)
    {
        var results = new List<string>();
        var pending = new Queue<(string Path, int Depth)>();
        pending.Enqueue((root, 0));
        while (pending.Count > 0 && results.Count < MaxListedFileEntries)
        {
            cancellationToken.ThrowIfCancellationRequested();
            var (directory, depth) = pending.Dequeue();
            string[] entries;
            try
            {
                entries = [.. Directory.EnumerateFileSystemEntries(directory)];
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
            {
                continue;
            }

            foreach (var entry in entries)
            {
                if (results.Count >= MaxListedFileEntries)
                {
                    break;
                }

                FileAttributes attributes;
                try
                {
                    attributes = File.GetAttributes(entry);
                }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
                {
                    continue;
                }

                if ((attributes & FileAttributes.ReparsePoint) != 0
                    || (attributes & FileAttributes.System) != 0)
                {
                    continue;
                }

                var isDirectory = (attributes & FileAttributes.Directory) != 0;
                if (isDirectory && SkippedDirectoryNames.Contains(
                    Path.GetFileName(entry), StringComparer.OrdinalIgnoreCase))
                {
                    continue;
                }

                results.Add(entry);
                if (isDirectory && depth < MaxListedDirectoryDepth)
                {
                    pending.Enqueue((entry, depth + 1));
                }
            }
        }

        return results;
    }

    private async Task LoadFileAsync(FileTreeNode node)
    {
        WorkbenchTabs.SelectedIndex = 0;
        try
        {
            var length = new FileInfo(node.Path).Length;
            if (length > MaxDisplayedFileBytes)
            {
                EditorViewer.ShowEmpty(
                    node.Path,
                    $"The file is {length.ToString(CultureInfo.InvariantCulture)} bytes; files over "
                        + $"{MaxDisplayedFileBytes.ToString(CultureInfo.InvariantCulture)} bytes are not displayed.");
                return;
            }

            var text = await File.ReadAllTextAsync(node.Path, Lifetime);
            EditorViewer.ShowFile(node.Path, text.Contains('\0') ? "(binary file; not displayed)" : text);
        }
        catch (OperationCanceledException)
        {
            // The page is closing.
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            EditorViewer.ShowEmpty(node.Path, "The file could not be read: " + ex.Message);
            AddLog("ERROR", "files", ex.Message);
        }
    }

    // ----- commands -------------------------------------------------------

    private async void OnStartTaskClicked(object sender, RoutedEventArgs e) => await StartTaskAsync();

    private async Task StartTaskAsync()
    {
        var goal = ComposerBox.Text.Trim();
        if (goal.Length == 0)
        {
            ShowStatus("Describe what Nirman should build first.", InfoBarSeverity.Warning, open: true);
            ComposerBox.Focus(FocusState.Programmatic);
            return;
        }

        await RunCommandAsync(async (session, token) =>
        {
            var result = await session.StartTaskAsync(_projectScope, goal, token);

            // The composer is cleared only once the supervisor accepted the
            // goal, so a refused command never loses the user's text.
            ComposerBox.Text = string.Empty;
            MergeTask(result.Task);
            _projectionRevision = result.ProjectionRevision;
            var presentation = TaskStateProjection.Project(result.Task.State);
            AppendTurn(ChatTurn.UserKind, goal);
            AppendTurn(ChatTurn.AssistantKind, $"Task {result.Task.TaskId} is {presentation.DisplayName}. {presentation.Description}");
            ShowStatus(
                $"Task {result.Task.TaskId} is {presentation.DisplayName}.",
                SeverityClass.ToInfoBarSeverity(SeverityClass.ForTaskState(presentation)),
                open: true);
        });
    }

    private async void OnPauseClicked(object sender, RoutedEventArgs e) => await SendTaskCommandAsync("task.pause");

    private async void OnResumeClicked(object sender, RoutedEventArgs e) => await SendTaskCommandAsync("task.resume");

    private async void OnCancelClicked(object sender, RoutedEventArgs e) => await SendTaskCommandAsync("task.cancel");

    private async Task StopActiveTaskAsync()
    {
        var target = SelectedTask() is { } selected && TaskStateProjection.Project(selected.State).CanCancel
            ? selected
            : _tasks.FirstOrDefault(task => TaskStateProjection.Project(task.State).CanCancel);
        if (target is null)
        {
            ShowStatus("No active task to stop.", InfoBarSeverity.Warning, open: true);
            return;
        }

        _selectedTaskId = target.TaskId;
        await SendTaskCommandAsync("task.cancel");
    }

    private async Task SendTaskCommandAsync(string commandKind)
    {
        var taskId = _selectedTaskId;
        if (taskId is null)
        {
            ShowStatus("Select a task in the Tasks rail first.", InfoBarSeverity.Warning, open: true);
            return;
        }

        await RunCommandAsync(async (session, token) =>
        {
            var result = await session.SendTaskCommandAsync(commandKind, _projectScope, taskId, token);
            MergeTask(result.Task);
            _projectionRevision = result.ProjectionRevision;
            var presentation = TaskStateProjection.Project(result.Task.State);
            ShowStatus(
                $"{commandKind}: {result.Task.TaskId} is {presentation.DisplayName}.",
                SeverityClass.ToInfoBarSeverity(SeverityClass.ForTaskState(presentation)),
                open: true);
        });
    }

    private async void OnSendInstructionClicked(object sender, RoutedEventArgs e)
    {
        var taskId = _selectedTaskId;
        var text = ComposerBox.Text.Trim();
        if (taskId is null || text.Length == 0)
        {
            ShowStatus("Select a task and describe the instruction first.", InfoBarSeverity.Warning, open: true);
            return;
        }

        await RunCommandAsync(async (session, token) =>
        {
            await session.SubmitInstructionAsync(_projectScope, taskId, text, token);
            AppendTurn(ChatTurn.UserKind, text);
            ComposerBox.Text = string.Empty;
        });
    }

    private void SendPreviewCommand(string commandKind)
    {
        if (!CommandAvailabilityCatalog.IsServable(commandKind))
        {
            ShowStatus(
                "Preview is unavailable: " + CommandAvailabilityCatalog.UnavailableReason(commandKind),
                InfoBarSeverity.Warning,
                open: true);
            return;
        }

        if (_selectedTaskId is not { } taskId)
        {
            ShowStatus("Select a task before asking for its preview.", InfoBarSeverity.Warning, open: true);
            return;
        }

        switch (commandKind)
        {
            case "preview.stop":
                _ = RunCommandAsync(async (session, token) =>
                {
                    await session.StopPreviewAsync(
                        _projectScope,
                        new PreviewStopRequest(taskId, _previewId),
                        token);
                    AddLog("INFO", "preview", $"Preview stop requested for {taskId}.");
                });
                break;

            case "preview.promote":
                if (_previewTruth is not { } truth || truth.Revision == 0)
                {
                    ShowStatus(
                        "Promotion needs a preview revision the supervisor reported; none is projected yet.",
                        InfoBarSeverity.Warning,
                        open: true);
                    return;
                }

                var promotion = new PreviewPromotionRequest(
                    taskId,
                    truth.PreviewId,
                    BuildPromotionProfile());
                _ = RunCommandAsync(async (session, token) =>
                {
                    await session.PromotePreviewAsync(_projectScope, promotion, token);
                    AddLog("INFO", "preview", $"Preview promotion requested for {taskId} at revision {truth.Revision}.");
                });
                break;

            default:
                if (string.IsNullOrWhiteSpace(_workspaceRoot))
                {
                    ShowStatus(
                        "Open a workspace before starting a preview: preview.start requires the authorized workspaceRoot.",
                        InfoBarSeverity.Warning,
                        open: true);
                    return;
                }

                if (_previewStartRequest is not { } start)
                {
                    ShowStatus(
                        "Starting a preview needs the build's revision identity, which this build does not project yet: "
                            + (_previewStartMissing ?? "the preview projection carries no revision identity"),
                        InfoBarSeverity.Warning,
                        open: true);
                    return;
                }

                _ = RunCommandAsync(async (session, token) =>
                {
                    await session.StartPreviewAsync(_projectScope, start, token);
                    AddLog("INFO", "preview", $"Preview start requested for {taskId} at revision {start.Identity.PreviewRevisionId}.");
                });
                break;
        }
    }

    /// <summary>
    /// The required-evidence profile a promotion must satisfy, filled only from
    /// evidence ids this client actually holds. A category with no projected id
    /// stays empty: the gate applies its own rules, and no evidence is invented
    /// to make a promotion look complete.
    /// </summary>
    private PromotionEvidenceProfile BuildPromotionProfile()
    {
        if (_evidenceView is not { } view)
        {
            return new PromotionEvidenceProfile();
        }

        static List<string>? IdsFor(EvidenceChainView view, EvidenceChainStage stage)
        {
            var ids = view.Steps
                .Where(step => step.Stage == stage && step.Id.Length > 0)
                .Select(step => step.Id)
                .ToList();
            return ids.Count == 0 ? null : ids;
        }

        return new PromotionEvidenceProfile(
            SourceAndAssetIdentity: IdsFor(view, EvidenceChainStage.Observation),
            BuildAndArtifactHash: IdsFor(view, EvidenceChainStage.EvidenceRecord),
            InteractionsAndTests: IdsFor(view, EvidenceChainStage.ValidationResult));
    }

    /// <summary>
    /// Rebuilds the typed <c>preview.start</c> request from the newest preview
    /// projection. The revision identity must be complete; the fields that are
    /// missing name the projection this build still needs, and the control stays
    /// disabled rather than previewing an unidentified build.
    /// </summary>
    private void RefreshPreviewRequest()
    {
        _previewStartRequest = null;
        _previewStartMissing = null;
        if (_selectedTaskId is not { } taskId)
        {
            _previewStartMissing = "no task is selected";
            return;
        }

        var payload = _subscription?.Projections.LatestPayload(EventProjectionKind.Preview);
        string? Field(string name) =>
            payload is { ValueKind: JsonValueKind.Object } element
            && element.TryGetProperty(name, out var value)
            && value.ValueKind == JsonValueKind.String
                ? value.GetString()
                : null;

        var values = new (string Name, string? Value)[]
        {
            ("preview revision", Field("previewRevisionId") ?? _previewId),
            ("project revision", Field("projectRevisionId")),
            ("checkpoint", Field("checkpointId")),
            ("source fingerprint", Field("sourceFingerprint")),
            ("asset-manifest version", Field("assetManifestVersion")),
            ("technology-plan version", Field("technologyPlanVersion")),
            ("Android profile", Field("androidProfile")),
            ("artifact id", Field("artifactId")),
            ("artifact fingerprint", Field("artifactFingerprint")),
            ("build identity", Field("buildIdentity")),
            // `workspaceRoot` is a required PreviewRequest field (nirman-schemas.md
            // §2.63): without an open workspace the request is incomplete, so the
            // control stays unavailable with this reason instead of sending a
            // payload the supervisor refuses.
            ("workspace root", _workspaceRoot),
        };
        var missing = values
            .Where(entry => string.IsNullOrWhiteSpace(entry.Value))
            .Select(entry => entry.Name)
            .ToList();
        if (missing.Count > 0)
        {
            _previewStartMissing = "the preview projection does not carry " + string.Join(", ", missing);
            return;
        }

        _previewStartRequest = new PreviewStartRequest(new PreviewBuildIdentity(
            taskId,
            values[0].Value!,
            Guid.NewGuid().ToString("N"),
            values[1].Value!,
            values[2].Value!,
            values[3].Value!,
            values[4].Value!,
            values[5].Value!,
            values[6].Value!,
            values[7].Value!,
            values[8].Value!,
            values[9].Value!))
        {
            WorkspaceRoot = values[10].Value!,
        };
    }

    private void OnStartPreviewClicked(object sender, RoutedEventArgs e) => SendPreviewCommand("preview.start");

    private void OnStopPreviewClicked(object sender, RoutedEventArgs e) => SendPreviewCommand("preview.stop");

    private async void OnRunValidationClicked(object sender, RoutedEventArgs e)
    {
        var taskId = _selectedTaskId;
        if (taskId is null || string.IsNullOrWhiteSpace(_workspaceRoot))
        {
            ShowStatus("Select a task and open a workspace first.", InfoBarSeverity.Warning, open: true);
            return;
        }

        var program = ProgramBox.Text.Trim();
        if (program.Length == 0)
        {
            ShowStatus("Enter the program to run.", InfoBarSeverity.Warning, open: true);
            ProgramBox.Focus(FocusState.Programmatic);
            return;
        }

        var arguments = ParseArguments(ArgsBox.Text);
        var checkId = CheckIdBox.Text.Trim();
        var planId = PlanIdBox.Text.Trim();
        ValidationSummaryText.Text = "Running…";
        ValidationStdoutText.Text = string.Empty;
        ValidationStderrText.Text = string.Empty;
        ValidationRing.IsActive = true;
        try
        {
            await RunCommandAsync(
                async (session, token) =>
                {
                    var result = await session.RunValidationAsync(
                        _projectScope, _workspaceRoot, taskId, program, arguments,
                        checkId.Length == 0 ? null : checkId,
                        planId.Length == 0 ? null : planId,
                        token);
                    RenderValidation(result);
                },
                failure => ValidationSummaryText.Text = "Validation failed: " + failure);
        }
        finally
        {
            ValidationRing.IsActive = false;
        }
    }

    private async void OnBuildApkClicked(object sender, RoutedEventArgs e)
    {
        var taskId = _selectedTaskId;
        if (taskId is null || string.IsNullOrWhiteSpace(_workspaceRoot))
        {
            ShowStatus("Select a task and open a workspace first.", InfoBarSeverity.Warning, open: true);
            return;
        }

        var projectDir = ProjectDirBox.Text.Trim();
        if (projectDir.Length == 0)
        {
            ShowStatus("Enter the Android project directory.", InfoBarSeverity.Warning, open: true);
            ProjectDirBox.Focus(FocusState.Programmatic);
            return;
        }

        var gradle = GradleBox.Text.Trim();
        var tasks = ParseTasks(BuildTasksBox.Text);
        if (gradle.Length == 0 || tasks.Length == 0)
        {
            ShowStatus("Enter the Gradle executable and at least one task.", InfoBarSeverity.Warning, open: true);
            return;
        }

        BuildSummaryText.Text = "Building…";
        BuildArtifactsText.Text = string.Empty;
        BuildDiagnosticsText.Text = string.Empty;
        BuildRing.IsActive = true;
        try
        {
            await RunCommandAsync(
                async (session, token) =>
                {
                    var result = await session.BuildArtifactAsync(
                        _projectScope, _workspaceRoot, taskId, projectDir, gradle, tasks, token);
                    RenderBuild(result);
                },
                failure => BuildSummaryText.Text = "Build failed: " + failure);
        }
        finally
        {
            BuildRing.IsActive = false;
        }
    }

    private void RenderValidation(SupervisorValidationResult result)
    {
        var exit = result.ExitCode is { } code
            ? "exit code " + code.ToString(CultureInfo.InvariantCulture)
            : "no exit code";
        var duration = result.DurationMilliseconds is { } milliseconds
            ? ", " + milliseconds.ToString(CultureInfo.InvariantCulture) + " ms"
            : string.Empty;
        var timedOut = result.TimedOut ? ", timed out" : string.Empty;
        var bound = result.CheckId is { } checkId
            ? $", check {checkId}" + (result.ValidationPlanId is { } planId ? $" in plan {planId}" : string.Empty)
            : string.Empty;
        var reason = result.ValidationReason is { } validationReason
            ? $", {validationReason}"
            : string.Empty;
        ValidationSummaryText.Text =
            $"Classification: {result.Classification} ({exit}{duration}{timedOut}{bound}{reason})";
        ValidationStdoutText.Text = TruncateForDisplay(result.StandardOutput);
        ValidationStderrText.Text = TruncateForDisplay(result.StandardError);
        var passed = string.Equals(result.Classification, "PASSED", StringComparison.Ordinal);
        AddLog(passed ? "INFO" : "WARNING", "validation", $"Validation {result.Classification} ({exit}{duration}{timedOut}{bound}{reason}).");
        ShowStatus(
            $"Validation {result.Classification}.",
            passed ? InfoBarSeverity.Success : InfoBarSeverity.Warning,
            open: true);
    }

    private void RenderBuild(SupervisorBuildResult result)
    {
        var exit = result.ExitCode is { } code
            ? "exit code " + code.ToString(CultureInfo.InvariantCulture)
            : "no exit code";
        var duration = result.DurationMilliseconds is { } milliseconds
            ? ", " + milliseconds.ToString(CultureInfo.InvariantCulture) + " ms"
            : string.Empty;
        var truncated = result.StandardOutputTruncated || result.StandardErrorTruncated ? ", output truncated" : string.Empty;
        BuildSummaryText.Text = $"Classification: {result.Classification} ({exit}{duration}{truncated})";
        BuildArtifactsText.Text = result.Artifacts.Count == 0
            ? "No artifacts reported."
            : string.Join(
                Environment.NewLine,
                result.Artifacts.Select(artifact =>
                    $"{artifact.RelativePath} ({artifact.Kind}, {artifact.SizeBytes} bytes)"));
        BuildDiagnosticsText.Text = result.Diagnostics.Count == 0
            ? "No diagnostics."
            : string.Join(Environment.NewLine, result.Diagnostics.Select(FormatDiagnostic));
        var succeeded = string.Equals(result.Classification, "SUCCESS", StringComparison.Ordinal);
        AddLog(
            succeeded ? "INFO" : "WARNING",
            "build",
            $"Build {result.Classification} ({exit}{duration}{truncated}); {result.Artifacts.Count} artifact(s).");
        ShowStatus($"Build {result.Classification}.", succeeded ? InfoBarSeverity.Success : InfoBarSeverity.Warning, open: true);
    }

    private static string FormatDiagnostic(SupervisorBuildDiagnostic diagnostic)
    {
        var task = diagnostic.Task is null ? string.Empty : $" [{diagnostic.Task}]";
        var location = diagnostic.File is null
            ? string.Empty
            : $" ({diagnostic.File}"
                + (diagnostic.Line is { } line ? ":" + line.ToString(CultureInfo.InvariantCulture) : string.Empty)
                + (diagnostic.Column is { } column ? ":" + column.ToString(CultureInfo.InvariantCulture) : string.Empty)
                + ")";
        var redacted = diagnostic.Redacted ? " [redacted]" : string.Empty;
        return $"{diagnostic.Kind}{task}: {diagnostic.Message}{location}{redacted}";
    }

    private static string TruncateForDisplay(string text)
    {
        if (string.IsNullOrEmpty(text))
        {
            return "(no output)";
        }

        return text.Length <= MaxDisplayCharacters
            ? text
            : text[..MaxDisplayCharacters]
                + Environment.NewLine
                + $"… output truncated for display ({text.Length - MaxDisplayCharacters} characters not shown).";
    }

    // ----- view events ----------------------------------------------------

    private void OnComposerKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key != VirtualKey.Enter || IsShiftDown())
        {
            return;
        }

        e.Handled = true;
        _ = StartTaskAsync();
    }

    private void OnRailModeChanged(object sender, SegmentedSelectionChangedEventArgs e)
    {
        if (!e.IsUserInitiated)
        {
            return;
        }

        _railMode = e.SelectedIndex switch
        {
            1 => WorkspaceRailMode.Tasks,
            2 => WorkspaceRailMode.Checkpoints,
            _ => WorkspaceRailMode.Files,
        };
        RefreshRail();
    }

    private void OnDisclosureChanged(object sender, SegmentedSelectionChangedEventArgs e)
    {
        _disclosure = e.SelectedIndex switch
        {
            1 => WorkspaceDisclosure.Inspect,
            2 => WorkspaceDisclosure.Developer,
            _ => WorkspaceDisclosure.Calm,
        };

        // Calm hides the logs and the continuity dimensions; Inspect and
        // Developer reveal them. The override still wins until it is cleared.
        ApplyLogsVisibility();
        ContinuityDimensionsText.Visibility = _disclosure == WorkspaceDisclosure.Calm
            ? Visibility.Collapsed
            : Visibility.Visible;
    }

    private void OnCompareChanged(object sender, SegmentedSelectionChangedEventArgs e)
    {
        PreviewStage.SetComparisonMode(e.SelectedIndex switch
        {
            1 => PreviewComparisonMode.CurtainWipe,
            2 => PreviewComparisonMode.OnionSkin,
            3 => PreviewComparisonMode.SideBySide,
            _ => PreviewComparisonMode.Off,
        });
    }

    private void OnRailTreeInvoked(TreeView sender, TreeViewItemInvokedEventArgs args)
    {
        var content = args.InvokedItem is TreeViewNode node ? node.Content : args.InvokedItem;
        if (content is not WorkspaceTreeItem item)
        {
            return;
        }

        if (item.Kind == WorkspaceRailMode.Files)
        {
            if (_fileTree.Count == 0)
            {
                return;
            }

            var path = item.NodeId;
            if (Directory.Exists(path))
            {
                if (!_expandedFiles.Add(path))
                {
                    _expandedFiles.Remove(path);
                }

                RefreshRail();
                return;
            }

            var node2 = FindFileNode(_fileTree, path);
            if (node2 is not null)
            {
                _ = LoadFileAsync(node2);
            }

            return;
        }

        if (item.Kind == WorkspaceRailMode.Tasks)
        {
            _selectedTaskId = item.NodeId;
            UpdateSelectedTaskDetail();
            UpdateControls();
        }
    }

    private static FileTreeNode? FindFileNode(IReadOnlyList<FileTreeNode> nodes, string path)
    {
        foreach (var node in nodes)
        {
            if (string.Equals(node.Path, path, StringComparison.OrdinalIgnoreCase))
            {
                return node;
            }

            if (FindFileNode(node.Children, path) is { } found)
            {
                return found;
            }
        }

        return null;
    }

    private void OnFileFilterChanged(object sender, TextChangedEventArgs e)
    {
        if (_railMode == WorkspaceRailMode.Files && _fileTree.Count > 0)
        {
            RefreshRail();
        }
    }

    private void OnLogLevelChanged(object sender, SelectionChangedEventArgs e) => RefreshLogs();

    private void OnLogFilterChanged(object sender, TextChangedEventArgs e) => RefreshLogs();

    private void OnClearLogClicked(object sender, RoutedEventArgs e)
    {
        _log.Clear();
        RefreshLogs();
    }

    private void OnActionsClicked(object sender, RoutedEventArgs e) =>
        UpdateActionsMenu(_connected && !_busy, _taskStates.Values.Any(presentation => presentation.CanCancel));

    private void OnActionsFlyoutOpening(object? sender, object e) =>
        BuildActionItems(_connected && !_busy, _taskStates.Values.Any(presentation => presentation.CanCancel));

    private void OnScreensClicked(object sender, RoutedEventArgs e)
    {
        // The flyout is built from SpecialistRoutes.All as it opens, so a route's
        // availability always reflects the catalog this build shipped with.
    }

    /// <summary>
    /// Builds one navigation entry per specialist route. An entry whose gating
    /// command this build does not serve is disabled and states the supervisor's
    /// own reason, so a click can never land on a dead surface.
    /// </summary>
    private void OnScreensFlyoutOpening(object? sender, object e)
    {
        ScreensFlyout.Items.Clear();
        foreach (var route in SpecialistRoutes.All)
        {
            var item = new MenuFlyoutItem
            {
                Text = route.Title,
                Tag = route,
                IsEnabled = route.IsEntryAvailable,
            };
            AutomationProperties.SetName(item, route.AccessibleSummary);
            AutomationProperties.SetHelpText(item, route.EntryAvailabilityLabel);
            if (!route.IsEntryAvailable)
            {
                item.Text = route.Title + " (unavailable)";
            }

            item.Click += async (_, _) => await OpenSpecialistAsync(route);
            ScreensFlyout.Items.Add(item);
        }
    }

    private async Task OpenSpecialistAsync(SpecialistRoute route)
    {
        if (Frame is not { } frame)
        {
            return;
        }

        if (!route.IsEntryAvailable)
        {
            ShowStatus(route.EntryAvailabilityLabel, InfoBarSeverity.Warning, open: true);
            return;
        }

        StopEventLoop();

        // Two screens read their parameter, so they arrive already fed rather
        // than blank for one frame: the wizard takes the session, and the task
        // review takes its review record.
        object? parameter = null;
        if (route.PageType == typeof(FirstRunWizard))
        {
            parameter = _session;
        }
        else if (route.PageType == typeof(TaskReview))
        {
            parameter = ReadProjection(EventProjectionKind.Tasks, SpecialistProjectionReader.ReadReview);
        }

        var navigated = frame.Navigate(route.PageType, parameter);
        if (!navigated)
        {
            ShowStatus($"The {route.Title} screen could not be opened.", InfoBarSeverity.Error, open: true);
            await ResumeAfterSpecialistAsync();
            return;
        }

        if (frame.Content is Page page)
        {
            // The page paints its own loading state first and receives its record
            // on the next frame, so the skeleton is what the first frame shows and
            // the record lands in the region the skeleton already occupies.
            if (!DispatcherQueue.TryEnqueue(() =>
                {
                    if (ReferenceEquals(frame.Content, page))
                    {
                        FeedSpecialistPage(page);
                    }
                }))
            {
                FeedSpecialistPage(page);
            }
        }

        AddLog("INFO", "navigation", $"Opened {route.Title} ({route.Section}).");
    }

    /// <summary>
    /// Hands a specialist page the session and the projections the workspace
    /// already holds. A projection it does not have stays absent, so the page
    /// renders its own explicit empty state instead of a guessed record.
    /// </summary>
    private void FeedSpecialistPage(Page page)
    {
        switch (page)
        {
            case DeliveryExport delivery:
                delivery.Attach(_session, _projectScope);
                delivery.SetExportRequest(null);
                delivery.ApplyExport(ReadProjection(EventProjectionKind.Delivery, SpecialistProjectionReader.ReadExport));
                break;

            case DiagnosticsRepair diagnostics:
                diagnostics.Attach(_session, _projectScope);
                diagnostics.ApplyEnvironment(ReadProjection(EventProjectionKind.Continuity, SpecialistProjectionReader.ReadEnvironment));
                break;

            case RecoveryCheckpoints recovery:
                recovery.Attach(_session, _projectScope);
                recovery.ApplyRecovery(ReadProjection(EventProjectionKind.Continuity, SpecialistProjectionReader.ReadRecovery));
                break;

            case TaskReview review:
                review.ApplyReview(ReadProjection(EventProjectionKind.Tasks, SpecialistProjectionReader.ReadReview));
                break;

            case FirstRunWizard wizard:
                wizard.Attach(_session, _projectScope);
                wizard.ApplyHostArchitecture(RuntimeInformation.ProcessArchitecture);
                wizard.ApplyProvisioningState(SpecialistProjectionReader.ReadProvisionerState(
                    _subscription?.Projections.LatestPayload(EventProjectionKind.Continuity)));
                wizard.CloseRequested += OnWizardCloseRequested;
                wizard.ProviderSettingsRequested += OnWizardProviderSettingsRequested;
                wizard.PlanningOnlySelected += OnWizardPlanningOnlySelected;
                break;

            default:
                break;
        }

        if (page is IPageConnectionState surface)
        {
            surface.ApplyConnectionState(CurrentConnectionState());
        }
    }

    private T? ReadProjection<T>(EventProjectionKind kind, Func<JsonElement?, T?> reader)
        where T : class =>
        _subscription is null ? null : reader(_subscription.Projections.LatestPayload(kind));

    /// <summary>
    /// Adds a keyboard return path to a specialist screen. Those pages own their
    /// own keys, so the workspace adds one accelerator rather than editing them.
    /// </summary>
    private void OnFrameNavigated(object sender, NavigationEventArgs e)
    {
        if (e.Content is not Page page || e.SourcePageType == typeof(WorkspacePage))
        {
            return;
        }

        if (!SpecialistRoutes.All.Any(route => route.PageType == e.SourcePageType))
        {
            return;
        }

        var back = new KeyboardAccelerator { Key = VirtualKey.Left, Modifiers = VirtualKeyModifiers.Menu };
        back.Invoked += (_, args) =>
        {
            args.Handled = true;
            GoBackToWorkspace();
        };
        page.KeyboardAccelerators.Add(back);
        AutomationProperties.SetHelpText(page, "Alt+Left returns to the workspace.");
    }

    private void OnWizardCloseRequested(object? sender, EventArgs e) => GoBackToWorkspace();

    private void OnWizardProviderSettingsRequested(object? sender, EventArgs e)
    {
        // Provider setup lives on the settings surface, which owns the profile
        // editor; the wizard is reopened from Screens once a provider is saved.
        Frame?.Navigate(typeof(SettingsPage), _shell);
    }

    private void OnWizardPlanningOnlySelected(object? sender, EventArgs e)
    {
        AddLog("INFO", "wizard", "Planning-only mode selected. The supervisor owns the session mode; nothing is assumed locally.");
        ShowStatus(
            "Planning-only mode selected. The supervisor records the session mode and continues without a provider.",
            InfoBarSeverity.Informational,
            open: true);
    }

    private void GoBackToWorkspace()
    {
        if (Frame is not { } frame)
        {
            return;
        }

        if (frame.CanGoBack)
        {
            frame.GoBack();
        }
        else if (_project is { } project)
        {
            frame.Navigate(typeof(WorkspacePage), project);
        }
    }

    private async Task ResumeAfterSpecialistAsync()
    {
        if (_session is { IsConnected: true })
        {
            SetConnected(true);
            StartEventLoop();
        }
        else
        {
            await ConnectAsync(reconnect: true);
        }
    }

    private void OnCompactRailClicked(object sender, RoutedEventArgs e) => ToggleRailDrawer();

    private void OnPageSizeChanged(object sender, SizeChangedEventArgs e)
    {
        _compact = e.NewSize.Width < CompactBreakpoint;
        if (!_compact && _railDrawerOpen)
        {
            _railDrawerOpen = false;
        }
    }

    private void OnRootKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (IsControlDown())
        {
            if (e.Key == (VirtualKey)192)
            {
                ToggleLogs();
                e.Handled = true;
                return;
            }

            if (e.Key == VirtualKey.B)
            {
                ToggleRailDrawer();
                e.Handled = true;
                return;
            }
        }

        if (e.Key == VirtualKey.Escape && CloseTransientSurface())
        {
            e.Handled = true;
        }
    }

    /// <summary>
    /// Closes the compact rail drawer and restores focus to the control that
    /// opened it (BS §13.1: ESC returns focus to the invoker).
    /// </summary>
    private bool CloseTransientSurface()
    {
        if (!_railDrawerOpen)
        {
            return false;
        }

        _railDrawerOpen = false;
        RailColumn.Width = new GridLength(0);
        CompactRailButton.Focus(FocusState.Programmatic);
        return true;
    }

    private void ToggleRailDrawer()
    {
        if (_compact)
        {
            _railDrawerOpen = !_railDrawerOpen;
            RailColumn.Width = new GridLength(_railDrawerOpen ? RailDrawerWidth : 0);
            if (_railDrawerOpen)
            {
                RailTree.Focus(FocusState.Programmatic);
            }
            else
            {
                CompactRailButton.Focus(FocusState.Programmatic);
            }

            return;
        }

        // Docked layouts toggle the rail between its working width and zero.
        var collapsed = RailColumn.Width.Value < 1;
        RailColumn.Width = new GridLength(collapsed ? 240 : 0);
        if (collapsed)
        {
            RailTree.Focus(FocusState.Programmatic);
        }
    }

    private void ToggleLogs()
    {
        _logsOverride = !_logsOverride;
        ApplyLogsVisibility();
        if (IsLogsVisible())
        {
            LogTabs.SelectedIndex = 0;
            LogList.Focus(FocusState.Programmatic);
        }
    }

    private void ApplyLogsVisibility()
    {
        var visible = _disclosure != WorkspaceDisclosure.Calm || _logsOverride;
        LogsRow.Height = new GridLength(visible ? LogsExpandedHeight : 0);
        LogsPane.Visibility = visible ? Visibility.Visible : Visibility.Collapsed;
    }

    private bool IsLogsVisible() => _disclosure != WorkspaceDisclosure.Calm || _logsOverride;

    private static bool IsShiftDown() =>
        InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift).HasFlag(CoreVirtualKeyStates.Down);

    private static bool IsControlDown() =>
        InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control).HasFlag(CoreVirtualKeyStates.Down);

    private void OnRailSplitterDragDelta(object sender, PaneSplitterDragDeltaEventArgs e)
    {
        var available = BodyGrid.ActualWidth;
        var others = MinWorkbenchWidth + MinStageWidth + 12;
        var requested = RailColumn.Width.Value + e.HorizontalChange;
        RailColumn.Width = new GridLength(PaneSplitter.ClampPaneWidth(requested, MinRailWidth, available, others));
    }

    private void OnRailSplitterStep(object? sender, double step)
    {
        var available = BodyGrid.ActualWidth;
        var others = MinWorkbenchWidth + MinStageWidth + 12;
        RailColumn.Width = new GridLength(
            PaneSplitter.ClampPaneWidth(RailColumn.Width.Value + step, MinRailWidth, available, others));
    }

    private void OnStageSplitterDragDelta(object sender, PaneSplitterDragDeltaEventArgs e)
    {
        var available = BodyGrid.ActualWidth;
        var others = MinWorkbenchWidth + RailColumn.Width.Value + 12;
        var requested = StageColumn.Width.Value - e.HorizontalChange;
        StageColumn.Width = new GridLength(
            Math.Min(MaxStageWidth, PaneSplitter.ClampPaneWidth(requested, MinStageWidth, available, others)));
    }

    private void OnStageSplitterStep(object? sender, double step)
    {
        var available = BodyGrid.ActualWidth;
        var others = MinWorkbenchWidth + RailColumn.Width.Value + 12;
        StageColumn.Width = new GridLength(
            Math.Min(MaxStageWidth, PaneSplitter.ClampPaneWidth(StageColumn.Width.Value - step, MinStageWidth, available, others)));
    }

    // ----- small helpers --------------------------------------------------

    private static string? ReadString(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
        && element.TryGetProperty(name, out var value)
        && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;

    private static List<string> ParseArguments(string text)
    {
        var arguments = new List<string>();
        var current = new StringBuilder();
        var quoted = false;
        var hasContent = false;
        foreach (var character in text)
        {
            if (character == '"')
            {
                quoted = !quoted;
                hasContent = true;
                continue;
            }

            if (char.IsWhiteSpace(character) && !quoted)
            {
                if (hasContent)
                {
                    arguments.Add(current.ToString());
                    current.Clear();
                    hasContent = false;
                }

                continue;
            }

            current.Append(character);
            hasContent = true;
        }

        if (hasContent)
        {
            arguments.Add(current.ToString());
        }

        return arguments;
    }

    private static string[] ParseTasks(string text) =>
        text.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries);

    private static bool IsRetryableTransport(Exception exception) => exception is TimeoutException or IOException;

    private static bool IsTransportFailure(Exception exception) =>
        exception is TimeoutException or IOException or UnauthorizedAccessException
            or InvalidOperationException or ObjectDisposedException;
}
