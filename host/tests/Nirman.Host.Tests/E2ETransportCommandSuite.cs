using System.Diagnostics;
using System.Globalization;
using System.Text.Json;
using System.Text.Json.Nodes;
using Nirman.App.Presentation;
using Nirman.Ipc;
using Xunit;
using Xunit.Abstractions;

namespace Nirman.Host.Tests;

/// <summary>
/// A <see cref="FactAttribute"/> that runs only when this test assembly executes
/// from a directory the supervisor's development peer policy admits (TA §57.3):
/// the client image must live under the same Cargo <c>target</c> directory as
/// the <c>NirmanSupervisor.exe</c> it connects to.
/// <para>
/// The decision is made once, at discovery, and the skip reason names the exact
/// command that runs the tests for real. Nothing about the check is relaxed:
/// the supervisor still refuses every other image, which
/// <c>E2ETransportCommandSuite.An_image_that_is_not_the_installed_Nirman_exe_is_refused_in_installed_policy_mode</c>
/// proves against a real process.
/// </para>
/// </summary>
public sealed class RequiresSupervisorPeerPolicyFactAttribute : FactAttribute
{
    /// <summary>Decides whether a real supervisor can admit this test host.</summary>
    public RequiresSupervisorPeerPolicyFactAttribute()
    {
        var reason = SupervisorPeerPolicy.SkipReason();
        if (reason is null)
        {
            Console.WriteLine(
                "[E2E] this test host is under the supervisor's Cargo build directory; running for real.");
            return;
        }

        Skip = reason;
        Console.WriteLine($"[E2E] skipped: {reason}");
    }
}

/// <summary>
/// The supervisor's development admitted-image rule, computed for a test host
/// from the same inputs the supervisor itself uses: the image path Windows
/// reports for the client, and the Cargo build directory of the supervisor
/// image (TA §57.3).
/// </summary>
internal static class SupervisorPeerPolicy
{
    /// <summary>The real supervisor image of this checkout's debug build.</summary>
    /// <param name="repoRoot">The repository root.</param>
    /// <returns>The absolute supervisor image path.</returns>
    public static string SupervisorExecutable(string repoRoot) =>
        Path.Combine(repoRoot, "target", "debug", "NirmanSupervisor.exe");

    /// <summary>The Cargo build directory a debug supervisor admits clients from.</summary>
    /// <param name="repoRoot">The repository root.</param>
    /// <returns>The absolute build-root path.</returns>
    public static string BuildRoot(string repoRoot) => Path.Combine(repoRoot, "target");

    /// <summary>The command that runs the peer-policy-dependent tests for real.</summary>
    /// <param name="repoRoot">The repository root.</param>
    /// <returns>The exact command line.</returns>
    public static string DocumentedCommand(string repoRoot) =>
        "dotnet test host/Nirman.sln --nologo -p:OutputPath="
        + Path.Combine(BuildRoot(repoRoot), "dotnet-e2e");

    /// <summary>The repository root, found by walking up to <c>Cargo.toml</c>.</summary>
    /// <returns>The absolute root, or <see langword="null"/> outside a checkout.</returns>
    public static string? TryRepoRoot()
    {
        var directory = new DirectoryInfo(AppContext.BaseDirectory);
        while (directory is not null)
        {
            if (File.Exists(Path.Combine(directory.FullName, "Cargo.toml")))
            {
                return directory.FullName;
            }

            directory = directory.Parent;
        }

        return null;
    }

    /// <summary>
    /// <see langword="null"/> when this test host may connect to the real
    /// supervisor, else the reason it cannot yet.
    /// </summary>
    /// <returns>The skip reason, or <see langword="null"/>.</returns>
    public static string? SkipReason()
    {
        var repoRoot = TryRepoRoot();
        if (repoRoot is null)
        {
            return "This test host is outside the Nirman checkout, so no supervisor build directory is known.";
        }

        var supervisor = SupervisorExecutable(repoRoot);
        if (!File.Exists(supervisor))
        {
            return $"The real supervisor image is absent ({supervisor}); build it with `cargo build -p nirman-supervisor`.";
        }

        var clientImage = Environment.ProcessPath
            ?? Path.Combine(AppContext.BaseDirectory, "testhost.exe");
        if (IsUnderBuildRoot(clientImage, supervisor))
        {
            return null;
        }

        return "The supervisor's development peer policy admits only a client image under its own Cargo build "
            + $"directory ({BuildRoot(repoRoot)}), and this test host runs from {clientImage}. "
            + $"Run the same suite from that directory: {DocumentedCommand(repoRoot)}";
    }

