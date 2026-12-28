using System.Text.Json;
using System.Text.Json.Nodes;

namespace Nirman.App.Presentation;

/// <summary>
/// Composes the seven authoritative projection documents of technical
/// architecture §81.1 from the durable events the supervisor commits
/// (<c>crates/nirman-supervisor/src</c>, <c>crates/nirman-control-plane/src</c>).
/// <para>
/// The composer is pure and deterministic: every field it writes is either a
/// field of the event payload, a value the canonical projection types derive
/// from those fields, or an explicit absence. It never fills a field the
/// supervisor did not report, and everything it cannot state it records in
/// <see cref="DrainNotes"/> so the interface can say what is missing.
/// </para>
/// </summary>
internal sealed class EventProjectionComposer
{
    private static readonly string[] DimensionNames =
    [
        "uiConnectionState",
        "hostState",
        "deviceAvailabilityState",
        "providerAvailabilityState",
        "leaseState",
        "reconciliationState",
    ];

    private readonly Dictionary<EventProjectionKind, JsonElement?> _lastRaw = [];
    private readonly Dictionary<EventProjectionKind, JsonElement?> _documents = [];
    private readonly Dictionary<string, TaskStatePresentation> _taskStates = new(StringComparer.Ordinal);
    private readonly Dictionary<string, TaskTransitionFacts> _transitions = new(StringComparer.Ordinal);
    private readonly Dictionary<string, ulong> _taskRevisions = new(StringComparer.Ordinal);
    private readonly Dictionary<string, ApprovalFacts> _approvals = new(StringComparer.Ordinal);
    private readonly Dictionary<EvidenceChainStage, EvidenceStepFacts> _evidence = [];
    private readonly Dictionary<string, string> _dimensions = new(StringComparer.Ordinal);
    private readonly List<string> _notes = [];
    private string? _deviceSessionId;
    private string? _lastCheckpointId;
    private string? _lastEvidenceId;
    private bool _notedEvidenceFreshness;
    private bool _notedValidationLink;
    private bool _notedContinuityAbsence;
    private bool _notedTelemetryAbsence;
    private bool _notedApprovalCardFields;

    /// <summary>The task projection of build spec §26.14, keyed by task identity.</summary>
    public IReadOnlyDictionary<string, TaskStatePresentation> TaskStates => _taskStates;

    /// <summary>Applies one durable event to the projection it feeds.</summary>
    /// <param name="record">The replayed event.</param>
    /// <param name="kind">The projection the event type maps to.</param>
    public void Apply(SupervisorEventRecord record, EventProjectionKind kind)
    {
        ArgumentNullException.ThrowIfNull(record);
        _lastRaw[kind] = record.Payload.ValueKind is JsonValueKind.Undefined or JsonValueKind.Null
            ? null
            : record.Payload;
        ReadFacts(record);
        _documents[kind] = Compose(kind);
    }

    /// <summary>The composed projection document, or null when nothing was projected.</summary>
    /// <param name="kind">The projection type.</param>
    /// <returns>The document.</returns>
    public JsonElement? Document(EventProjectionKind kind) =>
        _documents.TryGetValue(kind, out var document) ? document : null;

    /// <summary>Returns the composition notes recorded since the last call.</summary>
    /// <returns>Every named absence or unreadable shape.</returns>
    public IReadOnlyList<string> DrainNotes()
    {
        if (_notes.Count == 0)
        {
            return [];
        }

        var drained = _notes.ToArray();
        _notes.Clear();
        return drained;
    }

