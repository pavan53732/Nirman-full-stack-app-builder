using System.Text.Json.Nodes;
using System.Text.Json;

namespace Nirman.App.Presentation;

/// <summary>
/// The typed payload of every canonical command kind (build spec §76.1). Each
/// builder writes exactly the fields the supervisor's handler reads, so a
/// surface cannot send a payload the command does not accept and the wire shape
/// is testable without a supervisor.
/// <para>
/// A payload is a request, not a decision: it names what the caller asks for and
/// never asserts an outcome, a revision, or an approval.
/// </para>
/// </summary>
public static class CommandPayloads
{
    /// <summary><c>project.open</c>: opens the project named by the envelope scope.</summary>
    /// <returns>The empty payload.</returns>
    public static JsonObject OpenProject() => new();

    /// <summary><c>connection.reconnect</c>: replays after the cursor the caller holds.</summary>
    /// <param name="afterSequence">The highest contiguous sequence already applied.</param>
    /// <returns>The payload.</returns>
    public static JsonObject Reconnect(ulong afterSequence) =>
        new() { ["afterSequence"] = afterSequence };

    /// <summary><c>task.start</c>: starts a task for a goal.</summary>
    /// <param name="goal">The user's goal, verbatim.</param>
    /// <param name="taskId">The task identity, when the caller already holds one.</param>
    /// <returns>The payload.</returns>
    public static JsonObject StartTask(string goal, string? taskId = null)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(goal);
        var payload = new JsonObject { ["goal"] = goal };
        AddIfPresent(payload, "taskId", taskId);
        return payload;
    }

    /// <summary><c>task.pause</c>, <c>task.resume</c>, or <c>task.cancel</c> for one task.</summary>
    /// <param name="taskId">The task to change.</param>
    /// <returns>The payload.</returns>
    public static JsonObject TaskLifecycle(string taskId)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(taskId);
        return new JsonObject { ["taskId"] = taskId };
    }

    /// <summary><c>task.submit_instruction</c>: adds an instruction to a running task.</summary>
    /// <param name="taskId">The task to steer.</param>
    /// <param name="instruction">The instruction, verbatim.</param>
    /// <returns>The payload.</returns>
    public static JsonObject SubmitInstruction(string taskId, string instruction)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(taskId);
        ArgumentException.ThrowIfNullOrWhiteSpace(instruction);
        return new JsonObject { ["taskId"] = taskId, ["instruction"] = instruction };
    }

    /// <summary><c>conversation.continue</c>: continues a durable conversation.</summary>
    /// <param name="conversationId">The durable conversation identity.</param>
    /// <param name="instruction">The user's next instruction, when there is one.</param>
    /// <returns>The payload.</returns>
    public static JsonObject ContinueConversation(string conversationId, string? instruction = null)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(conversationId);
        var payload = new JsonObject { ["conversationId"] = conversationId };
        AddIfPresent(payload, "instruction", instruction);
        return payload;
    }

    /// <summary><c>workspace.apply_patch</c>: replaces one exact span of one file.</summary>
    /// <param name="workspaceRoot">The open project's workspace root.</param>
    /// <param name="taskId">The task the patch is attributed to.</param>
    /// <param name="path">The file path inside the workspace.</param>
    /// <param name="oldText">The exact text being replaced.</param>
    /// <param name="newText">The replacement text.</param>
    /// <returns>The payload.</returns>
    public static JsonObject ApplyWorkspacePatch(
        string workspaceRoot,
        string taskId,
        string path,
        string oldText,
        string newText)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(workspaceRoot);
        ArgumentException.ThrowIfNullOrWhiteSpace(taskId);
        ArgumentException.ThrowIfNullOrWhiteSpace(path);
        ArgumentNullException.ThrowIfNull(oldText);
        ArgumentNullException.ThrowIfNull(newText);
        return new JsonObject
        {
            ["workspaceRoot"] = workspaceRoot,
            ["taskId"] = taskId,
            ["path"] = path,
            ["oldText"] = oldText,
            ["newText"] = newText,
        };
    }

    /// <summary><c>validation.run</c>: runs one validation program without a shell.</summary>
    /// <param name="workspaceRoot">The open project's workspace root.</param>
    /// <param name="taskId">The task the validation is attributed to.</param>
    /// <param name="program">The executable to run.</param>
    /// <param name="arguments">The arguments, each passed as one entry.</param>
    /// <param name="checkId">The declared check this run validates, when bound.</param>
    /// <param name="validationPlanId">The declared plan the check belongs to, when bound.</param>
    /// <returns>The payload.</returns>
    public static JsonObject RunValidation(
        string workspaceRoot,
        string taskId,
        string program,
        IReadOnlyList<string> arguments,
        string? checkId = null,
        string? validationPlanId = null)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(workspaceRoot);
        ArgumentException.ThrowIfNullOrWhiteSpace(taskId);
        ArgumentException.ThrowIfNullOrWhiteSpace(program);
        ArgumentNullException.ThrowIfNull(arguments);
        var args = new JsonArray();
        foreach (var argument in arguments)
        {
            ArgumentNullException.ThrowIfNull(argument);
            args.Add(argument);
        }

        var payload = new JsonObject
        {
            ["workspaceRoot"] = workspaceRoot,
            ["taskId"] = taskId,
            ["program"] = program,
            ["args"] = args,
        };
        if (!string.IsNullOrWhiteSpace(checkId))
        {
            payload["checkId"] = checkId;
        }

        if (!string.IsNullOrWhiteSpace(validationPlanId))
        {
            payload["validationPlanId"] = validationPlanId;
        }

        return payload;
    }

    /// <summary><c>artifact.build</c>: runs Gradle tasks for a task.</summary>
    /// <param name="workspaceRoot">The open project's workspace root.</param>
    /// <param name="taskId">The task the build is attributed to.</param>
    /// <param name="projectDir">The Android project directory inside the workspace.</param>
    /// <param name="gradleExecutable">The Gradle executable or wrapper.</param>
    /// <param name="tasks">The Gradle task names to run.</param>
    /// <returns>The payload.</returns>
    public static JsonObject BuildArtifact(
        string workspaceRoot,
        string taskId,
        string projectDir,
        string gradleExecutable,
        IReadOnlyList<string> tasks)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(workspaceRoot);
        ArgumentException.ThrowIfNullOrWhiteSpace(taskId);
        ArgumentException.ThrowIfNullOrWhiteSpace(projectDir);
        ArgumentException.ThrowIfNullOrWhiteSpace(gradleExecutable);
        ArgumentNullException.ThrowIfNull(tasks);
        var names = new JsonArray();
        foreach (var task in tasks)
        {
            ArgumentException.ThrowIfNullOrWhiteSpace(task);
            names.Add(task);
        }

        return new JsonObject
        {
            ["workspaceRoot"] = workspaceRoot,
            ["taskId"] = taskId,
            ["projectDir"] = projectDir,
            ["gradleExecutable"] = gradleExecutable,
            ["tasks"] = names,
        };
    }

    /// <summary>
    /// <c>artifact.export</c>: exports one inspected artifact to an approved
    /// destination. The inspection record travels as the canonical
    /// <c>AndroidArtifactInspectionRecord</c> the caller claims the inspection
    /// authority produced; the supervisor re-inspects and never admits it.
    /// </summary>
    /// <param name="request">The typed export request.</param>
    /// <returns>The payload.</returns>
    public static JsonObject ExportArtifact(ArtifactExportRequest request)
    {
        ArgumentNullException.ThrowIfNull(request);
        var payload = new JsonObject
        {
            ["exportId"] = request.ExportId,
            ["artifactId"] = request.ArtifactId,
            ["artifactKind"] = request.ArtifactKind,
            ["packagingProfile"] = request.PackagingProfile.DeepClone(),
            ["sourcePath"] = request.SourcePath,
            ["destinationPath"] = request.DestinationPath,
            ["destinationKind"] = request.DestinationKind,
            ["sourceArtifactHash"] = request.SourceArtifactHash,
            ["sourceRevision"] = request.SourceRevision,
            ["checkpointId"] = request.CheckpointId,
            ["policyDecisionId"] = request.PolicyDecisionId,
            ["signingIdentityBindingId"] = request.SigningIdentityBindingId,
            ["validationDecisionId"] = request.ValidationDecisionId,
            ["promotionDecisionId"] = request.PromotionDecisionId,
        };
        AddIfPresent(payload, "riskClass", request.RiskClass);
        if (request.Inspection is { } inspection)
        {
            payload["inspection"] = inspection.DeepClone();
        }

        return payload;
    }

    /// <summary><c>provider.test</c>: tests one profile against its endpoint.</summary>
    /// <param name="profile">The complete canonical provider profile.</param>
    /// <param name="prompt">The test prompt, when the caller supplies one.</param>
    /// <param name="requestId">The provider request identity, when the caller holds one.</param>
    /// <param name="taskId">The task the test is attributed to.</param>
    /// <returns>The payload.</returns>
    public static JsonObject TestProvider(
        JsonObject profile,
        string? prompt = null,
        string? requestId = null,
        string? taskId = null)
    {
        ArgumentNullException.ThrowIfNull(profile);
        var payload = new JsonObject { ["profile"] = profile.DeepClone() };
        AddIfPresent(payload, "prompt", prompt);
        AddIfPresent(payload, "requestId", requestId);
        AddIfPresent(payload, "taskId", taskId);
        return payload;
    }

    /// <summary><c>provider.execute</c>: runs one model request against a stored profile.</summary>
    /// <param name="providerProfileId">The stored profile identity.</param>
    /// <param name="request">The canonical <c>ModelRequest</c> object.</param>
    /// <returns>The payload.</returns>
    public static JsonObject ExecuteProvider(string providerProfileId, JsonObject request)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(providerProfileId);
        ArgumentNullException.ThrowIfNull(request);
        return new JsonObject
        {
            ["providerProfileId"] = providerProfileId,
            ["request"] = request.DeepClone(),
        };
    }

    /// <summary>
    /// <c>settings.update_provider</c>: saves one profile and, when supplied,
    /// stores its raw key in the credential store. The key travels only in this
    /// payload field; it never appears in the profile.
    /// </summary>
    /// <param name="profile">The complete canonical provider profile.</param>
    /// <param name="apiKey">The raw key to store, when the user entered one.</param>
    /// <returns>The payload.</returns>
    public static JsonObject UpdateProviderProfile(JsonObject profile, string? apiKey = null)
    {
        ArgumentNullException.ThrowIfNull(profile);
        var payload = new JsonObject { ["profile"] = profile.DeepClone() };
        AddIfPresent(payload, "apiKey", apiKey);
        return payload;
    }

    /// <summary><c>android.construction.create</c>: creates the Android construction contract.</summary>
    /// <param name="contract">The canonical <c>AndroidConstructionContract</c> object.</param>
    /// <param name="taskId">The task the contract is attributed to.</param>
    /// <returns>The payload.</returns>
    public static JsonObject CreateAndroidConstruction(JsonObject contract, string? taskId = null)
    {
        ArgumentNullException.ThrowIfNull(contract);
        var payload = new JsonObject { ["contract"] = contract.DeepClone() };
        AddIfPresent(payload, "taskId", taskId);
        return payload;
    }

    /// <summary><c>android.toolchain.preflight</c>: classifies the host and its capabilities.</summary>
    /// <param name="environmentId">The environment identity, when the caller holds one.</param>
    /// <param name="taskId">The task the preflight is attributed to.</param>
    /// <param name="provision">Whether the caller asks for provisioning after the preflight.</param>
    /// <param name="windowsAccountSid">The account SID, required only when provisioning is requested.</param>
    /// <returns>The payload.</returns>
    public static JsonObject PreflightAndroidToolchain(
        string? environmentId = null,
        string? taskId = null,
        bool provision = false,
        string? windowsAccountSid = null)
    {
        var payload = new JsonObject { ["provision"] = provision };
        AddIfPresent(payload, "environmentId", environmentId);
        AddIfPresent(payload, "taskId", taskId);
        AddIfPresent(payload, "windowsAccountSid", windowsAccountSid);
        return payload;
    }

    /// <summary><c>android.requirements.evaluate</c>: resolves requirements into a technology plan.</summary>
    /// <param name="request">The requirement-evaluation request.</param>
    /// <returns>The payload.</returns>
    public static JsonObject EvaluateAndroidRequirements(AndroidRequirementRequest request)
    {
        ArgumentNullException.ThrowIfNull(request);
        var payload = new JsonObject();
        if (request.Contract is { } contract)
        {
            payload["contract"] = contract.DeepClone();
        }
        else
        {
            payload["frameworkSelection"] = new JsonArray();
        }

        AddIfPresent(payload, "projectId", request.ProjectId);
        AddIfPresent(payload, "planId", request.PlanId);
        AddIfPresent(payload, "environmentId", request.EnvironmentId);
        AddIfPresent(payload, "reportId", request.ReportId);
        AddIfPresent(payload, "sessionId", request.SessionId);
        AddIfPresent(payload, "providerReadiness", request.ProviderReadiness);
        AddIfPresent(payload, "taskId", request.TaskId);
        return payload;
    }

    /// <summary><c>android.synthesis.build</c>: runs the Android synthesis build.</summary>
    /// <param name="taskId">The task the synthesis is attributed to.</param>
    /// <param name="workspaceRoot">The open project's workspace root.</param>
    /// <returns>The payload.</returns>
    public static JsonObject SynthesizeAndroidBuild(string taskId, string workspaceRoot)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(taskId);
        ArgumentException.ThrowIfNullOrWhiteSpace(workspaceRoot);
        return new JsonObject { ["taskId"] = taskId, ["workspaceRoot"] = workspaceRoot };
    }

    /// <summary><c>android.project.scaffold</c>: creates the managed Android workspace.</summary>
    /// <param name="windowsAccountSid">The Windows account SID that owns the workspace.</param>
    /// <param name="project">The canonical project record object.</param>
    /// <param name="taskId">The task the scaffold is attributed to.</param>
    /// <returns>The payload.</returns>
    public static JsonObject ScaffoldAndroidProject(string windowsAccountSid, JsonObject project, string? taskId = null)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(windowsAccountSid);
        ArgumentNullException.ThrowIfNull(project);
        var payload = new JsonObject
        {
            ["sid"] = windowsAccountSid,
            ["project"] = project.DeepClone(),
        };
        AddIfPresent(payload, "taskId", taskId);
        return payload;
    }

    /// <summary><c>agent.loop.run</c>: hosts one worker attempt through the agent loop.</summary>
    /// <param name="goal">The goal, when the caller supplies one.</param>
    /// <param name="taskId">The task the attempt is attributed to.</param>
    /// <param name="role">The canonical worker role, when the caller names one.</param>
    /// <returns>The payload.</returns>
    public static JsonObject RunAgentLoop(string? goal = null, string? taskId = null, string? role = null)
    {
        var payload = new JsonObject();
        AddIfPresent(payload, "goal", goal);
        AddIfPresent(payload, "taskId", taskId);
        AddIfPresent(payload, "role", role);
        return payload;
    }

    /// <summary><c>worker.task.claim</c>: claims a queued task for one worker.</summary>
    /// <param name="taskId">The task to claim.</param>
    /// <param name="workerId">The claiming worker.</param>
    /// <returns>The payload.</returns>
    public static JsonObject ClaimWorkerTask(string taskId, string workerId)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(taskId);
        ArgumentException.ThrowIfNullOrWhiteSpace(workerId);
        return new JsonObject { ["taskId"] = taskId, ["workerId"] = workerId };
    }

    /// <summary>
    /// <c>decision.resolve</c>: answers one pending approval. The approval store,
    /// not this client, decides whether the answer binds the action.
    /// </summary>
    /// <param name="resolution">The typed resolution.</param>
    /// <returns>The payload.</returns>
    public static JsonObject ResolveDecision(DecisionResolution resolution)
    {
        ArgumentNullException.ThrowIfNull(resolution);
        if (!DecisionResolution.Choices.Contains(resolution.Choice, StringComparer.Ordinal))
        {
            throw new ArgumentOutOfRangeException(
                nameof(resolution),
                resolution.Choice,
                "The approval choice is not one of the five canonical choices.");
        }

        var payload = new JsonObject
        {
            ["requestId"] = resolution.RequestId,
            ["boundActionHash"] = resolution.BoundActionHash,
            ["projectionRevision"] = resolution.ProjectionRevision,
            ["choice"] = resolution.Choice,
        };
        if (resolution.RequiresSession && string.IsNullOrWhiteSpace(resolution.SessionId))
        {
            throw new ArgumentException(
                "A session-scoped approval requires the session identity it is bounded by.",
                nameof(resolution));
        }

        AddIfPresent(payload, "sessionId", resolution.SessionId);
        AddIfPresent(payload, "policyContextRef", resolution.PolicyContextRef);
        if (resolution.PolicyRevision is { } policyRevision)
        {
            payload["policyRevision"] = policyRevision;
        }

        return payload;
    }

    /// <summary><c>preview.start</c>: starts a revision-bound preview of one task.</summary>
    /// <param name="request">The typed preview-start request.</param>
    /// <returns>The payload.</returns>
    public static JsonObject StartPreview(PreviewStartRequest request)
    {
        ArgumentNullException.ThrowIfNull(request);
        if (string.IsNullOrWhiteSpace(request.WorkspaceRoot))
        {
            // `workspaceRoot` is a required field of PreviewRequest
            // (nirman-schemas.md §2.63). The previewed artifact is built inside
            // and served from an authorized workspace, so a request without one
            // is refused at the client boundary instead of being sent to the
            // supervisor to refuse as MISSING_FIELD or being substituted with
            // an unapproved directory (BS §71.0).
            throw new ArgumentException(
                "preview.start requires the authorized workspaceRoot of the open project.",
                nameof(request));
        }

        var identity = request.Identity;
        var payload = new JsonObject
        {
            ["taskId"] = identity.TaskId,
            ["previewRevisionId"] = identity.PreviewRevisionId,
            ["requestId"] = identity.RequestId,
            ["projectRevisionId"] = identity.ProjectRevisionId,
            ["checkpointId"] = identity.CheckpointId,
            ["sourceFingerprint"] = identity.SourceFingerprint,
            ["assetManifestVersion"] = identity.AssetManifestVersion,
            ["technologyPlanVersion"] = identity.TechnologyPlanVersion,
            ["androidProfile"] = identity.AndroidProfile,
            ["artifactId"] = identity.ArtifactId,
            ["artifactFingerprint"] = identity.ArtifactFingerprint,
            ["buildIdentity"] = identity.BuildIdentity,
        };
        AddIfPresent(payload, "deviceId", request.DeviceId);
        AddIfPresent(payload, "buildVariant", request.BuildVariant);
        AddIfPresent(payload, "contractVersion", request.ContractVersion);
        AddIfPresent(payload, "requestedMode", request.RequestedMode);
        AddIfPresent(payload, "selectedLanguage", request.SelectedLanguage);
        AddIfPresent(payload, "selectedUiFramework", request.SelectedUiFramework);
        payload["workspaceRoot"] = request.WorkspaceRoot;
        AddIfPresent(payload, "policyDecisionId", request.PolicyDecisionId);
        if (request.AndroidApiLevel is { } apiLevel)
        {
            payload["androidApiLevel"] = apiLevel;
        }

        if (request.SchemaVersion is { } schemaVersion)
        {
            payload["schemaVersion"] = schemaVersion;
        }

        AddStringArray(payload, "changedPaths", request.ChangedPaths);
        AddStringArray(payload, "requiredEvidenceKinds", request.RequiredEvidenceKinds);
        return payload;
    }

    /// <summary><c>preview.stop</c>: stops the preview of one task.</summary>
    /// <param name="request">The typed preview-stop request.</param>
    /// <returns>The payload.</returns>
    public static JsonObject StopPreview(PreviewStopRequest request)
    {
        ArgumentNullException.ThrowIfNull(request);
        var payload = new JsonObject { ["taskId"] = request.TaskId };
        AddIfPresent(payload, "previewRevisionId", request.PreviewRevisionId);
        return payload;
    }

    /// <summary>
    /// <c>preview.promote</c>: offers a candidate to the promotion gate with the
    /// evidence profile the promotion must satisfy.
    /// </summary>
    /// <param name="request">The typed promotion request.</param>
    /// <returns>The payload.</returns>
    public static JsonObject PromotePreview(PreviewPromotionRequest request)
    {
        ArgumentNullException.ThrowIfNull(request);
        ArgumentNullException.ThrowIfNull(request.RequiredEvidence);
        return new JsonObject
        {
            ["taskId"] = request.TaskId,
            ["previewRevisionId"] = request.PreviewRevisionId,
            ["requiredEvidence"] = request.RequiredEvidence.ToJson(),
        };
    }

    /// <summary><c>worker.handoff.submit</c>: submits one worker handoff.</summary>
    /// <param name="submission">The typed handoff.</param>
    /// <returns>The payload.</returns>
    public static JsonObject SubmitWorkerHandoff(WorkerHandoffSubmission submission)
    {
        ArgumentNullException.ThrowIfNull(submission);
        if (submission.Confidence is < 0 or > 1)
        {
            throw new ArgumentOutOfRangeException(
                nameof(submission),
                submission.Confidence,
                "The handoff confidence must be between 0 and 1.");
        }

        var payload = new JsonObject
        {
            ["handoffId"] = submission.HandoffId,
            ["taskId"] = submission.TaskId,
            ["workerRunId"] = submission.WorkerRunId,
            ["leaseEpoch"] = submission.LeaseEpoch,
            ["taskRevision"] = submission.TaskRevision,
            ["evidenceWatermark"] = submission.EvidenceWatermark,
            ["summary"] = submission.Summary,
            ["confidence"] = submission.Confidence,
        };
        AddIfPresent(payload, "recommendedNextAction", submission.RecommendedNextAction);
        AddStringArray(payload, "filesInspected", submission.FilesInspected);
        AddStringArray(payload, "filesChanged", submission.FilesChanged);
        AddStringArray(payload, "commandsRun", submission.CommandsRun);
        AddStringArray(payload, "testsCompleted", submission.TestsCompleted);
        AddStringArray(payload, "evidenceRefs", submission.EvidenceRefs);
        AddStringArray(payload, "unresolvedIssues", submission.UnresolvedIssues);
        AddStringArray(payload, "assumptions", submission.Assumptions);
        return payload;
    }

    /// <summary><c>worker.handoff.acknowledge</c>: accepts or rejects one handoff.</summary>
    /// <param name="acknowledgement">The typed acknowledgement.</param>
    /// <returns>The payload.</returns>
    public static JsonObject AcknowledgeWorkerHandoff(WorkerHandoffAcknowledgement acknowledgement)
    {
        ArgumentNullException.ThrowIfNull(acknowledgement);
        if (!WorkerHandoffAcknowledgement.Decisions.Contains(acknowledgement.Decision, StringComparer.Ordinal))
        {
            throw new ArgumentOutOfRangeException(
                nameof(acknowledgement),
                acknowledgement.Decision,
                "A handoff acknowledgement is ACCEPTED or REJECTED.");
        }

        var payload = new JsonObject
        {
            ["handoffId"] = acknowledgement.HandoffId,
            ["decision"] = acknowledgement.Decision,
        };
        AddIfPresent(payload, "workerRunId", acknowledgement.WorkerRunId);
        AddIfPresent(payload, "acknowledgedBy", acknowledgement.AcknowledgedBy);
        AddIfPresent(payload, "notes", acknowledgement.Notes);
        return payload;
    }

    /// <summary><c>worker.reconcile</c>: reconciles one worker attempt against durable state.</summary>
    /// <param name="request">The typed reconciliation request.</param>
    /// <returns>The payload.</returns>
    public static JsonObject ReconcileWorker(WorkerReconciliationRequest request)
    {
        ArgumentNullException.ThrowIfNull(request);
        var payload = new JsonObject { ["taskId"] = request.TaskId };
        AddIfPresent(payload, "workerRunId", request.WorkerRunId);
        if (request.ObservedProcessId is { } observedProcessId)
        {
            payload["observedProcessId"] = observedProcessId;
        }

        return payload;
    }

    /// <summary><c>worker.step</c>: records one stage of a worker attempt.</summary>
    /// <param name="request">The typed step request.</param>
    /// <returns>The payload.</returns>
    public static JsonObject WorkerStep(WorkerStepRequest request)
    {
        ArgumentNullException.ThrowIfNull(request);
        if (!WorkerStepRequest.Capabilities.Contains(request.Capability, StringComparer.Ordinal))
        {
            throw new ArgumentOutOfRangeException(
                nameof(request),
                request.Capability,
                "A worker step capability is READ, PLAN, MUTATE, TEST, or DEVICE.");
        }

        var payload = new JsonObject
        {
            ["taskId"] = request.TaskId,
            ["workerRunId"] = request.WorkerRunId,
            ["leaseEpoch"] = request.LeaseEpoch,
            ["stage"] = request.Stage,
            ["capability"] = request.Capability,
        };
        AddStringArray(payload, "evidenceRefs", request.EvidenceRefs);
        AddIfPresent(payload, "previewRevisionId", request.PreviewRevisionId);
        return payload;
    }

    /// <summary><c>terminal.open</c>: opens a managed shell session.</summary>
    /// <param name="sessionId">The session identity the caller will address.</param>
    /// <param name="shell">The shell profile: powershell, pwsh, or cmd.</param>
    /// <param name="columns">The initial terminal width.</param>
    /// <param name="rows">The initial terminal height.</param>
    /// <returns>The payload.</returns>
    public static JsonObject OpenTerminal(string sessionId, string shell = "powershell", uint columns = 120, uint rows = 30)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(sessionId);
        ArgumentException.ThrowIfNullOrWhiteSpace(shell);
        return new JsonObject
        {
            ["sessionId"] = sessionId,
            ["shell"] = shell,
            ["columns"] = columns,
            ["rows"] = rows,
        };
    }

    /// <summary><c>terminal.input</c>: sends one line of input to a session.</summary>
    /// <param name="sessionId">The open session identity.</param>
    /// <param name="text">The input text, verbatim.</param>
    /// <returns>The payload.</returns>
    public static JsonObject WriteTerminal(string sessionId, string text)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(sessionId);
        ArgumentNullException.ThrowIfNull(text);
        return new JsonObject { ["sessionId"] = sessionId, ["text"] = text };
    }

    /// <summary><c>terminal.output</c>: reads sequenced output after a sequence.</summary>
    /// <param name="sessionId">The session identity.</param>
    /// <param name="afterSequence">The highest sequence the caller has already applied.</param>
    /// <returns>The payload.</returns>
    public static JsonObject ReadTerminalOutput(string sessionId, ulong afterSequence = 0)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(sessionId);
        return new JsonObject { ["sessionId"] = sessionId, ["afterSequence"] = afterSequence };
    }

    /// <summary><c>terminal.resize</c>: changes a session's terminal geometry.</summary>
    /// <param name="sessionId">The open session identity.</param>
    /// <param name="columns">The new width.</param>
    /// <param name="rows">The new height.</param>
    /// <returns>The payload.</returns>
    public static JsonObject ResizeTerminal(string sessionId, uint columns, uint rows)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(sessionId);
        return new JsonObject { ["sessionId"] = sessionId, ["columns"] = columns, ["rows"] = rows };
    }

    /// <summary><c>terminal.close</c>: closes a session and terminates its process tree.</summary>
    /// <param name="sessionId">The session identity.</param>
    /// <returns>The payload.</returns>
    public static JsonObject CloseTerminal(string sessionId)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(sessionId);
        return new JsonObject { ["sessionId"] = sessionId };
    }

    private static void AddStringArray(JsonObject payload, string name, IReadOnlyList<string>? values)
    {
        if (values is null)
        {
            return;
        }

        var array = new JsonArray();
        foreach (var value in values)
        {
            ArgumentNullException.ThrowIfNull(value);
            array.Add(value);
        }

        payload[name] = array;
    }

    private static void AddIfPresent(JsonObject payload, string name, string? value)
    {
        if (!string.IsNullOrWhiteSpace(value))
        {
            payload[name] = value;
        }
    }
}

