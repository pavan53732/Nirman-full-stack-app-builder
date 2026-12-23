using System.Security.Principal;
using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Nirman.App.Helpers;
using Nirman.App.Services;

namespace Nirman.App.Views;

/// <summary>One tool row: a §9.2 tool name, its observed state, and its repair.</summary>
/// <param name="Tool">The tool as the diagnostics table names it.</param>
/// <param name="State">The five-state §9.2 token, or a §79.4 capability token for a prerequisite.</param>
/// <param name="Detail">What was observed, in one line.</param>
/// <param name="Repair">What Nirman will do, or what the user must decide.</param>
/// <param name="Glyph">The Segoe Fluent glyph for the tone.</param>
/// <param name="Background">The tinted pill fill.</param>
/// <param name="Foreground">The pill text tint.</param>
/// <param name="Border">The pill border.</param>
/// <param name="AccessibleName">What a screen reader announces.</param>
public sealed record DiagnosticsToolRow(
    string Tool,
    string State,
    string Detail,
    string Repair,
    string Glyph,
    Brush? Background,
    Brush? Foreground,
    Brush? Border,
    string AccessibleName);

/// <summary>One row of the twenty-four-id platform capability matrix.</summary>
/// <param name="CapabilityId">The canonical §79.7 capability id.</param>
/// <param name="Meaning">What the capability enables.</param>
/// <param name="State">AVAILABLE, REPAIRABLE, USER_REQUIRED, UNAVAILABLE, or NOT REPORTED.</param>
/// <param name="Background">The tinted pill fill.</param>
/// <param name="Foreground">The pill text tint.</param>
/// <param name="Border">The pill border.</param>
/// <param name="AccessibleName">What a screen reader announces.</param>
public sealed record DiagnosticsCapabilityRow(
    string CapabilityId,
    string Meaning,
    string State,
    Brush? Background,
    Brush? Foreground,
    Brush? Border,
    string AccessibleName);

/// <summary>One capability classification as the supervisor reported it.</summary>
/// <param name="CapabilityId">The canonical capability id.</param>
/// <param name="State">The §79.4 classification token.</param>
public sealed record DiagnosticsCapability(string CapabilityId, string State);

/// <summary>One observed prerequisite that is not satisfied.</summary>
/// <param name="Tool">The prerequisite identity.</param>
/// <param name="Detail">What the preflight observed.</param>
/// <param name="Repair">The remediation the supervisor recorded.</param>
/// <param name="State">The §79.4 classification the diagnostic carries, when it carries one.</param>
public sealed record DiagnosticsPrerequisite(string Tool, string Detail, string Repair, string State);

/// <summary>
/// The environment record a diagnostics surface renders. Every member maps to a
/// field of <c>EnvironmentCapabilityRecord</c> or to a preflight diagnostic; a
/// member left null renders as not reported rather than as a healthy value.
/// </summary>
/// <param name="HostPlatform">The recorded host platform and architecture.</param>
/// <param name="HostState">The host tool-observation classification.</param>
/// <param name="TargetPlatform">The recorded target platform.</param>
/// <param name="TargetState">The target artifact-build classification.</param>
/// <param name="ValidationPlatform">The recorded validation platform.</param>
/// <param name="ValidationState">The target runtime-validation classification.</param>
/// <param name="CertificationState">The certification gate classification, never inferred.</param>
/// <param name="Fingerprint">The environment fingerprint the record carries.</param>
/// <param name="InstalledTools">Tools the record reports a version for.</param>
/// <param name="Prerequisites">Prerequisites the preflight did not satisfy.</param>
/// <param name="Capabilities">The capability classifications the record carries.</param>
/// <param name="SecuritySoftware">What active real-time scanning means for this host.</param>
/// <param name="UserActions">The user actions the record requires.</param>
public sealed record DiagnosticsView(
    string? HostPlatform,
    string? HostState,
    string? TargetPlatform,
    string? TargetState,
    string? ValidationPlatform,
    string? ValidationState,
    string? CertificationState,
    string? Fingerprint,
    IReadOnlyList<KeyValuePair<string, string>>? InstalledTools,
    IReadOnlyList<DiagnosticsPrerequisite>? Prerequisites,
    IReadOnlyList<DiagnosticsCapability>? Capabilities,
    string? SecuritySoftware,
    IReadOnlyList<string>? UserActions);

