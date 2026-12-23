using System.Text.Json;
using Nirman.Ipc;

namespace Nirman.Core;

/// <summary>
/// The task projection: the project's tasks at one revision. Its field names
/// are the supervisor's own task wire fields (<c>tasks</c>,
/// <c>projectionRevision</c>, and the task record behind
/// <see cref="SupervisorTaskSummary"/>).
/// </summary>
/// <param name="ProjectionRevision">The revision the projection was taken at.</param>
/// <param name="Tasks">The project's tasks.</param>
public sealed record TaskProjection(ulong ProjectionRevision, IReadOnlyList<SupervisorTaskSummary> Tasks);

/// <summary>
/// One worker assignment in the worker projection, following
/// nirman-schemas.md §1.61 <c>WorkerAssignment</c>.
/// </summary>
/// <param name="AssignmentId">Stable assignment identity.</param>
/// <param name="WorkerId">The worker the assignment belongs to.</param>
/// <param name="TaskId">The task the assignment executes.</param>
/// <param name="Role">The worker role.</param>
/// <param name="WorkspaceLease">The workspace lease the assignment holds.</param>
/// <param name="ModelProfile">The model profile identity.</param>
/// <param name="Status">The assignment status token.</param>
/// <param name="AttemptId">The monotonic assignment-attempt counter.</param>
/// <param name="PlanRevision">The plan revision the assignment was issued under.</param>
/// <param name="TaskGraphRevision">The task-graph revision the assignment was issued under.</param>
/// <param name="TaskRevisionId">The task revision the assignment was issued under.</param>
/// <param name="AssignmentValidity">The validity token (<c>CURRENT</c>, <c>INVALIDATED</c>, <c>REVALIDATION_REQUIRED</c>).</param>
/// <param name="InvalidatedByRecordIdOptional">The record that invalidated the assignment, when one did.</param>
/// <param name="FencingEpoch">The fencing epoch the assignment holds.</param>
public sealed record WorkerAssignmentState(
    string AssignmentId,
    string WorkerId,
    string TaskId,
    string Role,
    string? WorkspaceLease,
    string? ModelProfile,
    string Status,
    ulong AttemptId,
    ulong? PlanRevision,
    ulong? TaskGraphRevision,
    string? TaskRevisionId,
    string AssignmentValidity,
    string? InvalidatedByRecordIdOptional,
    ulong? FencingEpoch);

/// <summary>
/// The worker projection: the assignments that carry worker truth at one
/// revision (TA §81.1, nirman-schemas.md §1.61).
/// </summary>
/// <param name="ProjectionRevision">The revision the projection was taken at.</param>
/// <param name="Assignments">The current worker assignments.</param>
public sealed record WorkerProjection(
    ulong ProjectionRevision,
    IReadOnlyList<WorkerAssignmentState> Assignments);

/// <summary>
/// The preview projection, following nirman-schemas.md §1.38
/// <c>PreviewProjection</c>. Every member is a token the supervisor reports;
/// the presentation derives nothing from an absent one.
/// </summary>
/// <param name="ProjectionRevision">The revision the projection was taken at.</param>
/// <param name="GoalState">The preview goal state token.</param>
/// <param name="ExecutionState">The preview execution state token.</param>
/// <param name="SourceState">The source state token.</param>
/// <param name="BuildState">The build state token.</param>
/// <param name="ArtifactState">The artifact state token.</param>
/// <param name="InstallationState">The installation state token.</param>
/// <param name="RuntimeState">The runtime state token.</param>
/// <param name="DeviceState">The device state token.</param>
/// <param name="InteractionState">The interaction state token.</param>
/// <param name="ValidationState">The validation state token.</param>
/// <param name="EvidenceState">The evidence state token.</param>
/// <param name="RecoveryState">The recovery state token.</param>
/// <param name="PromotionState">The promotion state token.</param>
/// <param name="DisplayState">The display state token.</param>
public sealed record PreviewProjection(
    ulong ProjectionRevision,
    string? GoalState,
    string? ExecutionState,
    string? SourceState,
    string? BuildState,
    string? ArtifactState,
    string? InstallationState,
    string? RuntimeState,
    string? DeviceState,
    string? InteractionState,
    string? ValidationState,
    string? EvidenceState,
    string? RecoveryState,
    string? PromotionState,
    string? DisplayState);