/// <summary>
/// The typed request of <c>artifact.export</c> (build spec §78). Every identity
/// field is one the supervisor requires; the policy, signing, validation, and
/// promotion decisions are references to decisions other authorities already
/// made, never assertions this client invents.
/// </summary>
/// <param name="ExportId">The export identity.</param>
/// <param name="ArtifactId">The artifact identity.</param>
/// <param name="ArtifactKind">APK, AAB, or SOURCE.</param>
/// <param name="PackagingProfile">The canonical packaging profile object.</param>
/// <param name="SourcePath">The artifact path inside the workspace.</param>
/// <param name="DestinationPath">The approved destination path.</param>
/// <param name="DestinationKind">LOCAL_WINDOWS_FILESYSTEM or USER_APPROVED_SOURCE_LOCATION.</param>
/// <param name="SourceArtifactHash">The artifact fingerprint the caller claims.</param>
/// <param name="SourceRevision">The project revision the artifact was built from.</param>
/// <param name="CheckpointId">The checkpoint the artifact belongs to.</param>
/// <param name="PolicyDecisionId">The policy decision reference.</param>
/// <param name="SigningIdentityBindingId">The signing-identity binding reference.</param>
/// <param name="ValidationDecisionId">The validation decision reference.</param>
/// <param name="PromotionDecisionId">The promotion decision reference.</param>
/// <param name="RiskClass">The declared risk class, when the caller declares one.</param>
/// <param name="Inspection">The canonical inspection record the caller claims, when it has one.</param>
public sealed record ArtifactExportRequest(
    string ExportId,
    string ArtifactId,
    string ArtifactKind,
    JsonObject PackagingProfile,
    string SourcePath,
    string DestinationPath,
    string DestinationKind,
    string SourceArtifactHash,
    string SourceRevision,
    string CheckpointId,
    string PolicyDecisionId,
    string SigningIdentityBindingId,
    string ValidationDecisionId,
    string PromotionDecisionId,
    string? RiskClass = null,
    JsonObject? Inspection = null)
{
    /// <summary>The artifact kinds the supervisor accepts.</summary>
    public static IReadOnlyList<string> ArtifactKinds { get; } = ["APK", "AAB", "SOURCE"];

    /// <summary>The destination kinds the supervisor accepts.</summary>
    public static IReadOnlyList<string> DestinationKinds { get; } =
        ["LOCAL_WINDOWS_FILESYSTEM", "USER_APPROVED_SOURCE_LOCATION"];
}

