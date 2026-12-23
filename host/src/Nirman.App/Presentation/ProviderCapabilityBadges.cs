using System.Globalization;
using System.Text.Json;

namespace Nirman.App.Presentation;

/// <summary>Why a provider capability badge shows what it shows.</summary>
public enum ProviderCapabilityBadgeState
{
    /// <summary>A probe produced evidence for the capability.</summary>
    Confirmed,

    /// <summary>The user declared the capability explicitly.</summary>
    UserOverridden,

    /// <summary>Nothing establishes the capability.</summary>
    Unknown,
}

/// <summary>
/// One of the thirteen provider capability badges the AI Settings page shows
/// (technical architecture §24.3). A badge is never inferred from a provider
/// name: it is confirmed by a probe, declared by an explicit user override, or
/// shown as unknown.
/// </summary>
/// <param name="Token">The stable badge token.</param>
/// <param name="Label">The sentence-case label.</param>
/// <param name="Detail">What the evidence behind the badge is.</param>
/// <param name="State">How the badge was established.</param>
public sealed record ProviderCapabilityBadge(
    string Token,
    string Label,
    string Detail,
    ProviderCapabilityBadgeState State)
{
    /// <summary>The badge state in words, so it is never conveyed by color alone.</summary>
    public string StateText => State switch
    {
        ProviderCapabilityBadgeState.Confirmed => "Confirmed by probe",
        ProviderCapabilityBadgeState.UserOverridden => "User-overridden",
        _ => "Unknown",
    };

    /// <summary>The label and state as one line.</summary>
    public string TextLabel => $"{Label}: {StateText}";
}

/// <summary>
/// The closed provider-capability vocabulary of technical architecture §24.3
/// and the <c>AttentionReliabilityProfile</c> tokens of SCHEMAS §1.18, read from
/// a <c>ProviderProfile</c> projection. Every token here is one the Rust domain
/// defines (<c>crates/nirman-domain/src/provider.rs</c>); this type invents none.
/// </summary>
public static class ProviderCapabilityBadges
{
    /// <summary>Text generation; declared by <c>capabilities</c>.</summary>
    public const string Text = "text";

    /// <summary>Image input; declared by <c>capabilities</c>.</summary>
    public const string Vision = "vision";

    /// <summary>File input; established only by a probe or a user override.</summary>
    public const string FileInput = "file_input";

    /// <summary>Tool calling; declared by <c>capabilities</c>.</summary>
    public const string ToolCalls = "tool_calls";

    /// <summary>Structured output; declared by <c>capabilities</c>.</summary>
    public const string StructuredOutput = "structured_output";

    /// <summary>Streaming responses; established only by a probe or a user override.</summary>
    public const string Streaming = "streaming";

    /// <summary>Request cancellation; established only by a probe or a user override.</summary>
    public const string Cancellation = "cancellation";

    /// <summary>Background requests; established only by a probe or a user override.</summary>
    public const string BackgroundRequests = "background_requests";

    /// <summary>Provider-native reasoning; declared by <c>capabilities</c>.</summary>
    public const string Reasoning = "reasoning";

    /// <summary>The supported reasoning effort levels.</summary>
    public const string SupportedReasoningEffortLevels = "supported_reasoning_effort_levels";

    /// <summary>How reasoning usage is obtained from the provider.</summary>
    public const string ReasoningUsageReporting = "reasoning_usage_reporting";

    /// <summary>The declared physical context capacity.</summary>
    public const string ContextCapacity = "context_capacity";

    /// <summary>The attention-reliability profile's source and literal span.</summary>
    public const string AttentionReliability = "attention_reliability";

    /// <summary>The thirteen badge tokens, in the order technical architecture §24.3 lists them.</summary>
    public static IReadOnlyList<string> Tokens { get; } =
    [
        Text,
        Vision,
        FileInput,
        ToolCalls,
        StructuredOutput,
        Streaming,
        Cancellation,
        BackgroundRequests,
        Reasoning,
        SupportedReasoningEffortLevels,
        ReasoningUsageReporting,
        ContextCapacity,
        AttentionReliability,
    ];

    /// <summary>The reasoning effort levels of SCHEMAS §1.63, as they serialize.</summary>
    public static IReadOnlyList<string> ReasoningEffortLevels { get; } =
        ["normal", "extended", "deep", "exhaustive"];

    /// <summary>The ordinary reasoning effort level, the profile default.</summary>
    public const string ReasoningEffortNormal = "normal";

    /// <summary>The reasoning-usage sources of SCHEMAS §1.63, as they serialize.</summary>
    public static IReadOnlyList<string> ReasoningUsageSources { get; } =
        ["reported", "estimated", "unavailable"];

