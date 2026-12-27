using System.Text.Json;

namespace Nirman.App.Presentation;

/// <summary>The disclosure modes of the workspace presentation (TA §55.8, build spec §45.1).</summary>
public enum ChangeDisclosureMode
{
    /// <summary>The latest safe summary, status, and next step only.</summary>
    Calm,

    /// <summary>Adds the structured change dimensions: why, files, runtime impact, tests, preview, evidence, verification.</summary>
    Inspect,

    /// <summary>Adds the recommendation provenance a developer reads: source, basis, authority, projection version.</summary>
    Developer,
}

/// <summary>The nine change-intelligence dimensions of TA §87.7, in display order.</summary>
public enum ChangeSection
{
    /// <summary>What changed, in one statement.</summary>
    Summary,

    /// <summary>The causal requirement, goal, directive, repair cause, or approved action.</summary>
    Why,

    /// <summary>The actual changed files, as clickable diffs.</summary>
    Files,

    /// <summary>Runtime effects the impact analysis recorded.</summary>
    RuntimeImpact,

    /// <summary>Affected and run tests, and unresolved issues.</summary>
    Tests,

    /// <summary>Preview surfaces affected, with their current status.</summary>
    Preview,

    /// <summary>Evidence invalidated by the mutation, with links.</summary>
    EvidenceInvalidated,

    /// <summary>What the evidence authority verified, and what it retained.</summary>
    Verified,

    /// <summary>The advisory next action and the authority that must act on it.</summary>
    NextAction,
}

/// <summary>The closed <c>status</c> set of <c>ChangeReportRecord</c> (nirman-schemas.md §1.74).</summary>
public static class ChangeReportStatuses
{
    /// <summary>The obligation exists and no report has been projected yet.</summary>
    public const string Incomplete = "INCOMPLETE";

    /// <summary>The report is projected, validated, and immutable.</summary>
    public const string Complete = "COMPLETE";

    /// <summary>The authoritative inputs could not be reconciled.</summary>
    public const string Unresolved = "UNRESOLVED";

    /// <summary>The three schema values, in the order nirman-schemas.md §1.74 lists them.</summary>
    public static IReadOnlyList<string> All { get; } = [Incomplete, Complete, Unresolved];

    /// <summary>Whether a token is a <c>ChangeReportRecord.status</c> value.</summary>
    /// <param name="status">The token to check.</param>
    /// <returns>True when the token is one of the three values.</returns>
    public static bool IsKnown(string? status) =>
        status is not null && All.Contains(status, StringComparer.Ordinal);
}

/// <summary>The closed <c>causeType</c> set of <c>ChangeImpactReport</c> (nirman-schemas.md §1.75).</summary>
public static class ChangeCauseTypes
{
    /// <summary>A requirement change caused the mutation.</summary>
    public const string Requirement = "REQUIREMENT";

    /// <summary>A goal change caused the mutation.</summary>
    public const string Goal = "GOAL";

    /// <summary>A user directive caused the mutation.</summary>
    public const string Directive = "DIRECTIVE";

    /// <summary>A repair decision caused the mutation.</summary>
    public const string RepairCause = "REPAIR_CAUSE";

    /// <summary>An approved external action caused the mutation.</summary>
    public const string ApprovedAction = "APPROVED_ACTION";

    /// <summary>The five schema values, in the order nirman-schemas.md §1.75 lists them.</summary>
    public static IReadOnlyList<string> All { get; } =
        [Requirement, Goal, Directive, RepairCause, ApprovedAction];

    /// <summary>Whether a token is a <c>ChangeImpactReport.causeType</c> value.</summary>
    /// <param name="causeType">The token to check.</param>
    /// <returns>True when the token is one of the five values.</returns>
    public static bool IsKnown(string? causeType) =>
        causeType is not null && All.Contains(causeType, StringComparer.Ordinal);
}