/// <summary>The typed request of <c>android.requirements.evaluate</c>.</summary>
/// <param name="Contract">The canonical construction contract, when one is already created.</param>
/// <param name="ProjectId">The project identity, when the caller names one.</param>
/// <param name="PlanId">The technology-plan identity, when the caller holds one.</param>
/// <param name="EnvironmentId">The environment identity, when the caller holds one.</param>
/// <param name="ReportId">The preflight-report identity, when the caller holds one.</param>
/// <param name="SessionId">The session identity, when the caller holds one.</param>
/// <param name="ProviderReadiness">READY, MODEL_UNSUPPORTED, or NOT_CONFIGURED.</param>
/// <param name="TaskId">The task the evaluation is attributed to.</param>
public sealed record AndroidRequirementRequest(
    JsonObject? Contract = null,
    string? ProjectId = null,
    string? PlanId = null,
    string? EnvironmentId = null,
    string? ReportId = null,
    string? SessionId = null,
    string? ProviderReadiness = null,
    string? TaskId = null)
{
    /// <summary>The provider-readiness tokens the supervisor accepts.</summary>
    public static IReadOnlyList<string> ProviderReadinessStates { get; } =
        ["READY", "MODEL_UNSUPPORTED", "NOT_CONFIGURED"];
}

/// <summary>
/// The typed request of <c>decision.resolve</c> (build spec §26.13,
/// nirman-schemas.md §1.42). The request identity, the bound action fingerprint,
/// and the projection revision are all things the caller read from the approval
/// card; the choice is one of the five canonical answers.
/// </summary>
/// <param name="RequestId">The approval request identity the card named.</param>
/// <param name="BoundActionHash">The fingerprint of the exact bound action shown on the card.</param>
/// <param name="ProjectionRevision">The projection revision the card was rendered at.</param>
/// <param name="Choice">One of <see cref="Choices"/>.</param>
/// <param name="SessionId">The session identity, required for a session-scoped approval.</param>
/// <param name="PolicyContextRef">The policy context reference the request was raised under, when the caller holds it.</param>
/// <param name="PolicyRevision">The policy revision the request was raised under, when the caller holds it.</param>
public sealed record DecisionResolution(
    string RequestId,
    string BoundActionHash,
    ulong ProjectionRevision,
    string Choice,
    string? SessionId = null,
    string? PolicyContextRef = null,
    ulong? PolicyRevision = null)
{
    /// <summary>The five canonical approval choices.</summary>
    public static IReadOnlyList<string> Choices { get; } =
        ["APPROVE_ONCE", "APPROVE_FOR_SESSION", "DENY_ONCE", "DENY_TASK", "PAUSE_UNTIL_LATER"];

    /// <summary>Whether the chosen answer is bounded by a session identity.</summary>
    public bool RequiresSession =>
        string.Equals(Choice, "APPROVE_FOR_SESSION", StringComparison.Ordinal);
}

