using System.Text.Json;

namespace Nirman.App.Presentation;

/// <summary>
/// The seven authoritative projection types of technical architecture §81.1.
/// Each is fed only by durable events; none is inferred from model text or from
/// what the interface happens to have displayed.
/// </summary>
public enum EventProjectionKind
{
    /// <summary>The task projection.</summary>
    Tasks,

    /// <summary>The worker projection.</summary>
    Workers,

    /// <summary>The preview projection.</summary>
    Preview,

    /// <summary>The artifact projection.</summary>
    Artifacts,

    /// <summary>The evidence projection.</summary>
    Evidence,

    /// <summary>The delivery and export projection.</summary>
    Delivery,

    /// <summary>The background-continuity projection.</summary>
    Continuity,
}

/// <summary>
/// One durable event as the supervisor's replay returned it, mirroring
/// <c>EventRecord</c> in <c>crates/nirman-control-plane/src/ledger.rs</c>.
/// </summary>
/// <param name="ProjectId">The project the event belongs to.</param>
/// <param name="Sequence">The per-project durable sequence.</param>
/// <param name="EventType">The durable event type.</param>
/// <param name="TaskId">The task the event concerns, when it concerns one.</param>
/// <param name="Payload">The event payload.</param>
/// <param name="RecordedAt">The recording time, in epoch seconds.</param>
public sealed record SupervisorEventRecord(
    string ProjectId,
    ulong Sequence,
    string EventType,
    string? TaskId,
    JsonElement Payload,
    ulong RecordedAt)
{
    /// <summary>The projection this event feeds, or null when the type is not mapped.</summary>
    public EventProjectionKind? Projection => EventStreamProjection.KindOf(EventType);
}

/// <summary>What advancing one projection produced.</summary>
/// <param name="Kind">The projection type.</param>
/// <param name="LastSequence">The highest sequence applied to it.</param>
/// <param name="EventCount">How many events it has applied.</param>
/// <param name="LastEventType">The type of the last event applied.</param>
/// <param name="StaleReason">Why it may not be trusted, when it may not be.</param>
public sealed record ProjectionBucket(
    EventProjectionKind Kind,
    ulong LastSequence,
    int EventCount,
    string? LastEventType,
    string? StaleReason,
    JsonElement? LastPayload = null)
{
    /// <summary>Whether the projection is marked stale.</summary>
    public bool IsStale => StaleReason is not null;

    /// <summary>Whether the projection has seen a durable event.</summary>
    public bool HasEvents => EventCount > 0;
}

/// <summary>The outcome of applying one durable event to the stream.</summary>
public enum EventApplyOutcome
{
    /// <summary>The event was contiguous and advanced the cursor.</summary>
    Applied,

    /// <summary>The event was at or below the cursor and changed nothing.</summary>
    Duplicate,

    /// <summary>The event skipped a sequence; replay from the cursor is required.</summary>
    Gap,

    /// <summary>The stream is stale and refuses to advance until a snapshot cutover.</summary>
    Stale,

    /// <summary>The event could not be read.</summary>
    Malformed,
}

/// <summary>The replay statuses the supervisor reports (build spec §76.3).</summary>
public enum ReplayOutcome
{
    /// <summary>The client already holds the durable head.</summary>
    UpToDate,

    /// <summary>A contiguous run of events was replayed.</summary>
    Replayed,

    /// <summary>The events do not start at the next sequence the client needs.</summary>
    Gap,

    /// <summary>The client's cursor is beyond the durable head.</summary>
    CursorAhead,

    /// <summary>A concurrent writer kept moving the head; replay again.</summary>
    RetryRequired,

    /// <summary>The supervisor reported a status this build does not know.</summary>
    Unknown,
}

/// <summary>The parsed result of one replay.</summary>
/// <param name="Status">The supervisor's replay status.</param>
/// <param name="SnapshotRevision">The revision the snapshot and events share.</param>
/// <param name="Events">The contiguous events after the client's cursor.</param>
/// <param name="Problems">Shapes or tokens that could not be read.</param>
public sealed record ReplayReadResult(
    ReplayOutcome Status,
    ulong SnapshotRevision,
    IReadOnlyList<SupervisorEventRecord> Events,
    IReadOnlyList<string> Problems)
{
    /// <summary>Whether the events may advance the projection.</summary>
    public bool Advances => Status is ReplayOutcome.UpToDate or ReplayOutcome.Replayed;
}

