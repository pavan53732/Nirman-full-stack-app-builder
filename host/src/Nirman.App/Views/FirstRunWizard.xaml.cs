using System.Globalization;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Nirman.App.Controls;
using Nirman.App.Helpers;
using Nirman.App.Services;
using Windows.ApplicationModel.DataTransfer;

namespace Nirman.App.Views;

/// <summary>
/// One row of the provisioning state list: a canonical
/// <c>ToolchainProvisioner</c> token, what it means, and the status the
/// supervisor's record supports.
/// </summary>
/// <param name="Token">The canonical state token.</param>
/// <param name="Description">What the step does, in plain language.</param>
/// <param name="Status">Current, Reached, Not reported, or Not reached.</param>
/// <param name="Glyph">The Segoe Fluent glyph for the status tone.</param>
/// <param name="Background">The tinted pill fill.</param>
/// <param name="Foreground">The pill text tint.</param>
/// <param name="Border">The pill border.</param>
/// <param name="AccessibleName">What a screen reader announces for the row.</param>
public sealed record ProvisionerStepRow(
    string Token,
    string Description,
    string Status,
    string Glyph,
    Brush? Background,
    Brush? Foreground,
    Brush? Border,
    string AccessibleName);

/// <summary>
/// The first-run setup wizard of build spec §4.2 and the §18 screen contract.
/// <para>
/// The page opens on the <c>HOST_OUT_OF_SCOPE</c> hard stop when the host CPU is
/// not x64, and otherwise offers at most three decisions over the
/// <c>ToolchainProvisioner</c> state machine of technical architecture §49.4.
/// It renders only what a supervisor record reports: a step the record does not
/// carry reads "Not reported" rather than complete, and the licence is never
/// accepted on the user's behalf. The page sends preflight and construction
/// commands through <see cref="SupervisorSession"/> and holds no authority.
/// </para>
/// </summary>
public sealed partial class FirstRunWizard : Page
{
    /// <summary>
    /// The sixteen canonical <c>ToolchainProvisioner</c> states of technical
    /// architecture §49.4: the forward path first, then the six side states.
    /// </summary>
    private static readonly (string Token, string Description)[] ProvisionerStates =
    [
        ("NOT_PROVISIONED", "No component has been downloaded into Nirman's toolchain root"),
        ("CONSENT_REQUIRED", "Waiting for you to accept the Android SDK Licence Agreement"),
        ("DOWNLOADING", "Fetching pinned archives from the signed manifest"),
        ("VERIFYING", "Checking each archive against its SHA-256 digest"),
        ("INSTALLING", "Unpacking verified components into the toolchain root"),
        ("HYPERVISOR_REQUIRED", "Waiting for the one elevation prompt that enables acceleration"),
        ("AVD_CREATING", "Creating the Nirman emulator device from the device profile"),
        ("FIRST_BOOT", "Cold-booting the emulator headless for the first time"),
        ("SNAPSHOT_SAVED", "Saving the quick-boot snapshot of the first boot"),
        ("READY", "Proven by a readiness frame delivered through the render transport"),
        ("PROVISIONED_UNVERIFIED", "Installed, but no readiness frame has been observed"),
        ("FAILED_INTEGRITY", "A downloaded archive did not match its digest and was discarded"),
        ("FAILED_DISK", "Free space is below 2.5 times the manifest's download size"),
        ("USER_REQUIRED", "A decision only you can make is outstanding"),
        ("UNAVAILABLE", "The host cannot provide this capability at all"),
        ("WAITING_NETWORK", "The manifest sources are not reachable yet; retry is automatic"),
    ];

    private static readonly string[] StepLabels = ["Toolchain", "Acceleration", "Provider"];

    private SupervisorSession? _session;
    private CancellationTokenSource? _lifetime;
    private string _projectScope = string.Empty;
    private bool _busy;
    private string? _provisionerState;
    private IReadOnlyList<string> _reachedStates = [];