/// <summary>
/// The revision identity one preview is bound to. Every field is required by
/// <c>preview.start</c>: the review target is a specific build of a specific
/// revision, never "latest".
/// </summary>
/// <param name="TaskId">The task whose build is previewed.</param>
/// <param name="PreviewRevisionId">The preview revision identity.</param>
/// <param name="RequestId">The preview request identity.</param>
/// <param name="ProjectRevisionId">The project revision the build came from.</param>
/// <param name="CheckpointId">The checkpoint the build belongs to.</param>
/// <param name="SourceFingerprint">The source fingerprint the build was produced from.</param>
/// <param name="AssetManifestVersion">The asset-manifest version.</param>
/// <param name="TechnologyPlanVersion">The resolved technology-plan version.</param>
/// <param name="AndroidProfile">The Android build profile.</param>
/// <param name="ArtifactId">The artifact identity.</param>
/// <param name="ArtifactFingerprint">The artifact fingerprint.</param>
/// <param name="BuildIdentity">The build identity the artifact was produced under.</param>
public sealed record PreviewBuildIdentity(
    string TaskId,
    string PreviewRevisionId,
    string RequestId,
    string ProjectRevisionId,
    string CheckpointId,
    string SourceFingerprint,
    string AssetManifestVersion,
    string TechnologyPlanVersion,
    string AndroidProfile,
    string ArtifactId,
    string ArtifactFingerprint,
    string BuildIdentity);