/// <summary>
/// One artifact set in the artifact projection, following nirman-schemas.md
/// §2.31 <c>ArtifactSet</c>.
/// </summary>
/// <param name="ArtifactSetId">Stable artifact-set identity.</param>
/// <param name="RequiredArtifacts">The required artifact kinds (<c>APK</c> or <c>APK_AND_AAB</c>).</param>
/// <param name="SourceRevision">The source revision the set was built from.</param>
/// <param name="AssetManifestVersion">The asset-manifest version, when one was bound.</param>
/// <param name="ToolchainLockId">The toolchain lock the set was built under.</param>
/// <param name="EnvironmentIdentityId">The environment identity the set was built in.</param>
/// <param name="ValidationPolicyVersion">The validation policy version in force.</param>
/// <param name="ArtifactRecordIds">The artifact records the set contains.</param>
/// <param name="SigningState">The signing state token.</param>
/// <param name="ReproducibilityLevel">The reproducibility level token.</param>
/// <param name="DeliveryState">The delivery state token.</param>
public sealed record ArtifactSetState(
    string ArtifactSetId,
    string? RequiredArtifacts,
    string? SourceRevision,
    string? AssetManifestVersion,
    string? ToolchainLockId,
    string? EnvironmentIdentityId,
    string? ValidationPolicyVersion,
    IReadOnlyList<string> ArtifactRecordIds,
    string? SigningState,
    string? ReproducibilityLevel,
    string? DeliveryState);

/// <summary>
/// The artifact projection: the artifact sets and their delivery state at one
/// revision (TA §81.1, nirman-schemas.md §2.31).
/// </summary>
/// <param name="ProjectionRevision">The revision the projection was taken at.</param>
/// <param name="ArtifactSets">The artifact sets the build produced.</param>
public sealed record ArtifactProjection(
    ulong ProjectionRevision,
    IReadOnlyList<ArtifactSetState> ArtifactSets);

/// <summary>
/// One evidence record in the evidence projection, following nirman-schemas.md
/// §2.19 <c>EvidenceRecord</c>. Freshness and invalidation travel with the
/// record; a stale record is reported here as stale and never silently dropped.
/// </summary>
/// <param name="EvidenceId">Stable evidence identity.</param>
/// <param name="TaskId">The task the evidence supports.</param>
/// <param name="NodeId">The task-graph node the evidence supports, when it names one.</param>
/// <param name="Type">The evidence type token.</param>
/// <param name="Result">The evidence result token.</param>
/// <param name="OutputPath">The bounded output path, when one was captured.</param>
/// <param name="ArtifactReferences">The artifacts the evidence references.</param>
/// <param name="CapturedAt">When the observation was captured.</param>
/// <param name="ReproducibilityStatus">The reproducibility status token.</param>
/// <param name="SourceEventId">The durable event the evidence was derived from.</param>
/// <param name="ProjectRevision">The project revision the evidence was captured at.</param>
/// <param name="CheckpointId">The checkpoint the evidence is bound to, when one exists.</param>
/// <param name="DependencyIds">The evidence this record depends on.</param>
/// <param name="SupersededBy">The evidence that superseded this record, when one did.</param>
/// <param name="InvalidationReason">Why the evidence was invalidated, when it was.</param>
public sealed record EvidenceRecordState(
    string EvidenceId,
    string? TaskId,
    string? NodeId,
    string? Type,
    string? Result,
    string? OutputPath,
    IReadOnlyList<string> ArtifactReferences,
    string? CapturedAt,
    string? ReproducibilityStatus,
    string? SourceEventId,
    string? ProjectRevision,
    string? CheckpointId,
    IReadOnlyList<string> DependencyIds,
    string? SupersededBy,
    string? InvalidationReason);

/// <summary>
/// The evidence projection: the evidence records that support current truth at
/// one revision (TA §81.1, nirman-schemas.md §2.19).
/// </summary>
/// <param name="ProjectionRevision">The revision the projection was taken at.</param>
/// <param name="EvidenceRecords">The evidence records the supervisor projected.</param>
public sealed record EvidenceProjection(
    ulong ProjectionRevision,
    IReadOnlyList<EvidenceRecordState> EvidenceRecords);

