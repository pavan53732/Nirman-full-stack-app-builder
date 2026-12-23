using System.Diagnostics.CodeAnalysis;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Nirman.App.Helpers;
using Nirman.App.Presentation;
using Nirman.App.Services;

namespace Nirman.App.Views;

/// <summary>One step of the six-step provider connection test.</summary>
/// <param name="Number">The step number, 1 to 6.</param>
/// <param name="Label">What the step checks, in plain language.</param>
/// <param name="State">Not run, Running, Confirmed, or Failed.</param>
/// <param name="Glyph">The Segoe Fluent glyph for the state.</param>
/// <param name="Accent">The state color; the state is also always spelled out.</param>
public sealed record ConnectionTestStep(int Number, string Label, string State, string Glyph, Brush? Accent)
{
    /// <summary>The step has not run yet.</summary>
    public const string NotRun = "Not run";

    /// <summary>The step is running.</summary>
    public const string Running = "Running";

    /// <summary>The step passed.</summary>
    public const string Confirmed = "Confirmed";

    /// <summary>The step failed.</summary>
    public const string Failed = "Failed";

    /// <summary>The state in words, so it is never conveyed by color alone.</summary>
    public string StateText => State;

    /// <summary>What a screen reader announces for the row.</summary>
    public string AccessibleSummary => $"Step {Number}, {Label}: {State}.";
}

/// <summary>One of the thirteen capability badges, prepared for display.</summary>
/// <param name="TextLabel">The badge label and its provenance in words.</param>
/// <param name="Detail">What the evidence behind the badge is.</param>
/// <param name="Background">The tinted pill fill.</param>
/// <param name="Foreground">The pill text color.</param>
/// <param name="Border">The pill border.</param>
/// <param name="AccessibleSummary">What a screen reader announces.</param>
public sealed record CapabilityBadgeTile(
    string TextLabel,
    string Detail,
    Brush? Background,
    Brush? Foreground,
    Brush? Border,
    string AccessibleSummary);

/// <summary>One read-only sandbox profile of build spec §26.5.</summary>
/// <param name="Name">The profile name.</param>
/// <param name="Isolation">Its isolation approach.</param>
/// <param name="IntendedUse">What it is intended for.</param>
public sealed record SandboxProfileRow(string Name, string Isolation, string IntendedUse);

/// <summary>
/// The settings surface: provider profile references and their capability
/// badges, the visual theme and display preferences, the read-only sandbox
/// profile set, and application information. It holds view preferences only;
/// provider, policy, and credential truth stay with the supervisor (AGENTS.md
/// §3, BS §18, TA §24.3).
/// </summary>
[SuppressMessage(
    "Design",
    "CA1001:Types that own disposable fields should be disposable",
    Justification = "The page disposes its cancellation source in OnNavigatedFrom; WinUI pages are not disposable.")]
public sealed partial class SettingsPage : Page, IPageConnectionState
{
    /// <summary>The five canonical sandbox profiles of build spec §26.5.</summary>
    private static readonly SandboxProfileRow[] SandboxProfiles =
    [
        new("Trusted local", "User process with workspace and command policy.",
            "Fast development on trusted repositories."),
        new("Restricted process", "Windows job object, restricted token, controlled environment, workspace-only paths.",
            "The default for autonomous execution."),
        new("High-risk restricted process",
            "Restricted token, isolated workspace ACLs, filtered environment, strict job-object limits, and a disposable emulator snapshot.",
            "High-risk builds, untrusted dependencies, or hostile repositories."),
        new("Disposable/Isolated",
            "Temporary, fully isolated environment destroyed after use, with no access to the durable workspace, credentials, or host state.",
            "Unverified packages and untrusted code execution."),
        new("Review-only", "No write access and no arbitrary process execution.",
            "Diff, security, and architecture analysis."),
    ];