/// <summary>
/// The typed request of <c>preview.start</c> (build spec §76.1, TA §73.3). The
/// target device is chosen by the device authority, not by the caller: the
/// supervisor resolves the live managed emulator and refuses when there is none.
/// </summary>
/// <param name="Identity">The revision identity the preview is bound to.</param>
public sealed record PreviewStartRequest(PreviewBuildIdentity Identity)
{
    /// <summary>The managed device name to require, when the caller names one.</summary>
    public string? DeviceId { get; init; }

    /// <summary>DEBUG or RELEASE, when the caller chooses a variant.</summary>
    public string? BuildVariant { get; init; }

    /// <summary>The Android API level to require.</summary>
    public uint? AndroidApiLevel { get; init; }

    /// <summary>The contracts version.</summary>
    public string? ContractVersion { get; init; }

    /// <summary>The requested preview mode.</summary>
    public string? RequestedMode { get; init; }

    /// <summary>The selected generated-app language.</summary>
    public string? SelectedLanguage { get; init; }

    /// <summary>The selected generated-app UI framework.</summary>
    public string? SelectedUiFramework { get; init; }

    /// <summary>
    /// The workspace root the preview build reads. Required: the field is part
    /// of the canonical PreviewRequest (nirman-schemas.md §2.63), and the
    /// supervisor refuses `preview.start` without it (`WORKSPACE_REQUIRED`).
    /// </summary>
    public string? WorkspaceRoot { get; init; }