/// <summary>
/// The durable-event projection stream of build spec §76.3 and technical
/// architecture §81.1: a cursor, seven projection buckets, and the rule that a
/// gap pauses advancement instead of being skipped.
/// <para>
/// The stream is a reducer over durable events. It cannot invent an event, fill
/// a gap from local state, or clear a stale projection by itself: only an
/// accepted snapshot cutover does. When a gap is detected the caller replays
/// from <see cref="Cursor"/>; if replay cannot close the gap, the caller calls
/// <see cref="MarkStale"/> and the interface shows a stale projection until a
/// cutover succeeds.
/// </para>
/// </summary>
public sealed class EventProjectionReducer
{
    /// <summary>
    /// The durable event type the supervisor records for one task transition
    /// (<c>crates/nirman-control-plane/src/ledger.rs</c>).
    /// </summary>
    public const string TaskStateChangedEventType = DurableEventTypes.TaskStateChanged;

    private readonly Dictionary<EventProjectionKind, BucketState> _buckets = [];
    private readonly EventProjectionComposer _composer = new();
    private readonly List<string> _problems = [];
    private readonly HashSet<string> _problemTexts = new(StringComparer.Ordinal);

    /// <summary>Creates a stream at a durable cursor.</summary>
    /// <param name="cursor">The highest contiguous sequence already applied.</param>
    public EventProjectionReducer(ulong cursor = 0)
    {
        Cursor = cursor;
    }

    /// <summary>The highest contiguous sequence applied.</summary>
    public ulong Cursor { get; private set; }

    /// <summary>Whether any projection is stale and withheld from display.</summary>
    public bool IsStale => StaleReason is not null;

    /// <summary>Why the projections are stale, when they are.</summary>
    public string? StaleReason { get; private set; }

    /// <summary>The sequence a replay must resume from.</summary>
    public ulong ReplayFrom => Cursor;

    /// <summary>The seven projection buckets, in technical-architecture order.</summary>
    public IReadOnlyList<ProjectionBucket> Buckets =>
        [.. Enum.GetValues<EventProjectionKind>().Select(kind =>
            _buckets.TryGetValue(kind, out var state)
                ? new ProjectionBucket(
                    kind,
                    state.LastSequence,
                    state.EventCount,
                    state.LastEventType,
                    state.StaleReason,
                    _composer.Document(kind))
                : new ProjectionBucket(kind, 0, 0, null, StaleReason))];

    /// <summary>Everything the stream could not read or reconcile.</summary>
    public IReadOnlyList<string> Problems => _problems;

    /// <summary>
    /// The task projection of build spec §26.14 as the durable
    /// <c>task.state_changed</c> events reported it: one presentation record per
    /// task, keyed by task identity. This is the task projection the workspace
    /// renders; it is fed only by durable events.
    /// </summary>
    public IReadOnlyDictionary<string, TaskStatePresentation> TaskStates => _composer.TaskStates;

    /// <summary>
    /// The composed projection document of one projection: the record its
    /// durable events describe, with the facts those events did not report left
    /// absent. A caller reads a typed record out of it (<see
    /// cref="PreviewProjectionSnapshot.TryRead"/>, <see
    /// cref="ApprovalProjectionSnapshot.Read"/>, <see
    /// cref="TelemetryProjection.Read"/>, <see cref="EvidenceChainProjection.Read"/>).
    /// Null when the projection has seen no event.
    /// </summary>
    /// <param name="kind">The projection type.</param>
    /// <returns>The projection document, or null.</returns>
    public JsonElement? LatestPayload(EventProjectionKind kind) => _composer.Document(kind);

