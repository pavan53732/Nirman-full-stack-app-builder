using System.IO.Pipes;
using System.Text;
using System.Text.Json;

namespace Nirman.Ipc;

/// <summary>
/// The per-user discovery record the supervisor publishes so the host can find
/// its pipe (TA §57.3), mirroring <c>DiscoveryRecord</c> in
/// <c>crates/nirman-supervisor/src/main.rs</c>. It is a local runtime file, not a
/// ledger schema.
/// </summary>
public sealed record SupervisorDiscoveryRecord
{
    /// <summary>The pipe name, relative to <c>\\.\pipe\</c>.</summary>
    public required string PipeName { get; init; }

    /// <summary>Identity of the supervisor instance that published the record.</summary>
    public required string SupervisorInstanceId { get; init; }

    /// <summary>The per-installation identity the name was derived from.</summary>
    public required string InstallationId { get; init; }

    /// <summary>The protocol version the supervisor speaks.</summary>
    public required uint ProtocolVersion { get; init; }

    /// <summary>When the record was written.</summary>
    public required string WrittenAt { get; init; }
}

/// <summary>
/// A discovery failure: the supervisor's discovery record is absent,
/// unreadable, or malformed. It is an <see cref="IOException"/> because the
/// supervisor is unreachable for the same reason a dropped pipe is.
/// </summary>
public sealed class SupervisorDiscoveryException : IOException
{
    /// <summary>Creates the exception with a safe message.</summary>
    /// <param name="message">What the user can do about it.</param>
    public SupervisorDiscoveryException(string message)
        : base(message)
    {
    }

    /// <summary>Creates the exception with a safe message and its cause.</summary>
    /// <param name="message">What the user can do about it.</param>
    /// <param name="innerException">The underlying read or parse failure.</param>
    public SupervisorDiscoveryException(string message, Exception innerException)
        : base(message, innerException)
    {
    }
}

/// <summary>
/// The authenticated SupervisorConnection client (TA §57.3): newline-delimited
/// JSON command envelopes over the supervisor's Windows named pipe. The client
/// is transport only; every decision stays with the control plane.
/// </summary>
public sealed class SupervisorConnection : IAsyncDisposable
{
    private readonly NamedPipeClientStream _pipe;
    private readonly StreamReader _reader;
    private readonly StreamWriter _writer;
    private readonly SemaphoreSlim _sendLock = new(1, 1);

    private SupervisorConnection(NamedPipeClientStream pipe)
    {
        _pipe = pipe;
        _reader = new StreamReader(pipe, Encoding.UTF8, detectEncodingFromByteOrderMarks: false, leaveOpen: true);
        _writer = new StreamWriter(pipe, new UTF8Encoding(encoderShouldEmitUTF8Identifier: false), bufferSize: 1024, leaveOpen: true)
        {
            AutoFlush = false,
            NewLine = "\n",
        };
    }

