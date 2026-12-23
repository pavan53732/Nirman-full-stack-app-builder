using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Nirman.App.Helpers;
using Nirman.App.Views;

namespace Nirman.App.Controls;

/// <summary>
/// One page's own stale or offline state, in the continuity vocabulary the shell
/// banner uses: the canonical token, a sentence-case title, and what the
/// condition means for the values on the page. It is a projection of the
/// window's connection facts and decides nothing.
/// </summary>
public sealed partial class PageStateBand : UserControl
{
    /// <summary>The condition the page states.</summary>
    public static readonly DependencyProperty StateProperty = DependencyProperty.Register(
        nameof(State),
        typeof(PageConnectionState),
        typeof(PageStateBand),
        new PropertyMetadata(PageConnectionState.Connected, OnStateChanged));

    /// <summary>What the band describes, such as "Settings connection".</summary>
    public static readonly DependencyProperty SubjectProperty = DependencyProperty.Register(
        nameof(Subject),
        typeof(string),
        typeof(PageStateBand),
        new PropertyMetadata("Connection", OnStateChanged));

    /// <summary>Creates the band, collapsed.</summary>
    public PageStateBand()
    {
        InitializeComponent();
        ActualThemeChanged += OnActualThemeChanged;
        Render();
    }

    /// <summary>The connection condition this page states.</summary>
    public PageConnectionState State
    {
        get => (PageConnectionState)GetValue(StateProperty);
        set => SetValue(StateProperty, value);
    }

    /// <summary>What the band describes, used in its accessibility name.</summary>
    public string Subject
    {
        get => (string)GetValue(SubjectProperty);
        set => SetValue(SubjectProperty, value);
    }

    private static void OnStateChanged(DependencyObject sender, DependencyPropertyChangedEventArgs args) =>
        ((PageStateBand)sender).Render();

    private void OnActualThemeChanged(FrameworkElement sender, object args) => Render();

    private void Render()
    {
        if (!PageStateCopy.TryDescribe(State, out var token, out var title, out var message))
        {
            Visibility = Visibility.Collapsed;
            AutomationProperties.SetName(this, $"{Subject}: current.");
            return;
        }

        // A withheld stream is an interruption, not a refusal, so it is shown in
        // the warning class; an unreachable supervisor is shown in the same class
        // the continuity banner uses for HOST_OFFLINE.
        var tone = SeverityClass.Warning;
        var (backgroundKey, foregroundKey, borderKey) = SpecialistTone.KeysFor(tone);

        BandTitle.Text = title;
        BandMessage.Text = message;
        BandToken.Text = token;
        BandGlyph.Glyph = SpecialistTone.GlyphFor(tone);

        if (ThemeBrushResolver.TryGetBrush(backgroundKey, this, out var background))
        {
            BandSurface.Background = background;
        }

        if (ThemeBrushResolver.TryGetBrush(borderKey, this, out var border))
        {
            BandSurface.BorderBrush = border;
        }

        if (ThemeBrushResolver.TryGetBrush(foregroundKey, this, out var foreground))
        {
            BandGlyph.Foreground = foreground;
            BandToken.Foreground = foreground;
        }

        var accessibleName = $"{Subject}: {token}. {title}. {message}";
        AutomationProperties.SetName(this, accessibleName);
        AutomationProperties.SetName(BandSurface, accessibleName);
        AutomationProperties.SetLiveSetting(this, AutomationLiveSetting.Polite);
        Visibility = Visibility.Visible;
    }
}
