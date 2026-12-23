using Microsoft.UI.Xaml.Controls;
using Nirman.App.Controls;
using Nirman.App.Presentation;

namespace Nirman.App.Views;

/// <summary>
/// The design system's severity classes as the views use them: the six fixed
/// truth tones of build spec §5.7.2 and §69.3, including the neutral class that
/// a <see cref="PresentationSeverity"/> cannot express.
/// <para>
/// A presentation severity answers how prominently a record is shown; it has no
/// neutral value, so <c>PAUSED</c> and <c>CANCEL_REQUESTED</c> arrive as
/// information and warning. They are neither: a paused task and a cancellation
/// that is propagating are the user's own decisions in progress, so they are
/// neutral, alongside secondary metadata. This class is the views' one place for
/// that distinction; the presentation layer stays free of display tones.
/// </para>
/// </summary>
public static class SeverityClass
{
    /// <summary>Evidence-backed completion only (VERIFIED, COMPLETED, INSPECTED).</summary>
    public const string Success = SpecialistTone.Success;

    /// <summary>Active or in-flight work, never a completion claim.</summary>
    public const string Information = SpecialistTone.Info;

    /// <summary>Waiting, stale, or repairable work.</summary>
    public const string Warning = SpecialistTone.Warning;

    /// <summary>A refused or stopped outcome.</summary>
    public const string Error = SpecialistTone.Error;

    /// <summary>Secondary metadata, and the two states the user's own decision holds.</summary>
    public const string Neutral = SpecialistTone.Neutral;

    /// <summary>Simulated or predicted results only.</summary>
    public const string Projected = SpecialistTone.Projected;

    /// <summary>
    /// The canonical task states that are neutral rather than information or
    /// warning: a paused task waits on the user, and a requested cancellation is
    /// teardown in propagation, not an interruption to recover from.
    /// </summary>
    public static IReadOnlyList<string> NeutralTaskStates { get; } = ["PAUSED", "CANCEL_REQUESTED"];

    /// <summary>
    /// The severity class for one presentation severity.
    /// </summary>
    /// <param name="severity">The presentation severity of a record.</param>
    /// <returns>One of the six class constants.</returns>
    public static string ForSeverity(PresentationSeverity severity) => severity switch
    {
        PresentationSeverity.Success => Success,
        PresentationSeverity.Warning => Warning,
        PresentationSeverity.Error => Error,
        _ => Information,
    };

    /// <summary>
    /// The severity class for one task state. <c>PAUSED</c> and
    /// <c>CANCEL_REQUESTED</c> are neutral; every other state keeps the class its
    /// presentation severity carries.
    /// </summary>
    /// <param name="state">The projected task state.</param>
    /// <returns>One of the six class constants.</returns>
    public static string ForTaskState(TaskStatePresentation state)
    {
        ArgumentNullException.ThrowIfNull(state);
        return IsNeutralTaskState(state.Token) ? Neutral : ForSeverity(state.Severity);
    }

    /// <summary>
    /// The severity class for one continuity readout.
    /// </summary>
    /// <param name="readout">The continuity readout.</param>
    /// <returns>One of the six class constants.</returns>
    public static string ForContinuity(ContinuityReadout readout)
    {
        ArgumentNullException.ThrowIfNull(readout);
        return ForSeverity(readout.Severity);
    }

    /// <summary>
    /// Whether a canonical task state belongs to the neutral class.
    /// </summary>
    /// <param name="token">The canonical task-execution state token.</param>
    /// <returns>True for <c>PAUSED</c> and <c>CANCEL_REQUESTED</c>.</returns>
    public static bool IsNeutralTaskState(string? token) =>
        token is "PAUSED" or "CANCEL_REQUESTED";

    /// <summary>
    /// The pill tone for one severity class.
    /// </summary>
    /// <param name="severityClass">One of the six class constants.</param>
    /// <returns>The matching pill tone.</returns>
    public static PillTone ToPillTone(string? severityClass) => severityClass switch
    {
        Success => PillTone.Success,
        Information => PillTone.Info,
        Warning => PillTone.Warning,
        Error => PillTone.Error,
        Projected => PillTone.Projected,
        _ => PillTone.Neutral,
    };

    /// <summary>
    /// The info-bar severity for one severity class. An info bar has no neutral
    /// value of its own, so a neutral class uses the informational one and keeps
    /// its neutral tint and token on the pill that names the state.
    /// </summary>
    /// <param name="severityClass">One of the six class constants.</param>
    /// <returns>The info-bar severity to show.</returns>
    public static InfoBarSeverity ToInfoBarSeverity(string? severityClass) => severityClass switch
    {
        Success => InfoBarSeverity.Success,
        Warning => InfoBarSeverity.Warning,
        Error => InfoBarSeverity.Error,
        _ => InfoBarSeverity.Informational,
    };
}
