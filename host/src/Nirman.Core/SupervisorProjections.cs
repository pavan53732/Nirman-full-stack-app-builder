using System.Globalization;
using System.Text.Json;
using Nirman.Ipc;

namespace Nirman.Core;

/// <summary>
/// One task row as the supervisor reported it. This is a presentation record,
/// not a canonical schema: it carries only the fields the workspace surface
/// displays.
/// </summary>
/// <param name="TaskId">Stable task identity.</param>
/// <param name="State">The task-execution state name the supervisor reported.</param>
/// <param name="Revision">Monotonic task revision.</param>
/// <param name="Reason">Why the task is in its current state.</param>
public sealed record SupervisorTaskSummary(string TaskId, string State, ulong Revision, string Reason);

/// <summary>
/// The project projection the supervisor returned for <c>project.open</c> or
/// <c>connection.reconnect</c>.
/// </summary>
/// <param name="ProjectionRevision">The projection revision after the command.</param>
/// <param name="Tasks">The project's durable tasks.</param>
/// <param name="EventRange">The durable event range replayed, when events were replayed.</param>
public sealed record SupervisorProjectSnapshot(
    ulong ProjectionRevision,
    IReadOnlyList<SupervisorTaskSummary> Tasks,
    EventRange? EventRange)
{
    /// <summary>
    /// The response status this projection was read from (build spec §76.3,
    /// TA §81.4). Only an authoritative status may advance the projection.
    /// </summary>
    public SupervisorProjectionStatus Status { get; init; } = SupervisorProjectionStatus.Authoritative;

    /// <summary>
    /// The replay plan the supervisor returned with a <c>connection.reconnect</c>
    /// result, when it returned one.
    /// </summary>
    public SupervisorReplaySummary? Replay { get; init; }
}

/// <summary>The single task a task command returned and the revision it produced.</summary>
/// <param name="ProjectionRevision">The projection revision after the command.</param>
/// <param name="Task">The affected task.</param>
public sealed record SupervisorTaskSnapshot(ulong ProjectionRevision, SupervisorTaskSummary Task)
{
    /// <summary>
    /// The response status this projection was read from (build spec §76.3,
    /// TA §81.4). Only an authoritative status may advance the projection.
    /// </summary>
    public SupervisorProjectionStatus Status { get; init; } = SupervisorProjectionStatus.Authoritative;
}

/// <summary>
/// One <c>validation.run</c> result as the supervisor reported it. This is a
/// presentation record, not a canonical schema: it carries the classification,
/// the process outcome, and the bounded captured streams.
/// </summary>
/// <param name="Classification">The supervisor's classification (<c>PASSED</c>, <c>FAILED</c>, <c>UNVERIFIED</c>, <c>STALE</c>, or <c>TERMINAL</c>).</param>
/// <param name="ExitCode">The process exit code, when one was produced.</param>
/// <param name="TimedOut">Whether the command hit its wall-clock limit.</param>
/// <param name="DurationMilliseconds">The wall-clock duration, when reported.</param>
/// <param name="StandardOutput">Captured standard output, already bounded by the supervisor.</param>
/// <param name="StandardError">Captured standard error, already bounded by the supervisor.</param>
/// <param name="EventSequence">The durable event recorded for the validation, when reported.</param>
/// <param name="ValidationOutcome">The evidence outcome (<c>VERIFIED</c>, <c>UNVERIFIED</c>, <c>UNAVAILABLE</c>, <c>USER_REQUIRED</c>, <c>FAILED</c>), when reported.</param>
/// <param name="ValidationReason">Why the run earned its outcome, when reported.</param>
/// <param name="ValidationPlanId">The declared plan the run was bound to, when reported.</param>
/// <param name="CheckId">The declared check the run validated, when reported.</param>
public sealed record SupervisorValidationResult(
    string Classification,
    int? ExitCode,
    bool TimedOut,
    long? DurationMilliseconds,
    string StandardOutput,
    string StandardError,
    ulong? EventSequence,
    string? ValidationOutcome = null,
    string? ValidationReason = null,
    string? ValidationPlanId = null,
    string? CheckId = null)
{
    /// <summary>
    /// The response status this result was read from (build spec §76.3,
    /// TA §81.4). Only an authoritative status may advance the projection.
    /// </summary>
    public SupervisorProjectionStatus Status { get; init; } = SupervisorProjectionStatus.Authoritative;
}