    /// <summary>
    /// Whether <paramref name="clientImage"/> is under the build root of the
    /// supervisor at <paramref name="supervisorExecutable"/>.
    /// </summary>
    /// <param name="clientImage">The image path Windows reports for the client.</param>
    /// <param name="supervisorExecutable">The supervisor image path.</param>
    /// <returns>Whether the supervisor's development policy admits the client.</returns>
    public static bool IsUnderBuildRoot(string clientImage, string supervisorExecutable)
    {
        if (string.IsNullOrWhiteSpace(clientImage))
        {
            return false;
        }

        var buildDirectory = Path.GetDirectoryName(Path.GetFullPath(supervisorExecutable));
        if (buildDirectory is null
            || !(string.Equals(Path.GetFileName(buildDirectory), "debug", StringComparison.OrdinalIgnoreCase)
                || string.Equals(Path.GetFileName(buildDirectory), "release", StringComparison.OrdinalIgnoreCase)))
        {
            return false;
        }

        var buildRoot = Path.GetDirectoryName(buildDirectory);
        if (buildRoot is null)
        {
            return false;
        }

        var client = Path.GetFullPath(clientImage);
        return client.StartsWith(
            Path.GetFullPath(buildRoot).TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar,
            StringComparison.OrdinalIgnoreCase);
    }
}


/// <summary>
/// Cross-process end-to-end transport coverage (TA §57.3, §57.4; BS §76.1):
/// a real <c>Nirman.Ipc</c> client against a real <c>NirmanSupervisor.exe</c>
/// process over its real Win32 named pipe. Nothing here is a mock, and no
/// assertion is satisfied by an in-process stand-in for the supervisor.
/// <para>
/// The supervisor's development peer policy (TA §57.3) admits a client image
/// that lives under the Cargo build directory of the supervisor it connects to.
/// The supervisor used here is the real <c>target\debug\NirmanSupervisor.exe</c>,
/// so the second test requires this test host to sit under the same
/// <c>target</c> directory. Run the suite as
/// <c>dotnet test host/tests/Nirman.Host.Tests -p:OutputPath=&lt;repo&gt;\target\dotnet-e2e</c>
/// to exercise it; the test states that precondition itself instead of passing
/// vacuously.
/// </para>
/// </summary>
public sealed class E2ETransportCommandSuite
{
    private const string Project = "project-e2e";
    private const string UserScope = "e2e-user";
    private const string UiInstance = "ui-e2e";

    private readonly ITestOutputHelper _output;

    /// <summary>The installation identity the supervisor published and this client presented.</summary>
    private string _installationId = string.Empty;

    /// <summary>Creates the suite with the test output channel.</summary>
    /// <param name="output">The xUnit output channel.</param>
    public E2ETransportCommandSuite(ITestOutputHelper output) => _output = output;

