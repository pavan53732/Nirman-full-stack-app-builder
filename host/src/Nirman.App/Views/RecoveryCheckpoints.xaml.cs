using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Nirman.App.Helpers;
using Nirman.App.Services;

namespace Nirman.App.Views;

/// <summary>One row of the ten-level recovery ladder.</summary>
/// <param name="Level">The canonical level label, L0 through L9.</param>
/// <param name="Action">The recovery action at that level.</param>
/// <param name="Automatic">Whether the level continues automatically.</param>
/// <param name="Status">Current, or Not reported.</param>
/// <param name="Glyph">The Segoe Fluent glyph for the tone.</param>
/// <param name="Background">The tinted pill fill.</param>
/// <param name="Foreground">The pill text tint.</param>
/// <param name="Border">The pill border.</param>
/// <param name="AccessibleName">What a screen reader announces.</param>
public sealed record RecoveryLadderRow(
    string Level,
    string Action,
    string Automatic,
    string Status,
    Brush? Background,
    Brush? Foreground,
    Brush? Border,
    string AccessibleName);

/// <summary>One step of the Android runtime sub-ladder that applies below L3.</summary>
/// <param name="Step">The step label, (a) through (f).</param>
/// <param name="Action">What the step does.</param>
/// <param name="AccessibleName">What a screen reader announces.</param>
public sealed record RecoveryAndroidStepRow(string Step, string Action, string AccessibleName);

/// <summary>One checkpoint, with its tier, validity, and known-good state.</summary>
/// <param name="CheckpointId">The checkpoint identity.</param>
/// <param name="Tier">FILE or TASK.</param>
/// <param name="Validity">VALID or the recorded validity token.</param>
/// <param name="KnownGood">Whether the checkpoint is recorded known-good.</param>
/// <param name="Revision">The project revision the checkpoint holds.</param>
/// <param name="CreatedAt">When the checkpoint was committed.</param>
/// <param name="Restorable">Whether the record admits a restore.</param>
public sealed record RecoveryCheckpoint(
    string CheckpointId,
    string Tier,
    string Validity,
    bool KnownGood,
    string? Revision,
    string? CreatedAt,
    bool Restorable);

/// <summary>One checkpoint prepared for display.</summary>
/// <param name="CheckpointId">The checkpoint identity.</param>
/// <param name="Tier">FILE or TASK.</param>
/// <param name="Validity">VALID or the recorded validity token.</param>
/// <param name="Detail">The revision, time, and known-good state in one line.</param>
/// <param name="Glyph">The Segoe Fluent glyph for the tone.</param>
/// <param name="Background">The tinted pill fill.</param>
/// <param name="Foreground">The pill text tint.</param>
/// <param name="Border">The pill border.</param>
/// <param name="AccessibleName">What a screen reader announces.</param>
/// <param name="Restorable">Whether the record admits a restore.</param>
/// <param name="Revision">The project revision the checkpoint holds.</param>
/// <param name="KnownGood">Whether the checkpoint is recorded known-good.</param>
public sealed record RecoveryCheckpointRow(
    string CheckpointId,
    string Tier,
    string Validity,
    string Detail,
    string Glyph,
    Brush? Background,
    Brush? Foreground,
    Brush? Border,
    string AccessibleName,
    bool Restorable,
    string? Revision,
    bool KnownGood);

/// <summary>The recovery record a surface renders.</summary>
/// <param name="ActiveLevel">The ladder level the recovery authority reports as active, such as L2.</param>
/// <param name="Summaries">What the recovery authority reported, in its own words.</param>
/// <param name="Checkpoints">The checkpoints the record carries.</param>
public sealed record RecoveryView(
    string? ActiveLevel,
    IReadOnlyList<string>? Summaries,
    IReadOnlyList<RecoveryCheckpoint>? Checkpoints);

