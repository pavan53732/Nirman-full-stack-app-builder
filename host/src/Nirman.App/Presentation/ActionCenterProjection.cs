using System.Text.Json;

namespace Nirman.App.Presentation;

/// <summary>
/// One pending decision in the Action Center (build spec §4.6). Every card
/// carries the five required fields and the choices the policy offers. A card
/// is a projection of the supervisor's decision state; it is never optimistic,
/// and resolving it always routes through a supervisor command.
/// </summary>
/// <param name="CardId">Stable card identity.</param>
/// <param name="Operation">The operation the decision would authorize.</param>
/// <param name="PolicyReason">Why policy raised the decision.</param>
/// <param name="OwningAuthority">The authority that owns the decision.</param>
/// <param name="Consequence">What allowing, asking, or denying would mean.</param>
/// <param name="Choices">The offered choices: ALLOW, ASK, and/or DENY.</param>
public sealed record ActionCenterCard(
    string CardId,
    string Operation,
    string PolicyReason,
    string OwningAuthority,
    string Consequence,
    IReadOnlyList<string> Choices)
{
    /// <summary>The ALLOW choice token.</summary>
    public const string Allow = "ALLOW";

    /// <summary>The ASK choice token.</summary>
    public const string Ask = "ASK";

    /// <summary>The DENY choice token.</summary>
    public const string Deny = "DENY";

    /// <summary>Whether the card offers an allow choice.</summary>
    public bool CanAllow => Choices.Contains(Allow, StringComparer.Ordinal);

    /// <summary>Whether the card offers an ask choice.</summary>
    public bool CanAsk => Choices.Contains(Ask, StringComparer.Ordinal);

    /// <summary>Whether the card offers a deny choice.</summary>
    public bool CanDeny => Choices.Contains(Deny, StringComparer.Ordinal);

    /// <summary>
    /// The five fields as one coherent unit, read by a screen reader before
    /// the card's actions (build spec §13.1).
    /// </summary>
    public string AccessibleSummary =>
        $"Operation: {Operation}. Policy reason: {PolicyReason}. Owning authority: {OwningAuthority}. "
        + $"Consequence: {Consequence}. Choices: {string.Join(", ", Choices)}.";
}

/// <summary>The result of reading one approval projection.</summary>
/// <param name="Card">The card, when the projection was complete and safe.</param>
/// <param name="Problems">Every reason the card was refused; empty on success.</param>
public sealed record ActionCenterReadResult(ActionCenterCard? Card, IReadOnlyList<string> Problems)
{
    /// <summary>Whether a card was produced.</summary>
    public bool IsValid => Card is not null;
}

/// <summary>The Action Center's displayed decision list at one projection revision.</summary>
/// <param name="ProjectionRevision">The revision the list was computed from.</param>
/// <param name="Cards">The pending cards, in stable order.</param>
public sealed record ActionCenterState(ulong ProjectionRevision, IReadOnlyList<ActionCenterCard> Cards)
{
    /// <summary>The persistent toolbar badge count.</summary>
    public int BadgeCount => Cards.Count;

    /// <summary>An accessible badge label that always states the count in words.</summary>
    public string BadgeLabel => BadgeCount == 1 ? "1 decision waiting" : $"{BadgeCount} decisions waiting";
}

/// <summary>
/// Reads and orders Action Center cards (build spec §4.6). A card is accepted
/// only when all five required fields are present, its choices are a known
/// subset, and no field carries credential-shaped material. The center never
/// resolves a decision itself: the supervisor's committed projection is the
/// only source of card state.
/// </summary>
public static class ActionCenterProjection
{
    /// <summary>The required card field names, in reading order.</summary>
    public static IReadOnlyList<string> RequiredFields { get; } =
        ["operation", "policyReason", "owningAuthority", "consequence", "choices"];

    /// <summary>
    /// Reads one card from an approval projection object.
    /// </summary>
    /// <param name="element">The projection object.</param>
    /// <param name="cardId">The card identity the projection was filed under.</param>
    /// <returns>The card or the list of problems that refused it.</returns>
    public static ActionCenterReadResult Read(JsonElement element, string cardId)
    {
        var problems = new List<string>();
        if (element.ValueKind != JsonValueKind.Object)
        {
            return new ActionCenterReadResult(
                null, [$"The approval projection was a JSON {element.ValueKind}, not an object."]);
        }

        if (string.IsNullOrWhiteSpace(cardId))
        {
            problems.Add("The approval projection has no card identity.");
            cardId = string.Empty;
        }

        var operation = ReadString(element, "operation");
        var policyReason = ReadString(element, "policyReason");
        var owningAuthority = ReadString(element, "owningAuthority");
        var consequence = ReadString(element, "consequence");
        foreach (var (name, value) in new[]
        {
            ("operation", operation),
            ("policyReason", policyReason),
            ("owningAuthority", owningAuthority),
            ("consequence", consequence),
        })
        {
            if (string.IsNullOrWhiteSpace(value))
            {
                problems.Add($"The card is missing its '{name}' field.");
            }
            else if (SecretMaterialScanner.Find(value) is { } match)
            {
                problems.Add($"The card's '{name}' field contains {match.Kind}; the card is not shown.");
            }
        }

        var choices = ReadChoices(element, problems);
        if (problems.Count > 0)
        {
            return new ActionCenterReadResult(null, problems);
        }

        return new ActionCenterReadResult(
            new ActionCenterCard(cardId, operation!, policyReason!, owningAuthority!, consequence!, choices),
            []);
    }