    /// <summary>
    /// TA §57.3: a supervisor installed outside a Cargo build directory admits
    /// exactly one client image — the installed <c>Nirman.exe</c> beside it — and
    /// refuses every other image after the peer is observed and before a byte of
    /// protocol is read. The refusal is a real Win32 peer-identity verdict on a
    /// real process, delivered to a real <see cref="SupervisorConnection"/>.
    /// </summary>
    [Fact]
    public async Task An_image_that_is_not_the_installed_Nirman_exe_is_refused_in_installed_policy_mode()
    {
        using var install = SupervisorProcess.StartInstalled("installed-refusal");
        var record = await SupervisorConnection.ReadDiscoveryRecordAsync(install.DiscoveryRecordPath);
        var handshake = SupervisorHandshakeRequest.Create(
            record.InstallationId, UiInstance, UserScope, Project);

        // The supervisor answers the refusal and closes the connection in the
        // same step, so which of the two the client observes first is a timing
        // detail of the pipe. The refusal itself is never in doubt: it is also
        // written to the supervisor's durable refusal log, which is asserted
        // below.
        SupervisorHandshakeException? refusal = null;
        for (var attempt = 0; attempt < 5 && refusal is null; attempt++)
        {
            var client = await SupervisorConnection.ConnectAsync(record.PipeName);
            try
            {
                await client.SendHandshakeAsync(handshake);
                Assert.Fail("the installed-image peer check admitted a client that is not Nirman.exe");
            }
            catch (SupervisorHandshakeException decided)
            {
                refusal = decided;
            }
            catch (IOException)
            {
                // The supervisor closed the connection before the refusal line
                // reached this reader; a fresh connection observes the verdict.
            }
            finally
            {
                try
                {
                    await client.DisposeAsync();
                }
                catch (IOException)
                {
                }
            }
        }

        Assert.True(refusal is not null, "the supervisor decided the peer was not the installed image");
        _output.WriteLine(
            $"installed-mode refusal: code={refusal!.Code} message=\"{refusal.Message}\"");
        Assert.Equal(SupervisorHandshakeRefusalCode.AuthenticationFailed, refusal.Code);
        Assert.Contains("not this installation's Nirman.exe", refusal.Message, StringComparison.Ordinal);
        Assert.False(refusal.Retryable);

        var log = File.ReadAllLines(install.RefusalLogPath);
        _output.WriteLine($"durable refusal log: {log.Length} line(s)");
        Assert.Contains(
            log,
            line => line.Contains("AUTHENTICATION_FAILED", StringComparison.Ordinal)
                && line.Contains("not this installation's Nirman.exe", StringComparison.Ordinal));
    }