/// <summary>
/// One durable <c>ChangeReportRecord</c> as the presentation client displays it
/// (TA §87.7). Every field is read from the structured record the supervisor
/// stored; nothing is inferred from model prose, and a field the record does
/// not carry stays empty instead of being filled in by the client.
/// </summary>
/// <param name="RecordId">The record identity.</param>
/// <param name="TransactionId">The committed transaction this record reports on.</param>
/// <param name="ProjectRevisionAfter">The committed revision the record is bound to.</param>
/// <param name="Status">INCOMPLETE, COMPLETE, or UNRESOLVED, or a token the client reports as unknown.</param>
/// <param name="ProjectionStatus">The report's informational projection status, when a report exists.</param>
/// <param name="ProjectRevisionBefore">The revision the mutation was based on.</param>
/// <param name="RequirementIds">The causal requirement ids.</param>
/// <param name="CauseType">The causal source type.</param>
/// <param name="CauseId">The causal source identity.</param>
/// <param name="Why">The causal rendering the projector wrote; the client never recomputes it from prose.</param>
/// <param name="Changed">The changed statements the transaction recorded.</param>
/// <param name="Files">The actual changed files.</param>
/// <param name="RuntimeEffects">The runtime impact the impact analysis recorded.</param>
/// <param name="TestsAffected">Tests the mutation affects.</param>
/// <param name="TestsRun">Tests that were actually run.</param>
/// <param name="PreviewAffected">Preview surfaces affected.</param>
/// <param name="EvidenceInvalidated">Evidence ids the mutation invalidated.</param>
/// <param name="EvidenceRetained">Evidence ids the evidence authority retained.</param>
/// <param name="Verified">Verification statements from the evidence authority only.</param>
/// <param name="UnresolvedIssues">Issues validation left unresolved.</param>
/// <param name="RecoveryActions">Recovery actions the recovery authority scheduled.</param>
/// <param name="RecommendedNextStep">The advisory next step, when the projector wrote one.</param>
/// <param name="RecommendationSource">The analysis component that made the recommendation.</param>
/// <param name="RecommendationBasis">The authoritative list the recommendation rests on.</param>
/// <param name="RequiredAuthority">The authority that must act on the recommendation.</param>
/// <param name="GeneratedAt">When the report was projected.</param>
/// <param name="ProjectionVersion">The projection version.</param>
/// <param name="FailureDiagnostics">Why the projection failed or could not be reconciled, when it did not complete.</param>
/// <param name="Problems">Record shape or token defects the reader found.</param>
public sealed record ChangeImpactView(
    string RecordId,
    string TransactionId,
    string ProjectRevisionAfter,
    string Status,
    string ProjectionStatus,
    string ProjectRevisionBefore,
    IReadOnlyList<string> RequirementIds,
    string CauseType,
    string CauseId,
    string Why,
    IReadOnlyList<string> Changed,
    IReadOnlyList<string> Files,
    IReadOnlyList<string> RuntimeEffects,
    IReadOnlyList<string> TestsAffected,
    IReadOnlyList<string> TestsRun,
    IReadOnlyList<string> PreviewAffected,
    IReadOnlyList<string> EvidenceInvalidated,
    IReadOnlyList<string> EvidenceRetained,
    IReadOnlyList<string> Verified,
    IReadOnlyList<string> UnresolvedIssues,
    IReadOnlyList<string> RecoveryActions,
    string? RecommendedNextStep,
    string? RecommendationSource,
    string? RecommendationBasis,
    string? RequiredAuthority,
    string? GeneratedAt,
    long ProjectionVersion,
    string? FailureDiagnostics,
    IReadOnlyList<string> Problems)
{
    /// <summary>Whether the record carries a projected report.</summary>
    public bool HasReport => !string.IsNullOrWhiteSpace(ProjectionStatus);

    /// <summary>
    /// Whether this record may support a completion claim. Only a COMPLETE
    /// record whose report was read without a defect can; an INCOMPLETE or
    /// UNRESOLVED record never can, and neither can a defect the reader found.
    /// The completion authority still owns the decision.
    /// </summary>
    public bool CanSupportCompletion =>
        string.Equals(Status, ChangeReportStatuses.Complete, StringComparison.Ordinal)
        && HasReport
        && Problems.Count == 0;

    /// <summary>The dimensions the presentation client shows in one disclosure mode.</summary>
    /// <param name="mode">The active disclosure mode.</param>
    /// <returns>The visible sections, in canonical TA §87.7 order.</returns>
    public static IReadOnlyList<ChangeSection> SectionsFor(ChangeDisclosureMode mode) =>
        ChangeImpactProjection.SectionsFor(mode);

    /// <summary>A text label that always names how settled the report is.</summary>
    public string StatusLabel => Status switch
    {
        ChangeReportStatuses.Complete => "Change report complete",
        ChangeReportStatuses.Unresolved => "Change report unresolved",
        ChangeReportStatuses.Incomplete => "Change report pending",
        _ => "Change report unrecognized",
    };
}