    /// <summary>
    /// Applies one durable event.
    /// </summary>
    /// <param name="record">The event as the supervisor replayed it.</param>
    /// <returns>
    /// <see cref="EventApplyOutcome.Applied"/> when the cursor advanced,
    /// <see cref="EventApplyOutcome.Duplicate"/> when it was already held,
    /// <see cref="EventApplyOutcome.Gap"/> when a sequence is missing, and
    /// <see cref="EventApplyOutcome.Stale"/> when the stream is withheld pending
    /// a snapshot cutover.
    /// </returns>
    public EventApplyOutcome Apply(SupervisorEventRecord record)
    {
        ArgumentNullException.ThrowIfNull(record);
        if (IsStale)
        {
            return EventApplyOutcome.Stale;
        }

        if (record.Sequence <= Cursor)
        {
            return EventApplyOutcome.Duplicate;
        }

        if (record.Sequence - Cursor > 1)
        {
            _problems.Add(
                $"The event stream skipped from sequence {Cursor} to {record.Sequence}; replay from {Cursor} is required.");
            return EventApplyOutcome.Gap;
        }

        var projection = record.Projection;
        if (projection is not { } kind)
        {
            // Reported once per type: a stream that repeats an unknown type
            // must not turn one unreadable kind into a wall of notes.
            AddProblem($"The event '{record.EventType}' feeds no known projection.");
        }
        else
        {
            var state = _buckets.TryGetValue(kind, out var existing) ? existing : new BucketState();
            state.LastSequence = record.Sequence;
            state.EventCount++;
            state.LastEventType = record.EventType;
            _buckets[kind] = state;
            _composer.Apply(record, kind);
            foreach (var note in _composer.DrainNotes())
            {
                AddProblem(note);
            }
        }

        Cursor = record.Sequence;
        return EventApplyOutcome.Applied;
    }

    /// <summary>
    /// Marks every projection stale. The interface withholds them until a
    /// snapshot cutover is accepted; no local state may stand in for the gap.
    /// </summary>
    /// <param name="reason">Why the projections cannot be trusted.</param>
    public void MarkStale(string reason)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(reason);
        StaleReason = reason;
        AddProblem(reason);
        foreach (var kind in Enum.GetValues<EventProjectionKind>())
        {
            var state = _buckets.TryGetValue(kind, out var existing) ? existing : new BucketState();
            state.StaleReason ??= reason;
            _buckets[kind] = state;
        }
    }

    /// <summary>
    /// Accepts one snapshot cutover atomically: the cursor moves to the
    /// snapshot's revision and staleness is cleared only because the supervisor
    /// supplied a snapshot at that revision (build spec §76.3).
    /// </summary>
    /// <param name="snapshotRevision">The revision the snapshot was taken at.</param>
    public void Cutover(ulong snapshotRevision)
    {
        Cursor = snapshotRevision;
        StaleReason = null;
        foreach (var kind in Enum.GetValues<EventProjectionKind>())
        {
            if (_buckets.TryGetValue(kind, out var state))
            {
                // BucketState is a value type: mutate the copy and write it back.
                state.StaleReason = null;
                _buckets[kind] = state;
            }
        }
    }

    /// <summary>
    /// Records one problem once. The reducer is a long-lived reducer over a
    /// replaying stream, so the same absence must not be reported once per
    /// event that repeats it.
    /// </summary>
    /// <param name="problem">The problem to record.</param>
    private void AddProblem(string problem)
    {
        if (_problemTexts.Add(problem))
        {
            _problems.Add(problem);
        }
    }

    private struct BucketState
    {
        public ulong LastSequence;
        public int EventCount;
        public string? LastEventType;
        public string? StaleReason;
    }
}