    /// <summary>
    /// BS §76.1: all thirty-five registered command kinds reach a handler. Over one
    /// handshaken connection a real <see cref="SupervisorConnection"/> sends one
    /// envelope per registry entry, in registry order, and every reply is either
    /// a served response or a typed domain refusal. No kind answers
    /// <c>UNKNOWN_COMMAND</c> and none answers the retired
    /// "this build has no handler" unavailability.
    /// </summary>
    [RequiresSupervisorPeerPolicyFact]
    public async Task Every_registered_kind_is_served_by_a_real_supervisor_over_the_pipe()
    {
        var repo = IpcContractTests.RepoRoot();
        var supervisorExecutable = SupervisorPeerPolicy.SupervisorExecutable(repo);
        Assert.True(
            File.Exists(supervisorExecutable),
            $"the real supervisor image is absent: run `cargo build -p nirman-supervisor` ({supervisorExecutable})");
        var processImage = Environment.ProcessPath ?? string.Empty;
        _output.WriteLine($"client image: {processImage}");
        _output.WriteLine($"supervisor image: {supervisorExecutable}");
        Assert.True(
            SupervisorPeerPolicy.IsUnderBuildRoot(processImage, supervisorExecutable),
            "the supervisor's development peer policy admits this test host");

        using var workspace = TempWorkspace.Create();
        using var supervisor = SupervisorProcess.StartDevelopmentFreestanding(supervisorExecutable);
        var record = await SupervisorConnection.ReadDiscoveryRecordAsync(supervisor.DiscoveryRecordPath);
        _installationId = record.InstallationId;

        await using var client = await SupervisorConnection.ConnectAsync(record.PipeName);
        var welcome = await client.SendHandshakeAsync(SupervisorHandshakeRequest.Create(
            record.InstallationId, UiInstance, UserScope, Project));
        _output.WriteLine(
            $"handshake: WELCOME connection={welcome.ConnectionId} protocol={welcome.ProtocolVersion} "
            + $"health={welcome.SupervisorHealth} reconnect={welcome.ReconnectPolicy}");
        Assert.Equal(SupervisorHandshakeContract.WelcomeMessageKind, welcome.MessageKind);
        Assert.Equal(UiInstance, welcome.UiInstanceId);
        Assert.Equal(Project, welcome.ProjectScope);

        // project.open establishes the project for this installation; every
        // later command is admitted only inside an open project.
        var opened = await client.SendAsync(CommandEnvelope("project.open", CommandPayloads.OpenProject(), "key-open"));
        Assert.IsType<SupervisorResponse.Success>(opened);

        // Two more tasks keep the lifecycle kinds on their own legal
        // transitions: one is paused so `task.resume` has a real transition to
        // make, and one exists only to be cancelled.
        foreach (var (taskId, key) in new[]
                 {
                     ("task-worker", "key-setup-worker"),
                     ("task-cancel", "key-setup-cancel"),
                     ("task-paused", "key-setup-paused"),
                 })
        {
            var setup = await client.SendAsync(CommandEnvelope(
                "task.start", CommandPayloads.StartTask("e2e setup task " + taskId, taskId), key));
            Assert.IsType<SupervisorResponse.Success>(setup);
        }

        var paused = await client.SendAsync(CommandEnvelope(
            "task.pause", CommandPayloads.TaskLifecycle("task-paused"), "key-setup-pause"));
        Assert.IsType<SupervisorResponse.Success>(paused);

        var payloads = BuildPayloads(workspace.Root);
        var served = 0;
        var refused = 0;
        var unserved = new List<string>();
        foreach (var spec in CommandRegistry.All)
        {
            Assert.True(payloads.ContainsKey(spec.Kind), $"the suite builds a payload for '{spec.Kind}'");
            var response = await client.SendAsync(
                CommandEnvelope(spec.Kind, payloads[spec.Kind], "key-" + spec.Kind));

            switch (response)
            {
                case SupervisorResponse.Success success:
                    served++;
                    _output.WriteLine(
                        $"{spec.Kind,-32} SERVED   status={success.Envelope.Status} "
                        + $"decision={success.Envelope.AuthorityDecisionRef}");
                    break;
                case SupervisorResponse.Failure failure:
                    refused++;
                    var message = failure.Envelope.SafeMessage;
                    if (failure.Envelope.Code == UiErrorCode.UnknownCommand
                        || message.Contains("has no handler", StringComparison.Ordinal)
                        || message.Contains("no device transaction path", StringComparison.Ordinal)
                        || message.Contains("NEVER_SERVED", StringComparison.Ordinal))
                    {
                        unserved.Add($"{spec.Kind}: {failure.Envelope.Code} {message}");
                    }

                    _output.WriteLine(
                        $"{spec.Kind,-32} REFUSED  code={failure.Envelope.Code} "
                        + $"category={failure.Envelope.Category} \"{message}\"");
                    break;
                default:
                    Assert.Fail($"unreachable response for {spec.Kind}");
                    break;
            }
        }

        _output.WriteLine(
            $"SUMMARY handled={served + refused}/35 served={served} typedRefusals={refused} "
            + $"unavailableOrUnknown={unserved.Count}");

        Assert.Equal(35, CommandRegistry.All.Count);
        Assert.Equal(35, served + refused);
        Assert.Empty(unserved);

        // The served half is not a formality: these kinds really mutated durable
        // state through the pipe, so the enumeration above cannot be satisfied by
        // refusals alone.
        Assert.True(served >= 8, $"at least eight kinds complete a real transaction: {served}");
        Assert.True(refused >= 5, $"the remaining kinds answer typed domain refusals: {refused}");
    }

