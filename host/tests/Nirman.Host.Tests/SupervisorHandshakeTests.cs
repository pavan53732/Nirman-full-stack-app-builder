using System.IO.Pipes;
using System.Text;
using System.Text.Json;
using Nirman.Ipc;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The <c>SupervisorConnection</c> handshake (SCHEMAS §2.135, TA §57.3): the
/// request the host writes, the welcome and refusal it reads, and the identity
/// every later command envelope reuses.
/// </summary>
public sealed class SupervisorHandshakeTests
{
    private static string NewPipeName() => "nirman-handshake-test-" + Guid.NewGuid().ToString("N");

    private const string WelcomeReply =
        "{\"messageKind\":\"SUPERVISOR_WELCOME\",\"connectionId\":\"connection-1\","
        + "\"uiInstanceId\":\"ui-1\",\"supervisorInstanceId\":\"supervisor-1\","
        + "\"protocolVersion\":1,\"installationIdentity\":\"install-1\","
        + "\"authenticatedUserScope\":\"user-1\",\"projectScope\":\"proj-1\","
        + "\"lastEventSequence\":7,\"heartbeatState\":\"ACTIVE\","
        + "\"supervisorHealth\":\"READY\","
        + "\"reconnectPolicy\":\"RESUME_FROM_LAST_EVENT_SEQUENCE\"}";

    private const string RefusalReply =
        "{\"messageKind\":\"SUPERVISOR_HANDSHAKE_REFUSED\",\"code\":\"AUTHENTICATION_FAILED\","
        + "\"safeMessage\":\"the handshake carries no authenticated user scope\","
        + "\"retryable\":false,\"protocolVersion\":1,\"supervisorInstanceId\":\"supervisor-1\"}";

    [Fact]
    public async Task SendHandshakeAsync_writes_the_request_and_returns_the_welcome()
    {
        var pipeName = NewPipeName();
        await using var server = new NamedPipeServerStream(
            pipeName, PipeDirection.InOut, 1, PipeTransmissionMode.Byte, PipeOptions.Asynchronous);

        var received = new TaskCompletionSource<string>(TaskCreationOptions.RunContinuationsAsynchronously);
        var serving = Task.Run(async () =>
        {
            await server.WaitForConnectionAsync();
            using var reader = new StreamReader(server, Encoding.UTF8, false, 1024, leaveOpen: true);
            using var writer = new StreamWriter(server, new UTF8Encoding(false), 1024, leaveOpen: true)
            {
                AutoFlush = true,
                NewLine = "\n",
            };
            received.SetResult(await reader.ReadLineAsync() ?? string.Empty);
            await writer.WriteLineAsync(WelcomeReply);
        });

        await using var client = await SupervisorConnection.ConnectAsync(pipeName);
        var request = SupervisorHandshakeRequest.Create("install-1", "ui-1", "user-1", "proj-1", 7);

        var welcome = await client.SendHandshakeAsync(request);
        await serving;

        Assert.Equal(SupervisorHandshakeContract.WelcomeMessageKind, welcome.MessageKind);
        Assert.Equal("connection-1", welcome.ConnectionId);
        Assert.Equal("ui-1", welcome.UiInstanceId);
        Assert.Equal("supervisor-1", welcome.SupervisorInstanceId);
        Assert.Equal(1u, welcome.ProtocolVersion);
        Assert.Equal("install-1", welcome.InstallationIdentity);
        Assert.Equal("user-1", welcome.AuthenticatedUserScope);
        Assert.Equal("proj-1", welcome.ProjectScope);
        Assert.Equal(7UL, welcome.LastEventSequence);
        Assert.Equal("ACTIVE", welcome.HeartbeatState);
        Assert.Equal("READY", welcome.SupervisorHealth);
        Assert.Equal("RESUME_FROM_LAST_EVENT_SEQUENCE", welcome.ReconnectPolicy);

        using var sent = JsonDocument.Parse(await received.Task);
        var root = sent.RootElement;
        Assert.Equal("SUPERVISOR_HANDSHAKE", root.GetProperty("messageKind").GetString());
        Assert.Equal(1u, root.GetProperty("protocolVersion").GetUInt32());
        Assert.Equal("install-1", root.GetProperty("installationIdentity").GetString());
        Assert.Equal("ui-1", root.GetProperty("uiInstanceId").GetString());
        Assert.Equal("user-1", root.GetProperty("authenticatedUserScope").GetString());
        Assert.Equal("proj-1", root.GetProperty("projectScope").GetString());
        Assert.Equal(7UL, root.GetProperty("lastEventSequence").GetUInt64());
    }

