using System.Text.Json;
using Nirman.Core;
using Nirman.Ipc;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The seven typed projections of the authoritative <c>ProjectionSnapshot</c>
/// (TA §81.1, BS §76.2–§76.3). Each payload below uses the canonical schema
/// field names of the record it projects, so a renamed field fails here rather
/// than silently reading as absent.
/// </summary>
public sealed class ProjectionSnapshotTests
{
    private static UiResponseEnvelope Envelope(string status, string? result) =>
        JsonSerializer.Deserialize<UiResponseEnvelope>(
            "{\"responseId\":\"response-1\",\"commandId\":\"c1\",\"correlationId\":\"c1\","
            + "\"causationId\":null,\"projectId\":\"proj-1\",\"taskIdOptional\":null,"
            + $"\"status\":\"{status}\",\"resultSchemaRefOptional\":null,"
            + $"\"resultRefOptional\":{result ?? "null"},"
            + "\"projectionSnapshotRefOptional\":\"projection:proj-1:12\",\"eventRangeOptional\":null,"
            + "\"authorityDecisionRef\":\"decision:ledger\",\"diagnosticRefOptional\":null,"
            + "\"createdAt\":\"2026-01-01T00:00:00Z\"}",
            IpcJson.Options)
        ?? throw new InvalidOperationException("The envelope did not deserialize.");

    private const string FullSnapshot =
        "{\"projectionRevision\":12,"
        + "\"taskProjection\":{\"projectionRevision\":12,\"tasks\":["
        + "{\"taskId\":\"task-1\",\"state\":\"RUNNING\",\"revision\":3,\"reason\":\"started\"}]},"
        + "\"workerProjection\":{\"projectionRevision\":12,\"assignments\":["
        + "{\"assignmentId\":\"assignment-1\",\"workerId\":\"worker-1\",\"taskId\":\"task-1\","
        + "\"role\":\"android-developer\",\"workspaceLease\":\"lease-1\",\"modelProfile\":\"profile-1\","
        + "\"status\":\"active\",\"attemptId\":2,\"planRevision\":4,\"taskGraphRevision\":5,"
        + "\"taskRevisionId\":\"task-revision-1\",\"assignmentValidity\":\"CURRENT\",\"fencingEpoch\":7}]},"
        + "\"previewProjection\":{\"projectionRevision\":12,\"goalState\":\"BOUND\","
        + "\"executionState\":\"RUNNING\",\"sourceState\":\"CURRENT\",\"buildState\":\"SUCCEEDED\","
        + "\"artifactState\":\"CURRENT\",\"installationState\":\"INSTALLED\",\"runtimeState\":\"LIVE\","
        + "\"deviceState\":\"AVAILABLE\",\"interactionState\":\"IDLE\",\"validationState\":\"PASSED\","
        + "\"evidenceState\":\"FRESH\",\"recoveryState\":\"NOT_REQUIRED\",\"promotionState\":\"CANDIDATE\","
        + "\"displayState\":\"LIVE\"},"
        + "\"artifactProjection\":{\"projectionRevision\":12,\"artifactSets\":["
        + "{\"artifactSetId\":\"artifact-set-1\",\"requiredArtifacts\":\"APK\",\"sourceRevision\":\"rev-9\","
        + "\"assetManifestVersion\":\"1\",\"toolchainLockId\":\"lock-1\","
        + "\"environmentIdentityId\":\"environment-1\",\"validationPolicyVersion\":\"3\","
        + "\"artifactRecordIds\":[\"artifact-1\"],\"signingState\":\"SIGNED\","
        + "\"reproducibilityLevel\":\"DETERMINISTIC\",\"deliveryState\":\"DELIVERED\"}]},"
        + "\"evidenceProjection\":{\"projectionRevision\":12,\"evidenceRecords\":["
        + "{\"evidenceId\":\"evidence-1\",\"taskId\":\"task-1\",\"nodeId\":\"node-1\",\"type\":\"BUILD\","
        + "\"result\":\"PASSED\",\"outputPath\":\"build/log.txt\",\"artifactReferences\":[\"artifact-1\"],"
        + "\"capturedAt\":\"2026-01-01T00:00:00Z\",\"reproducibilityStatus\":\"REPRODUCIBLE\","
        + "\"sourceEventId\":\"event-9\",\"projectRevision\":\"rev-9\",\"checkpointId\":\"checkpoint-1\","
        + "\"dependencyIds\":[\"evidence-0\"],\"supersededBy\":null,\"invalidationReason\":null}]},"
        + "\"deliveryProjection\":{\"projectionRevision\":12,\"exports\":["
        + "{\"exportId\":\"export-1\",\"artifactId\":\"artifact-1\",\"exportOperationState\":\"VERIFIED\","
        + "\"deploymentDelivery\":\"REQUIRED_APK\",\"destinationKind\":\"LOCAL_WINDOWS_FILESYSTEM\","
        + "\"sourceArtifactHash\":\"sha256:abc\",\"postCopyCheck\":\"check-1\","
        + "\"packagingProfileId\":\"packaging-1\",\"evidenceId\":\"evidence-1\","
        + "\"verifiedAt\":\"2026-01-01T00:00:00Z\"}]},"
        + "\"backgroundContinuityProjection\":{\"continuityId\":\"continuity-1\",\"projectId\":\"proj-1\","
        + "\"taskId\":\"task-1\",\"stateVersion\":14,\"aggregateState\":\"UI_DISCONNECTED\","
        + "\"continuityDimensions\":{\"uiConnectionState\":\"DISCONNECTED\",\"hostState\":\"ONLINE\","
        + "\"deviceAvailabilityState\":\"AVAILABLE\",\"providerAvailabilityState\":\"AVAILABLE\","
        + "\"leaseState\":\"HELD\",\"reconciliationState\":\"NOT_REQUIRED\"},"
        + "\"authorityDecisionId\":\"decision-1\",\"lastKnownGoodReference\":\"preview:7\","
        + "\"resumeEligibility\":\"ELIGIBLE\",\"interruptionCause\":\"ui-closed\","
        + "\"evidenceStatus\":\"FRESH\",\"updatedAt\":\"2026-01-01T00:00:00Z\"}}";

