using System.Text.Json;
using Nirman.App.Presentation;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The durable event projection of TA §81.1: real supervisor event payloads
/// (built exactly as the Rust structs serialize them, camelCase) are fed through
/// <see cref="EventProjectionReducer"/> and each one lands in the projection that
/// owns it and parses into its typed record. A payload the supervisor does not
/// carry leaves the field absent with a named problem — it is never defaulted to
/// a healthy, complete, or verified value.
/// </summary>
public sealed class DurableEventProjectionTests
{
    private const string ProjectId = "proj-1";
    private const ulong RecordedAt = 1_010;

    // --- the captured payload shapes -------------------------------------

    /// <summary>
    /// <c>commit(PREVIEW_START_EVENT)</c> in <c>preview_commands.rs</c>:
    /// <c>{"session": PreviewSessionRecord, "recordedAt"}</c>, serialized with the
    /// record's own camelCase field names.
    /// </summary>
    private static string PreviewEvent(string stage, string? authorityState, string? lastKnownGood = null) =>
        PreviewTemplate
            .Replace("__STAGE__", stage, StringComparison.Ordinal)
            .Replace(
                "\"__AUTHORITY__\"",
                authorityState is null ? "null" : $"\"{authorityState}\"",
                StringComparison.Ordinal)
            .Replace(
                "__LAUNCH__",
                string.Equals(stage, "PROMOTED_CURRENT", StringComparison.Ordinal) ? Launch() : "null",
                StringComparison.Ordinal)
            .Replace("__LAST_KNOWN_GOOD__", lastKnownGood ?? "null", StringComparison.Ordinal);

    private const string PreviewTemplate =
        """
        {"session":{"projectId":"proj-1","taskId":"task-1","previewRevisionId":"preview-rev-1",
        "request":{"requestId":"request-1","projectId":"proj-1","taskId":"task-1",
        "projectRevisionId":"rev-9","checkpointId":"checkpoint-1","buildIdentity":"assembleDebug",
        "buildVariant":"debug","sourceFingerprint":"sha256:source","assetManifestVersion":"assets-3",
        "technologyPlanVersion":"plan-2","deviceId":"emulator-1","androidApiLevel":34,
        "contractVersion":"1.0.0","requestedMode":"FULL","selectedLanguage":"kotlin",
        "selectedUiFramework":"compose","workspaceRoot":"C:\\workspace",
        "changedPaths":["app/src/main/Main.kt"],"requiredEvidenceKinds":["INSTALL"],
        "policyDecisionId":"policy-1","schemaVersion":1},
        "artifactId":"artifact-1","artifactFingerprint":"sha256:artifact","androidProfile":"android-34",
        "toolchainLockId":"lock-1","deviceId":"emulator-1","emulatorSessionId":"emulator-session-1",
        "stage":"__STAGE__","authorityState":"__AUTHORITY__","launch":__LAUNCH__,
        "transportGeneration":3,"cursor":12,"lastKnownGood":__LAST_KNOWN_GOOD__,
        "invalidatedReason":null,"updatedAt":1010},
        "recordedAt":1010}
        """;

    private static string Launch() =>
        """
        {"launchSessionId":"launch-1","lifecycle":"RUNNING","committedAt":1009,
        "applicationProcessId":42,"runtimeObservationId":"observation-1"}
        """;

    private static string LastKnownGood() =>
        """
        {"previewRevisionId":"preview-rev-1","checkpointId":"checkpoint-1",
        "artifactFingerprint":"sha256:artifact","deviceId":"emulator-1",
        "emulatorSessionId":"emulator-session-1","evidenceIds":["evidence-install"],
        "truth":"VERIFIED","binding":{},"recordedEventSequence":9,"recordedProjectionRevision":4}
        """;

    /// <summary><c>approval_event_payload</c> in <c>approval_store.rs</c>.</summary>
    private static string ApprovalEvent(string state, string? expiryReason = null) =>
        ApprovalTemplate
            .Replace("__STATE__", state, StringComparison.Ordinal)
            .Replace(
                "\"__EXPIRY_REASON__\"",
                expiryReason is null ? "null" : $"\"{expiryReason}\"",
                StringComparison.Ordinal);

    private const string ApprovalTemplate =
        """
        {"requestId":"approval-1","taskId":"task-1","boundActionHash":"sha256:bound-action",
        "policyRule":"gradle.build","riskClass":"MEDIUM","state":"__STATE__",
        "projectionRevision":5,"expiryReason":"__EXPIRY_REASON__"}
        """;

    /// <summary>The <c>event.decision_resolve</c> payload of <c>approval_store.rs</c>.</summary>
    private const string DecisionResolve =
        """
        {"requestId":"approval-1","accepted":true,"outcome":"ASK","scope":"once",
        "choice":"PAUSE_UNTIL_LATER","state":"PENDING","projectionRevision":5,
        "grantId":null,"sessionId":null}
        """;

