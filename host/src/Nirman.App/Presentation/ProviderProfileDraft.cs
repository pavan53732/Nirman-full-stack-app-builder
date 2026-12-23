using System.Globalization;
using System.Text.Json.Nodes;

namespace Nirman.App.Presentation;

/// <summary>
/// The user-editable half of a provider profile, expanded into the complete
/// canonical <c>ProviderProfile</c> the supervisor validates (SCHEMAS §1.62).
/// The draft carries no credential: the raw key travels only in the command's
/// separate <c>apiKey</c> field, and the profile keeps a keychain reference.
/// </summary>
/// <param name="ProfileId">Stable profile identity.</param>
/// <param name="DisplayName">The user-facing name.</param>
/// <param name="BaseUrl">The provider base URL.</param>
/// <param name="ModelId">The default model.</param>
/// <param name="CompatibilityMode">How the provider speaks (ADR-208); defaults to the OpenAI-compatible mode.</param>
/// <param name="Protocol">The wire protocol; must be permitted by the compatibility mode.</param>
/// <param name="Capabilities">Declared capability tokens; defaults to text only.</param>
/// <param name="TimeoutSeconds">Per-request timeout.</param>
public sealed record ProviderProfileDraft(
    string ProfileId,
    string DisplayName,
    string BaseUrl,
    string ModelId,
    string CompatibilityMode = "openai_compatible",
    string Protocol = "chat_completions",
    IReadOnlyList<string>? Capabilities = null,
    int TimeoutSeconds = 120)
{
    /// <summary>The compatibility modes the supervisor accepts.</summary>
    public static IReadOnlyList<string> CompatibilityModes { get; } =
        ["openai_compatible", "anthropic_compatible"];

    /// <summary>The declared-capability vocabulary of SCHEMAS §1.62.</summary>
    public static IReadOnlyList<string> CapabilityTokens { get; } =
        ["text", "vision", "structured_output", "tool_calling", "reasoning"];

    /// <summary>
    /// The thirteen badge tokens the settings surface shows (technical
    /// architecture §24.3). Four of them — file input, streaming, cancellation,
    /// and background requests — have no §1.62 profile field, so they can only
    /// be established by a probe or an explicit user override.
    /// </summary>
    public static IReadOnlyList<string> CapabilityBadgeTokens => ProviderCapabilityBadges.Tokens;

    /// <summary>The reasoning effort levels of SCHEMAS §1.63.</summary>
    public static IReadOnlyList<string> ReasoningEffortLevels => ProviderCapabilityBadges.ReasoningEffortLevels;

    /// <summary>The reasoning-usage sources of SCHEMAS §1.63.</summary>
    public static IReadOnlyList<string> ReasoningUsageSources => ProviderCapabilityBadges.ReasoningUsageSources;

    /// <summary>The attention-profile sources of SCHEMAS §1.18.</summary>
    public static IReadOnlyList<string> AttentionProfileSources => ProviderCapabilityBadges.AttentionProfileSources;

    /// <summary>The distractor sensitivities of SCHEMAS §1.18.</summary>
    public static IReadOnlyList<string> DistractorSensitivities => ProviderCapabilityBadges.DistractorSensitivities;

    /// <summary>The attention-profile confidences of SCHEMAS §1.18.</summary>
    public static IReadOnlyList<string> AttentionConfidences => ProviderCapabilityBadges.AttentionConfidences;

    /// <summary>The context position buckets of SCHEMAS §2.17.</summary>
    public static IReadOnlyList<string> PositionBuckets => ProviderCapabilityBadges.PositionBuckets;

    /// <summary>The protocols a compatibility mode permits (ADR-208).</summary>
    /// <param name="compatibilityMode">The declared mode.</param>
    /// <returns>The permitted protocol tokens.</returns>
    public static IReadOnlyList<string> ProtocolsFor(string compatibilityMode) =>
        compatibilityMode switch
        {
            "openai_compatible" => ["chat_completions", "responses"],
            "anthropic_compatible" => ["messages"],
            _ => [],
        };

    /// <summary>
    /// Every reason the draft cannot be sent, in field order. An empty list
    /// means it is ready.
    /// </summary>
    /// <returns>The problems found.</returns>
    public IReadOnlyList<string> Problems()
    {
        var problems = new List<string>();
        if (string.IsNullOrWhiteSpace(ProfileId))
        {
            problems.Add("Enter a profile id.");
        }

        if (string.IsNullOrWhiteSpace(DisplayName))
        {
            problems.Add("Enter a display name.");
        }

        if (!ProviderProfileProjection.IsSafeBaseUrl(BaseUrl, out var urlProblem))
        {
            problems.Add(urlProblem);
        }

        if (string.IsNullOrWhiteSpace(ModelId))
        {
            problems.Add("Enter a model id.");
        }

        if (!CompatibilityModes.Contains(CompatibilityMode, StringComparer.Ordinal))
        {
            problems.Add($"'{CompatibilityMode}' is not a registered compatibility mode.");
        }
        else if (!ProtocolsFor(CompatibilityMode).Contains(Protocol, StringComparer.Ordinal))
        {
            problems.Add($"The protocol '{Protocol}' is not permitted by '{CompatibilityMode}'.");
        }

        if (TimeoutSeconds <= 0)
        {
            problems.Add("The request timeout must be positive.");
        }

        if (Capabilities is { } capabilities
            && capabilities.Any(capability => !CapabilityTokens.Contains(capability, StringComparer.Ordinal)))
        {
            problems.Add("A declared capability is not in the registered vocabulary.");
        }

        return problems;
    }

    /// <summary>
    /// The complete canonical profile object. Fields the user does not set are
    /// the conservative defaults: no vision or reasoning model, no overrides,
    /// an unprofiled attention record, and a closed circuit.
    /// </summary>
    /// <param name="timestamp">The RFC 3339 creation/update time.</param>
    /// <returns>The profile JSON, with no secret material in any field.</returns>
    public JsonObject ToProfileJson(string timestamp)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(timestamp);
        var capabilities = Capabilities ?? ["text"];
        return new JsonObject
        {
            ["providerProfileId"] = ProfileId,
            ["displayName"] = DisplayName,
            ["compatibilityMode"] = CompatibilityMode,
            ["protocol"] = Protocol,
            ["baseUrl"] = BaseUrl,
            // Empty: the supervisor assigns the deterministic keychain reference.
            ["apiKeySecretRef"] = string.Empty,
            ["customHeadersSecretRefs"] = new JsonArray(),
            ["modelId"] = ModelId,
            ["visionModelId"] = null,
            ["reasoningModelId"] = null,
            ["organizationId"] = null,
            ["projectId"] = null,
            ["capabilities"] = new JsonArray([.. capabilities.Select(capability => JsonValue.Create(capability))]),
            ["capabilityOverrides"] = new JsonArray(),
            ["attentionCapabilities"] = new JsonObject
            {
                ["profileId"] = ProfileId + "-attention",
                ["providerProfileId"] = ProfileId,
                ["modelId"] = ModelId,
                ["source"] = ProviderCapabilityBadges.AttentionSourceUnprofiled,
                ["declaredContextTokens"] = 128_000,
                ["reliableLiteralSpanTokens"] = null,
                ["reliableGistSpanTokens"] = null,
                ["positionalRecall"] = new JsonArray(),
                ["multiNeedleRecall"] = null,
                ["distractorSensitivity"] = ProviderCapabilityBadges.DistractorSensitivityUnknown,
                ["postCompactionRetention"] = null,
                ["toolResultRecallDecay"] = null,
                ["supportsPrefixCaching"] = false,
                ["supportsStructuredCache"] = false,
                ["lastProbedAt"] = null,
                ["probeFixtureId"] = null,
                ["evidenceIds"] = new JsonArray(),
                ["confidence"] = ProviderCapabilityBadges.AttentionConfidenceLow,
            },
            ["reasoningCapabilityProfile"] = new JsonObject
            {
                ["supportsNativeReasoning"] = "unknown",
                ["supportedEffortLevels"] = new JsonArray(),
                ["maxReasoningTokens"] = null,
                ["reasoningUsage"] = ProviderCapabilityBadges.ReasoningUsageUnavailable,
                ["effortParameterMapping"] = new JsonArray(),
                ["supportsPerRequestEffortChange"] = false,
                ["supportsContinuation"] = "unknown",
            },
            ["defaultReasoningEffort"] = ProviderCapabilityBadges.ReasoningEffortNormal,
            ["requestSettings"] = new JsonObject
            {
                ["temperature"] = 0.2,
                ["maxTokens"] = null,
                ["timeoutSeconds"] = TimeoutSeconds,
                ["retryPolicy"] = null,
            },
            ["privacyPolicy"] = null,
            ["networkPolicy"] = null,
            ["enabled"] = true,
            ["status"] = "configured",
            ["lastConnectionTest"] = null,
            ["createdAt"] = timestamp,
            ["updatedAt"] = timestamp,
            ["providerCircuitState"] = "CLOSED",
        };
    }

    /// <summary>The current UTC instant in the RFC 3339 form the profile records.</summary>
    /// <returns>The timestamp.</returns>
    public static string Now() =>
        DateTimeOffset.UtcNow.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'", CultureInfo.InvariantCulture);
}