/// <summary>
/// Environment diagnostics and repair (build spec §18, §9.2, §79).
/// <para>
/// The header keeps the four invariant states apart, so a host that classifies
/// its own toolchain never reads as target-runtime validation or certification
/// (BS §79.1). Classic classification uses the §79.4 four-state vocabulary and
/// tool rows use §9.2; a capability the record does not classify reads not
/// reported. Every repair action names what it will change before it runs and is
/// gated on a command this build serves.
/// </para>
/// </summary>
public sealed partial class DiagnosticsRepair : Page, IPageConnectionState
{
    /// <summary>
    /// The twenty-four capability ids of build spec §79.7 and the closed skill
    /// vocabulary of technical architecture §84.1, with what each one enables.
    /// </summary>
    private static readonly (string Id, string Meaning)[] CapabilityIds =
    [
        ("HOST_TOOL_OBSERVATION", "Host tool versions can be observed"),
        ("ENVIRONMENT_REPAIR", "The environment can be repaired from the manifest"),
        ("WINDOWS_HOST_TOOLCHAIN", "The Windows host toolchain is present"),
        ("WINDOWS_NATIVE_EXECUTION", "Windows host binaries can be launched and observed"),
        ("ANDROID_BUILD_TOOLCHAIN", "JDK, Gradle, Android SDK, and platform-tools are present"),
        ("ANDROID_EMULATOR_EXECUTION", "The managed emulator boots with acceleration"),
        ("DESIGN_IMPORT", "Design files and tokens can be imported"),
        ("ANDROID_SOURCE_ENGINEERING", "Android source can be generated and edited"),
        ("ANDROID_BUILD", "An APK can be produced from the project"),
        ("ANDROID_INSTALL_LAUNCH", "The APK installs and launches on the emulator"),
        ("ANDROID_UI_OBSERVATION", "The UI hierarchy can be captured"),
        ("ANDROID_INTERACTION_EXECUTION", "Input can be injected deterministically"),
        ("ANDROID_LOGCAT_DIAGNOSTICS", "Logcat can be captured for diagnosis"),
        ("ANDROID_VISUAL_VALIDATION", "Screenshots can be compared with the design"),
        ("ANDROID_ACCESSIBILITY_VALIDATION", "Accessibility can be scanned"),
        ("ANDROID_PERFORMANCE_VALIDATION", "Startup, memory, and frame timing can be observed"),
        ("ANDROID_BACKGROUND_EXECUTION", "WorkManager and background work can be observed"),
        ("ANDROID_NATIVE_DEVICE_CAPABILITIES", "Camera, sensors, and location; BLE and NFC excluded"),
        ("ANDROID_NETWORK_INTEGRATION", "Network integrations can be exercised"),
        ("ANDROID_AUTHENTICATION", "Authentication flows can be exercised"),
        ("ANDROID_PACKAGING", "Bundles and asset packs can be produced"),
        ("ANDROID_ARTIFACT_INSPECTION", "APK and AAB content can be inspected"),
        ("ANDROID_SIGNING_INSPECTION", "Signing configuration and fingerprints can be verified"),
        ("ANDROID_RELEASE_VALIDATION", "Lint, quality, and performance gates can be verified"),
    ];

    private readonly PageSurfaceState _surface;
    private SupervisorSession? _session;
    private CancellationTokenSource? _lifetime;
    private string _projectScope = string.Empty;
    private bool _busy;

    /// <summary>
    /// Creates the diagnostics surface in its loading state, so its first paint
    /// is a skeleton rather than an empty line that reads like an absent record.
    /// </summary>
    public DiagnosticsRepair()
    {
        InitializeComponent();
        _surface = new PageSurfaceState(LoadingState, ConnectionBand);
        RenderEnvironment(null);
        ApplyAvailability();
    }

    /// <summary>Whether this page is still assembling the environment record it displays.</summary>
    public bool IsLoading
    {
        get => _surface.IsLoading;
        set => _surface.IsLoading = value;
    }