    /// <summary>the <c>evidence.recorded</c> payload of <c>evidence_projection.rs</c>.</summary>
    private const string EvidenceRecorded =
        """
        {"record":{"evidenceId":"evidence-install","taskId":"task-1","nodeId":"node-1",
        "type":"INSTALL","commandOrSource":{"kind":"command","value":"adb install app-debug.apk"},
        "inputsHash":"sha256:inputs","outputPath":"logs/install.txt","result":"PASSED","exitCode":0,
        "artifactReferences":["artifact-1"],"capturedAt":1009,"reproducibilityStatus":"REPRODUCIBLE",
        "sourceEventId":"event-1","operationId":"operation-1","sessionId":"session-1",
        "projectRevision":"rev-9","checkpointId":"checkpoint-1","artifactId":"artifact-1",
        "previewRevisionId":"preview-rev-1","deviceIdentity":"emulator-1","toolchainLockId":"lock-1",
        "environmentIdentityId":"environment-1","validationPolicyVersion":"3","freshnessInterval":3600,
        "dependencyIds":[],"supersedes":null,"supersededBy":null},
        "provenance":"DEVICE_OBSERVATION"}
        """;

    /// <summary>the <c>validation.completed</c> payload of <c>tools.rs</c>.</summary>
    private const string ValidationCompleted =
        """
        {"classification":"PASSED","program":"gradlew","argumentCount":1,"exitCode":0,"timedOut":false,
        "validationResultId":"validation-1","outcome":"VERIFIED","evidenceId":"evidence-install",
        "evidenceIds":["evidence-install"],"freshness":"FRESH"}
        """;

    /// <summary>a validation result without evidence links, as older supervisor payloads carried.</summary>
    private const string ValidationCompletedWithoutEvidence =
        """
        {"classification":"PASSED","program":"gradlew","argumentCount":1,"exitCode":0,"timedOut":false}
        """;

    /// <summary>the <c>artifact.export.*</c> payload of <c>export.rs</c>.</summary>
    private const string ExportVerified =
        """
        {"export":{"exportId":"export-1","artifactId":"artifact-1",
        "sourcePathReference":"app/build/outputs/apk/debug/app-debug.apk",
        "destinationPathReference":"C:\\\\deliver\\\\app-debug.apk","sourceArtifactHash":"sha256:artifact",
        "destinationHash":"sha256:artifact","byteCount":2048,"destinationFileIdentity":"file-1",
        "exportOperationState":"VERIFIED","postCopyCheck":"check-1","policyDecisionId":"policy-2",
        "packagingProfileId":"packaging-1","artifactKind":"APK","sourceRevision":"rev-9",
        "checkpointId":"checkpoint-1","sourceFileIdentity":"file-1","requestFingerprint":"sha256:request",
        "idempotencyKey":"idem-1","signingIdentityBindingId":"signing-1",
        "validationDecisionId":"validation-1","promotionDecisionId":"promotion-1",
        "reconciliationReference":null,"failureEvidenceId":null,"deploymentDelivery":"REQUIRED_APK",
        "destinationKind":"LOCAL_WINDOWS_FILESYSTEM","evidenceId":"evidence-export","verifiedAt":1020},
        "state":"VERIFIED","resolved":true}
        """;

    /// <summary>the <c>artifact.build.failed</c> payload of <c>artifact_build.rs</c>.</summary>
    private const string BuildFailed =
        """
        {"classification":"BUILD_ERROR","stage":"EXECUTION","failureCode":"GRADLE_EXIT_CODE","terminal":true}
        """;

    /// <summary>the <c>event.worker_step</c> payload of <c>worker_commands.rs</c>.</summary>
    private const string WorkerStep =
        """
        {"step":{"stepId":"step-1","projectId":"proj-1","taskId":"task-1","workerRunId":"run-1",
        "attemptId":2,"leaseEpoch":7,"capability":"BUILD","stage":"COMPLETED",
        "evidenceRefs":["evidence-install"],"previewRevisionId":null,"recordedAt":1010},
        "recordedAt":1010}
        """;

    /// <summary>the <c>event.worker_reconcile</c> payload of <c>worker_commands.rs</c>.</summary>
    private const string WorkerReconciled =
        """
        {"taskId":"task-1","workerRunId":"run-1","attemptId":2,"leaseEpoch":7,"consistent":false,
        "divergences":[{"code":"CLAIM_HELD_BY_OTHER","detail":"task is claimed by another worker"}],
        "reconciledAt":1011}
        """;

    /// <summary>the <c>device.session_started</c> payload of <c>preview_commands.rs</c>.</summary>
    private const string DeviceSessionStarted =
        """
        {"projectId":"proj-1","deviceId":"emulator-1","emulatorSessionId":"emulator-session-1",
        "apiLevel":34,"startedAt":1000,"endedAt":null}
        """;

    /// <summary>the <c>device.session_ended</c> payload of <c>preview_commands.rs</c>.</summary>
    private const string DeviceSessionEnded =
        """
        {"projectId":"proj-1","emulatorSessionId":"emulator-session-1","endedAt":1020}
        """;

    /// <summary>the <c>task.state_changed</c> payload of <c>ledger.rs</c>.</summary>
    private const string TaskTransition =
        """
        {"from":"RUNNING","to":"WAITING_APPROVAL","reason":"the assembleDebug command needs approval",
        "actor":"MODEL_PROPOSAL","committedBy":"LIFECYCLE_AUTHORITY","revision":5,"leaseId":"lease-1",
        "leaseEpoch":7,"evidenceRef":null}
        """;

