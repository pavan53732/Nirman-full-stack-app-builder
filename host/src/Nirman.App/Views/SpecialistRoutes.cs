using Nirman.App.Presentation;

namespace Nirman.App.Views;

/// <summary>
/// One specialist surface of the build spec §18 screen contract (FE-12).
/// <para>
/// The table is data only: it names the page type, the stable route name the
/// shell navigates by, the display title, the owning contract section, and the
/// canonical command kind whose availability gates an entry point. It decides
/// nothing and sends nothing; the shell reads it to build navigation entries,
/// and a route whose gate is an unserved command renders as a disabled entry
/// with <see cref="EntryAvailabilityLabel"/> rather than a link that would land
/// on a dead surface.
/// </para>
/// </summary>
/// <param name="PageType">The page type the frame navigates to.</param>
/// <param name="RouteName">The stable route name, unique within this table.</param>
/// <param name="Title">The display title, in sentence case.</param>
/// <param name="Section">The owning contract section, as the canonical documents number it.</param>
/// <param name="GatingCommandKind">
/// The canonical command kind whose availability gates the entry, or null when
/// the surface is read-only and needs no served command to open.
/// </param>
public sealed record SpecialistRoute(
    Type PageType,
    string RouteName,
    string Title,
    string Section,
    string? GatingCommandKind)
{
    /// <summary>Whether opening this route depends on a served command.</summary>
    public bool RequiresServedCommand => GatingCommandKind is { Length: > 0 };

    /// <summary>
    /// Whether the shell may offer the entry. A read-only surface is always
    /// offerable; a command-backed surface only when this build serves the
    /// command that makes it useful.
    /// </summary>
    public bool IsEntryAvailable =>
        !RequiresServedCommand || CommandAvailabilityCatalog.IsServable(GatingCommandKind);

    /// <summary>What a disabled navigation entry says, in plain language.</summary>
    public string EntryAvailabilityLabel => IsEntryAvailable
        ? "Available in this build"
        : CommandAvailabilityCatalog.UnavailableReason(GatingCommandKind)
            ?? "This build does not serve the command behind this screen.";

    /// <summary>What a screen reader or tooltip announces for the entry.</summary>
    public string AccessibleSummary => $"{Title}, {Section}. {EntryAvailabilityLabel}";
}

/// <summary>
/// The static specialist-route table. The shell adds one navigation entry per
/// row and nothing else; no row carries behaviour, and a page listed here is
/// reachable only through its <see cref="SpecialistRoute.RouteName"/>.
/// </summary>
public static class SpecialistRoutes
{
    /// <summary>The route name of the first-run setup wizard.</summary>
    public const string FirstRunRoute = "first-run";

    /// <summary>The route name of the delivery and export surface.</summary>
    public const string DeliveryExportRoute = "delivery-export";

    /// <summary>The route name of the diagnostics and repair surface.</summary>
    public const string DiagnosticsRepairRoute = "diagnostics-repair";

    /// <summary>The route name of the task review surface.</summary>
    public const string TaskReviewRoute = "task-review";

    /// <summary>The route name of the recovery and checkpoints surface.</summary>
    public const string RecoveryCheckpointsRoute = "recovery-checkpoints";

    /// <summary>
    /// Every specialist route, in the order the shell presents them. First run
    /// comes first because it gates the rest: until the toolchain is classified
    /// the Android surfaces have nothing to render.
    /// </summary>
    public static IReadOnlyList<SpecialistRoute> All { get; } =
    [
        new(
            typeof(FirstRunWizard),
            FirstRunRoute,
            "Set up Android tooling",
            "BS §4.2",
            "android.toolchain.preflight"),
        new(
            typeof(DeliveryExport),
            DeliveryExportRoute,
            "Delivery and export",
            "BS §18, BS §78",
            "artifact.export"),
        new(
            typeof(DiagnosticsRepair),
            DiagnosticsRepairRoute,
            "Environment diagnostics",
            "BS §18, BS §79",
            "android.toolchain.preflight"),
        new(
            typeof(TaskReview),
            TaskReviewRoute,
            "Task review",
            "BS §18",
            null),
        new(
            typeof(RecoveryCheckpoints),
            RecoveryCheckpointsRoute,
            "Recovery and checkpoints",
            "BS §11, BS §18",
            null),
    ];

    /// <summary>
    /// Finds a route by its stable name.
    /// </summary>
    /// <param name="routeName">The route name to find.</param>
    /// <returns>The route, or null when no row carries that name.</returns>
    public static SpecialistRoute? Find(string? routeName) =>
        routeName is null
            ? null
            : All.FirstOrDefault(route =>
                string.Equals(route.RouteName, routeName, StringComparison.Ordinal));
}

/// <summary>
/// Whether one surface action may run, and the plain-language label that
/// explains a disabled control. It mirrors the supervisor's routing table
/// through <see cref="CommandAvailabilityCatalog"/> and adds no rule of its own.
/// </summary>
/// <param name="IsServable">Whether this build serves the action's command.</param>
/// <param name="AvailabilityLabel">What a disabled control's tooltip and label say.</param>
public sealed record SpecialistActionAvailability(bool IsServable, string AvailabilityLabel)
{
    /// <summary>An action this build serves.</summary>
    public static SpecialistActionAvailability Served { get; } =
        new(true, "Sends the command to the supervisor.");

