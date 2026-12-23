using System.Text.Json;
using System.Text.Json.Serialization;

namespace Nirman.Ipc;

/// <summary>
/// The wire discriminators of the <c>SupervisorConnection</c> handshake
/// (SCHEMAS §2.135, TA §57.3), mirroring the constants in
/// <c>crates/nirman-supervisor/src/main.rs</c>.
/// </summary>
public static class SupervisorHandshakeContract
{
    /// <summary>The client half of the handshake.</summary>
    public const string RequestMessageKind = "SUPERVISOR_HANDSHAKE";

    /// <summary>An accepted handshake.</summary>
    public const string WelcomeMessageKind = "SUPERVISOR_WELCOME";

    /// <summary>A refused handshake.</summary>
    public const string RefusedMessageKind = "SUPERVISOR_HANDSHAKE_REFUSED";
}

/// <summary>
/// The client half of the <c>SupervisorConnection</c> handshake (SCHEMAS
/// §2.135, TA §57.3), mirroring <c>HandshakeRequest</c> in
/// <c>crates/nirman-supervisor/src/main.rs</c>.
/// <para>
/// The identity fields are the client-owned ones. The supervisor-owned fields
/// (<c>supervisorInstanceId</c>, <c>connectionId</c>, <c>heartbeatState</c>,
/// <c>supervisorHealth</c>, <c>reconnectPolicy</c>) are answered in
/// <see cref="SupervisorHandshakeWelcome"/>.
/// </para>
/// </summary>
public sealed record SupervisorHandshakeRequest
{
    /// <summary>Always <see cref="SupervisorHandshakeContract.RequestMessageKind"/>.</summary>
    public required string MessageKind { get; init; }

    /// <summary>The protocol version the client speaks.</summary>
    public required uint ProtocolVersion { get; init; }

    /// <summary>The installation identity read from the discovery record.</summary>
    public required string InstallationIdentity { get; init; }

    /// <summary>The identity of this UI instance.</summary>
    public required string UiInstanceId { get; init; }

    /// <summary>The user scope the client was authenticated as.</summary>
    public required string AuthenticatedUserScope { get; init; }

    /// <summary>The project the client asks to be bound to.</summary>
    public required string ProjectScope { get; init; }

    /// <summary>The last durable event sequence the client holds.</summary>
    public ulong LastEventSequence { get; init; }

    /// <summary>
    /// Builds a handshake at the current protocol version.
    /// </summary>
    /// <param name="installationIdentity">The identity from the discovery record.</param>
    /// <param name="uiInstanceId">This UI process's stable instance identity.</param>
    /// <param name="userScope">The authenticated user scope.</param>
    /// <param name="projectScope">The project to bind the connection to.</param>
    /// <param name="lastEventSequence">The durable event cursor the client holds.</param>
    /// <returns>The handshake request.</returns>
    public static SupervisorHandshakeRequest Create(
        string installationIdentity,
        string uiInstanceId,
        string userScope,
        string projectScope,
        ulong lastEventSequence = 0)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(installationIdentity);
        ArgumentException.ThrowIfNullOrWhiteSpace(uiInstanceId);
        ArgumentException.ThrowIfNullOrWhiteSpace(userScope);
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        return new SupervisorHandshakeRequest
        {
            MessageKind = SupervisorHandshakeContract.RequestMessageKind,
            ProtocolVersion = (uint)IpcContract.SchemaVersion,
            InstallationIdentity = installationIdentity,
            UiInstanceId = uiInstanceId,
            AuthenticatedUserScope = userScope,
            ProjectScope = projectScope,
            LastEventSequence = lastEventSequence,
        };
    }
}

/// <summary>
/// The supervisor half of an accepted handshake (SCHEMAS §2.135), the eleven
/// fields of <c>SupervisorConnection</c> plus the wire discriminator,
/// mirroring <c>HandshakeWelcome</c> in
/// <c>crates/nirman-supervisor/src/main.rs</c>.
/// </summary>
public sealed record SupervisorHandshakeWelcome
{
    /// <summary>Always <see cref="SupervisorHandshakeContract.WelcomeMessageKind"/>.</summary>
    public required string MessageKind { get; init; }

    /// <summary>The supervisor-issued connection identity.</summary>
    public required string ConnectionId { get; init; }

    /// <summary>The UI instance this connection belongs to.</summary>
    public required string UiInstanceId { get; init; }

    /// <summary>Identity of the supervisor instance.</summary>
    public required string SupervisorInstanceId { get; init; }

    /// <summary>The protocol version both sides speak.</summary>
    public required uint ProtocolVersion { get; init; }