    private void ReadFacts(SupervisorEventRecord record)
    {
        switch (record.EventType)
        {
            case DurableEventTypes.TaskStateChanged:
                ReadTaskTransition(record);
                break;
            case DurableEventTypes.ApprovalRequested:
            case DurableEventTypes.ApprovalGranted:
            case DurableEventTypes.ApprovalDenied:
            case DurableEventTypes.ApprovalExpired:
                ReadApproval(record);
                break;
            case DurableEventTypes.DecisionResolve:
                ReadDecision(record);
                break;
            case DurableEventTypes.DeviceSessionStarted:
                ReadDeviceSessionStarted(record);
                break;
            case DurableEventTypes.DeviceSessionEnded:
                ReadDeviceSessionEnded(record);
                break;
            case DurableEventTypes.RuntimeRehydrated:
                _dimensions["hostState"] = "RECOVERING";
                break;
            case DurableEventTypes.CheckpointSnapshot:
            case DurableEventTypes.CheckpointRestored:
                _lastCheckpointId = ReadString(record.Payload, "checkpointId") ?? _lastCheckpointId;
                break;
            case DurableEventTypes.EvidenceRecorded:
                ReadEvidenceRecord(record);
                break;
            case DurableEventTypes.ValidationCompleted:
                ReadValidationResult(record);
                break;
            case DurableEventTypes.CertificationDecided:
                ReadCertificationDecision(record);
                break;
            case DurableEventTypes.CompletionDecided:
                ReadCompletionDecision(record);
                break;
            default:
                break;
        }
    }

    private void ReadTaskTransition(SupervisorEventRecord record)
    {
        if (string.IsNullOrWhiteSpace(record.TaskId))
        {
            Note($"The task transition at sequence {record.Sequence} names no task.");
            return;
        }

        if (record.Payload.ValueKind != JsonValueKind.Object
            || ReadString(record.Payload, "to") is not { Length: > 0 } to)
        {
            Note($"The task transition for '{record.TaskId}' at sequence {record.Sequence} names no target state.");
            return;
        }

        var revision = ReadUnsigned(record.Payload, "revision") ?? 0;
        if (_taskRevisions.TryGetValue(record.TaskId, out var known) && revision < known)
        {
            return;
        }

        _taskRevisions[record.TaskId] = revision;
        var presentation = TaskStateProjection.Project(to);
        _taskStates[record.TaskId] = presentation;
        _transitions[record.TaskId] = new TaskTransitionFacts(
            to,
            ReadString(record.Payload, "reason"),
            revision,
            record.Sequence,
            presentation.NeedsAttention);
    }

    private void ReadApproval(SupervisorEventRecord record)
    {
        var requestId = ReadString(record.Payload, "requestId");
        if (string.IsNullOrWhiteSpace(requestId))
        {
            Note($"The approval event '{record.EventType}' at sequence {record.Sequence} names no request.");
            return;
        }

        if (!_approvals.TryGetValue(requestId, out var facts))
        {
            facts = new ApprovalFacts();
            _approvals[requestId] = facts;
        }

        if (record.Sequence < facts.LastSequence)
        {
            return;
        }

        facts.LastSequence = record.Sequence;
        facts.RequestId = requestId;
        facts.TaskId = ReadString(record.Payload, "taskId") ?? facts.TaskId ?? record.TaskId;
        facts.BoundActionHash = ReadString(record.Payload, "boundActionHash") ?? facts.BoundActionHash;
        facts.PolicyRule = ReadString(record.Payload, "policyRule") ?? facts.PolicyRule;
        facts.RiskClass = ReadString(record.Payload, "riskClass") ?? facts.RiskClass;
        facts.State = ReadString(record.Payload, "state") ?? facts.State;
        facts.ProjectionRevision = ReadUnsigned(record.Payload, "projectionRevision") ?? facts.ProjectionRevision;
        facts.ExpiryReason = ReadString(record.Payload, "expiryReason") ?? facts.ExpiryReason;
        ReadCardFields(record.Payload, facts);
    }