    /// <summary>The six steps of the connection test, in order.</summary>
    private static readonly string[] TestStepLabels =
    [
        "The profile fields are complete",
        "The base URL is a safe http or https address",
        "This build serves the provider settings and test commands",
        "The supervisor stored the key, or the profile already has one",
        "The supervisor accepted the test request",
        "The provider answered the test prompt",
    ];

    private readonly CancellationTokenSource _lifetime = new();
    private readonly PageSurfaceState _surface;
    private readonly Dictionary<string, JsonObject> _profiles = new(StringComparer.Ordinal);
    private readonly string[] _testStates = [.. Enumerable.Repeat(ConnectionTestStep.NotRun, TestStepLabels.Length)];
    private MainWindow? _shell;
    private UiPreferences _preferences = UiPreferences.Default;
    private ProviderProfileDraft? _testedDraft;
    private bool _loading;
    private bool _busy;

    /// <summary>
    /// Creates the page in its loading state, so its first paint is a skeleton
    /// rather than an empty canvas that reads like absent settings.
    /// </summary>
    public SettingsPage()
    {
        InitializeComponent();
        _surface = new PageSurfaceState(LoadingState, ConnectionBand);
        Loaded += OnPageLoaded;
    }

    /// <summary>Whether this page is still assembling the settings it displays.</summary>
    public bool IsLoading
    {
        get => _surface.IsLoading;
        set => _surface.IsLoading = value;
    }

    /// <summary>
    /// States this page's own connection condition, so a stale or offline window
    /// says so on the page instead of only in the shell banner.
    /// </summary>
    /// <param name="state">The condition to show.</param>
    public void ApplyConnectionState(PageConnectionState state) => _surface.Connection = state;

    private bool ProviderCommandsAvailable =>
        _shell?.OpenProjectScope is not null
        && CommandAvailabilityCatalog.IsServable("settings.update_provider")
        && CommandAvailabilityCatalog.IsServable("provider.test");

    /// <inheritdoc />
    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        _shell = e.Parameter as MainWindow ?? App.MainWindow as MainWindow;
        ApplyConnectionState(_shell?.SurfaceConnectionState ?? PageConnectionState.Connected);
        _preferences = _shell?.PreferencesStore.Load() ?? UiPreferences.Default;

        _loading = true;
        ModeCombo.ItemsSource = ProviderProfileDraft.CompatibilityModes;
        ModeCombo.SelectedIndex = 0;
        RefreshProtocolChoices();
        LogLevelCombo.ItemsSource = LogBuffer.Levels;
        LogLevelCombo.SelectedItem = _preferences.LogLevelFilter;
        ExpandGraphToggle.IsOn = _preferences.ExpandTaskGraphByDefault;
        SelectThemeRadio(_preferences.Theme);
        _loading = false;

        SandboxProfileList.ItemsSource = SandboxProfiles;
        AppVersionText.Text = "Nirman "
            + (typeof(App).Assembly.GetName().Version?.ToString() ?? "version unknown")
            + ". A Windows desktop host for building native Android applications.";
        RuntimeText.Text = string.Create(
            CultureInfo.InvariantCulture,
            $".NET {Environment.Version} on {RuntimeInformation.OSDescription}, {RuntimeInformation.ProcessArchitecture} process.");
        CommandServedText.Text = string.Create(
            CultureInfo.InvariantCulture,
            $"{CommandAvailabilityCatalog.ServedCount} of {CommandAvailabilityCatalog.All.Count} supervisor commands are served by this build.");

