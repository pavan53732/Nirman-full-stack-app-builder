using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Nirman.App.Controls;
using Nirman.App.Helpers;
using Nirman.App.Presentation;
using Nirman.App.Services;

namespace Nirman.App.Views;

/// <summary>
/// One row of a closed state list on the delivery surface: the canonical token,
/// what it means, and the status the record supports.
/// </summary>
/// <param name="Token">The canonical state token.</param>
/// <param name="Description">What the state means, in plain language.</param>
/// <param name="Status">Current or Not reported.</param>
/// <param name="Glyph">The Segoe Fluent glyph for the tone.</param>
/// <param name="Background">The tinted pill fill.</param>
/// <param name="Foreground">The pill text tint.</param>
/// <param name="Border">The pill border.</param>
/// <param name="AccessibleName">What a screen reader announces for the row.</param>
public sealed record ExportStateRow(
    string Token,
    string Description,
    string Status,
    string Glyph,
    Brush? Background,
    Brush? Foreground,
    Brush? Border,
    string AccessibleName);

/// <summary>One security or dependency finding with its recorded disposition.</summary>
/// <param name="FindingId">The finding identity.</param>
/// <param name="Summary">What the finding reports.</param>
/// <param name="Disposition">blocking or accepted_with_reason (BS §58.5).</param>
/// <param name="Reason">The recorded reason, empty for a blocking finding without one.</param>
/// <param name="Background">The tinted pill fill for the disposition.</param>
/// <param name="Foreground">The pill text tint.</param>
/// <param name="Border">The pill border.</param>
/// <param name="AccessibleName">What a screen reader announces.</param>
public sealed record ExportFindingRow(
    string FindingId,
    string Summary,
    string Disposition,
    string Reason,
    Brush? Background,
    Brush? Foreground,
    Brush? Border,
    string AccessibleName);

/// <summary>One finding as the supervisor recorded it.</summary>
/// <param name="FindingId">The finding identity.</param>
/// <param name="Summary">What the finding reports.</param>
/// <param name="Disposition">blocking or accepted_with_reason.</param>
/// <param name="Reason">The recorded reason.</param>
public sealed record ExportFinding(string FindingId, string Summary, string Disposition, string Reason);

/// <summary>
/// The export record a surface renders. Every member maps to a field of the
/// supervisor's <c>ExportVerificationRecord</c>, the packaging profile, or the
/// artifact record; a member left null renders as not reported.
/// </summary>
/// <param name="PackagingProfile">APK or APK_AND_AAB.</param>
/// <param name="ArtifactId">The artifact identity.</param>
/// <param name="ArtifactKind">APK, AAB, or SOURCE.</param>
/// <param name="SourceRevision">The revision the artifact was built from.</param>
/// <param name="SourceHash">The source artifact hash.</param>
/// <param name="DestinationPath">The approved destination path.</param>
/// <param name="DestinationHash">The post-copy destination hash, when verified.</param>
/// <param name="CopyState">The ExportCopyState token.</param>
/// <param name="SigningState">The SigningState token.</param>
/// <param name="SbomSummary">The SBOM state and component count, as reported.</param>
/// <param name="SbomHash">The SBOM identity, when reported.</param>
/// <param name="Findings">The recorded findings and their dispositions.</param>
public sealed record ExportView(
    string? PackagingProfile,
    string? ArtifactId,
    string? ArtifactKind,
    string? SourceRevision,
    string? SourceHash,
    string? DestinationPath,
    string? DestinationHash,
    string? CopyState,
    string? SigningState,
    string? SbomSummary,
    string? SbomHash,
    IReadOnlyList<ExportFinding>? Findings);

/// <summary>
/// Delivery and export (build spec §18, §78).
/// <para>
/// The page renders two lanes that are never merged. Deployment delivery is
/// profile-bound and proven by the eight-state copy machine; source access is
/// labelled <c>SOURCE_ACCESS_ONLY</c> and states that it creates no deployment
/// evidence. Signing renders the ten-value vocabulary, where only
/// <c>INSPECTED</c> admits release delivery. Retry is disabled while a copy is
/// <c>UNKNOWN</c> or <c>RECONCILING</c>, and reconciliation is surfaced instead.
/// </para>
/// </summary>
public sealed partial class DeliveryExport : Page, IPageConnectionState
{
    private static readonly string[] LaneLabels = ["Deployment", "Source access"];

    private static readonly (string Token, string Description)[] CopyStates =
    [
        ("REQUESTED", "Admission passed and the destination was opened"),
        ("COPYING", "Bytes are being written to the destination"),
        ("COPIED", "The copy finished; post-copy verification has not run"),
        ("UNKNOWN", "A copy may have partially completed and must be reconciled"),
        ("RECONCILING", "Destination inspection is resolving what was written"),
        ("VERIFIED", "Post-copy identity and hash comparison passed"),
        ("FAILED", "The copy or its verification reported a mismatch"),
        ("BLOCKED", "Admission failed or the destination could not be inspected"),
    ];

