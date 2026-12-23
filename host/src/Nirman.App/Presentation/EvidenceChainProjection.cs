using System.Text.Json;

namespace Nirman.App.Presentation;

/// <summary>The canonical evidence chain of AGENTS.md §9, in reading order.</summary>
public enum EvidenceChainStage
{
    /// <summary>The raw observation.</summary>
    Observation,

    /// <summary>The durable evidence record.</summary>
    EvidenceRecord,

    /// <summary>The validation result over that evidence.</summary>
    ValidationResult,

    /// <summary>The certification decision.</summary>
    CertificationDecision,

    /// <summary>The completion decision.</summary>
    CompletionDecision,
}

/// <summary>One step of the evidence chain as the supervisor projected it.</summary>
/// <param name="Stage">The canonical stage.</param>
/// <param name="Id">Stable record identity.</param>
/// <param name="Summary">A safe summary; never a payload.</param>
/// <param name="Freshness">The freshness token.</param>
/// <param name="Dependencies">The record ids this step depends on.</param>
/// <param name="InvalidationReason">Why the step is no longer valid, when it is not.</param>
public sealed record EvidenceChainStep(
    EvidenceChainStage Stage,
    string Id,
    string Summary,
    string Freshness,
    IReadOnlyList<string> Dependencies,
    string? InvalidationReason)
{
    /// <summary>Whether the step is fresh enough to support a claim.</summary>
    public bool IsFresh =>
        string.IsNullOrWhiteSpace(InvalidationReason)
        && (string.Equals(Freshness, "VERIFIED", StringComparison.Ordinal)
            || string.Equals(Freshness, "FRESH", StringComparison.Ordinal));

    /// <summary>A text label that always names the stage and freshness.</summary>
    public string TextLabel => $"{Stage}: {Freshness}";
}

/// <summary>The displayed chain and whether it can support a completion claim.</summary>
/// <param name="Steps">The chain in canonical reading order.</param>
/// <param name="Problems">Structural or freshness defects.</param>
/// <param name="CanSupportCompletion">Whether every link is present and fresh.</param>
/// <param name="BlockingReason">The first reason completion is not supported, when it is not.</param>
public sealed record EvidenceChainView(
    IReadOnlyList<EvidenceChainStep> Steps,
    IReadOnlyList<string> Problems,
    bool CanSupportCompletion,
    string? BlockingReason);

/// <summary>
/// Builds the evidence view of milestone M19: Observation → EvidenceRecord →
/// ValidationResult → CertificationDecision → CompletionDecision. A model
/// summary is never a step, and a chain with a missing, stale, or invalidated
/// link cannot support completion. The view decides nothing; the completion
/// authority owns the decision.
/// </summary>
public static class EvidenceChainProjection
{
    private static readonly EvidenceChainStage[] StageOrder =
    [
        EvidenceChainStage.Observation,
        EvidenceChainStage.EvidenceRecord,
        EvidenceChainStage.ValidationResult,
        EvidenceChainStage.CertificationDecision,
        EvidenceChainStage.CompletionDecision,
    ];

    /// <summary>The canonical stage order.</summary>
    public static IReadOnlyList<EvidenceChainStage> OrderedStages => StageOrder;