/// <summary>
/// One export in the delivery projection, following nirman-schemas.md §2.74
/// <c>ExportVerificationRecord</c>. TA §81.1 fixes the members the frontend is
/// shown: the export state, the delivery kind, the destination kind, the
/// artifact fingerprint, and the post-copy verification reference.
/// </summary>
/// <param name="ExportId">Stable export identity.</param>
/// <param name="ArtifactId">The artifact the export copies.</param>
/// <param name="ExportOperationState">The export state token.</param>
/// <param name="DeploymentDelivery">The delivery kind the packaging profile requires.</param>
/// <param name="DestinationKind">The destination kind token.</param>
/// <param name="SourceArtifactHash">The artifact fingerprint the export verified.</param>
/// <param name="PostCopyCheck">The post-copy verification reference, when one exists.</param>
/// <param name="PackagingProfileId">The immutable packaging profile the export ran under.</param>
/// <param name="EvidenceId">The evidence the delivery is bound to.</param>
/// <param name="VerifiedAt">When the export was verified, when it was.</param>
public sealed record ExportVerificationState(
    string? ExportId,
    string? ArtifactId,
    string? ExportOperationState,
    string? DeploymentDelivery,
    string? DestinationKind,
    string? SourceArtifactHash,
    string? PostCopyCheck,
    string? PackagingProfileId,
    string? EvidenceId,
    string? VerifiedAt);

/// <summary>
/// The delivery projection: the exports that carry delivery truth at one
/// revision (TA §81.1, nirman-schemas.md §2.74).
/// </summary>
/// <param name="ProjectionRevision">The revision the projection was taken at.</param>
/// <param name="Exports">The export verifications the supervisor projected.</param>
public sealed record DeliveryProjection(
    ulong ProjectionRevision,
    IReadOnlyList<ExportVerificationState> Exports);

/// <summary>
/// The six orthogonal continuity dimensions, following nirman-schemas.md
/// §1.44 <c>ContinuityDimensions</c>. A dimension the record did not carry is
/// <see langword="null"/>, which is never a healthy value.
/// </summary>
/// <param name="UiConnectionState">The UI connection state token.</param>
/// <param name="HostState">The host state token.</param>
/// <param name="DeviceAvailabilityState">The device availability state token.</param>
/// <param name="ProviderAvailabilityState">The provider availability state token.</param>
/// <param name="LeaseState">The workspace lease state token.</param>
/// <param name="ReconciliationState">The reconciliation state token.</param>
public sealed record ContinuityDimensionState(
    string? UiConnectionState,
    string? HostState,
    string? DeviceAvailabilityState,
    string? ProviderAvailabilityState,
    string? LeaseState,
    string? ReconciliationState);

/// <summary>
/// The background-continuity projection, following nirman-schemas.md §1.45
/// <c>BackgroundContinuityRecord</c> and TA §81.1: the record, its
/// <c>stateVersion</c>, the aggregate state, all continuity dimensions, the
/// authority decision reference, and the last-known-good reference. It is a
/// read-only mirror; continuity alone can never complete a task (BS §77).
/// </summary>
/// <param name="ContinuityId">Stable continuity identity.</param>
/// <param name="ProjectId">The project the record belongs to.</param>
/// <param name="TaskId">The task the record belongs to.</param>
/// <param name="StateVersion">The monotonic continuity state version.</param>
/// <param name="AggregateState">The aggregate continuity state token.</param>
/// <param name="ContinuityDimensions">The dimensions the aggregate was computed from.</param>
/// <param name="AuthorityDecisionId">The authority decision that admitted the last transition.</param>
/// <param name="LastKnownGoodReference">The last-known-good checkpoint, preview, or evidence reference.</param>
/// <param name="ResumeEligibility">The resume-eligibility token.</param>
/// <param name="InterruptionCause">The recorded interruption cause, when one was recorded.</param>
/// <param name="EvidenceStatus">The evidence status token.</param>
/// <param name="UpdatedAt">When the record was last transitioned.</param>
public sealed record BackgroundContinuityProjection(
    string? ContinuityId,
    string? ProjectId,
    string? TaskId,
    ulong? StateVersion,
    string? AggregateState,
    ContinuityDimensionState? ContinuityDimensions,
    string? AuthorityDecisionId,
    string? LastKnownGoodReference,
    string? ResumeEligibility,
    string? InterruptionCause,
    string? EvidenceStatus,
    string? UpdatedAt);

