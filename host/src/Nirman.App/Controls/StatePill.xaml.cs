using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Nirman.App.Controls;

/// <summary>
/// The six truth tones a pill may use. Each one maps to a canonical triad of
/// theme tokens, and each one means exactly what the design system says it
/// means: success is evidence-backed completion, information is active or
/// in-flight work, warning is waiting or stale, error is a stopped or refused
/// outcome, neutral is secondary metadata, and projected is a simulated or
/// predicted result.
/// </summary>
public enum PillTone
{
    /// <summary>Evidence-backed completion (VERIFIED, COMPLETED, INSPECTED).</summary>
    Success,

    /// <summary>Active or in-flight work (RUNNING, OBSERVED, PLANNING, QUEUED).</summary>
    Info,

    /// <summary>Interrupted or stale work (STALE, WAITING_APPROVAL, RECOVERING).</summary>
    Warning,

    /// <summary>A refused or stopped outcome (FAILED, BLOCKED, INVALIDATED).</summary>
    Error,

    /// <summary>Secondary metadata and paused work (PAUSED, CANCEL_REQUESTED).</summary>
    Neutral,

    /// <summary>Simulated or predicted results only (SIMULATED, PREDICTED).</summary>
    Projected,
}

/// <summary>
/// A state token rendered as a tinted pill: a glyph, the canonical token text,
/// a tinted surface, and a 1px border. The pill carries no decision: it displays
/// a token the supervisor already committed, and its accessibility name always
/// states the subject and the token in words so no state depends on color.
/// </summary>
public sealed partial class StatePill : UserControl
{
    /// <summary>The tone of the pill. Defaults to <see cref="PillTone.Neutral"/>.</summary>
    public static readonly DependencyProperty ToneProperty = DependencyProperty.Register(
        nameof(Tone),
        typeof(PillTone),
        typeof(StatePill),
        new PropertyMetadata(PillTone.Neutral, OnToneChanged));

    /// <summary>The canonical token text, such as VERIFIED or RUNNING.</summary>
    public static readonly DependencyProperty TokenProperty = DependencyProperty.Register(
        nameof(Token),
        typeof(string),
        typeof(StatePill),
        new PropertyMetadata(string.Empty, OnTokenChanged));

    /// <summary>The glyph override. When empty, the tone's own glyph is used.</summary>
    public static readonly DependencyProperty GlyphProperty = DependencyProperty.Register(
        nameof(Glyph),
        typeof(string),
        typeof(StatePill),
        new PropertyMetadata(string.Empty, OnGlyphChanged));

    /// <summary>What the token describes, such as "Task status".</summary>
    public static readonly DependencyProperty SubjectProperty = DependencyProperty.Register(
        nameof(Subject),
        typeof(string),
        typeof(StatePill),
        new PropertyMetadata("Status", OnSubjectChanged));

    /// <summary>Creates the pill with the neutral tone.</summary>
    public StatePill()
    {
        InitializeComponent();
        ActualThemeChanged += OnActualThemeChanged;
        ApplyTone();
        ApplyGlyph();
        ApplyToken();
    }

    /// <summary>The tone of the pill.</summary>
    public PillTone Tone
    {
        get => (PillTone)GetValue(ToneProperty);
        set => SetValue(ToneProperty, value);
    }

    /// <summary>The canonical token text.</summary>
    public string Token
    {
        get => (string)GetValue(TokenProperty);
        set => SetValue(TokenProperty, value);
    }

    /// <summary>The glyph override; empty selects the tone's own glyph.</summary>
    public string Glyph
    {
        get => (string)GetValue(GlyphProperty);
        set => SetValue(GlyphProperty, value);
    }

    /// <summary>What the token describes, used in the accessibility name.</summary>
    public string Subject
    {
        get => (string)GetValue(SubjectProperty);
        set => SetValue(SubjectProperty, value);
    }

    /// <summary>The glyph shown for a tone when no override is supplied.</summary>
    /// <param name="tone">The pill tone.</param>
    /// <returns>The Segoe Fluent glyph.</returns>
    public static string GlyphForTone(PillTone tone) => tone switch
    {
        PillTone.Success => "\uE73E",
        PillTone.Info => "\uE946",
        PillTone.Warning => "\uE7BA",
        PillTone.Error => "\uE711",
        PillTone.Projected => "\uE9D9",
        _ => "\uE8C8",
    };

    private static string StyleKeyForTone(PillTone tone) => tone switch
    {
        PillTone.Success => "NirmanPillSuccessStyle",
        PillTone.Info => "NirmanPillInfoStyle",
        PillTone.Warning => "NirmanPillWarningStyle",
        PillTone.Error => "NirmanPillErrorStyle",
        PillTone.Projected => "NirmanPillProjectedStyle",
        _ => "NirmanPillNeutralStyle",
    };

    private static string ForegroundKeyForTone(PillTone tone) => tone switch
    {
        PillTone.Success => "NirmanSuccessFgBrush",
        PillTone.Info => "NirmanInfoFgBrush",
        PillTone.Warning => "NirmanWarningFgBrush",
        PillTone.Error => "NirmanErrorFgBrush",
        PillTone.Projected => "NirmanProjectedFgBrush",
        _ => "NirmanNeutralFgBrush",
    };

    private static void OnToneChanged(DependencyObject sender, DependencyPropertyChangedEventArgs args) =>
        ((StatePill)sender).ApplyTone();

    private static void OnTokenChanged(DependencyObject sender, DependencyPropertyChangedEventArgs args) =>
        ((StatePill)sender).ApplyToken();

    private static void OnGlyphChanged(DependencyObject sender, DependencyPropertyChangedEventArgs args) =>
        ((StatePill)sender).ApplyGlyph();

    private static void OnSubjectChanged(DependencyObject sender, DependencyPropertyChangedEventArgs args) =>
        ((StatePill)sender).ApplyToken();

    private void OnActualThemeChanged(FrameworkElement sender, object args) => ApplyTone();

    private void ApplyTone()
    {
        if (Application.Current is { } application
            && application.Resources.TryGetValue(StyleKeyForTone(Tone), out var style)
            && style is Style contentStyle)
        {
            PillSurface.Style = contentStyle;
        }

        if (Helpers.ThemeBrushResolver.TryGetBrush(ForegroundKeyForTone(Tone), this, out var brush))
        {
            PillLabel.Foreground = brush;
            PillGlyph.Foreground = brush;
        }

        ApplyGlyph();
    }

    private void ApplyGlyph()
    {
        var glyph = string.IsNullOrEmpty(Glyph) ? GlyphForTone(Tone) : Glyph;
        PillGlyph.Text = glyph;
        PillGlyph.Visibility = string.IsNullOrEmpty(glyph) ? Visibility.Collapsed : Visibility.Visible;
    }

    private void ApplyToken()
    {
        PillLabel.Text = Token;
        var label = string.IsNullOrWhiteSpace(Subject) ? Token : $"{Subject}: {Token}";
        AutomationProperties.SetName(PillSurface, label);
        AutomationProperties.SetName(this, label);
    }
}
