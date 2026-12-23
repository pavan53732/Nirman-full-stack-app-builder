using System.ComponentModel;
using System.Diagnostics;

namespace Nirman.Ipc;

/// <summary>What an ensure-running call found or did.</summary>
public enum SupervisorStartOutcome
{
    /// <summary>A live supervisor discovery record was already present.</summary>
    AlreadyRunning,

    /// <summary>The supervisor executable was started and its discovery record appeared.</summary>
    Started,
}

/// <summary>The typed reason a supervisor could not be made available.</summary>
public enum SupervisorLaunchFailureCode
{
    /// <summary>The supervisor executable is not installed beside <c>Nirman.exe</c>.</summary>
    ExecutableNotFound,

    /// <summary>The operating system refused to start the supervisor process.</summary>
    StartFailed,

    /// <summary>The supervisor started but published no discovery record in time.</summary>
    DiscoveryTimeout,
}

/// <summary>
/// A typed supervisor-start failure. It is an <see cref="IOException"/> because
/// the supervisor is unreachable for the same reason a dropped pipe is.
/// </summary>
public sealed class SupervisorLaunchException : IOException
{
    /// <summary>Creates the exception with a typed code and a safe message.</summary>
    /// <param name="code">Why the supervisor could not be made available.</param>
    /// <param name="message">What the user can do about it.</param>
    public SupervisorLaunchException(SupervisorLaunchFailureCode code, string message)
        : base(message)
    {
        Code = code;
    }

    /// <summary>Creates the exception with a typed code, a safe message, and its cause.</summary>
    /// <param name="code">Why the supervisor could not be made available.</param>
    /// <param name="message">What the user can do about it.</param>
    /// <param name="innerException">The underlying process-start failure.</param>
    public SupervisorLaunchException(
        SupervisorLaunchFailureCode code,
        string message,
        Exception innerException)
        : base(message, innerException)
    {
        Code = code;
    }

    /// <summary>Why the supervisor could not be made available.</summary>
    public SupervisorLaunchFailureCode Code { get; }
}

/// <summary>
/// The bounded wait for a started supervisor's discovery record. The attempt
/// count and backoff cap keep a failed start from retrying forever; they are a
/// process-liveness bound, not a usage budget.
/// </summary>
public sealed record SupervisorLaunchPolicy
{
    /// <summary>The production policy.</summary>
    public static SupervisorLaunchPolicy Default { get; } = new();

    /// <summary>How many times the discovery record is probed after a start.</summary>
    public int MaxDiscoveryAttempts { get; init; } = 20;

    /// <summary>The wait before the first probe.</summary>
    public TimeSpan InitialBackoff { get; init; } = TimeSpan.FromMilliseconds(50);

    /// <summary>The cap the doubling backoff never exceeds.</summary>
    public TimeSpan MaxBackoff { get; init; } = TimeSpan.FromMilliseconds(400);
}

/// <summary>
/// The injectable inputs of <see cref="SupervisorLauncher"/>: paths plus the
/// filesystem, process, delay, and health operations. Production supplies the
/// real implementations; tests supply fakes so no real supervisor is needed.
/// </summary>
public sealed record SupervisorLaunchEnvironment
{
    /// <summary>Absolute path of <c>NirmanSupervisor.exe</c> beside <c>Nirman.exe</c>.</summary>
    public required string ExecutablePath { get; init; }

    /// <summary>Absolute path of the supervisor's per-user discovery record.</summary>
    public required string DiscoveryRecordPath { get; init; }

    /// <summary>
    /// Whether the supervisor executable exists at the given absolute path.
    /// Every executable probe goes through this operation, so the launcher
    /// never reads the real filesystem behind the environment's back.
    /// </summary>
    public required Func<string, bool> ExecutableExists { get; init; }

    /// <summary>Whether the discovery record file exists.</summary>
    public required Func<string, bool> DiscoveryRecordExists { get; init; }

    /// <summary>Starts the supervisor process at the given absolute path.</summary>
    public required Func<string, CancellationToken, Task> StartSupervisor { get; init; }

    /// <summary>Waits for the given interval.</summary>
    public required Func<TimeSpan, CancellationToken, Task> Delay { get; init; }

    /// <summary>
    /// Acquires the per-user inter-process lock that serializes supervisor
    /// starts across host processes. Disposing the result releases it.
    /// </summary>
    public required Func<CancellationToken, Task<IAsyncDisposable>> AcquireStartLock { get; init; }

