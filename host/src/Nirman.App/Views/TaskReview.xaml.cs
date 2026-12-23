using System.Globalization;
using System.Text;
using System.Text.Json;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Navigation;
using Nirman.App.Helpers;
using Windows.Storage;
using Windows.Storage.Pickers;
using WinRT.Interop;

namespace Nirman.App.Views;

/// <summary>One review item: its text, its evidence reference, and its glyph.</summary>
/// <param name="Text">The item as the record carries it.</param>
/// <param name="Evidence">The evidence record the item links to, when it names one.</param>
/// <param name="Glyph">The Segoe Fluent glyph for the item kind.</param>
/// <param name="AccessibleName">What a screen reader announces.</param>
public sealed record ReviewItemRow(string Text, string Evidence, string Glyph, string AccessibleName);

/// <summary>One bucket of the five-bucket test result summary.</summary>
/// <param name="Bucket">The bucket name.</param>
/// <param name="Meaning">What the bucket counts.</param>
/// <param name="Count">The reported count, or <c>Not reported</c>.</param>
/// <param name="Glyph">The Segoe Fluent glyph for the tone.</param>
/// <param name="Background">The tinted pill fill.</param>
/// <param name="Foreground">The pill text tint.</param>
/// <param name="Border">The pill border.</param>
/// <param name="AccessibleName">What a screen reader announces.</param>
public sealed record ReviewTestBucketRow(
    string Bucket,
    string Meaning,
    string Count,
    string Glyph,
    Brush? Background,
    Brush? Foreground,
    Brush? Border,
    string AccessibleName);

/// <summary>
/// The four <c>VerificationRun.outcome</c> values of nirman-schemas.md §2.53
/// plus the count of verifications that never ran. A null instance means the
/// record reported no verification at all, and no count is displayed.
/// </summary>
/// <param name="Passed">Runs whose outcome was <c>passed</c>.</param>
/// <param name="Failed">Runs whose outcome was <c>failed</c>.</param>
/// <param name="Vacuous">Runs whose outcome was <c>vacuous</c>.</param>
/// <param name="Skipped">Runs whose outcome was <c>skipped</c>.</param>
/// <param name="NotRun">Planned verifications with no run record.</param>
public sealed record ReviewTestResults(int Passed, int Failed, int Vacuous, int Skipped, int NotRun)
{
    /// <summary>Every bucket's count, in display order.</summary>
    public IReadOnlyList<int> All => [Passed, Failed, Vacuous, Skipped, NotRun];
}

/// <summary>
/// The review record a surface renders: the seven mandatory elements of the
/// BS §18 task review contract.
/// </summary>
/// <param name="Request">The original user request.</param>
/// <param name="Plan">The implementation plan steps.</param>
/// <param name="ChangedFiles">The changed files with their evidence references.</param>
/// <param name="Commands">The commands that ran with their evidence references.</param>
/// <param name="Warnings">The warnings the task produced.</param>
/// <param name="Tests">The five-bucket test results, or null when none were reported.</param>
/// <param name="TaskId">The task identity the review belongs to.</param>
/// <param name="Revision">The revision the review was produced at.</param>
public sealed record TaskReviewView(
    string? Request,
    IReadOnlyList<string>? Plan,
    IReadOnlyList<ReviewItemRow>? ChangedFiles,
    IReadOnlyList<ReviewItemRow>? Commands,
    IReadOnlyList<string>? Warnings,
    ReviewTestResults? Tests,
    string? TaskId,
    string? Revision);

/// <summary>
/// Task review (build spec §18).
/// <para>
/// The page renders the request, plan, changed files, commands, test results,
/// warnings, and the keep-or-restore decision, and it exports exactly that
/// projection as Markdown or JSON. It never derives a pass count: a bucket with
/// no reported count reads not reported, and an empty projection says so rather
/// than showing zeros.
/// </para>
/// </summary>
public sealed partial class TaskReview : Page, IPageConnectionState
{
    private static readonly (string Bucket, string Meaning, string Tone)[] Buckets =
    [
        ("Passed", "Verifications whose outcome was passed", SpecialistTone.Success),
        ("Failed", "Verifications whose outcome was failed", SpecialistTone.Error),
        ("Vacuous", "Verifications that ran but asserted nothing", SpecialistTone.Warning),
        ("Skipped", "Verifications that were deliberately skipped", SpecialistTone.Neutral),
        ("Not run", "Planned verifications with no run record", SpecialistTone.Warning),
    ];

    private static readonly JsonSerializerOptions IndentedJson = new() { WriteIndented = true };

    private readonly PageSurfaceState _surface;
    private TaskReviewView? _review;

    /// <summary>
    /// Creates the review surface in its loading state, so its first paint is a
    /// skeleton rather than an empty line that reads like an absent record.
    /// </summary>
    public TaskReview()
    {
        InitializeComponent();
        _surface = new PageSurfaceState(LoadingState, ConnectionBand);
        RenderReview(null);
    }

