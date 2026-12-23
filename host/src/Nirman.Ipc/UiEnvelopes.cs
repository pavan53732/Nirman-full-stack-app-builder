using System.Diagnostics.CodeAnalysis;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Nirman.Ipc;

/// <summary>
/// The authenticated command envelope (build spec §76.1), mirroring
/// <c>UICommandEnvelope</c> in <c>crates/nirman-ipc/src/lib.rs</c>.
/// </summary>
public sealed record UiCommandEnvelope
{
    /// <summary>Schema version of this envelope.</summary>
    public required int SchemaVersion { get; init; }

    /// <summary>Authenticated installation identity.</summary>
    public required string InstallationId { get; init; }

    /// <summary>User scope.</summary>
    public required string UserScope { get; init; }

    /// <summary>Project scope.</summary>
    public required string ProjectScope { get; init; }

    /// <summary>The command kind.</summary>
    public required string CommandKind { get; init; }

    /// <summary>The command payload.</summary>
    public required JsonElement Payload { get; init; }

    /// <summary>The projection revision the caller expects.</summary>
    public ulong ExpectedProjectionRevision { get; init; }

    /// <summary>Idempotency key for a retry-safe command.</summary>
    public string? IdempotencyKey { get; init; }

    /// <summary>Correlation identity.</summary>
    public required string CorrelationId { get; init; }

    /// <summary>Causation identity.</summary>
    public string? CausationId { get; init; }

    /// <summary>Sensitive-field policy name.</summary>
    public required string SensitiveFieldPolicy { get; init; }

    /// <summary>
    /// Builds an envelope at the current schema version with a fresh
    /// correlation identity.
    /// </summary>
    /// <param name="commandKind">A kind from <see cref="IpcContract.CommandKinds"/>.</param>
    /// <param name="projectScope">The project the command is bound to.</param>
    /// <param name="payload">The command payload.</param>
    /// <param name="installationId">The authenticated installation identity.</param>
    /// <param name="userScope">The user scope.</param>
    /// <param name="idempotencyKey">An optional retry key.</param>
    /// <param name="expectedProjectionRevision">The revision the caller expects.</param>
    /// <returns>The envelope.</returns>
    public static UiCommandEnvelope Create(
        string commandKind,
        string projectScope,
        JsonElement payload,
        string installationId,
        string userScope,
        string? idempotencyKey = null,
        ulong expectedProjectionRevision = 0)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(commandKind);
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        ArgumentException.ThrowIfNullOrWhiteSpace(installationId);
        ArgumentException.ThrowIfNullOrWhiteSpace(userScope);
        return new UiCommandEnvelope
        {
            SchemaVersion = IpcContract.SchemaVersion,
            InstallationId = installationId,
            UserScope = userScope,
            ProjectScope = projectScope,
            CommandKind = commandKind,
            Payload = payload,
            ExpectedProjectionRevision = expectedProjectionRevision,
            IdempotencyKey = idempotencyKey,
            CorrelationId = Guid.NewGuid().ToString("N"),
            CausationId = null,
            SensitiveFieldPolicy = "default",
        };
    }

    /// <summary>
    /// Rejects an unsupported envelope schema version (TA §57.3, §81.1),
    /// mirroring <c>UICommandEnvelope::check_schema_version</c> in
    /// <c>crates/nirman-ipc/src/lib.rs</c>. A mismatch is refused rather than
    /// negotiated downward.
    /// </summary>
    /// <param name="error">The typed error when the check fails.</param>
    /// <returns>Whether the envelope's schema version is supported.</returns>
    public bool TryCheckSchemaVersion(out UiErrorCode error)
    {
        if (SchemaVersion == IpcContract.SchemaVersion)
        {
            error = default;
            return true;
        }

        error = UiErrorCode.SchemaMismatch;
        return false;
    }

    /// <summary>
    /// Resolves this envelope's command kind in the authenticated registry
    /// (build spec §76.1), mirroring
    /// <c>UICommandEnvelope::check_command_kind</c> in
    /// <c>crates/nirman-ipc/src/lib.rs</c>. The four lifecycle UI aliases
    /// resolve to their canonical kinds and create no extra registry entry.
    /// </summary>
    /// <param name="spec">The canonical spec when the kind is registered.</param>
    /// <param name="error">The typed error when the kind is not registered.</param>
    /// <returns>Whether the command kind is registered.</returns>
    public bool TryCheckCommandKind(
        [NotNullWhen(true)] out CommandSpec? spec,
        out UiErrorCode error)
    {
        spec = string.IsNullOrEmpty(CommandKind) ? null : CommandRegistry.Resolve(CommandKind);
        if (spec is not null)
        {
            error = default;
            return true;
        }

        error = UiErrorCode.UnknownCommand;
        return false;
    }
}