    /// <summary>The source token of a profile whose usage the provider does not report.</summary>
    public const string ReasoningUsageUnavailable = "unavailable";

    /// <summary>The attention-profile sources of SCHEMAS §1.18, as they serialize.</summary>
    public static IReadOnlyList<string> AttentionProfileSources { get; } =
        ["DECLARED", "PROBED", "LEARNED", "UNPROFILED"];

    /// <summary>The source token of an attention profile nothing has measured yet.</summary>
    public const string AttentionSourceUnprofiled = "UNPROFILED";

    /// <summary>The distractor sensitivities of SCHEMAS §1.18.</summary>
    public static IReadOnlyList<string> DistractorSensitivities { get; } =
        ["LOW", "MEDIUM", "HIGH", "UNKNOWN"];

    /// <summary>The sensitivity token of an unmeasured attention profile.</summary>
    public const string DistractorSensitivityUnknown = "UNKNOWN";

    /// <summary>The attention-profile confidences of SCHEMAS §1.18.</summary>
    public static IReadOnlyList<string> AttentionConfidences { get; } =
        ["HIGH", "MEDIUM", "LOW"];

    /// <summary>The confidence token of an unprobed attention profile.</summary>
    public const string AttentionConfidenceLow = "LOW";

    /// <summary>The context position buckets of SCHEMAS §2.17.</summary>
    public static IReadOnlyList<string> PositionBuckets { get; } =
        ["HEAD", "EARLY", "MIDDLE", "LATE", "TAIL"];

    /// <summary>
    /// Reads the thirteen badges from one <c>ProviderProfile</c> projection.
    /// <para>
    /// Evidence rule of technical architecture §24.3: a badge is
    /// <see cref="ProviderCapabilityBadgeState.Confirmed"/> only when the
    /// profile records a successful connection test (its
    /// <c>lastConnectionTest</c>) beside the declared value, or when the
    /// attention profile's own source is <c>PROBED</c> or <c>LEARNED</c>. An
    /// explicit <c>capabilityOverrides</c> entry is
    /// <see cref="ProviderCapabilityBadgeState.UserOverridden"/>. A value the
    /// provider merely declared is shown as
    /// <see cref="ProviderCapabilityBadgeState.Unknown"/>, never as confirmed.
    /// </para>
    /// </summary>
    /// <param name="profile">The profile projection object.</param>
    /// <param name="problems">Anything in the profile the reader could not use.</param>
    /// <returns>The thirteen badges in canonical order.</returns>
    public static IReadOnlyList<ProviderCapabilityBadge> Read(
        JsonElement profile,
        out IReadOnlyList<string> problems)
    {
        var found = new List<string>();
        problems = found;
        if (profile.ValueKind != JsonValueKind.Object)
        {
            found.Add($"The provider profile was a JSON {profile.ValueKind}, not an object.");
            return AllUnknown();
        }

        var declared = ReadStringArray(profile, "capabilities", found);
        var overrides = ReadOverrides(profile, found);
        var probed = HasSuccessfulConnectionTest(profile);
        var effortLevels = ReadStringArray(profile, "reasoningCapabilityProfile", "supportedEffortLevels", found);
        var reasoningUsage = ReadString(profile, "reasoningCapabilityProfile", "reasoningUsage");
        var declaredContextTokens = ReadUInt64(profile, "attentionCapabilities", "declaredContextTokens");
        var attentionSource = ReadString(profile, "attentionCapabilities", "source");
        var literalSpan = ReadUInt64(profile, "attentionCapabilities", "reliableLiteralSpanTokens");

        return
        [
            DeclaredBadge(Text, "Text", declared, overrides, probed, "text generation"),
            DeclaredBadge(Vision, "Vision", declared, overrides, probed, "image input"),
            DeclaredBadge(FileInput, "File input", declared, overrides, probed, "file input"),
            DeclaredBadge(ToolCalls, "Tool calls", declared, overrides, probed, "tool calling"),
            DeclaredBadge(StructuredOutput, "Structured output", declared, overrides, probed, "structured output"),
            DeclaredBadge(Streaming, "Streaming", declared, overrides, probed, "response streaming"),
            DeclaredBadge(Cancellation, "Cancellation", declared, overrides, probed, "request cancellation"),
            DeclaredBadge(BackgroundRequests, "Background requests", declared, overrides, probed, "background requests"),
            DeclaredBadge(Reasoning, "Reasoning", declared, overrides, probed, "provider-native reasoning"),
            EffortLevelsBadge(effortLevels, overrides, probed),
            ReasoningUsageBadge(reasoningUsage, probed),
            ContextCapacityBadge(declaredContextTokens, probed),
            AttentionReliabilityBadge(attentionSource, literalSpan),
        ];
    }

