using System.Security.Principal;
using System.Text.Json;
using Nirman.Ipc;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The presentation-side identity: its user scope is the operating-system
/// identity of the process account, and one resolved identity is reused by the
/// handshake and every command envelope (TA §57.3).
/// </summary>
public sealed class SupervisorClientIdentityTests
{
    [Fact]
    public void User_scope_is_the_security_identifier_of_the_process_account()
    {
        if (!OperatingSystem.IsWindows())
        {
            return;
        }

        using var windowsIdentity = WindowsIdentity.GetCurrent();
        var expected = "user-" + windowsIdentity.User!.Value;

        Assert.Equal(expected, SupervisorClientIdentity.CurrentUserScope);
        Assert.StartsWith("user-S-1-", SupervisorClientIdentity.CurrentUserScope);
        Assert.NotEqual("user-" + Environment.UserName, SupervisorClientIdentity.CurrentUserScope);
    }

    [Fact]
    public void User_scope_falls_back_to_the_account_name_off_windows()
    {
        var scope = SupervisorClientIdentity.ResolveUserScope(
            isWindows: false,
            userName: "fallback-account",
            windowsSecurityIdentifier: () => throw new InvalidOperationException(
                "A non-Windows host must not read a Windows token."));

        Assert.Equal("user-fallback-account", scope);
    }

    [Fact]
    public void User_scope_uses_the_token_security_identifier_on_windows()
    {
        var scope = SupervisorClientIdentity.ResolveUserScope(
            isWindows: true,
            userName: "ignored-name",
            windowsSecurityIdentifier: () => "S-1-5-21-test");

        Assert.Equal("user-S-1-5-21-test", scope);
    }

    [Fact]
    public void User_scope_rejects_a_windows_token_without_a_security_identifier()
    {
        var error = Assert.Throws<InvalidOperationException>(
            () => SupervisorClientIdentity.ResolveUserScope(
                isWindows: true,
                userName: "someone",
                windowsSecurityIdentifier: () => null));

        Assert.Contains("security identifier", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void User_scope_is_stable_across_calls()
    {
        var first = SupervisorClientIdentity.CurrentUserScope;
        var second = SupervisorClientIdentity.CurrentUserScope;

        Assert.Equal(first, second);
        Assert.False(string.IsNullOrWhiteSpace(first));
        Assert.StartsWith("user-", first);
    }

    [Fact]
    public async Task Resolve_reuses_the_process_identity_for_the_handshake_and_every_envelope()
    {
        var directory = Directory.CreateTempSubdirectory("nirman-identity-");
        try
        {
            var path = Path.Combine(directory.FullName, "supervisor-discovery.json");
            await File.WriteAllTextAsync(
                path,
                JsonSerializer.Serialize(new
                {
                    pipeName = "nirman-supervisor-test",
                    supervisorInstanceId = "supervisor-1",
                    installationId = "install-from-discovery",
                    protocolVersion = 1,
                    writtenAt = "2026-01-01T00:00:00Z",
                }));

            var first = await SupervisorClientIdentity.ResolveAsync(path);
            var second = await SupervisorClientIdentity.ResolveAsync(path);

            Assert.Equal(first.UserScope, second.UserScope);
            Assert.Equal(first.UiInstanceId, second.UiInstanceId);
            Assert.Equal(SupervisorClientIdentity.ProcessUiInstanceId, first.UiInstanceId);
            Assert.Equal(SupervisorClientIdentity.CurrentUserScope, first.UserScope);

            var handshake = first.CreateHandshake("proj-1");
            var envelope = first.CreateEnvelope(
                "task.start", "proj-1", JsonSerializer.SerializeToElement(new { goal = "x" }));

            Assert.Equal(first.InstallationId, handshake.InstallationIdentity);
            Assert.Equal(first.InstallationId, envelope.InstallationId);
            Assert.Equal(first.UserScope, handshake.AuthenticatedUserScope);
            Assert.Equal(first.UserScope, envelope.UserScope);
        }
        finally
        {
            directory.Delete(recursive: true);
        }
    }
}
