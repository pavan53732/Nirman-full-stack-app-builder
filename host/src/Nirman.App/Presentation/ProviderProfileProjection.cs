using System.Text.Json;

namespace Nirman.App.Presentation;

/// <summary>
/// One provider profile as the settings surface may show it. It carries a
/// credential <em>reference</em> only: the raw key never reaches the UI, and
/// <see cref="CredentialSummary"/> is what is displayed.
/// </summary>
/// <param name="ProfileId">Stable profile identity.</param>
/// <param name="DisplayName">The user-facing profile name.</param>
/// <param name="BaseUrl">The provider base URL.</param>
/// <param name="ModelId">The model identifier.</param>
/// <param name="CredentialReference">The keychain reference, never a key.</param>
/// <param name="Capabilities">The declared capability names.</param>
/// <param name="CircuitState">CLOSED, OPEN, HALF_OPEN, or UNKNOWN.</param>
/// <param name="Availability">AVAILABLE, DEGRADED, UNAVAILABLE, USER_REQUIRED, or UNREPORTED.</param>
public sealed record ProviderProfileReference(
    string ProfileId,
    string DisplayName,
    string BaseUrl,
    string ModelId,
    string CredentialReference,
    IReadOnlyList<string> Capabilities,
    string CircuitState,
    string Availability)
{
    /// <summary>
    /// What the settings surface shows for the credential. The stored key is
    /// never displayed again after it is saved (build spec §18 provider
    /// settings; ADR-018).
    /// </summary>
    public string CredentialSummary => string.IsNullOrEmpty(CredentialReference)
        ? "No credential configured"
        : "Configured: key stored in the Windows credential store (reference only; never displayed)";

    /// <summary>The base URL reduced to scheme, host, and path for display.</summary>
    public string DisplayUrl =>
        Uri.TryCreate(BaseUrl, UriKind.Absolute, out var uri)
            ? uri.GetLeftPart(UriPartial.Path)
            : "(invalid URL)";

    /// <summary>A status line that always names the state in words.</summary>
    public string StatusLine => $"Provider {Availability}; circuit {CircuitState}";

    /// <summary>Whether the profile can be used for a request right now.</summary>
    public bool IsUsable =>
        string.Equals(Availability, "AVAILABLE", StringComparison.Ordinal)
        && string.Equals(CircuitState, "CLOSED", StringComparison.Ordinal);
}

/// <summary>One profile and every reason it was refused or adjusted.</summary>
/// <param name="Profile">The profile, when it was safe and complete enough to show.</param>
/// <param name="Problems">The problems found; empty when the profile is clean.</param>
public sealed record ProviderProfileReadResult(ProviderProfileReference? Profile, IReadOnlyList<string> Problems)
{
    /// <summary>Whether a profile was produced.</summary>
    public bool IsValid => Profile is not null;
}

/// <summary>The thirteen capability badges of one provider profile.</summary>
/// <param name="Badges">The badges in canonical order.</param>
/// <param name="Problems">Anything in the profile the reader could not use.</param>
public sealed record ProviderCapabilityReadResult(
    IReadOnlyList<ProviderCapabilityBadge> Badges,
    IReadOnlyList<string> Problems)
{
    /// <summary>How many badges a probe confirmed.</summary>
    public int ConfirmedCount => Badges.Count(badge => badge.State == ProviderCapabilityBadgeState.Confirmed);
}

/// <summary>
/// Reads provider profile projections for the settings screen. It refuses a
/// profile whose credential field carries raw key material instead of a
/// reference, refuses a base URL that embeds credentials, and never echoes a
/// suspect value.
/// </summary>
public static class ProviderProfileProjection
{
    /// <summary>The circuit-state vocabulary of build spec §5.7.5.</summary>
    public static IReadOnlyList<string> CircuitStates { get; } = ["CLOSED", "OPEN", "HALF_OPEN"];

    /// <summary>The availability vocabulary shared with continuity.</summary>
    public static IReadOnlyList<string> AvailabilityStates { get; } =
        ["AVAILABLE", "DEGRADED", "UNAVAILABLE", "USER_REQUIRED"];

    /// <summary>
    /// The thirteen capability badge tokens the settings surface shows
    /// (technical architecture §24.3), in canonical order.
    /// </summary>
    public static IReadOnlyList<string> CapabilityBadgeTokens => ProviderCapabilityBadges.Tokens;

    /// <summary>
    /// Reads the thirteen capability badges from a profile projection. Each
    /// badge is confirmed by a probe, declared by an explicit user override, or
    /// unknown; a provider name alone never establishes one.
    /// </summary>
    /// <param name="element">The profile projection.</param>
    /// <returns>The badges and anything that could not be read.</returns>
    public static ProviderCapabilityReadResult ReadCapabilityBadges(JsonElement element)
    {
        var badges = ProviderCapabilityBadges.Read(element, out var problems);
        return new ProviderCapabilityReadResult(badges, problems);
    }