    [Fact]
    public void The_snapshot_reads_all_seven_typed_projections()
    {
        var snapshot = SupervisorProjections.ReadProjectionSnapshot(Envelope("COMPLETED", FullSnapshot));

        Assert.Equal(12UL, snapshot.ProjectionRevision);
        Assert.True(snapshot.CanAdvanceProjection);
        Assert.Equal(ProjectionKinds.All, snapshot.PresentProjectionKinds());

        var task = Assert.Single(snapshot.TaskProjection!.Tasks);
        Assert.Equal("task-1", task.TaskId);
        Assert.Equal("RUNNING", task.State);

        var assignment = Assert.Single(snapshot.WorkerProjection!.Assignments);
        Assert.Equal("assignment-1", assignment.AssignmentId);
        Assert.Equal("lease-1", assignment.WorkspaceLease);
        Assert.Equal("CURRENT", assignment.AssignmentValidity);
        Assert.Equal(2UL, assignment.AttemptId);
        Assert.Equal(7UL, assignment.FencingEpoch);

        Assert.Equal("LIVE", snapshot.PreviewProjection!.RuntimeState);
        Assert.Equal("CANDIDATE", snapshot.PreviewProjection.PromotionState);

        var artifactSet = Assert.Single(snapshot.ArtifactProjection!.ArtifactSets);
        Assert.Equal("APK", artifactSet.RequiredArtifacts);
        Assert.Equal(["artifact-1"], artifactSet.ArtifactRecordIds);

        var evidence = Assert.Single(snapshot.EvidenceProjection!.EvidenceRecords);
        Assert.Equal("PASSED", evidence.Result);
        Assert.Equal(["evidence-0"], evidence.DependencyIds);

        var export = Assert.Single(snapshot.DeliveryProjection!.Exports);
        Assert.Equal("VERIFIED", export.ExportOperationState);
        Assert.Equal("REQUIRED_APK", export.DeploymentDelivery);
        Assert.Equal("LOCAL_WINDOWS_FILESYSTEM", export.DestinationKind);
        Assert.Equal("sha256:abc", export.SourceArtifactHash);
        Assert.Equal("check-1", export.PostCopyCheck);

        var continuity = snapshot.BackgroundContinuityProjection!;
        Assert.Equal(14UL, continuity.StateVersion);
        Assert.Equal("UI_DISCONNECTED", continuity.AggregateState);
        Assert.Equal("DISCONNECTED", continuity.ContinuityDimensions!.UiConnectionState);
        Assert.Equal("NOT_REQUIRED", continuity.ContinuityDimensions.ReconciliationState);
        Assert.Equal("decision-1", continuity.AuthorityDecisionId);
        Assert.Equal("preview:7", continuity.LastKnownGoodReference);
    }

