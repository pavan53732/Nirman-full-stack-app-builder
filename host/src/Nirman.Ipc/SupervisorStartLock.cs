namespace Nirman.Ipc;

/// <summary>
/// The per-user inter-process lock that serializes supervisor starts. Two host
/// processes for the same user can observe an absent (or stale) discovery
/// record at the same moment; without a shared lock both would start a
/// supervisor. The lock is an exclusively opened file under
/// <c>%LOCALAPPDATA%\Nirman</c>, which is per-user and per-machine, so the two
/// starters agree on one owner without any new dependency.
/// <para>
/// The operating system releases the handle when its owning process exits, so
/// a crashed starter cannot leave the lock held forever. The lock grants no
/// authority: it only orders who starts the supervisor, and the discovery
/// record remains the source of the supervisor's identity.
/// </para>
/// </summary>
public static class SupervisorStartLock
{
    /// <summary>
    /// The lock file beside the supervisor discovery record:
    /// <c>%LOCALAPPDATA%\Nirman\supervisor-start.lock</c>.
    /// </summary>
    public static string DefaultLockFilePath { get; } = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "Nirman",
        "supervisor-start.lock");

    /// <summary>How long a waiter pauses before trying the lock file again.</summary>
    private static readonly TimeSpan DefaultRetryDelay = TimeSpan.FromMilliseconds(50);

    /// <summary>
    /// Acquires the start lock with the default retry delay, waiting until the
    /// current holder releases it.
    /// </summary>
    /// <param name="lockFilePath">The lock file to hold exclusively.</param>
    /// <param name="cancellationToken">Cancels the wait for the lock.</param>
    /// <returns>The held lock; disposing it releases the lock.</returns>
    public static Task<IAsyncDisposable> AcquireAsync(
        string lockFilePath,
        CancellationToken cancellationToken = default) =>
        AcquireAsync(lockFilePath, DefaultRetryDelay, cancellationToken);

    /// <summary>
    /// Acquires the start lock, waiting until the current holder releases it.
    /// The lock file is opened exclusively (<see cref="FileShare.None"/>), so a
    /// second opener is refused by the operating system until the first handle
    /// is closed.
    /// </summary>
    /// <param name="lockFilePath">The lock file to hold exclusively.</param>
    /// <param name="retryDelay">How long to pause between attempts while another holder owns the lock.</param>
    /// <param name="cancellationToken">Cancels the wait for the lock.</param>
    /// <returns>The held lock; disposing it releases the lock.</returns>
    /// <exception cref="UnauthorizedAccessException">
    /// This account cannot open the lock file; waiting would never succeed.
    /// </exception>
    public static async Task<IAsyncDisposable> AcquireAsync(
        string lockFilePath,
        TimeSpan retryDelay,
        CancellationToken cancellationToken = default)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(lockFilePath);
        if (retryDelay < TimeSpan.Zero)
        {
            throw new ArgumentOutOfRangeException(nameof(retryDelay), "The retry delay must not be negative.");
        }

        var fullPath = Path.GetFullPath(lockFilePath);
        var directory = Path.GetDirectoryName(fullPath);
        if (!string.IsNullOrEmpty(directory))
        {
            Directory.CreateDirectory(directory);
        }

        while (true)
        {
            cancellationToken.ThrowIfCancellationRequested();
            try
            {
                var stream = new FileStream(
                    fullPath,
                    FileMode.OpenOrCreate,
                    FileAccess.ReadWrite,
                    FileShare.None,
                    bufferSize: 1,
                    FileOptions.Asynchronous);
                return new HeldLock(stream);
            }
            catch (IOException ex) when (ex is not (DirectoryNotFoundException or PathTooLongException))
            {
                // Another process holds the lock. Wait for it to release, then
                // try again; the discovery record it writes decides whether
                // this process still needs to start a supervisor.
                await Task.Delay(retryDelay, cancellationToken).ConfigureAwait(false);
            }
        }
    }

    /// <summary>The exclusive file handle; closing it releases the lock.</summary>
    private sealed class HeldLock : IAsyncDisposable
    {
        private FileStream? _stream;

        public HeldLock(FileStream stream)
        {
            _stream = stream;
        }

        public ValueTask DisposeAsync()
        {
            var stream = Interlocked.Exchange(ref _stream, null);
            return stream is null ? ValueTask.CompletedTask : stream.DisposeAsync();
        }
    }
}