    private static readonly (string Token, string Description)[] SigningStates =
    [
        ("NOT_REQUIRED", "The artifact does not require signing"),
        ("UNSIGNED_DEBUG", "A debug-signed artifact; never a release deliverable"),
        ("CONFIGURED", "A signing configuration is present"),
        ("AUTHORIZED", "Signing was authorized by policy"),
        ("IN_PROGRESS", "A signing operation is running"),
        ("SIGNED_OBSERVED", "A signature was observed on the artifact"),
        ("INSPECTED", "The observed signature was inspected against its binding"),
        ("FAILED", "Signing failed"),
        ("BLOCKED", "Signing was blocked by policy or identity"),
        ("UNKNOWN", "The signing state is not known"),
    ];

    private readonly PageSurfaceState _surface;
    private SupervisorSession? _session;
    private CancellationTokenSource? _lifetime;
    private string _projectScope = string.Empty;
    private ArtifactExportRequest? _request;
    private ExportView? _view;
    private string? _copyState;
    private string? _signingState;
    private bool _busy;

    /// <summary>
    /// Creates the surface on the deployment lane, in its loading state, so its
    /// first paint is a skeleton rather than an empty line that reads like an
    /// absent export record.
    /// </summary>
    public DeliveryExport()
    {
        InitializeComponent();
        _surface = new PageSurfaceState(LoadingState, ConnectionBand);
        LaneBar.ItemsSource = LaneLabels;
        LaneBar.SelectedIndex = 0;
        RenderExport(null);
        ApplyAvailability();
    }

    /// <summary>Whether this page is still assembling the export record it displays.</summary>
    public bool IsLoading
    {
        get => _surface.IsLoading;
        set => _surface.IsLoading = value;
    }

    /// <summary>
    /// States this page's own connection condition, so a stale or offline export
    /// says so on the page instead of only in the shell banner.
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
    /// Supplies the export request the surface may send. Without one the export
    /// and retry actions stay disabled, because an export needs an artifact, an
    /// approved destination, and the supervisor's own decision references.
    /// </summary>
    /// <param name="request">The typed export request, or null to clear it.</param>
    public void SetExportRequest(ArtifactExportRequest? request)
    {
        _request = request;
        ApplyAvailability();
    }

    /// <summary>
    /// Renders an export record. A null record renders the empty state: every
    /// figure reads not reported and no copy or signing state is claimed.
    /// </summary>
    /// <param name="view">The export projection, or null.</param>
    public void ApplyExport(ExportView? view)
    {
        RenderExport(view);
        IsLoading = false;
    }

    private void RenderExport(ExportView? view)
    {
        _view = view;
        _copyState = view?.CopyState;
        _signingState = view?.SigningState;

        PackagingProfileText.Text = Blank(view?.PackagingProfile);
        ArtifactText.Text = view?.ArtifactId is { Length: > 0 } artifact
            ? $"{artifact} ({Blank(view?.ArtifactKind)})"
            : "Not reported";
        RevisionText.Text = Blank(view?.SourceRevision);
        SourceHashText.Text = Blank(view?.SourceHash);
        DestinationHashText.Text = Blank(view?.DestinationHash);
        DestinationText.Text = view?.DestinationPath is { Length: > 0 } destination
            ? $"Destination: {destination}"
            : "No destination has been opened for this export.";
        SbomStateText.Text = Blank(view?.SbomSummary);
        SbomDetailText.Text = view?.SbomHash is { Length: > 0 } hash
            ? $"SBOM identity {hash}."
            : "Every promoted artifact records a reproducible SBOM.";

        ApplyPill(CopyStatePill, CopyStateGlyph, CopyStateToken, _copyState, "Copy state");
        ApplyPill(SigningStatePill, SigningStateGlyph, SigningStateToken, _signingState, "Signing state");

        CopyStateList.ItemsSource = BuildRows(CopyStates, _copyState);
        SigningStateList.ItemsSource = BuildRows(SigningStates, _signingState);
        ApplyFindings(view?.Findings);
        ApplyReleaseAdmission();
        ApplyStatusDetail();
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

    private static string Blank(string? value) => value is { Length: > 0 } text ? text : "Not reported";

    private void OnEscapeInvoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        Focus(FocusState.Programmatic);
    }