    /// <summary>
    /// BS §76.3: a client that reconnects from a behind cursor receives a replay
    /// plan whose events are contiguous from that cursor, and the client cursor
    /// advances to the durable head. A cursor beyond the durable head is answered
    /// as <c>CURSOR_AHEAD</c> and pauses the cursor instead of inventing a gap.
    /// </summary>
    [RequiresSupervisorPeerPolicyFact]
    public async Task A_reconnect_from_a_behind_cursor_replays_and_an_ahead_cursor_is_marked_stale()
    {
        var repo = IpcContractTests.RepoRoot();
        var supervisorExecutable = SupervisorPeerPolicy.SupervisorExecutable(repo);
        Assert.True(
            File.Exists(supervisorExecutable),
            $"the real supervisor image is absent: run `cargo build -p nirman-supervisor` ({supervisorExecutable})");
        Assert.True(
            SupervisorPeerPolicy.IsUnderBuildRoot(Environment.ProcessPath ?? string.Empty, supervisorExecutable),
            "the supervisor's development peer policy admits this test host");

        using var supervisor = SupervisorProcess.StartDevelopmentFreestanding(supervisorExecutable);
        var record = await SupervisorConnection.ReadDiscoveryRecordAsync(supervisor.DiscoveryRecordPath);
        _installationId = record.InstallationId;

        await using var client = await SupervisorConnection.ConnectAsync(record.PipeName);
        await client.SendHandshakeAsync(SupervisorHandshakeRequest.Create(
            record.InstallationId, UiInstance, UserScope, Project));

        var opened = await client.SendAsync(CommandEnvelope("project.open", CommandPayloads.OpenProject(), "key-replay-open"));
        Assert.IsType<SupervisorResponse.Success>(opened);
        var started = await client.SendAsync(CommandEnvelope(
            "task.start", CommandPayloads.StartTask("replay probe", "task-replay"), "key-replay-start"));
        var start = Assert.IsType<SupervisorResponse.Success>(started);
        var head = start.Envelope.EventRangeOptional?.ToSequence ?? 0;
        Assert.True(head > 0, "the start command committed durable events");

        var behind = new EventReplayCursor { AfterSequence = 0 };
        var replayReply = await client.SendAsync(
            CommandEnvelope("connection.reconnect", behind.CreateReconnectPayload(), "key-replay-behind"));
        var replay = Assert.IsType<SupervisorResponse.Success>(replayReply);
        var summary = ReadSummary(replay.Envelope);
        _output.WriteLine(
            $"behind replay: status={summary.Status} cursor={summary.Cursor} "
            + $"snapshotRevision={summary.SnapshotRevision} advances={summary.AdvancesProjection}");
        Assert.True(summary.AdvancesProjection);
        Assert.Contains(
            summary.Status,
            new[] { SupervisorReplayStatus.Replayed, SupervisorReplayStatus.UpToDate });

        var advanced = behind.CutOver(summary);
        _output.WriteLine($"cursor after cutover: {advanced.AfterSequence} paused={advanced.IsPaused}");
        Assert.False(advanced.IsPaused);
        Assert.Equal(summary.SnapshotRevision, advanced.AfterSequence);
        Assert.True(advanced.AfterSequence > 0, "the cursor advanced past the applied events");

        var ahead = new EventReplayCursor { AfterSequence = advanced.AfterSequence + 100 };
        var aheadReply = await client.SendAsync(
            CommandEnvelope("connection.reconnect", ahead.CreateReconnectPayload(), "key-replay-ahead"));
        SupervisorReplaySummary aheadSummary;
        if (aheadReply is SupervisorResponse.Success aheadSuccess)
        {
            aheadSummary = ReadSummary(aheadSuccess.Envelope);
        }
        else
        {
            var failure = Assert.IsType<SupervisorResponse.Failure>(aheadReply);
            throw new Xunit.Sdk.XunitException(
                "a cursor ahead of the durable head is an accepted replay answer, not "
                + failure.Envelope.Code);
        }

        _output.WriteLine(
            $"ahead replay: status={aheadSummary.Status} cursor={aheadSummary.Cursor} "
            + $"durableHead={aheadSummary.DurableHeadOptional} advances={aheadSummary.AdvancesProjection}");
        Assert.Equal(SupervisorReplayStatus.CursorAhead, aheadSummary.Status);
        Assert.False(aheadSummary.AdvancesProjection);
        Assert.Equal(ReplayRecoveryAction.Resnapshot, aheadSummary.RecoveryActionOptional);

        var stale = ahead.CutOver(aheadSummary);
        Assert.True(stale.IsPaused, "an ahead cursor pauses the projection instead of re-anchoring it");
        Assert.Equal(ahead.AfterSequence, stale.AfterSequence);
    }

