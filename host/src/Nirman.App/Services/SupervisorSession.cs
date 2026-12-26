using System.Text.Json;
using System.Text.Json.Nodes;
using Nirman.App.Presentation;
using Nirman.Core;
using Nirman.Ipc;

namespace Nirman.App.Services;

/// <summary>
/// A typed failure from the supervisor's error envelope. The message is the
/// supervisor's safe message; it is never a stack trace or raw output.
/// </summary>
public sealed class SupervisorCommandException : Exception
{
    /// <summary>Creates the exception from a typed error envelope.</summary>
    /// <param name="code">The stable error code.</param>
    /// <param name="safeMessage">The safe message.</param>
    /// <param name="retryable">Whether the command may be retried.</param>
    /// <param name="category">The canonical error category.</param>
    /// <param name="authorityDecisionRef">The authority decision that rejected the command.</param>
    /// <param name="sensitiveDataOmitted">Whether sensitive data was omitted from the envelope.</param>
    public SupervisorCommandException(
        UiErrorCode code,
        string safeMessage,
        bool retryable,
        UiErrorCategory category,
        string authorityDecisionRef,
        bool sensitiveDataOmitted)
        : base(safeMessage)
    {
        Code = code;
        Retryable = retryable;
        Category = category;
        AuthorityDecisionRef = authorityDecisionRef;
        SensitiveDataOmitted = sensitiveDataOmitted;
    }

    /// <summary>The stable error code.</summary>
    public UiErrorCode Code { get; }

    /// <summary>Whether the caller may retry the command.</summary>
    public bool Retryable { get; }

    /// <summary>The canonical error category.</summary>
    public UiErrorCategory Category { get; }

    /// <summary>The authority decision that rejected the command.</summary>
    public string AuthorityDecisionRef { get; }

    /// <summary>Whether sensitive data was omitted from the error envelope.</summary>
    public bool SensitiveDataOmitted { get; }
}

/// <summary>
/// Raised when a surface calls a command this build's supervisor does not
/// serve. The supervisor would answer the same typed refusal; refusing locally
/// keeps the control disabled and the pipe quiet. It is a presentation guard,
/// never a policy decision.
/// </summary>
public sealed class SupervisorCommandNotServedException : Exception
{
    /// <summary>Creates the exception for one command kind.</summary>
    /// <param name="commandKind">The canonical command kind.</param>
    /// <param name="reason">The supervisor's safe reason.</param>
    public SupervisorCommandNotServedException(string commandKind, string reason)
        : base(reason)
    {
        CommandKind = commandKind;
        Reason = reason;
    }

    /// <summary>The canonical command kind.</summary>
    public string CommandKind { get; }

    /// <summary>The supervisor's safe reason that the command is unavailable.</summary>
    public string Reason { get; }
}

/// <summary>
/// Raised when a caller reaches a command through an adapter that cannot carry
/// the binding the supervisor's handler requires (the bound action of an
/// approval, or the revision identity of a preview). The command is not sent
/// with a fabricated binding; the caller uses the typed request instead.
/// </summary>
public sealed class SupervisorCommandBindingRequiredException : Exception
{
    /// <summary>Creates the exception for one command kind.</summary>
    /// <param name="commandKind">The canonical command kind.</param>
    /// <param name="guidance">What the caller must supply instead.</param>
    public SupervisorCommandBindingRequiredException(string commandKind, string guidance)
        : base(guidance)
    {
        CommandKind = commandKind;
        Guidance = guidance;
    }

    /// <summary>The canonical command kind.</summary>
    public string CommandKind { get; }

    /// <summary>What the caller must supply instead.</summary>
    public string Guidance { get; }
}

/// <summary>
/// A user-facing description of a supervisor failure. <see cref="Code"/> is the
/// supervisor's typed error code when the supervisor answered, and is absent
/// for a transport failure that produced no typed reply.
/// </summary>
/// <param name="Code">The stable supervisor error code, when one was received.</param>
/// <param name="Message">A safe message that says what the user can do.</param>
/// <param name="Category">The canonical error category, when the supervisor answered.</param>
/// <param name="AuthorityDecisionRef">The authority decision that rejected the command, when one was received.</param>
/// <param name="SensitiveDataOmitted">Whether the supervisor omitted sensitive data from its envelope.</param>
public sealed record SupervisorFailure(
    string? Code,
    string Message,
    UiErrorCategory? Category = null,
    string? AuthorityDecisionRef = null,
    bool SensitiveDataOmitted = false)
{
    /// <summary>The code and message as one line, or the message alone.</summary>
    public string DisplayText => string.IsNullOrEmpty(Code) ? Message : $"{Code}: {Message}";
}

/// <summary>
/// The presentation-side client of the local supervisor (AGENTS.md §8). It
/// transports command envelopes and projects the typed replies into display
/// records; it decides nothing. Task, revision, and error state always come
/// from a supervisor response, never from the page.
/// <para>
/// It exposes one typed method for each of the thirty-five canonical build spec
/// §76.1 command kinds, an availability view of what this build's supervisor
/// serves, and the durable event-subscription loop. A command the supervisor
/// does not serve is refused with
/// <see cref="SupervisorCommandNotServedException"/> before anything is sent, so
/// the interface shows a disabled control instead of an avoidable failure.
/// </para>
/// </summary>
public sealed class SupervisorSession : IAsyncDisposable
{
    private const int ConnectTimeoutMilliseconds = 5000;

    private readonly SupervisorLauncher _launcher;
    private SupervisorConnection? _connection;
    private SupervisorClientIdentity? _identity;
    private string? _openedProjectScope;

    /// <summary>
    /// Creates a session that ensures the supervisor beside <c>Nirman.exe</c> is
    /// running before it connects (ADR-002A).
    /// </summary>
    public SupervisorSession()
        : this(SupervisorLauncher.CreateDefault(AppContext.BaseDirectory))
    {
    }

