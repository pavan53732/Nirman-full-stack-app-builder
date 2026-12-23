using System.Text.RegularExpressions;

namespace Nirman.App.Presentation;

/// <summary>
/// A credential-shaped value was found. The matched text is deliberately not
/// carried: a scanner result is shown to the user, and echoing the value would
/// leak the very secret it reports.
/// </summary>
/// <param name="Kind">A short description of the shape that matched.</param>
public sealed record SecretMatch(string Kind);

/// <summary>
/// Detects credential-shaped text before it can be displayed or persisted.
/// It is a display guard, not a security boundary: the supervisor owns secret
/// handling, and this scanner only keeps the UI from rendering a raw key.
/// </summary>
public static partial class SecretMaterialScanner
{
    /// <summary>
    /// Scans text for a credential-shaped value.
    /// </summary>
    /// <param name="text">The text about to be displayed.</param>
    /// <returns>The match, or null when nothing credential-shaped was found.</returns>
    public static SecretMatch? Find(string? text)
    {
        if (string.IsNullOrWhiteSpace(text))
        {
            return null;
        }

        foreach (var prefix in KnownPrefixes)
        {
            if (text.Contains(prefix, StringComparison.Ordinal))
            {
                return new SecretMatch($"a value with the '{prefix.TrimEnd('_', '-')}' credential prefix");
            }
        }

        if (KeyAssignmentPattern().IsMatch(text))
        {
            return new SecretMatch("a key assignment");
        }

        if (AuthorizationPattern().IsMatch(text))
        {
            return new SecretMatch("an authorization header");
        }

        if (PrivateKeyPattern().IsMatch(text))
        {
            return new SecretMatch("a private key block");
        }

        if (HighEntropyTokenPattern().IsMatch(text))
        {
            return new SecretMatch("a long mixed-case token");
        }

        return null;
    }

    /// <summary>Whether text contains credential-shaped material.</summary>
    /// <param name="text">The text to check.</param>
    /// <returns>True when material was found.</returns>
    public static bool Contains(string? text) => Find(text) is not null;

    private static readonly string[] KnownPrefixes =
    [
        "sk-",
        "AIza",
        "ghp_",
        "gho_",
        "ghs_",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "AKIA",
        "-----BEGIN ",
    ];

    [GeneratedRegex(@"(?i)\b(api[_-]?key|apikey|secret[_-]?key|client[_-]?secret|access[_-]?token)\b\s*[:=]\s*\S{8,}")]
    private static partial Regex KeyAssignmentPattern();

    [GeneratedRegex(@"(?i)\bauthorization\b\s*:\s*(bearer|basic|token)\s+\S{8,}")]
    private static partial Regex AuthorizationPattern();

    [GeneratedRegex(@"-----BEGIN [A-Z ]*PRIVATE KEY-----")]
    private static partial Regex PrivateKeyPattern();

    /// <summary>
    /// A long token that mixes upper case, lower case, digits, and a separator.
    /// Pure hex is excluded so that artifact hashes are not mistaken for keys.
    /// </summary>
    [GeneratedRegex(@"\b(?=[A-Za-z0-9_\-]{32,}\b)(?=[^\s]*[a-z])(?=[^\s]*[A-Z])(?=[^\s]*[0-9])(?=[^\s]*[_\-])[A-Za-z0-9_\-]+\b")]
    private static partial Regex HighEntropyTokenPattern();
}