    /// <summary>
    /// Applies one revisioned decision projection. An older revision is
    /// ignored, a same-revision replacement must be identical, and duplicate
    /// card identities within a projection are reported rather than merged.
    /// </summary>
    /// <param name="current">The displayed state, or null before the first projection.</param>
    /// <param name="projectionRevision">The revision of the incoming projection.</param>
    /// <param name="projected">The cards the supervisor projected.</param>
    /// <param name="problems">Any duplicate identities found in the projection.</param>
    /// <returns>The state to display.</returns>
    public static ActionCenterState Apply(
        ActionCenterState? current,
        ulong projectionRevision,
        IReadOnlyList<ActionCenterCard> projected,
        out IReadOnlyList<string> problems)
    {
        ArgumentNullException.ThrowIfNull(projected);
        var found = new List<string>();
        var seen = new HashSet<string>(StringComparer.Ordinal);
        var ordered = new List<ActionCenterCard>();
        foreach (var card in projected
            .OrderBy(card => card.CardId, StringComparer.Ordinal)
            .ThenBy(card => card.Operation, StringComparer.Ordinal))
        {
            if (!seen.Add(card.CardId))
            {
                found.Add($"The projection listed card '{card.CardId}' more than once; the first is kept.");
                continue;
            }

            ordered.Add(card);
        }

        problems = found;
        if (current is not null && projectionRevision < current.ProjectionRevision)
        {
            return current;
        }

        if (current is not null
            && projectionRevision == current.ProjectionRevision
            && !SameCards(current.Cards, ordered))
        {
            problems = [.. found, $"A conflicting card list arrived at revision {projectionRevision}; the displayed list is kept."];
            return current;
        }

        return new ActionCenterState(projectionRevision, ordered);
    }

    /// <summary>Whether a card still exists in the committed projection.</summary>
    /// <param name="state">The displayed state.</param>
    /// <param name="cardId">The card identity to look for.</param>
    /// <returns>True when the card is present.</returns>
    public static bool Contains(ActionCenterState? state, string cardId)
    {
        ArgumentNullException.ThrowIfNull(cardId);
        return state is not null && state.Cards.Any(card => string.Equals(card.CardId, cardId, StringComparison.Ordinal));
    }

    private static List<string> ReadChoices(JsonElement element, List<string> problems)
    {
        if (!element.TryGetProperty("choices", out var choicesElement)
            || choicesElement.ValueKind != JsonValueKind.Array)
        {
            problems.Add("The card is missing its 'choices' field.");
            return [];
        }

        var choices = new List<string>();
        foreach (var choice in choicesElement.EnumerateArray())
        {
            var token = choice.ValueKind == JsonValueKind.String ? choice.GetString()?.ToUpperInvariant() : null;
            if (token is not (ActionCenterCard.Allow or ActionCenterCard.Ask or ActionCenterCard.Deny))
            {
                problems.Add("The card offered a choice that is not ALLOW, ASK, or DENY.");
                continue;
            }

            if (!choices.Contains(token, StringComparer.Ordinal))
            {
                choices.Add(token);
            }
        }

        if (choices.Count == 0)
        {
            problems.Add("The card offered no choice.");
        }

        return choices;
    }

    private static bool SameCards(IReadOnlyList<ActionCenterCard> left, List<ActionCenterCard> right)
    {
        if (left.Count != right.Count)
        {
            return false;
        }

        for (var index = 0; index < left.Count; index++)
        {
            var a = left[index];
            var b = right[index];
            if (!string.Equals(a.CardId, b.CardId, StringComparison.Ordinal)
                || !string.Equals(a.Operation, b.Operation, StringComparison.Ordinal)
                || !string.Equals(a.PolicyReason, b.PolicyReason, StringComparison.Ordinal)
                || !string.Equals(a.OwningAuthority, b.OwningAuthority, StringComparison.Ordinal)
                || !string.Equals(a.Consequence, b.Consequence, StringComparison.Ordinal)
                || !a.Choices.SequenceEqual(b.Choices, StringComparer.Ordinal))
            {
                return false;
            }
        }

        return true;
    }

    private static string? ReadString(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;
}