    /// <summary>Creates the wizard with the host CPU it is running on.</summary>
    public FirstRunWizard()
    {
        InitializeComponent();
        StepBar.ItemsSource = StepLabels;
        StepBar.SelectedIndex = 0;
        ShowStep(0);
        ApplyHostArchitecture(RuntimeInformation.OSArchitecture);
        RefreshProvisionerRows();
        ApplyAvailability();
    }

    /// <summary>Raised when the user dismisses the wizard.</summary>
    public event EventHandler? CloseRequested;

    /// <summary>Raised when the user asks for the provider settings surface.</summary>
    public event EventHandler? ProviderSettingsRequested;

    /// <summary>Raised when the user chooses planning-only mode.</summary>
    public event EventHandler? PlanningOnlySelected;

    /// <summary>
    /// Binds the wizard to a supervisor session and project scope. Call it
    /// before the page is shown; without a session every command action stays
    /// disabled with its reason.
    /// </summary>
    /// <param name="session">The supervisor session, or null when none is open.</param>
    /// <param name="projectScope">The project scope the commands are attributed to.</param>
    public void Attach(SupervisorSession? session, string projectScope)
    {
        _session = session;
        _projectScope = projectScope ?? string.Empty;
        ApplyAvailability();
    }

    /// <summary>
    /// Renders the host CPU classification. An ARM64 host shows the
    /// <c>HOST_OUT_OF_SCOPE</c> hard stop and nothing else (BS §79.17).
    /// </summary>
    /// <param name="architecture">The host process architecture.</param>
    public void ApplyHostArchitecture(Architecture architecture)
    {
        var unsupported = architecture == Architecture.Arm64;
        var token = architecture switch
        {
            Architecture.X64 => "X64",
            Architecture.X86 => "X86",
            Architecture.Arm64 => "ARM64",
            Architecture.Arm => "ARM",
            _ => architecture.ToString().ToUpperInvariant(),
        };

        DetectedArchitectureText.Text = token;
        OutOfScopeSummaryText.Text = unsupported
            ? "Nirman builds Android applications on Windows 10 and Windows 11 for 64-bit x86. This PC reports an ARM64 processor, which the current host contract does not support."
            : string.Empty;

        OutOfScopeScroller.Visibility = unsupported ? Visibility.Visible : Visibility.Collapsed;
        WizardRoot.Visibility = unsupported ? Visibility.Collapsed : Visibility.Visible;

        if (unsupported)
        {
            CloseButton.IsEnabled = CloseRequested is not null;
            return;
        }

        StepBar.SelectedIndex = 0;
        ShowStep(0);
    }

    /// <summary>
    /// Applies the provisioning state a supervisor record reports. Callers pass
    /// the record's own token; an unknown token renders as not reported.
    /// </summary>
    /// <param name="state">The <c>ToolchainProvisioner</c> state token.</param>
    /// <param name="reachedStates">States the supervisor reported as reached, if any.</param>
    public void ApplyProvisioningState(string? state, IReadOnlyList<string>? reachedStates = null)
    {
        _provisionerState = state;
        _reachedStates = reachedStates ?? [];
        SetStatePill(state);
        RefreshProvisionerRows();
    }

    /// <summary>Renders the truthful waiting state while a command is in flight.</summary>
    /// <param name="waiting">Whether a command is running.</param>
    /// <param name="detail">What the wait is for.</param>
    public void SetWaiting(bool waiting, string? detail = null)
    {
        _busy = waiting;
        WaitingPanel.Visibility = waiting ? Visibility.Visible : Visibility.Collapsed;
        WaitingDetailText.Text = detail ?? "A command is running. Nothing is assumed while it runs.";
        ApplyAvailability();
    }

    /// <summary>Shows a supervisor failure or refusal in the state strip.</summary>
    /// <param name="message">The plain-language outcome.</param>
    public void ShowStatus(string message)
    {
        StateDetailText.Text = message;
    }

