using System.Text.Json;

namespace Nirman.App.Presentation;

/// <summary>
/// One revisioned delivery record as the durable export events reported it
/// (<c>ExportVerificationRecord</c>, build spec §74.3; <c>export.rs</c>). The
/// record is read field by field; an export whose payload does not carry the
/// field the surface needs leaves it absent rather than showing a guessed value.
/// </summary>
/// <param name="ExportId">The export identity, when reported.</param>
/// <param name="ArtifactId">The artifact the export copied.</param>
/// <param name="ArtifactKind">The artifact kind token (APK, AAB, SOURCE).</param>
/// <param name="State">The export operation state token.</param>
/// <param name="DeploymentDelivery">The delivery requirement token.</param>
/// <param name="DestinationKind">The destination kind token.</param>
/// <param name="SourceArtifactHash">The source artifact hash.</param>
/// <param name="DestinationHash">The verified destination hash, when one exists.</param>
/// <param name="PostCopyCheck">The post-copy verification reference.</param>
/// <param name="PackagingProfileId">The packaging profile the export was admitted under.</param>
/// <param name="CheckpointId">The checkpoint the artifact was built from.</param>
/// <param name="EvidenceId">The delivery evidence identity.</param>
/// <param name="Resolved">Whether the outcome is terminal.</param>
/// <param name="Problems">Every field the payload did not carry.</param>
public sealed record DeliveryProjectionSnapshot(
    string? ExportId,
    string? ArtifactId,
    string? ArtifactKind,
    string? State,
    string? DeploymentDelivery,
    string? DestinationKind,
    string? SourceArtifactHash,
    string? DestinationHash,
    string? PostCopyCheck,
    string? PackagingProfileId,
    string? CheckpointId,
    string? EvidenceId,
    bool? Resolved,
    IReadOnlyList<string> Problems)
{
    /// <summary>Whether the export is verified and therefore a delivery.</summary>
    public bool IsVerified => string.Equals(State, "VERIFIED", StringComparison.Ordinal);

    /// <summary>Whether the export is unresolved, which is never shown as success.</summary>
    public bool IsUnresolved => Resolved is false;

    /// <summary>
    /// Reads the delivery projection from an <c>artifact.export.*</c> event
    /// payload or from a composed delivery document.
    /// </summary>
    /// <param name="payload">The delivery payload, when one was projected.</param>
    /// <param name="snapshot">The parsed record, when the payload carried one.</param>
    /// <param name="problems">Every field the payload did not carry.</param>
    /// <returns>True when the payload carried an export record.</returns>
    public static bool TryRead(
        JsonElement? payload,
        out DeliveryProjectionSnapshot? snapshot,
        out IReadOnlyList<string> problems)
    {
        snapshot = null;
        var found = new List<string>();
        problems = found;
        if (payload is not { ValueKind: JsonValueKind.Object } element)
        {
            found.Add("The delivery projection is absent, so no export outcome is known.");
            return false;
        }

        var record = element.TryGetProperty("export", out var export) && export.ValueKind == JsonValueKind.Object
            ? export
            : element;
        if (record.ValueKind != JsonValueKind.Object)
        {
            found.Add("The delivery projection carries no export record.");
            return false;
        }

        var state = ReadString(element, "state") ?? ReadString(record, "exportOperationState");
        if (state is null)
        {
            found.Add("The delivery projection carries no export state token.");
        }

        snapshot = new DeliveryProjectionSnapshot(
            ReadString(record, "exportId"),
            ReadString(record, "artifactId"),
            ReadString(record, "artifactKind"),
            state,
            ReadString(record, "deploymentDelivery"),
            ReadString(record, "destinationKind"),
            ReadString(record, "sourceArtifactHash"),
            ReadString(record, "destinationHash"),
            ReadString(record, "postCopyCheck"),
            ReadString(record, "packagingProfileId"),
            ReadString(record, "checkpointId"),
            ReadString(record, "evidenceId"),
            element.TryGetProperty("resolved", out var resolved)
                && resolved.ValueKind is JsonValueKind.True or JsonValueKind.False
                    ? resolved.ValueKind == JsonValueKind.True
                    : null,
            found);
        return true;
    }

    private static string? ReadString(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
        && element.TryGetProperty(name, out var value)
        && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;
}

/// <summary>
/// One artifact build as the durable build events reported it
/// (<c>artifact_build.rs</c>): the classification, the terminal result, and the
/// artifact paths the build produced.
/// </summary>
/// <param name="Classification">The build classification token.</param>
/// <param name="ExitCode">The process exit code, when reported.</param>
/// <param name="DurationMilliseconds">How long the build took, when reported.</param>
/// <param name="DiagnosticCount">How many diagnostics the build produced, when reported.</param>
/// <param name="FailureCode">The failure code of a terminal failure, when there was one.</param>
/// <param name="Stage">The stage a failure occurred at, when there was one.</param>
/// <param name="Terminal">Whether the event is a terminal classification.</param>
/// <param name="Artifacts">The artifact paths the build produced.</param>
/// <param name="Problems">Every field the payload did not carry.</param>
public sealed record ArtifactProjectionSnapshot(
    string? Classification,
    long? ExitCode,
    long? DurationMilliseconds,
    long? DiagnosticCount,
    string? FailureCode,
    string? Stage,
    bool? Terminal,
    IReadOnlyList<string> Artifacts,
    IReadOnlyList<string> Problems)
{
    /// <summary>
    /// Reads the artifact projection from an <c>artifact.build.*</c> payload.
    /// </summary>
    /// <param name="payload">The artifact payload, when one was projected.</param>
    /// <param name="snapshot">The parsed record, when the payload was an object.</param>
    /// <param name="problems">Every field the payload did not carry.</param>
    /// <returns>True when the payload was an object.</returns>
    public static bool TryRead(
        JsonElement? payload,
        out ArtifactProjectionSnapshot? snapshot,
        out IReadOnlyList<string> problems)
    {
        snapshot = null;
        var found = new List<string>();
        problems = found;
        if (payload is not { ValueKind: JsonValueKind.Object } element)
        {
            found.Add("The artifact projection is absent, so no build outcome is known.");
            return false;
        }

        var classification = ReadString(element, "classification");
        if (classification is null)
        {
            found.Add("The artifact event carries no build classification.");
        }

        var artifacts = new List<string>();
        if (element.TryGetProperty("artifacts", out var artifactArray) && artifactArray.ValueKind == JsonValueKind.Array)
        {
            foreach (var artifact in artifactArray.EnumerateArray())
            {
                if (artifact.ValueKind == JsonValueKind.Object && ReadString(artifact, "path") is { } path)
                {
                    artifacts.Add(path);
                }
            }
        }

        snapshot = new ArtifactProjectionSnapshot(
            classification,
            ReadInt64(element, "exitCode"),
            ReadInt64(element, "durationMs"),
            ReadInt64(element, "diagnosticCount"),
            ReadString(element, "failureCode"),
            ReadString(element, "stage"),
            element.TryGetProperty("terminal", out var terminal)
                && terminal.ValueKind is JsonValueKind.True or JsonValueKind.False
                    ? terminal.ValueKind == JsonValueKind.True
                    : null,
            artifacts,
            found);
        return true;
    }

    private static string? ReadString(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
        && element.TryGetProperty(name, out var value)
        && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;

    private static long? ReadInt64(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
        && element.TryGetProperty(name, out var value)
        && value.TryGetInt64(out var parsed)
            ? parsed
            : null;
}

/// <summary>
/// One worker fact as the durable worker events reported it
/// (<c>worker_commands.rs</c>): the run it belongs to, the attempt and lease
/// epoch, and the step, handoff, or reconciliation detail the event carried.
/// </summary>
/// <param name="WorkerRunId">The worker run identity.</param>
/// <param name="TaskId">The task the run works on.</param>
/// <param name="AttemptId">The attempt identity, when reported.</param>
/// <param name="LeaseEpoch">The lease epoch the run holds, when reported.</param>
/// <param name="Capability">The capability the step exercised, when reported.</param>
/// <param name="Stage">The step stage token, when reported.</param>
/// <param name="HandoffId">The handoff identity, when the event carries one.</param>
/// <param name="Consistent">Whether a reconciliation agreed with the observed attempt.</param>
/// <param name="Divergences">The divergence tokens a reconciliation reported.</param>
/// <param name="Problems">Every field the payload did not carry.</param>
public sealed record WorkerProjectionSnapshot(
    string? WorkerRunId,
    string? TaskId,
    ulong? AttemptId,
    ulong? LeaseEpoch,
    string? Capability,
    string? Stage,
    string? HandoffId,
    bool? Consistent,
    IReadOnlyList<string> Divergences,
    IReadOnlyList<string> Problems)
{
    /// <summary>
    /// Reads the worker projection from a durable worker event payload. The
    /// event either carries a nested record (<c>handoff</c>, <c>step</c>) or
    /// the fields at its top level.
    /// </summary>
    /// <param name="payload">The worker payload, when one was projected.</param>
    /// <param name="snapshot">The parsed record, when the payload was an object.</param>
    /// <param name="problems">Every field the payload did not carry.</param>
    /// <returns>True when the payload was an object.</returns>
    public static bool TryRead(
        JsonElement? payload,
        out WorkerProjectionSnapshot? snapshot,
        out IReadOnlyList<string> problems)
    {
        snapshot = null;
        var found = new List<string>();
        problems = found;
        if (payload is not { ValueKind: JsonValueKind.Object } element)
        {
            found.Add("The worker projection is absent, so no worker fact is known.");
            return false;
        }

        var record = element;
        foreach (var nested in new[] { "handoff", "step" })
        {
            if (element.TryGetProperty(nested, out var nestedElement) && nestedElement.ValueKind == JsonValueKind.Object)
            {
                record = nestedElement;
                break;
            }
        }

        if (ReadString(record, "workerRunId") is null)
        {
            found.Add("The worker event carries no 'workerRunId', so it cannot be attributed to a worker run.");
        }

        var divergences = new List<string>();
        if (element.TryGetProperty("divergences", out var divergenceArray)
            && divergenceArray.ValueKind == JsonValueKind.Array)
        {
            foreach (var divergence in divergenceArray.EnumerateArray())
            {
                if (divergence.ValueKind == JsonValueKind.Object && ReadString(divergence, "code") is { } code)
                {
                    divergences.Add(code);
                }
            }
        }

        snapshot = new WorkerProjectionSnapshot(
            ReadString(record, "workerRunId"),
            ReadString(record, "taskId") ?? ReadString(element, "taskId"),
            ReadUnsigned(record, "attemptId") ?? ReadUnsigned(element, "attemptId"),
            ReadUnsigned(record, "leaseEpoch") ?? ReadUnsigned(element, "leaseEpoch"),
            ReadString(record, "capability"),
            ReadString(record, "stage"),
            ReadString(record, "handoffId"),
            element.TryGetProperty("consistent", out var consistent)
                && consistent.ValueKind is JsonValueKind.True or JsonValueKind.False
                    ? consistent.ValueKind == JsonValueKind.True
                    : null,
            divergences,
            found);
        return true;
    }

    private static string? ReadString(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
        && element.TryGetProperty(name, out var value)
        && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;

    private static ulong? ReadUnsigned(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
        && element.TryGetProperty(name, out var value)
        && value.TryGetUInt64(out var parsed)
            ? parsed
            : null;
}
