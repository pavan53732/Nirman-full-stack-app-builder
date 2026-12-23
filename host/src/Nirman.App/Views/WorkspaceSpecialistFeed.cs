using System.Text.Json;

namespace Nirman.App.Views;

/// <summary>
/// Reads the specialist screens' view records out of the durable projections the
/// workspace already holds. Each reader returns null when the payload does not
/// carry the fields that record needs, so the target screen renders its own
/// explicit empty state instead of a partial or guessed projection.
/// <para>
/// The readers add no interpretation the supervisor did not send: a missing
/// field stays missing, an unknown token is passed through verbatim so the
/// receiving screen can classify it, and no value is defaulted to zero.
/// </para>
/// </summary>
public static class SpecialistProjectionReader
{
    /// <summary>Reads an export record (<c>ExportVerificationRecord</c> shape).</summary>
    /// <param name="payload">The delivery projection payload, when one was projected.</param>
    /// <returns>The export view, or null when the payload carries no export record.</returns>
    public static ExportView? ReadExport(JsonElement? payload)
    {
        if (!IsObject(payload))
        {
            return null;
        }

        var element = payload!.Value;
        var known = false;
        foreach (var name in new[] { "packagingProfile", "artifactId", "copyState", "signingState", "destinationPath" })
        {
            known |= element.TryGetProperty(name, out _);
        }

        if (!known)
        {
            return null;
        }

        var findings = new List<ExportFinding>();
        if (element.TryGetProperty("findings", out var findingArray) && findingArray.ValueKind == JsonValueKind.Array)
        {
            foreach (var finding in findingArray.EnumerateArray())
            {
                if (finding.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }

                findings.Add(new ExportFinding(
                    String(finding, "findingId") ?? string.Empty,
                    String(finding, "summary") ?? string.Empty,
                    String(finding, "disposition") ?? string.Empty,
                    String(finding, "reason") ?? string.Empty));
            }
        }

        return new ExportView(
            String(element, "packagingProfile"),
            String(element, "artifactId"),
            String(element, "artifactKind"),
            String(element, "sourceRevision"),
            String(element, "sourceHash"),
            String(element, "destinationPath"),
            String(element, "destinationHash"),
            String(element, "copyState"),
            String(element, "signingState"),
            String(element, "sbomSummary"),
            String(element, "sbomHash"),
            findings.Count == 0 ? null : findings);
    }

    /// <summary>Reads an environment record (<c>environment.classified</c> shape).</summary>
    /// <param name="payload">The continuity projection payload, when one was projected.</param>
    /// <returns>The diagnostics view, or null when the payload carries no environment record.</returns>
    public static DiagnosticsView? ReadEnvironment(JsonElement? payload)
    {
        if (!IsObject(payload))
        {
            return null;
        }

        var element = payload!.Value;
        var known = false;
        foreach (var name in new[] { "hostPlatform", "targetPlatform", "fingerprint", "capabilities", "prerequisites" })
        {
            known |= element.TryGetProperty(name, out _);
        }

        if (!known)
        {
            return null;
        }

        var tools = new List<KeyValuePair<string, string>>();
        if (element.TryGetProperty("installedTools", out var toolArray) && toolArray.ValueKind == JsonValueKind.Array)
        {
            foreach (var tool in toolArray.EnumerateArray())
            {
                if (tool.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }

                var name = String(tool, "tool") ?? String(tool, "name");
                if (name is not null)
                {
                    tools.Add(new KeyValuePair<string, string>(name, String(tool, "version") ?? string.Empty));
                }
            }
        }

        var prerequisites = new List<DiagnosticsPrerequisite>();
        if (element.TryGetProperty("prerequisites", out var prerequisiteArray) && prerequisiteArray.ValueKind == JsonValueKind.Array)
        {
            foreach (var prerequisite in prerequisiteArray.EnumerateArray())
            {
                if (prerequisite.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }

                prerequisites.Add(new DiagnosticsPrerequisite(
                    String(prerequisite, "tool") ?? string.Empty,
                    String(prerequisite, "detail") ?? string.Empty,
                    String(prerequisite, "repair") ?? string.Empty,
                    String(prerequisite, "state") ?? string.Empty));
            }
        }

        var capabilities = new List<DiagnosticsCapability>();
        if (element.TryGetProperty("capabilities", out var capabilityArray) && capabilityArray.ValueKind == JsonValueKind.Array)
        {
            foreach (var capability in capabilityArray.EnumerateArray())
            {
                if (capability.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }

                var id = String(capability, "capabilityId") ?? String(capability, "id");
                if (id is not null)
                {
                    capabilities.Add(new DiagnosticsCapability(id, String(capability, "state") ?? string.Empty));
                }
            }
        }

        return new DiagnosticsView(
            String(element, "hostPlatform"),
            String(element, "hostState"),
            String(element, "targetPlatform"),
            String(element, "targetState"),
            String(element, "validationPlatform"),
            String(element, "validationState"),
            String(element, "certificationState"),
            String(element, "fingerprint"),
            tools.Count == 0 ? null : tools,
            prerequisites.Count == 0 ? null : prerequisites,
            capabilities.Count == 0 ? null : capabilities,
            String(element, "securitySoftware"),
            Strings(element, "userActions"));
    }

