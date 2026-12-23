using System.Globalization;
using System.Text.Json;

namespace Nirman.App.Presentation;

/// <summary>One labelled telemetry value for display.</summary>
/// <param name="Label">The field name.</param>
/// <param name="Value">The formatted value.</param>
/// <param name="Severity">How prominently to show it.</param>
public sealed record TelemetryRow(string Label, string Value, PresentationSeverity Severity);

/// <summary>
/// Runtime telemetry as milestone M19 requires it: elapsed time, turns,
/// provider requests, token usage, active workers, last checkpoint, current
/// blocker, and next action.
/// <para>
/// This is observability only (ADR-218). It deliberately carries no limit,
/// remaining, percentage, or budget field, and nothing in the presentation
/// computes one: AI usage never controls execution.
/// </para>
/// </summary>
/// <param name="ElapsedMilliseconds">Wall-clock elapsed time, when reported.</param>
/// <param name="Turns">Completed reasoning turns, when reported.</param>
/// <param name="ProviderRequests">Provider requests made, when reported.</param>
/// <param name="InputTokens">Provider-reported or explicitly estimated input tokens.</param>
/// <param name="OutputTokens">Provider-reported or explicitly estimated output tokens.</param>
/// <param name="ActiveWorkers">Currently active worker processes, when reported.</param>
/// <param name="LastCheckpointId">The most recent checkpoint identity.</param>
/// <param name="CurrentBlocker">What is blocking progress, when something is.</param>
/// <param name="NextAction">What the runtime intends to do next.</param>
public sealed record RuntimeTelemetry(
    long? ElapsedMilliseconds,
    int? Turns,
    int? ProviderRequests,
    long? InputTokens,
    long? OutputTokens,
    int? ActiveWorkers,
    string? LastCheckpointId,
    string? CurrentBlocker,
    string? NextAction)
{
    /// <summary>Whether a blocker is currently reported.</summary>
    public bool HasBlocker => !string.IsNullOrWhiteSpace(CurrentBlocker);

    /// <summary>
    /// The rows to display, in a fixed reading order. Unreported values are
    /// omitted rather than shown as zero.
    /// </summary>
    public IReadOnlyList<TelemetryRow> ToRows()
    {
        var rows = new List<TelemetryRow>();
        if (ElapsedMilliseconds is { } elapsed)
        {
            rows.Add(new("Elapsed", TelemetryProjection.FormatElapsed(TimeSpan.FromMilliseconds(elapsed)), PresentationSeverity.Information));
        }

        if (Turns is { } turns)
        {
            rows.Add(new("Turns", turns.ToString(CultureInfo.InvariantCulture), PresentationSeverity.Information));
        }

        if (ProviderRequests is { } requests)
        {
            rows.Add(new("Provider requests", requests.ToString(CultureInfo.InvariantCulture), PresentationSeverity.Information));
        }

        if (InputTokens is { } input)
        {
            rows.Add(new("Input tokens", input.ToString("N0", CultureInfo.InvariantCulture), PresentationSeverity.Information));
        }

        if (OutputTokens is { } output)
        {
            rows.Add(new("Output tokens", output.ToString("N0", CultureInfo.InvariantCulture), PresentationSeverity.Information));
        }

        if (ActiveWorkers is { } workers)
        {
            rows.Add(new("Active workers", workers.ToString(CultureInfo.InvariantCulture), PresentationSeverity.Information));
        }

        if (!string.IsNullOrWhiteSpace(LastCheckpointId))
        {
            rows.Add(new("Last checkpoint", LastCheckpointId, PresentationSeverity.Information));
        }

        if (HasBlocker)
        {
            rows.Add(new("Current blocker", CurrentBlocker!, PresentationSeverity.Warning));
        }

        if (!string.IsNullOrWhiteSpace(NextAction))
        {
            rows.Add(new("Next action", NextAction, PresentationSeverity.Information));
        }

        return rows;
    }
}

/// <summary>
/// Reads runtime telemetry for display. It reads only observability fields;
/// any usage-limit or budget field in the payload is ignored, because AI usage
/// is telemetry and never an execution control (ADR-218, build spec §72).
/// </summary>
public static class TelemetryProjection
{
    /// <summary>
    /// Formats an elapsed duration compactly: <c>2h 03m 04s</c>, <c>03m 04s</c>,
    /// or <c>04s</c>. Negative durations are shown as zero.
    /// </summary>
    /// <param name="elapsed">The duration.</param>
    /// <returns>The formatted text.</returns>
    public static string FormatElapsed(TimeSpan elapsed)
    {
        if (elapsed < TimeSpan.Zero)
        {
            elapsed = TimeSpan.Zero;
        }

        return elapsed.TotalHours >= 1
            ? FormattableString.Invariant($"{(int)elapsed.TotalHours}h {elapsed.Minutes:00}m {elapsed.Seconds:00}s")
            : elapsed.TotalMinutes >= 1
                ? FormattableString.Invariant($"{elapsed.Minutes:00}m {elapsed.Seconds:00}s")
                : FormattableString.Invariant($"{elapsed.Seconds:00}s");
    }

    /// <summary>
    /// Reads the telemetry fields from a projection object. Missing fields stay
    /// unreported; they are never defaulted to zero.
    /// </summary>
    /// <param name="element">The telemetry projection.</param>
    /// <returns>The telemetry, or an empty record when the projection is not an object.</returns>
    public static RuntimeTelemetry Read(JsonElement element)
    {
        if (element.ValueKind != JsonValueKind.Object)
        {
            return new RuntimeTelemetry(null, null, null, null, null, null, null, null, null);
        }

        long? inputTokens = ReadInt64(element, "inputTokens");
        long? outputTokens = ReadInt64(element, "outputTokens");
        if (element.TryGetProperty("tokenUsage", out var usage) && usage.ValueKind == JsonValueKind.Object)
        {
            inputTokens ??= ReadInt64(usage, "input");
            outputTokens ??= ReadInt64(usage, "output");
        }

        return new RuntimeTelemetry(
            ReadInt64(element, "elapsedMs") ?? ReadInt64(element, "elapsedMilliseconds"),
            ReadInt32(element, "turns"),
            ReadInt32(element, "providerRequests"),
            inputTokens,
            outputTokens,
            ReadInt32(element, "activeWorkers"),
            ReadString(element, "lastCheckpointId"),
            ReadString(element, "currentBlocker"),
            ReadString(element, "nextAction"));
    }

    private static int? ReadInt32(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.TryGetInt32(out var parsed) ? parsed : null;

    private static long? ReadInt64(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.TryGetInt64(out var parsed) ? parsed : null;

    private static string? ReadString(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;
}