/// <summary>
/// The authoritative <c>ProjectionSnapshot</c> (TA §81.1, BS §76.2, BS §76.3):
/// one revision plus the seven typed projection references
/// <c>taskProjection</c>, <c>workerProjection</c>, <c>previewProjection</c>,
/// <c>artifactProjection</c>, <c>evidenceProjection</c>,
/// <c>deliveryProjection</c>, and <c>backgroundContinuityProjection</c>.
/// <para>
/// Its cursor is <see cref="ProjectionRevision"/>: replay continues strictly
/// after it (BS §76.3). A projection the supervisor did not send is
/// <see langword="null"/> rather than an empty projection, so "not reported"
/// is never mistaken for "nothing there". The frontend cannot synthesize or
/// mutate any of these members.
/// </para>
/// </summary>
/// <param name="ProjectionRevision">The revision the snapshot was taken at, and its replay cursor.</param>
/// <param name="TaskProjection">The task projection, when the snapshot carried one.</param>
/// <param name="WorkerProjection">The worker projection, when the snapshot carried one.</param>
/// <param name="PreviewProjection">The preview projection, when the snapshot carried one.</param>
/// <param name="ArtifactProjection">The artifact projection, when the snapshot carried one.</param>
/// <param name="EvidenceProjection">The evidence projection, when the snapshot carried one.</param>
/// <param name="DeliveryProjection">The delivery projection, when the snapshot carried one.</param>
/// <param name="BackgroundContinuityProjection">The continuity projection, when the snapshot carried one.</param>
public sealed record ProjectionSnapshot(
    ulong ProjectionRevision,
    TaskProjection? TaskProjection,
    WorkerProjection? WorkerProjection,
    PreviewProjection? PreviewProjection,
    ArtifactProjection? ArtifactProjection,
    EvidenceProjection? EvidenceProjection,
    DeliveryProjection? DeliveryProjection,
    BackgroundContinuityProjection? BackgroundContinuityProjection)
{
    /// <summary>
    /// The response status this snapshot was read from (build spec §76.3,
    /// TA §81.4). Only an authoritative status may advance the projection; a
    /// stale snapshot may be inspected but never applied.
    /// </summary>
    public SupervisorProjectionStatus Status { get; init; } = SupervisorProjectionStatus.Authoritative;

    /// <summary>
    /// The replay plan the supervisor returned beside this snapshot, when it
    /// returned one (<c>connection.reconnect</c> only).
    /// </summary>
    public SupervisorReplaySummary? Replay { get; init; }

    /// <summary>
    /// Whether this snapshot may replace <c>AuthoritativeProjectionState</c>
    /// (TA §81.4): the response was authoritative and every member it carries
    /// is the supervisor's projection, not an optimistic local value.
    /// </summary>
    public bool CanAdvanceProjection => Status.IsAuthoritative;

    /// <summary>
    /// The projection kinds this snapshot actually carries, in registry order:
    /// <c>taskProjection</c>, <c>workerProjection</c>, <c>previewProjection</c>,
    /// <c>artifactProjection</c>, <c>evidenceProjection</c>,
    /// <c>deliveryProjection</c>, <c>backgroundContinuityProjection</c>.
    /// </summary>
    /// <returns>The wire names of the projections that are present.</returns>
    public IReadOnlyList<string> PresentProjectionKinds()
    {
        var kinds = new List<string>(7);
        if (TaskProjection is not null)
        {
            kinds.Add(ProjectionKinds.Task);
        }

        if (WorkerProjection is not null)
        {
            kinds.Add(ProjectionKinds.Worker);
        }

        if (PreviewProjection is not null)
        {
            kinds.Add(ProjectionKinds.Preview);
        }

        if (ArtifactProjection is not null)
        {
            kinds.Add(ProjectionKinds.Artifact);
        }

        if (EvidenceProjection is not null)
        {
            kinds.Add(ProjectionKinds.Evidence);
        }

        if (DeliveryProjection is not null)
        {
            kinds.Add(ProjectionKinds.Delivery);
        }

        if (BackgroundContinuityProjection is not null)
        {
            kinds.Add(ProjectionKinds.BackgroundContinuity);
        }

        return kinds;
    }
}