/// <summary>One artifact the build reported under a <c>build/outputs</c> directory.</summary>
/// <param name="RelativePath">The POSIX-relative path from the workspace root.</param>
/// <param name="Kind">The artifact kind token (<c>APK</c>, <c>AAB</c>, or <c>AAR</c>).</param>
/// <param name="SizeBytes">The artifact size.</param>
public sealed record SupervisorBuildArtifact(string RelativePath, string Kind, ulong SizeBytes);

/// <summary>One structured Gradle diagnostic, with credential-shaped values already redacted.</summary>
/// <param name="Kind">The diagnostic kind token.</param>
/// <param name="Message">The message, possibly redacted by the supervisor.</param>
/// <param name="File">The file the diagnostic names, when it names one.</param>
/// <param name="Line">The one-based line, when known.</param>
/// <param name="Column">The one-based column, when known.</param>
/// <param name="Task">The Gradle task the diagnostic belongs to, when known.</param>
/// <param name="Redacted">Whether a credential-shaped value was redacted.</param>
public sealed record SupervisorBuildDiagnostic(
    string Kind,
    string Message,
    string? File,
    uint? Line,
    uint? Column,
    string? Task,
    bool Redacted);

/// <summary>
/// One <c>artifact.build</c> result as the supervisor reported it. This is a
/// presentation record, not a canonical schema.
/// </summary>
/// <param name="Classification">The build classification token.</param>
/// <param name="ExitCode">The process exit code, when one was produced.</param>
/// <param name="DurationMilliseconds">The wall-clock duration, when reported.</param>
/// <param name="Artifacts">The artifacts found under <c>build/outputs</c>.</param>
/// <param name="Diagnostics">The parsed Gradle diagnostics.</param>
/// <param name="StandardOutputTruncated">Whether standard output was truncated by the supervisor.</param>
/// <param name="StandardErrorTruncated">Whether standard error was truncated by the supervisor.</param>
public sealed record SupervisorBuildResult(
    string Classification,
    int? ExitCode,
    long? DurationMilliseconds,
    IReadOnlyList<SupervisorBuildArtifact> Artifacts,
    IReadOnlyList<SupervisorBuildDiagnostic> Diagnostics,
    bool StandardOutputTruncated,
    bool StandardErrorTruncated)
{
    /// <summary>
    /// The response status this result was read from (build spec §76.3,
    /// TA §81.4). Only an authoritative status may advance the projection.
    /// </summary>
    public SupervisorProjectionStatus Status { get; init; } = SupervisorProjectionStatus.Authoritative;
}

/// <summary>
/// Projects the supervisor's typed command results into the display records the
/// workspace surface renders. Every reader here mirrors a JSON shape the Rust
/// supervisor actually writes; the field names are the wire contract, not local
/// choices, so a drift is a defect this library's tests can catch.
/// </summary>
public static class SupervisorProjections
{
    /// <summary>Reads the project projection of <c>project.open</c> or <c>connection.reconnect</c>.</summary>
    /// <param name="envelope">The successful response envelope.</param>
    /// <returns>The project snapshot.</returns>
    /// <exception cref="InvalidDataException">The response carried no result reference.</exception>
    public static SupervisorProjectSnapshot ReadProjectSnapshot(UiResponseEnvelope envelope)
    {
        ArgumentNullException.ThrowIfNull(envelope);
        var result = ReadResultRef(envelope);
        var revision = ReadProjectionRevision(result, envelope.ProjectionSnapshotRefOptional);

        var tasks = new List<SupervisorTaskSummary>();
        if (result.ValueKind == JsonValueKind.Object
            && result.TryGetProperty("tasks", out var taskArray)
            && taskArray.ValueKind == JsonValueKind.Array)
        {
            foreach (var element in taskArray.EnumerateArray())
            {
                if (ReadTask(element) is { } task)
                {
                    tasks.Add(task);
                }
            }
        }

        return new SupervisorProjectSnapshot(revision, tasks, envelope.EventRangeOptional)
        {
            Status = SupervisorProjectionStatus.Classify(envelope.Status),
            Replay = ReadReplaySummary(result),
        };
    }