/// <summary>
/// Recovery and checkpoints (build spec §11, §18, §28; technical architecture §28.1).
/// <para>
/// The page renders the canonical ten-level ladder and the Android sub-ladder
/// verbatim, marks the level the recovery authority reports as current, and
/// lists both checkpoint tiers with validity and known-good state. A checkpoint
/// that is not VALID and known-good is never offered for restore, and a restore
/// states its consequence before it runs: an older revision invalidates the
/// previews bound to a later one.
/// </para>
/// </summary>
public sealed partial class RecoveryCheckpoints : Page, IPageConnectionState
{
    private static readonly (string Level, string Action, string Automatic)[] Ladder =
    [
        ("L0", "Re-run a transient network or process operation once with deduplication", "Continues automatically"),
        ("L1", "Re-read focused diagnostics and retry a minimal repair", "Continues automatically"),
        ("L2", "Refresh repository context, project index, or environment diagnostics", "Continues automatically"),
        ("L3", "Change implementation strategy or use a different worker role", "Continues automatically"),
        ("L4", "Restore a known-good checkpoint and try an alternative design", "Continues automatically"),
        ("L5", "Route to a stronger or more suitable configured model", "Continues automatically when policy permits"),
        ("L6", "Delegate to a diagnostic, security, or architecture reviewer", "Continues automatically"),
        ("L7", "Create an isolated alternative branch and compare solutions", "Continues automatically"),
        ("L8", "Ask for a decision only when the requirement, permission, or external fact is genuinely missing", "Waits for your decision"),
        ("L9", "Preserve state and escalate when no safe recovery path remains", "Waits; reports BLOCKED or USER_REQUIRED"),
    ];

    private static readonly (string Step, string Action)[] AndroidSteps =
    [
        ("(a)", "Reload the application inside the running emulator"),
        ("(b)", "Reseed the GoldenSnapshot and the seed data, then restore the scenario clock"),
        ("(c)", "Force-stop the application and relaunch it"),
        ("(d)", "Uninstall and reinstall the application on the emulator"),
        ("(e)", "Release and reboot the emulator, then wait for boot completion"),
        ("(f)", "Re-verify the toolchain, or re-provision the component the preflight could not verify"),
    ];

    private readonly PageSurfaceState _surface;
    private SupervisorSession? _session;
    private CancellationTokenSource? _lifetime;
    private string _projectScope = string.Empty;
    private string? _selectedCheckpointId;
    private IReadOnlyList<RecoveryCheckpointRow> _checkpointRows = [];

    /// <summary>
    /// Creates the surface with the canonical ladder, in its loading state, so
    /// its first paint is a skeleton rather than an empty line that reads like an
    /// absent recovery record.
    /// </summary>
    public RecoveryCheckpoints()
    {
        InitializeComponent();
        _surface = new PageSurfaceState(LoadingState, ConnectionBand);
        LadderList.ItemsSource = BuildLadderRows(null);
        AndroidLadderList.ItemsSource = BuildAndroidRows();
        RenderRecovery(null);
        ApplyAvailability();
    }

    /// <summary>Whether this page is still assembling the recovery record it displays.</summary>
    public bool IsLoading
    {
        get => _surface.IsLoading;
        set => _surface.IsLoading = value;
    }

    /// <summary>
    /// States this page's own connection condition, so a stale or offline
    /// recovery record says so on the page instead of only in the shell banner.
    /// </summary>
    /// <param name="state">The condition to show.</param>
    public void ApplyConnectionState(PageConnectionState state) => _surface.Connection = state;

    /// <summary>Binds the surface to a supervisor session and project scope.</summary>
    /// <param name="session">The supervisor session, or null when none is open.</param>
    /// <param name="projectScope">The project scope commands are attributed to.</param>
    public void Attach(SupervisorSession? session, string projectScope)
    {
        _session = session;
        _projectScope = projectScope ?? string.Empty;
        ApplyAvailability();
    }

    /// <summary>
    /// Renders a recovery record. A null record renders the ladder with no
    /// current level and no checkpoint, rather than a guessed position.
    /// </summary>
    /// <param name="view">The recovery projection, or null.</param>
    public void ApplyRecovery(RecoveryView? view)
    {
        RenderRecovery(view);
        IsLoading = false;
    }

