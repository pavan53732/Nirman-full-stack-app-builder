using System.Text.Json;
using Nirman.Core;
using Nirman.Ipc;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The supervisor reply projections (TA §57.6): the host reads exactly the JSON
/// the Rust supervisor writes for <c>project.open</c>, task commands,
/// <c>validation.run</c>, and <c>artifact.build</c>. Each payload below is the
/// shape the corresponding Rust command constructs.
/// </summary>
public sealed class SupervisorProjectionsTests
{
    private static UiResponseEnvelope Envelope(string reply) =>
        JsonSerializer.Deserialize<UiResponseEnvelope>(reply, IpcJson.Options)
        ?? throw new InvalidOperationException("The reply did not deserialize.");

    private const string BaseEnvelopeStart =
        "{\"responseId\":\"response-1\",\"commandId\":\"c1\",\"correlationId\":\"c1\","
        + "\"causationId\":null,\"projectId\":\"proj-1\",\"taskIdOptional\":\"task-1\","
        + "\"status\":\"COMPLETED\",\"resultSchemaRefOptional\":null,\"resultRefOptional\":";

    private const string BaseEnvelopeEnd =
        ",\"projectionSnapshotRefOptional\":\"projection:proj-1:4\",\"eventRangeOptional\":null,"
        + "\"authorityDecisionRef\":\"decision:Ledger.projection;command:project.open;correlation:c1\","
        + "\"diagnosticRefOptional\":null,\"createdAt\":\"2026-01-01T00:00:00Z\"}";

    private static string Reply(string result) => BaseEnvelopeStart + result + BaseEnvelopeEnd;

    private static string ReplyWithStatus(string status, string result) =>
        BaseEnvelopeStart.Replace(
            "\"status\":\"COMPLETED\"",
            $"\"status\":\"{status}\"",
            StringComparison.Ordinal)
        + result
        + BaseEnvelopeEnd;

    [Fact]
    public void Build_result_reads_the_artifact_path_the_supervisor_writes()
    {
        // artifact_build.rs writes each artifact as
        // {"path", "kind", "sha256", "sizeBytes"}; the projection must read
        // "path", or every real artifact is silently dropped.
        var envelope = Envelope(Reply(
            "{\"classification\":\"SUCCESS\",\"exitCode\":0,\"durationMs\":1234,"
            + "\"artifacts\":[{\"path\":\"app/build/outputs/apk/debug/app-debug.apk\","
            + "\"kind\":\"APK\",\"sha256\":\"abc\",\"sizeBytes\":2048}],"
            + "\"diagnostics\":[]}"));

        var result = SupervisorProjections.ReadBuildResult(envelope);

        var artifact = Assert.Single(result.Artifacts);
        Assert.Equal("app/build/outputs/apk/debug/app-debug.apk", artifact.RelativePath);
        Assert.Equal("APK", artifact.Kind);
        Assert.Equal(2048UL, artifact.SizeBytes);
    }

    [Fact]
    public void Build_result_reads_classification_diagnostics_and_truncation_flags()
    {
        var envelope = Envelope(Reply(
            "{\"classification\":\"BUILD_FAILED\",\"exitCode\":1,\"durationMs\":9,"
            + "\"artifacts\":[],\"diagnostics\":[{\"kind\":\"fileError\",\"message\":\"boom\","
            + "\"file\":\"Main.kt\",\"line\":4,\"column\":2,\"task\":\"compileDebug\",\"redacted\":true}],"
            + "\"stdoutTruncated\":true,\"stderrTruncated\":false}"));

        var result = SupervisorProjections.ReadBuildResult(envelope);

        Assert.Equal("BUILD_FAILED", result.Classification);
        Assert.Equal(1, result.ExitCode);
        Assert.Equal(9, result.DurationMilliseconds);
        Assert.True(result.StandardOutputTruncated);
        Assert.False(result.StandardErrorTruncated);
        var diagnostic = Assert.Single(result.Diagnostics);
        Assert.Equal("fileError", diagnostic.Kind);
        Assert.Equal("boom", diagnostic.Message);
        Assert.Equal("Main.kt", diagnostic.File);
        Assert.Equal(4U, diagnostic.Line);
        Assert.Equal(2U, diagnostic.Column);
        Assert.Equal("compileDebug", diagnostic.Task);
        Assert.True(diagnostic.Redacted);
    }

    [Fact]
    public void Validation_result_reads_the_nested_command_output()
    {
        // tools.rs answers validation.run with the classification and the
        // process outcome nested under "command".
        var envelope = Envelope(Reply(
            "{\"classification\":\"PASSED\",\"exitCode\":0,\"timedOut\":false,"
            + "\"command\":{\"exitCode\":0,\"timedOut\":false,\"durationMs\":12,"
            + "\"stdout\":\"ok\",\"stderr\":\"\",\"eventSequence\":9},\"eventSequence\":9}"));

        var result = SupervisorProjections.ReadValidationResult(envelope);

        Assert.Equal("PASSED", result.Classification);
        Assert.Equal(0, result.ExitCode);
        Assert.False(result.TimedOut);
        Assert.Equal(12, result.DurationMilliseconds);
        Assert.Equal("ok", result.StandardOutput);
        Assert.Equal(string.Empty, result.StandardError);
        Assert.Equal(9UL, result.EventSequence);
    }