    [Fact]
    public void A_projection_the_snapshot_does_not_carry_is_absent_not_empty()
    {
        var snapshot = SupervisorProjections.ReadProjectionSnapshot(
            Envelope("COMPLETED", "{\"projectionRevision\":4}"));

        Assert.Null(snapshot.TaskProjection);
        Assert.Null(snapshot.WorkerProjection);
        Assert.Null(snapshot.PreviewProjection);
        Assert.Null(snapshot.ArtifactProjection);
        Assert.Null(snapshot.EvidenceProjection);
        Assert.Null(snapshot.DeliveryProjection);
        Assert.Null(snapshot.BackgroundContinuityProjection);
        Assert.Empty(snapshot.PresentProjectionKinds());
    }

    [Fact]
    public void A_projection_of_the_wrong_json_kind_is_absent()
    {
        var snapshot = ProjectionSnapshotReader.TryRead(JsonDocument.Parse(
            "{\"projectionRevision\":3,\"previewProjection\":[],\"workerProjection\":\"x\"}").RootElement);

        Assert.NotNull(snapshot);
        Assert.Null(snapshot.PreviewProjection);
        Assert.Null(snapshot.WorkerProjection);
        Assert.Equal(3UL, snapshot.ProjectionRevision);
    }

    [Fact]
    public void A_snapshot_that_is_not_an_object_is_not_read()
    {
        Assert.Null(ProjectionSnapshotReader.TryRead(JsonDocument.Parse("[]").RootElement));
    }

    [Fact]
    public void Project_open_reads_its_top_level_tasks_as_the_task_projection()
    {
        // project.open answers {"tasks": [...], "projectionRevision": 7}.
        var snapshot = SupervisorProjections.ReadProjectionSnapshot(
            Envelope(
                "COMPLETED",
                "{\"tasks\":[{\"taskId\":\"task-1\",\"state\":\"PAUSED\",\"revision\":2,\"reason\":\"user\"}],"
                + "\"projectionRevision\":7}"));

        var projection = snapshot.TaskProjection!;
        Assert.Equal(7UL, projection.ProjectionRevision);
        var task = Assert.Single(projection.Tasks);
        Assert.Equal("task-1", task.TaskId);
        Assert.Equal("PAUSED", task.State);
        Assert.Null(snapshot.PreviewProjection);
    }

    [Fact]
    public void Reconnect_carries_the_typed_replay_plan()
    {
        var snapshot = SupervisorProjections.ReadProjectionSnapshot(
            Envelope(
                "COMPLETED",
                "{\"tasks\":[],\"projectionRevision\":12,\"events\":[],"
                + "\"replay\":{\"cursor\":0,\"snapshotRevision\":12,\"status\":\"REPLAYED\","
                + "\"advancesProjection\":true}}"));

        Assert.NotNull(snapshot.Replay);
        Assert.Equal(SupervisorReplayStatus.Replayed, snapshot.Replay.Status);
        Assert.True(snapshot.Replay.AdvancesProjection);
        Assert.Equal(12UL, snapshot.Replay.SnapshotRevision);
    }

    [Fact]
    public void A_stale_snapshot_is_returned_but_cannot_advance_the_projection()
    {
        // TA §81.3: a stale command is rejected with the current projection
        // reference. The snapshot is readable, and it is explicitly untrusted.
        var snapshot = SupervisorProjections.ReadProjectionSnapshot(Envelope("STALE", FullSnapshot));

        Assert.False(snapshot.CanAdvanceProjection);
        Assert.True(snapshot.Status.IsStale);
        Assert.Equal(UiResponseStatus.Stale, snapshot.Status.ResponseStatus);
        Assert.NotNull(snapshot.TaskProjection);
    }

    [Fact]
    public void A_stale_response_without_a_result_reports_its_status_instead_of_malformed_data()
    {
        var error = Assert.Throws<SupervisorProjectionUntrustedException>(
            () => SupervisorProjections.ReadProjectionSnapshot(Envelope("STALE", null)));

        Assert.Equal(UiResponseStatus.Stale, error.Status.ResponseStatus);
        Assert.True(error.Status.IsStale);
    }
}
