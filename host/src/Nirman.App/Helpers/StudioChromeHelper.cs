using Microsoft.UI;
using Microsoft.UI.Composition.SystemBackdrops;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;
using Windows.UI;
using Windows.UI.ViewManagement;

namespace Nirman.App.Helpers;

/// <summary>
/// Owns the studio window chrome: theme application, the Mica Alt system
/// backdrop, the custom title bar, and physical-pixel window sizing.
///
/// Every OS surface this touches is guarded, because Nirman runs from Windows 10
/// 17763 upward: Mica is only requested when <see cref="MicaController.IsSupported"/>
/// says it exists, the title bar is only customized when
/// <see cref="AppWindowTitleBar.IsCustomizationSupported"/> says the OS allows it,
/// and high contrast hands the caption buttons back to Windows instead of
/// tinting them. The helper holds no product state and decides nothing: it
/// applies the presentation the caller already chose.
/// </summary>
public sealed class StudioChromeHelper : IDisposable
{
    /// <summary>The minimum studio window width in device-independent pixels.</summary>
    public const int MinimumWidthDip = 960;

    /// <summary>The minimum studio window height in device-independent pixels.</summary>
    public const int MinimumHeightDip = 600;

    private readonly Window _window;
    private readonly FrameworkElement _root;
    private readonly UIElement _dragRegion;
    private readonly UISettings _uiSettings = new();
    private readonly AccessibilitySettings _accessibility = new();
    private bool _disposed;

    /// <summary>
    /// Creates the helper for one window.
    /// </summary>
    /// <param name="window">The window whose chrome is managed.</param>
    /// <param name="root">The window's root element; its theme drives the chrome.</param>
    /// <param name="dragRegion">The element used as the title bar drag region.</param>
    public StudioChromeHelper(Window window, FrameworkElement root, UIElement dragRegion)
    {
        ArgumentNullException.ThrowIfNull(window);
        ArgumentNullException.ThrowIfNull(root);
        ArgumentNullException.ThrowIfNull(dragRegion);

        _window = window;
        _root = root;
        _dragRegion = dragRegion;

        _root.ActualThemeChanged += OnActualThemeChanged;
        _accessibility.HighContrastChanged += OnHighContrastChanged;
        _uiSettings.ColorValuesChanged += OnColorValuesChanged;
    }

    /// <summary>Whether this OS build can show the Mica material.</summary>
    public static bool IsMicaSupported => MicaController.IsSupported();

    /// <summary>Whether this OS build lets the app draw its own title bar.</summary>
    public static bool IsTitleBarCustomizationSupported => AppWindowTitleBar.IsCustomizationSupported();

    /// <summary>Whether the user currently permits animation.</summary>
    public bool AnimationsAllowed => _uiSettings.AnimationsEnabled && !_accessibility.HighContrast;

    /// <summary>Whether high contrast is on, which hands chrome colors to Windows.</summary>
    public bool IsHighContrast => _accessibility.HighContrast;

    /// <summary>
    /// Applies the theme preference (SYSTEM, LIGHT, or DARK) to the root element,
    /// requests Mica Alt when supported, and synchronizes the title bar.
    /// High contrast always wins over the preference.
    /// </summary>
    /// <param name="preferenceTheme">The stored theme preference token.</param>
    public void ApplyThemeAndChrome(string? preferenceTheme)
    {
        if (_disposed)
        {
            return;
        }

        _root.RequestedTheme = _accessibility.HighContrast
            ? ElementTheme.Default
            : preferenceTheme switch
            {
                "LIGHT" => ElementTheme.Light,
                "DARK" => ElementTheme.Dark,
                _ => ElementTheme.Default,
            };

        if (MicaController.IsSupported())
        {
            _window.SystemBackdrop ??= new MicaBackdrop { Kind = MicaKind.BaseAlt };
        }

        RefreshTitleBar();
    }

