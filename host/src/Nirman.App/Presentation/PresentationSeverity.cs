namespace Nirman.App.Presentation;

/// <summary>
/// How prominently a presentation record is shown. This is a display choice
/// only: it never corresponds to an authority decision, and every severity is
/// always accompanied by a text label so no state is conveyed by color alone
/// (build spec §13.1).
/// </summary>
public enum PresentationSeverity
{
    /// <summary>Neutral information.</summary>
    Information,

    /// <summary>A healthy or completed condition.</summary>
    Success,

    /// <summary>Work is interrupted or waiting, but not stopped.</summary>
    Warning,

    /// <summary>Work stopped safely or a command failed.</summary>
    Error,
}