    /// <summary>Creates a session over a supplied launcher.</summary>
    /// <param name="launcher">The supervisor launcher used before every connect.</param>
    public SupervisorSession(SupervisorLauncher launcher)
    {
        ArgumentNullException.ThrowIfNull(launcher);
        _launcher = launcher;
    }

    /// <summary>Whether a supervisor connection is currently open.</summary>
    public bool IsConnected => _connection?.IsConnected == true;

    /// <summary>The canonical command availability of this build.</summary>
    public static IReadOnlyList<CommandAvailability> CommandAvailability => CommandAvailabilityCatalog.All;

    /// <summary>
    /// Whether this build's supervisor serves a command kind, so a surface can
    /// disable the control rather than send a command certain to be refused.
    /// </summary>
    /// <param name="commandKind">A canonical kind, or one of the four lifecycle UI aliases.</param>
    /// <returns>True only for a registered kind with a handler.</returns>
    public static bool IsServable(string commandKind) => CommandAvailabilityCatalog.IsServable(commandKind);

    /// <summary>
    /// The supervisor's safe reason that a command kind is unavailable, for a
    /// disabled control's description.
    /// </summary>
    /// <param name="commandKind">A canonical kind, or one of the four lifecycle UI aliases.</param>
    /// <returns>The reason, or null when the kind is served or not registered.</returns>
    public static string? UnavailableReason(string commandKind) =>
        CommandAvailabilityCatalog.UnavailableReason(commandKind);

    /// <summary>The availability record of one command kind.</summary>
    /// <param name="commandKind">A canonical kind, or one of the four lifecycle UI aliases.</param>
    /// <returns>The record, or null when the kind is not registered.</returns>
    public static CommandAvailability? AvailabilityOf(string commandKind) =>
        CommandAvailabilityCatalog.Resolve(commandKind);

    // ---- Project ------------------------------------------------------------------