    /// <summary>The badges with no evidence, in canonical order.</summary>
    /// <returns>Thirteen unknown badges.</returns>
    public static IReadOnlyList<ProviderCapabilityBadge> AllUnknown() =>
    [
        .. Tokens.Select(token => new ProviderCapabilityBadge(
            token, LabelFor(token), "No provider profile has been read.", ProviderCapabilityBadgeState.Unknown)),
    ];

    /// <summary>The sentence-case label of one badge token.</summary>
    /// <param name="token">A token from <see cref="Tokens"/>.</param>
    /// <returns>The label.</returns>
    public static string LabelFor(string token) => token switch
    {
        Text => "Text",
        Vision => "Vision",
        FileInput => "File input",
        ToolCalls => "Tool calls",
        StructuredOutput => "Structured output",
        Streaming => "Streaming",
        Cancellation => "Cancellation",
        BackgroundRequests => "Background requests",
        Reasoning => "Reasoning",
        SupportedReasoningEffortLevels => "Supported reasoning effort levels",
        ReasoningUsageReporting => "Reasoning usage reporting",
        ContextCapacity => "Context capacity",
        AttentionReliability => "Attention reliability",
        _ => "Unknown capability",
    };

    private static ProviderCapabilityBadge DeclaredBadge(
        string token,
        string label,
        List<string> declared,
        IReadOnlyList<(string Capability, bool Enabled)> overrides,
        bool probed,
        string what)
    {
        if (IsOverridden(overrides, token) is { } enabled)
        {
            return new ProviderCapabilityBadge(
                token,
                label,
                enabled
                    ? "Enabled by an explicit user override."
                    : "Disabled by an explicit user override.",
                ProviderCapabilityBadgeState.UserOverridden);
        }

        if (!declared.Contains(token, StringComparer.Ordinal))
        {
            return new ProviderCapabilityBadge(
                token, label, $"The profile does not declare {what}.", ProviderCapabilityBadgeState.Unknown);
        }

        return probed
            ? new ProviderCapabilityBadge(
                token, label, $"A successful connection test confirmed {what}.", ProviderCapabilityBadgeState.Confirmed)
            : new ProviderCapabilityBadge(
                token,
                label,
                $"The profile declares {what}, but no successful connection test has confirmed it.",
                ProviderCapabilityBadgeState.Unknown);
    }

    private static ProviderCapabilityBadge EffortLevelsBadge(
        List<string> levels,
        IReadOnlyList<(string Capability, bool Enabled)> overrides,
        bool probed)
    {
        if (levels.Count == 0)
        {
            return new ProviderCapabilityBadge(
                SupportedReasoningEffortLevels,
                "Supported reasoning effort levels",
                "The profile reports no reasoning effort levels.",
                ProviderCapabilityBadgeState.Unknown);
        }

        var known = levels.Where(level => ReasoningEffortLevels.Contains(level, StringComparer.Ordinal)).ToArray();
        var detail = known.Length == 0
            ? "The profile reports effort levels this build does not know."
            : "Reported levels: " + string.Join(", ", known);
        if (IsOverridden(overrides, Reasoning) == false)
        {
            return new ProviderCapabilityBadge(
                SupportedReasoningEffortLevels,
                "Supported reasoning effort levels",
                detail + " Disabled by a user override of reasoning.",
                ProviderCapabilityBadgeState.UserOverridden);
        }
        return new ProviderCapabilityBadge(
            SupportedReasoningEffortLevels,
            "Supported reasoning effort levels",
            detail,
            probed ? ProviderCapabilityBadgeState.Confirmed : ProviderCapabilityBadgeState.Unknown);
    }

    private static ProviderCapabilityBadge ReasoningUsageBadge(string? usage, bool probed)
    {
        if (usage is null || !ReasoningUsageSources.Contains(usage, StringComparer.Ordinal))
        {
            return new ProviderCapabilityBadge(
                ReasoningUsageReporting,
                "Reasoning usage reporting",
                "The profile does not report how reasoning usage is obtained.",
                ProviderCapabilityBadgeState.Unknown);
        }

        if (string.Equals(usage, "unavailable", StringComparison.Ordinal))
        {
            return new ProviderCapabilityBadge(
                ReasoningUsageReporting,
                "Reasoning usage reporting",
                "The provider reports no reasoning usage.",
                ProviderCapabilityBadgeState.Unknown);
        }

        return new ProviderCapabilityBadge(
            ReasoningUsageReporting,
            "Reasoning usage reporting",
            $"Reasoning usage is {usage}.",
            probed ? ProviderCapabilityBadgeState.Confirmed : ProviderCapabilityBadgeState.Unknown);
    }