    [Fact]
    public async Task SendHandshakeAsync_maps_a_refusal_to_a_typed_exception()
    {
        var pipeName = NewPipeName();
        await using var server = new NamedPipeServerStream(
            pipeName, PipeDirection.InOut, 1, PipeTransmissionMode.Byte, PipeOptions.Asynchronous);

        var serving = Task.Run(async () =>
        {
            await server.WaitForConnectionAsync();
            using var reader = new StreamReader(server, Encoding.UTF8, false, 1024, leaveOpen: true);
            using var writer = new StreamWriter(server, new UTF8Encoding(false), 1024, leaveOpen: true)
            {
                AutoFlush = true,
                NewLine = "\n",
            };
            _ = await reader.ReadLineAsync();
            await writer.WriteLineAsync(RefusalReply);
        });

        await using var client = await SupervisorConnection.ConnectAsync(pipeName);
        var request = SupervisorHandshakeRequest.Create("install-1", "ui-1", "user-1", "proj-1");

        var error = await Assert.ThrowsAsync<SupervisorHandshakeException>(
            () => client.SendHandshakeAsync(request));
        await serving;

        Assert.Equal(SupervisorHandshakeRefusalCode.AuthenticationFailed, error.Code);
        Assert.Equal("AUTHENTICATION_FAILED", error.WireCode);
        Assert.Equal("the handshake carries no authenticated user scope", error.Message);
        Assert.False(error.Retryable);
        Assert.Equal(1u, error.ProtocolVersion);
        Assert.Equal("supervisor-1", error.SupervisorInstanceId);
    }

    [Fact]
    public async Task Connection_identity_is_reused_by_the_handshake_and_every_command_envelope()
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

            var identity = await SupervisorClientIdentity.ResolveAsync(path);
            var handshake = identity.CreateHandshake("proj-1", 3);
            var envelope = identity.CreateEnvelope(
                "task.start", "proj-1", JsonSerializer.SerializeToElement(new { goal = "x" }));

            // The installation is the discovery record's, never a host literal,
            // and the handshake and the command assert the same identity.
            Assert.Equal("install-from-discovery", identity.InstallationId);
            Assert.Equal(identity.InstallationId, handshake.InstallationIdentity);
            Assert.Equal(identity.InstallationId, envelope.InstallationId);
            Assert.Equal(identity.UserScope, handshake.AuthenticatedUserScope);
            Assert.Equal(identity.UserScope, envelope.UserScope);
            Assert.Equal("proj-1", handshake.ProjectScope);
            Assert.Equal("proj-1", envelope.ProjectScope);
            Assert.Equal(3UL, handshake.LastEventSequence);

            // One stable UI instance id per process, and it is a Guid.
            Assert.Equal(SupervisorClientIdentity.ProcessUiInstanceId, identity.UiInstanceId);
            Assert.Equal(identity.UiInstanceId, handshake.UiInstanceId);
            Assert.True(Guid.TryParse(identity.UiInstanceId, out _));
            Assert.Equal(
                identity.UiInstanceId,
                (await SupervisorClientIdentity.ResolveAsync(path)).UiInstanceId);
        }
        finally
        {
            directory.Delete(recursive: true);
        }
    }
}