    /// <summary>
    /// Orders and validates a chain.
    /// </summary>
    /// <param name="steps">The projected steps, in any order.</param>
    /// <returns>The displayed chain and whether it supports completion.</returns>
    public static EvidenceChainView Build(IReadOnlyList<EvidenceChainStep> steps)
    {
        ArgumentNullException.ThrowIfNull(steps);
        var problems = new List<string>();
        var byStage = new Dictionary<EvidenceChainStage, EvidenceChainStep>();
        foreach (var step in steps.OrderBy(step => Array.IndexOf(StageOrder, step.Stage)))
        {
            if (!byStage.TryAdd(step.Stage, step))
            {
                problems.Add($"The chain carried more than one {step.Stage}; the first is kept.");
            }
        }

        var ordered = new List<EvidenceChainStep>();
        string? blocking = null;
        foreach (var stage in StageOrder)
        {
            if (!byStage.TryGetValue(stage, out var step))
            {
                problems.Add($"The chain is missing its {stage} step.");
                blocking ??= $"No {stage} record exists, so completion is not proven.";
                continue;
            }

            ordered.Add(step);
            if (ordered.Count > 1)
            {
                var previous = ordered[^2];
                if (!step.Dependencies.Contains(previous.Id, StringComparer.Ordinal))
                {
                    problems.Add(
                        $"The {stage} step '{step.Id}' does not depend on the {previous.Stage} step '{previous.Id}'; the chain is not linked.");
                    blocking ??= $"The {stage} step is not linked to its {previous.Stage}.";
                }
            }

            if (!step.IsFresh)
            {
                var why = string.IsNullOrWhiteSpace(step.InvalidationReason)
                    ? $"freshness is {step.Freshness}"
                    : $"it was invalidated: {step.InvalidationReason}";
                problems.Add($"The {stage} step '{step.Id}' cannot support a claim because {why}.");
                blocking ??= $"The {stage} step is not current ({why}).";
            }
        }

        return new EvidenceChainView(ordered, problems, blocking is null, blocking);
    }

    /// <summary>
    /// Reads a projected chain from a JSON array of step objects. An unknown
    /// stage token is reported and skipped; it is never mapped to a known stage.
    /// </summary>
    /// <param name="element">The projected array.</param>
    /// <param name="problems">Tokens or shapes that could not be read.</param>
    /// <returns>The readable steps.</returns>
    public static IReadOnlyList<EvidenceChainStep> Read(JsonElement element, out IReadOnlyList<string> problems)
    {
        var found = new List<string>();
        var steps = new List<EvidenceChainStep>();
        if (element.ValueKind != JsonValueKind.Array)
        {
            found.Add($"The evidence chain was a JSON {element.ValueKind}, not an array.");
            problems = found;
            return steps;
        }

        foreach (var item in element.EnumerateArray())
        {
            if (item.ValueKind != JsonValueKind.Object)
            {
                found.Add("An evidence chain entry was not an object.");
                continue;
            }

            var stageToken = ReadString(item, "stage");
            var stage = stageToken switch
            {
                "OBSERVATION" => EvidenceChainStage.Observation,
                "EVIDENCE_RECORD" => EvidenceChainStage.EvidenceRecord,
                "VALIDATION_RESULT" => EvidenceChainStage.ValidationResult,
                "CERTIFICATION_DECISION" => EvidenceChainStage.CertificationDecision,
                "COMPLETION_DECISION" => EvidenceChainStage.CompletionDecision,
                _ => (EvidenceChainStage?)null,
            };
            if (stage is null)
            {
                found.Add($"An evidence chain entry named an unrecognized stage ({stageToken ?? "none"}).");
                continue;
            }

            var id = ReadString(item, "id");
            if (string.IsNullOrWhiteSpace(id))
            {
                found.Add($"The {stage} entry has no id.");
                continue;
            }

            var dependencies = new List<string>();
            if (item.TryGetProperty("dependencies", out var dependencyElement)
                && dependencyElement.ValueKind == JsonValueKind.Array)
            {
                foreach (var dependency in dependencyElement.EnumerateArray())
                {
                    if (dependency.ValueKind == JsonValueKind.String && dependency.GetString() is { } value)
                    {
                        dependencies.Add(value);
                    }
                }
            }

            steps.Add(new EvidenceChainStep(
                stage.Value,
                id,
                ReadString(item, "summary") ?? string.Empty,
                ReadString(item, "freshness") ?? "UNRESOLVED",
                dependencies,
                ReadString(item, "invalidationReason")));
        }

        problems = found;
        return steps;
    }

    private static string? ReadString(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;
}