/// <summary>
/// Reads one durable event object of a replay (build spec §76.3) and maps a
/// durable event type to the projection it feeds. The reader mirrors the JSON
/// the supervisor writes in <c>crates/nirman-supervisor/src/replay.rs</c>; a
/// shape it cannot read is reported rather than guessed.
/// </summary>
public static class EventStreamProjection
{
    /// <summary>
    /// The exact durable event types that are not covered by a namespace
    /// prefix, mapped to the projection each one feeds. Every name here is a
    /// writer's own spelling (<see cref="DurableEventTypes"/>).
    /// </summary>
    private static readonly Dictionary<string, EventProjectionKind> ExactKinds = new(StringComparer.Ordinal)
    {
        [DurableEventTypes.ApprovalRequested] = EventProjectionKind.Tasks,
        [DurableEventTypes.ApprovalGranted] = EventProjectionKind.Tasks,
        [DurableEventTypes.ApprovalDenied] = EventProjectionKind.Tasks,
        [DurableEventTypes.ApprovalExpired] = EventProjectionKind.Tasks,
        [DurableEventTypes.DecisionResolve] = EventProjectionKind.Tasks,
        [DurableEventTypes.PreviewStart] = EventProjectionKind.Preview,
        [DurableEventTypes.PreviewStop] = EventProjectionKind.Preview,
        [DurableEventTypes.PreviewPromote] = EventProjectionKind.Preview,
        [DurableEventTypes.PreviewObservation] = EventProjectionKind.Preview,
        [DurableEventTypes.WorkerHandoffSubmit] = EventProjectionKind.Workers,
        [DurableEventTypes.WorkerHandoffAcknowledge] = EventProjectionKind.Workers,
        [DurableEventTypes.WorkerReconcile] = EventProjectionKind.Workers,
        [DurableEventTypes.WorkerStep] = EventProjectionKind.Workers,
        [DurableEventTypes.WorkerTaskClaim] = EventProjectionKind.Workers,
        [DurableEventTypes.ConversationContinue] = EventProjectionKind.Tasks,
        [DurableEventTypes.TaskSubmitInstruction] = EventProjectionKind.Tasks,
        [DurableEventTypes.EvidenceRecorded] = EventProjectionKind.Evidence,
        [DurableEventTypes.ValidationCompleted] = EventProjectionKind.Evidence,
        [DurableEventTypes.CertificationDecided] = EventProjectionKind.Evidence,
        [DurableEventTypes.CompletionDecided] = EventProjectionKind.Evidence,
        [DurableEventTypes.TaskStateChanged] = EventProjectionKind.Tasks,
        [DurableEventTypes.TaskTransitionRejected] = EventProjectionKind.Tasks,
        [DurableEventTypes.CheckpointRestored] = EventProjectionKind.Continuity,
        [DurableEventTypes.CheckpointSnapshot] = EventProjectionKind.Continuity,
        [DurableEventTypes.EnvironmentClassified] = EventProjectionKind.Continuity,
        [DurableEventTypes.EnvironmentToolchainProvisioned] = EventProjectionKind.Continuity,
        [DurableEventTypes.RuntimeRehydrated] = EventProjectionKind.Continuity,
        [DurableEventTypes.SettingsProviderUpdated] = EventProjectionKind.Continuity,
        [DurableEventTypes.ProjectOpened] = EventProjectionKind.Tasks,
        ["event.project_open"] = EventProjectionKind.Tasks,
        ["event.task_start"] = EventProjectionKind.Tasks,
        ["event.task_pause"] = EventProjectionKind.Tasks,
        ["event.task_resume"] = EventProjectionKind.Tasks,
        ["event.task_cancel"] = EventProjectionKind.Tasks,
        ["event.connection_reconnect"] = EventProjectionKind.Continuity,
        ["event.workspace_apply_patch"] = EventProjectionKind.Tasks,
        ["event.validation_run"] = EventProjectionKind.Evidence,
        ["event.artifact_build"] = EventProjectionKind.Artifacts,
        ["event.artifact_export"] = EventProjectionKind.Delivery,
        ["event.provider_execute"] = EventProjectionKind.Continuity,
        ["event.provider_test"] = EventProjectionKind.Continuity,
        ["event.settings_update_provider"] = EventProjectionKind.Continuity,
        ["event.agent_loop_run"] = EventProjectionKind.Tasks,
        ["event.android_construction_create"] = EventProjectionKind.Tasks,
        ["event.android_project_scaffold"] = EventProjectionKind.Tasks,
        ["event.android_requirements_evaluate"] = EventProjectionKind.Tasks,
        ["event.android_synthesis_build"] = EventProjectionKind.Tasks,
        ["event.android_toolchain_preflight"] = EventProjectionKind.Continuity,
    };

    /// <summary>
    /// The namespace prefixes of the durable record events, tested in order.
    /// Delivery is tested before the artifact prefix, because an export event is
    /// a delivery fact even though its type begins with <c>artifact.</c>
    /// </summary>
    private static readonly (string Prefix, EventProjectionKind Kind)[] PrefixKinds =
    [
        ("export.", EventProjectionKind.Delivery),
        ("delivery.", EventProjectionKind.Delivery),
        ("artifact.export.", EventProjectionKind.Delivery),
        ("evidence.", EventProjectionKind.Evidence),
        ("validation.", EventProjectionKind.Evidence),
        ("certification.", EventProjectionKind.Evidence),
        ("completion.", EventProjectionKind.Evidence),
        ("artifact.", EventProjectionKind.Artifacts),
        ("build.", EventProjectionKind.Artifacts),
        ("worker.", EventProjectionKind.Workers),
        ("preview.", EventProjectionKind.Preview),
        ("continuity.", EventProjectionKind.Continuity),
        ("connection.", EventProjectionKind.Continuity),
        ("device.", EventProjectionKind.Continuity),
        ("environment.", EventProjectionKind.Continuity),
        ("provider.", EventProjectionKind.Continuity),
        ("settings.provider.", EventProjectionKind.Continuity),
        ("runtime.", EventProjectionKind.Continuity),
        ("checkpoint.", EventProjectionKind.Continuity),
        ("task.", EventProjectionKind.Tasks),
        ("project.", EventProjectionKind.Tasks),
        ("session.", EventProjectionKind.Tasks),
        ("conversation.", EventProjectionKind.Tasks),
        ("tool.", EventProjectionKind.Tasks),
        ("android.", EventProjectionKind.Tasks),
        ("approval_", EventProjectionKind.Tasks),
    ];

