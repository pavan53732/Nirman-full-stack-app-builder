using System.Text.Json;

namespace Nirman.App.Presentation;

/// <summary>
/// One approval as the durable permission events reported it: the request
/// identity, the bound action the answer must echo, the policy rule that raised
/// it, its lifecycle state and revision, and — when the supervisor did not
/// record them — the five Action Center card fields as explicit absences.
/// <para>
/// The supervisor's <c>approval_*</c> payload carries identities, the
/// bound-action fingerprint, the policy rule, the risk class, the state, and the
/// projection revision. It does not carry the operation text, the policy
/// reason, the owning authority, the consequence, or the offered choices, so
/// those stay absent here with a named problem instead of being invented.
/// </para>
/// </summary>
/// <param name="RequestId">The approval request identity.</param>
/// <param name="TaskId">The task the request is bound to.</param>
/// <param name="BoundActionHash">The bound-action fingerprint a resolution must echo.</param>
/// <param name="OwningAuthority">The authority that owns the decision, when reported.</param>
/// <param name="RequestedAction">The action the request would authorize, when reported.</param>
/// <param name="Consequence">What allowing or denying would mean, when reported.</param>
/// <param name="PolicyRule">The policy rule that raised the request.</param>
/// <param name="RiskClass">The risk class the policy engine assigned.</param>
/// <param name="State">The durable approval state token.</param>
/// <param name="Choice">The committed answer, when one was recorded.</param>
/// <param name="Scope">The scope the answer was granted at, when one was recorded.</param>
/// <param name="ProjectionRevision">The projection revision the request was raised at.</param>
/// <param name="ExpiresAt">The expiry time, in epoch seconds, when the payload carried it.</param>
/// <param name="ExpiryReason">Why the request expired, when it did.</param>
/// <param name="Problems">Every required field the payload did not carry.</param>
public sealed record ApprovalCard(
    string RequestId,
    string? TaskId,
    string? BoundActionHash,
    string? OwningAuthority,
    string? RequestedAction,
    string? Consequence,
    string? PolicyRule,
    string? RiskClass,
    string State,
    string? Choice,
    string? Scope,
    ulong? ProjectionRevision,
    ulong? ExpiresAt,
    string? ExpiryReason,
    IReadOnlyList<string> Problems)
{
    /// <summary>The state token of a request that is still waiting for an answer.</summary>
    public const string Pending = "PENDING";

    /// <summary>The state token of a granted request.</summary>
    public const string Granted = "GRANTED";

    /// <summary>The state token of a denied request.</summary>
    public const string Denied = "DENIED";

    /// <summary>The state token of a deferred request.</summary>
    public const string Paused = "PAUSED";

    /// <summary>The state token of a request that can no longer be answered.</summary>
    public const string Expired = "EXPIRED";

    /// <summary>The five Action Center card fields (build spec §4.6), in reading order.</summary>
    public static IReadOnlyList<string> CardFieldNames { get; } =
        ["operation", "policyReason", "owningAuthority", "consequence", "choices"];

    /// <summary>Every durable approval state token.</summary>
    public static IReadOnlyList<string> States { get; } = [Pending, Granted, Denied, Paused, Expired];

    /// <summary>Whether the request is still waiting for an answer.</summary>
    public bool IsPending => string.Equals(State, Pending, StringComparison.Ordinal);

    /// <summary>
    /// Whether the request can be answered at all: a resolution must echo the
    /// bound-action fingerprint and the projection revision it was raised at.
    /// </summary>
    public bool CanBeAnswered =>
        IsPending
        && !string.IsNullOrWhiteSpace(BoundActionHash)
        && ProjectionRevision is not null;

    /// <summary>Whether the payload carried all five Action Center card fields.</summary>
    public bool HasCardFields => Problems.Count == 0;

    /// <summary>A text label that always names the state, so it is never conveyed by color alone.</summary>
    public string TextLabel => $"Approval {RequestId}: {State}";

    /// <summary>
    /// Reads one approval card from an <c>approvals</c> entry. A missing request
    /// identity is a problem, never a synthesized identity.
    /// </summary>
    /// <param name="element">The approval entry.</param>
    /// <param name="card">The card, when the entry was an object.</param>
    /// <param name="problems">Every field the entry did not carry.</param>
    /// <returns>True when the entry was an object.</returns>
    public static bool TryRead(JsonElement element, out ApprovalCard? card, out IReadOnlyList<string> problems)
    {
        card = null;
        var found = new List<string>();
        problems = found;
        if (element.ValueKind != JsonValueKind.Object)
        {
            found.Add($"The approval projection was a JSON {element.ValueKind}, not an object.");
            return false;
        }

        var requestId = ReadString(element, "requestId") ?? ReadString(element, "id");
        if (string.IsNullOrWhiteSpace(requestId))
        {
            found.Add("The approval projection carries no 'requestId', so the decision cannot be answered.");
            requestId = string.Empty;
        }

        var operation = ReadString(element, "operation");
        var policyReason = ReadString(element, "policyReason");
        var owningAuthority = ReadString(element, "owningAuthority");
        var consequence = ReadString(element, "consequence");
        var choices = ReadChoiceList(element);
        foreach (var (name, absent) in new[]
        {
            ("operation", string.IsNullOrWhiteSpace(operation)),
            ("policyReason", string.IsNullOrWhiteSpace(policyReason)),
            ("owningAuthority", string.IsNullOrWhiteSpace(owningAuthority)),
            ("consequence", string.IsNullOrWhiteSpace(consequence)),
            ("choices", choices is null),
        })
        {
            if (absent)
            {
                found.Add($"The approval '{requestId}' does not carry the card's '{name}' field.");
            }
        }

        var state = ReadString(element, "state") ?? Pending;
        if (!States.Contains(state, StringComparer.Ordinal))
        {
            found.Add($"The approval '{requestId}' carries the state '{state}', which is not a durable approval state.");
        }

        card = new ApprovalCard(
            requestId,
            ReadString(element, "taskId"),
            ReadString(element, "boundActionHash") ?? ReadString(element, "actionHash"),
            owningAuthority,
            operation,
            consequence,
            ReadString(element, "policyRule"),
            ReadString(element, "riskClass"),
            state,
            ReadString(element, "choice"),
            ReadString(element, "scope"),
            ReadUnsigned(element, "projectionRevision"),
            ReadUnsigned(element, "expiresAt"),
            ReadString(element, "expiryReason"),
            found);
        return true;
    }

    private static List<string>? ReadChoiceList(JsonElement element)
    {
        if (!element.TryGetProperty("choices", out var choices) || choices.ValueKind != JsonValueKind.Array)
        {
            return null;
        }

        var tokens = new List<string>();
        foreach (var choice in choices.EnumerateArray())
        {
            if (choice.ValueKind == JsonValueKind.String && choice.GetString() is { Length: > 0 } token)
            {
                tokens.Add(token);
            }
        }

        return tokens.Count == 0 ? null : tokens;
    }

    private static string? ReadString(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;

    private static ulong? ReadUnsigned(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.TryGetUInt64(out var parsed) ? parsed : null;
}

/// <summary>The pending decisions the durable approval events describe.</summary>
/// <param name="Cards">Every pending card, ordered by request identity.</param>
/// <param name="ProjectionRevision">The highest projection revision the cards were raised at.</param>
/// <param name="Problems">Every reason a projected card could not be read as a card.</param>
public sealed record ApprovalProjectionSnapshot(
    IReadOnlyList<ApprovalCard> Cards,
    ulong? ProjectionRevision,
    IReadOnlyList<string> Problems)
{
    /// <summary>Whether any decision is waiting.</summary>
    public bool HasPending => Cards.Count > 0;

    /// <summary>The badge label, stating the count in words.</summary>
    public string BadgeLabel => Cards.Count == 1 ? "1 decision waiting" : $"{Cards.Count} decisions waiting";

    /// <summary>
    /// Reads the approvals a continuity or task projection document carries. A
    /// document with no <c>approvals</c> array has no pending decision, which is
    /// stated as such rather than treated as an error.
    /// </summary>
    /// <param name="payload">The projection document, when one was projected.</param>
    /// <param name="problems">Every reason a projected card could not be read.</param>
    /// <returns>The snapshot; empty when no approval was projected.</returns>
    public static ApprovalProjectionSnapshot Read(JsonElement? payload, out IReadOnlyList<string> problems)
    {
        var found = new List<string>();
        problems = found;
        var cards = new List<ApprovalCard>();
        if (payload is not { ValueKind: JsonValueKind.Object } document
            || !document.TryGetProperty("approvals", out var approvals)
            || approvals.ValueKind != JsonValueKind.Array)
        {
            return new ApprovalProjectionSnapshot([], null, found);
        }

        ulong? revision = null;
        foreach (var entry in approvals.EnumerateArray())
        {
            if (!ApprovalCard.TryRead(entry, out var card, out var cardProblems) || card is null)
            {
                found.AddRange(cardProblems);
                continue;
            }

            found.AddRange(cardProblems);
            cards.Add(card);
            if (card.ProjectionRevision is { } raised)
            {
                revision = revision is { } known && known > raised ? known : raised;
            }
        }

        return new ApprovalProjectionSnapshot(
            [.. cards.OrderBy(card => card.RequestId, StringComparer.Ordinal)], revision, found);
    }
}