    /// <summary>
    /// Reads one provider profile object.
    /// </summary>
    /// <param name="element">The profile projection.</param>
    /// <returns>The profile or the problems that refused it.</returns>
    public static ProviderProfileReadResult Read(JsonElement element)
    {
        var problems = new List<string>();
        if (element.ValueKind != JsonValueKind.Object)
        {
            return new ProviderProfileReadResult(
                null, [$"The provider profile was a JSON {element.ValueKind}, not an object."]);
        }

        var profileId = ReadString(element, "profileId");
        var displayName = ReadString(element, "displayName");
        var baseUrl = ReadString(element, "baseUrl");
        var modelId = ReadString(element, "modelId");
        var credentialReference = ReadString(element, "credentialReference");

        if (string.IsNullOrWhiteSpace(profileId))
        {
            problems.Add("The provider profile has no 'profileId'.");
        }

        if (string.IsNullOrWhiteSpace(displayName))
        {
            problems.Add("The provider profile has no 'displayName'.");
        }

        if (!IsSafeBaseUrl(baseUrl, out var urlProblem))
        {
            problems.Add(urlProblem);
        }

        if (string.IsNullOrWhiteSpace(modelId))
        {
            problems.Add("The provider profile has no 'modelId'.");
        }

        if (!IsCredentialReference(credentialReference, out var credentialProblem))
        {
            problems.Add(credentialProblem);
        }

        var capabilities = new List<string>();
        if (element.TryGetProperty("capabilities", out var capabilityElement)
            && capabilityElement.ValueKind == JsonValueKind.Array)
        {
            foreach (var capability in capabilityElement.EnumerateArray())
            {
                var name = capability.ValueKind == JsonValueKind.String ? capability.GetString() : null;
                if (!string.IsNullOrWhiteSpace(name) && !capabilities.Contains(name, StringComparer.Ordinal))
                {
                    capabilities.Add(name);
                }
            }
        }

        var circuit = ReadString(element, "circuitState")?.ToUpperInvariant();
        if (circuit is not null && !CircuitStates.Contains(circuit, StringComparer.Ordinal))
        {
            problems.Add($"The provider circuit state '{circuit}' is not CLOSED, OPEN, or HALF_OPEN.");
            circuit = null;
        }

        var availability = ReadString(element, "availability")?.ToUpperInvariant();
        if (availability is not null && !AvailabilityStates.Contains(availability, StringComparer.Ordinal))
        {
            problems.Add($"The provider availability '{availability}' is not a registered value.");
            availability = null;
        }

        if (problems.Count > 0)
        {
            return new ProviderProfileReadResult(null, problems);
        }

        return new ProviderProfileReadResult(
            new ProviderProfileReference(
                profileId!,
                displayName!,
                baseUrl!,
                modelId!,
                credentialReference ?? string.Empty,
                capabilities,
                circuit ?? "UNKNOWN",
                availability ?? "UNREPORTED"),
            []);
    }

    /// <summary>
    /// Whether a value is a credential reference rather than raw key material.
    /// This is a display guard: the supervisor owns credential storage.
    /// </summary>
    /// <param name="value">The credential field.</param>
    /// <param name="problem">Why it was refused, when it was.</param>
    /// <returns>True when it is safe to treat as a reference.</returns>
    public static bool IsCredentialReference(string? value, out string problem)
    {
        if (string.IsNullOrWhiteSpace(value))
        {
            problem = string.Empty;
            return true;
        }

        if (SecretMaterialScanner.Find(value) is { } match)
        {
            problem = $"The credential field contains {match.Kind}, not a reference; the profile is not shown.";
            return false;
        }

        if (value.Length > 512 || value.Any(char.IsWhiteSpace))
        {
            problem = "The credential field is not an opaque reference (it has whitespace or is too long).";
            return false;
        }

        if (!value.Contains(':') && !Guid.TryParse(value, out _))
        {
            problem = "The credential field is not a recognizable reference; use a keychain reference identifier.";
            return false;
        }

        problem = string.Empty;
        return true;
    }

    /// <summary>
    /// Whether a base URL is an absolute HTTP(S) URL without embedded
    /// credentials.
    /// </summary>
    /// <param name="value">The URL.</param>
    /// <param name="problem">Why it was refused, when it was.</param>
    /// <returns>True when the URL is safe to display and use.</returns>
    public static bool IsSafeBaseUrl(string? value, out string problem)
    {
        if (string.IsNullOrWhiteSpace(value))
        {
            problem = "The provider profile has no 'baseUrl'.";
            return false;
        }

        if (!Uri.TryCreate(value, UriKind.Absolute, out var uri)
            || (uri.Scheme != Uri.UriSchemeHttp && uri.Scheme != Uri.UriSchemeHttps))
        {
            problem = "The provider base URL must be an absolute http or https URL.";
            return false;
        }

        if (!string.IsNullOrEmpty(uri.UserInfo))
        {
            problem = "The provider base URL embeds credentials; use a credential reference instead.";
            return false;
        }

        problem = string.Empty;
        return true;
    }

    private static string? ReadString(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;
}