    /// <summary>Validates the published discovery record before it is used.</summary>
    public required Func<string, CancellationToken, Task> HealthCheck { get; init; }

    /// <summary>
    /// Reads the supervisor instance identity from a discovery record, or
    /// returns <see langword="null"/> when the record is absent, unreadable, or
    /// malformed. Used to tell a rewritten record from a stale one.
    /// </summary>
    public required Func<string, CancellationToken, Task<string?>> DiscoveryRecordIdentity { get; init; }
}

/// <summary>
/// Ensures the local supervisor is running before the host connects (ADR-002A:
/// "Starting Nirman must ensure that the compatible supervisor is running";
/// TA §3.5 lists <c>Nirman.exe</c> as a permitted starter of
/// <c>NirmanSupervisor.exe</c>; TA §57.3 discovers it through the per-user
/// discovery record).
/// <para>
/// It locates the supervisor only beside <c>Nirman.exe</c> and starts it directly
/// with no shell, no command line, and no <c>PATH</c> lookup. It holds no
/// authority: it creates no supervisor state, reads no ledger, and decides
/// nothing the control plane does. If the discovery record is already present
/// it starts nothing and only validates the record.
/// </para>
/// </summary>
public sealed class SupervisorLauncher
{
    /// <summary>The supervisor executable name, installed beside <c>Nirman.exe</c>.</summary>
    public const string SupervisorExecutableName = "NirmanSupervisor.exe";

    private readonly SupervisorLaunchEnvironment _environment;
    private readonly SupervisorLaunchPolicy _policy;

    /// <summary>Creates a launcher over an injectable environment.</summary>
    /// <param name="environment">The paths and operations to use.</param>
    /// <param name="policy">The bounded wait policy, or the default.</param>
    public SupervisorLauncher(
        SupervisorLaunchEnvironment environment,
        SupervisorLaunchPolicy? policy = null)
    {
        ArgumentNullException.ThrowIfNull(environment);
        _environment = environment;
        _policy = policy ?? SupervisorLaunchPolicy.Default;
        if (_policy.MaxDiscoveryAttempts <= 0)
        {
            throw new ArgumentOutOfRangeException(nameof(policy), "MaxDiscoveryAttempts must be positive.");
        }

        if (_policy.InitialBackoff <= TimeSpan.Zero || _policy.MaxBackoff < _policy.InitialBackoff)
        {
            throw new ArgumentOutOfRangeException(
                nameof(policy),
                "The backoff must be positive and MaxBackoff must not be less than InitialBackoff.");
        }
    }

