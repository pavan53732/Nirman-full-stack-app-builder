using System.Text.Json.Serialization;

namespace Nirman.Ipc;

/// <summary>
/// The durable record of one authenticated frontend connection (SCHEMAS §2.135;
/// TA §57.3), mirroring <c>SupervisorConnection</c> in
/// <c>crates/nirman-ipc/src/lib.rs</c>.
/// <para>
/// The canonical block states these field names in snake_case, so the JSON
/// names here are exactly those, unlike the camelCase envelope blocks.
/// <see cref="FromWelcome"/> projects an accepted handshake onto the record; the
/// supervisor remains the only writer of durable state, so this type is a
/// read-only view, never a second authority.
/// </para>
/// </summary>
public sealed record SupervisorConnectionRecord
{
    /// <summary>The supervisor-issued connection identity.</summary>
    [JsonPropertyName("connection_id")]
    public required string ConnectionId { get; init; }

    /// <summary>The UI instance this connection belongs to.</summary>
    [JsonPropertyName("ui_instance_id")]
    public required string UiInstanceId { get; init; }

    /// <summary>The supervisor instance that accepted the connection.</summary>
    [JsonPropertyName("supervisor_instance_id")]
    public required string SupervisorInstanceId { get; init; }

    /// <summary>The protocol version the handshake presented.</summary>
    [JsonPropertyName("protocol_version")]
    public required uint ProtocolVersion { get; init; }

    /// <summary>
    /// The installation identity read from the installation's discovery
    /// record, never a caller-supplied value.
    /// </summary>
    [JsonPropertyName("installation_identity")]
    public required string InstallationIdentity { get; init; }

    /// <summary>The authenticated user scope.</summary>
    [JsonPropertyName("authenticated_user_scope")]
    public required string AuthenticatedUserScope { get; init; }

    /// <summary>The project scope the connection is entitled to.</summary>
    [JsonPropertyName("project_scope")]
    public required string ProjectScope { get; init; }

    /// <summary>The last durable event sequence the client holds.</summary>
    [JsonPropertyName("last_event_sequence")]
    public required ulong LastEventSequence { get; init; }

    /// <summary>The heartbeat state.</summary>
    [JsonPropertyName("heartbeat_state")]
    public required string HeartbeatState { get; init; }

    /// <summary>The supervisor health.</summary>
    [JsonPropertyName("supervisor_health")]
    public required string SupervisorHealth { get; init; }

    /// <summary>The reconnect policy.</summary>
    [JsonPropertyName("reconnect_policy")]
    public required string ReconnectPolicy { get; init; }

    /// <summary>
    /// Projects an accepted handshake welcome onto the canonical record. The
    /// wire discriminator is not part of the record.
    /// </summary>
    /// <param name="welcome">The accepted handshake.</param>
    /// <returns>The connection record the welcome describes.</returns>
    public static SupervisorConnectionRecord FromWelcome(SupervisorHandshakeWelcome welcome)
    {
        ArgumentNullException.ThrowIfNull(welcome);
        return new SupervisorConnectionRecord
        {
            ConnectionId = welcome.ConnectionId,
            UiInstanceId = welcome.UiInstanceId,
            SupervisorInstanceId = welcome.SupervisorInstanceId,
            ProtocolVersion = welcome.ProtocolVersion,
            InstallationIdentity = welcome.InstallationIdentity,
            AuthenticatedUserScope = welcome.AuthenticatedUserScope,
            ProjectScope = welcome.ProjectScope,
            LastEventSequence = welcome.LastEventSequence,
            HeartbeatState = welcome.HeartbeatState,
            SupervisorHealth = welcome.SupervisorHealth,
            ReconnectPolicy = welcome.ReconnectPolicy,
        };
    }

    /// <summary>
    /// Refuses a protocol version that is not the expected one, mirroring
    /// <c>SupervisorConnection::check_protocol_version</c> in
    /// <c>crates/nirman-ipc/src/lib.rs</c>. TA §57.3: a mismatch is refused with
    /// a typed error rather than negotiated downward.
    /// </summary>
    /// <param name="expected">The protocol version this client speaks.</param>
    /// <param name="error">The typed error when the check fails.</param>
    /// <returns>Whether the record speaks the expected protocol version.</returns>
    public bool TryCheckProtocolVersion(uint expected, out UiErrorCode error)
    {
        if (ProtocolVersion == expected)
        {
            error = default;
            return true;
        }

        error = UiErrorCode.SchemaMismatch;
        return false;
    }
}