    /// <summary>The installation identity the handshake presented.</summary>
    public required string InstallationIdentity { get; init; }

    /// <summary>The authenticated user scope of the connection.</summary>
    public required string AuthenticatedUserScope { get; init; }

    /// <summary>The project the connection is bound to.</summary>
    public required string ProjectScope { get; init; }

    /// <summary>The durable event cursor the connection starts from.</summary>
    public required ulong LastEventSequence { get; init; }

    /// <summary>The connection heartbeat state.</summary>
    public required string HeartbeatState { get; init; }

    /// <summary>The supervisor's health at acceptance.</summary>
    public required string SupervisorHealth { get; init; }

    /// <summary>The policy a dropped client follows on reconnect.</summary>
    public required string ReconnectPolicy { get; init; }
}

/// <summary>
/// The stable codes of a refused handshake, mirroring
/// <c>HandshakeRefusalCode</c> in <c>crates/nirman-supervisor/src/main.rs</c>.
/// </summary>
[JsonConverter(typeof(JsonStringEnumConverter<SupervisorHandshakeRefusalCode>))]
public enum SupervisorHandshakeRefusalCode
{
    /// <summary>The client speaks a protocol version this supervisor does not.</summary>
    [JsonStringEnumMemberName("PROTOCOL_VERSION_MISMATCH")]
    ProtocolVersionMismatch,

    /// <summary>The presented installation identity is not this installation's.</summary>
    [JsonStringEnumMemberName("INSTALLATION_IDENTITY_MISMATCH")]
    InstallationIdentityMismatch,

    /// <summary>The user scope is missing or disagrees with the connection.</summary>
    [JsonStringEnumMemberName("AUTHENTICATION_FAILED")]
    AuthenticationFailed,

    /// <summary>The project scope is missing or not the connection's.</summary>
    [JsonStringEnumMemberName("PROJECT_SCOPE_REJECTED")]
    ProjectScopeRejected,

    /// <summary>The handshake message is malformed or out of order.</summary>
    [JsonStringEnumMemberName("HANDSHAKE_INVALID")]
    HandshakeInvalid,
}

/// <summary>
/// A refused handshake (SCHEMAS §2.135), mirroring <c>HandshakeRefused</c> in
/// <c>crates/nirman-supervisor/src/main.rs</c>.
/// </summary>
public sealed record SupervisorHandshakeRefusal
{
    /// <summary>Always <see cref="SupervisorHandshakeContract.RefusedMessageKind"/>.</summary>
    public required string MessageKind { get; init; }

    /// <summary>The stable refusal code.</summary>
    public required SupervisorHandshakeRefusalCode Code { get; init; }

    /// <summary>A safe explanation. Never a secret or raw diagnostic.</summary>
    public required string SafeMessage { get; init; }

    /// <summary>Whether the client may retry the handshake unchanged.</summary>
    public required bool Retryable { get; init; }

    /// <summary>The protocol version the supervisor speaks.</summary>
    public required uint ProtocolVersion { get; init; }

    /// <summary>Identity of the supervisor instance that refused.</summary>
    public required string SupervisorInstanceId { get; init; }
}

/// <summary>
/// The typed failure of a refused <c>SupervisorConnection</c> handshake. It is
/// not an <see cref="IOException"/>: a refusal is a decided answer from a live
/// supervisor, so the transport-retry path must not treat it as a dropped pipe.
/// </summary>
public sealed class SupervisorHandshakeException : Exception
{
    /// <summary>Creates the exception from the supervisor's typed refusal.</summary>
    /// <param name="refusal">The refusal envelope.</param>
    public SupervisorHandshakeException(SupervisorHandshakeRefusal refusal)
        : base(refusal.SafeMessage)
    {
        ArgumentNullException.ThrowIfNull(refusal);
        Code = refusal.Code;
        Retryable = refusal.Retryable;
        ProtocolVersion = refusal.ProtocolVersion;
        SupervisorInstanceId = refusal.SupervisorInstanceId;
    }

    /// <summary>The stable refusal code.</summary>
    public SupervisorHandshakeRefusalCode Code { get; }

    /// <summary>Whether the client may retry the handshake unchanged.</summary>
    public bool Retryable { get; }

    /// <summary>The protocol version the supervisor speaks.</summary>
    public uint ProtocolVersion { get; }

    /// <summary>Identity of the supervisor instance that refused.</summary>
    public string SupervisorInstanceId { get; }

    /// <summary>The refusal code as the supervisor sends it on the wire.</summary>
    public string WireCode => JsonSerializer.Serialize(Code, IpcJson.Options).Trim('"');
}