    /// <summary>
    /// Connects to the supervisor pipe and opens the project, returning its
    /// tasks and projection revision (<c>project.open</c>).
    /// </summary>
    /// <param name="projectScope">The project identity the commands are bound to.</param>
    /// <param name="cancellationToken">Cancels the connect and the command.</param>
    /// <returns>The project projection.</returns>
    public async Task<SupervisorProjectSnapshot> ConnectAndOpenAsync(
        string projectScope,
        CancellationToken cancellationToken)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        await ConnectAsync(projectScope, cancellationToken).ConfigureAwait(true);
        return await OpenProjectAsync(projectScope, cancellationToken).ConfigureAwait(true);
    }

    /// <summary>Opens the project on an open connection (<c>project.open</c>).</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The project projection.</returns>
    public async Task<SupervisorProjectSnapshot> OpenProjectAsync(
        string projectScope,
        CancellationToken cancellationToken)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        var response = await SendCommandAsync(
            "project.open",
            projectScope,
            CommandPayloads.OpenProject(),
            cancellationToken).ConfigureAwait(true);
        return SupervisorProjections.ReadProjectSnapshot(response.Envelope);
    }

    /// <summary>
    /// Drops any existing connection, connects again, and replays the project
    /// state after <paramref name="afterSequence"/> (<c>connection.reconnect</c>).
    /// </summary>
    /// <param name="projectScope">The project identity the commands are bound to.</param>
    /// <param name="afterSequence">The last event sequence the caller holds.</param>
    /// <param name="cancellationToken">Cancels the connect and the command.</param>
    /// <returns>The project projection with replayed events.</returns>
    public async Task<SupervisorProjectSnapshot> ReconnectAsync(
        string projectScope,
        ulong afterSequence,
        CancellationToken cancellationToken)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        await DisposeConnectionAsync().ConfigureAwait(true);
        await ConnectAsync(projectScope, cancellationToken).ConfigureAwait(true);
        return await ReconnectCoreAsync(projectScope, afterSequence, cancellationToken).ConfigureAwait(true);
    }

    /// <summary>
    /// Drops any existing connection, connects again, and replays from the
    /// durable cursor stored for the project (<c>connection.reconnect</c>). A
    /// project with no stored cursor starts at the beginning of the stream.
    /// </summary>
    /// <param name="projectScope">The project identity the commands are bound to.</param>
    /// <param name="cancellationToken">Cancels the connect and the command.</param>
    /// <returns>The project projection with replayed events.</returns>
    public async Task<SupervisorProjectSnapshot> ReconnectAsync(
        string projectScope,
        CancellationToken cancellationToken)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        var cursor = new EventCursorTracker(projectScope, new EventCursorFileStore(
            EventCursorFileStore.DefaultPathFor(projectScope)));
        return await ReconnectAsync(projectScope, cursor.Sequence, cancellationToken).ConfigureAwait(true);
    }

    // ---- Task ---------------------------------------------------------------------

    /// <summary>Starts a task for a goal in the project (<c>task.start</c>).</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="goal">The user's goal, from the chat input.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The started task and the revision it produced.</returns>
    public async Task<SupervisorTaskSnapshot> StartTaskAsync(
        string projectScope,
        string goal,
        CancellationToken cancellationToken)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(goal);
        var response = await SendCommandAsync(
            "task.start",
            projectScope,
            CommandPayloads.StartTask(goal),
            cancellationToken).ConfigureAwait(true);
        return SupervisorProjections.ReadTaskSnapshot(response.Envelope);
    }

    /// <summary>Sends a task lifecycle command for one task.</summary>
    /// <param name="commandKind">One of <c>task.pause</c>, <c>task.resume</c>, or <c>task.cancel</c>.</param>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="taskId">The task to change.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The affected task and the revision it produced.</returns>
    public Task<SupervisorTaskSnapshot> SendTaskCommandAsync(
        string commandKind,
        string projectScope,
        string taskId,
        CancellationToken cancellationToken) => commandKind switch
        {
            "task.pause" => PauseTaskAsync(projectScope, taskId, cancellationToken),
            "task.resume" => ResumeTaskAsync(projectScope, taskId, cancellationToken),
            "task.cancel" => CancelTaskAsync(projectScope, taskId, cancellationToken),
            _ => throw new ArgumentException(
                $"'{commandKind}' is not a task lifecycle command kind.", nameof(commandKind)),
        };

    /// <summary>Pauses one task (<c>task.pause</c>).</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="taskId">The task to pause.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The affected task.</returns>
    public Task<SupervisorTaskSnapshot> PauseTaskAsync(
        string projectScope,
        string taskId,
        CancellationToken cancellationToken) =>
        SendTaskLifecycleAsync("task.pause", projectScope, taskId, cancellationToken);

    /// <summary>Resumes one paused task (<c>task.resume</c>).</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="taskId">The task to resume.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The affected task.</returns>
    public Task<SupervisorTaskSnapshot> ResumeTaskAsync(
        string projectScope,
        string taskId,
        CancellationToken cancellationToken) =>
        SendTaskLifecycleAsync("task.resume", projectScope, taskId, cancellationToken);

    /// <summary>Cancels one task (<c>task.cancel</c>).</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="taskId">The task to cancel.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The affected task.</returns>
    public Task<SupervisorTaskSnapshot> CancelTaskAsync(
        string projectScope,
        string taskId,
        CancellationToken cancellationToken) =>
        SendTaskLifecycleAsync("task.cancel", projectScope, taskId, cancellationToken);

    /// <summary>
    /// Adds an instruction to a running task (<c>task.submit_instruction</c>).
    /// This build's supervisor does not serve the command yet.
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="taskId">The task to steer.</param>
    /// <param name="instruction">The instruction, verbatim.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> SubmitInstructionAsync(
        string projectScope,
        string taskId,
        string instruction,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "task.submit_instruction",
            projectScope,
            CommandPayloads.SubmitInstruction(taskId, instruction),
            cancellationToken);

    /// <summary>
    /// Continues a durable conversation (<c>conversation.continue</c>). This
    /// build's supervisor does not serve the command yet.
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="conversationId">The durable conversation identity.</param>
    /// <param name="instruction">The user's next instruction, when there is one.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> ContinueConversationAsync(
        string projectScope,
        string conversationId,
        string? instruction,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "conversation.continue",
            projectScope,
            CommandPayloads.ContinueConversation(conversationId, instruction),
            cancellationToken);

    /// <summary>
    /// Answers one pending decision (<c>decision.resolve</c>). The supervisor's
    /// approval store, not this client, decides whether the answer binds the
    /// action; a stale projection revision or a changed bound action is refused
    /// with a typed conflict.
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="resolution">The typed answer, naming the request, its bound action, and the revision.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> ResolveDecisionAsync(
        string projectScope,
        DecisionResolution resolution,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "decision.resolve",
            projectScope,
            CommandPayloads.ResolveDecision(resolution),
            cancellationToken);

    /// <summary>Runs one worker attempt through the agent loop (<c>agent.loop.run</c>).</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="goal">The goal, when the caller supplies one.</param>
    /// <param name="taskId">The task the attempt is attributed to.</param>
    /// <param name="role">The canonical worker role, when the caller names one.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> RunAgentLoopAsync(
        string projectScope,
        string? goal,
        string? taskId,
        string? role,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "agent.loop.run",
            projectScope,
            CommandPayloads.RunAgentLoop(goal, taskId, role),
            cancellationToken);

    // ---- Preview ------------------------------------------------------------------

    /// <summary>
    /// Starts a revision-bound preview (<c>preview.start</c>) through the
    /// supervisor's preview coordinator. The device authority chooses the
    /// managed emulator; the client never names a device path.
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="request">The typed preview-start request.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> StartPreviewAsync(
        string projectScope,
        PreviewStartRequest request,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "preview.start",
            projectScope,
            CommandPayloads.StartPreview(request),
            cancellationToken);

    /// <summary>Stops one preview (<c>preview.stop</c>) through the preview coordinator.</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="request">The typed preview-stop request.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> StopPreviewAsync(
        string projectScope,
        PreviewStopRequest request,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "preview.stop",
            projectScope,
            CommandPayloads.StopPreview(request),
            cancellationToken);

    /// <summary>
    /// Requests promotion of one preview (<c>preview.promote</c>); the preview
    /// promotion gate decides it against the required-evidence profile, not this
    /// client.
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="request">The typed promotion request.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> PromotePreviewAsync(
        string projectScope,
        PreviewPromotionRequest request,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "preview.promote",
            projectScope,
            CommandPayloads.PromotePreview(request),
            cancellationToken);

    // ---- Validation and delivery ---------------------------------------------------

    /// <summary>
    /// Runs one validation program in the workspace for a task
    /// (<c>validation.run</c>). The program is executed by the supervisor
    /// without a shell; this method only transports the request and projects the
    /// reply.
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="workspaceRoot">The open project's workspace root.</param>
    /// <param name="taskId">The task the validation is attributed to.</param>
    /// <param name="program">The executable to run.</param>
    /// <param name="arguments">The arguments, each passed as one entry.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The validation classification, process outcome, and captured streams.</returns>
    public async Task<SupervisorValidationResult> RunValidationAsync(
        string projectScope,
        string workspaceRoot,
        string taskId,
        string program,
        IReadOnlyList<string> arguments,
        CancellationToken cancellationToken)
    {
        return await RunValidationAsync(
            projectScope,
            workspaceRoot,
            taskId,
            program,
            arguments,
            checkId: null,
            validationPlanId: null,
            cancellationToken).ConfigureAwait(true);
    }

    /// <summary>
    /// Runs validation bound to a declared check and plan (<c>validation.run</c>).
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="workspaceRoot">The open project's workspace root.</param>
    /// <param name="taskId">The task the validation is attributed to.</param>
    /// <param name="program">The executable to run.</param>
    /// <param name="arguments">The arguments, each passed as one entry.</param>
    /// <param name="checkId">The declared check id, when bound.</param>
    /// <param name="validationPlanId">The declared plan id, when bound.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The validation classification, process outcome, and captured streams.</returns>
    public async Task<SupervisorValidationResult> RunValidationAsync(
        string projectScope,
        string workspaceRoot,
        string taskId,
        string program,
        IReadOnlyList<string> arguments,
        string? checkId,
        string? validationPlanId,
        CancellationToken cancellationToken)
    {
        var response = await SendCommandAsync(
            "validation.run",
            projectScope,
            CommandPayloads.RunValidation(
                workspaceRoot,
                taskId,
                program,
                arguments,
                checkId,
                validationPlanId),
            cancellationToken).ConfigureAwait(true);
        return SupervisorProjections.ReadValidationResult(response.Envelope);
    }

    /// <summary>
    /// Runs Gradle tasks for a task and projects the build result
    /// (<c>artifact.build</c>). The supervisor owns the toolchain decision; when
    /// it does not serve the command it answers a typed error, which the caller
    /// displays.
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="workspaceRoot">The open project's workspace root.</param>
    /// <param name="taskId">The task the build is attributed to.</param>
    /// <param name="projectDir">The Android project directory inside the workspace.</param>
    /// <param name="gradleExecutable">The Gradle executable or wrapper to run.</param>
    /// <param name="tasks">The Gradle task names to run.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The build classification, artifacts, and diagnostics.</returns>
    public async Task<SupervisorBuildResult> BuildArtifactAsync(
        string projectScope,
        string workspaceRoot,
        string taskId,
        string projectDir,
        string gradleExecutable,
        IReadOnlyList<string> tasks,
        CancellationToken cancellationToken)
    {
        var response = await SendCommandAsync(
            "artifact.build",
            projectScope,
            CommandPayloads.BuildArtifact(workspaceRoot, taskId, projectDir, gradleExecutable, tasks),
            cancellationToken).ConfigureAwait(true);
        return SupervisorProjections.ReadBuildResult(response.Envelope);
    }

    /// <summary>
    /// Exports one inspected artifact to an approved destination
    /// (<c>artifact.export</c>). The supervisor re-inspects the artifact and
    /// applies its own policy; the request's decision references are never
    /// treated as approvals by this client.
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="request">The typed export request.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> ExportArtifactAsync(
        string projectScope,
        ArtifactExportRequest request,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "artifact.export",
            projectScope,
            CommandPayloads.ExportArtifact(request),
            cancellationToken);

    /// <summary>
    /// Replaces one exact span of one file (<c>workspace.apply_patch</c>). The
    /// supervisor owns the reconciliation and policy decision.
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="workspaceRoot">The open project's workspace root.</param>
    /// <param name="taskId">The task the patch is attributed to.</param>
    /// <param name="path">The file path inside the workspace.</param>
    /// <param name="oldText">The exact text being replaced.</param>
    /// <param name="newText">The replacement text.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> ApplyWorkspacePatchAsync(
        string projectScope,
        string workspaceRoot,
        string taskId,
        string path,
        string oldText,
        string newText,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "workspace.apply_patch",
            projectScope,
            CommandPayloads.ApplyWorkspacePatch(workspaceRoot, taskId, path, oldText, newText),
            cancellationToken);

    // ---- Provider and settings -----------------------------------------------------

    /// <summary>
    /// Tests one provider profile against its endpoint (<c>provider.test</c>)
    /// and runs the six-step connection test the settings page gates Save on.
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="profile">The complete canonical provider profile.</param>
    /// <param name="prompt">The test prompt, when the caller supplies one.</param>
    /// <param name="requestId">The provider request identity, when the caller holds one.</param>
    /// <param name="taskId">The task the test is attributed to.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> TestProviderAsync(
        string projectScope,
        JsonObject profile,
        string? prompt,
        string? requestId,
        string? taskId,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "provider.test",
            projectScope,
            CommandPayloads.TestProvider(profile, prompt, requestId, taskId),
            cancellationToken);

    /// <summary>
    /// Runs one model request against a stored profile
    /// (<c>provider.execute</c>).
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="providerProfileId">The stored profile identity.</param>
    /// <param name="request">The canonical model request object.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> ExecuteProviderAsync(
        string projectScope,
        string providerProfileId,
        JsonObject request,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "provider.execute",
            projectScope,
            CommandPayloads.ExecuteProvider(providerProfileId, request),
            cancellationToken);

    /// <summary>
    /// Saves one provider profile and, when supplied, stores its key in the
    /// credential store (<c>settings.update_provider</c>).
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="profile">The complete canonical provider profile.</param>
    /// <param name="apiKey">The raw key to store, when the user entered one.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> UpdateProviderProfileAsync(
        string projectScope,
        JsonObject profile,
        string? apiKey,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "settings.update_provider",
            projectScope,
            CommandPayloads.UpdateProviderProfile(profile, apiKey),
            cancellationToken);

    // ---- Android construction ------------------------------------------------------

    /// <summary>Creates the Android construction contract (<c>android.construction.create</c>).</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="contract">The canonical construction-contract object.</param>
    /// <param name="taskId">The task the contract is attributed to.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> CreateAndroidConstructionAsync(
        string projectScope,
        JsonObject contract,
        string? taskId,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "android.construction.create",
            projectScope,
            CommandPayloads.CreateAndroidConstruction(contract, taskId),
            cancellationToken);

    /// <summary>Classifies the host and its capabilities (<c>android.toolchain.preflight</c>).</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="environmentId">The environment identity, when the caller holds one.</param>
    /// <param name="taskId">The task the preflight is attributed to.</param>
    /// <param name="provision">Whether the caller asks for provisioning after the preflight.</param>
    /// <param name="windowsAccountSid">The account SID, required only when provisioning is requested.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> PreflightAndroidToolchainAsync(
        string projectScope,
        string? environmentId,
        string? taskId,
        bool provision,
        string? windowsAccountSid,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "android.toolchain.preflight",
            projectScope,
            CommandPayloads.PreflightAndroidToolchain(environmentId, taskId, provision, windowsAccountSid),
            cancellationToken);

    /// <summary>Resolves requirements into a technology plan (<c>android.requirements.evaluate</c>).</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="request">The typed requirement-evaluation request.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> EvaluateAndroidRequirementsAsync(
        string projectScope,
        AndroidRequirementRequest request,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "android.requirements.evaluate",
            projectScope,
            CommandPayloads.EvaluateAndroidRequirements(request),
            cancellationToken);

    /// <summary>
    /// Runs the Android synthesis build (<c>android.synthesis.build</c>) through
    /// the supervisor's Android workflow.
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="taskId">The task the synthesis is attributed to.</param>
    /// <param name="workspaceRoot">The open project's workspace root.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> SynthesizeAndroidBuildAsync(
        string projectScope,
        string taskId,
        string workspaceRoot,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "android.synthesis.build",
            projectScope,
            CommandPayloads.SynthesizeAndroidBuild(taskId, workspaceRoot),
            cancellationToken);

    /// <summary>Creates the managed Android workspace (<c>android.project.scaffold</c>).</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="windowsAccountSid">The Windows account SID that owns the workspace.</param>
    /// <param name="project">The canonical project record object.</param>
    /// <param name="taskId">The task the scaffold is attributed to.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> ScaffoldAndroidProjectAsync(
        string projectScope,
        string windowsAccountSid,
        JsonObject project,
        string? taskId,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "android.project.scaffold",
            projectScope,
            CommandPayloads.ScaffoldAndroidProject(windowsAccountSid, project, taskId),
            cancellationToken);

    // ---- Worker coordination -------------------------------------------------------

    /// <summary>Claims a queued task for one worker (<c>worker.task.claim</c>).</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="taskId">The task to claim.</param>
    /// <param name="workerId">The claiming worker.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> ClaimWorkerTaskAsync(
        string projectScope,
        string taskId,
        string workerId,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "worker.task.claim",
            projectScope,
            CommandPayloads.ClaimWorkerTask(taskId, workerId),
            cancellationToken);

    /// <summary>Submits one worker handoff (<c>worker.handoff.submit</c>) to the task scheduler.</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="submission">The typed handoff, bound to its lease epoch and task revision.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> SubmitWorkerHandoffAsync(
        string projectScope,
        WorkerHandoffSubmission submission,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "worker.handoff.submit",
            projectScope,
            CommandPayloads.SubmitWorkerHandoff(submission),
            cancellationToken);

    /// <summary>Acknowledges one handoff (<c>worker.handoff.acknowledge</c>) at the task scheduler.</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="acknowledgement">The typed acknowledgement.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> AcknowledgeWorkerHandoffAsync(
        string projectScope,
        WorkerHandoffAcknowledgement acknowledgement,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "worker.handoff.acknowledge",
            projectScope,
            CommandPayloads.AcknowledgeWorkerHandoff(acknowledgement),
            cancellationToken);

    /// <summary>Reconciles one worker attempt (<c>worker.reconcile</c>) at the task scheduler.</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="request">The typed reconciliation request.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> ReconcileWorkerAsync(
        string projectScope,
        WorkerReconciliationRequest request,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "worker.reconcile",
            projectScope,
            CommandPayloads.ReconcileWorker(request),
            cancellationToken);

    /// <summary>Runs one stage for a worker assignment (<c>worker.step</c>) on the worker runtime.</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="request">The typed step request.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> StepWorkerAsync(
        string projectScope,
        WorkerStepRequest request,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "worker.step",
            projectScope,
            CommandPayloads.WorkerStep(request),
            cancellationToken);

    /// <summary>Opens a managed terminal session (<c>terminal.open</c>).</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="sessionId">The session identity the caller will address.</param>
    /// <param name="shell">The shell profile: powershell, pwsh, or cmd.</param>
    /// <param name="columns">The initial terminal width.</param>
    /// <param name="rows">The initial terminal height.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> OpenTerminalAsync(
        string projectScope,
        string sessionId,
        string shell,
        uint columns,
        uint rows,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "terminal.open",
            projectScope,
            CommandPayloads.OpenTerminal(sessionId, shell, columns, rows),
            cancellationToken);

    /// <summary>Sends one line of input to a terminal session (<c>terminal.input</c>).</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="sessionId">The open session identity.</param>
    /// <param name="text">The input text, verbatim.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> WriteTerminalAsync(
        string projectScope,
        string sessionId,
        string text,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "terminal.input",
            projectScope,
            CommandPayloads.WriteTerminal(sessionId, text),
            cancellationToken);

    /// <summary>Reads sequenced terminal output after a sequence (<c>terminal.output</c>).</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="sessionId">The session identity.</param>
    /// <param name="afterSequence">The highest sequence the caller has already applied.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> ReadTerminalOutputAsync(
        string projectScope,
        string sessionId,
        ulong afterSequence,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "terminal.output",
            projectScope,
            CommandPayloads.ReadTerminalOutput(sessionId, afterSequence),
            cancellationToken);

    /// <summary>Resizes a terminal session (<c>terminal.resize</c>).</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="sessionId">The open session identity.</param>
    /// <param name="columns">The new width.</param>
    /// <param name="rows">The new height.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> ResizeTerminalAsync(
        string projectScope,
        string sessionId,
        uint columns,
        uint rows,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "terminal.resize",
            projectScope,
            CommandPayloads.ResizeTerminal(sessionId, columns, rows),
            cancellationToken);

    /// <summary>Closes a terminal session and terminates its process tree (<c>terminal.close</c>).</summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="sessionId">The session identity.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>The supervisor's response envelope.</returns>
    public Task<SupervisorCommandResponse> CloseTerminalAsync(
        string projectScope,
        string sessionId,
        CancellationToken cancellationToken) =>
        SendCommandAsync(
            "terminal.close",
            projectScope,
            CommandPayloads.CloseTerminal(sessionId),
            cancellationToken);

    /// <summary>
    /// A compatibility adapter for callers that still address a decision by its
    /// card identity. <c>decision.resolve</c> requires the bound action
    /// fingerprint and the projection revision the card was rendered at, which
    /// this signature cannot carry, so it refuses instead of sending an
    /// unbound answer.
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="requestId">The approval request identity.</param>
    /// <param name="approved">Whether the user approved, when no choice token is given.</param>
    /// <param name="choiceToken">One of the five canonical choices, when the caller names one.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>Never returns; use <see cref="ResolveDecisionAsync(string, DecisionResolution, CancellationToken)"/>.</returns>
    /// <exception cref="SupervisorCommandBindingRequiredException">Always: the binding is not addressable here.</exception>
    public Task<SupervisorCommandResponse> ResolveDecisionAsync(
        string projectScope,
        string requestId,
        bool approved,
        string? choiceToken,
        CancellationToken cancellationToken)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        ArgumentException.ThrowIfNullOrWhiteSpace(requestId);
        throw new SupervisorCommandBindingRequiredException(
            "decision.resolve",
            "Answer the decision with the approval's bound action fingerprint and the projection "
            + "revision the card was rendered at, using the DecisionResolution overload."
            + ConnectionHint());
    }

    /// <summary>
    /// A compatibility adapter for callers that still address a preview by task
    /// and workspace root. <c>preview.start</c> requires the full revision
    /// identity of the build being previewed, so this signature refuses instead
    /// of asking for a preview of "whatever is latest".
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="taskId">The task whose build is previewed.</param>
    /// <param name="workspaceRoot">The open project's workspace root.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>Never returns; use <see cref="StartPreviewAsync(string, PreviewStartRequest, CancellationToken)"/>.</returns>
    /// <exception cref="SupervisorCommandBindingRequiredException">Always: the revision identity is not addressable here.</exception>
    public Task<SupervisorCommandResponse> StartPreviewAsync(
        string projectScope,
        string taskId,
        string? workspaceRoot,
        CancellationToken cancellationToken)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        ArgumentException.ThrowIfNullOrWhiteSpace(taskId);
        throw new SupervisorCommandBindingRequiredException(
            "preview.start",
            "Start the preview with the revision identity it is bound to (preview revision, project "
            + "revision, checkpoint, source and artifact fingerprints), using the PreviewStartRequest overload."
            + ConnectionHint());
    }

    /// <summary>
    /// A compatibility adapter for callers that still address a preview by its
    /// revision identity. <c>preview.stop</c> is keyed by task, so this signature
    /// refuses rather than guessing which task the preview belongs to.
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="previewRevisionId">The preview revision identity.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>Never returns; use <see cref="StopPreviewAsync(string, PreviewStopRequest, CancellationToken)"/>.</returns>
    /// <exception cref="SupervisorCommandBindingRequiredException">Always: the task identity is not addressable here.</exception>
    public Task<SupervisorCommandResponse> StopPreviewAsync(
        string projectScope,
        string previewRevisionId,
        CancellationToken cancellationToken)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        ArgumentException.ThrowIfNullOrWhiteSpace(previewRevisionId);
        throw new SupervisorCommandBindingRequiredException(
            "preview.stop",
            "Stop the preview by the task it belongs to, using the PreviewStopRequest overload."
            + ConnectionHint());
    }

    /// <summary>
    /// A compatibility adapter for callers that still address a promotion by
    /// preview revision. <c>preview.promote</c> requires the task identity and
    /// the required-evidence profile, so this signature refuses instead of
    /// promoting under an empty profile.
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="previewRevisionId">The preview revision identity.</param>
    /// <param name="evidenceId">The evidence the promotion rests on, when the caller holds one.</param>
    /// <param name="cancellationToken">Cancels the command.</param>
    /// <returns>Never returns; use <see cref="PromotePreviewAsync(string, PreviewPromotionRequest, CancellationToken)"/>.</returns>
    /// <exception cref="SupervisorCommandBindingRequiredException">Always: the task and evidence profile are not addressable here.</exception>
    public Task<SupervisorCommandResponse> PromotePreviewAsync(
        string projectScope,
        string previewRevisionId,
        string? evidenceId,
        CancellationToken cancellationToken)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        ArgumentException.ThrowIfNullOrWhiteSpace(previewRevisionId);
        throw new SupervisorCommandBindingRequiredException(
            "preview.promote",
            "Promote the preview by its task and the required-evidence profile the gate must satisfy, "
            + "using the PreviewPromotionRequest overload."
            + ConnectionHint());
    }

    // ---- Event subscription --------------------------------------------------------

    /// <summary>
    /// Creates the event subscription for a project over the open connection,
    /// starting at the durable cursor stored for it.
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <param name="cursorStore">The durable cursor store, or null for the default file.</param>
    /// <returns>The subscription, which the caller polls.</returns>
    public SupervisorEventSubscription SubscribeEvents(string projectScope, IEventCursorStore? cursorStore = null)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        var store = cursorStore ?? new EventCursorFileStore(EventCursorFileStore.DefaultPathFor(projectScope));
        return new SupervisorEventSubscription(
            projectScope,
            (afterSequence, token) => ReplayEventsAsync(projectScope, afterSequence, token),
            token => ReadSnapshotRevisionAsync(projectScope, token),
            store);
    }

    /// <summary>A user-facing description of a supervisor or transport failure.</summary>
    /// <param name="exception">The failure raised while connecting or sending.</param>
    /// <returns>The typed code (when the supervisor answered) and a safe message.</returns>
    public static SupervisorFailure DescribeFailure(Exception exception)
    {
        ArgumentNullException.ThrowIfNull(exception);
        return exception switch
        {
            SupervisorCommandException command => new(
                WireCode(command.Code),
                command.Message,
                command.Category,
                command.AuthorityDecisionRef,
                command.SensitiveDataOmitted),
            SupervisorCommandNotServedException notServed => new(
                "UNAVAILABLE",
                notServed.Reason,
                UiErrorCategory.Unavailable),
            SupervisorCommandBindingRequiredException binding => new(
                "INVALID_PAYLOAD",
                binding.Guidance,
                UiErrorCategory.Validation),
            SupervisorHandshakeException handshake => new(
                handshake.WireCode,
                handshake.Message,
                HandshakeCategory(handshake.Code)),
            SupervisorLaunchException launch => new(
                null,
                launch.Message),
            SupervisorDiscoveryException discovery => new(
                null,
                discovery.Message),
            TimeoutException => new(
                null,
                "The local supervisor did not answer. Select Retry to try again."),
            IOException => new(
                null,
                "The supervisor connection was lost. If the supervisor restarted, select Retry to reconnect."),
            UnauthorizedAccessException => new(
                null,
                "This Windows account is not allowed to open the supervisor pipe."),
            InvalidOperationException => new(
                null,
                "The supervisor connection is not open. Select Retry."),
            _ => new(
                null,
                "The local supervisor is unavailable. Select Retry to try again."),
        };
    }

    /// <summary>Closes the current connection, if any, before another attempt.</summary>
    /// <returns>A task that completes when the connection is closed.</returns>
    public async Task DisconnectAsync()
    {
        await DisposeConnectionAsync().ConfigureAwait(true);
    }

    /// <inheritdoc />
    public async ValueTask DisposeAsync()
    {
        await DisposeConnectionAsync().ConfigureAwait(false);
    }

    /// <summary>
    /// A sentence about the connection, appended to a refusal so the caller knows
    /// whether reconnecting would change anything.
    /// </summary>
    /// <returns>The sentence, or an empty string when the connection is open.</returns>
    private string ConnectionHint() =>
        IsConnected ? string.Empty : " The supervisor connection is closed, so reconnect first.";

    /// <summary>The wire name of an error code, as the supervisor sends it.</summary>
    private static string WireCode(UiErrorCode code) =>
        JsonSerializer.Serialize(code, IpcJson.Options).Trim('"');

    /// <summary>The canonical error category of a handshake refusal.</summary>
    private static UiErrorCategory HandshakeCategory(SupervisorHandshakeRefusalCode code) =>
        code switch
        {
            SupervisorHandshakeRefusalCode.InstallationIdentityMismatch
                or SupervisorHandshakeRefusalCode.AuthenticationFailed => UiErrorCategory.Authentication,
            SupervisorHandshakeRefusalCode.ProjectScopeRejected => UiErrorCategory.Scope,
            _ => UiErrorCategory.Validation,
        };

    private async Task<SupervisorTaskSnapshot> SendTaskLifecycleAsync(
        string commandKind,
        string projectScope,
        string taskId,
        CancellationToken cancellationToken)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(taskId);
        var response = await SendCommandAsync(
            commandKind,
            projectScope,
            CommandPayloads.TaskLifecycle(taskId),
            cancellationToken).ConfigureAwait(true);
        return SupervisorProjections.ReadTaskSnapshot(response.Envelope);
    }

    private async Task<SupervisorProjectSnapshot> ReconnectCoreAsync(
        string projectScope,
        ulong afterSequence,
        CancellationToken cancellationToken)
    {
        var response = await SendCommandAsync(
            "connection.reconnect",
            projectScope,
            CommandPayloads.Reconnect(afterSequence),
            cancellationToken).ConfigureAwait(true);
        return SupervisorProjections.ReadProjectSnapshot(response.Envelope);
    }

    private async Task<ReplayReadResult> ReplayEventsAsync(
        string projectScope,
        ulong afterSequence,
        CancellationToken cancellationToken)
    {
        var response = await SendCommandAsync(
            "connection.reconnect",
            projectScope,
            CommandPayloads.Reconnect(afterSequence),
            cancellationToken).ConfigureAwait(false);
        return EventStreamProjection.ReadReplay(
            SupervisorCommandResponse.ResultOf(response.Envelope),
            SupervisorCommandResponse.RevisionOf(response.Envelope));
    }

    private async Task<ulong?> ReadSnapshotRevisionAsync(string projectScope, CancellationToken cancellationToken)
    {
        try
        {
            var snapshot = await OpenProjectAsync(projectScope, cancellationToken).ConfigureAwait(false);
            return snapshot.ProjectionRevision;
        }
        catch (SupervisorCommandException)
        {
            return null;
        }
    }

    /// <summary>
    /// Ensures the supervisor is running, connects to its pipe, and completes
    /// the <c>SupervisorConnection</c> handshake for a project (TA §57.3).
    /// </summary>
    /// <param name="projectScope">The project the connection is bound to.</param>
    /// <param name="cancellationToken">Cancels the start, connect, and handshake.</param>
    private async Task ConnectAsync(string projectScope, CancellationToken cancellationToken)
    {
        // ADR-002A: starting Nirman ensures the compatible supervisor is
        // running. The launcher starts it only when the discovery record is
        // absent, and a connect that times out against an existing record is
        // recovered once by starting the supervisor beside Nirman.exe and
        // waiting for the record to be rewritten.
        var connection = await SupervisorConnection
            .ConnectWithRecoveryAsync(
                _launcher,
                SupervisorConnection.DefaultDiscoveryRecordPath,
                ConnectTimeoutMilliseconds,
                cancellationToken)
            .ConfigureAwait(true);
        SupervisorClientIdentity identity;
        try
        {
            // The identity is resolved from the record the connection was made
            // through, and the handshake and every later envelope reuse it.
            identity = await SupervisorClientIdentity
                .ResolveAsync(SupervisorConnection.DefaultDiscoveryRecordPath, cancellationToken)
                .ConfigureAwait(true);
            // The handshake binds the connection's installation, user, and
            // project before any command; a refusal is a typed answer, not a
            // transport failure, and nothing is sent on the connection after it.
            var welcome = await connection
                .SendHandshakeAsync(identity.CreateHandshake(projectScope), cancellationToken)
                .ConfigureAwait(true);
            if (!string.Equals(welcome.InstallationIdentity, identity.InstallationId, StringComparison.Ordinal)
                || !string.Equals(welcome.AuthenticatedUserScope, identity.UserScope, StringComparison.Ordinal)
                || !string.Equals(welcome.ProjectScope, projectScope, StringComparison.Ordinal))
            {
                throw new InvalidDataException(
                    "The supervisor welcome does not match the identity the handshake presented.");
            }
        }
        catch
        {
            await connection.DisposeAsync().ConfigureAwait(true);
            throw;
        }

        _connection = connection;
        _identity = identity;
        _openedProjectScope = null;
    }

    private async Task DisposeConnectionAsync()
    {
        var connection = _connection;
        _connection = null;
        _identity = null;
        _openedProjectScope = null;
        if (connection is not null)
        {
            await connection.DisposeAsync().ConfigureAwait(true);
        }
    }

    /// <summary>
    /// Sends one canonical command under the connection identity, establishing
    /// the project first when this connection has not opened it yet.
    /// </summary>
    /// <remarks>
    /// TA §57.3: a handshake-bound connection may only address a project the
    /// supervisor is entitled to serve, and <c>project.open</c> is the command
    /// that establishes a never-seen project. Sending it lazily here keeps the
    /// rule true for every later command, not only for the first one.
    /// </remarks>
    /// <param name="commandKind">A canonical command kind.</param>
    /// <param name="projectScope">The project the command is bound to.</param>
    /// <param name="payload">The command payload.</param>
    /// <param name="cancellationToken">Cancels the round trip.</param>
    /// <param name="idempotencyKey">The retry key, or one minted for this attempt.</param>
    /// <returns>The supervisor's success envelope.</returns>
    private async Task<SupervisorCommandResponse> SendCommandAsync(
        string commandKind,
        string projectScope,
        JsonObject payload,
        CancellationToken cancellationToken,
        string? idempotencyKey = null)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        ArgumentNullException.ThrowIfNull(payload);
        var availability = CommandAvailabilityCatalog.Resolve(commandKind)
            ?? throw new ArgumentException(
                $"'{commandKind}' is not a registered command kind.", nameof(commandKind));
        if (!availability.IsServable)
        {
            throw new SupervisorCommandNotServedException(
                availability.CommandKind,
                availability.Reason ?? "This build does not serve the command.");
        }

        var connection = _connection
            ?? throw new InvalidOperationException("The supervisor connection is not open.");
        var identity = _identity
            ?? throw new InvalidOperationException("The supervisor handshake has not completed.");
        if (!string.Equals(commandKind, "project.open", StringComparison.Ordinal)
            && !string.Equals(_openedProjectScope, projectScope, StringComparison.Ordinal))
        {
            var open = SupervisorCommandEnvelopes.Create(
                identity,
                "project.open",
                projectScope,
                JsonSerializer.SerializeToElement(CommandPayloads.OpenProject()));
            await SendOnConnectionAsync(connection, open.Envelope, cancellationToken).ConfigureAwait(true);
            _openedProjectScope = projectScope;
        }

        var draft = SupervisorCommandEnvelopes.Create(
            identity,
            commandKind,
            projectScope,
            JsonSerializer.SerializeToElement(payload),
            idempotencyKey ?? SupervisorCommandEnvelopes.NewIdempotencyKey(availability.CommandKind));
        var response = await SendOnConnectionAsync(connection, draft.Envelope, cancellationToken).ConfigureAwait(true);
        if (string.Equals(commandKind, "project.open", StringComparison.Ordinal))
        {
            _openedProjectScope = projectScope;
        }

        return response;
    }

    /// <summary>Sends one envelope and maps its typed reply.</summary>
    /// <param name="connection">The open, handshaken connection.</param>
    /// <param name="envelope">The envelope to send.</param>
    /// <param name="cancellationToken">Cancels the round trip.</param>
    /// <returns>The successful response.</returns>
    private async Task<SupervisorCommandResponse> SendOnConnectionAsync(
        SupervisorConnection connection,
        UiCommandEnvelope envelope,
        CancellationToken cancellationToken)
    {
        SupervisorResponse response;
        try
        {
            response = await connection.SendAsync(envelope, cancellationToken).ConfigureAwait(true);
        }
        catch (IOException)
        {
            // The pipe dropped mid-command. Report the connection as closed so
            // the surface offers Reconnect instead of retrying a dead pipe.
            await DisposeConnectionAsync().ConfigureAwait(true);
            throw;
        }

        return response switch
        {
            SupervisorResponse.Success success => new SupervisorCommandResponse(success.Envelope),
            SupervisorResponse.Failure failure => throw new SupervisorCommandException(
                failure.Envelope.Code,
                failure.Envelope.SafeMessage,
                failure.Envelope.Retryable,
                failure.Envelope.Category,
                failure.Envelope.AuthorityDecisionRef,
                failure.Envelope.SensitiveDataOmitted),
            _ => throw new InvalidDataException("The supervisor returned an unrecognized response."),
        };
    }
}