    /// <summary>
    /// Reads the full <c>ProjectionSnapshot</c> of <c>project.open</c>,
    /// <c>connection.reconnect</c>, or a command that returned one: the
    /// snapshot revision plus whichever of the seven typed projections
    /// (TA §81.1) the response carries.
    /// </summary>
    /// <param name="envelope">The successful response envelope.</param>
    /// <returns>The typed projection snapshot, flagged with the response status.</returns>
    /// <exception cref="InvalidDataException">The response carried no result reference.</exception>
    /// <exception cref="SupervisorProjectionUntrustedException">
    /// The response was not authoritative and carried no usable result.
    /// </exception>
    public static ProjectionSnapshot ReadProjectionSnapshot(UiResponseEnvelope envelope)
    {
        ArgumentNullException.ThrowIfNull(envelope);
        var result = ReadResultRef(envelope);
        var status = SupervisorProjectionStatus.Classify(envelope.Status);
        var snapshot = ProjectionSnapshotReader.TryRead(result)
            ?? new ProjectionSnapshot(
                ReadProjectionRevision(result, envelope.ProjectionSnapshotRefOptional),
                null, null, null, null, null, null, null);

        // project.open and connection.reconnect project the tasks at the top
        // level of the result rather than under taskProjection; read them as
        // that projection so a reconnect carries worker truth and task truth
        // through one type.
        var taskProjection = snapshot.TaskProjection ?? ReadTopLevelTaskProjection(snapshot.ProjectionRevision, result);
        return snapshot with
        {
            TaskProjection = taskProjection,
            Status = status,
            Replay = ReadReplaySummary(result),
        };
    }

    /// <summary>Reads the single task a task command returned.</summary>
    /// <param name="envelope">The successful response envelope.</param>
    /// <returns>The task snapshot.</returns>
    /// <exception cref="InvalidDataException">The response carried no task.</exception>
    public static SupervisorTaskSnapshot ReadTaskSnapshot(UiResponseEnvelope envelope)
    {
        ArgumentNullException.ThrowIfNull(envelope);
        var result = ReadResultRef(envelope);
        if (result.ValueKind == JsonValueKind.Object
            && result.TryGetProperty("task", out var taskElement)
            && ReadTask(taskElement) is { } task)
        {
            return new SupervisorTaskSnapshot(
                ReadProjectionRevision(result, envelope.ProjectionSnapshotRefOptional),
                task)
            {
                Status = SupervisorProjectionStatus.Classify(envelope.Status),
            };
        }

        throw new InvalidDataException("The supervisor response did not contain a task.");
    }