    /// <summary>Whether this page is still assembling the review it displays.</summary>
    public bool IsLoading
    {
        get => _surface.IsLoading;
        set => _surface.IsLoading = value;
    }

    /// <summary>
    /// States this page's own connection condition, so a stale or offline
    /// review says so on the page instead of only in the shell banner.
    /// </summary>
    /// <param name="state">The condition to show.</param>
    public void ApplyConnectionState(PageConnectionState state) => _surface.Connection = state;

    /// <summary>
    /// Renders a review record. A null record renders the empty state and
    /// leaves both export actions disabled, because an empty export would claim
    /// a review that was never produced.
    /// </summary>
    /// <param name="review">The review projection, or null.</param>
    public void ApplyReview(TaskReviewView? review)
    {
        RenderReview(review);
        IsLoading = false;
    }

    private void RenderReview(TaskReviewView? review)
    {
        _review = review;
        RequestText.Text = review?.Request is { Length: > 0 } request
            ? request
            : "No request has been reported.";

        PlanList.ItemsSource = BuildRows(review?.Plan, "\uE8FD", "plan step");
        ChangedFileList.ItemsSource = review?.ChangedFiles ?? [];
        CommandList.ItemsSource = review?.Commands ?? [];
        WarningList.ItemsSource = BuildRows(review?.Warnings, "\uE7BA", "warning");

        ToggleEmpty(PlanEmptyText, review?.Plan is null or { Count: 0 });
        ToggleEmpty(ChangedFilesEmptyText, review?.ChangedFiles is null or { Count: 0 });
        ToggleEmpty(CommandsEmptyText, review?.Commands is null or { Count: 0 });
        ToggleEmpty(WarningsEmptyText, review?.Warnings is null or { Count: 0 });

        ApplyTestBuckets(review?.Tests);

        ReviewSummaryText.Text = review is null
            ? "No review record has been read yet."
            : $"Task {review.TaskId ?? "not reported"} at revision {review.Revision ?? "not reported"}. Export keeps exactly what is shown here.";

        ApplyDispositions();
    }

