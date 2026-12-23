using Nirman.Ipc;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The supervisor-start decision logic (ADR-002A): locate the supervisor only
/// beside <c>Nirman.exe</c>, start it only when the discovery record is absent,
/// wait for the record with bounded backoff, validate it, and fail typed. Every
/// filesystem, process, delay, and health operation is faked so no real
/// supervisor runs.
/// </summary>
public sealed class SupervisorLauncherTests
{
    private const string Root = "C:\\nirman-launcher-tests\\installation";

    private static string ExecutablePath => Path.Combine(Root, SupervisorLauncher.SupervisorExecutableName);

    private static string DiscoveryRecordPath => Path.Combine(Root, "supervisor-discovery.json");

    [Fact]
    public async Task Ensure_returns_already_running_without_starting_when_the_record_exists()
    {
        var harness = new LauncherHarness(ExecutablePath, DiscoveryRecordPath) { RecordExists = true };

        var outcome = await harness.CreateLauncher().EnsureSupervisorRunningAsync();

        Assert.Equal(SupervisorStartOutcome.AlreadyRunning, outcome);
        Assert.Equal(0, harness.StartCalls);
        Assert.Equal(1, harness.HealthChecks);
        Assert.Empty(harness.Delays);
    }

    [Fact]
    public async Task Ensure_starts_the_supervisor_and_waits_for_its_record()
    {
        var harness = new LauncherHarness(ExecutablePath, DiscoveryRecordPath)
        {
            RecordAppearsAfterStart = true,
        };

        var outcome = await harness.CreateLauncher().EnsureSupervisorRunningAsync();

        Assert.Equal(SupervisorStartOutcome.Started, outcome);
        Assert.Equal(1, harness.StartCalls);
        Assert.Equal(1, harness.HealthChecks);
        Assert.NotEmpty(harness.Delays);
        Assert.All(harness.Delays, delay => Assert.InRange(delay, TimeSpan.Zero, SupervisorLaunchPolicy.Default.MaxBackoff));
    }

