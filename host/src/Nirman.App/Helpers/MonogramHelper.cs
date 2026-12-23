namespace Nirman.App.Helpers;

/// <summary>
/// A project or worker monogram: its two letters and the theme token triple that
/// tints it.
/// </summary>
/// <param name="Letters">Two uppercase letters.</param>
/// <param name="BackgroundKey">The theme brush key for the tile fill.</param>
/// <param name="ForegroundKey">The theme brush key for the letters.</param>
/// <param name="BorderKey">The theme brush key for the tile border.</param>
public sealed record Monogram(string Letters, string BackgroundKey, string ForegroundKey, string BorderKey);

/// <summary>
/// Builds the two-letter tile that stands in for a project or worker. Both the
/// letters and the tint are deterministic: the same name always produces the
/// same monogram, so a project is recognizable across sessions without storing
/// any decoration.
/// </summary>
public static class MonogramHelper
{
    /// <summary>The token triples a monogram can use, in hash order.</summary>
    public static IReadOnlyList<(string BackgroundKey, string ForegroundKey, string BorderKey)> Tints { get; } =
    [
        ("NirmanSuccessBgBrush", "NirmanSuccessFgBrush", "NirmanSuccessBorderBrush"),
        ("NirmanInfoBgBrush", "NirmanInfoFgBrush", "NirmanInfoBorderBrush"),
        ("NirmanWarningBgBrush", "NirmanWarningFgBrush", "NirmanWarningBorderBrush"),
        ("NirmanProjectedBgBrush", "NirmanProjectedFgBrush", "NirmanProjectedBorderBrush"),
        ("NirmanNeutralBgBrush", "NirmanNeutralFgBrush", "NirmanNeutralBorderBrush"),
        ("NirmanAccentSubtleBgBrush", "NirmanAccentBrush", "NirmanAccentBorderBrush"),
    ];

    /// <summary>The monogram shown when no name is available.</summary>
    public static Monogram Empty { get; } = For(null);

    /// <summary>
    /// The monogram for a name.
    /// </summary>
    /// <param name="name">A project, worker, or task name.</param>
    /// <returns>Two uppercase letters and one deterministic token triple.</returns>
    public static Monogram For(string? name)
    {
        var letters = LettersFor(name);
        var (background, foreground, border) = Tints[(int)(Hash(name ?? string.Empty) % (uint)Tints.Count)];
        return new Monogram(letters, background, foreground, border);
    }

    /// <summary>
    /// The two letters for a name: the first letter of its first two words, or
    /// the first two characters of a single word. Falls back to "NI" (Nirman).
    /// </summary>
    /// <param name="name">A project, worker, or task name.</param>
    /// <returns>Two uppercase letters.</returns>
    public static string LettersFor(string? name)
    {
        if (string.IsNullOrWhiteSpace(name))
        {
            return "NI";
        }

        var words = name.Split(
            [' ', '-', '_', '.', '/', '\\', '\t', '\n', '\r'],
            StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);

        var first = FirstLetter(words);
        if (first == default)
        {
            return "NI";
        }

        return string.Concat(first, SecondLetter(words, first));
    }

    private static char FirstLetter(string[] words)
    {
        foreach (var word in words)
        {
            foreach (var character in word)
            {
                if (char.IsLetterOrDigit(character))
                {
                    return char.ToUpperInvariant(character);
                }
            }
        }

        return default;
    }

    private static char SecondLetter(string[] words, char first)
    {
        var wordCount = 0;
        foreach (var word in words)
        {
            if (string.IsNullOrEmpty(word) || !word.Any(char.IsLetterOrDigit))
            {
                continue;
            }

            wordCount++;
            if (wordCount == 1)
            {
                continue;
            }

            foreach (var character in word)
            {
                if (char.IsLetterOrDigit(character))
                {
                    return char.ToUpperInvariant(character);
                }
            }
        }

        foreach (var word in words)
        {
            if (string.IsNullOrEmpty(word))
            {
                continue;
            }

            if (char.ToUpperInvariant(word[0]) == first)
            {
                for (var index = 1; index < word.Length; index++)
                {
                    if (char.IsUpper(word[index]))
                    {
                        return char.ToUpperInvariant(word[index]);
                    }
                }

                for (var index = 1; index < word.Length; index++)
                {
                    if (char.IsLetterOrDigit(word[index]))
                    {
                        return char.ToUpperInvariant(word[index]);
                    }
                }
            }
        }

        return first;
    }

    /// <summary>
    /// The stable 32-bit FNV-1a hash of a name. Exposed so a caller can order
    /// tiles the same way the tint is chosen.
    /// </summary>
    /// <param name="name">The name to hash.</param>
    /// <returns>The hash value.</returns>
    public static uint Hash(string name)
    {
        ArgumentNullException.ThrowIfNull(name);

        const uint OffsetBasis = 2166136261;
        const uint Prime = 16777619;

        var hash = OffsetBasis;
        foreach (var character in name.ToUpperInvariant())
        {
            hash ^= character;
            hash *= Prime;
        }

        return hash;
    }
}