    private static ProviderCapabilityBadge ContextCapacityBadge(ulong? declaredContextTokens, bool probed)
    {
        if (declaredContextTokens is null or 0)
        {
            return new ProviderCapabilityBadge(
                ContextCapacity,
                "Context capacity",
                "The profile declares no context capacity.",
                ProviderCapabilityBadgeState.Unknown);
        }

        var detail = string.Create(
            CultureInfo.InvariantCulture,
            $"Declared context capacity: {declaredContextTokens.Value} tokens.");
        return new ProviderCapabilityBadge(
            ContextCapacity,
            "Context capacity",
            detail,
            probed ? ProviderCapabilityBadgeState.Confirmed : ProviderCapabilityBadgeState.Unknown);
    }

    private static ProviderCapabilityBadge AttentionReliabilityBadge(string? source, ulong? literalSpan)
    {
        if (source is null || !AttentionProfileSources.Contains(source, StringComparer.Ordinal))
        {
            return new ProviderCapabilityBadge(
                AttentionReliability,
                "Attention reliability",
                "The profile carries no attention-reliability source.",
                ProviderCapabilityBadgeState.Unknown);
        }

        var span = literalSpan is { } tokens
            ? string.Create(CultureInfo.InvariantCulture, $" Reliable literal span: {tokens} tokens.")
            : string.Empty;
        var measured = string.Equals(source, "PROBED", StringComparison.Ordinal)
            || string.Equals(source, "LEARNED", StringComparison.Ordinal);
        return new ProviderCapabilityBadge(
            AttentionReliability,
            "Attention reliability",
            $"Attention profile source: {source}.{span}",
            measured ? ProviderCapabilityBadgeState.Confirmed : ProviderCapabilityBadgeState.Unknown);
    }

    private static bool? IsOverridden(IReadOnlyList<(string Capability, bool Enabled)> overrides, string token)
    {
        foreach (var (capability, enabled) in overrides)
        {
            if (string.Equals(capability, token, StringComparison.Ordinal))
            {
                return enabled;
            }
        }

        return null;
    }

    private static bool HasSuccessfulConnectionTest(JsonElement profile) =>
        profile.TryGetProperty("lastConnectionTest", out var test)
        && test.ValueKind is not (JsonValueKind.Null or JsonValueKind.Undefined);

    private static List<(string Capability, bool Enabled)> ReadOverrides(JsonElement profile, List<string> problems)
    {
        var overrides = new List<(string Capability, bool Enabled)>();
        if (!profile.TryGetProperty("capabilityOverrides", out var array) || array.ValueKind != JsonValueKind.Array)
        {
            return overrides;
        }

        foreach (var item in array.EnumerateArray())
        {
            if (item.ValueKind != JsonValueKind.Object)
            {
                problems.Add("A capability override was not an object.");
                continue;
            }

            var capability = ReadString(item, "capability");
            if (string.IsNullOrWhiteSpace(capability))
            {
                problems.Add("A capability override names no capability.");
                continue;
            }

            var enabled = item.TryGetProperty("enabled", out var flag) && flag.ValueKind == JsonValueKind.True;
            overrides.Add((capability, enabled));
        }

        return overrides;
    }

    private static List<string> ReadStringArray(JsonElement element, string name, List<string> problems)
    {
        var values = new List<string>();
        if (!element.TryGetProperty(name, out var array))
        {
            return values;
        }

        if (array.ValueKind != JsonValueKind.Array)
        {
            problems.Add($"'{name}' was a JSON {array.ValueKind}, not an array.");
            return values;
        }

        foreach (var item in array.EnumerateArray())
        {
            if (item.ValueKind == JsonValueKind.String && item.GetString() is { Length: > 0 } value
                && !values.Contains(value, StringComparer.Ordinal))
            {
                values.Add(value);
            }
        }

        return values;
    }

    private static List<string> ReadStringArray(
        JsonElement element,
        string parent,
        string name,
        List<string> problems) =>
        element.TryGetProperty(parent, out var child) ? ReadStringArray(child, name, problems) : [];

    private static string? ReadString(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;

    private static string? ReadString(JsonElement element, string parent, string name) =>
        element.TryGetProperty(parent, out var child) ? ReadString(child, name) : null;

    private static ulong? ReadUInt64(JsonElement element, string parent, string name) =>
        element.TryGetProperty(parent, out var child) ? ReadUInt64(child, name) : null;

    private static ulong? ReadUInt64(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.TryGetUInt64(out var parsed) ? parsed : null;
}