    /// <inheritdoc/>
    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (e.Parameter is TaskReviewView review)
        {
            ApplyReview(review);
        }
    }

    private static void ToggleEmpty(FrameworkElement element, bool empty) =>
        element.Visibility = empty ? Visibility.Visible : Visibility.Collapsed;

    private static List<ReviewItemRow> BuildRows(
        IReadOnlyList<string>? lines,
        string glyph,
        string kind)
    {
        var rows = new List<ReviewItemRow>();
        foreach (var line in lines ?? [])
        {
            rows.Add(new ReviewItemRow(line, string.Empty, glyph, $"{kind}: {line}"));
        }

        return rows;
    }

    private void ApplyTestBuckets(ReviewTestResults? tests)
    {
        var rows = new List<ReviewTestBucketRow>(Buckets.Length);
        for (var index = 0; index < Buckets.Length; index++)
        {
            var (bucket, meaning, tone) = Buckets[index];
            var reported = tests is not null;
            var count = reported
                ? tests!.All[index].ToString("N0", CultureInfo.InvariantCulture)
                : "Not reported";
            var (backgroundKey, foregroundKey, borderKey) = SpecialistTone.KeysFor(
                reported ? tone : SpecialistTone.Neutral);
            rows.Add(new ReviewTestBucketRow(
                bucket,
                meaning,
                count,
                SpecialistTone.GlyphFor(reported ? tone : SpecialistTone.Neutral),
                ResolveBrush(backgroundKey),
                ResolveBrush(foregroundKey),
                ResolveBrush(borderKey),
                $"{bucket}: {(reported ? count : "not reported")}. {meaning}."));
        }

        TestBucketList.ItemsSource = rows;
    }

    private void ApplyDispositions()
    {
        var keep = SpecialistActionAvailability.For(null);
        var restore = SpecialistActionAvailability.For(null);

        KeepButton.IsEnabled = false;
        RestoreButton.IsEnabled = false;
        ToolTipService.SetToolTip(KeepButton, keep.AvailabilityLabel);
        ToolTipService.SetToolTip(RestoreButton, restore.AvailabilityLabel);

        DispositionConsequenceText.Text = _review is null
            ? "Keeping or restoring needs a review record for a completed task."
            : "Keeping the work leaves the current revision in place. Restoring returns the project to a named checkpoint and invalidates any preview bound to a later revision; it never discards your uncommitted edits without naming them first.";
        DispositionAvailabilityText.Text = keep.AvailabilityLabel;
    }

    private void OnEscapeInvoked(KeyboardAccelerator sender, KeyboardAcceleratorInvokedEventArgs args)
    {
        args.Handled = true;
        Focus(FocusState.Programmatic);
    }

    private void OnKeepClicked(object sender, RoutedEventArgs e) =>
        DispositionAvailabilityText.Text = SpecialistActionAvailability.For(null).AvailabilityLabel;

    private void OnRestoreClicked(object sender, RoutedEventArgs e) =>
        DispositionAvailabilityText.Text = SpecialistActionAvailability.For(null).AvailabilityLabel;

    private async void OnExportMarkdownClicked(object sender, RoutedEventArgs e) =>
        await ExportAsync(ToMarkdown(), "Task review.md", "Markdown", ".md");

    private async void OnExportJsonClicked(object sender, RoutedEventArgs e) =>
        await ExportAsync(ToJson(), "Task review.json", "JSON", ".json");

    private async Task ExportAsync(string content, string suggestedName, string kind, string extension)
    {
        if (_review is null)
        {
            ReviewSummaryText.Text = "There is no review record to export.";
            return;
        }

        try
        {
            var picker = new FileSavePicker
            {
                SuggestedFileName = Path.GetFileNameWithoutExtension(suggestedName),
                SuggestedStartLocation = PickerLocationId.DocumentsLibrary,
                DefaultFileExtension = extension,
            };
            picker.FileTypeChoices.Add(kind, [extension]);

            if (XamlRoot is null)
            {
                ReviewSummaryText.Text = "The window is not ready, so the review was not exported.";
                return;
            }

            var handle = Win32Interop.GetWindowFromWindowId(XamlRoot.ContentIslandEnvironment.AppWindowId);
            InitializeWithWindow.Initialize(picker, handle);

            var file = await picker.PickSaveFileAsync();
            if (file is null)
            {
                ReviewSummaryText.Text = "The export was cancelled; nothing was written.";
                return;
            }

            await FileIO.WriteTextAsync(file, content);
            ReviewSummaryText.Text = $"Review exported to {file.Name}.";
        }
        catch (Exception exception)
        {
            ReviewSummaryText.Text = $"The review was not exported: {exception.Message}";
        }
    }

    private string ToMarkdown()
    {
        var review = _review!;
        var builder = new StringBuilder();
        builder.AppendLine("# Task review").AppendLine();
        builder.AppendLine(string.Create(CultureInfo.InvariantCulture, $"- Task: {review.TaskId ?? "not reported"}"));
        builder.AppendLine(string.Create(CultureInfo.InvariantCulture, $"- Revision: {review.Revision ?? "not reported"}")).AppendLine();

        builder.AppendLine("## Original request").AppendLine();
        builder.AppendLine(review.Request ?? "No request has been reported.").AppendLine();

        AppendLines(builder, "## Implementation plan", review.Plan);
        AppendItems(builder, "## Changed files", review.ChangedFiles);
        AppendItems(builder, "## Commands", review.Commands);

        builder.AppendLine("## Test results").AppendLine();
        builder.AppendLine("| Bucket | Count |").AppendLine("|---|---|");
        for (var index = 0; index < Buckets.Length; index++)
        {
            var count = review.Tests is null
                ? "not reported"
                : review.Tests.All[index].ToString("N0", CultureInfo.InvariantCulture);
            builder.AppendLine(string.Create(CultureInfo.InvariantCulture, $"| {Buckets[index].Bucket} | {count} |"));
        }

        builder.AppendLine();
        AppendLines(builder, "## Warnings", review.Warnings);
        return builder.ToString();
    }

    private string ToJson()
    {
        var review = _review!;
        var payload = new
        {
            taskId = review.TaskId,
            revision = review.Revision,
            request = review.Request,
            plan = review.Plan ?? [],
            changedFiles = (review.ChangedFiles ?? []).Select(static row => row.Text).ToArray(),
            commands = (review.Commands ?? []).Select(static row => row.Text).ToArray(),
            warnings = review.Warnings ?? [],
            tests = review.Tests is null
                ? null
                : new
                {
                    passed = review.Tests.Passed,
                    failed = review.Tests.Failed,
                    vacuous = review.Tests.Vacuous,
                    skipped = review.Tests.Skipped,
                    notRun = review.Tests.NotRun,
                },
        };

        return JsonSerializer.Serialize(payload, IndentedJson);
    }

    private static void AppendLines(StringBuilder builder, string heading, IReadOnlyList<string>? lines)
    {
        builder.AppendLine(heading).AppendLine();
        if (lines is null or { Count: 0 })
        {
            builder.AppendLine("Not reported.").AppendLine();
            return;
        }

        foreach (var line in lines)
        {
            builder.AppendLine(string.Create(CultureInfo.InvariantCulture, $"- {line}"));
        }

        builder.AppendLine();
    }

    private static void AppendItems(StringBuilder builder, string heading, IReadOnlyList<ReviewItemRow>? rows)
    {
        builder.AppendLine(heading).AppendLine();
        if (rows is null or { Count: 0 })
        {
            builder.AppendLine("Not reported.").AppendLine();
            return;
        }

        foreach (var row in rows)
        {
            builder.AppendLine(row.Evidence.Length > 0
                ? $"- {row.Text} ({row.Evidence})"
                : $"- {row.Text}");
        }

        builder.AppendLine();
    }

    private Brush? ResolveBrush(string key) =>
        ThemeBrushResolver.TryGetBrush(key, this, out var brush) ? brush : null;
}