    /// <summary>Reads a <c>validation.run</c> result.</summary>
    /// <param name="envelope">The successful response envelope.</param>
    /// <returns>The validation result.</returns>
    /// <exception cref="InvalidDataException">The response carried no result reference.</exception>
    public static SupervisorValidationResult ReadValidationResult(UiResponseEnvelope envelope)
    {
        ArgumentNullException.ThrowIfNull(envelope);
        var result = ReadResultRef(envelope);
        var classification = ReadString(result, "classification") ?? "UNKNOWN";
        var exitCode = ReadInt32(result, "exitCode");
        var timedOut = ReadBoolean(result, "timedOut");
        var sequence = ReadUInt64(result, "eventSequence");
        var outcome = ReadString(result, "validationOutcome");
        var reason = ReadString(result, "validationReason");
        var planId = ReadString(result, "validationPlanId");
        var checkId = ReadString(result, "checkId");
        long? duration = null;
        var stdout = string.Empty;
        var stderr = string.Empty;
        if (result.ValueKind == JsonValueKind.Object
            && result.TryGetProperty("command", out var command)
            && command.ValueKind == JsonValueKind.Object)
        {
            exitCode ??= ReadInt32(command, "exitCode");
            timedOut |= ReadBoolean(command, "timedOut");
            duration = ReadInt64(command, "durationMs");
            stdout = ReadString(command, "stdout") ?? string.Empty;
            stderr = ReadString(command, "stderr") ?? string.Empty;
        }

        return new SupervisorValidationResult(
            classification, exitCode, timedOut, duration, stdout, stderr, sequence,
            outcome, reason, planId, checkId)
        {
            Status = SupervisorProjectionStatus.Classify(envelope.Status),
        };
    }

    /// <summary>Reads an <c>artifact.build</c> result.</summary>
    /// <param name="envelope">The successful response envelope.</param>
    /// <returns>The build result.</returns>
    /// <exception cref="InvalidDataException">The response carried no result reference.</exception>
    public static SupervisorBuildResult ReadBuildResult(UiResponseEnvelope envelope)
    {
        ArgumentNullException.ThrowIfNull(envelope);
        var result = ReadResultRef(envelope);
        var classification = ReadString(result, "classification") ?? "UNKNOWN";
        var exitCode = ReadInt32(result, "exitCode");
        var duration = ReadInt64(result, "durationMs");
        var stdoutTruncated = ReadBoolean(result, "stdoutTruncated");
        var stderrTruncated = ReadBoolean(result, "stderrTruncated");

        var artifacts = new List<SupervisorBuildArtifact>();
        if (result.ValueKind == JsonValueKind.Object
            && result.TryGetProperty("artifacts", out var artifactArray)
            && artifactArray.ValueKind == JsonValueKind.Array)
        {
            foreach (var element in artifactArray.EnumerateArray())
            {
                // artifact_build.rs writes each artifact as
                // {"path", "kind", "sha256", "sizeBytes"}; "path" is the
                // relative path from the workspace root.
                var path = ReadString(element, "path");
                if (string.IsNullOrEmpty(path))
                {
                    continue;
                }

                artifacts.Add(new SupervisorBuildArtifact(
                    path,
                    ReadString(element, "kind") ?? "UNKNOWN",
                    ReadUInt64(element, "sizeBytes") ?? 0));
            }
        }

        var diagnostics = new List<SupervisorBuildDiagnostic>();
        if (result.ValueKind == JsonValueKind.Object
            && result.TryGetProperty("diagnostics", out var diagnosticArray)
            && diagnosticArray.ValueKind == JsonValueKind.Array)
        {
            foreach (var element in diagnosticArray.EnumerateArray())
            {
                var message = ReadString(element, "message");
                if (message is null)
                {
                    continue;
                }

                diagnostics.Add(new SupervisorBuildDiagnostic(
                    ReadString(element, "kind") ?? "UNKNOWN",
                    message,
                    ReadString(element, "file"),
                    ReadUInt32(element, "line"),
                    ReadUInt32(element, "column"),
                    ReadString(element, "task"),
                    ReadBoolean(element, "redacted")));
            }
        }

        return new SupervisorBuildResult(
            classification,
            exitCode,
            duration,
            artifacts,
            diagnostics,
            stdoutTruncated,
            stderrTruncated)
        {
            Status = SupervisorProjectionStatus.Classify(envelope.Status),
        };
    }

