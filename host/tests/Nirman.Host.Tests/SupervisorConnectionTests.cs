using System.IO.Pipes;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using Nirman.Ipc;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The SupervisorConnection wire protocol: newline-delimited JSON envelopes
/// over a named pipe, with the success and error shapes discriminated by
/// <c>code</c> (TA §57.3, build spec §76.2), and pipe discovery through the
/// supervisor's per-user discovery record.
/// </summary>
public sealed class SupervisorConnectionTests
{
    private static string NewPipeName() => "nirman-test-" + Guid.NewGuid().ToString("N");

    private const string SuccessReply =
        "{\"responseId\":\"r1\",\"commandId\":\"c1\",\"correlationId\":\"c1\",\"causationId\":null,"
        + "\"projectId\":\"proj-1\",\"taskIdOptional\":null,\"status\":\"COMPLETED\","
        + "\"resultSchemaRefOptional\":null,\"resultRefOptional\":{\"ok\":true},"
        + "\"projectionSnapshotRefOptional\":\"projection:proj-1:4\","
        + "\"eventRangeOptional\":{\"fromSequence\":3,\"toSequence\":4},"
        + "\"authorityDecisionRef\":\"decision:project.open:c1\",\"diagnosticRefOptional\":null,"
        + "\"createdAt\":\"2026-01-01T00:00:00Z\"}";

    private const string ErrorReply =
        "{\"errorId\":\"e1\",\"commandId\":\"c2\",\"correlationId\":\"c2\",\"causationId\":null,"
        + "\"code\":\"SCHEMA_MISMATCH\",\"category\":\"VALIDATION\",\"safeMessage\":\"unsupported\","
        + "\"retryable\":false,\"retryAfterOptional\":null,\"recoveryActionOptional\":null,"
        + "\"diagnosticRef\":\"\",\"authorityDecisionRef\":\"decision:task.start:c2\","
        + "\"sensitiveDataOmitted\":true,\"createdAt\":\"2026-01-01T00:00:00Z\"}";