/// <summary>
/// The wire names of the seven typed projections of TA §81.1, as the
/// supervisor sends them inside a <c>ProjectionSnapshot</c>.
/// </summary>
public static class ProjectionKinds
{
    /// <summary>The task projection.</summary>
    public const string Task = "taskProjection";

    /// <summary>The worker projection.</summary>
    public const string Worker = "workerProjection";

    /// <summary>The preview projection.</summary>
    public const string Preview = "previewProjection";

    /// <summary>The artifact projection.</summary>
    public const string Artifact = "artifactProjection";

    /// <summary>The evidence projection.</summary>
    public const string Evidence = "evidenceProjection";

    /// <summary>The delivery projection.</summary>
    public const string Delivery = "deliveryProjection";

    /// <summary>The background-continuity projection.</summary>
    public const string BackgroundContinuity = "backgroundContinuityProjection";

    /// <summary>All seven names, in TA §81.1 order.</summary>
    public static IReadOnlyList<string> All { get; } =
    [
        Task,
        Worker,
        Preview,
        Artifact,
        Evidence,
        Delivery,
        BackgroundContinuity,
    ];
}

/// <summary>
/// Reads the seven typed projections of a <c>ProjectionSnapshot</c> (TA §81.1)
/// from the JSON the supervisor projected. Every field name it reads is the
/// canonical schema field name of the owning record; nothing is inferred.
/// <para>
/// A projection the payload does not carry is absent from the result rather
/// than empty. A member of the wrong JSON kind is also absent: a malformed
/// projection is not silently replaced by defaults.
/// </para>
/// </summary>
public static class ProjectionSnapshotReader
{
    /// <summary>Reads a <c>ProjectionSnapshot</c> object.</summary>
    /// <param name="snapshot">The snapshot object the supervisor projected.</param>
    /// <returns>
    /// The typed snapshot, or <see langword="null"/> when the value is not a
    /// JSON object.
    /// </returns>
    public static ProjectionSnapshot? TryRead(JsonElement snapshot)
    {
        if (snapshot.ValueKind != JsonValueKind.Object)
        {
            return null;
        }

        var revision = ReadUInt64(snapshot, "projectionRevision") ?? 0;
        return new ProjectionSnapshot(
            revision,
            ReadTaskProjection(snapshot),
            ReadWorkerProjection(snapshot),
            ReadPreviewProjection(snapshot),
            ReadArtifactProjection(snapshot),
            ReadEvidenceProjection(snapshot),
            ReadDeliveryProjection(snapshot),
            ReadBackgroundContinuityProjection(snapshot));
    }

    private static TaskProjection? ReadTaskProjection(JsonElement snapshot)
    {
        if (!TryGetObject(snapshot, ProjectionKinds.Task, out var projection)
            || !projection.TryGetProperty("tasks", out var tasks)
            || tasks.ValueKind != JsonValueKind.Array)
        {
            return null;
        }

        var summaries = new List<SupervisorTaskSummary>();
        foreach (var element in tasks.EnumerateArray())
        {
            if (ReadTaskSummary(element) is { } task)
            {
                summaries.Add(task);
            }
        }

        return new TaskProjection(
            ReadUInt64(projection, "projectionRevision")
                ?? ReadUInt64(snapshot, "projectionRevision")
                ?? 0,
            summaries);
    }

    private static WorkerProjection? ReadWorkerProjection(JsonElement snapshot)
    {
        if (!TryGetObject(snapshot, ProjectionKinds.Worker, out var projection)
            || !projection.TryGetProperty("assignments", out var assignments)
            || assignments.ValueKind != JsonValueKind.Array)
        {
            return null;
        }

        var states = new List<WorkerAssignmentState>();
        foreach (var element in assignments.EnumerateArray())
        {
            if (element.ValueKind == JsonValueKind.Object
                && ReadString(element, "assignmentId") is { Length: > 0 } assignmentId)
            {
                states.Add(new WorkerAssignmentState(
                    assignmentId,
                    ReadString(element, "workerId") ?? string.Empty,
                    ReadString(element, "taskId") ?? string.Empty,
                    ReadString(element, "role") ?? string.Empty,
                    ReadString(element, "workspaceLease"),
                    ReadString(element, "modelProfile"),
                    ReadString(element, "status") ?? "UNKNOWN",
                    ReadUInt64(element, "attemptId") ?? 0,
                    ReadUInt64(element, "planRevision"),
                    ReadUInt64(element, "taskGraphRevision"),
                    ReadString(element, "taskRevisionId"),
                    ReadString(element, "assignmentValidity") ?? "UNKNOWN",
                    ReadString(element, "invalidatedByRecordId"),
                    ReadUInt64(element, "fencingEpoch")));
            }
        }

        return new WorkerProjection(
            ReadUInt64(projection, "projectionRevision")
                ?? ReadUInt64(snapshot, "projectionRevision")
                ?? 0,
            states);
    }