    private void ReadDecision(SupervisorEventRecord record)
    {
        var requestId = ReadString(record.Payload, "requestId");
        if (string.IsNullOrWhiteSpace(requestId))
        {
            Note($"The decision event at sequence {record.Sequence} names no request.");
            return;
        }

        if (!_approvals.TryGetValue(requestId, out var facts))
        {
            facts = new ApprovalFacts();
            _approvals[requestId] = facts;
        }

        if (record.Sequence < facts.LastSequence)
        {
            return;
        }

        facts.LastSequence = record.Sequence;
        facts.RequestId = requestId;
        facts.TaskId ??= ReadString(record.Payload, "taskId") ?? record.TaskId;
        facts.State = ReadString(record.Payload, "state") ?? facts.State;
        facts.Choice = ReadString(record.Payload, "choice") ?? facts.Choice;
        facts.Scope = ReadString(record.Payload, "scope") ?? facts.Scope;
        facts.ProjectionRevision = ReadUnsigned(record.Payload, "projectionRevision") ?? facts.ProjectionRevision;
        ReadCardFields(record.Payload, facts);
    }

    private static void ReadCardFields(JsonElement payload, ApprovalFacts facts)
    {
        facts.Operation = ReadString(payload, "operation") ?? facts.Operation;
        facts.PolicyReason = ReadString(payload, "policyReason") ?? facts.PolicyReason;
        facts.OwningAuthority = ReadString(payload, "owningAuthority") ?? facts.OwningAuthority;
        facts.Consequence = ReadString(payload, "consequence") ?? facts.Consequence;
        if (payload.TryGetProperty("choices", out var choices) && choices.ValueKind == JsonValueKind.Array)
        {
            facts.Choices = JsonNode.Parse(choices.GetRawText());
        }
    }

    private void ReadDeviceSessionStarted(SupervisorEventRecord record)
    {
        _dimensions["deviceAvailabilityState"] = "AVAILABLE";
        _deviceSessionId = ReadString(record.Payload, "emulatorSessionId") ?? _deviceSessionId;
    }

    private void ReadDeviceSessionEnded(SupervisorEventRecord record)
    {
        var ended = ReadString(record.Payload, "emulatorSessionId");
        if (_deviceSessionId is { Length: > 0 } current
            && ended is { Length: > 0 }
            && !string.Equals(current, ended, StringComparison.Ordinal))
        {
            return;
        }

        _dimensions["deviceAvailabilityState"] = "UNAVAILABLE";
        _deviceSessionId = ended ?? _deviceSessionId;
    }

    private void ReadEvidenceRecord(SupervisorEventRecord record)
    {
        if (!record.Payload.TryGetProperty("record", out var evidence) || evidence.ValueKind != JsonValueKind.Object)
        {
            Note($"The evidence event at sequence {record.Sequence} carries no 'record', so no step is projected.");
            return;
        }

        var evidenceId = ReadString(evidence, "evidenceId");
        if (string.IsNullOrWhiteSpace(evidenceId))
        {
            Note($"The evidence record at sequence {record.Sequence} carries no 'evidenceId'.");
            return;
        }

        var supersededBy = ReadString(evidence, "supersededBy");
        var type = ReadString(evidence, "type") ?? "unclassified";
        var result = ReadString(evidence, "result") ?? "UNRESOLVED";
        var dependencies = ReadStringList(evidence, "dependencyIds");
        _lastEvidenceId = evidenceId;
        _evidence[EvidenceChainStage.EvidenceRecord] = new EvidenceStepFacts(
            EvidenceChainStage.EvidenceRecord,
            evidenceId,
            $"{type}: {result}",
            supersededBy is { Length: > 0 } ? "INVALIDATED" : "UNRESOLVED",
            dependencies,
            supersededBy is { Length: > 0 } ? $"superseded by '{supersededBy}'" : null,
            record.Sequence,
            ReadString(record.Payload, "provenance"));

        if (!_notedEvidenceFreshness)
        {
            _notedEvidenceFreshness = true;
            Note(
                "The evidence record carries no freshness token: it has a result and a capture time, but no "
                + "VERIFIED or FRESH marker, so no evidence step is counted as fresh.");
        }
    }