    /// <summary>
    /// Sizes the window in physical pixels from a DIP target, clamped to the
    /// display work area, and sets the presenter's minimum size in the same
    /// physical units. Call it after the window is activated so the XAML root has
    /// a rasterization scale.
    /// </summary>
    /// <param name="targetDipWidth">The desired width in DIPs.</param>
    /// <param name="targetDipHeight">The desired height in DIPs.</param>
    public void ApplyInitialDpiSafeSize(int targetDipWidth = 1440, int targetDipHeight = 900)
    {
        if (_disposed)
        {
            return;
        }

        var scale = _root.XamlRoot?.RasterizationScale ?? 1.0;
        var display = DisplayArea.GetFromWindowId(_window.AppWindow.Id, DisplayAreaFallback.Primary);
        var work = display.WorkArea;

        var width = Math.Min((int)Math.Round(targetDipWidth * scale), work.Width);
        var height = Math.Min((int)Math.Round(targetDipHeight * scale), work.Height);
        _window.AppWindow.Resize(new SizeInt32(width, height));

        if (_window.AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.PreferredMinimumWidth = Math.Min((int)Math.Round(MinimumWidthDip * scale), work.Width);
            presenter.PreferredMinimumHeight = Math.Min((int)Math.Round(MinimumHeightDip * scale), work.Height);
        }
    }

    /// <summary>
    /// Re-applies the title bar for the current theme. Safe to call at any time.
    /// </summary>
    public void RefreshTitleBar()
    {
        if (_disposed || !AppWindowTitleBar.IsCustomizationSupported())
        {
            return;
        }

        _window.ExtendsContentIntoTitleBar = true;
        _window.SetTitleBar(_dragRegion);

        var bar = _window.AppWindow.TitleBar;
        bar.PreferredHeightOption = TitleBarHeightOption.Tall;
        bar.ButtonBackgroundColor = Colors.Transparent;
        bar.ButtonInactiveBackgroundColor = Colors.Transparent;

        if (_accessibility.HighContrast)
        {
            bar.ButtonForegroundColor = null;
            bar.ButtonInactiveForegroundColor = null;
            bar.ButtonHoverBackgroundColor = null;
            bar.ButtonPressedBackgroundColor = null;
            return;
        }

        var isDark = _root.ActualTheme == ElementTheme.Dark;
        bar.ButtonForegroundColor = isDark
            ? Color.FromArgb(0xFF, 0xF1, 0xF5, 0xF9)
            : Color.FromArgb(0xFF, 0x0F, 0x17, 0x2A);
        bar.ButtonInactiveForegroundColor = isDark
            ? Color.FromArgb(0xFF, 0x94, 0xA3, 0xB8)
            : Color.FromArgb(0xFF, 0x52, 0x5B, 0x6B);
        bar.ButtonHoverBackgroundColor = isDark
            ? Color.FromArgb(0x1A, 0xFF, 0xFF, 0xFF)
            : Color.FromArgb(0x12, 0x0F, 0x17, 0x2A);
        bar.ButtonPressedBackgroundColor = isDark
            ? Color.FromArgb(0x29, 0xFF, 0xFF, 0xFF)
            : Color.FromArgb(0x1F, 0x0F, 0x17, 0x2A);
    }

    /// <summary>Releases the OS setting listeners. Idempotent.</summary>
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        _disposed = true;
        _root.ActualThemeChanged -= OnActualThemeChanged;
        _accessibility.HighContrastChanged -= OnHighContrastChanged;
        _uiSettings.ColorValuesChanged -= OnColorValuesChanged;
        GC.SuppressFinalize(this);
    }

    private void OnActualThemeChanged(FrameworkElement sender, object args) => RefreshTitleBar();

    private void OnHighContrastChanged(AccessibilitySettings sender, object args) =>
        EnqueueChromeRefresh();

    private void OnColorValuesChanged(UISettings sender, object args) => EnqueueChromeRefresh();

    private void EnqueueChromeRefresh()
    {
        if (_disposed)
        {
            return;
        }

        _window.DispatcherQueue.TryEnqueue(DispatcherQueuePriority.Normal, RefreshTitleBar);
    }
}