/// <summary>
/// The command response status (nirman-schemas.md §1.41), mirroring
/// <c>UIResponseStatus</c> in <c>crates/nirman-ipc/src/lib.rs</c>.
/// </summary>
[JsonConverter(typeof(JsonStringEnumConverter<UiResponseStatus>))]
public enum UiResponseStatus
{
    /// <summary>The command was admitted and is executing.</summary>
    [JsonStringEnumMemberName("ACCEPTED")]
    Accepted,

    /// <summary>The command completed.</summary>
    [JsonStringEnumMemberName("COMPLETED")]
    Completed,

    /// <summary>The command was rejected.</summary>
    [JsonStringEnumMemberName("REJECTED")]
    Rejected,

    /// <summary>The command duplicated an already answered request.</summary>
    [JsonStringEnumMemberName("DUPLICATE")]
    Duplicate,

    /// <summary>The command was rejected because its projection was stale.</summary>
    [JsonStringEnumMemberName("STALE")]
    Stale,

    /// <summary>The command was cancelled.</summary>
    [JsonStringEnumMemberName("CANCELLED")]
    Cancelled,

    /// <summary>The command failed.</summary>
    [JsonStringEnumMemberName("FAILED")]
    Failed,
}

/// <summary>
/// A contiguous range of durable events (nirman-schemas.md §1.41
/// <c>eventRangeOptional</c>), mirroring <c>EventRange</c> in
/// <c>crates/nirman-ipc/src/lib.rs</c>.
/// </summary>
public sealed record EventRange
{
    /// <summary>The first sequence in the range, inclusive.</summary>
    public required ulong FromSequence { get; init; }

    /// <summary>The last sequence in the range, inclusive.</summary>
    public required ulong ToSequence { get; init; }
}

/// <summary>
/// The successful response envelope (build spec §76.2, nirman-schemas.md
/// §1.41), mirroring <c>UIResponseEnvelope</c> in
/// <c>crates/nirman-ipc/src/lib.rs</c>.
/// </summary>
/// <remarks>
/// <see cref="ResultRefOptional"/> is untyped by the canonical schema: this
/// build has no out-of-band result store, so the reference carries the typed
/// command result inline and a consumer resolves it as that result object.
/// <see cref="ProjectionSnapshotRefOptional"/> names the project projection the
/// response was computed against.
/// </remarks>
public sealed record UiResponseEnvelope
{
    /// <summary>Identity of this response.</summary>
    public required string ResponseId { get; init; }

    /// <summary>The command this response answers.</summary>
    public required string CommandId { get; init; }

    /// <summary>Correlation identity carried through from the command.</summary>
    public required string CorrelationId { get; init; }

    /// <summary>Causation identity, when the command named one.</summary>
    public string? CausationId { get; init; }

    /// <summary>The project the command ran against.</summary>
    public required string ProjectId { get; init; }

    /// <summary>The task the command addressed, when it addressed one.</summary>
    public string? TaskIdOptional { get; init; }

    /// <summary>The command outcome status.</summary>
    public required UiResponseStatus Status { get; init; }

    /// <summary>Reference to the result schema, when one is declared.</summary>
    public string? ResultSchemaRefOptional { get; init; }

    /// <summary>The command result reference (see the type remarks).</summary>
    public JsonElement? ResultRefOptional { get; init; }

    /// <summary>Reference to the projection snapshot the response was computed against.</summary>
    public string? ProjectionSnapshotRefOptional { get; init; }

    /// <summary>The durable event range the command produced, when it produced events.</summary>
    public EventRange? EventRangeOptional { get; init; }

    /// <summary>Reference to the authority decision that admitted the command.</summary>
    public required string AuthorityDecisionRef { get; init; }

    /// <summary>Reference to a protected diagnostic artifact, when one exists.</summary>
    public string? DiagnosticRefOptional { get; init; }

