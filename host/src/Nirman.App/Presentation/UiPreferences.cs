using System.Text.Json;

namespace Nirman.App.Presentation;

/// <summary>
/// The frontend's own view preferences (TA §57.6): appearance and display
/// filters only. It never carries task, policy, credential, or completion
/// state, and the supervisor never reads it.
/// </summary>
/// <param name="Theme">SYSTEM, LIGHT, or DARK.</param>
/// <param name="LogLevelFilter">The minimum log level shown: DEBUG, INFO, WARNING, or ERROR.</param>
/// <param name="ExpandTaskGraphByDefault">Whether task graph phases start expanded.</param>
public sealed record UiPreferences(
    string Theme,
    string LogLevelFilter,
    bool ExpandTaskGraphByDefault)
{
    /// <summary>The theme tokens the settings screen offers.</summary>
    public static IReadOnlyList<string> Themes { get; } = ["SYSTEM", "LIGHT", "DARK"];

    /// <summary>The defaults used when nothing is stored or the stored value is invalid.</summary>
    public static UiPreferences Default { get; } = new("SYSTEM", "INFO", ExpandTaskGraphByDefault: true);

    /// <summary>
    /// Reads stored preferences, falling back per field. Invalid values are
    /// corrected to their default instead of failing the UI.
    /// </summary>
    /// <param name="json">The stored JSON, or null.</param>
    /// <returns>The preferences to use.</returns>
    public static UiPreferences Parse(string? json)
    {
        if (string.IsNullOrWhiteSpace(json))
        {
            return Default;
        }

        try
        {
            using var document = JsonDocument.Parse(json);
            var root = document.RootElement;
            if (root.ValueKind != JsonValueKind.Object)
            {
                return Default;
            }

            var theme = ReadString(root, "theme")?.ToUpperInvariant();
            var level = LogBuffer.NormalizeLevel(ReadString(root, "logLevelFilter"));
            var expand = !root.TryGetProperty("expandTaskGraphByDefault", out var expandElement)
                || expandElement.ValueKind != JsonValueKind.False;
            return new UiPreferences(
                Themes.Contains(theme, StringComparer.Ordinal) ? theme! : Default.Theme,
                level,
                expand);
        }
        catch (JsonException)
        {
            return Default;
        }
    }

    private static readonly JsonSerializerOptions SerializerOptions = new()
    {
        WriteIndented = true,
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
    };

    /// <summary>Serializes the preferences for the local preference file.</summary>
    /// <returns>Indented JSON.</returns>
    public string Serialize() => JsonSerializer.Serialize(this, SerializerOptions);

    private static string? ReadString(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;
}
