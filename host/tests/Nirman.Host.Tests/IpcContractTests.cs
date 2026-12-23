using Nirman.Ipc;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The host contract must match the <c>nirman-ipc</c> Rust crate. The test
/// reads the Rust source so a one-sided change fails here instead of at
/// runtime.
/// </summary>
public sealed class IpcContractTests
{
    internal static string RepoRoot()
    {
        var directory = new DirectoryInfo(AppContext.BaseDirectory);
        while (directory is not null && !File.Exists(Path.Combine(directory.FullName, "Cargo.toml")))
        {
            directory = directory.Parent;
        }

        Assert.NotNull(directory);
        return directory!.FullName;
    }

    [Fact]
    public void Schema_version_matches_the_rust_crate()
    {
        var rust = File.ReadAllText(
            Path.Combine(RepoRoot(), "crates", "nirman-ipc", "src", "lib.rs"));

        Assert.Contains($"pub const SCHEMA_VERSION: u32 = {IpcContract.SchemaVersion};", rust, StringComparison.Ordinal);
    }

    [Fact]
    public void Pipe_name_matches_the_rust_crate()
    {
        var rust = File.ReadAllText(
            Path.Combine(RepoRoot(), "crates", "nirman-ipc", "src", "lib.rs"));

        Assert.Contains($"\"{IpcContract.SupervisorPipeName}\"", rust, StringComparison.Ordinal);
    }
}