    private static SupervisorReplaySummary ReadSummary(UiResponseEnvelope envelope)
    {
        Assert.True(envelope.ResultRefOptional.HasValue, "the reconnect result is present");
        var result = envelope.ResultRefOptional.GetValueOrDefault();
        Assert.True(
            result.TryGetProperty("replay", out var replay),
            "the reconnect result carries its replay plan");
        var summary = SupervisorReplaySummary.TryRead(replay);
        Assert.True(summary is not null, "the replay plan is a complete summary");
        return summary!;
    }

    private UiCommandEnvelope CommandEnvelope(string kind, JsonObject payload, string key) =>
        CommandEnvelope(kind, JsonSerializer.SerializeToElement(payload), key);

    private UiCommandEnvelope CommandEnvelope(string kind, JsonElement payload, string key) =>
        UiCommandEnvelope.Create(
            kind,
            Project,
            payload,
            _installationId,
            UserScope,
            idempotencyKey: key);

    private static Dictionary<string, JsonObject> BuildPayloads(string workspaceRoot)
    {
        var packagingProfile = new JsonObject
        {
            ["packagingProfileId"] = "packaging-1",
            ["apkOrBundle"] = "APK_AND_AAB",
            ["minimumApiLevel"] = 26,
            ["targetApiLevel"] = 34,
        };
        var previewIdentity = new PreviewBuildIdentity(
            TaskId: "task-e2e",
            PreviewRevisionId: "preview-1",
            RequestId: "request-1",
            ProjectRevisionId: "project-rev-1",
            CheckpointId: "checkpoint-1",
            SourceFingerprint: "sha256:source",
            AssetManifestVersion: "assets-1",
            TechnologyPlanVersion: "plan-1",
            AndroidProfile: "API_34_PHONE",
            ArtifactId: "artifact-1",
            ArtifactFingerprint: "sha256:artifact",
            BuildIdentity: "build-1");

        return new Dictionary<string, JsonObject>(StringComparer.Ordinal)
        {
            ["project.open"] = CommandPayloads.OpenProject(),
            ["task.start"] = CommandPayloads.StartTask("build a notes app", "task-e2e"),
            ["task.cancel"] = CommandPayloads.TaskLifecycle("task-cancel"),
            ["task.resume"] = CommandPayloads.TaskLifecycle("task-paused"),
            ["conversation.continue"] = CommandPayloads.ContinueConversation("conversation-absent"),
            ["decision.resolve"] = CommandPayloads.ResolveDecision(
                new DecisionResolution("approval-absent", "sha256:absent", 0, "APPROVE_ONCE")),
            ["workspace.apply_patch"] = CommandPayloads.ApplyWorkspacePatch(
                workspaceRoot, "task-e2e", "note.txt", "world", "nirman"),
            ["validation.run"] = CommandPayloads.RunValidation(
                workspaceRoot, "task-e2e", "nirman-e2e-absent-program", ["--version"]),
            ["artifact.build"] = CommandPayloads.BuildArtifact(
                workspaceRoot, "task-e2e", "app", Path.Combine(workspaceRoot, "absent-gradle.bat"), ["assembleDebug"]),
            ["artifact.export"] = CommandPayloads.ExportArtifact(new ArtifactExportRequest(
                ExportId: "export-1",
                ArtifactId: "artifact-1",
                ArtifactKind: "APK",
                PackagingProfile: packagingProfile,
                SourcePath: Path.Combine(workspaceRoot, "app-debug.apk"),
                DestinationPath: Path.Combine(workspaceRoot, "export", "app-debug.apk"),
                DestinationKind: "LOCAL_WINDOWS_FILESYSTEM",
                SourceArtifactHash: "sha256:artifact",
                SourceRevision: "project-rev-1",
                CheckpointId: "checkpoint-1",
                PolicyDecisionId: "policy-1",
                SigningIdentityBindingId: "signing-1",
                ValidationDecisionId: "validation-1",
                PromotionDecisionId: "promotion-1")),
            ["settings.update_provider"] = CommandPayloads.UpdateProviderProfile(new JsonObject()),
            ["provider.test"] = CommandPayloads.TestProvider(new JsonObject()),
            ["provider.execute"] = CommandPayloads.ExecuteProvider("profile-absent", new JsonObject()),
            ["agent.loop.run"] = CommandPayloads.RunAgentLoop("goal", "task-e2e", "NOT_A_CANONICAL_ROLE"),
            ["worker.task.claim"] = CommandPayloads.ClaimWorkerTask("task-worker", "worker-1"),
            ["android.construction.create"] = CommandPayloads.CreateAndroidConstruction(new JsonObject()),
            ["android.toolchain.preflight"] = CommandPayloads.PreflightAndroidToolchain(),
            ["android.requirements.evaluate"] = CommandPayloads.EvaluateAndroidRequirements(
                new AndroidRequirementRequest()),
            ["android.synthesis.build"] = CommandPayloads.SynthesizeAndroidBuild("task-e2e", workspaceRoot),
            ["android.project.scaffold"] = CommandPayloads.ScaffoldAndroidProject(
                "S-1-5-21-1-2-3-1001", new JsonObject()),
            ["preview.start"] = CommandPayloads.StartPreview(new PreviewStartRequest(previewIdentity)
            {
                WorkspaceRoot = workspaceRoot,
            }),
            ["preview.stop"] = CommandPayloads.StopPreview(new PreviewStopRequest("task-e2e")),
            ["preview.promote"] = CommandPayloads.PromotePreview(new PreviewPromotionRequest(
                "task-e2e", "preview-1", new PromotionEvidenceProfile())),
            ["worker.handoff.submit"] = CommandPayloads.SubmitWorkerHandoff(
                new WorkerHandoffSubmission("handoff-1", "task-worker", "worker-1", 1, 1, 0, "done", 0.5)),
            ["worker.handoff.acknowledge"] = CommandPayloads.AcknowledgeWorkerHandoff(
                new WorkerHandoffAcknowledgement("handoff-1", "REJECTED")),
            ["worker.reconcile"] = CommandPayloads.ReconcileWorker(
                new WorkerReconciliationRequest("task-worker")),
            ["worker.step"] = CommandPayloads.WorkerStep(
                new WorkerStepRequest("task-worker", "worker-1", 1, "implement", "READ")),
            ["task.submit_instruction"] = CommandPayloads.SubmitInstruction("task-e2e", "use a dark theme"),
            ["task.pause"] = CommandPayloads.TaskLifecycle("task-e2e"),
            ["connection.reconnect"] = CommandPayloads.Reconnect(0),
            ["terminal.open"] = CommandPayloads.OpenTerminal("terminal-e2e", "cmd"),
            ["terminal.input"] = CommandPayloads.WriteTerminal("terminal-e2e", "echo nirman"),
            ["terminal.output"] = CommandPayloads.ReadTerminalOutput("terminal-e2e"),
            ["terminal.resize"] = CommandPayloads.ResizeTerminal("terminal-e2e", 100, 30),
            ["terminal.close"] = CommandPayloads.CloseTerminal("terminal-e2e"),
        };
    }

