using System.Runtime.Versioning;
using System.Security.Principal;
using System.Text.Json;

namespace Nirman.Ipc;

/// <summary>
/// The presentation-side identity a UI connection presents to the supervisor
/// (TA §57.3). It is not a canonical schema: it only holds the three identity
/// values the handshake and every command envelope must agree on, so they are
/// resolved once instead of being repeated as literals at each call site.
/// <para>
/// <see cref="InstallationId"/> is the discovery record's identity, never a
/// value supplied by a caller, a project, or a model. <see cref="UserScope"/>
/// is the operating-system identity of the account this host process runs as,
/// derived from the process token's security identifier (see
/// <see cref="CurrentUserScope"/>). <see cref="UiInstanceId"/> is one stable
/// value per application process.
/// </para>
/// </summary>
public sealed record SupervisorClientIdentity
{
    /// <summary>The installation identity from the supervisor discovery record.</summary>
    public required string InstallationId { get; init; }

    /// <summary>
    /// The user scope of this host process, the same value the handshake and
    /// every command envelope present (see <see cref="CurrentUserScope"/>).
    /// </summary>
    public required string UserScope { get; init; }

    /// <summary>The identity of this UI instance, stable for the process lifetime.</summary>
    public required string UiInstanceId { get; init; }

    /// <summary>
    /// The one UI-instance identity of this application process. A second
    /// window in the same process shares it; a second process gets its own.
    /// </summary>
    public static string ProcessUiInstanceId { get; } = Guid.NewGuid().ToString("N");

    /// <summary>
    /// The user scope of this host process: <c>user-</c> followed by the
    /// security identifier (SID) of the Windows account in the process token,
    /// for example <c>user-S-1-5-21-...</c>.
    /// <para>
    /// What it represents: a deterministic, machine-readable identity of the
    /// operating-system account, stable across sessions, reboots, and renames
    /// of the account, and distinct for every account on the host. It replaces
    /// the former <see cref="Environment.UserName"/>-based value, which was only
    /// a name assertion that two accounts could share across domains and that a
    /// renamed account changed.
    /// </para>
    /// <para>
    /// What remains unauthenticated: a SID read from the process token says
    /// which account the process is running as; it is not a cryptographic proof
    /// of that account to the supervisor. The supervisor binds the scope a
    /// client asserts and enforces it for the connection, but it cannot
    /// independently authenticate the peer token (the Win32 peer-token APIs are
    /// outside the workspace's <c>unsafe_code = "forbid"</c> boundary). The named
    /// pipe's access control list remains the actual operating-system boundary
    /// between accounts; this value identifies the scope, it does not authorize
    /// it.
    /// </para>
    /// </summary>
    public static string CurrentUserScope => CurrentUserScopeValue.Value;

    private static readonly Lazy<string> CurrentUserScopeValue = new(ResolveCurrentUserScope);

    /// <summary>
    /// Derives the user scope from the current process identity. On Windows
    /// this is the token's SID; a token without one cannot be scoped and is a
    /// typed failure rather than a fallback to a weaker name assertion.
    /// </summary>
    /// <returns>The <c>user-</c> prefixed scope.</returns>
    /// <exception cref="InvalidOperationException">
    /// The current Windows identity has no security identifier.
    /// </exception>
    internal static string ResolveCurrentUserScope()
    {
        if (!OperatingSystem.IsWindows())
        {
            return ResolveUserScope(isWindows: false, Environment.UserName, static () => null);
        }

        return ResolveUserScope(isWindows: true, Environment.UserName, ReadCurrentWindowsSecurityIdentifier);
    }

    /// <summary>
    /// The platform decision of <see cref="ResolveCurrentUserScope"/>, with the
    /// platform, account name, and token SID source supplied so both branches
    /// are testable on any host.
    /// </summary>
    /// <param name="isWindows">Whether the host is Windows.</param>
    /// <param name="userName">The account name, used only off Windows.</param>
    /// <param name="windowsSecurityIdentifier">
    /// Reads the process token's SID on Windows; may return <see langword="null"/>.
    /// </param>
    /// <returns>The <c>user-</c> prefixed scope.</returns>
    /// <exception cref="InvalidOperationException">A Windows token has no SID.</exception>
    internal static string ResolveUserScope(
        bool isWindows,
        string userName,
        Func<string?> windowsSecurityIdentifier)
    {
        ArgumentNullException.ThrowIfNull(windowsSecurityIdentifier);
        if (!isWindows)
        {
            // Nirman is a Windows-only host. This keeps a non-Windows test host
            // deterministic; it is never the identity of a supported product.
            return "user-" + userName;
        }

        var sid = windowsSecurityIdentifier()
            ?? throw new InvalidOperationException(
                "The current Windows identity has no security identifier, so the supervisor user scope cannot be derived.");
        return "user-" + sid;
    }

    [SupportedOSPlatform("windows")]
    private static string? ReadCurrentWindowsSecurityIdentifier()
    {
        using var identity = WindowsIdentity.GetCurrent();
        return identity.User?.Value;
    }

    /// <summary>
    /// Resolves the identity for a discovery record: its installation id, the
    /// current user scope, and this process's UI-instance id.
    /// </summary>
    /// <param name="discoveryRecordPath">The supervisor discovery record path.</param>
    /// <param name="cancellationToken">Cancels the read.</param>
    /// <returns>The resolved identity.</returns>
    /// <exception cref="SupervisorDiscoveryException">
    /// The discovery record is absent, unreadable, or malformed.
    /// </exception>
    public static async Task<SupervisorClientIdentity> ResolveAsync(
        string discoveryRecordPath,
        CancellationToken cancellationToken = default)
    {
        var record = await SupervisorConnection
            .ReadDiscoveryRecordAsync(discoveryRecordPath, cancellationToken)
            .ConfigureAwait(false);
        return new SupervisorClientIdentity
        {
            InstallationId = record.InstallationId,
            UserScope = CurrentUserScope,
            UiInstanceId = ProcessUiInstanceId,
        };
    }

    /// <summary>Builds the handshake this identity presents for a project.</summary>
    /// <param name="projectScope">The project to bind the connection to.</param>
    /// <param name="lastEventSequence">The durable event cursor the client holds.</param>
    /// <returns>The handshake request.</returns>
    public SupervisorHandshakeRequest CreateHandshake(
        string projectScope,
        ulong lastEventSequence = 0) =>
        SupervisorHandshakeRequest.Create(
            InstallationId, UiInstanceId, UserScope, projectScope, lastEventSequence);

    /// <summary>Builds a command envelope carrying this identity.</summary>
    /// <param name="commandKind">A kind from <see cref="IpcContract.CommandKinds"/>.</param>
    /// <param name="projectScope">The project the command is bound to.</param>
    /// <param name="payload">The command payload.</param>
    /// <param name="idempotencyKey">An optional retry key.</param>
    /// <param name="expectedProjectionRevision">The revision the caller expects.</param>
    /// <returns>The envelope.</returns>
    public UiCommandEnvelope CreateEnvelope(
        string commandKind,
        string projectScope,
        JsonElement payload,
        string? idempotencyKey = null,
        ulong expectedProjectionRevision = 0) =>
        UiCommandEnvelope.Create(
            commandKind,
            projectScope,
            payload,
            InstallationId,
            UserScope,
            idempotencyKey,
            expectedProjectionRevision);
}