    private void ReadValidationResult(SupervisorEventRecord record)
    {
        var validationResultId = ReadString(record.Payload, "validationResultId");
        var classification = ReadString(record.Payload, "classification") ?? "UNRESOLVED";
        var outcome = ReadString(record.Payload, "outcome");
        var program = ReadString(record.Payload, "program") ?? "a command";
        var exitCode = ReadUnsigned(record.Payload, "exitCode");
        var timedOut = record.Payload.TryGetProperty("timedOut", out var timed)
            && timed.ValueKind == JsonValueKind.True;
        var status = outcome is { Length: > 0 }
            ? $"{classification} ({outcome})"
            : classification;
        var detail = timedOut
            ? $"{program} timed out: {status}"
            : exitCode is { } code
                ? $"{program}: {status} (exit {code})"
                : $"{program}: {status}";
        var dependencies = ReadStringList(record.Payload, "evidenceIds");
        if (dependencies.Count == 0
            && ReadString(record.Payload, "evidenceId") is { Length: > 0 } evidenceId)
        {
            dependencies.Add(evidenceId);
        }

        var freshness = ReadString(record.Payload, "freshness");
        var effectiveFreshness = freshness is "FRESH" or "STALE" or "INVALIDATED"
            ? freshness
            : "UNRESOLVED";
        _evidence[EvidenceChainStage.ValidationResult] = new EvidenceStepFacts(
            EvidenceChainStage.ValidationResult,
            validationResultId is { Length: > 0 }
                ? validationResultId
                : FormattableString.Invariant($"validation.completed:{record.Sequence}"),
            detail,
            effectiveFreshness,
            dependencies,
            null,
            record.Sequence,
            null);

        if (dependencies.Count == 0 && !_notedValidationLink)
        {
            _notedValidationLink = true;
            Note(
                "A validation result is committed without an evidence dependency, so the chain cannot link it "
                + "to the evidence record it validates.");
        }
    }

    private void ReadCertificationDecision(SupervisorEventRecord record)
    {
        var certificationId = ReadString(record.Payload, "certificationId")
            ?? FormattableString.Invariant($"certification.decided:{record.Sequence}");
        var outcome = ReadString(record.Payload, "outcome") ?? "NOT_CERTIFIED";
        var gateCount = ReadUnsigned(record.Payload, "gateCount") ?? 0;
        var dependencies = ReadStringList(record.Payload, "dependencies");
        if (dependencies.Count == 0
            && ReadString(record.Payload, "validationResultId") is { Length: > 0 } validationResultId)
        {
            dependencies.Add(validationResultId);
        }

        var freshness = ReadString(record.Payload, "freshness");
        var effectiveFreshness = string.Equals(outcome, "CERTIFIED", StringComparison.Ordinal)
            ? (freshness is { Length: > 0 } f ? f : "FRESH")
            : (freshness is "INVALIDATED" or "STALE" ? freshness : "UNRESOLVED");
        var blockingReasons = ReadStringList(record.Payload, "blockingReasons");
        var invalidationReason = blockingReasons.Count > 0 ? string.Join("; ", blockingReasons) : null;

        _evidence[EvidenceChainStage.CertificationDecision] = new EvidenceStepFacts(
            EvidenceChainStage.CertificationDecision,
            certificationId,
            $"{outcome} ({gateCount} gates)",
            effectiveFreshness,
            dependencies,
            invalidationReason,
            record.Sequence,
            null);
    }