    [Fact]
    public async Task Ensure_fails_typed_when_the_executable_is_missing()
    {
        var harness = new LauncherHarness(ExecutablePath, DiscoveryRecordPath) { ExecutableExists = false };

        var error = await Assert.ThrowsAsync<SupervisorLaunchException>(
            () => harness.CreateLauncher().EnsureSupervisorRunningAsync());

        Assert.Equal(SupervisorLaunchFailureCode.ExecutableNotFound, error.Code);
        Assert.Equal(0, harness.StartCalls);
        Assert.Contains(SupervisorLauncher.SupervisorExecutableName, error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public async Task Ensure_gives_up_after_the_bounded_backoff()
    {
        var harness = new LauncherHarness(ExecutablePath, DiscoveryRecordPath);
        var policy = new SupervisorLaunchPolicy
        {
            MaxDiscoveryAttempts = 3,
            InitialBackoff = TimeSpan.FromMilliseconds(10),
            MaxBackoff = TimeSpan.FromMilliseconds(20),
        };

        var error = await Assert.ThrowsAsync<SupervisorLaunchException>(
            () => harness.CreateLauncher(policy).EnsureSupervisorRunningAsync());

        Assert.Equal(SupervisorLaunchFailureCode.DiscoveryTimeout, error.Code);
        Assert.Equal(1, harness.StartCalls);
        Assert.Equal(
            [TimeSpan.FromMilliseconds(10), TimeSpan.FromMilliseconds(20), TimeSpan.FromMilliseconds(20)],
            harness.Delays);
    }

    [Fact]
    public async Task Ensure_reports_a_start_failure_as_a_typed_error()
    {
        var harness = new LauncherHarness(ExecutablePath, DiscoveryRecordPath) { FailStart = true };

        var error = await Assert.ThrowsAsync<SupervisorLaunchException>(
            () => harness.CreateLauncher().EnsureSupervisorRunningAsync());

        Assert.Equal(SupervisorLaunchFailureCode.StartFailed, error.Code);
        Assert.True(harness.StartLockAvailable);
    }

    [Fact]
    public async Task Ensure_lets_only_one_concurrent_host_process_start_the_supervisor()
    {
        var harness = new LauncherHarness(ExecutablePath, DiscoveryRecordPath)
        {
            RecordAppearsAfterStart = true,
            PauseStart = true,
        };

        var first = harness.CreateLauncher().EnsureSupervisorRunningAsync();
        await harness.StartEntered.Task;
        var second = harness.CreateLauncher().EnsureSupervisorRunningAsync();
        await harness.SecondLockAttempt.Task;
        harness.ReleaseStart.TrySetResult();

        var outcomes = await Task.WhenAll(first, second);

        Assert.Equal(1, harness.StartCalls);
        Assert.Single(outcomes, outcome => outcome == SupervisorStartOutcome.Started);
        Assert.Single(outcomes, outcome => outcome == SupervisorStartOutcome.AlreadyRunning);
        Assert.True(harness.StartLockAvailable);
    }

    [Fact]
    public async Task Ensure_propagates_an_existing_record_that_fails_health_check()
    {
        var harness = new LauncherHarness(ExecutablePath, DiscoveryRecordPath)
        {
            RecordExists = true,
            FailHealthCheck = true,
        };

        await Assert.ThrowsAsync<SupervisorDiscoveryException>(
            () => harness.CreateLauncher().EnsureSupervisorRunningAsync());

        Assert.Equal(0, harness.StartCalls);
    }

    [Fact]
    public async Task Ensure_propagates_cancellation_while_waiting()
    {
        var harness = new LauncherHarness(ExecutablePath, DiscoveryRecordPath) { CancelOnDelay = true };

        await Assert.ThrowsAnyAsync<OperationCanceledException>(
            () => harness.CreateLauncher().EnsureSupervisorRunningAsync());
    }

    [Fact]
    public void Resolve_places_the_supervisor_beside_the_application()
    {
        var resolved = SupervisorLauncher.ResolveSupervisorExecutablePath(Root);

        Assert.Equal(Path.Combine(Root, SupervisorLauncher.SupervisorExecutableName), resolved);
        Assert.Equal(Root, Path.GetDirectoryName(resolved));
    }

    [Fact]
    public async Task Recover_starts_the_supervisor_and_waits_for_a_rewritten_record()
    {
        var harness = new LauncherHarness(ExecutablePath, DiscoveryRecordPath)
        {
            RecordExists = true,
            RecordIdentity = "supervisor-stale",
            RewriteRecordAfterStart = true,
        };

        var outcome = await harness.CreateLauncher().EnsureSupervisorRunningAfterStaleRecordAsync();

        Assert.Equal(SupervisorStartOutcome.Started, outcome);
        Assert.Equal(1, harness.StartCalls);
        Assert.Equal(1, harness.HealthChecks);
        Assert.NotEmpty(harness.Delays);
        Assert.All(
            harness.Delays,
            delay => Assert.InRange(delay, TimeSpan.Zero, SupervisorLaunchPolicy.Default.MaxBackoff));
    }

    [Fact]
    public async Task Recover_treats_an_unreadable_record_as_stale()
    {
        var harness = new LauncherHarness(ExecutablePath, DiscoveryRecordPath)
        {
            RecordExists = true,
            RecordIdentity = null,
            RewriteRecordAfterStart = true,
        };

        var outcome = await harness.CreateLauncher().EnsureSupervisorRunningAfterStaleRecordAsync();

        Assert.Equal(SupervisorStartOutcome.Started, outcome);
        Assert.Equal(1, harness.StartCalls);
    }

    [Fact]
    public async Task Recover_gives_up_when_the_record_is_not_rewritten()
    {
        var harness = new LauncherHarness(ExecutablePath, DiscoveryRecordPath)
        {
            RecordExists = true,
            RecordIdentity = "supervisor-stale",
        };
        var policy = new SupervisorLaunchPolicy
        {
            MaxDiscoveryAttempts = 3,
            InitialBackoff = TimeSpan.FromMilliseconds(10),
            MaxBackoff = TimeSpan.FromMilliseconds(20),
        };

        var error = await Assert.ThrowsAsync<SupervisorLaunchException>(
            () => harness.CreateLauncher(policy).EnsureSupervisorRunningAfterStaleRecordAsync());

        Assert.Equal(SupervisorLaunchFailureCode.DiscoveryTimeout, error.Code);
        Assert.Equal(1, harness.StartCalls);
        Assert.Equal(
            [TimeSpan.FromMilliseconds(10), TimeSpan.FromMilliseconds(20), TimeSpan.FromMilliseconds(20)],
            harness.Delays);
    }

    [Fact]
    public async Task Recover_does_not_start_a_second_supervisor_after_another_process_rewrote_the_record()
    {
        var harness = new LauncherHarness(ExecutablePath, DiscoveryRecordPath)
        {
            RecordExists = true,
            RecordIdentity = "supervisor-stale",
            RewriteRecordAfterStart = true,
            PauseStart = true,
        };

        var first = harness.CreateLauncher().EnsureSupervisorRunningAfterStaleRecordAsync();
        await harness.StartEntered.Task;
        var second = harness.CreateLauncher().EnsureSupervisorRunningAfterStaleRecordAsync();
        await harness.SecondLockAttempt.Task;
        harness.ReleaseStart.TrySetResult();

        var outcomes = await Task.WhenAll(first, second);

        Assert.Equal(1, harness.StartCalls);
        Assert.All(outcomes, outcome => Assert.Equal(SupervisorStartOutcome.Started, outcome));
        Assert.True(harness.StartLockAvailable);
    }

    [Fact]
    public async Task Recover_fails_typed_when_the_executable_is_missing()
    {
        var harness = new LauncherHarness(ExecutablePath, DiscoveryRecordPath)
        {
            RecordExists = true,
            ExecutableExists = false,
        };

        var error = await Assert.ThrowsAsync<SupervisorLaunchException>(
            () => harness.CreateLauncher().EnsureSupervisorRunningAfterStaleRecordAsync());

        Assert.Equal(SupervisorLaunchFailureCode.ExecutableNotFound, error.Code);
        Assert.Equal(0, harness.StartCalls);
    }

    [Fact]
    public async Task Ensure_probes_the_executable_through_the_launch_environment()
    {
        // The path does not exist on this machine: a launcher that probed the
        // real filesystem would fail instead of starting the supervisor.
        var harness = new LauncherHarness(ExecutablePath, DiscoveryRecordPath)
        {
            RecordAppearsAfterStart = true,
        };

        var outcome = await harness.CreateLauncher().EnsureSupervisorRunningAsync();

        Assert.Equal(SupervisorStartOutcome.Started, outcome);
        Assert.Equal(1, harness.StartCalls);
        Assert.Equal([ExecutablePath], harness.ExecutableProbes);
    }

    [Fact]
    public async Task Ensure_ignores_a_real_file_the_launch_environment_does_not_report()
    {
        var directory = Path.Combine(
            Path.GetTempPath(),
            "nirman-launcher-probe",
            Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(directory);
        try
        {
            var executablePath = SupervisorLauncher.ResolveSupervisorExecutablePath(directory);
            await File.WriteAllTextAsync(executablePath, string.Empty);
            var harness = new LauncherHarness(executablePath, DiscoveryRecordPath)
            {
                ExecutableExists = false,
            };

            var error = await Assert.ThrowsAsync<SupervisorLaunchException>(
                () => harness.CreateLauncher().EnsureSupervisorRunningAsync());

            Assert.Equal(SupervisorLaunchFailureCode.ExecutableNotFound, error.Code);
            Assert.Equal(0, harness.StartCalls);
        }
        finally
        {
            Directory.Delete(directory, recursive: true);
        }
    }

    /// <summary>Fake filesystem, process, delay, and health operations for one launcher.</summary>
    private sealed class LauncherHarness : IDisposable
    {
        private readonly string _executablePath;
        private readonly string _discoveryRecordPath;
        private readonly SemaphoreSlim _startLock = new(1, 1);
        private int _lockAttempts;

        public LauncherHarness(string executablePath, string discoveryRecordPath)
        {
            _executablePath = executablePath;
            _discoveryRecordPath = discoveryRecordPath;
        }

        public bool RecordExists { get; set; }

        /// <summary>
        /// Whether the fake filesystem reports the supervisor executable as
        /// installed. The launcher must probe through this operation, never
        /// through the real filesystem.
        /// </summary>
        public bool ExecutableExists { get; set; } = true;

        /// <summary>The executable paths the launcher probed, in order.</summary>
        public List<string> ExecutableProbes { get; } = [];

        public bool RecordAppearsAfterStart { get; init; }

        /// <summary>The supervisor instance identity the fake record reports, or null when unreadable.</summary>
        public string? RecordIdentity { get; set; } = "supervisor-existing";

        /// <summary>Whether a start rewrites the record with a new supervisor identity.</summary>
        public bool RewriteRecordAfterStart { get; init; }

        public bool FailStart { get; init; }

        public bool FailHealthCheck { get; init; }

        public bool CancelOnDelay { get; init; }

        /// <summary>Whether a start pauses on <see cref="ReleaseStart"/> so a second caller can contend.</summary>
        public bool PauseStart { get; init; }

        public int StartCalls { get; private set; }

        public int HealthChecks { get; private set; }

        public List<TimeSpan> Delays { get; } = [];

        /// <summary>Completes when a start has been entered.</summary>
        public TaskCompletionSource StartEntered { get; } =
            new(TaskCreationOptions.RunContinuationsAsynchronously);

        /// <summary>Completes when a second caller is waiting for the start lock.</summary>
        public TaskCompletionSource SecondLockAttempt { get; } =
            new(TaskCreationOptions.RunContinuationsAsynchronously);

        /// <summary>Releases a paused start.</summary>
        public TaskCompletionSource ReleaseStart { get; } =
            new(TaskCreationOptions.RunContinuationsAsynchronously);

        /// <summary>Whether no caller currently holds the start lock.</summary>
        public bool StartLockAvailable => _startLock.CurrentCount == 1;

        public void Dispose() => _startLock.Dispose();

        public SupervisorLauncher CreateLauncher(SupervisorLaunchPolicy? policy = null) =>
            new(
                new SupervisorLaunchEnvironment
                {
                    ExecutablePath = _executablePath,
                    DiscoveryRecordPath = _discoveryRecordPath,
                    ExecutableExists = path =>
                    {
                        ExecutableProbes.Add(path);
                        return ExecutableExists;
                    },
                    DiscoveryRecordExists = _ => RecordExists,
                    AcquireStartLock = async cancellationToken =>
                    {
                        var attempt = Interlocked.Increment(ref _lockAttempts);
                        if (attempt >= 2)
                        {
                            SecondLockAttempt.TrySetResult();
                        }

                        await _startLock.WaitAsync(cancellationToken);
                        return new StartLockReleaser(_startLock);
                    },
                    StartSupervisor = async (_, _) =>
                    {
                        StartCalls++;
                        StartEntered.TrySetResult();
                        if (PauseStart)
                        {
                            await ReleaseStart.Task;
                        }

                        if (FailStart)
                        {
                            throw new SupervisorLaunchException(
                                SupervisorLaunchFailureCode.StartFailed, "The supervisor did not start.");
                        }

                        if (RecordAppearsAfterStart)
                        {
                            RecordExists = true;
                        }

                        if (RewriteRecordAfterStart)
                        {
                            RecordExists = true;
                            RecordIdentity = "supervisor-rewritten";
                        }
                    },
                    Delay = (delay, _) =>
                    {
                        Delays.Add(delay);
                        return CancelOnDelay ? throw new OperationCanceledException() : Task.CompletedTask;
                    },
                    HealthCheck = (_, _) =>
                    {
                        HealthChecks++;
                        return FailHealthCheck
                            ? throw new SupervisorDiscoveryException("The discovery record is malformed.")
                            : Task.CompletedTask;
                    },
                    DiscoveryRecordIdentity = (_, _) => Task.FromResult(RecordIdentity),
                },
                policy);

        /// <summary>Releases the fake start lock exactly once.</summary>
        private sealed class StartLockReleaser : IAsyncDisposable
        {
            private SemaphoreSlim? _semaphore;

            public StartLockReleaser(SemaphoreSlim semaphore)
            {
                _semaphore = semaphore;
            }

            public ValueTask DisposeAsync()
            {
                Interlocked.Exchange(ref _semaphore, null)?.Release();
                return ValueTask.CompletedTask;
            }
        }
    }
}