    /// <summary>When the response was created.</summary>
    public required string CreatedAt { get; init; }
}

/// <summary>
/// The error category of the frontend boundary (nirman-schemas.md §1.42),
/// mirroring <c>UIErrorCategory</c> in <c>crates/nirman-ipc/src/lib.rs</c>.
/// </summary>
[JsonConverter(typeof(JsonStringEnumConverter<UiErrorCategory>))]
public enum UiErrorCategory
{
    /// <summary>Authentication failed.</summary>
    [JsonStringEnumMemberName("AUTHENTICATION")]
    Authentication,

    /// <summary>A policy authority denied the command.</summary>
    [JsonStringEnumMemberName("AUTHORIZATION")]
    Authorization,

    /// <summary>The command is outside the authenticated project scope.</summary>
    [JsonStringEnumMemberName("SCOPE")]
    Scope,

    /// <summary>The envelope or payload is invalid.</summary>
    [JsonStringEnumMemberName("VALIDATION")]
    Validation,

    /// <summary>The expected projection revision is stale.</summary>
    [JsonStringEnumMemberName("STALE_PROJECTION")]
    StaleProjection,

    /// <summary>The idempotency key was reused with a different request.</summary>
    [JsonStringEnumMemberName("IDEMPOTENCY")]
    Idempotency,

    /// <summary>The named record does not exist.</summary>
    [JsonStringEnumMemberName("NOT_FOUND")]
    NotFound,

    /// <summary>The request conflicts with durable state.</summary>
    [JsonStringEnumMemberName("CONFLICT")]
    Conflict,

    /// <summary>The runtime environment is not ready.</summary>
    [JsonStringEnumMemberName("ENVIRONMENT")]
    Environment,

    /// <summary>The provider failed.</summary>
    [JsonStringEnumMemberName("PROVIDER")]
    Provider,

    /// <summary>The device or emulator failed.</summary>
    [JsonStringEnumMemberName("DEVICE")]
    Device,

    /// <summary>The command timed out.</summary>
    [JsonStringEnumMemberName("TIMEOUT")]
    Timeout,

    /// <summary>The command was cancelled.</summary>
    [JsonStringEnumMemberName("CANCELLATION")]
    Cancellation,

    /// <summary>A dependency is unavailable.</summary>
    [JsonStringEnumMemberName("UNAVAILABLE")]
    Unavailable,

    /// <summary>An unexpected internal failure.</summary>
    [JsonStringEnumMemberName("INTERNAL")]
    Internal,
}

/// <summary>
/// The stable error codes of the frontend boundary, mirroring
/// <c>UIErrorCode</c> in <c>crates/nirman-ipc/src/lib.rs</c>.
/// </summary>
[JsonConverter(typeof(JsonStringEnumConverter<UiErrorCode>))]
public enum UiErrorCode
{
    /// <summary>The envelope schema version is not supported.</summary>
    [JsonStringEnumMemberName("SCHEMA_MISMATCH")]
    SchemaMismatch,

    /// <summary>Authentication failed.</summary>
    [JsonStringEnumMemberName("AUTHENTICATION_FAILED")]
    AuthenticationFailed,

    /// <summary>The command is outside the authenticated project scope.</summary>
    [JsonStringEnumMemberName("PROJECT_SCOPE_REJECTED")]
    ProjectScopeRejected,

    /// <summary>The command kind is not registered.</summary>
    [JsonStringEnumMemberName("UNKNOWN_COMMAND")]
    UnknownCommand,

    /// <summary>A policy authority denied the command.</summary>
    [JsonStringEnumMemberName("PERMISSION_DENIED")]
    PermissionDenied,

    /// <summary>The expected projection revision is stale.</summary>
    [JsonStringEnumMemberName("STALE_PROJECTION")]
    StaleProjection,

    /// <summary>The idempotency key was reused with a different request.</summary>
    [JsonStringEnumMemberName("IDEMPOTENCY_CONFLICT")]
    IdempotencyConflict,

    /// <summary>The command timed out.</summary>
    [JsonStringEnumMemberName("TIMEOUT")]
    Timeout,

    /// <summary>The command was cancelled.</summary>
    [JsonStringEnumMemberName("CANCELLED")]
    Cancelled,

    /// <summary>The event stream has a gap; replay is required.</summary>
    [JsonStringEnumMemberName("REPLAY_GAP")]
    ReplayGap,