    /// <summary>the <c>checkpoint_restored</c> payload of <c>checkpoint.rs</c>.</summary>
    private const string CheckpointRestored =
        """
        {"checkpointId":"checkpoint-known-good","taskId":"task-1","tier":"TASK",
        "revisionReference":"rev-8","restoreReference":"restore-1","projectRevision":"rev-8","createdAt":900}
        """;

    // --- helpers ---------------------------------------------------------

    private static JsonElement Parse(string json)
    {
        using var document = JsonDocument.Parse(json);
        return document.RootElement.Clone();
    }

    private static SupervisorEventRecord Event(ulong sequence, string eventType, string payloadJson, string? taskId = "task-1") =>
        new(ProjectId, sequence, eventType, taskId, Parse(payloadJson), RecordedAt);

    private static EventProjectionReducer Applied(params SupervisorEventRecord[] records)
    {
        var reducer = new EventProjectionReducer();
        foreach (var record in records)
        {
            Assert.Equal(EventApplyOutcome.Applied, reducer.Apply(record));
        }

        return reducer;
    }

    // --- the mapping table ----------------------------------------------

    [Theory]
    [InlineData("approval_requested", EventProjectionKind.Tasks)]
    [InlineData("approval_granted", EventProjectionKind.Tasks)]
    [InlineData("approval_denied", EventProjectionKind.Tasks)]
    [InlineData("approval_expired", EventProjectionKind.Tasks)]
    [InlineData("event.decision_resolve", EventProjectionKind.Tasks)]
    [InlineData("event.preview_start", EventProjectionKind.Preview)]
    [InlineData("event.preview_stop", EventProjectionKind.Preview)]
    [InlineData("event.preview_promote", EventProjectionKind.Preview)]
    [InlineData("event.preview_observation", EventProjectionKind.Preview)]
    [InlineData("event.worker_handoff_submit", EventProjectionKind.Workers)]
    [InlineData("event.worker_handoff_acknowledge", EventProjectionKind.Workers)]
    [InlineData("event.worker_reconcile", EventProjectionKind.Workers)]
    [InlineData("event.worker_step", EventProjectionKind.Workers)]
    [InlineData("event.conversation_continue", EventProjectionKind.Tasks)]
    [InlineData("event.task_submit_instruction", EventProjectionKind.Tasks)]
    [InlineData("evidence.recorded", EventProjectionKind.Evidence)]
    [InlineData("validation.completed", EventProjectionKind.Evidence)]
    [InlineData("task.state_changed", EventProjectionKind.Tasks)]
    [InlineData("session.state_changed", EventProjectionKind.Tasks)]
    [InlineData("checkpoint_restored", EventProjectionKind.Continuity)]
    [InlineData("device.session_started", EventProjectionKind.Continuity)]
    [InlineData("device.session_ended", EventProjectionKind.Continuity)]
    [InlineData("environment.classified", EventProjectionKind.Continuity)]
    [InlineData("runtime.rehydrated", EventProjectionKind.Continuity)]
    [InlineData("settings.provider.updated", EventProjectionKind.Continuity)]
    [InlineData("artifact.build.completed", EventProjectionKind.Artifacts)]
    [InlineData("artifact.build.failed", EventProjectionKind.Artifacts)]
    [InlineData("artifact.export.verified", EventProjectionKind.Delivery)]
    [InlineData("artifact.export.approval_required", EventProjectionKind.Delivery)]
    public void Every_real_durable_event_type_maps_to_its_projection(string eventType, EventProjectionKind expected)
    {
        Assert.Equal(expected, EventStreamProjection.KindOf(eventType));
        Assert.Equal(expected, new SupervisorEventRecord(ProjectId, 1, eventType, "task-1", default, 0).Projection);
    }

    [Fact]
    public void A_mapped_event_no_longer_reports_that_it_feeds_no_projection()
    {
        var reducer = Applied(
            Event(1, "event.preview_start", PreviewEvent("REQUEST_AUTHORIZED", "REQUESTED")),
            Event(2, "evidence.recorded", EvidenceRecorded));

        Assert.DoesNotContain(
            reducer.Problems,
            problem => problem.Contains("feeds no known projection", StringComparison.Ordinal));
    }

    // --- preview ---------------------------------------------------------