    private void OnLaneChanged(object sender, SegmentedSelectionChangedEventArgs e)
    {
        if (!e.IsUserInitiated)
        {
            return;
        }

        var source = e.SelectedIndex == 1;
        DeploymentLane.Visibility = source ? Visibility.Collapsed : Visibility.Visible;
        SourceLane.Visibility = source ? Visibility.Visible : Visibility.Collapsed;
        ExportButton.Content = source ? "Export source copy" : "Export artifact";
        AutomationProperties.SetName(ExportButton, source ? "Export source copy" : "Export artifact");
        ApplyAvailability();
    }

    private void ApplyPill(
        Border pill,
        TextBlock glyph,
        TextBlock token,
        string? state,
        string subject)
    {
        var tone = SpecialistTone.ForToken(state);
        var (backgroundKey, foregroundKey, borderKey) = SpecialistTone.KeysFor(tone);
        token.Text = string.IsNullOrWhiteSpace(state) ? "NOT REPORTED" : state;
        glyph.Text = SpecialistTone.GlyphFor(tone);
        glyph.Foreground = ResolveBrush(foregroundKey);
        pill.Background = ResolveBrush(backgroundKey);
        pill.BorderBrush = ResolveBrush(borderKey);
        AutomationProperties.SetName(pill, $"{subject}: {token.Text}");
    }

    private List<ExportStateRow> BuildRows(
        (string Token, string Description)[] states,
        string? current)
    {
        var rows = new List<ExportStateRow>(states.Length);
        foreach (var (token, description) in states)
        {
            var isCurrent = string.Equals(current, token, StringComparison.Ordinal);
            var tone = isCurrent ? SpecialistTone.ForToken(token) : SpecialistTone.Neutral;
            var status = isCurrent ? "Current" : "Not reported";
            var (backgroundKey, foregroundKey, borderKey) = SpecialistTone.KeysFor(tone);
            rows.Add(new ExportStateRow(
                token,
                description,
                status,
                SpecialistTone.GlyphFor(tone),
                ResolveBrush(backgroundKey),
                ResolveBrush(foregroundKey),
                ResolveBrush(borderKey),
                $"{token}, {description}: {status}."));
        }

        return rows;
    }

    private void ApplyFindings(IReadOnlyList<ExportFinding>? findings)
    {
        var rows = new List<ExportFindingRow>();
        foreach (var finding in findings ?? [])
        {
            var blocking = string.Equals(finding.Disposition, "blocking", StringComparison.Ordinal);
            var tone = blocking ? SpecialistTone.Error : SpecialistTone.Warning;
            var (backgroundKey, foregroundKey, borderKey) = SpecialistTone.KeysFor(tone);
            var reason = finding.Reason is { Length: > 0 } text ? text : "No reason was recorded.";
            rows.Add(new ExportFindingRow(
                finding.FindingId,
                finding.Summary,
                finding.Disposition,
                reason,
                ResolveBrush(backgroundKey),
                ResolveBrush(foregroundKey),
                ResolveBrush(borderKey),
                $"{finding.FindingId}: {finding.Summary}. Disposition {finding.Disposition}. {reason}"));
        }

        FindingList.ItemsSource = rows;
        FindingList.Visibility = rows.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        FindingsEmptyText.Visibility = rows.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        FindingsEmptyText.Text = findings is null
            ? "No findings have been reported for this artifact."
            : "This record carries no findings.";
    }

    private void ApplyReleaseAdmission()
    {
        var inspected = string.Equals(_signingState, "INSPECTED", StringComparison.Ordinal);
        ReleaseAdmissionText.Text = inspected
            ? "Release delivery is admitted: signing was inspected against its binding."
            : $"Release delivery is not admitted. Signing is {Blank(_signingState).ToUpperInvariant()}, and only INSPECTED admits release delivery.";

        var profile = _view?.PackagingProfile;
        AdmissionText.Text = profile switch
        {
            "APK" => "Profile APK: one installable APK is the required deliverable.",
            "APK_AND_AAB" => "Profile APK_AND_AAB: the APK is required and the AAB is delivered too.",
            _ => "No packaging profile has been reported, so no deployment export can be admitted.",
        };
    }

    private void ApplyStatusDetail()
    {
        StatusDetailText.Text = _copyState switch
        {
            null => "No export record has been read yet.",
            "UNKNOWN" => "The copy may have partially completed. Inspect and reconcile the destination before any retry.",
            "RECONCILING" => "Destination inspection is resolving what was written. A retry is not permitted yet.",
            "VERIFIED" => "The copy is verified: source and destination identity and hash agree.",
            "FAILED" => "The export failed. A new export under a new request fingerprint may supersede it.",
            "BLOCKED" => "The export is blocked. Admission or destination inspection refused it.",
            _ => $"The copy is {_copyState}.",
        };
    }

