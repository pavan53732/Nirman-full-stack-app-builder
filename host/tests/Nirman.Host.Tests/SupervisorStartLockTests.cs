using Nirman.Ipc;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The per-user start lock: an exclusive lock file that serializes supervisor
/// starts across host processes and is released by disposing its handle.
/// </summary>
public sealed class SupervisorStartLockTests : IDisposable
{
    private readonly string _root = Path.Combine(
        Path.GetTempPath(),
        "nirman-start-lock-tests",
        Guid.NewGuid().ToString("N"));

    public SupervisorStartLockTests()
    {
        Directory.CreateDirectory(_root);
    }

    public void Dispose()
    {
        if (Directory.Exists(_root))
        {
            Directory.Delete(_root, recursive: true);
        }
    }

    private string LockPath => Path.Combine(_root, "supervisor-start.lock");

    [Fact]
    public async Task Acquire_waits_for_the_current_holder_and_then_succeeds()
    {
        var first = await SupervisorStartLock.AcquireAsync(LockPath, TimeSpan.FromMilliseconds(5));
        var second = SupervisorStartLock.AcquireAsync(LockPath, TimeSpan.FromMilliseconds(5));

        await Task.Delay(50);
        Assert.False(second.IsCompleted);

        await first.DisposeAsync();
        await using var acquired = await second.WaitAsync(TimeSpan.FromSeconds(5));
        Assert.NotNull(acquired);
    }

    [Fact]
    public async Task Acquire_can_be_repeated_after_the_holder_releases()
    {
        var first = await SupervisorStartLock.AcquireAsync(LockPath);
        await first.DisposeAsync();

        var second = await SupervisorStartLock.AcquireAsync(LockPath, TimeSpan.FromMilliseconds(5));
        await second.DisposeAsync();
    }

    [Fact]
    public async Task Acquire_is_cancelled_while_another_holder_owns_the_lock()
    {
        var first = await SupervisorStartLock.AcquireAsync(LockPath);
        using var cancellation = new CancellationTokenSource(TimeSpan.FromMilliseconds(50));

        await Assert.ThrowsAnyAsync<OperationCanceledException>(
            () => SupervisorStartLock.AcquireAsync(LockPath, TimeSpan.FromMilliseconds(5), cancellation.Token));

        await first.DisposeAsync();
    }
}