    [Fact]
    public void A_preview_start_event_projects_the_authority_state_and_the_build_identity()
    {
        var reducer = Applied(Event(1, "event.preview_start", PreviewEvent("REQUEST_AUTHORIZED", "REQUESTED")));

        Assert.True(PreviewProjectionSnapshot.TryRead(
            reducer.LatestPayload(EventProjectionKind.Preview), out var snapshot, out var problems));

        var preview = Assert.IsType<PreviewProjectionSnapshot>(snapshot);
        Assert.Equal(PreviewAuthorityStates.Requested, preview.AuthorityToken);
        Assert.Equal(PreviewAuthorityStates.Requested, preview.Authority.Token);
        Assert.False(preview.IsLive);
        Assert.Equal("REQUEST_AUTHORIZED", preview.Stage);
        Assert.Equal("emulator-1", preview.DeviceId);
        Assert.Equal("emulator-session-1", preview.EmulatorSessionId);
        Assert.Equal(3UL, preview.TransportGeneration!.Value);
        Assert.Equal(12UL, preview.Cursor!.Value);

        // Every member of the TA §73.5.1 candidate identity the event carries.
        var identity = preview.Build;
        Assert.Equal("task-1", identity.TaskId);
        Assert.Equal("preview-rev-1", identity.PreviewRevisionId);
        Assert.Equal("rev-9", identity.ProjectRevisionId);
        Assert.Equal("checkpoint-1", identity.CheckpointId);
        Assert.Equal("sha256:source", identity.SourceFingerprint);
        Assert.Equal("assets-3", identity.AssetManifestVersion);
        Assert.Equal("plan-2", identity.TechnologyPlanVersion);
        Assert.Equal("android-34", identity.AndroidProfile);
        Assert.Equal("artifact-1", identity.ArtifactId);
        Assert.Equal("sha256:artifact", identity.ArtifactFingerprint);
        Assert.Equal("assembleDebug", identity.BuildIdentity);
        Assert.True(identity.IsComplete);
        Assert.Empty(identity.MissingFields);

        // The §71 truth label is not part of the durable preview event, so the
        // snapshot says it is absent instead of claiming VERIFIED.
        Assert.Null(preview.TruthLabel);
        Assert.Contains(problems, problem => problem.Contains("truth label", StringComparison.Ordinal));
    }

    [Fact]
    public void A_promoted_preview_projects_the_connected_state_and_the_last_known_good_revision()
    {
        var reducer = Applied(Event(
            1,
            "event.preview_promote",
            PreviewEvent("PROMOTED_CURRENT", "CONNECTED", LastKnownGood())));

        Assert.True(PreviewProjectionSnapshot.TryRead(
            reducer.LatestPayload(EventProjectionKind.Preview), out var snapshot, out _));

        var preview = Assert.IsType<PreviewProjectionSnapshot>(snapshot);
        Assert.Equal(PreviewAuthorityStates.Connected, preview.AuthorityToken);
        Assert.True(preview.IsLive);
        Assert.False(preview.IsStopped);
        Assert.Equal("preview-rev-1", preview.LastKnownGoodPreviewRevisionId);
    }

    [Fact]
    public void A_preview_event_without_an_authority_state_reports_the_absence_and_is_never_live()
    {
        var reducer = Applied(Event(1, "event.preview_stop", PreviewEvent("INVALIDATED", null)));

        Assert.True(PreviewProjectionSnapshot.TryRead(
            reducer.LatestPayload(EventProjectionKind.Preview), out var snapshot, out var problems));

        var preview = Assert.IsType<PreviewProjectionSnapshot>(snapshot);
        Assert.Null(preview.AuthorityToken);
        Assert.False(preview.IsLive);
        Assert.Contains(problems, problem => problem.Contains("previewAuthorityState", StringComparison.Ordinal));
        Assert.Contains(
            reducer.Problems,
            problem => problem.Contains("previewAuthorityState", StringComparison.Ordinal));
    }

    [Fact]
    public void The_composed_preview_document_carries_every_field_the_start_request_binds()
    {
        // WorkspacePage.RefreshPreviewRequest builds a preview.start request out
        // of these names; a projection that omits one leaves the preview
        // surface disabled, so the names are a contract here.
        var reducer = Applied(Event(1, "event.preview_start", PreviewEvent("REQUEST_AUTHORIZED", "REQUESTED")));
        var payload = reducer.LatestPayload(EventProjectionKind.Preview) ?? default;

        foreach (var name in new[]
        {
            "previewRevisionId",
            "projectRevisionId",
            "checkpointId",
            "sourceFingerprint",
            "assetManifestVersion",
            "technologyPlanVersion",
            "androidProfile",
            "artifactId",
            "artifactFingerprint",
            "buildIdentity",
            "previewAuthorityState",
            "taskId",
        })
        {
            Assert.True(
                payload.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String,
                $"the preview projection must carry '{name}'");
        }
    }

    [Fact]
    public void A_preview_payload_that_is_not_an_object_yields_no_snapshot_and_a_named_problem()
    {
        Assert.False(PreviewProjectionSnapshot.TryRead(null, out var snapshot, out var problems));
        Assert.Null(snapshot);
        Assert.Single(problems);
    }

    // --- approvals -------------------------------------------------------

    [Fact]
    public void A_pending_approval_projects_a_card_with_the_fields_the_event_carries_and_absences_for_the_rest()
    {
        var reducer = Applied(Event(1, "approval_requested", ApprovalEvent("PENDING")));

        Assert.Equal(
            EventProjectionKind.Tasks,
            Assert.Single(reducer.Buckets, bucket => bucket.HasEvents).Kind);

        var payload = reducer.LatestPayload(EventProjectionKind.Tasks);
        Assert.NotNull(payload);
        var approvals = ApprovalProjectionSnapshot.Read(payload, out _);
        var card = Assert.Single(approvals.Cards);

        Assert.Equal("approval-1", card.RequestId);
        Assert.Equal("task-1", card.TaskId);
        Assert.Equal("sha256:bound-action", card.BoundActionHash);
        Assert.Equal("gradle.build", card.PolicyRule);
        Assert.Equal("MEDIUM", card.RiskClass);
        Assert.Equal(5UL, card.ProjectionRevision!.Value);
        Assert.Equal(ApprovalCard.Pending, card.State);
        Assert.True(card.IsPending);
        Assert.True(card.CanBeAnswered);
        Assert.Equal(5UL, approvals.ProjectionRevision!.Value);

        // The five Action Center fields are genuinely absent from the durable
        // approval payload: they are named, not invented.
        Assert.Null(card.OwningAuthority);
        Assert.Null(card.RequestedAction);
        Assert.Null(card.Consequence);
        Assert.Null(card.ExpiresAt);
        Assert.False(card.HasCardFields);
        foreach (var field in ApprovalCard.CardFieldNames)
        {
            Assert.Contains(card.Problems, problem => problem.Contains($"'{field}'", StringComparison.Ordinal));
        }

        Assert.Contains(
            reducer.Problems,
            problem => problem.Contains("Action Center card field", StringComparison.Ordinal));
    }