    private void RenderRecovery(RecoveryView? view)
    {
        LadderList.ItemsSource = BuildLadderRows(view?.ActiveLevel);

        var level = view?.ActiveLevel;
        RecoverySummaryText.Text = view is null
            ? "No recovery record has been reported."
            : level is { Length: > 0 }
                ? $"The recovery authority reports level {level}. {(view.Summaries is { Count: > 0 } lines ? string.Join(" ", lines) : string.Empty)}".Trim()
                : "The recovery authority reports no active recovery.";

        var rows = new List<RecoveryCheckpointRow>();
        foreach (var checkpoint in view?.Checkpoints ?? [])
        {
            rows.Add(BuildCheckpointRow(checkpoint));
        }

        _checkpointRows = rows;
        CheckpointList.ItemsSource = rows;
        CheckpointList.Visibility = rows.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        CheckpointsEmptyText.Visibility = rows.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        CheckpointsEmptyText.Text = view is null
            ? "No checkpoint has been reported."
            : "The record carries no checkpoint for this project.";

        _selectedCheckpointId = null;
        ApplySelectionState();
        ApplyAvailability();
    }

    /// <inheritdoc/>
    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        _lifetime ??= new CancellationTokenSource();
    }

    /// <inheritdoc/>
    protected override void OnNavigatedFrom(NavigationEventArgs e)
    {
        base.OnNavigatedFrom(e);
        _lifetime?.Cancel();
        _lifetime?.Dispose();
        _lifetime = null;
    }

    private List<RecoveryLadderRow> BuildLadderRows(string? activeLevel)
    {
        var rows = new List<RecoveryLadderRow>(Ladder.Length);
        foreach (var (level, action, automatic) in Ladder)
        {
            var isCurrent = activeLevel is { Length: > 0 }
                && string.Equals(activeLevel, level, StringComparison.Ordinal);
            var tone = isCurrent ? SpecialistTone.Info : SpecialistTone.Neutral;
            var status = isCurrent ? "Current" : "Not reported";
            var (backgroundKey, foregroundKey, borderKey) = SpecialistTone.KeysFor(tone);
            rows.Add(new RecoveryLadderRow(
                level,
                action,
                automatic,
                status,
                ResolveBrush(backgroundKey),
                ResolveBrush(foregroundKey),
                ResolveBrush(borderKey),
                $"{level}: {action}. {automatic}. {status}."));
        }

        return rows;
    }

    private static List<RecoveryAndroidStepRow> BuildAndroidRows()
    {
        var rows = new List<RecoveryAndroidStepRow>(AndroidSteps.Length);
        foreach (var (step, action) in AndroidSteps)
        {
            rows.Add(new RecoveryAndroidStepRow(step, action, $"Android sub-ladder step {step}: {action}."));
        }

        return rows;
    }

    private RecoveryCheckpointRow BuildCheckpointRow(RecoveryCheckpoint checkpoint)
    {
        var valid = string.Equals(checkpoint.Validity, "VALID", StringComparison.Ordinal);
        var restorable = valid && checkpoint.KnownGood;
        var tone = !valid
            ? SpecialistTone.Error
            : restorable
                ? SpecialistTone.Success
                : SpecialistTone.Warning;

        var (backgroundKey, foregroundKey, borderKey) = SpecialistTone.KeysFor(tone);
        var detail = string.Join(
            ", ",
            $"Revision {checkpoint.Revision ?? "not reported"}",
            checkpoint.CreatedAt ?? "time not reported",
            checkpoint.KnownGood ? "known-good" : "not known-good",
            restorable ? "restorable" : "not restorable");

        return new RecoveryCheckpointRow(
            checkpoint.CheckpointId,
            checkpoint.Tier,
            checkpoint.Validity,
            detail,
            SpecialistTone.GlyphFor(tone),
            ResolveBrush(backgroundKey),
            ResolveBrush(foregroundKey),
            ResolveBrush(borderKey),
            $"{checkpoint.Tier} checkpoint {checkpoint.CheckpointId}, {checkpoint.Validity}. {detail}.",
            restorable,
            checkpoint.Revision,
            checkpoint.KnownGood);
    }

    private void OnEscapeInvoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        CheckpointList.SelectedIndex = -1;
        Focus(FocusState.Programmatic);
    }

    private void OnCheckpointSelected(object sender, SelectionChangedEventArgs e)
    {
        if (CheckpointList.SelectedItem is not RecoveryCheckpointRow row)
        {
            _selectedCheckpointId = null;
            ApplySelectionState();
            return;
        }

        _selectedCheckpointId = row.CheckpointId;
        var selected = FindSelected();
        RestoreConsequenceText.Text = selected is null
            ? "The selected checkpoint is not in the current record."
            : selected.Restorable
                ? $"Restoring {selected.CheckpointId} returns the project to revision "
                    + $"{selected.Revision ?? "not reported"} and invalidates any preview bound to a later revision. "
                    + "Your uncommitted edits are named before anything is discarded."
                : $"{selected.CheckpointId} is {selected.Validity} and "
                    + $"{(selected.KnownGood ? "known-good" : "not known-good")}, so it cannot be restored.";
        ApplySelectionState();
    }

    private RecoveryCheckpointRow? FindSelected()
    {
        if (_selectedCheckpointId is null)
        {
            return null;
        }

        foreach (var row in _checkpointRows)
        {
            if (string.Equals(row.CheckpointId, _selectedCheckpointId, StringComparison.Ordinal))
            {
                return row;
            }
        }

        return null;
    }

    private void ApplySelectionState()
    {
        var selected = FindSelected();
        var gate = SpecialistActionAvailability.For(null);
        RestoreButton.IsEnabled = false;
        RestoreAvailabilityText.Text = selected is null
            ? "Select a checkpoint. Only a checkpoint that is VALID and known-good can be restored."
            : selected.Restorable
                ? gate.AvailabilityLabel
                : "This checkpoint is not VALID and known-good, so restore is not offered.";
        ToolTipService.SetToolTip(RestoreButton, RestoreAvailabilityText.Text);
    }

    private async void OnReconnectClicked(object sender, RoutedEventArgs e)
    {
        var gate = SpecialistActionAvailability.For("connection.reconnect");
        if (!gate.IsServable)
        {
            RecoverySummaryText.Text = gate.AvailabilityLabel;
            return;
        }

        if (_session is not { } session)
        {
            RecoverySummaryText.Text = "There is no supervisor session to reconnect.";
            return;
        }

        try
        {
            _lifetime ??= new CancellationTokenSource();
            await session.ReconnectAsync(_projectScope, _lifetime.Token);
            RecoverySummaryText.Text = "Reconnect requested. Durable state is replayed from the recorded cursor.";
        }
        catch (SupervisorCommandNotServedException exception)
        {
            RecoverySummaryText.Text = exception.Reason;
        }
        catch (SupervisorCommandException exception)
        {
            RecoverySummaryText.Text = exception.Message;
        }
        catch (OperationCanceledException)
        {
            RecoverySummaryText.Text = "The reconnect was cancelled.";
        }
        catch (Exception exception)
        {
            RecoverySummaryText.Text = SupervisorSession.DescribeFailure(exception).DisplayText;
        }
    }

    private void OnResumeClicked(object sender, RoutedEventArgs e)
    {
        var gate = SpecialistActionAvailability.For("task.resume");
        if (!gate.IsServable)
        {
            RecoverySummaryText.Text = gate.AvailabilityLabel;
            return;
        }

        RecoverySummaryText.Text = _session is { IsConnected: true }
            ? "Resume is available once a paused task is selected in the workspace."
            : "Connect the supervisor before resuming the task.";
    }

    private void OnRestoreClicked(object sender, RoutedEventArgs e) =>
        RestoreAvailabilityText.Text = SpecialistActionAvailability.For(null).AvailabilityLabel;

    private void ApplyAvailability()
    {
        var reconnect = SpecialistActionAvailability.For("connection.reconnect");
        var resume = SpecialistActionAvailability.For("task.resume");
        var connected = _session is not null;

        ReconnectButton.IsEnabled = reconnect.IsServable && connected;
        ResumeButton.IsEnabled = resume.IsServable && connected;

        var reason = reconnect.IsServable
            ? connected
                ? reconnect.AvailabilityLabel
                : "There is no supervisor session to reconnect."
            : reconnect.AvailabilityLabel;

        ToolTipService.SetToolTip(ReconnectButton, reason);
        ToolTipService.SetToolTip(ResumeButton, resume.AvailabilityLabel);
    }

    private Brush? ResolveBrush(string key) =>
        ThemeBrushResolver.TryGetBrush(key, this, out var brush) ? brush : null;
}