    /// <summary>
    /// States this page's own connection condition, so a stale or offline
    /// environment record says so on the page instead of only in the shell banner.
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
    /// Renders an environment record. A null record renders the empty state: no
    /// capability is claimed and every row reads not reported.
    /// </summary>
    /// <param name="view">The environment projection, or null.</param>
    public void ApplyEnvironment(DiagnosticsView? view)
    {
        RenderEnvironment(view);
        IsLoading = false;
    }

    private void RenderEnvironment(DiagnosticsView? view)
    {
        HostValueText.Text = Blank(view?.HostPlatform);
        TargetValueText.Text = Blank(view?.TargetPlatform);
        ValidationValueText.Text = Blank(view?.ValidationPlatform);
        CertificationValueText.Text = "Not reported for this record";

        SetToken(HostTokenText, view?.HostState, "host tool observation");
        SetToken(TargetTokenText, view?.TargetState, "target artifact build");
        SetToken(ValidationTokenText, view?.ValidationState, "target runtime validation");
        SetToken(CertificationTokenText, view?.CertificationState, "certification");

        EnvironmentDetailText.Text = view?.Fingerprint is { Length: > 0 } fingerprint
            ? $"Environment fingerprint {fingerprint}. Host, target, validation, and certification are separate states."
            : "No preflight record has been read yet. Re-check the environment to classify this PC.";

        var rows = new List<DiagnosticsToolRow>();
        foreach (var (tool, version) in view?.InstalledTools ?? [])
        {
            rows.Add(BuildRow(tool, "installed", $"Version {version}", "No action needed.", SpecialistTone.Info));
        }

        foreach (var prerequisite in view?.Prerequisites ?? [])
        {
            var state = string.IsNullOrWhiteSpace(prerequisite.State) ? "NOT REPORTED" : prerequisite.State;
            rows.Add(BuildRow(
                prerequisite.Tool,
                state,
                prerequisite.Detail,
                prerequisite.Repair,
                SpecialistTone.ForToken(state)));
        }

        foreach (var action in view?.UserActions ?? [])
        {
            rows.Add(BuildRow(
                "Action needed from you",
                "USER_REQUIRED",
                action,
                "This decision is only yours; nothing is applied on your behalf.",
                SpecialistTone.Warning));
        }

        ToolList.ItemsSource = rows;
        ToolList.Visibility = rows.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        ToolsEmptyText.Visibility = rows.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        ToolsEmptyText.Text = view is null
            ? "No tool observation has been reported."
            : "The record lists no tool that needs attention.";

        SetToken(LongPathTokenText, FindCapability(view, "path_length"), "long-path capability");
        LongPathDetailText.Text = FindCapability(view, "path_length") is null
            ? "Workspaces live under a short deterministic root, so most paths stay well inside the legacy limit."
            : "The effective maximum path length and long-path policy were observed at preflight. Enabling long paths needs elevation and a restart, so it is your decision.";

        SetToken(SecurityTokenText, FindCapability(view, "security_software_interference"), "security software");
        SecurityDetailText.Text = view?.SecuritySoftware is { Length: > 0 } security
            ? security
            : "Real-time scanning over the workspace, Gradle home, or toolchain is a performance consequence, not a failure. Adding an exclusion is your decision and needs elevation.";

        SetToken(HypervisorTokenText, FindCapability(view, "hypervisor_availability"), "hypervisor availability");
        HypervisorDetailText.Text = FindCapability(view, "hypervisor_availability") is { Length: > 0 } hypervisor
            ? $"Firmware virtualization and the hypervisor platform were classified {hypervisor}. Only one accelerator may be active."
            : "Only one accelerator may be active. If Hyper-V, VBS, WSL2, or Sandbox runs, Nirman enables the Windows Hypervisor Platform instead of installing a driver.";

        ApplyCapabilities(view?.Capabilities);
    }

