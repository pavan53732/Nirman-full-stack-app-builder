using System.Runtime.Versioning;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media.Animation;
using Windows.UI.ViewManagement;

namespace Nirman.App.Helpers;

/// <summary>How long a transition should take, by what it is doing.</summary>
public enum MotionKind
{
    /// <summary>Hover and press feedback.</summary>
    Micro,

    /// <summary>A state or tab change.</summary>
    State,

    /// <summary>A pane, drawer, or overlay opening.</summary>
    Drawer,
}

/// <summary>
/// The studio's functional motion contract: 120/200/320 ms on entry, 65% of
/// that on exit, and nothing at all when the user has reduced motion or high
/// contrast on. Durations are read live, so a setting change takes effect
/// without restarting the app.
/// </summary>
public static class MotionHelper
{
    private static readonly UISettings UiSettings = new();
    private static readonly AccessibilitySettings Accessibility = new();

    static MotionHelper()
    {
        Accessibility.HighContrastChanged += OnHighContrastChanged;

        // AnimationsEnabledChanged is a 19041 event; the host still runs on 17763,
        // where the reduced-motion check still works but just cannot change live.
        if (OperatingSystem.IsWindowsVersionAtLeast(10, 0, 19041))
        {
            SubscribeAnimationChanges();
        }
    }

    /// <summary>Raised when the user turns animations or high contrast on or off.</summary>
    public static event EventHandler? ReducedMotionChanged;

    /// <summary>True when motion must be suppressed.</summary>
    public static bool IsReducedMotion => !UiSettings.AnimationsEnabled || Accessibility.HighContrast;

    /// <summary>Whether animations are currently permitted.</summary>
    public static bool AnimationsEnabled => !IsReducedMotion;

    /// <summary>The entry duration for a kind of transition.</summary>
    /// <param name="kind">What is being animated.</param>
    /// <returns>The duration; <see cref="TimeSpan.Zero"/> when motion is reduced.</returns>
    public static TimeSpan EnterDuration(MotionKind kind) => IsReducedMotion
        ? TimeSpan.Zero
        : kind switch
        {
            MotionKind.Micro => TimeSpan.FromMilliseconds(120),
            MotionKind.State => TimeSpan.FromMilliseconds(200),
            MotionKind.Drawer => TimeSpan.FromMilliseconds(320),
            _ => TimeSpan.FromMilliseconds(200),
        };

    /// <summary>The exit duration: 65% of the entry duration, so closes feel immediate.</summary>
    /// <param name="kind">What is being animated.</param>
    /// <returns>The duration; <see cref="TimeSpan.Zero"/> when motion is reduced.</returns>
    public static TimeSpan ExitDuration(MotionKind kind) =>
        TimeSpan.FromMilliseconds(Math.Round(EnterDuration(kind).TotalMilliseconds * 0.65, MidpointRounding.AwayFromZero));

    /// <summary>The shared ease-out curve for entering content.</summary>
    /// <returns>A new easing function instance.</returns>
    public static EasingFunctionBase CreateEaseOut() =>
        new ExponentialEase { EasingMode = EasingMode.EaseOut, Exponent = 4.5 };

    /// <summary>A page transition that respects reduced motion.</summary>
    /// <returns>The transition to hand to <c>Frame.Navigate</c>.</returns>
    public static NavigationTransitionInfo PageTransition() => IsReducedMotion
        ? new SuppressNavigationTransitionInfo()
        : new EntranceNavigationTransitionInfo();

    /// <summary>
    /// Fades an element in over the entry duration, or shows it instantly when
    /// motion is reduced. Opacity only: the element's hit bounds never move.
    /// </summary>
    /// <param name="element">The element to reveal.</param>
    /// <param name="kind">The transition kind.</param>
    public static void PlayEnter(UIElement element, MotionKind kind)
    {
        ArgumentNullException.ThrowIfNull(element);

        var duration = EnterDuration(kind);
        if (duration == TimeSpan.Zero)
        {
            element.Opacity = 1;
            return;
        }

        var animation = new DoubleAnimation
        {
            From = 0,
            To = 1,
            Duration = new Duration(duration),
            EasingFunction = CreateEaseOut(),
        };
        Storyboard.SetTarget(animation, element);
        Storyboard.SetTargetProperty(animation, "Opacity");

        var storyboard = new Storyboard();
        storyboard.Children.Add(animation);
        storyboard.Begin();
    }

    [SupportedOSPlatform("windows10.0.19041.0")]
    private static void SubscribeAnimationChanges() =>
        UiSettings.AnimationsEnabledChanged += OnAnimationsEnabledChanged;

    [SupportedOSPlatform("windows10.0.19041.0")]
    private static void OnAnimationsEnabledChanged(UISettings sender, object args) => Raise();

    private static void OnHighContrastChanged(AccessibilitySettings sender, object args) => Raise();

    private static void Raise() => ReducedMotionChanged?.Invoke(null, EventArgs.Empty);
}