    [Fact]
    public void Project_snapshot_reads_tasks_and_the_reported_projection_revision()
    {
        var envelope = Envelope(Reply(
            "{\"tasks\":[{\"taskId\":\"task-1\",\"projectId\":\"proj-1\",\"state\":\"RUNNING\","
            + "\"revision\":3,\"createdAt\":1,\"updatedAt\":2,\"reason\":\"started\"}],"
            + "\"projectionRevision\":7}"));

        var snapshot = SupervisorProjections.ReadProjectSnapshot(envelope);

        Assert.Equal(7UL, snapshot.ProjectionRevision);
        var task = Assert.Single(snapshot.Tasks);
        Assert.Equal("task-1", task.TaskId);
        Assert.Equal("RUNNING", task.State);
        Assert.Equal(3UL, task.Revision);
        Assert.Equal("started", task.Reason);
    }

    [Fact]
    public void Project_snapshot_skips_a_task_entry_without_identity()
    {
        var envelope = Envelope(Reply(
            "{\"tasks\":[{\"state\":\"RUNNING\"},{\"taskId\":\"task-2\",\"state\":\"PAUSED\"}],"
            + "\"projectionRevision\":2}"));

        var snapshot = SupervisorProjections.ReadProjectSnapshot(envelope);

        var task = Assert.Single(snapshot.Tasks);
        Assert.Equal("task-2", task.TaskId);
        Assert.Equal("PAUSED", task.State);
    }

    [Fact]
    public void Task_snapshot_falls_back_to_the_projection_snapshot_reference()
    {
        var envelope = Envelope(Reply(
            "{\"task\":{\"taskId\":\"task-1\",\"state\":\"PAUSED\",\"revision\":2,\"reason\":\"user\"}}"));

        var snapshot = SupervisorProjections.ReadTaskSnapshot(envelope);

        Assert.Equal(4UL, snapshot.ProjectionRevision);
        Assert.Equal("PAUSED", snapshot.Task.State);
    }

    [Fact]
    public void Task_snapshot_without_a_task_is_invalid_data()
    {
        var envelope = Envelope(Reply("{\"projectionRevision\":4}"));

        Assert.Throws<InvalidDataException>(() => SupervisorProjections.ReadTaskSnapshot(envelope));
    }

    [Fact]
    public void A_completed_response_is_authoritative()
    {
        var envelope = Envelope(Reply("{\"classification\":\"PASSED\",\"projectionRevision\":4}"));

        Assert.True(SupervisorProjections.ReadValidationResult(envelope).Status.IsAuthoritative);
        Assert.True(SupervisorProjections.ReadProjectSnapshot(envelope).Status.IsAuthoritative);
    }

    [Fact]
    public void An_accepted_response_is_provisional_not_authoritative()
    {
        // ACCEPTED means the command was admitted and is still executing: its
        // payload is not a durable result (build spec §76.2).
        var envelope = Envelope(ReplyWithStatus(
            "ACCEPTED",
            "{\"classification\":\"RUNNING\",\"projectionRevision\":4}"));

        var result = SupervisorProjections.ReadValidationResult(envelope);

        Assert.False(result.Status.IsAuthoritative);
        Assert.False(result.Status.IsStale);
        Assert.Equal(UiResponseStatus.Accepted, result.Status.ResponseStatus);
    }

    [Fact]
    public void A_stale_response_marks_every_projection_untrusted()
    {
        var envelope = Envelope(ReplyWithStatus(
            "STALE",
            "{\"tasks\":[{\"taskId\":\"task-1\",\"state\":\"RUNNING\"}],"
            + "\"task\":{\"taskId\":\"task-1\",\"state\":\"RUNNING\"},"
            + "\"classification\":\"SUCCESS\",\"artifacts\":[],\"diagnostics\":[],"
            + "\"projectionRevision\":4}"));

        Assert.True(SupervisorProjections.ReadProjectSnapshot(envelope).Status.IsStale);
        Assert.True(SupervisorProjections.ReadTaskSnapshot(envelope).Status.IsStale);
        Assert.True(SupervisorProjections.ReadValidationResult(envelope).Status.IsStale);
        Assert.True(SupervisorProjections.ReadBuildResult(envelope).Status.IsStale);
    }

    [Fact]
    public void A_replayed_duplicate_response_is_untrusted()
    {
        var envelope = Envelope(ReplyWithStatus(
            "DUPLICATE",
            "{\"classification\":\"SUCCESS\",\"artifacts\":[],\"diagnostics\":[]}"));

        var result = SupervisorProjections.ReadBuildResult(envelope);

        Assert.True(result.Status.IsStale);
        Assert.Equal(UiResponseStatus.Duplicate, result.Status.ResponseStatus);
    }

    [Fact]
    public void A_terminal_failure_status_cannot_advance_the_projection()
    {
        foreach (var status in new[] { "REJECTED", "CANCELLED", "FAILED" })
        {
            var envelope = Envelope(ReplyWithStatus(status, "{\"classification\":\"FAILED\"}"));

            var result = SupervisorProjections.ReadValidationResult(envelope);

            Assert.True(result.Status.IsStale);
            Assert.False(result.Status.IsAuthoritative);
        }
    }

    [Fact]
    public void A_stale_response_without_a_result_reports_its_status()
    {
        var envelope = Envelope(ReplyWithStatus(
            "STALE",
            "null"));

        var error = Assert.Throws<SupervisorProjectionUntrustedException>(
            () => SupervisorProjections.ReadProjectSnapshot(envelope));

        Assert.Equal(UiResponseStatus.Stale, error.Status.ResponseStatus);
        Assert.Contains("stale", error.Message, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void Response_without_a_result_reference_is_invalid_data()
    {
        var envelope = Envelope(BaseEnvelopeStart + "null" + BaseEnvelopeEnd);

        Assert.Throws<InvalidDataException>(() => SupervisorProjections.ReadProjectSnapshot(envelope));
        Assert.Throws<InvalidDataException>(() => SupervisorProjections.ReadValidationResult(envelope));
        Assert.Throws<InvalidDataException>(() => SupervisorProjections.ReadBuildResult(envelope));
    }
}