    private void ReadCompletionDecision(SupervisorEventRecord record)
    {
        var completionId = ReadString(record.Payload, "completionId")
            ?? FormattableString.Invariant($"completion.decided:{record.Sequence}");
        var state = ReadString(record.Payload, "state") ?? "NOT_COMPLETE";
        var dependencies = ReadStringList(record.Payload, "dependencies");
        if (dependencies.Count == 0
            && _evidence.TryGetValue(EvidenceChainStage.CertificationDecision, out var cert))
        {
            dependencies.Add(cert.Id);
        }

        var evidenceIds = ReadStringList(record.Payload, "evidenceIds");
        var blockingReasons = ReadStringList(record.Payload, "blockingReasons");
        var invalidationReason = blockingReasons.Count > 0 ? string.Join("; ", blockingReasons) : null;
        var effectiveFreshness = string.Equals(state, "COMPLETED", StringComparison.Ordinal) && evidenceIds.Count > 0
            ? "FRESH"
            : "UNRESOLVED";

        _evidence[EvidenceChainStage.CompletionDecision] = new EvidenceStepFacts(
            EvidenceChainStage.CompletionDecision,
            completionId,
            $"{state} ({evidenceIds.Count} evidence)",
            effectiveFreshness,
            dependencies,
            invalidationReason,
            record.Sequence,
            null);
    }

    private JsonElement? Compose(EventProjectionKind kind) => kind switch
    {
        EventProjectionKind.Tasks => ComposeTasks(),
        EventProjectionKind.Workers => ComposeWorkers(),
        EventProjectionKind.Preview => ComposePreview(),
        EventProjectionKind.Evidence => ComposeEvidence(),
        EventProjectionKind.Continuity => ComposeContinuity(),
        _ => Finish(Merge(kind)),
    };

    private JsonElement? ComposeTasks()
    {
        var document = Merge(EventProjectionKind.Tasks);
        if (_taskStates.Count > 0)
        {
            var states = new JsonObject();
            foreach (var (taskId, presentation) in _taskStates.OrderBy(entry => entry.Key, StringComparer.Ordinal))
            {
                states[taskId] = presentation.Token;
            }

            document["taskStates"] = states;
        }

        document["approvals"] = ApprovalArray();
        document["telemetry"] = Telemetry();
        return Finish(document);
    }

    private JsonElement? ComposeWorkers()
    {
        var document = Merge(EventProjectionKind.Workers);
        document["telemetry"] = Telemetry();
        return Finish(document);
    }

    private JsonElement? ComposeContinuity()
    {
        var document = Merge(EventProjectionKind.Continuity);
        if (!document.ContainsKey("continuityDimensions") && _dimensions.Count > 0)
        {
            var dimensions = new JsonObject();
            foreach (var name in DimensionNames)
            {
                dimensions[name] = _dimensions.TryGetValue(name, out var token)
                    ? token
                    : ContinuityDimensions.Unreported;
            }

            document["continuityDimensions"] = dimensions;
        }

        if (_lastCheckpointId is { Length: > 0 } checkpoint)
        {
            document["checkpointId"] ??= checkpoint;
        }

        if (_deviceSessionId is { Length: > 0 } session)
        {
            document["emulatorSessionId"] ??= session;
        }

        document["approvals"] = ApprovalArray();
        document["telemetry"] = Telemetry();

        if (!_notedContinuityAbsence)
        {
            _notedContinuityAbsence = true;
            var unreported = DimensionNames.Where(name => !_dimensions.ContainsKey(name)).ToArray();
            if (unreported.Length > 0)
            {
                Note(
                    "No durable continuity record was projected, so the dimension(s) "
                    + string.Join(", ", unreported.Select(name => $"'{name}'"))
                    + " are unreported and the aggregate is never shown as healthy.");
            }
        }

        return Finish(document);
    }