    /// <summary>
    /// Maps a durable event type to the projection it feeds. The exact durable
    /// names are tried first, then the namespaces, so a record event and the
    /// registry's command event for the same fact land in the same projection.
    /// </summary>
    /// <param name="eventType">The durable event type.</param>
    /// <returns>The projection, or null when the type is not part of the protocol.</returns>
    public static EventProjectionKind? KindOf(string? eventType)
    {
        if (string.IsNullOrWhiteSpace(eventType))
        {
            return null;
        }

        if (ExactKinds.TryGetValue(eventType, out var exact))
        {
            return exact;
        }

        foreach (var (prefix, kind) in PrefixKinds)
        {
            if (eventType.StartsWith(prefix, StringComparison.Ordinal))
            {
                return kind;
            }
        }

        return null;
    }

    /// <summary>Reads the snapshot revision and the replayed events of one response.</summary>
    /// <param name="result">The response's inline result object.</param>
    /// <param name="reportedRevision">The projection revision the envelope carried.</param>
    /// <returns>The parsed replay.</returns>
    public static ReplayReadResult ReadReplay(JsonElement result, ulong reportedRevision)
    {
        var problems = new List<string>();
        var status = ReplayOutcome.UpToDate;
        var revision = reportedRevision;
        var events = new List<SupervisorEventRecord>();
        if (result.ValueKind != JsonValueKind.Object)
        {
            problems.Add($"The replay result was a JSON {result.ValueKind}, not an object.");
            return new ReplayReadResult(ReplayOutcome.Unknown, revision, events, problems);
        }

        if (result.TryGetProperty("projectionRevision", out var revisionElement)
            && revisionElement.TryGetUInt64(out var parsedRevision))
        {
            revision = parsedRevision;
        }

        if (result.TryGetProperty("replay", out var replay)
            && replay.ValueKind == JsonValueKind.Object)
        {
            var token = ReadString(replay, "status");
            status = token switch
            {
                "UP_TO_DATE" => ReplayOutcome.UpToDate,
                "REPLAYED" => ReplayOutcome.Replayed,
                "GAP" => ReplayOutcome.Gap,
                "CURSOR_AHEAD" => ReplayOutcome.CursorAhead,
                "RETRY_REQUIRED" => ReplayOutcome.RetryRequired,
                _ => ReplayOutcome.Unknown,
            };
            if (status == ReplayOutcome.Unknown)
            {
                problems.Add($"The supervisor reported replay status '{token ?? "none"}', which this build does not know.");
            }
        }

        if (result.TryGetProperty("events", out var eventArray) && eventArray.ValueKind == JsonValueKind.Array)
        {
            foreach (var element in eventArray.EnumerateArray())
            {
                if (ReadEvent(element) is { } record)
                {
                    events.Add(record);
                }
                else
                {
                    problems.Add("A replayed event could not be read.");
                }
            }
        }

        return new ReplayReadResult(status, revision, events, problems);
    }

    /// <summary>Reads one durable event object.</summary>
    /// <param name="element">The event object.</param>
    /// <returns>The event, or null when it carries no sequence or type.</returns>
    public static SupervisorEventRecord? ReadEvent(JsonElement element)
    {
        if (element.ValueKind != JsonValueKind.Object)
        {
            return null;
        }

        var eventType = ReadString(element, "eventType");
        if (string.IsNullOrWhiteSpace(eventType)
            || !element.TryGetProperty("sequence", out var sequenceElement)
            || !sequenceElement.TryGetUInt64(out var sequence))
        {
            return null;
        }

        return new SupervisorEventRecord(
            ReadString(element, "projectId") ?? string.Empty,
            sequence,
            eventType,
            ReadString(element, "taskId"),
            element.TryGetProperty("payload", out var payload) ? payload.Clone() : default,
            element.TryGetProperty("recordedAt", out var recorded) && recorded.TryGetUInt64(out var at) ? at : 0);
    }

    private static string? ReadString(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;
}