    /// <summary>The changed paths the preview is scoped to.</summary>
    public IReadOnlyList<string>? ChangedPaths { get; init; }

    /// <summary>The evidence kinds the promotion will require.</summary>
    public IReadOnlyList<string>? RequiredEvidenceKinds { get; init; }

    /// <summary>The policy decision reference the preview runs under.</summary>
    public string? PolicyDecisionId { get; init; }

    /// <summary>The preview request schema version.</summary>
    public uint? SchemaVersion { get; init; }
}

/// <summary>The typed request of <c>preview.stop</c> (build spec §69.5).</summary>
/// <param name="TaskId">The task whose preview is stopped.</param>
/// <param name="PreviewRevisionId">The preview revision to stop, when the caller names one.</param>
public sealed record PreviewStopRequest(string TaskId, string? PreviewRevisionId = null);

/// <summary>The typed request of <c>preview.promote</c> (build spec §76.1, TA §73.5.1).</summary>
/// <param name="TaskId">The task whose preview is promoted.</param>
/// <param name="PreviewRevisionId">The preview revision being promoted.</param>
/// <param name="RequiredEvidence">The five-category evidence profile the promotion must satisfy.</param>
public sealed record PreviewPromotionRequest(
    string TaskId,
    string PreviewRevisionId,
    PromotionEvidenceProfile RequiredEvidence);

