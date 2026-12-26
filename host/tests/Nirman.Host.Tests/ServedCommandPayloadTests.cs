using System.Text.Json;
using System.Text.Json.Nodes;
using Nirman.App.Presentation;
using Nirman.Ipc;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The eight command payloads whose supervisors now have handlers: each test
/// names every field the handler reads, so a handler that gains a required field
/// fails here instead of failing at runtime with <c>INVALID_PAYLOAD</c>.
/// </summary>
public sealed class ServedCommandPayloadTests
{
    private static readonly PreviewBuildIdentity Identity = new(
        TaskId: "task-1",
        PreviewRevisionId: "preview-7",
        RequestId: "request-7",
        ProjectRevisionId: "project-rev-3",
        CheckpointId: "checkpoint-2",
        SourceFingerprint: "sha256:source",
        AssetManifestVersion: "assets-4",
        TechnologyPlanVersion: "plan-9",
        AndroidProfile: "debug",
        ArtifactId: "artifact-1",
        ArtifactFingerprint: "sha256:artifact",
        BuildIdentity: "build-5");

    [Fact]
    public void A_decision_resolution_carries_the_request_the_bound_action_and_the_revision()
    {
        var payload = CommandPayloads.ResolveDecision(new DecisionResolution(
            "approval-1", "sha256:bound-action", 42, "APPROVE_FOR_SESSION", SessionId: "session-3"));

        AssertRequiredStrings(payload, "requestId", "boundActionHash", "choice", "sessionId");
        AssertNumber(payload, "projectionRevision", 42);
        Assert.Equal("APPROVE_FOR_SESSION", (string?)payload["choice"]);
        Assert.Equal(
            new[] { "APPROVE_ONCE", "APPROVE_FOR_SESSION", "DENY_ONCE", "DENY_TASK", "PAUSE_UNTIL_LATER" },
            DecisionResolution.Choices);
    }

    [Fact]
    public void A_session_scoped_approval_without_a_session_is_refused_locally()
    {
        Assert.Throws<ArgumentException>(() => CommandPayloads.ResolveDecision(
            new DecisionResolution("approval-1", "hash", 1, "APPROVE_FOR_SESSION")));
    }