    private JsonElement? ComposePreview()
    {
        if (!_lastRaw.TryGetValue(EventProjectionKind.Preview, out var raw)
            || raw is not { ValueKind: JsonValueKind.Object } element)
        {
            return null;
        }

        var session = element.TryGetProperty("session", out var sessionElement)
            && sessionElement.ValueKind == JsonValueKind.Object
                ? sessionElement
                : element;
        var request = session.TryGetProperty("request", out var requestElement)
            && requestElement.ValueKind == JsonValueKind.Object
                ? requestElement
                : session;

        var document = new JsonObject();
        CopyText(document, session, "taskId");
        CopyText(document, session, "previewRevisionId");
        CopyText(document, request, "previewRevisionId");
        CopyText(document, request, "projectRevisionId");
        CopyText(document, request, "checkpointId");
        CopyText(document, request, "sourceFingerprint");
        CopyText(document, request, "assetManifestVersion");
        CopyText(document, request, "technologyPlanVersion");
        CopyText(document, request, "buildIdentity");
        CopyText(document, session, "androidProfile");
        CopyText(document, session, "artifactId");
        CopyText(document, session, "artifactFingerprint");
        CopyText(document, session, "deviceId");
        CopyText(document, session, "emulatorSessionId");
        CopyText(document, session, "stage");
        CopyText(document, session, "invalidatedReason");
        CopyText(document, session, "truthLabel");
        CopyUnsigned(document, session, "transportGeneration");
        CopyUnsigned(document, session, "cursor");
        CopyUnsigned(document, session, "updatedAt");
        CopyUnsigned(document, element, "recordedAt");
        if (session.TryGetProperty("launch", out var launch) && launch.ValueKind == JsonValueKind.Object)
        {
            document["launch"] = JsonNode.Parse(launch.GetRawText());
        }

        if (session.TryGetProperty("lastKnownGood", out var lastKnownGood)
            && lastKnownGood.ValueKind == JsonValueKind.Object)
        {
            CopyText(document, lastKnownGood, "previewRevisionId", "lastKnownGoodPreviewRevisionId");
        }

        // The authority token is the one field the preview surface must state,
        // and it is carried under 'authorityState' by the session record and
        // under 'previewAuthorityState' by the schema. Both names are written so
        // a reader that expects either finds the value the supervisor sent.
        var authority = ReadString(session, "authorityState") ?? ReadString(session, "previewAuthorityState");
        if (authority is { Length: > 0 })
        {
            document["authorityState"] = authority;
            document["previewAuthorityState"] = authority;
        }
        else
        {
            Note(
                "The preview event carries no 'previewAuthorityState', so the preview surface cannot state where "
                + "the preview is.");
        }

        if (ReadString(session, "truthLabel") is null && ReadString(session, "label") is null)
        {
            Note(
                "The preview event carries no §71 truth label, so the preview surface states the authority state "
                + "and never a truth claim.");
        }

        CopyText(document, session, "previewId", "previewRevisionId");
        return Finish(document);
    }

    private JsonElement? ComposeEvidence()
    {
        var document = Merge(EventProjectionKind.Evidence);
        if (_evidence.Count > 0)
        {
            var steps = new JsonArray();
            foreach (var stage in EvidenceChainProjection.OrderedStages)
            {
                if (!_evidence.TryGetValue(stage, out var step))
                {
                    continue;
                }

                var entry = new JsonObject
                {
                    ["stage"] = StageToken(step.Stage),
                    ["id"] = step.Id,
                    ["summary"] = step.Summary,
                    ["freshness"] = step.Freshness,
                    ["sequence"] = step.Sequence,
                };
                if (step.Dependencies.Count > 0)
                {
                    entry["dependencies"] = new JsonArray(
                        [.. step.Dependencies.Select(dependency => (JsonNode)JsonValue.Create(dependency)!)]);
                }

                if (step.InvalidationReason is { Length: > 0 } reason)
                {
                    entry["invalidationReason"] = reason;
                }

                if (step.Provenance is { Length: > 0 } provenance)
                {
                    entry["provenance"] = provenance;
                }

                steps.Add(entry);
            }

            document["steps"] = steps;
            document["evidenceId"] = _lastEvidenceId;
            var missing = EvidenceChainProjection.OrderedStages
                .Where(stage => !_evidence.ContainsKey(stage))
                .ToArray();
            if (missing.Length > 0)
            {
                Note(
                    "No durable record exists for the evidence chain stage(s) "
                    + string.Join(", ", missing.Select(StageToken))
                    + "; completion is not supported by this chain.");
            }
        }
        else
        {
            Note("No evidence record has been projected, so the evidence view has nothing to show yet.");
        }

        return Finish(document);
    }

