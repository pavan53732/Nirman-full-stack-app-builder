using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;

namespace Nirman.App.Helpers;

/// <summary>
/// Resolves a theme brush key from the application's merged dictionaries.
///
/// XAML resolves <c>ThemeResource</c> references itself; code that has to tint an
/// element per state needs the same lookup. This resolver tries the direct key
/// first and then walks the merged dictionaries' theme dictionaries, so a key
/// declared under <c>Dark</c>, <c>Light</c>, or <c>HighContrast</c> is found for
/// the element's actual theme. It returns null instead of throwing: a missing
/// decoration must never break a surface.
/// </summary>
public static class ThemeBrushResolver
{
    private static Windows.UI.ViewManagement.AccessibilitySettings? _accessibility;

    /// <summary>
    /// Looks up a brush for an element's current theme.
    /// </summary>
    /// <param name="key">The theme brush resource key.</param>
    /// <param name="anchor">The element whose theme decides which dictionary is read.</param>
    /// <param name="brush">The resolved brush, when found.</param>
    /// <returns>True when a brush was resolved.</returns>
    public static bool TryGetBrush(string key, FrameworkElement anchor, out Brush brush)
    {
        ArgumentNullException.ThrowIfNull(key);
        ArgumentNullException.ThrowIfNull(anchor);

        if (Application.Current is not { } application)
        {
            brush = null!;
            return false;
        }

        var resources = application.Resources;
        if (resources.TryGetValue(key, out var direct) && direct is Brush directBrush)
        {
            brush = directBrush;
            return true;
        }

        foreach (var themeKey in ThemeKeysFor(anchor))
        {
            foreach (var dictionary in MergedDictionaries(resources))
            {
                if (dictionary.ThemeDictionaries.TryGetValue(themeKey, out var themed)
                    && themed is ResourceDictionary themedDictionary
                    && themedDictionary.TryGetValue(key, out var themedValue)
                    && themedValue is Brush themedBrush)
                {
                    brush = themedBrush;
                    return true;
                }
            }
        }

        brush = null!;
        return false;
    }

    /// <summary>
    /// The theme dictionary keys to try for an element, most specific first.
    /// </summary>
    /// <param name="anchor">The element whose theme decides the order.</param>
    /// <returns>The dictionary keys to search.</returns>
    private static string[] ThemeKeysFor(FrameworkElement anchor)
    {
        if (HighContrastEnabled)
        {
            return ["HighContrast", "Dark", "Light"];
        }

        return anchor.ActualTheme switch
        {
            ElementTheme.Light => ["Light", "Dark"],
            ElementTheme.Dark => ["Dark", "Light"],
            _ => ["Dark", "Light"],
        };
    }

    private static bool HighContrastEnabled
    {
        get
        {
            try
            {
                _accessibility ??= new Windows.UI.ViewManagement.AccessibilitySettings();
                return _accessibility.HighContrast;
            }
            catch (Exception ex) when (ex is not OutOfMemoryException)
            {
                return false;
            }
        }
    }

    private static IEnumerable<ResourceDictionary> MergedDictionaries(ResourceDictionary resources)
    {
        yield return resources;
        foreach (var merged in resources.MergedDictionaries)
        {
            yield return merged;
        }
    }
}
