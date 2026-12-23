namespace Nirman.App.Presentation;

/// <summary>
/// What the user can do with a task in its current state, and how the state is
/// shown. It is derived from the canonical task state; it never decides a
/// transition, and the supervisor remains the lifecycle authority.
/// </summary>
/// <param name="Token">The canonical <c>TaskExecutionState</c> token.</param>
/// <param name="DisplayName">A plain-language name for the state.</param>
/// <param name="Description">What the state means.</param>
/// <param name="Severity">How prominently to show it.</param>
/// <param name="IsActive">Whether the task is doing eligible work.</param>
/// <param name="IsTerminal">Whether no further autonomous transition is expected.</param>
/// <param name="CanPause">Whether <c>task.pause</c> is meaningful.</param>
/// <param name="CanResume">Whether <c>task.resume</c> is meaningful.</param>
/// <param name="CanCancel">Whether <c>task.cancel</c> is meaningful.</param>
/// <param name="NeedsAttention">Whether the state waits on the user or a resource.</param>
public sealed record TaskStatePresentation(
    string Token,
    string DisplayName,
    string Description,
    PresentationSeverity Severity,
    bool IsActive,
    bool IsTerminal,
    bool CanPause,
    bool CanResume,
    bool CanCancel,
    bool NeedsAttention)
{
    /// <summary>
    /// A text label that always accompanies the state, so it is never conveyed
    /// by color alone (build spec §13.1).
    /// </summary>
    public string TextLabel => $"{DisplayName} ({Token})";
}

/// <summary>
/// Projects the canonical task-execution states of build spec §26.14. The set
/// is closed: this type names exactly those tokens and invents none. An
/// unrecognized token is shown as unknown and is never treated as completed.
/// </summary>
public static class TaskStateProjection
{
    /// <summary>The canonical task-execution states, in the order of the §26.14 diagram.</summary>
    public static IReadOnlyList<string> CanonicalStates { get; } =
    [
        "QUEUED",
        "PLANNING",
        "READY",
        "RUNNING",
        "WAITING_APPROVAL",
        "WAITING_RESOURCE",
        "RECOVERING",
        "PAUSED",
        "FAILED_RETRYABLE",
        "CANCEL_REQUESTED",
        "VALIDATING",
        "RECONCILING",
        "COMPLETED",
        "ESCALATED",
    ];

    /// <summary>Whether a token is a canonical task-execution state.</summary>
    /// <param name="token">The token to check.</param>
    /// <returns>True when the token is canonical.</returns>
    public static bool IsCanonical(string? token) =>
        token is not null && CanonicalStates.Contains(token, StringComparer.Ordinal);

    /// <summary>
    /// Projects one state token. Unknown tokens produce an explicit unknown
    /// presentation with no controls enabled and no completion implication.
    /// </summary>
    /// <param name="token">The state token the supervisor reported.</param>
    /// <returns>The presentation record.</returns>
    public static TaskStatePresentation Project(string? token)
    {
        var state = token ?? string.Empty;
        return state switch
        {
            "QUEUED" => new(state, "Queued", "Waiting for a worker and resources.", PresentationSeverity.Information,
                IsActive: false, IsTerminal: false, CanPause: false, CanResume: false, CanCancel: true, NeedsAttention: false),
            "PLANNING" => new(state, "Planning", "Turning the goal into an executable plan.", PresentationSeverity.Information,
                IsActive: true, IsTerminal: false, CanPause: true, CanResume: false, CanCancel: true, NeedsAttention: false),
            "READY" => new(state, "Ready", "Plan accepted and ready to run.", PresentationSeverity.Information,
                IsActive: true, IsTerminal: false, CanPause: true, CanResume: false, CanCancel: true, NeedsAttention: false),
            "RUNNING" => new(state, "Running", "Executing authorized steps; the outcome is not known yet.", PresentationSeverity.Information,
                IsActive: true, IsTerminal: false, CanPause: true, CanResume: false, CanCancel: true, NeedsAttention: false),
            "WAITING_APPROVAL" => new(state, "Waiting for approval", "A policy decision is required before continuing.", PresentationSeverity.Warning,
                IsActive: false, IsTerminal: false, CanPause: false, CanResume: false, CanCancel: true, NeedsAttention: true),
            "WAITING_RESOURCE" => new(state, "Waiting for a resource", "A host, device, or provider resource is not available.", PresentationSeverity.Warning,
                IsActive: false, IsTerminal: false, CanPause: false, CanResume: false, CanCancel: true, NeedsAttention: true),
            "RECOVERING" => new(state, "Recovering", "Restoring work from a durable checkpoint.", PresentationSeverity.Warning,
                IsActive: true, IsTerminal: false, CanPause: false, CanResume: false, CanCancel: true, NeedsAttention: false),
            "PAUSED" => new(state, "Paused", "Paused by the user; the background run is preserved.", PresentationSeverity.Information,
                IsActive: false, IsTerminal: false, CanPause: false, CanResume: true, CanCancel: true, NeedsAttention: false),
            "FAILED_RETRYABLE" => new(state, "Failed, retryable", "A recoverable failure; retry continues from the last checkpoint.", PresentationSeverity.Warning,
                IsActive: false, IsTerminal: false, CanPause: false, CanResume: true, CanCancel: true, NeedsAttention: true),
            "CANCEL_REQUESTED" => new(state, "Cancellation requested", "Cancellation is in flight; teardown completes through propagation.", PresentationSeverity.Warning,
                IsActive: false, IsTerminal: true, CanPause: false, CanResume: false, CanCancel: false, NeedsAttention: false),
            "VALIDATING" => new(state, "Validating", "Running declared checks against the current revision.", PresentationSeverity.Information,
                IsActive: true, IsTerminal: false, CanPause: true, CanResume: false, CanCancel: true, NeedsAttention: false),
            "RECONCILING" => new(state, "Reconciling", "An outcome is unknown and is being reconciled before retry.", PresentationSeverity.Warning,
                IsActive: true, IsTerminal: false, CanPause: false, CanResume: false, CanCancel: true, NeedsAttention: false),
            "COMPLETED" => new(state, "Completed", "The completion authority accepted the result.", PresentationSeverity.Success,
                IsActive: false, IsTerminal: true, CanPause: false, CanResume: false, CanCancel: false, NeedsAttention: false),
            "ESCALATED" => new(state, "Escalated", "A new user action or an explicit retry strategy is required.", PresentationSeverity.Error,
                IsActive: false, IsTerminal: true, CanPause: false, CanResume: false, CanCancel: false, NeedsAttention: true),
            _ => new(
                state,
                state.Length == 0 ? "Unknown state" : $"Unrecognized state ({state})",
                "The supervisor reported a state this build does not know. It is not treated as completed; reconnect for a current projection.",
                PresentationSeverity.Warning,
                IsActive: false,
                IsTerminal: false,
                CanPause: false,
                CanResume: false,
                CanCancel: false,
                NeedsAttention: true),
        };
    }
}