    /// <summary>The command payload is invalid.</summary>
    [JsonStringEnumMemberName("INVALID_PAYLOAD")]
    InvalidPayload,

    /// <summary>The task state does not permit the command.</summary>
    [JsonStringEnumMemberName("INVALID_TRANSITION")]
    InvalidTransition,

    /// <summary>The supervisor is not ready.</summary>
    [JsonStringEnumMemberName("UNAVAILABLE")]
    Unavailable,

    /// <summary>An unexpected internal failure.</summary>
    [JsonStringEnumMemberName("INTERNAL")]
    Internal,
}

/// <summary>
/// The typed error envelope (build spec §76.2, nirman-schemas.md §1.42),
/// mirroring <c>UIErrorEnvelope</c> in <c>crates/nirman-ipc/src/lib.rs</c>.
/// </summary>
public sealed record UiErrorEnvelope
{
    /// <summary>Identity of this error.</summary>
    public required string ErrorId { get; init; }

    /// <summary>The command this error answers.</summary>
    public required string CommandId { get; init; }

    /// <summary>Correlation identity carried through from the command.</summary>
    public required string CorrelationId { get; init; }

    /// <summary>Causation identity, when the command named one.</summary>
    public string? CausationId { get; init; }

    /// <summary>The stable error code.</summary>
    public required UiErrorCode Code { get; init; }

    /// <summary>The error category.</summary>
    public required UiErrorCategory Category { get; init; }

    /// <summary>A safe message. Never a stack trace, a key, or raw command output.</summary>
    public required string SafeMessage { get; init; }

    /// <summary>Whether the caller may retry with the same idempotency key.</summary>
    public required bool Retryable { get; init; }

    /// <summary>A provider-requested retry delay in milliseconds, when one is known.</summary>
    public ulong? RetryAfterOptional { get; init; }

    /// <summary>The recovery action the caller should take, when one is known.</summary>
    public string? RecoveryActionOptional { get; init; }

    /// <summary>Reference to a protected diagnostic artifact, empty when none exists.</summary>
    public required string DiagnosticRef { get; init; }

    /// <summary>Reference to the authority decision that rejected the command.</summary>
    public required string AuthorityDecisionRef { get; init; }

    /// <summary>Whether sensitive data was omitted from this envelope.</summary>
    public required bool SensitiveDataOmitted { get; init; }

    /// <summary>When the error was created.</summary>
    public required string CreatedAt { get; init; }
}

/// <summary>
/// The lifecycle status of an event subscription (nirman-schemas.md §1.43),
/// mirroring <c>EventSubscriptionStatus</c> in
/// <c>crates/nirman-ipc/src/lib.rs</c>.
/// </summary>
[JsonConverter(typeof(JsonStringEnumConverter<EventSubscriptionStatus>))]
public enum EventSubscriptionStatus
{
    /// <summary>The subscription was requested.</summary>
    [JsonStringEnumMemberName("REQUESTED")]
    Requested,

    /// <summary>The subscription is delivering.</summary>
    [JsonStringEnumMemberName("ACTIVE")]
    Active,

    /// <summary>The subscription is paused.</summary>
    [JsonStringEnumMemberName("PAUSED")]
    Paused,

    /// <summary>The subscription detected a sequence gap.</summary>
    [JsonStringEnumMemberName("GAP")]
    Gap,

    /// <summary>The subscription is closed.</summary>
    [JsonStringEnumMemberName("CLOSED")]
    Closed,
}

/// <summary>
/// The event subscription request (build spec §76.3, nirman-schemas.md
/// §1.43), mirroring <c>EventSubscription</c> in
/// <c>crates/nirman-ipc/src/lib.rs</c>.
/// </summary>
public sealed record EventSubscription
{
    /// <summary>Identity of this subscription.</summary>
    public required string SubscriptionId { get; init; }

    /// <summary>The connection this subscription belongs to.</summary>
    public required string ConnectionId { get; init; }

    /// <summary>The project to subscribe to.</summary>
    public required string ProjectId { get; init; }

    /// <summary>The task to subscribe to, when the subscription is task-scoped.</summary>
    public string? TaskIdOptional { get; init; }

    /// <summary>Replay events at or after this sequence.</summary>
    public required ulong FromEventSequence { get; init; }