    private static PreviewProjection? ReadPreviewProjection(JsonElement snapshot)
    {
        if (!TryGetObject(snapshot, ProjectionKinds.Preview, out var projection))
        {
            return null;
        }

        return new PreviewProjection(
            ReadUInt64(projection, "projectionRevision")
                ?? ReadUInt64(snapshot, "projectionRevision")
                ?? 0,
            ReadString(projection, "goalState"),
            ReadString(projection, "executionState"),
            ReadString(projection, "sourceState"),
            ReadString(projection, "buildState"),
            ReadString(projection, "artifactState"),
            ReadString(projection, "installationState"),
            ReadString(projection, "runtimeState"),
            ReadString(projection, "deviceState"),
            ReadString(projection, "interactionState"),
            ReadString(projection, "validationState"),
            ReadString(projection, "evidenceState"),
            ReadString(projection, "recoveryState"),
            ReadString(projection, "promotionState"),
            ReadString(projection, "displayState"));
    }

    private static ArtifactProjection? ReadArtifactProjection(JsonElement snapshot)
    {
        if (!TryGetObject(snapshot, ProjectionKinds.Artifact, out var projection)
            || !projection.TryGetProperty("artifactSets", out var sets)
            || sets.ValueKind != JsonValueKind.Array)
        {
            return null;
        }

        var states = new List<ArtifactSetState>();
        foreach (var element in sets.EnumerateArray())
        {
            if (element.ValueKind == JsonValueKind.Object
                && ReadString(element, "artifactSetId") is { Length: > 0 } setId)
            {
                states.Add(new ArtifactSetState(
                    setId,
                    ReadString(element, "requiredArtifacts"),
                    ReadString(element, "sourceRevision"),
                    ReadString(element, "assetManifestVersion"),
                    ReadString(element, "toolchainLockId"),
                    ReadString(element, "environmentIdentityId"),
                    ReadString(element, "validationPolicyVersion"),
                    ReadStringArray(element, "artifactRecordIds"),
                    ReadString(element, "signingState"),
                    ReadString(element, "reproducibilityLevel"),
                    ReadString(element, "deliveryState")));
            }
        }

        return new ArtifactProjection(
            ReadUInt64(projection, "projectionRevision")
                ?? ReadUInt64(snapshot, "projectionRevision")
                ?? 0,
            states);
    }

    private static EvidenceProjection? ReadEvidenceProjection(JsonElement snapshot)
    {
        if (!TryGetObject(snapshot, ProjectionKinds.Evidence, out var projection)
            || !projection.TryGetProperty("evidenceRecords", out var records)
            || records.ValueKind != JsonValueKind.Array)
        {
            return null;
        }

        var states = new List<EvidenceRecordState>();
        foreach (var element in records.EnumerateArray())
        {
            if (element.ValueKind == JsonValueKind.Object
                && ReadString(element, "evidenceId") is { Length: > 0 } evidenceId)
            {
                states.Add(new EvidenceRecordState(
                    evidenceId,
                    ReadString(element, "taskId"),
                    ReadString(element, "nodeId"),
                    ReadString(element, "type"),
                    ReadString(element, "result"),
                    ReadString(element, "outputPath"),
                    ReadStringArray(element, "artifactReferences"),
                    ReadString(element, "capturedAt"),
                    ReadString(element, "reproducibilityStatus"),
                    ReadString(element, "sourceEventId"),
                    ReadString(element, "projectRevision"),
                    ReadString(element, "checkpointId"),
                    ReadStringArray(element, "dependencyIds"),
                    ReadString(element, "supersededBy"),
                    ReadString(element, "invalidationReason")));
            }
        }

        return new EvidenceProjection(
            ReadUInt64(projection, "projectionRevision")
                ?? ReadUInt64(snapshot, "projectionRevision")
                ?? 0,
            states);
    }