    private JsonArray ApprovalArray()
    {
        var approvals = new JsonArray();
        var pending = _approvals.Values
            .Where(facts => string.Equals(facts.State, ApprovalCard.Pending, StringComparison.Ordinal)
                || facts.State is null)
            .OrderBy(facts => facts.ProjectionRevision ?? 0)
            .ThenBy(facts => facts.RequestId, StringComparer.Ordinal)
            .ToArray();

        foreach (var facts in pending)
        {
            var entry = new JsonObject
            {
                ["id"] = facts.RequestId,
                ["requestId"] = facts.RequestId,
                ["state"] = facts.State ?? ApprovalCard.Pending,
            };
            SetIfPresent(entry, "taskId", facts.TaskId);
            SetIfPresent(entry, "boundActionHash", facts.BoundActionHash);
            SetIfPresent(entry, "policyRule", facts.PolicyRule);
            SetIfPresent(entry, "riskClass", facts.RiskClass);
            SetIfPresent(entry, "operation", facts.Operation);
            SetIfPresent(entry, "policyReason", facts.PolicyReason);
            SetIfPresent(entry, "owningAuthority", facts.OwningAuthority);
            SetIfPresent(entry, "consequence", facts.Consequence);
            SetIfPresent(entry, "choice", facts.Choice);
            SetIfPresent(entry, "scope", facts.Scope);
            SetIfPresent(entry, "expiryReason", facts.ExpiryReason);
            if (facts.Choices is not null)
            {
                entry["choices"] = facts.Choices.DeepClone();
            }

            if (facts.ProjectionRevision is { } revision)
            {
                entry["projectionRevision"] = revision;
            }

            var missing = MissingCardFields(facts);
            if (missing.Count > 0)
            {
                entry["missingFields"] = new JsonArray(
                    [.. missing.Select(name => (JsonNode)JsonValue.Create(name)!)]);
            }

            approvals.Add(entry);
        }

        if (pending.Length > 0 && !_notedApprovalCardFields)
        {
            var absent = pending.Select(MissingCardFields).FirstOrDefault(fields => fields.Count > 0);
            if (absent is not null)
            {
                _notedApprovalCardFields = true;
                Note(
                    "The durable approval event does not carry the Action Center card field(s) "
                    + string.Join(", ", absent.Select(name => $"'{name}'"))
                    + ", so a pending decision cannot be described until the supervisor projects them.");
            }
        }

        return approvals;
    }

    private static List<string> MissingCardFields(ApprovalFacts facts)
    {
        var values = new Dictionary<string, bool>(StringComparer.Ordinal)
        {
            ["operation"] = string.IsNullOrWhiteSpace(facts.Operation),
            ["policyReason"] = string.IsNullOrWhiteSpace(facts.PolicyReason),
            ["owningAuthority"] = string.IsNullOrWhiteSpace(facts.OwningAuthority),
            ["consequence"] = string.IsNullOrWhiteSpace(facts.Consequence),
            ["choices"] = facts.Choices is null,
        };
        return [.. ApprovalCard.CardFieldNames.Where(name => values[name])];
    }

    private JsonObject Telemetry()
    {
        var telemetry = new JsonObject();
        if (_lastCheckpointId is { Length: > 0 } checkpoint)
        {
            telemetry["lastCheckpointId"] = checkpoint;
        }

        var blocker = _transitions
            .Where(entry => entry.Value.NeedsAttention && !string.IsNullOrWhiteSpace(entry.Value.Reason))
            .OrderBy(entry => entry.Value.Sequence)
            .LastOrDefault();
        if (blocker.Value is { } transition)
        {
            telemetry["currentBlocker"] = transition.Reason;
        }

        if (telemetry.Count == 0 && !_notedTelemetryAbsence)
        {
            _notedTelemetryAbsence = true;
            Note(
                "The durable events carry no runtime telemetry (elapsed time, turns, provider requests, token usage, "
                + "or active worker count), so the telemetry surface states only what the events report.");
        }

        return telemetry;
    }