    /// <summary>
    /// The inline result of a response. The canonical result reference is
    /// untyped and this build has no out-of-band result store, so the reference
    /// carries the typed result object itself.
    /// </summary>
    private static JsonElement ReadResultRef(UiResponseEnvelope envelope)
    {
        if (envelope.ResultRefOptional is { } result
            && result.ValueKind is not (JsonValueKind.Null or JsonValueKind.Undefined))
        {
            return result;
        }

        var status = SupervisorProjectionStatus.Classify(envelope.Status);
        if (!status.IsAuthoritative)
        {
            // A stale, replayed, or terminal response carries no result this
            // client may apply. Report the status instead of reading it as a
            // malformed response.
            throw new SupervisorProjectionUntrustedException(status);
        }

        throw new InvalidDataException("The supervisor response did not contain a result reference.");
    }

    /// <summary>
    /// The task projection a <c>project.open</c> or <c>connection.reconnect</c>
    /// result carries at its top level: <c>tasks</c> and
    /// <c>projectionRevision</c>, which is exactly what the supervisor writes.
    /// </summary>
    private static TaskProjection? ReadTopLevelTaskProjection(ulong revision, JsonElement result)
    {
        if (result.ValueKind != JsonValueKind.Object
            || !result.TryGetProperty("tasks", out var taskArray)
            || taskArray.ValueKind != JsonValueKind.Array)
        {
            return null;
        }

        var tasks = new List<SupervisorTaskSummary>();
        foreach (var element in taskArray.EnumerateArray())
        {
            if (ReadTask(element) is { } task)
            {
                tasks.Add(task);
            }
        }

        return new TaskProjection(revision, tasks);
    }

    /// <summary>
    /// The replay plan a <c>connection.reconnect</c> result carries under
    /// <c>replay</c>, when it carries one.
    /// </summary>
    private static SupervisorReplaySummary? ReadReplaySummary(JsonElement result) =>
        result.ValueKind == JsonValueKind.Object
        && result.TryGetProperty("replay", out var replay)
            ? SupervisorReplaySummary.TryRead(replay)
            : null;

    /// <summary>
    /// The projection revision a response was computed against: the result's
    /// own revision when it reports one, otherwise the revision encoded in the
    /// projection snapshot reference.
    /// </summary>
    private static ulong ReadProjectionRevision(JsonElement result, string? projectionSnapshotRef)
    {
        if (result.ValueKind == JsonValueKind.Object
            && result.TryGetProperty("projectionRevision", out var revisionElement)
            && revisionElement.TryGetUInt64(out var reportedRevision))
        {
            return reportedRevision;
        }

        if (!string.IsNullOrEmpty(projectionSnapshotRef))
        {
            var separator = projectionSnapshotRef.LastIndexOf(':');
            if (separator >= 0
                && ulong.TryParse(
                    projectionSnapshotRef[(separator + 1)..],
                    NumberStyles.None,
                    CultureInfo.InvariantCulture,
                    out var referencedRevision))
            {
                return referencedRevision;
            }
        }

        return 0;
    }

    private static SupervisorTaskSummary? ReadTask(JsonElement element) =>
        ProjectionSnapshotReader.ReadTaskSummary(element);

    private static string? ReadString(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
            && element.TryGetProperty(name, out var value)
            && value.ValueKind == JsonValueKind.String
                ? value.GetString()
                : null;

    private static bool ReadBoolean(JsonElement element, string name)
    {
        if (element.ValueKind != JsonValueKind.Object
            || !element.TryGetProperty(name, out var value))
        {
            return false;
        }

        return value.ValueKind == JsonValueKind.True;
    }

    private static int? ReadInt32(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
            && element.TryGetProperty(name, out var value)
            && value.TryGetInt32(out var parsed)
                ? parsed
                : null;

    private static long? ReadInt64(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
            && element.TryGetProperty(name, out var value)
            && value.TryGetInt64(out var parsed)
                ? parsed
                : null;

    private static uint? ReadUInt32(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
            && element.TryGetProperty(name, out var value)
            && value.TryGetUInt32(out var parsed)
                ? parsed
                : null;

    private static ulong? ReadUInt64(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
            && element.TryGetProperty(name, out var value)
            && value.TryGetUInt64(out var parsed)
                ? parsed
                : null;
}