/// <summary>
/// Reads a durable <c>ChangeReportRecord</c> into the dimensions of TA §87.7. The
/// projection is read-only: it decides nothing, grants nothing, and never
/// derives a mutation fact from model prose — a changed file, test, preview,
/// or evidence id appears only because the structured record carried it.
/// </summary>
public static class ChangeImpactProjection
{
    private static readonly ChangeSection[] CalmSections =
        [ChangeSection.Summary, ChangeSection.NextAction];

    private static readonly ChangeSection[] FullSections =
    [
        ChangeSection.Summary,
        ChangeSection.Why,
        ChangeSection.Files,
        ChangeSection.RuntimeImpact,
        ChangeSection.Tests,
        ChangeSection.Preview,
        ChangeSection.EvidenceInvalidated,
        ChangeSection.Verified,
        ChangeSection.NextAction,
    ];

    private static readonly string[] RecordFields =
    [
        "recordId", "transactionId", "projectRevisionAfter", "status",
        "report", "failureDiagnostics", "createdAt", "updatedAt",
    ];

    private static readonly string[] ReportFields =
    [
        "reportId", "transactionId", "projectionStatus", "projectRevisionBefore",
        "projectRevisionAfter", "requirementIds", "causeType", "causeId", "changed",
        "why", "files", "runtimeEffects", "testsAffected", "testsRun", "previewAffected",
        "evidenceInvalidated", "evidenceRetained", "verified", "unresolvedIssues",
        "recoveryActions", "recommendedNextStep", "recommendationSource",
        "recommendationBasis", "requiredAuthority", "generatedAt", "projectionVersion",
    ];

    /// <summary>The nine dimensions TA §87.7 names, in display order.</summary>
    public static IReadOnlyList<ChangeSection> AllSections => FullSections;

    /// <summary>
    /// The dimensions one disclosure mode shows. Calm shows the safe summary
    /// and the next action only (TA §55.8); Inspect and Developer show every
    /// structured dimension. The modes change presentation, never runtime
    /// behavior, and Developer adds recommendation provenance already present
    /// on the view rather than a further section.
    /// </summary>
    /// <param name="mode">The active disclosure mode.</param>
    /// <returns>The visible sections, in canonical order.</returns>
    public static IReadOnlyList<ChangeSection> SectionsFor(ChangeDisclosureMode mode) => mode switch
    {
        ChangeDisclosureMode.Calm => CalmSections,
        ChangeDisclosureMode.Inspect => FullSections,
        ChangeDisclosureMode.Developer => FullSections,
        _ => CalmSections,
    };

    /// <summary>
    /// Reads one stored <c>ChangeReportRecord</c> JSON object. The record is
    /// the only input: a missing field is reported as a problem and never
    /// filled from another source, an unknown token is reported and never
    /// mapped to a known one, and a report that contradicts its record is
    /// reported rather than displayed as settled.
    /// </summary>
    /// <param name="recordJson">The stored record JSON, or null.</param>
    /// <returns>The view to display, with any problems it carries.</returns>
    public static ChangeImpactView ReadRecord(string? recordJson)
    {
        if (string.IsNullOrWhiteSpace(recordJson))
        {
            return Unreadable("The change report record was empty.");
        }

        try
        {
            using var document = JsonDocument.Parse(recordJson);
            return ReadRecord(document.RootElement);
        }
        catch (JsonException)
        {
            return Unreadable("The change report record was not valid JSON.");
        }
    }