    private void ApplyAvailability()
    {
        var exportGate = SpecialistActionAvailability.For("artifact.export");
        var connected = _session is { IsConnected: true };
        var sourceLane = LaneBar.SelectedIndex == 1;

        var requestReady = _request is not null;
        ExportButton.IsEnabled = exportGate.IsServable && connected && requestReady && !_busy;

        var (retryEnabled, retryLabel) = RetryState();
        RetryButton.IsEnabled = retryEnabled && exportGate.IsServable && connected;
        ToolTipService.SetToolTip(RetryButton, retryLabel);

        var reconcileGate = SpecialistActionAvailability.For(null);
        ReconcileButton.IsEnabled = false;
        ToolTipService.SetToolTip(ReconcileButton, reconcileGate.AvailabilityLabel);

        ActionAvailabilityText.Text = !exportGate.IsServable
            ? exportGate.AvailabilityLabel
            : !connected
                ? "Connect the supervisor to export."
                : !requestReady
                    ? (sourceLane
                        ? "A source export needs an approved destination, which this surface does not hold yet."
                        : "An export needs a built artifact, an approved destination, and the supervisor's decision references.")
                    : retryLabel;
    }

    private (bool Enabled, string Label) RetryState()
    {
        if (_request is null)
        {
            return (false, "No export request is ready to retry.");
        }

        return _copyState switch
        {
            "UNKNOWN" => (false, "Reconcile the destination before retrying; the first attempt may have written bytes."),
            "RECONCILING" => (false, "Reconciliation is still running, so a retry is not permitted."),
            "COPYING" => (false, "The copy is in flight."),
            "VERIFIED" => (false, "The copy is verified; there is nothing to retry."),
            _ => (true, "Requests one new export under a new request fingerprint."),
        };
    }

    private async void OnExportClicked(object sender, RoutedEventArgs e) =>
        await SendExportAsync();

    private async void OnRetryClicked(object sender, RoutedEventArgs e) =>
        await SendExportAsync();

    private void OnReconcileClicked(object sender, RoutedEventArgs e)
    {
        var gate = SpecialistActionAvailability.For(null);
        StatusDetailText.Text = gate.AvailabilityLabel;
    }

    private async Task SendExportAsync()
    {
        if (_busy || _request is not { } request)
        {
            return;
        }

        var gate = SpecialistActionAvailability.For("artifact.export");
        if (!gate.IsServable)
        {
            StatusDetailText.Text = gate.AvailabilityLabel;
            return;
        }

        if (_session is not { IsConnected: true } session)
        {
            StatusDetailText.Text = "Connect the supervisor before exporting.";
            return;
        }

        _busy = true;
        ApplyAvailability();
        StatusDetailText.Text = "The supervisor is running the export.";

        try
        {
            _lifetime ??= new CancellationTokenSource();
            var response = await session.ExportArtifactAsync(_projectScope, request, _lifetime.Token);
            ApplyExportResult(response.Result);
        }
        catch (SupervisorCommandNotServedException exception)
        {
            StatusDetailText.Text = exception.Reason;
        }
        catch (SupervisorCommandException exception)
        {
            StatusDetailText.Text = exception.Message;
        }
        catch (OperationCanceledException)
        {
            StatusDetailText.Text = "The export was cancelled.";
        }
        catch (Exception exception)
        {
            StatusDetailText.Text = SupervisorSession.DescribeFailure(exception).DisplayText;
        }
        finally
        {
            _busy = false;
            ApplyAvailability();
        }
    }

    private void ApplyExportResult(JsonElement? result)
    {
        if (result is not { ValueKind: JsonValueKind.Object } payload)
        {
            StatusDetailText.Text = "The supervisor returned no export record.";
            return;
        }

        var state = ReadString(payload, "state");
        ApplyExport((_view ?? new ExportView(
            null, null, null, null, null, null, null, null, null, null, null, null)) with
        {
            CopyState = state ?? _view?.CopyState,
            DestinationHash = ReadExportRecord(payload, "destinationHash") ?? _view?.DestinationHash,
        });

        var resolved = payload.TryGetProperty("resolved", out var flag)
            && flag.ValueKind == JsonValueKind.True;
        StatusDetailText.Text = state is null
            ? "The supervisor returned no copy state."
            : resolved
                ? $"The export reached {state}."
                : $"The export is {state}; it is not resolved yet.";
    }

    private static string? ReadExportRecord(JsonElement payload, string property) =>
        payload.TryGetProperty("export", out var record) && record.ValueKind == JsonValueKind.Object
            ? ReadString(record, property)
            : null;

    private static string? ReadString(JsonElement element, string property) =>
        element.TryGetProperty(property, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;

    private Brush? ResolveBrush(string key) =>
        ThemeBrushResolver.TryGetBrush(key, this, out var brush) ? brush : null;
}