    /// <summary>Reads a task review record.</summary>
    /// <param name="payload">The task projection payload, when one was projected.</param>
    /// <returns>The review view, or null when the payload carries no review record.</returns>
    public static TaskReviewView? ReadReview(JsonElement? payload)
    {
        if (!IsObject(payload))
        {
            return null;
        }

        var element = payload!.Value;
        var known = false;
        foreach (var name in new[] { "request", "plan", "changedFiles", "commands", "tests" })
        {
            known |= element.TryGetProperty(name, out _);
        }

        if (!known)
        {
            return null;
        }

        ReviewTestResults? tests = null;
        if (element.TryGetProperty("tests", out var testElement) && testElement.ValueKind == JsonValueKind.Object)
        {
            tests = new ReviewTestResults(
                Int(testElement, "passed") ?? 0,
                Int(testElement, "failed") ?? 0,
                Int(testElement, "vacuous") ?? 0,
                Int(testElement, "skipped") ?? 0,
                Int(testElement, "notRun") ?? 0);
        }

        return new TaskReviewView(
            String(element, "request"),
            Strings(element, "plan"),
            ReviewRows(element, "changedFiles", "file"),
            ReviewRows(element, "commands", "command"),
            Strings(element, "warnings"),
            tests,
            String(element, "taskId"),
            String(element, "revision"));
    }

    /// <summary>Reads a recovery record.</summary>
    /// <param name="payload">The continuity projection payload, when one was projected.</param>
    /// <returns>The recovery view, or null when the payload carries no recovery record.</returns>
    public static RecoveryView? ReadRecovery(JsonElement? payload)
    {
        if (!IsObject(payload))
        {
            return null;
        }

        var element = payload!.Value;
        var known = false;
        foreach (var name in new[] { "activeLevel", "recoveryLevel", "checkpoints", "requiredRecoveryActions" })
        {
            known |= element.TryGetProperty(name, out _);
        }

        if (!known)
        {
            return null;
        }

        var checkpoints = new List<RecoveryCheckpoint>();
        if (element.TryGetProperty("checkpoints", out var checkpointArray) && checkpointArray.ValueKind == JsonValueKind.Array)
        {
            foreach (var checkpoint in checkpointArray.EnumerateArray())
            {
                if (checkpoint.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }

                var id = String(checkpoint, "checkpointId") ?? String(checkpoint, "id");
                if (id is null)
                {
                    continue;
                }

                checkpoints.Add(new RecoveryCheckpoint(
                    id,
                    String(checkpoint, "tier") ?? string.Empty,
                    String(checkpoint, "validity") ?? string.Empty,
                    checkpoint.TryGetProperty("knownGood", out var knownGood) && knownGood.ValueKind == JsonValueKind.True,
                    String(checkpoint, "revision"),
                    String(checkpoint, "createdAt"),
                    checkpoint.TryGetProperty("restorable", out var restorable) && restorable.ValueKind == JsonValueKind.True));
            }
        }

        return new RecoveryView(
            String(element, "activeLevel") ?? String(element, "recoveryLevel"),
            Strings(element, "requiredRecoveryActions") ?? Strings(element, "summaries"),
            checkpoints.Count == 0 ? null : checkpoints);
    }

    /// <summary>Reads the provisioner state token a continuity record reports, when it reports one.</summary>
    /// <param name="payload">The continuity projection payload.</param>
    /// <returns>The <c>ToolchainProvisioner</c> token, or null when the record carries none.</returns>
    public static string? ReadProvisionerState(JsonElement? payload) =>
        IsObject(payload) ? String(payload!.Value, "provisionerState") ?? String(payload!.Value, "toolchainState") : null;

    private static List<ReviewItemRow>? ReviewRows(JsonElement element, string name, string kind)
    {
        var rows = new List<ReviewItemRow>();
        if (element.TryGetProperty(name, out var array) && array.ValueKind == JsonValueKind.Array)
        {
            foreach (var item in array.EnumerateArray())
            {
                if (item.ValueKind == JsonValueKind.String && item.GetString() is { } text)
                {
                    rows.Add(new ReviewItemRow(text, string.Empty, "\uE8A5", $"{kind}: {text}"));
                }
                else if (item.ValueKind == JsonValueKind.Object)
                {
                    var named = String(item, "path") ?? String(item, "command") ?? String(item, "text");
                    if (named is not null)
                    {
                        rows.Add(new ReviewItemRow(named, String(item, "evidenceId") ?? string.Empty, "\uE8A5", $"{kind}: {named}"));
                    }
                }
            }
        }

        return rows.Count == 0 ? null : rows;
    }

    private static bool IsObject(JsonElement? payload) =>
        payload is { } element && element.ValueKind == JsonValueKind.Object;

    private static string? String(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;

    private static int? Int(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.TryGetInt32(out var parsed) ? parsed : null;

    private static List<string>? Strings(JsonElement element, string name)
    {
        if (!element.TryGetProperty(name, out var array) || array.ValueKind != JsonValueKind.Array)
        {
            return null;
        }

        var values = new List<string>();
        foreach (var item in array.EnumerateArray())
        {
            if (item.ValueKind == JsonValueKind.String && item.GetString() is { } text)
            {
                values.Add(text);
            }
        }

        return values.Count == 0 ? null : values;
    }
}