    private JsonObject Merge(EventProjectionKind kind)
    {
        if (_lastRaw.TryGetValue(kind, out var raw) && raw is { ValueKind: JsonValueKind.Object } element)
        {
            try
            {
                if (JsonNode.Parse(element.GetRawText()) is JsonObject parsed)
                {
                    return parsed;
                }
            }
            catch (JsonException)
            {
                Note($"The last '{kind}' event payload could not be read, so the projection states what it can.");
            }
        }

        return [];
    }

    private static JsonElement? Finish(JsonObject document) =>
        document.Count == 0 ? null : JsonSerializer.SerializeToElement(document);

    private static void CopyText(JsonObject document, JsonElement source, string name, string? asName = null)
    {
        if (ReadString(source, name) is { Length: > 0 } value)
        {
            document[asName ?? name] = value;
        }
    }

    private static void CopyUnsigned(JsonObject document, JsonElement source, string name)
    {
        if (ReadUnsigned(source, name) is { } value)
        {
            document[name] = value;
        }
    }

    private static void SetIfPresent(JsonObject entry, string name, string? value)
    {
        if (!string.IsNullOrWhiteSpace(value))
        {
            entry[name] = value;
        }
    }

    private static string StageToken(EvidenceChainStage stage) => stage switch
    {
        EvidenceChainStage.Observation => "OBSERVATION",
        EvidenceChainStage.EvidenceRecord => "EVIDENCE_RECORD",
        EvidenceChainStage.ValidationResult => "VALIDATION_RESULT",
        EvidenceChainStage.CertificationDecision => "CERTIFICATION_DECISION",
        EvidenceChainStage.CompletionDecision => "COMPLETION_DECISION",
        _ => "OBSERVATION",
    };

    private static string? ReadString(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
        && element.TryGetProperty(name, out var value)
        && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;

    private static ulong? ReadUnsigned(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
        && element.TryGetProperty(name, out var value)
        && value.TryGetUInt64(out var parsed)
            ? parsed
            : null;

    private static List<string> ReadStringList(JsonElement element, string name)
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
            if (item.ValueKind == JsonValueKind.String && item.GetString() is { Length: > 0 } text)
            {
                items.Add(text);
            }
        }

        return items;
    }

    private void Note(string text)
    {
        if (!_notes.Contains(text, StringComparer.Ordinal))
        {
            _notes.Add(text);
        }
    }

    private sealed record TaskTransitionFacts(
        string To,
        string? Reason,
        ulong Revision,
        ulong Sequence,
        bool NeedsAttention);

    private sealed class ApprovalFacts
    {
        public string RequestId { get; set; } = string.Empty;

        public string? TaskId { get; set; }

        public string? BoundActionHash { get; set; }

        public string? PolicyRule { get; set; }

        public string? RiskClass { get; set; }

        public string? State { get; set; }

        public string? Choice { get; set; }

        public string? Scope { get; set; }

        public string? ExpiryReason { get; set; }

        public string? Operation { get; set; }

        public string? PolicyReason { get; set; }

        public string? OwningAuthority { get; set; }

        public string? Consequence { get; set; }

        public JsonNode? Choices { get; set; }

        public ulong? ProjectionRevision { get; set; }

        public ulong LastSequence { get; set; }
    }

    private sealed record EvidenceStepFacts(
        EvidenceChainStage Stage,
        string Id,
        string Summary,
        string Freshness,
        IReadOnlyList<string> Dependencies,
        string? InvalidationReason,
        ulong Sequence,
        string? Provenance);
}