    /// <summary>Reads one stored change report record from a parsed element.</summary>
    /// <param name="record">The parsed <c>ChangeReportRecord</c> object.</param>
    /// <returns>The view to display, with any problems it carries.</returns>
    public static ChangeImpactView ReadRecord(JsonElement record)
    {
        if (record.ValueKind != JsonValueKind.Object)
        {
            return Unreadable($"The change report record was a JSON {record.ValueKind}, not an object.");
        }

        var problems = new List<string>();
        ReportUnknownFields(record, RecordFields, "record", problems);

        var recordId = ReadString(record, "recordId") ?? string.Empty;
        var transactionId = ReadString(record, "transactionId") ?? string.Empty;
        var projectRevisionAfter = ReadString(record, "projectRevisionAfter") ?? string.Empty;
        var statusToken = ReadString(record, "status");
        var status = statusToken ?? string.Empty;
        if (statusToken is null)
        {
            problems.Add("The record carries no status.");
        }
        else if (!ChangeReportStatuses.IsKnown(statusToken))
        {
            problems.Add($"The record status '{statusToken}' is not a ChangeReportRecord status.");
        }

        if (string.IsNullOrWhiteSpace(recordId))
        {
            problems.Add("The record carries no recordId.");
        }

        if (string.IsNullOrWhiteSpace(transactionId))
        {
            problems.Add("The record carries no transactionId.");
        }

        if (string.IsNullOrWhiteSpace(projectRevisionAfter))
        {
            problems.Add("The record carries no projectRevisionAfter.");
        }

        var failureDiagnostics = ReadString(record, "failureDiagnostics");
        var reportElement = default(JsonElement?);
        if (record.TryGetProperty("report", out var report))
        {
            if (report.ValueKind == JsonValueKind.Object)
            {
                reportElement = report;
            }
            else if (report.ValueKind != JsonValueKind.Null)
            {
                problems.Add($"The record's report was a JSON {report.ValueKind}, not an object or null.");
            }
        }

        if (reportElement is null)
        {
            // No report: an INCOMPLETE obligation, or an UNRESOLVED record that
            // could not be reconciled. Any other status claiming no report is a
            // contradiction, and the client reports it instead of settling it.
            if (string.Equals(status, ChangeReportStatuses.Complete, StringComparison.Ordinal))
            {
                problems.Add("The record is COMPLETE but carries no report.");
            }

            return new ChangeImpactView(
                recordId,
                transactionId,
                projectRevisionAfter,
                status,
                string.Empty,
                string.Empty,
                [],
                string.Empty,
                string.Empty,
                string.Empty,
                [],
                [],
                [],
                [],
                [],
                [],
                [],
                [],
                [],
                [],
                [],
                null,
                null,
                null,
                null,
                null,
                0,
                failureDiagnostics,
                problems);
        }

        if (string.Equals(status, ChangeReportStatuses.Incomplete, StringComparison.Ordinal))
        {
            problems.Add("The record is INCOMPLETE but already carries a report.");
        }

        return ReadReport(
            reportElement.Value,
            recordId,
            transactionId,
            projectRevisionAfter,
            status,
            failureDiagnostics,
            problems);
    }