    /// <summary>A real supervisor process with its own per-user data root.</summary>
    private sealed class SupervisorProcess : IDisposable
    {
        private readonly Process _process;
        private readonly string _root;

        private SupervisorProcess(Process process, string root, string discoveryRecordPath)
        {
            _process = process;
            _root = root;
            DiscoveryRecordPath = discoveryRecordPath;
        }

        public string DiscoveryRecordPath { get; }

        /// <summary>The supervisor's operational log of refused connections.</summary>
        public string RefusalLogPath => Path.Combine(
            Path.GetDirectoryName(DiscoveryRecordPath)!, "supervisor-connection-refusals.jsonl");

        /// <summary>
        /// Starts the real supervisor from a copy that lives outside a Cargo
        /// build directory, so its peer policy is
        /// <c>Installed { uiImage: &lt;root&gt;\Nirman.exe }</c>.
        /// </summary>
        public static SupervisorProcess StartInstalled(string tag)
        {
            var repo = IpcContractTests.RepoRoot();
            var source = Path.Combine(repo, "target", "debug", "NirmanSupervisor.exe");
            Assert.True(File.Exists(source), $"the real supervisor image is absent: {source}");
            var root = NewRoot(tag);
            Directory.CreateDirectory(root);
            File.Copy(source, Path.Combine(root, "NirmanSupervisor.exe"));
            return Launch(Path.Combine(root, "NirmanSupervisor.exe"), root);
        }