    [Fact]
    public async Task SendAsync_round_trips_a_success_response()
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
            await writer.WriteLineAsync(SuccessReply);
        });

        await using var client = await SupervisorConnection.ConnectAsync(pipeName);
        var envelope = UiCommandEnvelope.Create(
            "project.open", "proj-1", JsonSerializer.SerializeToElement(new { }), "install-1", "user-1");

        var response = await client.SendAsync(envelope);
        await serving;

        var success = Assert.IsType<SupervisorResponse.Success>(response);
        Assert.Equal(UiResponseStatus.Completed, success.Envelope.Status);
        Assert.Equal("c1", success.Envelope.CorrelationId);
        Assert.Equal("projection:proj-1:4", success.Envelope.ProjectionSnapshotRefOptional);
        var range = Assert.IsType<EventRange>(success.Envelope.EventRangeOptional);
        Assert.Equal(3UL, range.FromSequence);
        Assert.Equal(4UL, range.ToSequence);
        Assert.True(
            success.Envelope.ResultRefOptional is { } result
            && result.GetProperty("ok").GetBoolean());

        using var sent = JsonDocument.Parse(await received.Task);
        Assert.Equal("project.open", sent.RootElement.GetProperty("commandKind").GetString());
        Assert.Equal(1, sent.RootElement.GetProperty("schemaVersion").GetInt32());
        Assert.Equal("proj-1", sent.RootElement.GetProperty("projectScope").GetString());
        Assert.Equal(envelope.CorrelationId, sent.RootElement.GetProperty("correlationId").GetString());
    }

    [Fact]
    public async Task SendAsync_returns_a_typed_error_envelope()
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
            await writer.WriteLineAsync(ErrorReply);
        });

        await using var client = await SupervisorConnection.ConnectAsync(pipeName);
        var envelope = UiCommandEnvelope.Create(
            "task.start", "proj-1", JsonSerializer.SerializeToElement(new { goal = "x" }), "install-1", "user-1");

        var response = await client.SendAsync(envelope);
        await serving;

        var error = Assert.IsType<SupervisorResponse.Failure>(response);
        Assert.Equal(UiErrorCode.SchemaMismatch, error.Envelope.Code);
        Assert.Equal(UiErrorCategory.Validation, error.Envelope.Category);
        Assert.Equal("unsupported", error.Envelope.SafeMessage);
        Assert.False(error.Envelope.Retryable);
        Assert.Equal("c2", error.Envelope.CorrelationId);
        Assert.Equal("decision:task.start:c2", error.Envelope.AuthorityDecisionRef);
        Assert.True(error.Envelope.SensitiveDataOmitted);
    }

    [Fact]
    public void Parse_rejects_a_reply_that_is_not_a_json_object()
    {
        // A malformed reply is invalid data, not a transport failure: the
        // caller must not report it as a dropped connection.
        var error = Assert.Throws<InvalidDataException>(() => SupervisorResponse.Parse("[1,2,3]"));

        Assert.Contains("Array", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public async Task ConnectAsync_resolves_the_pipe_name_from_the_discovery_record()
    {
        var pipeName = NewPipeName();
        await using var server = new NamedPipeServerStream(
            pipeName, PipeDirection.InOut, 1, PipeTransmissionMode.Byte, PipeOptions.Asynchronous);
        var directory = Directory.CreateTempSubdirectory("nirman-discovery-");
        try
        {
            var path = Path.Combine(directory.FullName, "supervisor-discovery.json");
            await File.WriteAllTextAsync(
                path,
                JsonSerializer.Serialize(new
                {
                    pipeName,
                    supervisorInstanceId = "supervisor-1",
                    installationId = "install-1",
                    protocolVersion = 1,
                    writtenAt = "2026-01-01T00:00:00Z",
                }));

            var record = await SupervisorConnection.ReadDiscoveryRecordAsync(path);
            Assert.Equal(pipeName, record.PipeName);
            Assert.Equal("supervisor-1", record.SupervisorInstanceId);
            Assert.Equal("install-1", record.InstallationId);
            Assert.Equal(1u, record.ProtocolVersion);

            var waiting = server.WaitForConnectionAsync();
            await using var client = await SupervisorConnection.ConnectFromDiscoveryAsync(path);
            await waiting;
            Assert.True(client.IsConnected);
        }
        finally
        {
            directory.Delete(recursive: true);
        }
    }

    [Fact]
    public async Task ConnectAsync_fails_typed_when_the_discovery_record_is_absent()
    {
        var path = Path.Combine(
            Path.GetTempPath(),
            "nirman-discovery-tests",
            Guid.NewGuid().ToString("N"),
            "supervisor-discovery.json");

        var error = await Assert.ThrowsAsync<SupervisorDiscoveryException>(
            () => SupervisorConnection.ConnectFromDiscoveryAsync(path));

        Assert.Contains("discovery record", error.Message, StringComparison.OrdinalIgnoreCase);
        Assert.IsAssignableFrom<IOException>(error.InnerException);
    }

    [Fact]
    public async Task ConnectAsync_rejects_a_malformed_discovery_record()
    {
        var directory = Directory.CreateTempSubdirectory("nirman-discovery-");
        try
        {
            var path = Path.Combine(directory.FullName, "supervisor-discovery.json");
            await File.WriteAllTextAsync(path, "{ not a discovery record");

            await Assert.ThrowsAsync<SupervisorDiscoveryException>(
                () => SupervisorConnection.ConnectFromDiscoveryAsync(path));
        }
        finally
        {
            directory.Delete(recursive: true);
        }
    }

    [Fact]
    public async Task ConnectWithRecoveryAsync_restarts_the_supervisor_once_when_the_record_is_stale()
    {
        var livePipe = NewPipeName();
        var deadPipe = NewPipeName();
        await using var server = new NamedPipeServerStream(
            livePipe, PipeDirection.InOut, 1, PipeTransmissionMode.Byte, PipeOptions.Asynchronous);
        var directory = Directory.CreateTempSubdirectory("nirman-recovery-");
        try
        {
            var recordPath = Path.Combine(directory.FullName, "supervisor-discovery.json");
            await WriteDiscoveryRecordAsync(recordPath, deadPipe, "supervisor-stale");
            var executablePath = Path.Combine(directory.FullName, SupervisorLauncher.SupervisorExecutableName);
            await File.WriteAllTextAsync(executablePath, string.Empty);
            var starts = 0;
            var launcher = CreateRecoveryLauncher(
                executablePath,
                recordPath,
                async (_, _) =>
                {
                    starts++;
                    await WriteDiscoveryRecordAsync(recordPath, livePipe, "supervisor-rewritten");
                });

            var waiting = server.WaitForConnectionAsync();
            await using var client = await SupervisorConnection
                .ConnectWithRecoveryAsync(launcher, recordPath, timeoutMilliseconds: 150);
            await waiting;

            Assert.True(client.IsConnected);
            Assert.Equal(1, starts);
        }
        finally
        {
            directory.Delete(recursive: true);
        }
    }

    [Fact]
    public async Task ConnectWithRecoveryAsync_retries_only_once_and_rethrows_the_second_timeout()
    {
        var firstDeadPipe = NewPipeName();
        var secondDeadPipe = NewPipeName();
        var directory = Directory.CreateTempSubdirectory("nirman-recovery-");
        try
        {
            var recordPath = Path.Combine(directory.FullName, "supervisor-discovery.json");
            await WriteDiscoveryRecordAsync(recordPath, firstDeadPipe, "supervisor-stale");
            var executablePath = Path.Combine(directory.FullName, SupervisorLauncher.SupervisorExecutableName);
            await File.WriteAllTextAsync(executablePath, string.Empty);
            var starts = 0;
            var launcher = CreateRecoveryLauncher(
                executablePath,
                recordPath,
                async (_, _) =>
                {
                    starts++;
                    await WriteDiscoveryRecordAsync(recordPath, secondDeadPipe, "supervisor-rewritten");
                });

            await Assert.ThrowsAsync<TimeoutException>(
                () => SupervisorConnection.ConnectWithRecoveryAsync(launcher, recordPath, timeoutMilliseconds: 100));

            Assert.Equal(1, starts);
        }
        finally
        {
            directory.Delete(recursive: true);
        }
    }

    private static SupervisorLauncher CreateRecoveryLauncher(
        string executablePath,
        string recordPath,
        Func<string, CancellationToken, Task> startSupervisor) =>
        new(
            new SupervisorLaunchEnvironment
            {
                ExecutablePath = executablePath,
                DiscoveryRecordPath = recordPath,
                ExecutableExists = File.Exists,
                DiscoveryRecordExists = File.Exists,
                StartSupervisor = startSupervisor,
                Delay = Task.Delay,
                AcquireStartLock = cancellationToken => SupervisorStartLock.AcquireAsync(
                    Path.Combine(Path.GetDirectoryName(recordPath)!, "supervisor-start.lock"),
                    cancellationToken),
                HealthCheck = async (path, cancellationToken) =>
                {
                    _ = await SupervisorConnection.ReadDiscoveryRecordAsync(path, cancellationToken);
                },
                DiscoveryRecordIdentity = async (path, cancellationToken) =>
                {
                    try
                    {
                        return (await SupervisorConnection
                            .ReadDiscoveryRecordAsync(path, cancellationToken)).SupervisorInstanceId;
                    }
                    catch (SupervisorDiscoveryException)
                    {
                        return null;
                    }
                },
            },
            new SupervisorLaunchPolicy
            {
                MaxDiscoveryAttempts = 10,
                InitialBackoff = TimeSpan.FromMilliseconds(10),
                MaxBackoff = TimeSpan.FromMilliseconds(40),
            });

    private static Task WriteDiscoveryRecordAsync(string path, string pipeName, string supervisorInstanceId) =>
        File.WriteAllTextAsync(
            path,
            JsonSerializer.Serialize(new
            {
                pipeName,
                supervisorInstanceId,
                installationId = "install-1",
                protocolVersion = 1,
                writtenAt = "2026-01-01T00:00:00Z",
            }));

    [Fact]
    public void Command_kinds_match_the_rust_registry_and_the_canonical_table_in_order()
    {
        var repo = IpcContractTests.RepoRoot();

        // The Rust mirror: the `kind: "x.y"` rows of COMMAND_REGISTRY.
        var rust = File.ReadAllText(Path.Combine(repo, "crates", "nirman-ipc", "src", "lib.rs"));
        var registry = Regex.Match(
            rust,
            @"pub const COMMAND_REGISTRY: \[CommandSpec; \d+\] = \[(?<body>.*?)
\];",
            RegexOptions.Singleline);
        Assert.True(registry.Success, "COMMAND_REGISTRY was not found in the Rust crate.");
        var rustKinds = Regex.Matches(
                registry.Groups["body"].Value,
                @"^\s+kind: ""(?<kind>[a-z0-9]+\.[a-z0-9_.]+)"",?$",
                RegexOptions.Multiline)
            .Select(match => match.Groups["kind"].Value)
            .ToList();

        // The canonical registry: the BS §76.1 table rows.
        var spec = File.ReadAllText(Path.Combine(repo, "nirman-build-spec.md"));
        var section = spec.Split("### 76.1 UICommandRegistry")[^1].Split("### 76.2")[0];
        var specKinds = Regex.Matches(section, @"^\| `(?<kind>[a-z0-9]+\.[a-z0-9_.]+)` \|", RegexOptions.Multiline)
            .Select(match => match.Groups["kind"].Value)
            .ToList();

        Assert.Equal(specKinds, rustKinds);
        Assert.Equal(specKinds, IpcContract.CommandKinds);
    }

    [Fact]
    public void Error_codes_match_the_rust_enum()
    {
        var rust = File.ReadAllText(
            Path.Combine(IpcContractTests.RepoRoot(), "crates", "nirman-ipc", "src", "lib.rs"));
        var body = Regex.Match(
            rust,
            @"pub enum UIErrorCode \{(?<body>.*?)\n\}",
            RegexOptions.Singleline);
        Assert.True(body.Success, "UIErrorCode was not found in the Rust crate.");
        var variants = Regex.Matches(body.Groups["body"].Value, "^\\s+(?<name>[A-Z][A-Za-z]+),", RegexOptions.Multiline)
            .Select(match => match.Groups["name"].Value)
            .ToList();

        var expected = Enum.GetValues<UiErrorCode>()
            .Select(code => JsonSerializer.Serialize(code, IpcJson.Options).Trim('"'))
            .Select(wire => string.Join(
                string.Empty,
                wire.Split('_').Select(part => char.ToUpperInvariant(part[0]) + part[1..].ToLowerInvariant())))
            .ToList();

        Assert.Equal(variants.OrderBy(v => v, StringComparer.Ordinal), expected.OrderBy(v => v, StringComparer.Ordinal));
    }
}