    /// <summary>
    /// Applies the supervisor's <c>android.toolchain.preflight</c> result.
    /// </summary>
    /// <param name="result">The command result element.</param>
    public void ApplyPreflightResult(JsonElement? result)
    {
        if (result is not { ValueKind: JsonValueKind.Object } payload
            || !payload.TryGetProperty("environment", out var environment)
            || environment.ValueKind != JsonValueKind.Object)
        {
            EnvironmentDetailText.Text = "The supervisor returned no environment record.";
            return;
        }

        var hostPlatform = ReadString(environment, "host_platform");
        var hostArchitecture = ReadString(environment, "host_architecture");
        var targetPlatform = ReadString(environment, "target_platform");
        var capabilities = ReadCapabilities(environment);

        var installed = new List<KeyValuePair<string, string>>();
        if (environment.TryGetProperty("tool_versions", out var versions)
            && versions.ValueKind == JsonValueKind.Object)
        {
            foreach (var property in versions.EnumerateObject())
            {
                if (property.Value.ValueKind == JsonValueKind.String
                    && property.Value.GetString() is { Length: > 0 } version)
                {
                    installed.Add(new KeyValuePair<string, string>(property.Name, version));
                }
            }
        }

        var prerequisites = new List<DiagnosticsPrerequisite>();
        if (payload.TryGetProperty("diagnostics", out var diagnostics)
            && diagnostics.ValueKind == JsonValueKind.Array)
        {
            foreach (var diagnostic in diagnostics.EnumerateArray())
            {
                if (diagnostic.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }

                var state = diagnostic.TryGetProperty("status", out var status)
                    && status.ValueKind == JsonValueKind.Array
                    && status.GetArrayLength() > 0
                    && status[0].ValueKind == JsonValueKind.String
                        ? status[0].GetString() ?? string.Empty
                        : string.Empty;

                prerequisites.Add(new DiagnosticsPrerequisite(
                    ReadString(diagnostic, "kind") ?? "Unnamed prerequisite",
                    ReadString(diagnostic, "message") ?? "No observation detail was reported.",
                    ReadString(diagnostic, "remediation") ?? "Nirman provisions this component from its signed manifest.",
                    state));
            }
        }

        var userActions = new List<string>();
        if (environment.TryGetProperty("required_user_actions", out var actions)
            && actions.ValueKind == JsonValueKind.Array)
        {
            foreach (var action in actions.EnumerateArray())
            {
                if (action.ValueKind == JsonValueKind.String && action.GetString() is { Length: > 0 } text)
                {
                    userActions.Add(text);
                }
            }
        }

        ApplyEnvironment(new DiagnosticsView(
            HostPlatform: hostPlatform is null ? null : $"{hostPlatform} {hostArchitecture}".Trim(),
            HostState: CapabilityOf(capabilities, "HOST_TOOL_OBSERVATION"),
            TargetPlatform: targetPlatform,
            TargetState: CapabilityOf(capabilities, "ANDROID_BUILD"),
            ValidationPlatform: "Android emulator (Nirman-managed)",
            ValidationState: ReadString(environment, "runtime_validation_available"),
            CertificationState: null,
            Fingerprint: ReadString(environment, "environment_fingerprint"),
            InstalledTools: installed,
            Prerequisites: prerequisites,
            Capabilities: capabilities,
            SecuritySoftware: ReadString(environment, "security_software_interference"),
            UserActions: userActions));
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

    private async void OnRecheckClicked(object sender, RoutedEventArgs e) =>
        await RunPreflightAsync(provision: false);

    private async void OnRepairClicked(object sender, RoutedEventArgs e) =>
        await RunPreflightAsync(provision: true);

    private async Task RunPreflightAsync(bool provision)
    {
        if (_busy)
        {
            return;
        }

        var gate = SpecialistActionAvailability.For("android.toolchain.preflight");
        if (!gate.IsServable)
        {
            EnvironmentDetailText.Text = gate.AvailabilityLabel;
            return;
        }

        if (_session is not { IsConnected: true } session)
        {
            EnvironmentDetailText.Text = "Connect the supervisor before checking the environment.";
            return;
        }

        var sid = provision ? CurrentAccountSid() : null;
        if (provision && string.IsNullOrEmpty(sid))
        {
            EnvironmentDetailText.Text = "Provisioning needs the Windows account identity, which this process could not read.";
            return;
        }

        _busy = true;
        ApplyAvailability();
        EnvironmentDetailText.Text = provision
            ? "The supervisor is provisioning the components its manifest names."
            : "The supervisor is re-reading this PC.";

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
            EnvironmentDetailText.Text = exception.Reason;
        }
        catch (SupervisorCommandException exception)
        {
            EnvironmentDetailText.Text = exception.Message;
        }
        catch (OperationCanceledException)
        {
            EnvironmentDetailText.Text = "The check was cancelled.";
        }
        catch (Exception exception)
        {
            EnvironmentDetailText.Text = SupervisorSession.DescribeFailure(exception).DisplayText;
        }
        finally
        {
            _busy = false;
            ApplyAvailability();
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

    private DiagnosticsToolRow BuildRow(
        string tool,
        string state,
        string detail,
        string repair,
        string tone)
    {
        var (backgroundKey, foregroundKey, borderKey) = SpecialistTone.KeysFor(tone);
        return new DiagnosticsToolRow(
            tool,
            state,
            detail,
            repair,
            SpecialistTone.GlyphFor(tone),
            ResolveBrush(backgroundKey),
            ResolveBrush(foregroundKey),
            ResolveBrush(borderKey),
            $"{tool}: {state}. {detail} {repair}");
    }

    private void ApplyCapabilities(IReadOnlyList<DiagnosticsCapability>? capabilities)
    {
        var rows = new List<DiagnosticsCapabilityRow>(CapabilityIds.Length);
        foreach (var (id, meaning) in CapabilityIds)
        {
            var state = CapabilityOf(capabilities, id) ?? "NOT REPORTED";
            var tone = SpecialistTone.ForToken(state);
            var (backgroundKey, foregroundKey, borderKey) = SpecialistTone.KeysFor(tone);
            rows.Add(new DiagnosticsCapabilityRow(
                id,
                meaning,
                state,
                ResolveBrush(backgroundKey),
                ResolveBrush(foregroundKey),
                ResolveBrush(borderKey),
                $"{id}, {meaning}: {state}."));
        }

        CapabilityList.ItemsSource = rows;
    }

    private void SetToken(TextBlock target, string? token, string subject)
    {
        var tone = SpecialistTone.ForToken(token);
        target.Text = string.IsNullOrWhiteSpace(token) ? "NOT REPORTED" : token;
        target.Foreground = ResolveBrush(SpecialistTone.KeysFor(tone).ForegroundKey);
        AutomationProperties.SetName(target, $"{subject}: {target.Text}");
    }

    private void ApplyAvailability()
    {
        var gate = SpecialistActionAvailability.For("android.toolchain.preflight");
        var connected = _session is { IsConnected: true };
        RecheckButton.IsEnabled = gate.IsServable && connected && !_busy;
        RepairButton.IsEnabled = gate.IsServable && connected && !_busy;

        var reason = !gate.IsServable
            ? gate.AvailabilityLabel
            : connected
                ? gate.AvailabilityLabel
                : "Connect the supervisor to check or repair the environment.";

        ToolTipService.SetToolTip(RecheckButton, reason);
        ToolTipService.SetToolTip(RepairButton, reason);
        RepairAvailabilityText.Text = reason;
    }

    private static string? FindCapability(DiagnosticsView? view, string capabilityId) =>
        CapabilityOf(view?.Capabilities, capabilityId);

    private static string? CapabilityOf(IReadOnlyList<DiagnosticsCapability>? capabilities, string capabilityId)
    {
        if (capabilities is null)
        {
            return null;
        }

        foreach (var capability in capabilities)
        {
            if (string.Equals(capability.CapabilityId, capabilityId, StringComparison.Ordinal))
            {
                return capability.State;
            }
        }

        return null;
    }

    private static List<DiagnosticsCapability> ReadCapabilities(JsonElement environment)
    {
        if (!environment.TryGetProperty("capability_results", out var results)
            || results.ValueKind != JsonValueKind.Object)
        {
            return [];
        }

        var capabilities = new List<DiagnosticsCapability>();
        foreach (var property in results.EnumerateObject())
        {
            if (property.Value.ValueKind == JsonValueKind.String
                && property.Value.GetString() is { Length: > 0 } state)
            {
                capabilities.Add(new DiagnosticsCapability(property.Name, state));
            }
        }

        return capabilities;
    }

    private static string? ReadString(JsonElement element, string property) =>
        element.TryGetProperty(property, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;

    private Brush? ResolveBrush(string key) =>
        ThemeBrushResolver.TryGetBrush(key, this, out var brush) ? brush : null;
}