        /// <summary>
        /// Starts the real supervisor image at its own path, with a per-user data
        /// root under the system temp directory, so the development peer policy
        /// keeps the supervisor's real Cargo build directory.
        /// </summary>
        public static SupervisorProcess StartDevelopmentFreestanding(string supervisorExecutable) =>
            Launch(supervisorExecutable, NewRoot("development"));

        /// <summary>Kills the supervisor and removes its data root.</summary>
        public void Dispose()
        {
            try
            {
                if (!_process.HasExited)
                {
                    _process.Kill(entireProcessTree: true);
                }

                _process.WaitForExit(10_000);
            }
            catch (InvalidOperationException)
            {
                // The process already exited; nothing to stop.
            }
            finally
            {
                _process.Dispose();
                TryDelete(_root);
            }
        }

        private static SupervisorProcess Launch(string executable, string root)
        {
            var arguments = string.Join(
                " ",
                "--db",
                Quote(Path.Combine(root, "state.db")));
            var startInfo = new ProcessStartInfo(executable, arguments)
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                WorkingDirectory = root,
            };
            startInfo.Environment["LOCALAPPDATA"] = Path.Combine(root, "localappdata");
            Directory.CreateDirectory(Path.Combine(root, "localappdata"));
            var process = Process.Start(startInfo)
                ?? throw new InvalidOperationException($"{executable} did not start");
            var recordPath = Path.Combine(root, "localappdata", "Nirman", "supervisor-discovery.json");
            WaitForRecord(process, recordPath);
            return new SupervisorProcess(process, root, recordPath);
        }

        private static string Quote(string value) =>
            value.Contains(' ', StringComparison.Ordinal) ? "\"" + value + "\"" : value;

        private static string NewRoot(string tag) => Path.Combine(
            Path.GetTempPath(),
            "nirman-e2e-d1",
            tag + "-" + Guid.NewGuid().ToString("N"));

        private static void WaitForRecord(Process process, string recordPath)
        {
            var watchdog = Stopwatch.StartNew();
            while (watchdog.Elapsed < TimeSpan.FromSeconds(30))
            {
                if (File.Exists(recordPath))
                {
                    return;
                }

                if (process.HasExited)
                {
                    Assert.Fail(
                        "the supervisor exited before publishing its discovery record with code "
                        + process.ExitCode.ToString(CultureInfo.InvariantCulture)
                        + ": " + process.StandardError.ReadToEnd());
                }

                Thread.Sleep(50);
            }

            Assert.Fail($"the supervisor published no discovery record at {recordPath}");
        }

        private static void TryDelete(string path)
        {
            try
            {
                Directory.Delete(path, recursive: true);
            }
            catch (IOException)
            {
                // A lingering handle keeps the temp directory; it is under %TEMP%.
            }
            catch (UnauthorizedAccessException)
            {
                // Same reasoning: the directory is disposable scratch space.
            }
        }
    }

    /// <summary>A scratch workspace with the one file the patch command edits.</summary>
    private sealed class TempWorkspace : IDisposable
    {
        private TempWorkspace(string root) => Root = root;

        public string Root { get; }

        public static TempWorkspace Create()
        {
            var root = Path.Combine(
                Path.GetTempPath(),
                "nirman-e2e-d1",
                "workspace-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(root);
            File.WriteAllText(Path.Combine(root, "note.txt"), "hello world");
            return new TempWorkspace(root);
        }

        public void Dispose()
        {
            try
            {
                Directory.Delete(Root, recursive: true);
            }
            catch (IOException)
            {
                // Scratch space under %TEMP%.
            }
        }
    }
}