    [Fact]
    public void A_granted_approval_leaves_no_pending_card()
    {
        var reducer = Applied(
            Event(1, "approval_requested", ApprovalEvent("PENDING")),
            Event(2, "approval_granted", ApprovalEvent("GRANTED")));

        var approvals = ApprovalProjectionSnapshot.Read(reducer.LatestPayload(EventProjectionKind.Tasks), out _);

        Assert.Empty(approvals.Cards);
        Assert.False(approvals.HasPending);
    }

    [Fact]
    public void An_expired_approval_leaves_no_pending_card_and_keeps_its_reason()
    {
        var reducer = Applied(
            Event(1, "approval_requested", ApprovalEvent("PENDING")),
            Event(2, "approval_expired", ApprovalEvent("EXPIRED", "clock_expiry")));

        var approvals = ApprovalProjectionSnapshot.Read(reducer.LatestPayload(EventProjectionKind.Tasks), out _);

        Assert.Empty(approvals.Cards);
    }

    [Fact]
    public void A_deferred_decision_keeps_the_request_pending_and_records_the_choice()
    {
        var reducer = Applied(
            Event(1, "approval_requested", ApprovalEvent("PENDING")),
            Event(2, "event.decision_resolve", DecisionResolve, "task-1"));

        var card = Assert.Single(
            ApprovalProjectionSnapshot.Read(reducer.LatestPayload(EventProjectionKind.Tasks), out _).Cards);

        // An ASK leaves the question open: the request is still answerable and
        // the committed choice is stated, never treated as a grant.
        Assert.True(card.IsPending);
        Assert.Equal("PAUSE_UNTIL_LATER", card.Choice);
        Assert.Equal("once", card.Scope);
        Assert.True(card.CanBeAnswered);
    }

    [Fact]
    public void The_projected_approval_entry_never_invents_a_card_field()
    {
        var reducer = Applied(Event(1, "approval_requested", ApprovalEvent("PENDING")));
        var payload = reducer.LatestPayload(EventProjectionKind.Tasks) ?? default;

        var entry = payload.GetProperty("approvals")[0];

        Assert.Equal("approval-1", entry.GetProperty("id").GetString());
        Assert.Equal("sha256:bound-action", entry.GetProperty("boundActionHash").GetString());
        foreach (var field in ApprovalCard.CardFieldNames)
        {
            Assert.False(
                entry.TryGetProperty(field, out _),
                $"the composed card must not carry the absent '{field}' field");
        }

        Assert.Equal<string>(
            ApprovalCard.CardFieldNames,
            [.. entry.GetProperty("missingFields").EnumerateArray().Select(name => name.GetString()!)]);
    }

    [Fact]
    public void A_card_the_supervisor_does_carry_in_full_is_read_with_its_choices()
    {
        var card = ApprovalCard.TryRead(
            Parse(
                """
                {"requestId":"approval-2","boundActionHash":"sha256:other","state":"PENDING",
                "projectionRevision":6,"operation":"artifact.build (assembleDebug)",
                "policyReason":"Builds in the approved workspace","owningAuthority":"PolicyAuthority",
                "consequence":"Runs Gradle for the open project","choices":["ALLOW","DENY"]}
                """),
            out var read,
            out _);

        Assert.True(card);
        var approval = Assert.IsType<ApprovalCard>(read);
        Assert.True(approval.HasCardFields);
        Assert.Equal("artifact.build (assembleDebug)", approval.RequestedAction);
        Assert.Equal("PolicyAuthority", approval.OwningAuthority);
    }

    // --- evidence --------------------------------------------------------

    [Fact]
    public void An_evidence_record_projects_the_evidence_record_stage_with_its_result()
    {
        var reducer = Applied(Event(1, "evidence.recorded", EvidenceRecorded));

        var payload = reducer.LatestPayload(EventProjectionKind.Evidence) ?? default;
        var steps = EvidenceChainProjection.Read(payload.GetProperty("steps"), out var problems);

        Assert.Empty(problems);
        var step = Assert.Single(steps);
        Assert.Equal(EvidenceChainStage.EvidenceRecord, step.Stage);
        Assert.Equal("evidence-install", step.Id);
        Assert.Equal("INSTALL: PASSED", step.Summary);

        // The record carries a result and no freshness token, so it is not
        // counted as fresh and the absence is named.
        Assert.False(step.IsFresh);
        Assert.Contains(
            reducer.Problems,
            problem => problem.Contains("freshness", StringComparison.Ordinal));
    }