    /// <summary>The snapshot revision the subscription starts from, when known.</summary>
    public ulong? SnapshotRevisionOptional { get; init; }

    /// <summary>The projection kinds the subscriber wants.</summary>
    public required IReadOnlyList<string> RequestedProjectionKinds { get; init; }

    /// <summary>The highest contiguous sequence the subscriber acknowledged.</summary>
    public required ulong AcknowledgedEventSequence { get; set; }

    /// <summary>The heartbeat interval in milliseconds.</summary>
    public required ulong HeartbeatInterval { get; init; }

    /// <summary>The maximum events per batch.</summary>
    public required uint MaxBatchSize { get; init; }

    /// <summary>The backpressure policy name.</summary>
    public required string BackpressurePolicy { get; init; }

    /// <summary>The subscription status.</summary>
    public required EventSubscriptionStatus Status { get; init; }

    /// <summary>
    /// Advances the acknowledged cursor to <paramref name="sequence"/> (build
    /// spec §76.3), mirroring <c>EventSubscription::acknowledge</c> in
    /// <c>crates/nirman-ipc/src/lib.rs</c>. Duplicate acknowledgements are
    /// harmless and the cursor never regresses.
    /// </summary>
    /// <param name="sequence">The highest contiguous sequence received.</param>
    /// <returns>Whether this acknowledgement advanced the cursor.</returns>
    public bool Acknowledge(ulong sequence)
    {
        if (sequence <= AcknowledgedEventSequence)
        {
            return false;
        }

        AcknowledgedEventSequence = sequence;
        return true;
    }

    /// <summary>
    /// Whether <paramref name="nextSequence"/> leaves a gap the UI cannot fill
    /// from local state (build spec §76.3), mirroring
    /// <c>EventSubscription::is_gap</c> in <c>crates/nirman-ipc/src/lib.rs</c>.
    /// A replay at or below the cursor is not a gap, and a cursor at the
    /// maximum sequence saturates rather than wrapping into one.
    /// </summary>
    /// <param name="nextSequence">The sequence about to be delivered.</param>
    /// <returns>Whether the sequence is beyond the next contiguous one.</returns>
    public bool IsGap(ulong nextSequence) =>
        nextSequence > AcknowledgedEventSequence
        && nextSequence - AcknowledgedEventSequence > 1;
}

/// <summary>The two shapes the supervisor writes on the wire, discriminated by <c>code</c>.</summary>
public abstract record SupervisorResponse
{
    /// <summary>Parses one newline-delimited JSON reply from the supervisor.</summary>
    /// <param name="line">The reply line without its terminator.</param>
    /// <returns>The typed response.</returns>
    /// <exception cref="InvalidDataException">
    /// The line is not a JSON object, so it is neither a response nor an error envelope.
    /// </exception>
    public static SupervisorResponse Parse(string line)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(line);
        using var document = JsonDocument.Parse(line);
        var root = document.RootElement;
        if (root.ValueKind != JsonValueKind.Object)
        {
            throw new InvalidDataException(
                $"The supervisor reply was a JSON {root.ValueKind} instead of a response object.");
        }

        if (root.TryGetProperty("code", out _))
        {
            return new Failure(
                root.Deserialize<UiErrorEnvelope>(IpcJson.Options)
                ?? throw new InvalidDataException("The supervisor error envelope did not deserialize."));
        }

        return new Success(
            root.Deserialize<UiResponseEnvelope>(IpcJson.Options)
            ?? throw new InvalidDataException("The supervisor response envelope did not deserialize."));
    }

    /// <summary>A successful command response.</summary>
    /// <param name="Envelope">The response envelope.</param>
    public sealed record Success(UiResponseEnvelope Envelope) : SupervisorResponse;

    /// <summary>A typed command failure.</summary>
    /// <param name="Envelope">The error envelope.</param>
    public sealed record Failure(UiErrorEnvelope Envelope) : SupervisorResponse;
}

/// <summary>The shared serializer settings for the supervisor wire format.</summary>
public static class IpcJson
{
    /// <summary>camelCase properties, as the Rust envelopes are serialized.</summary>
    public static JsonSerializerOptions Options { get; } = new(JsonSerializerDefaults.Web)
    {
        DefaultIgnoreCondition = JsonIgnoreCondition.Never,
    };
}