/// <summary>
/// The evidence profile a promotion must satisfy, in the five categories of the
/// preview promotion gate. A category with no ids requires no evidence of that
/// kind; the gate still applies its own rules.
/// </summary>
/// <param name="SourceAndAssetIdentity">Evidence ids for the source and asset identity.</param>
/// <param name="BuildAndArtifactHash">Evidence ids for the build and artifact hash.</param>
/// <param name="InstallAndLaunch">Evidence ids for the install and launch.</param>
/// <param name="InteractionsAndTests">Evidence ids for the recorded interactions and tests.</param>
/// <param name="VisualAccessibilityDiagnostics">Evidence ids for the visual and accessibility diagnostics.</param>
public sealed record PromotionEvidenceProfile(
    IReadOnlyList<string>? SourceAndAssetIdentity = null,
    IReadOnlyList<string>? BuildAndArtifactHash = null,
    IReadOnlyList<string>? InstallAndLaunch = null,
    IReadOnlyList<string>? InteractionsAndTests = null,
    IReadOnlyList<string>? VisualAccessibilityDiagnostics = null)
{
    /// <summary>Whether the profile names no evidence at all.</summary>
    public bool IsEmpty =>
        IsEmptyOrNull(SourceAndAssetIdentity)
        && IsEmptyOrNull(BuildAndArtifactHash)
        && IsEmptyOrNull(InstallAndLaunch)
        && IsEmptyOrNull(InteractionsAndTests)
        && IsEmptyOrNull(VisualAccessibilityDiagnostics);

    /// <summary>The profile as the canonical object the supervisor reads.</summary>
    /// <returns>The five-category object.</returns>
    public JsonObject ToJson()
    {
        var profile = new JsonObject();
        Add(profile, "sourceAndAssetIdentity", SourceAndAssetIdentity);
        Add(profile, "buildAndArtifactHash", BuildAndArtifactHash);
        Add(profile, "installAndLaunch", InstallAndLaunch);
        Add(profile, "interactionsAndTests", InteractionsAndTests);
        Add(profile, "visualAccessibilityDiagnostics", VisualAccessibilityDiagnostics);
        return profile;
    }

    private static bool IsEmptyOrNull(IReadOnlyList<string>? values) => values is null || values.Count == 0;

    private static void Add(JsonObject profile, string name, IReadOnlyList<string>? values)
    {
        var array = new JsonArray();
        foreach (var value in values ?? [])
        {
            ArgumentNullException.ThrowIfNull(value);
            array.Add(value);
        }

        profile[name] = array;
    }
}