    /// <summary>
    /// The availability of an action that sends a canonical command kind, or of
    /// an action this build has no command for at all.
    /// </summary>
    /// <param name="commandKind">The canonical command kind, or null for an action with no command.</param>
    /// <returns>The availability and its label.</returns>
    public static SpecialistActionAvailability For(string? commandKind)
    {
        if (commandKind is null)
        {
            return new SpecialistActionAvailability(
                false,
                "This build has no command for this action, so it stays disabled.");
        }

        if (CommandAvailabilityCatalog.IsServable(commandKind))
        {
            return Served;
        }

        return new SpecialistActionAvailability(
            false,
            CommandAvailabilityCatalog.UnavailableReason(commandKind)
                ?? "This build does not serve the command behind this action.");
    }
}

/// <summary>
/// The closed state-token to truth-tone table of the design system (BS §5.7.2,
/// BS §69.3). The six tones are fixed, and only <see cref="Success"/> means
/// evidence-backed completion: <c>VERIFIED</c>, <c>COMPLETED</c>, and
/// <c>INSPECTED</c>. Active and in-flight work is <see cref="Info"/>, waiting
/// and stale work is <see cref="Warning"/>, a refused or stopped outcome is
/// <see cref="Error"/>, secondary metadata is <see cref="Neutral"/>, and only a
/// simulated or predicted result is <see cref="Projected"/>.
/// </summary>
public static class SpecialistTone
{
    /// <summary>Evidence-backed completion only.</summary>
    public const string Success = "success";

    /// <summary>Active or in-flight work, never a completion claim.</summary>
    public const string Info = "info";

    /// <summary>Waiting, stale, or repairable work.</summary>
    public const string Warning = "warning";

    /// <summary>A refused, stopped, or absent capability.</summary>
    public const string Error = "error";

    /// <summary>Secondary metadata, or a state the record did not report.</summary>
    public const string Neutral = "neutral";

    /// <summary>Simulated or predicted results only.</summary>
    public const string Projected = "projected";

    /// <summary>
    /// The tone for one canonical state token. An unrecognized token is neutral
    /// and never success, so an unknown string can never read as verified work.
    /// </summary>
    /// <param name="token">The canonical state token.</param>
    /// <returns>One of the six tone constants.</returns>
    public static string ForToken(string? token) => token switch
    {
        "VERIFIED" or "COMPLETED" or "INSPECTED" => Success,

        "RUNNING" or "OBSERVED" or "PLANNING" or "READY" or "QUEUED" or "REQUESTED"
            or "AVAILABLE" or "COPYING" or "COPIED" or "DOWNLOADING" or "VERIFYING"
            or "INSTALLING" or "AVD_CREATING" or "FIRST_BOOT" or "SNAPSHOT_SAVED"
            or "AUTHORIZED" or "IN_PROGRESS" or "SIGNED_OBSERVED" or "installed"
            or "ACTIVE_BACKGROUND" or "CONNECTED" or "ONLINE" => Info,

        "STALE" or "WAITING_APPROVAL" or "WAITING_RESOURCE" or "RECOVERING"
            or "REPAIRABLE" or "USER_REQUIRED" or "WAITING_NETWORK" or "CONSENT_REQUIRED"
            or "HYPERVISOR_REQUIRED" or "PROVISIONED_UNVERIFIED" or "RECONCILING"
            or "UNKNOWN" or "missing" or "outdated" or "FAILED_RETRYABLE" => Warning,

        "INVALIDATED" or "ESCALATED" or "SAFELY_FAILED" or "FAILED" or "BLOCKED"
            or "UNAVAILABLE" or "FAILED_INTEGRITY" or "FAILED_DISK" or "misconfigured"
            or "inaccessible" or "HOST_OUT_OF_SCOPE" or "HOST_OFFLINE"
            or "EMULATOR_UNAVAILABLE" or "PROVIDER_UNAVAILABLE" or "UI_DISCONNECTED" => Error,

        "SIMULATED" or "PREDICTED" => Projected,

        _ => Neutral,
    };

    /// <summary>
    /// The three theme brush keys for one tone: the tinted surface, the text
    /// tint, and the border. The token text always accompanies the tint, so no
    /// state is carried by color alone (BS §13.1).
    /// </summary>
    /// <param name="tone">One of the six tone constants.</param>
    /// <returns>The background, foreground, and border brush keys.</returns>
    public static (string BackgroundKey, string ForegroundKey, string BorderKey) KeysFor(string? tone) =>
        tone switch
        {
            Success => ("NirmanSuccessBgBrush", "NirmanSuccessFgBrush", "NirmanSuccessBorderBrush"),
            Info => ("NirmanInfoBgBrush", "NirmanInfoFgBrush", "NirmanInfoBorderBrush"),
            Warning => ("NirmanWarningBgBrush", "NirmanWarningFgBrush", "NirmanWarningBorderBrush"),
            Error => ("NirmanErrorBgBrush", "NirmanErrorFgBrush", "NirmanErrorBorderBrush"),
            Projected => ("NirmanProjectedBgBrush", "NirmanProjectedFgBrush", "NirmanProjectedBorderBrush"),
            _ => ("NirmanNeutralBgBrush", "NirmanNeutralFgBrush", "NirmanNeutralBorderBrush"),
        };

    /// <summary>
    /// The Segoe Fluent glyph for one tone. Unique glyphs only: a check for
    /// evidence-backed completion, an information glyph for in-flight work, a
    /// warning triangle, a blocked glyph, a minus for neutral metadata, and a
    /// lightbulb-free projected marker.
    /// </summary>
    /// <param name="tone">One of the six tone constants.</param>
    /// <returns>The glyph code point as a string.</returns>
    public static string GlyphFor(string? tone) => tone switch
    {
        Success => "\uE73E",
        Info => "\uE946",
        Warning => "\uE7BA",
        Error => "\uEA39",
        Projected => "\uE9D9",
        _ => "\uE738",
    };
}