    private static DeliveryProjection? ReadDeliveryProjection(JsonElement snapshot)
    {
        if (!TryGetObject(snapshot, ProjectionKinds.Delivery, out var projection)
            || !projection.TryGetProperty("exports", out var exports)
            || exports.ValueKind != JsonValueKind.Array)
        {
            return null;
        }

        var states = new List<ExportVerificationState>();
        foreach (var element in exports.EnumerateArray())
        {
            if (element.ValueKind != JsonValueKind.Object)
            {
                continue;
            }

            states.Add(new ExportVerificationState(
                ReadString(element, "exportId"),
                ReadString(element, "artifactId"),
                ReadString(element, "exportOperationState"),
                ReadString(element, "deploymentDelivery"),
                ReadString(element, "destinationKind"),
                ReadString(element, "sourceArtifactHash"),
                ReadString(element, "postCopyCheck"),
                ReadString(element, "packagingProfileId"),
                ReadString(element, "evidenceId"),
                ReadString(element, "verifiedAt")));
        }

        return new DeliveryProjection(
            ReadUInt64(projection, "projectionRevision")
                ?? ReadUInt64(snapshot, "projectionRevision")
                ?? 0,
            states);
    }

    private static BackgroundContinuityProjection? ReadBackgroundContinuityProjection(JsonElement snapshot)
    {
        if (!TryGetObject(snapshot, ProjectionKinds.BackgroundContinuity, out var projection))
        {
            return null;
        }

        return new BackgroundContinuityProjection(
            ReadString(projection, "continuityId"),
            ReadString(projection, "projectId"),
            ReadString(projection, "taskId"),
            ReadUInt64(projection, "stateVersion"),
            ReadString(projection, "aggregateState"),
            TryGetObject(projection, "continuityDimensions", out var dimensions)
                ? new ContinuityDimensionState(
                    ReadString(dimensions, "uiConnectionState"),
                    ReadString(dimensions, "hostState"),
                    ReadString(dimensions, "deviceAvailabilityState"),
                    ReadString(dimensions, "providerAvailabilityState"),
                    ReadString(dimensions, "leaseState"),
                    ReadString(dimensions, "reconciliationState"))
                : null,
            ReadString(projection, "authorityDecisionId"),
            ReadString(projection, "lastKnownGoodReference"),
            ReadString(projection, "resumeEligibility"),
            ReadString(projection, "interruptionCause"),
            ReadString(projection, "evidenceStatus"),
            ReadString(projection, "updatedAt"));
    }

    private static bool TryGetObject(JsonElement element, string name, out JsonElement value)
    {
        value = default;
        return element.ValueKind == JsonValueKind.Object
            && element.TryGetProperty(name, out value)
            && value.ValueKind == JsonValueKind.Object;
    }

    internal static SupervisorTaskSummary? ReadTaskSummary(JsonElement element)
    {
        if (element.ValueKind != JsonValueKind.Object
            || ReadString(element, "taskId") is not { Length: > 0 } taskId)
        {
            return null;
        }

        return new SupervisorTaskSummary(
            taskId,
            ReadString(element, "state") ?? "UNKNOWN",
            ReadUInt64(element, "revision") ?? 0,
            ReadString(element, "reason") ?? string.Empty);
    }

    private static string? ReadString(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
        && element.TryGetProperty(name, out var value)
        && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;

    private static List<string> ReadStringArray(JsonElement element, string name)
    {
        if (element.ValueKind != JsonValueKind.Object
            || !element.TryGetProperty(name, out var value)
            || value.ValueKind != JsonValueKind.Array)
        {
            return [];
        }

        var items = new List<string>();
        foreach (var item in value.EnumerateArray())
        {
            if (item.ValueKind == JsonValueKind.String && item.GetString() is { } text)
            {
                items.Add(text);
            }
        }

        return items;
    }

    private static ulong? ReadUInt64(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
        && element.TryGetProperty(name, out var value)
        && value.TryGetUInt64(out var parsed)
            ? parsed
            : null;
}