        ResetEditor();
        RefreshProfileList();
        UpdateProviderAvailability();
        CategoryRail.SelectedIndex = 0;
    }

    /// <summary>
    /// Leaves the loading state after the first layout pass. This page reads its
    /// settings from the local preference store and the shell's command table,
    /// both of which are already in memory, so the skeleton covers exactly the
    /// frame before the canvas is laid out and never stands in for missing data.
    /// </summary>
    private void OnPageLoaded(object sender, RoutedEventArgs e)
    {
        Loaded -= OnPageLoaded;
        DispatcherQueue.TryEnqueue(() => IsLoading = false);
    }

    /// <inheritdoc />
    protected override void OnNavigatedFrom(NavigationEventArgs e)
    {
        base.OnNavigatedFrom(e);
        _lifetime.Cancel();
    }

    // ----- categories and navigation ---------------------------------------

    private void OnEscapeInvoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        Leave();
    }

    private void OnBackClicked(object sender, RoutedEventArgs e) => Leave();

    private void Leave() => _shell?.LeaveSettings();

    private void OnCategorySelected(object sender, SelectionChangedEventArgs e)
    {
        var section = CategoryRail.SelectedIndex switch
        {
            1 => AppearanceSection,
            2 => PolicySection,
            3 => AboutSection,
            _ => ProvidersSection,
        };

        ScrollToSection(section);
    }

    private void ScrollToSection(FrameworkElement section)
    {
        try
        {
            var offset = section.TransformToVisual(SettingsCanvas)
                .TransformPoint(new Windows.Foundation.Point(0, 0)).Y;
            SettingsScroller.ChangeView(null, Math.Max(0, offset - 8), null, MotionHelper.IsReducedMotion);
        }
        catch (ArgumentException)
        {
            // The section is not laid out yet; the rail selection alone still
            // identifies the category the user chose.
        }
    }

    // ----- preferences -----------------------------------------------------

    private void SelectThemeRadio(string theme)
    {
        switch (theme)
        {
            case "LIGHT":
                ThemeLightRadio.IsChecked = true;
                break;
            case "DARK":
                ThemeDarkRadio.IsChecked = true;
                break;
            default:
                ThemeSystemRadio.IsChecked = true;
                break;
        }
    }

    private async void OnThemeSwatchChecked(object sender, RoutedEventArgs e)
    {
        if (_loading || sender is not FrameworkElement { Tag: string theme })
        {
            return;
        }

        _preferences = _preferences with { Theme = theme };
        await SavePreferencesAsync();
    }

    private async void OnLogLevelChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_loading || LogLevelCombo.SelectedItem is not string level)
        {
            return;
        }

        _preferences = _preferences with { LogLevelFilter = level };
        await SavePreferencesAsync();
    }

    private async void OnExpandGraphToggled(object sender, RoutedEventArgs e)
    {
        if (_loading)
        {
            return;
        }

        _preferences = _preferences with { ExpandTaskGraphByDefault = ExpandGraphToggle.IsOn };
        await SavePreferencesAsync();
    }

    private async Task SavePreferencesAsync()
    {
        if (_shell is null)
        {
            return;
        }

        try
        {
            await _shell.PreferencesStore.SaveAsync(_preferences, _lifetime.Token);
            _shell.ApplyTheme(_preferences.Theme);
        }
        catch (OperationCanceledException)
        {
            // The surface was left mid-save; the store keeps the previous file.
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            _shell.ReportError("The preference could not be saved: " + ex.Message);
        }
    }

    // ----- provider profiles -----------------------------------------------

    private void UpdateProviderAvailability()
    {
        var served = CommandAvailabilityCatalog.IsServable("settings.update_provider");
        string? reason = null;
        if (!served)
        {
            reason = CommandAvailabilityCatalog.UnavailableReason("settings.update_provider")
                ?? "This build does not serve provider settings.";
        }
        else if (_shell?.OpenProjectScope is null)
        {
            reason = "Open a project to create or change a provider profile: the supervisor binds provider settings to one project.";
        }

        ProviderAvailabilityText.Text = reason is null ? string.Empty : "Provider editing is unavailable here. " + reason;
        ProviderAvailabilityText.Visibility = reason is null ? Visibility.Collapsed : Visibility.Visible;
        UpdateEditorState();
    }

    private void UpdateEditorState()
    {
        var available = ProviderCommandsAvailable && !_busy;
        NewProfileButton.IsEnabled = available;
        TestButton.IsEnabled = available;
        SaveButton.IsEnabled = available && _testedDraft is not null;
        RemoveProfileButton.IsEnabled = available && ProfileList.SelectedItem is ProviderProfileReference;
    }

    private void RefreshProfileList(string? selectProfileId = null)
    {
        var references = new List<ProviderProfileReference>();
        foreach (var json in _profiles.Values)
        {
            var read = ProviderProfileProjection.Read(JsonSerializer.SerializeToElement(json));
            if (read.Profile is { } profile)
            {
                references.Add(profile);
            }
            else
            {
                ShowEditorProblems(read.Problems);
            }
        }

        references.Sort(static (left, right) =>
            string.CompareOrdinal(left.DisplayName, right.DisplayName));
        ProfileList.ItemsSource = references;
        ProfileEmptyText.Visibility = references.Count == 0 ? Visibility.Visible : Visibility.Collapsed;

        if (selectProfileId is not null)
        {
            ProfileList.SelectedItem = references.Find(profile =>
                string.Equals(profile.ProfileId, selectProfileId, StringComparison.Ordinal));
        }

        UpdateEditorState();
    }

    private void OnProfileSelected(object sender, SelectionChangedEventArgs e)
    {
        if (ProfileList.SelectedItem is not ProviderProfileReference profile)
        {
            UpdateEditorState();
            return;
        }

        if (!_profiles.TryGetValue(profile.ProfileId, out var json))
        {
            UpdateEditorState();
            return;
        }

        _loading = true;
        DisplayNameBox.Text = profile.DisplayName;
        ProfileIdBox.Text = profile.ProfileId;
        BaseUrlBox.Text = profile.BaseUrl;
        ModelBox.Text = profile.ModelId;
        ModeCombo.SelectedItem = ReadText(json, "compatibilityMode") ?? ProviderProfileDraft.CompatibilityModes[0];
        RefreshProtocolChoices();
        ProtocolCombo.SelectedItem = ReadText(json, "protocol");
        ApiKeyBox.Password = string.Empty;
        CredentialText.Text = profile.CredentialSummary;
        _loading = false;

        InvalidateTest();
        ClearEditorProblems();
        RefreshBadges(json);
        UpdateEditorState();
    }

    private void OnNewProfileClicked(object sender, RoutedEventArgs e)
    {
        ProfileList.SelectedItem = null;
        ResetEditor();
        DisplayNameBox.Focus(FocusState.Programmatic);
    }

    private void ResetEditor()
    {
        _loading = true;
        DisplayNameBox.Text = string.Empty;
        ProfileIdBox.Text = string.Empty;
        BaseUrlBox.Text = string.Empty;
        ModelBox.Text = string.Empty;
        ApiKeyBox.Password = string.Empty;
        ModeCombo.SelectedIndex = 0;
        RefreshProtocolChoices();
        ProtocolCombo.SelectedIndex = 0;
        CredentialText.Text = "No credential configured. A key you paste is stored by the supervisor and never shown again.";
        _loading = false;

        InvalidateTest();
        ClearEditorProblems();
        RefreshBadges(null);
        UpdateEditorState();
    }

    private async void OnRemoveProfileClicked(object sender, RoutedEventArgs e) => await RemoveProfileAsync();

    private async Task RemoveProfileAsync()
    {
        if (ProfileList.SelectedItem is not ProviderProfileReference selected
            || !_profiles.TryGetValue(selected.ProfileId, out var json)
            || _shell is null)
        {
            return;
        }

        _busy = true;
        UpdateEditorState();
        try
        {
            json["enabled"] = false;
            json["status"] = "disabled";
            var session = await _shell.GetShellSessionAsync(_lifetime.Token).ConfigureAwait(true);
            await session.UpdateProviderProfileAsync(
                _shell.OpenProjectScope!,
                json,
                apiKey: null,
                _lifetime.Token).ConfigureAwait(true);
            _profiles.Remove(selected.ProfileId);
            RefreshProfileList();
            ResetEditor();
            TestSummaryText.Text = $"'{selected.DisplayName}' was saved as disabled. "
                + "This build has no delete command for provider profiles, so the supervisor keeps the record.";
        }
        catch (SupervisorCommandException ex)
        {
            ShowEditorProblems([$"The supervisor refused the change ({ex.Code}): {ex.Message}"]);
        }
        catch (Exception ex) when (IsTransportFailure(ex))
        {
            ProviderAvailabilityText.Text = "Provider editing is unavailable here. The local supervisor could not be reached: " + ex.Message;
            ProviderAvailabilityText.Visibility = Visibility.Visible;
        }
        finally
        {
            _busy = false;
            UpdateEditorState();
        }
    }

    private void OnEditorTextChanged(object sender, TextChangedEventArgs e) => InvalidateForEdit();

    private void OnEditorSelectionChanged(object sender, SelectionChangedEventArgs e) => InvalidateForEdit();

    private void OnApiKeyChanged(object sender, RoutedEventArgs e) => InvalidateForEdit();

    private void OnCompatibilityModeChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_loading)
        {
            return;
        }

        RefreshProtocolChoices();
        InvalidateForEdit();
    }

    private void InvalidateForEdit()
    {
        if (_loading)
        {
            return;
        }

        InvalidateTest();
        ClearEditorProblems();
    }

    private void RefreshProtocolChoices()
    {
        var mode = ModeCombo.SelectedItem as string ?? ProviderProfileDraft.CompatibilityModes[0];
        var protocols = ProviderProfileDraft.ProtocolsFor(mode);
        var previous = ProtocolCombo.SelectedItem as string;
        ProtocolCombo.ItemsSource = protocols;
        ProtocolCombo.SelectedItem = previous is not null && protocols.Contains(previous, StringComparer.Ordinal)
            ? previous
            : protocols.Count > 0 ? protocols[0] : null;
    }

    /// <summary>Builds the draft from the editor fields; validation is a separate step.</summary>
    private ProviderProfileDraft CurrentDraft()
    {
        var mode = ModeCombo.SelectedItem as string ?? ProviderProfileDraft.CompatibilityModes[0];
        var permitted = ProviderProfileDraft.ProtocolsFor(mode);
        var protocol = ProtocolCombo.SelectedItem as string
            ?? (permitted.Count > 0 ? permitted[0] : "chat_completions");
        return new ProviderProfileDraft(
            ProfileIdBox.Text.Trim(),
            DisplayNameBox.Text.Trim(),
            BaseUrlBox.Text.Trim(),
            ModelBox.Text.Trim(),
            mode,
            protocol);
    }

    private void InvalidateTest()
    {
        _testedDraft = null;
        Array.Fill(_testStates, ConnectionTestStep.NotRun);
        RenderTestSteps();
        TestSummaryText.Text = string.Empty;
    }

    private void RenderTestSteps()
    {
        var rows = new List<ConnectionTestStep>(TestStepLabels.Length);
        for (var index = 0; index < TestStepLabels.Length; index++)
        {
            var state = _testStates[index];
            rows.Add(new ConnectionTestStep(
                index + 1,
                TestStepLabels[index],
                state,
                GlyphFor(state),
                AccentFor(state)));
        }

        TestStepsList.ItemsSource = rows;
    }

    private static string GlyphFor(string state) => state switch
    {
        ConnectionTestStep.Confirmed => "\uE73E",
        ConnectionTestStep.Failed => "\uE711",
        ConnectionTestStep.Running => "\uE895",
        _ => "\uEA3A",
    };

    private Brush? AccentFor(string state) => state switch
    {
        ConnectionTestStep.Confirmed => ResolveBrush("NirmanSuccessFgBrush"),
        ConnectionTestStep.Failed => ResolveBrush("NirmanErrorFgBrush"),
        ConnectionTestStep.Running => ResolveBrush("NirmanInfoFgBrush"),
        _ => ResolveBrush("NirmanTextMutedBrush"),
    };

    private async void OnTestConnectionClicked(object sender, RoutedEventArgs e) => await TestConnectionAsync();

    private async Task TestConnectionAsync()
    {
        if (_busy || _shell is null)
        {
            return;
        }

        _testedDraft = null;
        Array.Fill(_testStates, ConnectionTestStep.NotRun);
        ClearEditorProblems();
        UpdateEditorState();

        var draft = CurrentDraft();
        var problems = draft.Problems();
        if (problems.Count > 0)
        {
            _testStates[0] = ConnectionTestStep.Failed;
            RenderTestSteps();
            ShowEditorProblems(problems);
            return;
        }

        // A credential pasted into a field that is displayed would leak through
        // the profile list, so those fields are refused before anything is sent.
        if (ContainsSecretMaterial(DisplayNameBox.Text, ProfileIdBox.Text, BaseUrlBox.Text, ModelBox.Text))
        {
            _testStates[0] = ConnectionTestStep.Failed;
            RenderTestSteps();
            ShowEditorProblems(["A credential was pasted into a displayed field. Put the key in the API key box only."]);
            return;
        }

        _testStates[0] = ConnectionTestStep.Confirmed;
        RenderTestSteps();

        if (!ProviderProfileProjection.IsSafeBaseUrl(draft.BaseUrl, out var urlProblem))
        {
            _testStates[1] = ConnectionTestStep.Failed;
            RenderTestSteps();
            ShowEditorProblems([urlProblem]);
            return;
        }

        _testStates[1] = ConnectionTestStep.Confirmed;
        RenderTestSteps();

        var settingsServed = CommandAvailabilityCatalog.IsServable("settings.update_provider");
        if (!settingsServed || !CommandAvailabilityCatalog.IsServable("provider.test"))
        {
            _testStates[2] = ConnectionTestStep.Failed;
            RenderTestSteps();
            ShowEditorProblems(
            [
                CommandAvailabilityCatalog.UnavailableReason(settingsServed ? "provider.test" : "settings.update_provider")
                    ?? "This build does not serve the provider commands this test needs.",
            ]);
            return;
        }

        _testStates[2] = ConnectionTestStep.Confirmed;
        _testStates[3] = ConnectionTestStep.Running;
        RenderTestSteps();

        _busy = true;
        UpdateEditorState();
        TestSummaryText.Text = "Testing the connection.";
        try
        {
            var session = await _shell.GetShellSessionAsync(_lifetime.Token).ConfigureAwait(true);
            var profile = draft.ToProfileJson(ProviderProfileDraft.Now());
            var apiKey = ApiKeyBox.Password;

            // provider.test reads the key from the supervisor's credential
            // store, so a key the user just pasted is stored first. The
            // profile is validated by the supervisor in the same command, and
            // the raw key never enters the profile object.
            if (!string.IsNullOrWhiteSpace(apiKey))
            {
                await session.UpdateProviderProfileAsync(
                    _shell.OpenProjectScope!,
                    profile,
                    apiKey,
                    _lifetime.Token).ConfigureAwait(true);
                ApiKeyBox.Password = string.Empty;
            }
            else if (!_profiles.ContainsKey(draft.ProfileId))
            {
                _testStates[3] = ConnectionTestStep.Failed;
                RenderTestSteps();
                ShowEditorProblems(
                    ["Paste the provider API key once, or select a profile that already has one stored."]);
                TestSummaryText.Text = string.Empty;
                return;
            }

            _testStates[3] = ConnectionTestStep.Confirmed;
            _testStates[4] = ConnectionTestStep.Running;
            RenderTestSteps();

            await session.TestProviderAsync(
                _shell.OpenProjectScope!,
                profile,
                prompt: null,
                requestId: null,
                taskId: null,
                _lifetime.Token).ConfigureAwait(true);

            _profiles[draft.ProfileId] = profile;
            _testStates[4] = ConnectionTestStep.Confirmed;
            _testStates[5] = ConnectionTestStep.Confirmed;
            RenderTestSteps();
            _testedDraft = draft;
            TestSummaryText.Text = "The provider answered the test prompt.";
            CredentialText.Text = "Configured: key stored in the Windows credential store (reference only; never displayed).";
            RefreshProfileList(draft.ProfileId);
            RefreshBadges(profile);
        }
        catch (OperationCanceledException)
        {
            _testStates[3] = ConnectionTestStep.NotRun;
            _testStates[4] = ConnectionTestStep.NotRun;
            RenderTestSteps();
            TestSummaryText.Text = string.Empty;
        }
        catch (SupervisorCommandException ex)
        {
            if (_testStates[4] is ConnectionTestStep.Running)
            {
                _testStates[4] = ConnectionTestStep.Confirmed;
                _testStates[5] = ConnectionTestStep.Failed;
                TestSummaryText.Text = "The provider did not answer the test prompt.";
            }
            else
            {
                _testStates[3] = ConnectionTestStep.Failed;
                TestSummaryText.Text = string.Empty;
            }

            RenderTestSteps();
            ShowEditorProblems([$"The provider connection failed ({ex.Code}): {ex.Message}"]);
        }
        catch (Exception ex) when (IsTransportFailure(ex))
        {
            _testStates[3] = ConnectionTestStep.Failed;
            _testStates[4] = ConnectionTestStep.NotRun;
            RenderTestSteps();
            ProviderAvailabilityText.Text = "Provider editing is unavailable here. The local supervisor could not be reached: " + ex.Message;
            ProviderAvailabilityText.Visibility = Visibility.Visible;
        }
        finally
        {
            _busy = false;
            UpdateEditorState();
        }
    }

    private async void OnSaveProfileClicked(object sender, RoutedEventArgs e) => await SaveProfileAsync();

    private async Task SaveProfileAsync()
    {
        if (_busy || _shell is null || _testedDraft is not { } tested)
        {
            return;
        }

        var draft = CurrentDraft();
        if (!string.Equals(draft.ProfileId, tested.ProfileId, StringComparison.Ordinal)
            || !string.Equals(draft.BaseUrl, tested.BaseUrl, StringComparison.Ordinal)
            || !string.Equals(draft.ModelId, tested.ModelId, StringComparison.Ordinal))
        {
            // The test result belongs to the profile that was tested, not to an edit.
            InvalidateTest();
            ShowEditorProblems(["Run the connection test again: the profile changed after the last test."]);
            return;
        }

        _busy = true;
        UpdateEditorState();
        try
        {
            var profile = draft.ToProfileJson(ProviderProfileDraft.Now());
            var apiKey = ApiKeyBox.Password;
            var session = await _shell.GetShellSessionAsync(_lifetime.Token).ConfigureAwait(true);
            await session.UpdateProviderProfileAsync(
                _shell.OpenProjectScope!,
                profile,
                string.IsNullOrWhiteSpace(apiKey) ? null : apiKey,
                _lifetime.Token).ConfigureAwait(true);
            ApiKeyBox.Password = string.Empty;
            _profiles[draft.ProfileId] = profile;
            RefreshProfileList(draft.ProfileId);
            RefreshBadges(profile);
            _testedDraft = null;
            TestSummaryText.Text = "The supervisor saved the profile.";
            ClearEditorProblems();
        }
        catch (OperationCanceledException)
        {
            // The surface was left mid-save.
        }
        catch (SupervisorCommandException ex)
        {
            ShowEditorProblems([$"The supervisor refused the save ({ex.Code}): {ex.Message}"]);
        }
        catch (Exception ex) when (IsTransportFailure(ex))
        {
            ProviderAvailabilityText.Text = "Provider editing is unavailable here. The local supervisor could not be reached: " + ex.Message;
            ProviderAvailabilityText.Visibility = Visibility.Visible;
        }
        finally
        {
            _busy = false;
            UpdateEditorState();
        }
    }

    private void RefreshBadges(JsonObject? profileJson)
    {
        IReadOnlyList<ProviderCapabilityBadge> badges;
        if (profileJson is null)
        {
            badges = ProviderCapabilityBadges.AllUnknown();
        }
        else
        {
            badges = ProviderCapabilityBadges.Read(
                JsonSerializer.SerializeToElement(profileJson),
                out var problems);
            if (problems.Count > 0)
            {
                ShowEditorProblems(problems);
            }
        }

        var tiles = new List<CapabilityBadgeTile>(badges.Count);
        foreach (var badge in badges)
        {
            var (backgroundKey, foregroundKey, borderKey) = badge.State switch
            {
                ProviderCapabilityBadgeState.Confirmed =>
                    ("NirmanSuccessBgBrush", "NirmanSuccessFgBrush", "NirmanSuccessBorderBrush"),
                ProviderCapabilityBadgeState.UserOverridden =>
                    ("NirmanInfoBgBrush", "NirmanInfoFgBrush", "NirmanInfoBorderBrush"),
                _ => ("NirmanNeutralBgBrush", "NirmanNeutralFgBrush", "NirmanNeutralBorderBrush"),
            };
            tiles.Add(new CapabilityBadgeTile(
                badge.TextLabel,
                badge.Detail,
                ResolveBrush(backgroundKey),
                ResolveBrush(foregroundKey),
                ResolveBrush(borderKey),
                $"{badge.Label}: {badge.StateText}. {badge.Detail}"));
        }

        BadgeList.ItemsSource = tiles;
        var confirmed = badges.Count(badge => badge.State == ProviderCapabilityBadgeState.Confirmed);
        var overridden = badges.Count(badge => badge.State == ProviderCapabilityBadgeState.UserOverridden);
        BadgeSummaryText.Text = profileJson is null
            ? "No profile is being edited, so no capability is confirmed. A probe or an explicit override is the only thing that establishes one."
            : string.Create(
                CultureInfo.InvariantCulture,
                $"{confirmed} confirmed by probe, {overridden} user-overridden, {badges.Count - confirmed - overridden} unknown. A provider name alone never establishes a capability.");

        AttentionText.Text = profileJson is null
            ? "Attention reliability: source UNPROFILED; reliable literal span not measured."
            : "Attention reliability: source "
                + (ReadNestedText(profileJson, "attentionCapabilities", "source") ?? "UNPROFILED")
                + "; reliable literal span "
                + (ReadNestedText(profileJson, "attentionCapabilities", "reliableLiteralSpanTokens") is { } span
                    ? span + " tokens"
                    : "not measured")
                + ".";
    }

    private Brush? ResolveBrush(string key) =>
        ThemeBrushResolver.TryGetBrush(key, this, out var brush) ? brush : null;

    private void ShowEditorProblems(IReadOnlyList<string> problems)
    {
        if (problems.Count == 0)
        {
            ClearEditorProblems();
            return;
        }

        EditorProblemsText.Text = string.Join(" ", problems);
        EditorProblemsText.Visibility = Visibility.Visible;
    }

    private void ClearEditorProblems()
    {
        EditorProblemsText.Text = string.Empty;
        EditorProblemsText.Visibility = Visibility.Collapsed;
    }

    private static bool ContainsSecretMaterial(params string[] values) =>
        values.Any(SecretMaterialScanner.Contains);

    private static bool IsTransportFailure(Exception exception) =>
        exception is IOException or TimeoutException or InvalidDataException
            or InvalidOperationException or UnauthorizedAccessException;

    private static string? ReadText(JsonObject json, string name) =>
        json[name] is JsonValue value && value.TryGetValue<string>(out var text) ? text : null;

    private static string? ReadNestedText(JsonObject json, string parent, string name) =>
        json[parent] is JsonObject child ? ReadText(child, name) : null;
}