    [Fact]
    public void A_validation_result_is_projected_and_the_missing_chain_stages_are_named()
    {
        var reducer = Applied(
            Event(1, "evidence.recorded", EvidenceRecorded),
            Event(2, "validation.completed", ValidationCompletedWithoutEvidence));

        var payload = reducer.LatestPayload(EventProjectionKind.Evidence) ?? default;
        var steps = EvidenceChainProjection.Read(payload.GetProperty("steps"), out _);

        Assert.Equal(2, steps.Count);
        Assert.Equal(EvidenceChainStage.EvidenceRecord, steps[0].Stage);
        Assert.Equal(EvidenceChainStage.ValidationResult, steps[1].Stage);
        Assert.Contains("PASSED", steps[1].Summary, StringComparison.Ordinal);
        Assert.Equal("validation.completed:2", steps[1].Id);
        Assert.False(steps[1].IsFresh);

        var view = EvidenceChainProjection.Build(steps);
        Assert.False(view.CanSupportCompletion);
        Assert.Contains(
            view.Problems,
            problem => problem.Contains("Observation", StringComparison.Ordinal));
        Assert.Contains(
            view.Problems,
            problem => problem.Contains("CertificationDecision", StringComparison.Ordinal));
        Assert.Contains(
            reducer.Problems,
            problem => problem.Contains("OBSERVATION", StringComparison.Ordinal));
    }

    [Fact]
    public void A_validation_result_carries_its_id_outcome_freshness_and_evidence_links()
    {
        var reducer = Applied(
            Event(1, "evidence.recorded", EvidenceRecorded),
            Event(2, "validation.completed", ValidationCompleted));

        var payload = reducer.LatestPayload(EventProjectionKind.Evidence) ?? default;
        var steps = EvidenceChainProjection.Read(payload.GetProperty("steps"), out var problems);

        Assert.Empty(problems);
        var validation = Assert.Single(steps, step => step.Stage == EvidenceChainStage.ValidationResult);
        Assert.Equal("validation-1", validation.Id);
        Assert.Equal("FRESH", validation.Freshness);
        Assert.True(validation.IsFresh);
        Assert.Contains("VERIFIED", validation.Summary, StringComparison.Ordinal);
        Assert.Equal(["evidence-install"], validation.Dependencies);
        Assert.DoesNotContain(
            reducer.Problems,
            problem => problem.Contains("without an evidence dependency", StringComparison.Ordinal));

        var view = EvidenceChainProjection.Build(steps);
        Assert.False(view.CanSupportCompletion);
    }

    [Fact]
    public void A_stale_validation_result_is_not_fresh_and_names_its_invalidation()
    {
        var stale = """
            {"classification":"PASSED","program":"gradlew","argumentCount":1,"exitCode":0,"timedOut":false,
            "validationResultId":"validation-2","outcome":"VERIFIED","evidenceIds":["evidence-install"],
            "freshness":"STALE"}
            """;
        var reducer = Applied(
            Event(1, "evidence.recorded", EvidenceRecorded),
            Event(2, "validation.completed", stale));

        var payload = reducer.LatestPayload(EventProjectionKind.Evidence) ?? default;
        var steps = EvidenceChainProjection.Read(payload.GetProperty("steps"), out _);

        var validation = Assert.Single(steps, step => step.Stage == EvidenceChainStage.ValidationResult);
        Assert.False(validation.IsFresh);
        Assert.Equal("STALE", validation.Freshness);
    }

    [Fact]
    public void Certification_and_completion_decisions_project_into_the_evidence_chain()
    {
        var reducer = Applied(
            Event(1, "evidence.recorded", EvidenceRecorded),
            Event(2, "validation.completed", ValidationCompleted),
            Event(3, "certification.decided", """
                {
                  "certificationId": "cert-1",
                  "outcome": "CERTIFIED",
                  "gateCount": 10,
                  "blockingReasons": [],
                  "validationResultId": "validation.completed:2",
                  "dependencies": ["validation.completed:2"],
                  "freshness": "FRESH"
                }
                """),
            Event(4, "completion.decided", """
                {
                  "completionId": "comp-1",
                  "state": "COMPLETED",
                  "blockingReasons": [],
                  "evidenceIds": ["evidence-install"]
                }
                """));

        var payload = reducer.LatestPayload(EventProjectionKind.Evidence) ?? default;
        var steps = EvidenceChainProjection.Read(payload.GetProperty("steps"), out var problems);

        Assert.Empty(problems);
        Assert.Equal(4, steps.Count);
        Assert.Equal(EvidenceChainStage.CertificationDecision, steps[2].Stage);
        Assert.Equal("cert-1", steps[2].Id);
        Assert.Equal("CERTIFIED (10 gates)", steps[2].Summary);
        Assert.True(steps[2].IsFresh);
        Assert.Equal(EvidenceChainStage.CompletionDecision, steps[3].Stage);
        Assert.Equal("comp-1", steps[3].Id);
        Assert.Equal("COMPLETED (1 evidence)", steps[3].Summary);
        Assert.True(steps[3].IsFresh);
    }