    /// <summary>
    /// The discovery record the supervisor publishes under the current user's
    /// local application data (TA §57.3).
    /// </summary>
    public static string DefaultDiscoveryRecordPath { get; } = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "Nirman",
        "supervisor-discovery.json");

    /// <summary>Whether the underlying pipe is still connected.</summary>
    public bool IsConnected => _pipe.IsConnected;

    /// <summary>
    /// Reads and validates the supervisor discovery record. The record is the
    /// only production source of the pipe name; there is no fixed literal.
    /// </summary>
    /// <param name="discoveryRecordPath">The record path, or <see cref="DefaultDiscoveryRecordPath"/>.</param>
    /// <param name="cancellationToken">Cancels the read.</param>
    /// <returns>The parsed record.</returns>
    /// <exception cref="SupervisorDiscoveryException">
    /// The record is absent, unreadable, or not a valid record.
    /// </exception>
    public static async Task<SupervisorDiscoveryRecord> ReadDiscoveryRecordAsync(
        string discoveryRecordPath,
        CancellationToken cancellationToken = default)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(discoveryRecordPath);
        string body;
        try
        {
            body = await File
                .ReadAllTextAsync(discoveryRecordPath, cancellationToken)
                .ConfigureAwait(false);
        }
        catch (IOException ex) when (ex is FileNotFoundException or DirectoryNotFoundException)
        {
            throw new SupervisorDiscoveryException(
                "The local supervisor discovery record was not found. Select Retry to start the supervisor.",
                ex);
        }
        catch (IOException ex)
        {
            throw new SupervisorDiscoveryException(
                "The local supervisor discovery record could not be read. Select Retry to try again.",
                ex);
        }
        catch (UnauthorizedAccessException ex)
        {
            throw new SupervisorDiscoveryException(
                "This Windows account is not allowed to read the supervisor discovery record.",
                ex);
        }

        try
        {
            var record = JsonSerializer.Deserialize<SupervisorDiscoveryRecord>(body, IpcJson.Options);
            if (record is null || string.IsNullOrWhiteSpace(record.PipeName))
            {
                throw new SupervisorDiscoveryException(
                    "The local supervisor discovery record names no pipe. Select Retry to try again.");
            }

            return record;
        }
        catch (JsonException ex)
        {
            throw new SupervisorDiscoveryException(
                "The local supervisor discovery record is malformed. Select Retry to try again.",
                ex);
        }
    }

    /// <summary>
    /// Connects to the supervisor named by a discovery record.
    /// </summary>
    /// <param name="discoveryRecordPath">The record path.</param>
    /// <param name="timeoutMilliseconds">How long to wait for the supervisor.</param>
    /// <param name="cancellationToken">Cancels the wait.</param>
    /// <returns>The connected client.</returns>
    public static async Task<SupervisorConnection> ConnectFromDiscoveryAsync(
        string discoveryRecordPath,
        int timeoutMilliseconds = 5000,
        CancellationToken cancellationToken = default)
    {
        var record = await ReadDiscoveryRecordAsync(discoveryRecordPath, cancellationToken)
            .ConfigureAwait(false);
        return await ConnectAsync(record.PipeName, timeoutMilliseconds, cancellationToken)
            .ConfigureAwait(false);
    }

    /// <summary>
    /// Ensures the supervisor is running, connects to it, and recovers once
    /// from a possibly stale discovery record.
    /// <para>
    /// A discovery record can outlive the supervisor it names. When an initial
    /// connect times out while the record still exists, the record is treated
    /// as possibly stale: the supervisor beside <c>Nirman.exe</c> is started,
    /// the record is awaited until it is rewritten with a new supervisor
    /// instance identity (bounded exponential backoff), and the connect is
    /// retried exactly once. Nothing is deleted, and no path outside the
    /// supervisor's own record location is touched. If the retry also times
    /// out, that timeout is the caller's to handle.
    /// </para>
    /// </summary>
    /// <param name="launcher">The launcher that starts the supervisor beside <c>Nirman.exe</c>.</param>
    /// <param name="discoveryRecordPath">The supervisor discovery record path.</param>
    /// <param name="timeoutMilliseconds">How long each connect waits for the supervisor.</param>
    /// <param name="cancellationToken">Cancels the start, the wait, and the connects.</param>
    /// <returns>The connected client.</returns>
    /// <exception cref="TimeoutException">
    /// The supervisor did not answer, including after the one recovery retry.
    /// </exception>
    /// <exception cref="SupervisorLaunchException">
    /// The stale-record recovery could not make a supervisor available.
    /// </exception>
    public static async Task<SupervisorConnection> ConnectWithRecoveryAsync(
        SupervisorLauncher launcher,
        string discoveryRecordPath,
        int timeoutMilliseconds = 5000,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(launcher);
        ArgumentException.ThrowIfNullOrWhiteSpace(discoveryRecordPath);
        await launcher.EnsureSupervisorRunningAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            return await ConnectFromDiscoveryAsync(discoveryRecordPath, timeoutMilliseconds, cancellationToken)
                .ConfigureAwait(false);
        }
        catch (TimeoutException) when (File.Exists(discoveryRecordPath))
        {
            // The record named a supervisor that did not answer: it may be a
            // leftover from a supervisor that exited. Start the one beside
            // Nirman.exe, wait for its rewritten record, and retry once.
            await launcher.EnsureSupervisorRunningAfterStaleRecordAsync(cancellationToken)
                .ConfigureAwait(false);
            return await ConnectFromDiscoveryAsync(discoveryRecordPath, timeoutMilliseconds, cancellationToken)
                .ConfigureAwait(false);
        }
    }

    /// <summary>
    /// Connects to the supervisor of the current user by resolving its pipe
    /// name from the discovery record.
    /// </summary>
    /// <param name="timeoutMilliseconds">How long to wait for the supervisor.</param>
    /// <param name="cancellationToken">Cancels the wait.</param>
    /// <returns>The connected client.</returns>
    public static Task<SupervisorConnection> ConnectAsync(
        int timeoutMilliseconds = 5000,
        CancellationToken cancellationToken = default) =>
        ConnectFromDiscoveryAsync(DefaultDiscoveryRecordPath, timeoutMilliseconds, cancellationToken);

    /// <summary>
    /// Connects to an explicitly named pipe. Test-only: production callers use
    /// the discovery-record overload instead.
    /// </summary>
    /// <param name="pipeName">The pipe name, relative to <c>\\.\pipe\</c>.</param>
    /// <param name="timeoutMilliseconds">How long to wait for the supervisor.</param>
    /// <param name="cancellationToken">Cancels the wait.</param>
    /// <returns>The connected client.</returns>
    public static async Task<SupervisorConnection> ConnectAsync(
        string pipeName,
        int timeoutMilliseconds = 5000,
        CancellationToken cancellationToken = default)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(pipeName);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(timeoutMilliseconds);
        var pipe = new NamedPipeClientStream(".", pipeName, PipeDirection.InOut, PipeOptions.Asynchronous);
        try
        {
            await pipe.ConnectAsync(timeoutMilliseconds, cancellationToken);
        }
        catch
        {
            await pipe.DisposeAsync();
            throw;
        }

        return new SupervisorConnection(pipe);
    }

    /// <summary>
    /// Sends the <c>SupervisorConnection</c> handshake and reads its single
    /// reply (TA §57.3).
    /// </summary>
    /// <param name="request">The handshake to send.</param>
    /// <param name="cancellationToken">Cancels the round trip.</param>
    /// <returns>The supervisor's welcome, which binds the connection's scope.</returns>
    /// <exception cref="SupervisorHandshakeException">The supervisor refused the handshake.</exception>
    /// <exception cref="IOException">The supervisor closed the connection before answering.</exception>
    /// <exception cref="InvalidDataException">The reply was neither a welcome nor a refusal.</exception>
    public async Task<SupervisorHandshakeWelcome> SendHandshakeAsync(
        SupervisorHandshakeRequest request,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(request);
        var line = JsonSerializer.Serialize(request, IpcJson.Options);
        await _sendLock.WaitAsync(cancellationToken);
        try
        {
            await _writer.WriteLineAsync(line.AsMemory(), cancellationToken);
            await _writer.FlushAsync(cancellationToken);
            var reply = await _reader.ReadLineAsync(cancellationToken);
            if (reply is null)
            {
                throw new IOException("The supervisor closed the connection before answering the handshake.");
            }

            return ParseHandshakeReply(reply);
        }
        finally
        {
            _sendLock.Release();
        }
    }

    /// <summary>
    /// Parses one handshake reply into a welcome, or throws the typed refusal.
    /// </summary>
    /// <param name="line">The reply line without its terminator.</param>
    /// <returns>The welcome.</returns>
    /// <exception cref="SupervisorHandshakeException">The supervisor refused the handshake.</exception>
    /// <exception cref="InvalidDataException">The reply was neither a welcome nor a refusal.</exception>
    internal static SupervisorHandshakeWelcome ParseHandshakeReply(string line)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(line);
        using var document = JsonDocument.Parse(line);
        var root = document.RootElement;
        var messageKind = root.ValueKind == JsonValueKind.Object
            && root.TryGetProperty("messageKind", out var kind)
            && kind.ValueKind == JsonValueKind.String
                ? kind.GetString()
                : null;
        switch (messageKind)
        {
            case SupervisorHandshakeContract.WelcomeMessageKind:
                return root.Deserialize<SupervisorHandshakeWelcome>(IpcJson.Options)
                    ?? throw new InvalidDataException("The supervisor welcome did not deserialize.");
            case SupervisorHandshakeContract.RefusedMessageKind:
                var refusal = root.Deserialize<SupervisorHandshakeRefusal>(IpcJson.Options)
                    ?? throw new InvalidDataException("The supervisor handshake refusal did not deserialize.");
                throw new SupervisorHandshakeException(refusal);
            default:
                throw new InvalidDataException(
                    $"The supervisor replied '{messageKind ?? "(no message kind)"}' to a handshake "
                    + "instead of a welcome or a refusal.");
        }
    }

    /// <summary>Sends one command envelope and reads its single reply.</summary>
    /// <param name="envelope">The command to send.</param>
    /// <param name="cancellationToken">Cancels the round trip.</param>
    /// <returns>The typed success or error response.</returns>
    public async Task<SupervisorResponse> SendAsync(
        UiCommandEnvelope envelope,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(envelope);
        var line = JsonSerializer.Serialize(envelope, IpcJson.Options);
        await _sendLock.WaitAsync(cancellationToken);
        try
        {
            await _writer.WriteLineAsync(line.AsMemory(), cancellationToken);
            await _writer.FlushAsync(cancellationToken);
            var reply = await _reader.ReadLineAsync(cancellationToken);
            if (reply is null)
            {
                throw new IOException("The supervisor closed the connection before answering.");
            }

            return SupervisorResponse.Parse(reply);
        }
        finally
        {
            _sendLock.Release();
        }
    }

    /// <inheritdoc />
    public async ValueTask DisposeAsync()
    {
        await _writer.DisposeAsync();
        _reader.Dispose();
        await _pipe.DisposeAsync();
        _sendLock.Dispose();
    }
}