    /// <summary>
    /// The supervisor executable beside the application: the application
    /// directory plus <see cref="SupervisorExecutableName"/>. No other location
    /// is searched.
    /// </summary>
    /// <param name="applicationDirectory">The directory that holds <c>Nirman.exe</c>.</param>
    /// <returns>The absolute supervisor executable path.</returns>
    public static string ResolveSupervisorExecutablePath(string applicationDirectory)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(applicationDirectory);
        return Path.Combine(Path.GetFullPath(applicationDirectory), SupervisorExecutableName);
    }

    /// <summary>
    /// The production launcher for an application directory: real filesystem,
    /// process start, delay, and discovery-record validation.
    /// </summary>
    /// <param name="applicationDirectory">The directory that holds <c>Nirman.exe</c>.</param>
    /// <returns>The production launcher.</returns>
    public static SupervisorLauncher CreateDefault(string applicationDirectory) =>
        new(
            new SupervisorLaunchEnvironment
            {
                ExecutablePath = ResolveSupervisorExecutablePath(applicationDirectory),
                DiscoveryRecordPath = SupervisorConnection.DefaultDiscoveryRecordPath,
                ExecutableExists = File.Exists,
                DiscoveryRecordExists = File.Exists,
                StartSupervisor = StartSupervisorProcessAsync,
                Delay = Task.Delay,
                AcquireStartLock = cancellationToken => SupervisorStartLock.AcquireAsync(
                    SupervisorStartLock.DefaultLockFilePath,
                    cancellationToken),
                HealthCheck = CheckDiscoveryRecordAsync,
                DiscoveryRecordIdentity = TryReadDiscoveryRecordIdentityAsync,
            });

    /// <summary>
    /// Ensures a supervisor is available. If the discovery record exists, it is
    /// validated and nothing is started. Otherwise the supervisor beside
    /// <c>Nirman.exe</c> is started, its discovery record is awaited with bounded
    /// exponential backoff, and the record is validated before this returns.
    /// </summary>
    /// <param name="cancellationToken">Cancels the start, the wait, and the validation.</param>
    /// <returns>Whether a supervisor was already running or was started.</returns>
    /// <exception cref="SupervisorLaunchException">
    /// The executable is missing, could not be started, or published no usable
    /// discovery record in time.
    /// </exception>
    public async Task<SupervisorStartOutcome> EnsureSupervisorRunningAsync(
        CancellationToken cancellationToken = default)
    {
        if (_environment.DiscoveryRecordExists(_environment.DiscoveryRecordPath))
        {
            await _environment.HealthCheck(_environment.DiscoveryRecordPath, cancellationToken)
                .ConfigureAwait(false);
            return SupervisorStartOutcome.AlreadyRunning;
        }

        // Only one host process per user may start a supervisor. A loser waits
        // for the lock, then finds the winner's discovery record and connects
        // to that supervisor instead of starting a second process.
        await using var startLock = await _environment.AcquireStartLock(cancellationToken)
            .ConfigureAwait(false);

        if (_environment.DiscoveryRecordExists(_environment.DiscoveryRecordPath))
        {
            await _environment.HealthCheck(_environment.DiscoveryRecordPath, cancellationToken)
                .ConfigureAwait(false);
            return SupervisorStartOutcome.AlreadyRunning;
        }

        if (!_environment.ExecutableExists(_environment.ExecutablePath))
        {
            throw new SupervisorLaunchException(
                SupervisorLaunchFailureCode.ExecutableNotFound,
                $"{SupervisorExecutableName} was not found beside Nirman.exe. "
                + "Reinstall Nirman, then select Retry.");
        }

        await _environment.StartSupervisor(_environment.ExecutablePath, cancellationToken)
            .ConfigureAwait(false);

        var backoff = _policy.InitialBackoff;
        for (var attempt = 0; attempt < _policy.MaxDiscoveryAttempts; attempt++)
        {
            await _environment.Delay(backoff, cancellationToken).ConfigureAwait(false);
            if (_environment.DiscoveryRecordExists(_environment.DiscoveryRecordPath))
            {
                await _environment.HealthCheck(_environment.DiscoveryRecordPath, cancellationToken)
                    .ConfigureAwait(false);
                return SupervisorStartOutcome.Started;
            }

            backoff = TimeSpan.FromMilliseconds(
                Math.Min(backoff.TotalMilliseconds * 2, _policy.MaxBackoff.TotalMilliseconds));
        }

        throw new SupervisorLaunchException(
            SupervisorLaunchFailureCode.DiscoveryTimeout,
            "The local supervisor did not become ready. Select Retry to try again.");
    }

    /// <summary>
    /// Recovers from a discovery record that may be stale: the record exists,
    /// but the supervisor it names did not answer a connect in time.
    /// <para>
    /// It starts the supervisor beside <c>Nirman.exe</c> and waits, with the
    /// same bounded exponential backoff, for the record to be <em>rewritten</em>
    /// — a readable record whose supervisor instance identity differs from the
    /// one captured before the start. The rewritten record is then validated
    /// before this returns. It deletes nothing: the supervisor replaces its own
    /// record under the user's local application data, and no path outside
    /// <c>%LOCALAPPDATA%\Nirman</c> is touched.
    /// </para>
    /// </summary>
    /// <param name="cancellationToken">Cancels the start, the wait, and the validation.</param>
    /// <returns><see cref="SupervisorStartOutcome.Started"/> once a rewritten record is valid.</returns>
    /// <exception cref="SupervisorLaunchException">
    /// The executable is missing, could not be started, or the record was not
    /// rewritten in time.
    /// </exception>
    public async Task<SupervisorStartOutcome> EnsureSupervisorRunningAfterStaleRecordAsync(
        CancellationToken cancellationToken = default)
    {
        if (!_environment.ExecutableExists(_environment.ExecutablePath))
        {
            throw new SupervisorLaunchException(
                SupervisorLaunchFailureCode.ExecutableNotFound,
                $"{SupervisorExecutableName} was not found beside Nirman.exe. "
                + "Reinstall Nirman, then select Retry.");
        }

        // What the record said before the start. An absent, unreadable, or
        // malformed record has no identity, so the first readable record then
        // counts as rewritten.
        var previousIdentity = await _environment
            .DiscoveryRecordIdentity(_environment.DiscoveryRecordPath, cancellationToken)
            .ConfigureAwait(false);

        // Only one host process per user may start a supervisor. The identity
        // is captured before the wait, so a record rewritten by the lock's
        // previous holder is recognized as fresh and no second supervisor is
        // started.
        await using var startLock = await _environment.AcquireStartLock(cancellationToken)
            .ConfigureAwait(false);

        if (previousIdentity is not null)
        {
            var identityAfterWait = await _environment
                .DiscoveryRecordIdentity(_environment.DiscoveryRecordPath, cancellationToken)
                .ConfigureAwait(false);
            if (identityAfterWait is not null
                && !string.Equals(identityAfterWait, previousIdentity, StringComparison.Ordinal))
            {
                await _environment.HealthCheck(_environment.DiscoveryRecordPath, cancellationToken)
                    .ConfigureAwait(false);
                return SupervisorStartOutcome.Started;
            }
        }

        await _environment.StartSupervisor(_environment.ExecutablePath, cancellationToken)
            .ConfigureAwait(false);

        var backoff = _policy.InitialBackoff;
        for (var attempt = 0; attempt < _policy.MaxDiscoveryAttempts; attempt++)
        {
            await _environment.Delay(backoff, cancellationToken).ConfigureAwait(false);
            if (_environment.DiscoveryRecordExists(_environment.DiscoveryRecordPath))
            {
                var identity = await _environment
                    .DiscoveryRecordIdentity(_environment.DiscoveryRecordPath, cancellationToken)
                    .ConfigureAwait(false);
                if (identity is not null
                    && !string.Equals(identity, previousIdentity, StringComparison.Ordinal))
                {
                    await _environment.HealthCheck(_environment.DiscoveryRecordPath, cancellationToken)
                        .ConfigureAwait(false);
                    return SupervisorStartOutcome.Started;
                }
            }

            backoff = TimeSpan.FromMilliseconds(
                Math.Min(backoff.TotalMilliseconds * 2, _policy.MaxBackoff.TotalMilliseconds));
        }

        throw new SupervisorLaunchException(
            SupervisorLaunchFailureCode.DiscoveryTimeout,
            "The local supervisor did not become ready. Select Retry to try again.");
    }

    private static Task StartSupervisorProcessAsync(
        string executablePath,
        CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        var startInfo = new ProcessStartInfo(executablePath)
        {
            // No shell, no redirection, no inherited console: the supervisor is
            // started directly from its absolute path beside Nirman.exe.
            UseShellExecute = false,
            CreateNoWindow = true,
            WorkingDirectory = Path.GetDirectoryName(executablePath) ?? AppContext.BaseDirectory,
        };

        try
        {
            using var process = Process.Start(startInfo);
            if (process is null)
            {
                throw new SupervisorLaunchException(
                    SupervisorLaunchFailureCode.StartFailed,
                    $"{SupervisorExecutableName} did not start. Select Retry to try again.");
            }
        }
        catch (Exception ex) when (ex is Win32Exception or InvalidOperationException or PlatformNotSupportedException)
        {
            throw new SupervisorLaunchException(
                SupervisorLaunchFailureCode.StartFailed,
                $"{SupervisorExecutableName} could not be started. Select Retry to try again.",
                ex);
        }

        return Task.CompletedTask;
    }

    private static async Task CheckDiscoveryRecordAsync(
        string discoveryRecordPath,
        CancellationToken cancellationToken)
    {
        _ = await SupervisorConnection
            .ReadDiscoveryRecordAsync(discoveryRecordPath, cancellationToken)
            .ConfigureAwait(false);
    }

    private static async Task<string?> TryReadDiscoveryRecordIdentityAsync(
        string discoveryRecordPath,
        CancellationToken cancellationToken)
    {
        try
        {
            var record = await SupervisorConnection
                .ReadDiscoveryRecordAsync(discoveryRecordPath, cancellationToken)
                .ConfigureAwait(false);
            return record.SupervisorInstanceId;
        }
        catch (SupervisorDiscoveryException)
        {
            return null;
        }
    }
}