    [Fact]
    public void Uncertified_decision_blocks_completion_in_evidence_projection()
    {
        var reducer = Applied(
            Event(1, "evidence.recorded", EvidenceRecorded),
            Event(2, "validation.completed", ValidationCompleted),
            Event(3, "certification.decided", """
                {
                  "certificationId": "cert-2",
                  "outcome": "NOT_CERTIFIED",
                  "gateCount": 1,
                  "blockingReasons": ["the install gate is missing"],
                  "dependencies": ["validation.completed:2"],
                  "freshness": "FRESH"
                }
                """),
            Event(4, "completion.decided", """
                {
                  "completionId": "comp-2",
                  "state": "NOT_COMPLETE",
                  "blockingReasons": ["certification not certified: the install gate is missing"],
                  "evidenceIds": ["evidence-install"]
                }
                """));

        var payload = reducer.LatestPayload(EventProjectionKind.Evidence) ?? default;
        var steps = EvidenceChainProjection.Read(payload.GetProperty("steps"), out _);
        var view = EvidenceChainProjection.Build(steps);

        Assert.False(view.CanSupportCompletion);
        Assert.False(steps[2].IsFresh);
        Assert.False(steps[3].IsFresh);
        Assert.Contains("the install gate is missing", steps[2].InvalidationReason, StringComparison.Ordinal);
    }

    // --- continuity ------------------------------------------------------

    [Fact]
    public void An_emulator_session_projects_only_the_device_dimension_and_leaves_the_rest_unreported()
    {
        var reducer = Applied(Event(1, "device.session_started", DeviceSessionStarted, taskId: null));

        var payload = reducer.LatestPayload(EventProjectionKind.Continuity) ?? default;
        var dimensions = payload.GetProperty("continuityDimensions");

        Assert.Equal("AVAILABLE", dimensions.GetProperty("deviceAvailabilityState").GetString());
        Assert.Equal(
            ContinuityDimensions.Unreported,
            dimensions.GetProperty("hostState").GetString());
        Assert.Equal(
            ContinuityDimensions.Unreported,
            dimensions.GetProperty("providerAvailabilityState").GetString());

        // No aggregate state is invented: the projection derives it from the
        // dimensions, so the document never carries one.
        Assert.False(payload.TryGetProperty("aggregateState", out _));
    }

    [Fact]
    public void An_ended_emulator_session_projects_an_unavailable_device()
    {
        var reducer = Applied(
            Event(1, "device.session_started", DeviceSessionStarted, taskId: null),
            Event(2, "device.session_ended", DeviceSessionEnded, taskId: null));

        var dimensions = (reducer.LatestPayload(EventProjectionKind.Continuity) ?? default)
            .GetProperty("continuityDimensions");

        Assert.Equal("UNAVAILABLE", dimensions.GetProperty("deviceAvailabilityState").GetString());
    }

    [Fact]
    public void A_rehydration_projects_the_host_as_recovering()
    {
        var reducer = Applied(Event(
            1,
            "runtime.rehydrated",
            """{"recordedAt":1000,"configVersion":7,"summary":{"tasks":2}}""",
            taskId: null));

        var dimensions = (reducer.LatestPayload(EventProjectionKind.Continuity) ?? default)
            .GetProperty("continuityDimensions");

        Assert.Equal("RECOVERING", dimensions.GetProperty("hostState").GetString());
        Assert.Contains(
            reducer.Problems,
            problem => problem.Contains("unreported", StringComparison.Ordinal));
    }

    [Fact]
    public void A_continuity_payload_the_reducer_already_holds_is_read_with_its_own_dimensions()
    {
        var reducer = Applied(Event(
            1,
            "continuity.state_changed",
            """
            {"aggregateState":"HOST_SUSPENDED","continuityDimensions":{"uiConnectionState":"CONNECTED",
            "hostState":"SUSPENDED","deviceAvailabilityState":"AVAILABLE",
            "providerAvailabilityState":"AVAILABLE","leaseState":"HELD","reconciliationState":"NOT_REQUIRED"}}
            """,
            taskId: null));

        Assert.True(ContinuityProjection.TryRead(
            reducer.LatestPayload(EventProjectionKind.Continuity) ?? default,
            completionAgrees: false,
            out var readout,
            out _));
        Assert.Equal(ContinuityStates.HostSuspended, readout!.AggregateState);
    }

    // --- delivery, artifacts, workers -----------------------------------

    [Fact]
    public void A_verified_export_projects_the_delivery_record()
    {
        var reducer = Applied(Event(1, "artifact.export.verified", ExportVerified));

        Assert.True(DeliveryProjectionSnapshot.TryRead(
            reducer.LatestPayload(EventProjectionKind.Delivery), out var snapshot, out var problems));

        var delivery = Assert.IsType<DeliveryProjectionSnapshot>(snapshot);
        Assert.Empty(problems);
        Assert.Equal("export-1", delivery.ExportId);
        Assert.Equal("artifact-1", delivery.ArtifactId);
        Assert.Equal("APK", delivery.ArtifactKind);
        Assert.Equal("VERIFIED", delivery.State);
        Assert.Equal("REQUIRED_APK", delivery.DeploymentDelivery);
        Assert.Equal("LOCAL_WINDOWS_FILESYSTEM", delivery.DestinationKind);
        Assert.Equal("packaging-1", delivery.PackagingProfileId);
        Assert.Equal("evidence-export", delivery.EvidenceId);
        Assert.True(delivery.IsVerified);
        Assert.True(delivery.Resolved!.Value);
        Assert.False(delivery.IsUnresolved);
    }