    [Fact]
    public void A_decision_choice_outside_the_canonical_five_is_refused_locally()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => CommandPayloads.ResolveDecision(
            new DecisionResolution("approval-1", "hash", 1, "MAYBE")));
    }

    [Fact]
    public void A_decision_payload_carries_the_policy_context_when_the_caller_holds_it()
    {
        var payload = CommandPayloads.ResolveDecision(new DecisionResolution(
            "approval-1", "hash", 7, "DENY_ONCE", PolicyContextRef: "policy-ctx-2", PolicyRevision: 5));

        Assert.Equal("policy-ctx-2", (string?)payload["policyContextRef"]);
        AssertNumber(payload, "policyRevision", 5);
        Assert.Null(payload["sessionId"]);
    }

    [Fact]
    public void A_preview_start_payload_carries_the_twelve_required_identity_fields_and_the_workspace_root()
    {
        var payload = CommandPayloads.StartPreview(new PreviewStartRequest(Identity)
        {
            WorkspaceRoot = "C:\\ws",
        });

        AssertRequiredStrings(
            payload,
            "taskId",
            "previewRevisionId",
            "requestId",
            "projectRevisionId",
            "checkpointId",
            "sourceFingerprint",
            "assetManifestVersion",
            "technologyPlanVersion",
            "androidProfile",
            "artifactId",
            "artifactFingerprint",
            "buildIdentity",
            "workspaceRoot");
        Assert.Equal("task-1", (string?)payload["taskId"]);
        Assert.Equal("build-5", (string?)payload["buildIdentity"]);
        Assert.Equal("C:\\ws", (string?)payload["workspaceRoot"]);
    }

    [Fact]
    public void A_preview_start_without_a_workspace_root_is_refused_locally()
    {
        Assert.Throws<ArgumentException>(() =>
            CommandPayloads.StartPreview(new PreviewStartRequest(Identity)));
        Assert.Throws<ArgumentException>(() =>
            CommandPayloads.StartPreview(new PreviewStartRequest(Identity) { WorkspaceRoot = "   " }));
    }

    [Fact]
    public void A_preview_start_payload_carries_the_optional_scoping_it_is_given()
    {
        var payload = CommandPayloads.StartPreview(new PreviewStartRequest(Identity)
        {
            DeviceId = "emulator-5554",
            BuildVariant = "release",
            AndroidApiLevel = 34,
            ContractVersion = "1",
            RequestedMode = "INTERACTIVE",
            SelectedLanguage = "KOTLIN",
            SelectedUiFramework = "COMPOSE",
            WorkspaceRoot = "C:\\ws",
            PolicyDecisionId = "policy-1",
            SchemaVersion = 1,
            ChangedPaths = ["app/Main.kt"],
            RequiredEvidenceKinds = ["INSTRUMENTATION", "SCREENSHOT"],
        });

        Assert.Equal("emulator-5554", (string?)payload["deviceId"]);
        AssertNumber(payload, "androidApiLevel", 34);
        AssertNumber(payload, "schemaVersion", 1);
        Assert.Equal("C:\\ws", (string?)payload["workspaceRoot"]);
        Assert.Equal(new[] { "app/Main.kt" }, Strings(payload, "changedPaths"));
        Assert.Equal(new[] { "INSTRUMENTATION", "SCREENSHOT" }, Strings(payload, "requiredEvidenceKinds"));
    }

    [Fact]
    public void A_preview_stop_payload_carries_the_task_and_an_optional_revision()
    {
        var payload = CommandPayloads.StopPreview(new PreviewStopRequest("task-1", "preview-7"));

        Assert.Equal("task-1", (string?)payload["taskId"]);
        Assert.Equal("preview-7", (string?)payload["previewRevisionId"]);
        Assert.Null(CommandPayloads.StopPreview(new PreviewStopRequest("task-1"))["previewRevisionId"]);
    }

    [Fact]
    public void A_promotion_payload_carries_the_five_category_evidence_profile()
    {
        var payload = CommandPayloads.PromotePreview(new PreviewPromotionRequest(
            "task-1",
            "preview-7",
            new PromotionEvidenceProfile(
                SourceAndAssetIdentity: ["ev-1"],
                BuildAndArtifactHash: ["ev-2"],
                InstallAndLaunch: ["ev-3"],
                InteractionsAndTests: ["ev-4"],
                VisualAccessibilityDiagnostics: ["ev-5"])));

        Assert.Equal("task-1", (string?)payload["taskId"]);
        Assert.Equal("preview-7", (string?)payload["previewRevisionId"]);
        var evidence = Assert.IsType<JsonObject>(payload["requiredEvidence"]);
        Assert.Equal(new[] { "ev-1" }, Strings(evidence, "sourceAndAssetIdentity"));
        Assert.Equal(new[] { "ev-2" }, Strings(evidence, "buildAndArtifactHash"));
        Assert.Equal(new[] { "ev-3" }, Strings(evidence, "installAndLaunch"));
        Assert.Equal(new[] { "ev-4" }, Strings(evidence, "interactionsAndTests"));
        Assert.Equal(new[] { "ev-5" }, Strings(evidence, "visualAccessibilityDiagnostics"));
        Assert.False(new PromotionEvidenceProfile(SourceAndAssetIdentity: ["ev-1"]).IsEmpty);
        Assert.True(new PromotionEvidenceProfile().IsEmpty);
    }

    [Fact]
    public void A_handoff_payload_carries_its_lease_revision_and_watermark()
    {
        var payload = CommandPayloads.SubmitWorkerHandoff(new WorkerHandoffSubmission(
            HandoffId: "handoff-1",
            TaskId: "task-1",
            WorkerRunId: "run-1",
            LeaseEpoch: 4,
            TaskRevision: 12,
            EvidenceWatermark: 30,
            Summary: "implemented the login screen",
            Confidence: 0.8)
        {
            FilesInspected = ["app/Login.kt"],
            FilesChanged = ["app/Login.kt"],
            CommandsRun = ["gradlew assembleDebug"],
            TestsCompleted = ["LoginViewModelTest"],
            EvidenceRefs = ["ev-9"],
            UnresolvedIssues = ["dark theme contrast"],
            Assumptions = ["minSdk 26"],
            RecommendedNextAction = "run validation",
        });

        AssertRequiredStrings(payload, "handoffId", "taskId", "workerRunId", "summary", "recommendedNextAction");
        AssertNumber(payload, "leaseEpoch", 4);
        AssertNumber(payload, "taskRevision", 12);
        AssertNumber(payload, "evidenceWatermark", 30);
        Assert.Equal(0.8, payload["confidence"]!.GetValue<double>(), 3);
        Assert.Equal(new[] { "app/Login.kt" }, Strings(payload, "filesInspected"));
        Assert.Equal(new[] { "gradlew assembleDebug" }, Strings(payload, "commandsRun"));
        Assert.Equal(new[] { "LoginViewModelTest" }, Strings(payload, "testsCompleted"));
        Assert.Equal(new[] { "ev-9" }, Strings(payload, "evidenceRefs"));
        Assert.Equal(new[] { "dark theme contrast" }, Strings(payload, "unresolvedIssues"));
        Assert.Equal(new[] { "minSdk 26" }, Strings(payload, "assumptions"));
    }

    [Fact]
    public void A_handoff_confidence_outside_zero_to_one_is_refused_locally()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => CommandPayloads.SubmitWorkerHandoff(
            new WorkerHandoffSubmission("h", "t", "r", 1, 1, 1, "s", 1.5)));
    }

    [Fact]
    public void An_acknowledgement_payload_carries_the_handoff_and_its_decision()
    {
        var payload = CommandPayloads.AcknowledgeWorkerHandoff(
            new WorkerHandoffAcknowledgement("handoff-1", "ACCEPTED")
            {
                WorkerRunId = "run-1",
                AcknowledgedBy = "orchestrator",
                Notes = "meets the bar",
            });

        AssertRequiredStrings(payload, "handoffId", "decision", "workerRunId", "acknowledgedBy", "notes");
        Assert.Equal(new[] { "ACCEPTED", "REJECTED" }, WorkerHandoffAcknowledgement.Decisions);
    }

    [Fact]
    public void An_acknowledgement_decision_outside_accepted_or_rejected_is_refused_locally()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => CommandPayloads.AcknowledgeWorkerHandoff(
            new WorkerHandoffAcknowledgement("handoff-1", "MAYBE")));
    }

    [Fact]
    public void A_reconciliation_payload_carries_the_task_and_optional_attempt_facts()
    {
        var payload = CommandPayloads.ReconcileWorker(new WorkerReconciliationRequest("task-1")
        {
            WorkerRunId = "run-1",
            ObservedProcessId = 4821,
        });

        Assert.Equal("task-1", (string?)payload["taskId"]);
        Assert.Equal("run-1", (string?)payload["workerRunId"]);
        AssertNumber(payload, "observedProcessId", 4821);
        Assert.Null(CommandPayloads.ReconcileWorker(new WorkerReconciliationRequest("task-1"))["observedProcessId"]);
    }

    [Fact]
    public void A_worker_step_payload_carries_the_attempt_the_epoch_and_the_capability()
    {
        var payload = CommandPayloads.WorkerStep(new WorkerStepRequest(
            "task-1", "run-1", LeaseEpoch: 4, Stage: "implement", Capability: "MUTATE")
        {
            EvidenceRefs = ["ev-1"],
            PreviewRevisionId = "preview-7",
        });

        AssertRequiredStrings(payload, "taskId", "workerRunId", "stage", "capability", "previewRevisionId");
        AssertNumber(payload, "leaseEpoch", 4);
        Assert.Equal(new[] { "ev-1" }, Strings(payload, "evidenceRefs"));
        Assert.Equal(new[] { "READ", "PLAN", "MUTATE", "TEST", "DEVICE" }, WorkerStepRequest.Capabilities);
    }

    [Fact]
    public void A_worker_step_capability_outside_the_canonical_five_is_refused_locally()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => CommandPayloads.WorkerStep(
            new WorkerStepRequest("task-1", "run-1", 1, "implement", "DELETE")));
    }

    [Fact]
    public void Every_served_payload_builds_into_a_draft_carrying_the_registry_contract()
    {
        var identity = new SupervisorClientIdentity
        {
            InstallationId = "install-1",
            UserScope = "user-S-1",
            UiInstanceId = "ui-1",
        };
        var payloads = new (string Kind, JsonObject Payload)[]
        {
            ("decision.resolve", CommandPayloads.ResolveDecision(
                new DecisionResolution("approval-1", "hash", 1, "APPROVE_ONCE"))),
            ("preview.start", CommandPayloads.StartPreview(
                new PreviewStartRequest(Identity) { WorkspaceRoot = "C:\\ws" })),
            ("preview.stop", CommandPayloads.StopPreview(new PreviewStopRequest("task-1"))),
            ("preview.promote", CommandPayloads.PromotePreview(
                new PreviewPromotionRequest("task-1", "preview-7", new PromotionEvidenceProfile()))),
            ("worker.handoff.submit", CommandPayloads.SubmitWorkerHandoff(
                new WorkerHandoffSubmission("h", "t", "r", 1, 1, 1, "s", 0.5))),
            ("worker.handoff.acknowledge", CommandPayloads.AcknowledgeWorkerHandoff(
                new WorkerHandoffAcknowledgement("h", "REJECTED"))),
            ("worker.reconcile", CommandPayloads.ReconcileWorker(new WorkerReconciliationRequest("task-1"))),
            ("worker.step", CommandPayloads.WorkerStep(new WorkerStepRequest("t", "r", 1, "s", "READ"))),
        };

        foreach (var (kind, payload) in payloads)
        {
            Assert.True(CommandAvailabilityCatalog.IsServable(kind), kind);
            var draft = SupervisorCommandEnvelopes.Create(
                identity, kind, "proj-1", JsonSerializer.SerializeToElement(payload), idempotencyKey: "key-" + kind);

            Assert.Equal(kind, draft.CommandKind);
            Assert.True(draft.IsServable);
            Assert.Equal(payload.Count, draft.Envelope.Payload.EnumerateObject().Count());
        }
    }

    private static void AssertRequiredStrings(JsonObject payload, params string[] fields)
    {
        foreach (var field in fields)
        {
            var value = payload[field];
            Assert.True(value is JsonValue, $"{field} is present");
            Assert.False(string.IsNullOrWhiteSpace((string?)value), $"{field} is a non-empty string");
        }
    }

    private static void AssertNumber(JsonObject payload, string field, ulong expected)
    {
        var value = payload[field];
        Assert.True(value is JsonValue, $"{field} is present");
        // The payload holds the narrowest integer type the caller supplied, so
        // the assertion compares the JSON number rather than a CLR cast.
        Assert.Equal(
            expected,
            ulong.Parse(value!.ToJsonString(), System.Globalization.CultureInfo.InvariantCulture));
    }

    private static string[] Strings(JsonObject payload, string field) =>
        [.. Assert.IsType<JsonArray>(payload[field]).Select(node => (string?)node ?? string.Empty)];
}