    private static ChangeImpactView ReadReport(
        JsonElement report,
        string recordId,
        string transactionId,
        string projectRevisionAfter,
        string status,
        string? failureDiagnostics,
        List<string> problems)
    {
        ReportUnknownFields(report, ReportFields, "report", problems);

        var reportId = ReadString(report, "reportId") ?? string.Empty;
        if (string.IsNullOrWhiteSpace(reportId))
        {
            problems.Add("The report carries no reportId.");
        }

        var reportTransactionId = ReadString(report, "transactionId") ?? string.Empty;
        if (!string.Equals(reportTransactionId, transactionId, StringComparison.Ordinal))
        {
            problems.Add("The report's transactionId disagrees with its record.");
        }

        var projectionStatus = ReadString(report, "projectionStatus") ?? string.Empty;
        if (!string.Equals(projectionStatus, "COMPLETE", StringComparison.Ordinal))
        {
            problems.Add($"The report's projectionStatus was '{projectionStatus}', not COMPLETE.");
        }

        var projectRevisionBefore = ReadString(report, "projectRevisionBefore") ?? string.Empty;
        var reportRevisionAfter = ReadString(report, "projectRevisionAfter") ?? string.Empty;
        if (string.IsNullOrWhiteSpace(reportRevisionAfter))
        {
            problems.Add("The report carries no projectRevisionAfter.");
        }
        else if (!string.Equals(reportRevisionAfter, projectRevisionAfter, StringComparison.Ordinal))
        {
            problems.Add("The report's projectRevisionAfter disagrees with its record.");
        }

        if (string.Equals(projectRevisionBefore, reportRevisionAfter, StringComparison.Ordinal)
            && !string.IsNullOrWhiteSpace(reportRevisionAfter))
        {
            problems.Add("The report's projectRevisionBefore equals its projectRevisionAfter; nothing was committed.");
        }

        var causeType = ReadString(report, "causeType") ?? string.Empty;
        if (!ChangeCauseTypes.IsKnown(causeType))
        {
            problems.Add($"The report causeType '{causeType}' is not a ChangeImpactReport causeType.");
        }

        var causeId = ReadString(report, "causeId") ?? string.Empty;
        if (string.IsNullOrWhiteSpace(causeId))
        {
            problems.Add("The report carries no causeId.");
        }

        var why = ReadString(report, "why") ?? string.Empty;
        var canonicalWhy = string.IsNullOrEmpty(causeType) ? string.Empty : $"{causeType}:{causeId}";
        if (string.IsNullOrEmpty(why))
        {
            problems.Add("The report carries no why.");
        }
        else if (!string.Empty.Equals(canonicalWhy, StringComparison.Ordinal)
            && !string.Equals(why, canonicalWhy, StringComparison.Ordinal))
        {
            problems.Add("The report's why is not the rendering of its causeType and causeId.");
        }

        var generatedAt = ReadString(report, "generatedAt");
        if (string.IsNullOrWhiteSpace(generatedAt))
        {
            problems.Add("The report carries no generatedAt.");
        }

        var projectionVersion = 0L;
        if (report.TryGetProperty("projectionVersion", out var version)
            && version.ValueKind == JsonValueKind.Number
            && version.TryGetInt64(out var readVersion))
        {
            projectionVersion = readVersion;
        }

        if (projectionVersion <= 0)
        {
            problems.Add("The report carries no positive projectionVersion.");
        }

        return new ChangeImpactView(
            recordId,
            transactionId,
            projectRevisionAfter,
            status,
            projectionStatus,
            projectRevisionBefore,
            ReadStrings(report, "requirementIds", problems),
            causeType,
            causeId,
            why,
            ReadStrings(report, "changed", problems),
            ReadStrings(report, "files", problems),
            ReadStrings(report, "runtimeEffects", problems),
            ReadStrings(report, "testsAffected", problems),
            ReadStrings(report, "testsRun", problems),
            ReadStrings(report, "previewAffected", problems),
            ReadStrings(report, "evidenceInvalidated", problems),
            ReadStrings(report, "evidenceRetained", problems),
            ReadStrings(report, "verified", problems),
            ReadStrings(report, "unresolvedIssues", problems),
            ReadStrings(report, "recoveryActions", problems),
            ReadString(report, "recommendedNextStep"),
            ReadString(report, "recommendationSource"),
            ReadString(report, "recommendationBasis"),
            ReadString(report, "requiredAuthority"),
            generatedAt,
            projectionVersion,
            failureDiagnostics,
            problems);
    }

    private static ChangeImpactView Unreadable(string problem) => new(
        string.Empty,
        string.Empty,
        string.Empty,
        string.Empty,
        string.Empty,
        string.Empty,
        [],
        string.Empty,
        string.Empty,
        string.Empty,
        [],
        [],
        [],
        [],
        [],
        [],
        [],
        [],
        [],
        [],
        [],
        null,
        null,
        null,
        null,
        null,
        0,
        null,
        [problem]);

    private static void ReportUnknownFields(
        JsonElement element,
        string[] known,
        string container,
        List<string> problems)
    {
        foreach (var property in element.EnumerateObject())
        {
            if (!known.Contains(property.Name, StringComparer.Ordinal))
            {
                problems.Add($"The {container} carried an unknown field '{property.Name}'.");
            }
        }
    }

    private static List<string> ReadStrings(JsonElement element, string name, List<string> problems)
    {
        var values = new List<string>();
        if (!element.TryGetProperty(name, out var array))
        {
            problems.Add($"The report carries no {name} list.");
            return values;
        }

        if (array.ValueKind != JsonValueKind.Array)
        {
            problems.Add($"The report's {name} was a JSON {array.ValueKind}, not an array.");
            return values;
        }

        foreach (var item in array.EnumerateArray())
        {
            if (item.ValueKind == JsonValueKind.String && item.GetString() is { } value)
            {
                values.Add(value);
            }
            else
            {
                problems.Add($"The report's {name} carried a non-string entry.");
            }
        }

        return values;
    }

    private static string? ReadString(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;
}