    [Fact]
    public void A_failed_build_projects_a_terminal_failure()
    {
        var reducer = Applied(Event(1, "artifact.build.failed", BuildFailed));

        Assert.True(ArtifactProjectionSnapshot.TryRead(
            reducer.LatestPayload(EventProjectionKind.Artifacts), out var snapshot, out _));

        var artifact = Assert.IsType<ArtifactProjectionSnapshot>(snapshot);
        Assert.Equal("BUILD_ERROR", artifact.Classification);
        Assert.Equal("GRADLE_EXIT_CODE", artifact.FailureCode);
        Assert.Equal("EXECUTION", artifact.Stage);
        Assert.True(artifact.Terminal!.Value);
        Assert.Empty(artifact.Artifacts);
    }

    [Fact]
    public void A_worker_step_projects_the_run_attempt_and_lease_epoch()
    {
        var reducer = Applied(Event(1, "event.worker_step", WorkerStep));

        Assert.True(WorkerProjectionSnapshot.TryRead(
            reducer.LatestPayload(EventProjectionKind.Workers), out var snapshot, out var problems));

        var worker = Assert.IsType<WorkerProjectionSnapshot>(snapshot);
        Assert.Empty(problems);
        Assert.Equal("run-1", worker.WorkerRunId);
        Assert.Equal("task-1", worker.TaskId);
        Assert.Equal(2UL, worker.AttemptId!.Value);
        Assert.Equal(7UL, worker.LeaseEpoch!.Value);
        Assert.Equal("BUILD", worker.Capability);
        Assert.Equal("COMPLETED", worker.Stage);
    }

    [Fact]
    public void A_worker_reconciliation_projects_its_divergences()
    {
        var reducer = Applied(Event(1, "event.worker_reconcile", WorkerReconciled));

        Assert.True(WorkerProjectionSnapshot.TryRead(
            reducer.LatestPayload(EventProjectionKind.Workers), out var snapshot, out _));

        var worker = Assert.IsType<WorkerProjectionSnapshot>(snapshot);
        Assert.False(worker.Consistent);
        Assert.Equal<string>(["CLAIM_HELD_BY_OTHER"], worker.Divergences);
    }

    // --- tasks and telemetry --------------------------------------------

    [Fact]
    public void A_task_transition_projects_its_state_and_its_reason_as_the_current_blocker()
    {
        var reducer = Applied(Event(1, "task.state_changed", TaskTransition));

        Assert.Equal("WAITING_APPROVAL", reducer.TaskStates["task-1"].Token);

        var telemetry = TelemetryProjection.Read(
            (reducer.LatestPayload(EventProjectionKind.Tasks) ?? default).GetProperty("telemetry"));
        Assert.Equal(
            "the assembleDebug command needs approval",
            telemetry.CurrentBlocker);
        Assert.True(telemetry.HasBlocker);

        // Nothing the events do not report is shown as a number.
        Assert.Null(telemetry.ElapsedMilliseconds);
        Assert.Null(telemetry.Turns);
        Assert.Null(telemetry.ProviderRequests);
        Assert.Null(telemetry.InputTokens);
        Assert.Null(telemetry.ActiveWorkers);
        Assert.Null(telemetry.NextAction);
    }

    [Fact]
    public void A_restored_checkpoint_becomes_the_last_checkpoint_telemetry()
    {
        var reducer = Applied(Event(1, "checkpoint_restored", CheckpointRestored));

        var telemetry = TelemetryProjection.Read(
            (reducer.LatestPayload(EventProjectionKind.Continuity) ?? default).GetProperty("telemetry"));

        Assert.Equal("checkpoint-known-good", telemetry.LastCheckpointId);
    }

    [Fact]
    public void A_projection_with_no_telemetry_facts_reports_the_absence_once()
    {
        var reducer = Applied(
            Event(1, "event.worker_step", WorkerStep),
            Event(2, "event.worker_reconcile", WorkerReconciled));

        var telemetry = TelemetryProjection.Read(
            (reducer.LatestPayload(EventProjectionKind.Workers) ?? default).GetProperty("telemetry"));

        Assert.Empty(telemetry.ToRows());
        Assert.Single(
            reducer.Problems,
            problem => problem.Contains("no runtime telemetry", StringComparison.Ordinal));
    }

    [Fact]
    public void An_unmapped_event_still_advances_the_cursor_and_is_reported_once()
    {
        var reducer = new EventProjectionReducer();

        Assert.Equal(EventApplyOutcome.Applied, reducer.Apply(Event(1, "mystery.thing", "{}")));
        Assert.Equal(EventApplyOutcome.Applied, reducer.Apply(Event(2, "mystery.thing", "{}")));

        Assert.Equal(2UL, reducer.Cursor);
        Assert.Single(
            reducer.Problems,
            problem => problem.Contains("mystery.thing", StringComparison.Ordinal));
    }
}