    /// <inheritdoc/>
    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (e.Parameter is SupervisorSession)
        {
            Attach(e.Parameter as SupervisorSession, _projectScope);
        }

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

    private void OnEscapeInvoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        CloseRequested?.Invoke(this, EventArgs.Empty);
    }

    private void OnCloseClicked(object sender, RoutedEventArgs e) =>
        CloseRequested?.Invoke(this, EventArgs.Empty);

    private void OnOpenProviderSettingsClicked(object sender, RoutedEventArgs e) =>
        ProviderSettingsRequested?.Invoke(this, EventArgs.Empty);

    private void OnPlanningOnlyClicked(object sender, RoutedEventArgs e)
    {
        PlanningOnlyChoice.IsChecked = true;
        PlanningOnlySelected?.Invoke(this, EventArgs.Empty);
    }

    private void OnCopyHostDetailsClicked(object sender, RoutedEventArgs e)
    {
        var details = string.Join(
            Environment.NewLine,
            "Nirman host preflight",
            $"host_platform: windows",
            $"host_architecture: {DetectedArchitectureText.Text}",
            "required_architecture: X64",
            "classification: HOST_OUT_OF_SCOPE",
            $"runtime: {RuntimeInformation.FrameworkDescription}");

        try
        {
            var package = new DataPackage();
            package.SetText(details);
            Clipboard.SetContent(package);
            StateDetailText.Text = "Host details copied to the clipboard.";
        }
        catch (Exception)
        {
            StateDetailText.Text = "The clipboard is not available; the host details were not copied.";
        }
    }

    private void OnStepChanged(object sender, SegmentedSelectionChangedEventArgs e)
    {
        if (!e.IsUserInitiated)
        {
            return;
        }

        ShowStep(e.SelectedIndex);
    }

    private void ShowStep(int index)
    {
        ToolchainStep.Visibility = index == 0 ? Visibility.Visible : Visibility.Collapsed;
        AccelerationStep.Visibility = index == 1 ? Visibility.Visible : Visibility.Collapsed;
        ProviderStep.Visibility = index == 2 ? Visibility.Visible : Visibility.Collapsed;
    }

    private async void OnRecheckClicked(object sender, RoutedEventArgs e) =>
        await RunPreflightAsync(provision: false);

    private async void OnProvisionClicked(object sender, RoutedEventArgs e) =>
        await RunPreflightAsync(provision: true);

    private async Task RunPreflightAsync(bool provision)
    {
        if (_busy)
        {
            return;
        }

        var availability = SpecialistActionAvailability.For("android.toolchain.preflight");
        if (!availability.IsServable)
        {
            ShowStatus(availability.AvailabilityLabel);
            return;
        }

        if (_session is not { IsConnected: true } session)
        {
            ShowStatus("Connect the supervisor before checking this PC.");
            return;
        }

        var sid = provision ? CurrentAccountSid() : null;
        if (provision && string.IsNullOrEmpty(sid))
        {
            ShowStatus("Provisioning needs the Windows account identity, which this process could not read.");
            return;
        }

        SetWaiting(true, provision
            ? "Asking the supervisor to provision the Android toolchain."
            : "Asking the supervisor to classify this PC.");

        try
        {
            _lifetime ??= new CancellationTokenSource();
            var response = await session.PreflightAndroidToolchainAsync(
                _projectScope,
                environmentId: null,
                taskId: null,
                provision,
                sid,
                _lifetime.Token);

            ApplyPreflightResult(response.Result);
        }
        catch (SupervisorCommandNotServedException exception)
        {
            ShowStatus(exception.Reason);
        }
        catch (SupervisorCommandException exception)
        {
            ShowStatus(exception.Message);
        }
        catch (OperationCanceledException)
        {
            ShowStatus("The check was cancelled.");
        }
        catch (Exception exception)
        {
            ShowStatus(SupervisorSession.DescribeFailure(exception).DisplayText);
        }
        finally
        {
            SetWaiting(false);
        }
    }

    private static string? CurrentAccountSid()
    {
        try
        {
            return WindowsIdentity.GetCurrent().User?.Value;
        }
        catch (Exception)
        {
            return null;
        }
    }

    private void ApplyPreflightResult(JsonElement? result)
    {
        if (result is not { ValueKind: JsonValueKind.Object } payload)
        {
            ShowStatus("The supervisor returned no preflight record.");
            return;
        }

        if (payload.TryGetProperty("environment", out var environment)
            && environment.ValueKind == JsonValueKind.Object)
        {
            var architecture = ReadString(environment, "host_architecture");
            if (architecture is not null)
            {
                DetectedArchitectureText.Text = architecture;
            }

            var runtimeValidation = ReadString(environment, "runtime_validation_available");
            var target = ReadString(environment, "target_platform");
            StateDetailText.Text = runtimeValidation is null
                ? "The supervisor classified this host. Target runtime validation was not reported."
                : $"Host classified. Target {target ?? "not reported"}; target runtime validation {runtimeValidation}.";
        }

        if (payload.TryGetProperty("provisioning", out var manifest)
            && manifest.ValueKind == JsonValueKind.Object)
        {
            DownloadBytesText.Text = FormatBytes(ReadUInt64(manifest, "downloadBytes"));
            RequiredFreeBytesText.Text = FormatBytes(ReadUInt64(manifest, "requiredFreeBytes"));
            LicenseDetailText.Text = ReadStringArray(manifest, "licenseHashes") is { Count: > 0 } hashes
                ? $"Licence hashes: {string.Join(", ", hashes)}"
                : "The manifest did not report licence hashes.";
        }

        if (payload.TryGetProperty("provisioned", out var provisioned)
            && provisioned.ValueKind == JsonValueKind.Object
            && provisioned.TryGetProperty("record", out var record)
            && record.ValueKind == JsonValueKind.Object)
        {
            ApplyProvisioningState(ReadString(record, "state"));

            FreeBytesText.Text = FormatBytes(ReadUInt64(record, "freeBytesObserved"))
                ?? FreeBytesText.Text;
            NetworkPathText.Text = ReadString(record, "networkPath") ?? "Not reported";
            HypervisorStateText.Text = ReadString(record, "hypervisorAction") is { Length: > 0 } action
                ? $"Hypervisor action reported: {action}"
                : "HYPERVISOR_REQUIRED";

            var consent = record.TryGetProperty("consent", out var consentElement)
                && consentElement.ValueKind == JsonValueKind.Object
                    ? consentElement
                    : default;
            if (consent.ValueKind == JsonValueKind.Object)
            {
                DownloadBytesText.Text = FormatBytes(ReadUInt64(consent, "downloadBytesShown"))
                    ?? DownloadBytesText.Text;
                RequiredFreeBytesText.Text = FormatBytes(ReadUInt64(consent, "requiredFreeBytesShown"))
                    ?? RequiredFreeBytesText.Text;
                FreeBytesText.Text = FormatBytes(ReadUInt64(consent, "freeBytesObserved"))
                    ?? FreeBytesText.Text;
            }

            if (string.Equals(_provisionerState, "CONSENT_REQUIRED", StringComparison.Ordinal))
            {
                StateDetailText.Text =
                    "The supervisor is waiting for the Android SDK Licence Agreement acceptance. "
                    + "This build's command surface cannot record a licence acceptance, so provisioning stays at CONSENT_REQUIRED.";
            }
        }

        if (payload.TryGetProperty("network", out var network)
            && network.ValueKind == JsonValueKind.Object)
        {
            NetworkPathText.Text = ReadString(network, "network_path")
                ?? ReadString(network, "networkPath")
                ?? NetworkPathText.Text;
        }
    }

    private void SetStatePill(string? state)
    {
        var tone = SpecialistTone.ForToken(state);
        var (backgroundKey, foregroundKey, borderKey) = SpecialistTone.KeysFor(tone);
        StateToken.Text = string.IsNullOrWhiteSpace(state) ? "NOT REPORTED" : state;
        StateGlyph.Text = SpecialistTone.GlyphFor(tone);
        StateGlyph.Foreground = ResolveBrush(foregroundKey);
        StatePillBorder.Background = ResolveBrush(backgroundKey);
        StatePillBorder.BorderBrush = ResolveBrush(borderKey);
        AutomationProperties.SetName(StatePillBorder, $"Provisioning state: {StateToken.Text}");
    }

    private void RefreshProvisionerRows()
    {
        var rows = new List<ProvisionerStepRow>(ProvisionerStates.Length);
        foreach (var (token, description) in ProvisionerStates)
        {
            var status = StatusFor(token);
            var tone = status switch
            {
                "Current" => SpecialistTone.Info,
                "Reached" => SpecialistTone.Success,
                "Not reached" => SpecialistTone.Neutral,
                _ => SpecialistTone.Neutral,
            };

            if (status == "Current")
            {
                tone = SpecialistTone.ForToken(token);
            }

            var (backgroundKey, foregroundKey, borderKey) = SpecialistTone.KeysFor(tone);
            rows.Add(new ProvisionerStepRow(
                token,
                description,
                status,
                SpecialistTone.GlyphFor(tone),
                ResolveBrush(backgroundKey),
                ResolveBrush(foregroundKey),
                ResolveBrush(borderKey),
                $"{token}, {description}: {status}."));
        }

        ProvisionerStepList.ItemsSource = rows;
    }

    private string StatusFor(string token)
    {
        if (_provisionerState is null)
        {
            return "Not reported";
        }

        if (string.Equals(_provisionerState, token, StringComparison.Ordinal))
        {
            return "Current";
        }

        if (_reachedStates.Contains(token, StringComparer.Ordinal))
        {
            return "Reached";
        }

        return "Not reached";
    }

    private void ApplyAvailability()
    {
        var recheck = SpecialistActionAvailability.For("android.toolchain.preflight");
        var provision = SpecialistActionAvailability.For("android.toolchain.preflight");
        var connected = _session is { IsConnected: true };
        var openToUser = !_busy && OutOfScopeScroller.Visibility != Visibility.Visible;

        RecheckButton.IsEnabled = recheck.IsServable && connected && openToUser;
        ProvisionButton.IsEnabled = provision.IsServable && connected && openToUser;

        var reason = !provision.IsServable
            ? provision.AvailabilityLabel
            : connected
                ? provision.AvailabilityLabel
                : "Open a project and connect the supervisor to run toolchain commands.";

        ToolTipService.SetToolTip(RecheckButton, reason);
        ToolTipService.SetToolTip(ProvisionButton, reason);
    }

    private Brush? ResolveBrush(string key) =>
        ThemeBrushResolver.TryGetBrush(key, this, out var brush) ? brush : null;

    private static string? ReadString(JsonElement element, string property) =>
        element.TryGetProperty(property, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;

    private static ulong? ReadUInt64(JsonElement element, string property) =>
        element.TryGetProperty(property, out var value) && value.TryGetUInt64(out var number)
            ? number
            : null;

    private static List<string>? ReadStringArray(JsonElement element, string property)
    {
        if (!element.TryGetProperty(property, out var value) || value.ValueKind != JsonValueKind.Array)
        {
            return null;
        }

        var items = new List<string>();
        foreach (var item in value.EnumerateArray())
        {
            if (item.ValueKind == JsonValueKind.String && item.GetString() is { Length: > 0 } text)
            {
                items.Add(text);
            }
        }

        return items;
    }

    private static string? FormatBytes(ulong? bytes) => bytes is not { } value
        ? null
        : value >= 1_000_000_000UL
            ? string.Format(CultureInfo.InvariantCulture, "{0:0.0} GB", value / 1_000_000_000d)
            : string.Format(CultureInfo.InvariantCulture, "{0:0.0} MB", value / 1_000_000d);
}