/// <summary>
/// The typed request of <c>worker.handoff.submit</c>: one worker's durable
/// handoff, bound to its lease epoch, task revision, and evidence watermark.
/// </summary>
/// <param name="HandoffId">The handoff identity.</param>
/// <param name="TaskId">The task the handoff belongs to.</param>
/// <param name="WorkerRunId">The worker run that produced it.</param>
/// <param name="LeaseEpoch">The fencing epoch of the lease it ran under.</param>
/// <param name="TaskRevision">The task revision it observed.</param>
/// <param name="EvidenceWatermark">The evidence sequence its claims reach.</param>
/// <param name="Summary">A safe summary of what the attempt did.</param>
/// <param name="Confidence">The worker's confidence, between 0 and 1.</param>
public sealed record WorkerHandoffSubmission(
    string HandoffId,
    string TaskId,
    string WorkerRunId,
    ulong LeaseEpoch,
    ulong TaskRevision,
    ulong EvidenceWatermark,
    string Summary,
    double Confidence)
{
    /// <summary>The files the attempt inspected.</summary>
    public IReadOnlyList<string>? FilesInspected { get; init; }

    /// <summary>The files the attempt changed.</summary>
    public IReadOnlyList<string>? FilesChanged { get; init; }

    /// <summary>The commands the attempt ran.</summary>
    public IReadOnlyList<string>? CommandsRun { get; init; }

    /// <summary>The tests the attempt completed.</summary>
    public IReadOnlyList<string>? TestsCompleted { get; init; }

    /// <summary>The evidence the attempt produced.</summary>
    public IReadOnlyList<string>? EvidenceRefs { get; init; }

    /// <summary>The issues the attempt could not resolve.</summary>
    public IReadOnlyList<string>? UnresolvedIssues { get; init; }

    /// <summary>The assumptions the attempt worked under.</summary>
    public IReadOnlyList<string>? Assumptions { get; init; }

    /// <summary>The next action the worker recommends.</summary>
    public string? RecommendedNextAction { get; init; }
}

/// <summary>The typed request of <c>worker.handoff.acknowledge</c>.</summary>
/// <param name="HandoffId">The handoff identity.</param>
/// <param name="Decision">ACCEPTED or REJECTED.</param>
public sealed record WorkerHandoffAcknowledgement(string HandoffId, string Decision)
{
    /// <summary>The two decisions an acknowledgement may carry.</summary>
    public static IReadOnlyList<string> Decisions { get; } = ["ACCEPTED", "REJECTED"];

    /// <summary>The worker run the handoff came from, when the caller names it.</summary>
    public string? WorkerRunId { get; init; }

    /// <summary>Who acknowledged it.</summary>
    public string? AcknowledgedBy { get; init; }

    /// <summary>Free-form notes, when the caller records any.</summary>
    public string? Notes { get; init; }
}

/// <summary>The typed request of <c>worker.reconcile</c>.</summary>
/// <param name="TaskId">The task whose attempt is reconciled.</param>
public sealed record WorkerReconciliationRequest(string TaskId)
{
    /// <summary>The worker run to reconcile, or the latest attempt when omitted.</summary>
    public string? WorkerRunId { get; init; }

    /// <summary>The process the caller observed, when it observed one.</summary>
    public uint? ObservedProcessId { get; init; }
}

/// <summary>The typed request of <c>worker.step</c>: one stage of one attempt.</summary>
/// <param name="TaskId">The task the step belongs to.</param>
/// <param name="WorkerRunId">The worker run taking the step.</param>
/// <param name="LeaseEpoch">The fencing epoch of the lease the step runs under.</param>
/// <param name="Stage">The stage name.</param>
/// <param name="Capability">One of <see cref="Capabilities"/>.</param>
public sealed record WorkerStepRequest(
    string TaskId,
    string WorkerRunId,
    ulong LeaseEpoch,
    string Stage,
    string Capability)
{
    /// <summary>The five capability classes a step may declare.</summary>
    public static IReadOnlyList<string> Capabilities { get; } = ["READ", "PLAN", "MUTATE", "TEST", "DEVICE"];

    /// <summary>The evidence the step produced; required for every capability but READ.</summary>
    public IReadOnlyList<string>? EvidenceRefs { get; init; }

    /// <summary>The preview revision the step concerns, when it concerns one.</summary>
    public string? PreviewRevisionId { get; init; }
}
